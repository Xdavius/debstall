// SPDX-License-Identifier: GPL-3.0-or-later

//! Emit target-only Bash phases into the common Debian packaging.

use crate::packaging::{TranslatedBinaryMetadata, TranslatedPackaging};
use crate::pacscript::{Program, Value};
use crate::{
    debscript::Recipe,
    pacscript::{quote, values},
};
use rust_i18n::t;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    path::Path,
};

#[cfg(test)]
pub(crate) fn prepare(
    path: &Path,
    recipe: &Recipe,
    destination: &Path,
    suite: &str,
    architecture: &str,
    cache: &crate::cache::Cache,
    policy: &crate::cache::CachePolicy,
) -> Result<
    (
        crate::packaging::GeneratedPackaging,
        Vec<crate::sources::InputRecord>,
    ),
    String,
> {
    let inputs = crate::sources::snapshot_recipe(path, recipe, destination)?;
    let packaging = prepare_snapshot(
        recipe,
        destination,
        suite,
        architecture,
        cache,
        policy,
        inputs.clone(),
    )?;
    Ok((packaging, inputs))
}

pub(crate) fn prepare_snapshot(
    recipe: &Recipe,
    destination: &Path,
    suite: &str,
    architecture: &str,
    cache: &crate::cache::Cache,
    policy: &crate::cache::CachePolicy,
    inputs: Vec<crate::sources::InputRecord>,
) -> Result<crate::packaging::GeneratedPackaging, String> {
    let program: Program = serde_json::from_value(
        recipe
            .translation
            .as_ref()
            .ok_or("Missing translation")?
            .state
            .clone(),
    )
    .map_err(|error| error.to_string())?;
    let source = destination.join("source");
    std::fs::create_dir_all(source.join("src")).map_err(|e| e.to_string())?;
    crate::pacscript_git::prepare(&program, architecture, suite, &source, cache, policy)?;
    let prepared = crate::sources::PreparedRecipe {
        root: destination.into(),
        source: crate::sources::PreparedGit {
            directory: source,
            commit: String::new(),
            reference: String::new(),
            refreshed: false,
        },
        recipe: recipe.clone(),
        inputs,
    };
    generate(&prepared, suite, &program)
}

fn generate(
    prepared: &crate::sources::PreparedRecipe,
    suite: &str,
    program: &Program,
) -> Result<crate::packaging::GeneratedPackaging, String> {
    let recipe = &prepared.recipe;
    let names = recipe.binary_names();
    let mut extra = TranslatedPackaging::default();
    let mut conflicts = BTreeSet::new();
    for metadata in std::iter::once(program.globals()).chain(program.package_maps().values()) {
        for field in ["makeconflicts", "checkconflicts"] {
            for value in values(metadata, field) {
                conflicts.insert(crate::dependencies::Relation::parse(field, &value)?.to_string());
            }
        }
    }
    extra.build_conflicts = conflicts.into_iter().collect();
    for name in &names {
        let metadata = program.metadata(name);
        let priority = match metadata.get("priority") {
            Some(Value::Scalar(priority)) => {
                if !["required", "important", "standard", "optional", "extra"]
                    .contains(&priority.as_str())
                {
                    return Err(t!("pacscript.priority").into_owned());
                }
                Some(priority.clone())
            }
            _ => None,
        };
        let mut relations = BTreeMap::new();
        for field in [
            "Provides",
            "Conflicts",
            "Breaks",
            "Replaces",
            "Recommends",
            "Suggests",
            "Enhances",
        ] {
            let field_name = field.to_lowercase();
            let values = crate::pacscript::relations(metadata, &field_name)
                .iter()
                .map(|value| {
                    crate::pacscript::output_relation(&field_name, value, &names, recipe.epoch)
                        .map(|relation| relation.to_string())
                })
                .collect::<Result<Vec<_>, _>>()?;
            relations.insert(field.to_owned(), values);
        }
        extra.binary.insert(
            name.clone(),
            TranslatedBinaryMetadata {
                homepage: crate::pacscript::scalar(metadata, "url"),
                custom_fields: crate::pacscript_context::custom_fields(metadata)?,
                priority,
                relations,
            },
        );
    }
    extra.private_libdirs = crate::pacscript::relations(program.globals(), "private_libdirs");
    for directory in &extra.private_libdirs {
        if Path::new(directory)
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
        {
            return Err(t!("pacscript.private_libdirs").into_owned());
        }
    }
    extra.change = "Build translated pacscript recipe.".into();
    for input in crate::pacscript_git::prepared_inputs(&prepared.source.directory)? {
        write!(
            extra.change,
            "\n  * Git source {}: {}.",
            input.directory, input.commit
        )
        .unwrap();
        for module in input.submodules {
            write!(
                extra.change,
                "\n  * Git submodule {}/{}: {}.",
                input.directory, module.directory, module.commit
            )
            .unwrap();
        }
    }
    crate::packaging::generate_translated(prepared, suite, &extra, |debian| {
        rules(prepared, suite, debian, program)
    })
}

pub(crate) fn rules(
    prepared: &crate::sources::PreparedRecipe,
    suite: &str,
    debian: &Path,
    program: &Program,
) -> Result<String, String> {
    let recipe = &prepared.recipe;
    let mut runner = String::from("#!/bin/bash\nset -eE -o pipefail\n");
    runner.push_str(include_str!("pacscript-helpers.bash"));
    runner.push_str(&program.declarations());
    if values(program.globals(), "pkgname")
        .first()
        .is_some_and(|name| name.ends_with("-git"))
    {
        if let Some(commit) = crate::pacscript_git::first_commit(&prepared.source.directory)? {
            runner.push_str(&format!(
                "git_pkgver={}\nexport git_pkgver\n",
                quote(&commit[..8])
            ));
        }
    }
    // These values describe the target; no host distribution/user data leaks in.
    runner.push_str(&format!("\n_makedebpkg_root=$(pwd -P)\nsrcdir=\"$_makedebpkg_root/src\"\nhomedir=$HOME\nNCPU=$(nproc)\nCARCH=$(dpkg --print-architecture)\nAARCH=$CARCH\ncase $CARCH in amd64) AARCH=x86_64;; i386) AARCH=i686;; armhf) AARCH=armv7h;; arm64) AARCH=aarch64;; esac\nDISTRO={}\nCDISTRO=$DISTRO\nDNUM=$(. /etc/os-release; printf '%s' \"$VERSION_ID\")\nCDNUM=$DNUM\nKVER=$(uname -r)\nPACSTALL_USER=$(id -un)\nlibdir=\"/usr/lib/$(dpkg-architecture -qDEB_HOST_MULTIARCH)\"\nexport srcdir homedir NCPU CARCH AARCH DISTRO CDISTRO DNUM CDNUM KVER PACSTALL_USER libdir\n", quote(&format!("debian:{suite}"))));
    // A single Bash process preserves variables and functions between phases.
    runner.push_str("cd -- \"$srcdir\"\nif declare -F prepare >/dev/null; then prepare; fi\ncd -- \"$srcdir\"\nif declare -F build >/dev/null; then build; fi\ncd -- \"$srcdir\"\nif [[ \" ${DEB_BUILD_OPTIONS:-} \" != *' nocheck '* ]] && declare -F check >/dev/null; then check; fi\n");
    let original = values(program.globals(), "pkgname");
    for (index, name) in recipe.binary_names().iter().enumerate() {
        let function = if original.len() == 1 {
            "package".into()
        } else {
            format!("package_{}", original[index])
        };
        runner.push_str(&format!("(\n{}\ncd -- \"$srcdir\"\npkgdir=\"$_makedebpkg_root/debian/{name}\"\npacname={name}\nexport pkgdir pacname\nmkdir -p -- \"$pkgdir\"\n{function}\n)\n", program.package_declarations(name)));
    }
    std::fs::write(debian.join("pacscript-build.bash"), runner).map_err(|e| e.to_string())?;
    // One target runs the four phases exactly once, in order. Other dh defaults
    // must not inspect arbitrary source trees or select their own build system.
    let rules = "#!/usr/bin/make -f\n%:\n\tdh $@\noverride_dh_auto_configure:\noverride_dh_auto_build:\noverride_dh_auto_test:\noverride_dh_auto_install:\n\t/bin/bash debian/pacscript-build.bash\noverride_dh_auto_clean:\n".to_owned();
    for name in &recipe.binary_names() {
        for (file, dispatch) in [
            (
                "preinst",
                "case ${1:-} in install) _makedebpkg_call pre_install;; upgrade) if declare -F pre_upgrade >/dev/null; then pre_upgrade; else _makedebpkg_call pre_install; fi;; esac",
            ),
            (
                "postinst",
                "if [[ ${1:-} == configure ]]; then if [[ -n ${2:-} ]] && declare -F post_upgrade >/dev/null; then post_upgrade; else _makedebpkg_call post_install; fi; fi",
            ),
            (
                "prerm",
                "case ${1:-} in remove|upgrade|deconfigure) _makedebpkg_call pre_remove;; esac",
            ),
            (
                "postrm",
                "case ${1:-} in remove|purge) _makedebpkg_call post_remove;; esac",
            ),
        ] {
            let needed = match file {
                "preinst" => ["pre_install", "pre_upgrade"]
                    .iter()
                    .any(|f| program.functions.contains_key(*f)),
                "postinst" => ["post_install", "post_upgrade"]
                    .iter()
                    .any(|f| program.functions.contains_key(*f)),
                "prerm" => program.functions.contains_key("pre_remove"),
                _ => program.functions.contains_key("post_remove"),
            };
            if !needed {
                continue;
            }
            let script = format!(
                "#!/bin/bash\nset -e\n{}\n{}\n_makedebpkg_call() {{ if declare -F \"$1\" >/dev/null; then \"$1\"; fi; }}\n{dispatch}\n#DEBHELPER#\n",
                include_str!("pacscript-helpers.bash"),
                program.declarations()
            );
            let path = debian.join(format!("{name}.{file}"));
            std::fs::write(&path, script).map_err(|e| e.to_string())?;
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(rules)
}
