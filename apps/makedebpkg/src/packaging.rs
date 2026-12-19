// SPDX-License-Identifier: GPL-3.0-or-later

//! Generate binary Debian packaging from prepared Makefile recipes.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use rust_i18n::t;
use sha2::{Digest, Sha256};

use crate::dependencies::Relation;
use crate::sources::{PreparedRecipe, run_git};

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct GeneratedPackaging {
    pub directory: PathBuf,
    pub source_name: String,
    pub version: String,
    pub architecture: String,
    pub binaries: Vec<String>,
    #[serde(default)]
    pub optional_binaries: Vec<String>,
    #[serde(default)]
    pub discover_binaries: bool,
    #[serde(default)]
    pub binary_architectures: std::collections::BTreeMap<String, String>,
}

pub fn generate_makefile(
    prepared: &PreparedRecipe,
    suite: &str,
) -> Result<GeneratedPackaging, String> {
    if prepared.recipe.buildsystem.as_deref() != Some("makefile") || prepared.recipe.kind.is_some()
    {
        return Err(t!("packaging.makefile").into_owned());
    }
    generate(prepared, suite)
}

pub fn generate(prepared: &PreparedRecipe, suite: &str) -> Result<GeneratedPackaging, String> {
    let recipe = &prepared.recipe;
    if !crate::config::valid_target(suite) || suite == "all" {
        return Err(t!("packaging.makefile").into_owned());
    }
    let root = prepared
        .source
        .directory
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let destination = root.join("debian");
    if destination.symlink_metadata().is_ok() {
        return Err(t!("packaging.exists").into_owned());
    }
    let names = &recipe.binary_names();
    let backend = if recipe.is_pacscript() {
        "pacscript"
    } else {
        crate::build::standard::detect(prepared)?
    };
    if matches!(backend, "makefile" | "cargo") && !recipe.overrides.configure.is_empty() {
        return Err(t!("recipe.no_configure", backend = backend).into_owned());
    }
    if matches!(backend, "cargo" | "dkms") && names.len() != 1 {
        return Err(t!("backend.single").into_owned());
    }
    if matches!(backend, "cargo" | "dkms")
        && recipe.package.values().any(|p| !p.install_files.is_empty())
    {
        return Err(t!("recipe.package_files").into_owned());
    }
    if names.len() > 1
        && (!recipe.files.is_empty()
            || !recipe.folders.is_empty()
            || !recipe.local_files.is_empty())
    {
        return Err(t!("packaging.split_files").into_owned());
    }
    let commit = &prepared.source.commit;
    if backend != "pacscript"
        && (!matches!(commit.len(), 40 | 64) || !commit.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return Err(t!("git.commit").into_owned());
    }
    let dates = if backend == "pacscript" {
        b"946684800\nSat, 01 Jan 2000 00:00:00 +0000\n".to_vec()
    } else {
        run_git(
            Some(&root),
            &[
                "show".into(),
                "--no-patch".into(),
                "--format=%ct%n%cD".into(),
                commit.into(),
                "--".into(),
            ],
        )?
    };
    let dates = String::from_utf8(dates).map_err(|e| e.to_string())?;
    let mut dates = dates.lines();
    let timestamp: u64 = dates
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| t!("packaging.date").into_owned())?;
    let date = dates
        .next()
        .ok_or_else(|| t!("packaging.date").into_owned())?;
    let upstream = recipe
        .pkgver
        .clone()
        .or_else(|| {
            prepared
                .source
                .reference
                .strip_prefix("refs/tags/")
                .map(|tag| tag.strip_prefix('v').unwrap_or(tag))
                .filter(|version| crate::dependencies::valid_version(version))
                .map(String::from)
        })
        .unwrap_or_else(|| format!("0~git{timestamp}.{}", &commit[..12]));
    let version = recipe.generated_version(&upstream);
    let base = recipe.pkgname.as_str();
    let maintainer = recipe
        .maintainer
        .first()
        .map(String::as_str)
        .unwrap_or("Debstall Builder <debstall@localhost>");
    for value in &recipe.maintainer {
        let valid = value.rsplit_once(" <").is_some_and(|(name, email)| {
            !name.trim().is_empty()
                && email.strip_suffix('>').is_some_and(|email| {
                    email.contains('@')
                        && !email.chars().any(|c| c.is_whitespace() || "<>".contains(c))
                })
        });
        if !valid {
            return Err(t!("packaging.maintainer").into_owned());
        }
    }
    let mut build_depends = Vec::new();
    for value in &recipe.makedepends {
        let relation = Relation::parse("makedepends", value)?;
        if relation
            .alternatives
            .iter()
            .any(|dep| dep.name == "debhelper-compat")
        {
            if relation.to_string() != "debhelper-compat (= 13)" {
                return Err(t!("packaging.compat").into_owned());
            }
        } else {
            build_depends.push(relation.to_string());
        }
    }
    build_depends.insert(0, "debhelper-compat (= 13)".into());
    if !build_depends.iter().any(|value| {
        Relation::parse("makedepends", value).is_ok_and(|relation| {
            relation.alternatives.len() == 1 && relation.alternatives[0].name == "make"
        })
    }) {
        build_depends.push("make".into());
    }
    for dependency in match backend {
        "cargo" => &["cargo", "rustc", "pkgconf"][..],
        "dkms" => &["dh-sequence-dkms"][..],
        "cmake" => &["cmake"][..],
        "meson" => &["meson", "ninja-build", "pkgconf"][..],
        "autoconf" => &["autoconf", "automake", "libtool", "dh-autoreconf"][..],
        _ => &[][..],
    } {
        if !build_depends.iter().any(|value| {
            Relation::parse("makedepends", value)
                .is_ok_and(|r| r.alternatives.iter().any(|d| d.name == *dependency))
        }) {
            build_depends.push(dependency.to_string());
        }
    }
    let independent = recipe.arch.iter().any(|a| a == "all");
    #[cfg(feature = "pacstall")]
    let independent = recipe.pacscript.as_ref().map_or(independent, |p| {
        names.iter().all(|n| p.architecture(n) == "all")
    });
    let architecture = if backend == "dkms" || independent {
        "all"
    } else {
        "any"
    };
    let mut control = format!(
        "Source: {base}\nSection: utils\nPriority: optional\nMaintainer: {maintainer}\nBuild-Depends: {}\nRules-Requires-Root: no\n",
        build_depends.join(", ")
    );
    #[cfg(feature = "pacstall")]
    if let Some(program) = &recipe.pacscript {
        let mut conflicts = std::collections::BTreeSet::new();
        for metadata in std::iter::once(program.globals()).chain(program.package_maps().values()) {
            for field in ["makeconflicts", "checkconflicts"] {
                for value in crate::pacscript::values(metadata, field) {
                    conflicts.insert(Relation::parse(field, &value)?.to_string());
                }
            }
        }
        if !conflicts.is_empty() {
            writeln!(
                control,
                "Build-Conflicts: {}",
                conflicts.into_iter().collect::<Vec<_>>().join(", ")
            )
            .unwrap();
        }
    }
    if recipe.maintainer.len() > 1 {
        writeln!(control, "Uploaders: {}", recipe.maintainer[1..].join(", ")).unwrap();
    }
    if let Some(url) = &recipe.url {
        writeln!(control, "Homepage: {url}").unwrap();
    }
    for name in names {
        let architecture = recipe.binary_architecture(name, architecture);
        let autodepends = recipe.autodepends(name);
        let package = recipe.package.get(name);
        let sourcedir = package
            .and_then(|p| p.sourcedir.as_deref())
            .or(recipe.sourcedir.as_deref())
            .unwrap_or(".");
        prepared.source.source_directory(sourcedir)?;
        let description = package
            .and_then(|p| p.pkgdesc.as_deref())
            .or(recipe.pkgdesc.as_deref())
            .unwrap_or(name);
        let mut lines = description.split('\n');
        let short = lines.next().unwrap_or("");
        if short.trim().is_empty() || description.chars().any(|c| c.is_control() && c != '\n') {
            return Err(t!("packaging.description").into_owned());
        }
        let mut depends = vec!["${misc:Depends}".to_string()];
        if backend == "dkms" {
            depends.push("dkms".into());
        }
        if architecture == "any" && autodepends {
            depends.push("${shlibs:Depends}".into());
        }
        for value in recipe
            .depends
            .iter()
            .chain(package.into_iter().flat_map(|p| &p.depends))
        {
            let relation = Relation::parse("depends", value)?.to_string();
            if !depends.contains(&relation) {
                depends.push(relation);
            }
        }
        write!(
            control,
            "\nPackage: {name}\nArchitecture: {architecture}\nDepends: {}\n",
            depends.join(", ")
        )
        .unwrap();
        if recipe.coinstallable(name) == Some(true) {
            if architecture == "all" {
                return Err(t!("recipe.coinstallable").into_owned());
            }
            writeln!(control, "Multi-Arch: same").unwrap();
        }
        #[cfg(feature = "pacstall")]
        if let Some(program) = &recipe.pacscript {
            if let Some(url) = crate::pacscript::scalar(program.metadata(name), "url") {
                writeln!(control, "Homepage: {url}").unwrap();
            }
            for (field, value) in crate::pacscript_context::custom_fields(program.metadata(name))? {
                if field == "Multi-Arch" {
                    continue;
                }
                writeln!(control, "XB-{field}: {value}").unwrap();
            }
            if let Some(crate::pacscript::Value::Scalar(priority)) =
                program.metadata(name).get("priority")
            {
                if !["required", "important", "standard", "optional", "extra"]
                    .contains(&priority.as_str())
                {
                    return Err(t!("pacscript.priority").into_owned());
                }
                writeln!(control, "Priority: {priority}").unwrap();
            }
        }
        for (field, values) in [
            ("Provides", &recipe.provides),
            ("Conflicts", &recipe.conflicts),
            ("Breaks", &recipe.breaks),
            ("Replaces", &recipe.replaces),
            ("Recommends", &recipe.recommends),
            ("Suggests", &recipe.suggests),
            ("Enhances", &recipe.enhances),
        ] {
            #[cfg(feature = "pacstall")]
            let pac_values = recipe.pacscript.as_ref().map(|program| {
                crate::pacscript::relations(program.metadata(name), &field.to_lowercase())
            });
            #[cfg(feature = "pacstall")]
            let values = pac_values.as_ref().unwrap_or(values);
            if !values.is_empty() {
                let values = values
                    .iter()
                    .map(|value| {
                        #[cfg(feature = "pacstall")]
                        if recipe.is_pacscript() {
                            return crate::pacscript::output_relation(
                                &field.to_lowercase(),
                                value,
                                names,
                                recipe.epoch,
                            )
                            .map(|r| r.to_string());
                        }
                        Relation::parse(&field.to_lowercase(), value).map(|r| r.to_string())
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                writeln!(control, "{field}: {}", values.join(", ")).unwrap();
            }
        }
        writeln!(control, "Description: {short}").unwrap();
        for line in lines {
            writeln!(control, " {}", if line.is_empty() { "." } else { line }).unwrap();
        }
    }
    let staging = tempfile::Builder::new()
        .prefix(".packaging-")
        .tempdir_in(&root)
        .map_err(|e| e.to_string())?;
    let debian = staging.path().join("debian");
    std::fs::create_dir_all(debian.join("source")).map_err(|e| e.to_string())?;
    std::fs::write(debian.join("control"), control).map_err(|e| e.to_string())?;
    std::fs::write(debian.join("source/format"), "3.0 (quilt)\n").map_err(|e| e.to_string())?;
    let change = if backend == "pacscript" {
        #[cfg(feature = "pacstall")]
        {
            let mut change = "Build translated pacscript recipe.".to_owned();
            for input in crate::pacscript_git::prepared_inputs(&root)? {
                write!(
                    change,
                    "\n  * Git source {}: {}.",
                    input.directory, input.commit
                )
                .unwrap();
                for module in input.submodules {
                    write!(
                        change,
                        "\n  * Git submodule {}/{}: {}.",
                        input.directory, module.directory, module.commit
                    )
                    .unwrap();
                }
            }
            change
        }
        #[cfg(not(feature = "pacstall"))]
        {
            unreachable!("Pacstall component is absent")
        }
    } else {
        format!("Build Git commit {commit} from a debscript recipe.")
    };
    std::fs::write(debian.join("changelog"), format!("{base} ({version}) {suite}; urgency=medium\n\n  * {change}\n\n -- {maintainer}  {date}\n")).map_err(|e| e.to_string())?;
    let mut rules = match backend {
        #[cfg(feature = "pacstall")]
        "pacscript" => crate::build::pacscript::rules(prepared, suite, &debian)?,
        "cargo" => crate::build::cargo::rules(prepared, timestamp, &upstream)?,
        "dkms" => crate::build::dkms::rules(
            prepared,
            &debian,
            version
                .split_once(':')
                .map_or(version.as_str(), |(_, rest)| rest),
        )?,
        _ => crate::build::standard::rules(prepared, backend, timestamp, &debian)?,
    };
    for name in names {
        let backup: BTreeSet<_> = recipe
            .backup
            .iter()
            .chain(recipe.package.get(name).into_iter().flat_map(|p| &p.backup))
            .filter(|path| !path.starts_with("etc/"))
            .collect();
        if !backup.is_empty() {
            let text = backup
                .into_iter()
                .map(|path| format!("/{path}\n"))
                .collect::<String>();
            std::fs::write(debian.join(format!("{name}.conffiles")), text)
                .map_err(|e| e.to_string())?;
        }
    }
    if !recipe.overrides.prepare.is_empty() {
        let script = format!(
            "#!/bin/sh\nset -eu\ncd -- \"$1\"\n{}\n",
            recipe.overrides.prepare.join("\n")
        );
        std::fs::write(debian.join("recipe-prepare.sh"), script).map_err(|e| e.to_string())?;
        let target = if backend == "autoconf" {
            "override_dh_autoreconf"
        } else {
            "override_dh_auto_configure"
        };
        rules = rules.replacen(
            &format!("{target}:\n"),
            &format!(
                "{target}:\n\t/bin/sh debian/recipe-prepare.sh {}\n",
                make_quote(recipe.sourcedir.as_deref().unwrap_or("."))
            ),
            1,
        );
    }
    append_file_mappings(prepared, &debian, &mut rules)?;
    crate::multiarch::install(recipe, &debian, &mut rules)?;
    crate::maintscripts::install(recipe, &prepared.root, &prepared.inputs, &debian)?;
    let systemd = recipe.systemd.clone().unwrap_or_default();
    rules.push_str("\noverride_dh_installsystemd:\n\tdh_installsystemd");
    if !systemd.enable {
        rules.push_str(" --no-enable");
    }
    if !systemd.start {
        rules.push_str(" --no-start");
    }
    rules.push('\n');
    if architecture == "any" {
        rules.push_str("\noverride_dh_shlibdeps:\n");
        for name in names {
            writeln!(rules, "\tgrep -q '^shlibs:Depends=' debian/{name}.substvars 2>/dev/null || printf 'shlibs:Depends=\\n' >> debian/{name}.substvars").unwrap();
        }
        #[cfg(feature = "pacstall")]
        if let Some(program) = &recipe.pacscript {
            for name in names {
                if program.architecture(name) != "all" && program.autodepends(name) {
                    write!(rules, "\tdh_shlibdeps -p{name}").unwrap();
                    for directory in
                        crate::pacscript::relations(program.globals(), "private_libdirs")
                    {
                        if std::path::Path::new(&directory)
                            .components()
                            .any(|c| !matches!(c, std::path::Component::Normal(_)))
                        {
                            return Err(t!("pacscript.private_libdirs").into_owned());
                        }
                        write!(rules, " -l{}", make_quote(&format!("src/{directory}"))).unwrap();
                    }
                    rules.push('\n');
                }
            }
        }
        if !recipe.is_pacscript() {
            rules.push_str("\tdh_shlibdeps\n");
        }
    }
    std::fs::write(debian.join("rules"), rules).map_err(|e| e.to_string())?;
    std::fs::set_permissions(debian.join("rules"), std::fs::Permissions::from_mode(0o755))
        .map_err(|e| e.to_string())?;
    let license = ["LICENSE", "LICENSE.txt", "COPYING"]
        .into_iter()
        .map(|name| root.join(name))
        .find(|path| path.is_file());
    if let Some(license) = license {
        let license = license.canonicalize().map_err(|e| e.to_string())?;
        if !license.starts_with(&root) {
            return Err(t!("packaging.input").into_owned());
        }
        std::fs::copy(license, debian.join("copyright")).map_err(|e| e.to_string())?;
    } else {
        std::fs::write(debian.join("copyright"), format!("Source: {}\nLicense identifiers declared by the recipe: {}\nRefer to upstream source files for copyright and full license text.\n", recipe.source, recipe.license.join(", "))).map_err(|e| e.to_string())?;
    }
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        &debian,
        rustix::fs::CWD,
        &destination,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(|e| e.to_string())?;
    #[cfg(not(feature = "pacstall"))]
    let binary_architectures = Default::default();
    #[cfg(feature = "pacstall")]
    let binary_architectures = recipe
        .pacscript
        .as_ref()
        .map(|p| {
            names
                .iter()
                .map(|n| (n.clone(), p.architecture(n).into()))
                .collect()
        })
        .unwrap_or_default();
    Ok(GeneratedPackaging {
        directory: destination,
        source_name: base.into(),
        version,
        architecture: architecture.into(),
        binaries: names.to_vec(),
        optional_binaries: Vec::new(),
        discover_binaries: false,
        binary_architectures,
    })
}

/// Escape for both GNU make expansion and the recipe's POSIX shell.
pub(crate) fn make_quote(value: &str) -> String {
    format!("'{}'", value.replace('$', "$$").replace('\'', "'\\''"))
}

pub(crate) fn make_arguments(arguments: &[String]) -> String {
    arguments
        .iter()
        .map(|argument| make_quote(argument))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn description_value(description: &str) -> String {
    description
        .split('\n')
        .enumerate()
        .map(|(index, line)| {
            if index != 0 && line.is_empty() {
                "."
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn copy_verified(
    source: &std::path::Path,
    destination: &std::path::Path,
    expected: &str,
) -> Result<(), String> {
    use std::io::{Read, Write};
    let mut input = std::fs::File::open(source).map_err(|e| e.to_string())?;
    let mut output = std::fs::File::create(destination).map_err(|e| e.to_string())?;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        let count = input.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        output
            .write_all(&buffer[..count])
            .map_err(|e| e.to_string())?;
        digest.update(&buffer[..count]);
    }
    if format!("{:x}", digest.finalize()) != expected {
        return Err(t!("packaging.input").into_owned());
    }
    Ok(())
}

fn append_file_mappings(
    prepared: &PreparedRecipe,
    debian: &std::path::Path,
    rules: &mut String,
) -> Result<(), String> {
    let recipe = &prepared.recipe;
    let root = &prepared.source.directory;
    let mut commands = String::new();
    for name in &recipe.binary_names() {
        let package = recipe.package.get(name);
        let mut destinations = BTreeSet::new();
        for mapping in recipe
            .folders
            .iter()
            .chain(package.into_iter().flat_map(|p| &p.folders))
        {
            let (origin, destination) = mapping.split_once(':').expect("validated folder mapping");
            if !destinations.insert(Path::new(destination)) {
                return Err(t!("packaging.input").into_owned());
            }
            prepared.source.extra_folder(origin)?;
            let target = make_quote(&format!("debian/{name}{destination}"));
            writeln!(commands, "\tinstall -d -- {target}").unwrap();
            writeln!(
                commands,
                "\tcp -a --no-preserve=ownership -- {} {target}/",
                make_quote(&format!("{origin}/."))
            )
            .unwrap();
        }
        for mapping in recipe
            .files
            .iter()
            .chain(package.into_iter().flat_map(|p| &p.files))
        {
            let (origin, destination) = mapping.split_once(':').expect("validated mapping");
            if !destinations.insert(Path::new(destination)) {
                return Err(t!("packaging.input").into_owned());
            }
            let file = root
                .join(origin)
                .canonicalize()
                .map_err(|e| e.to_string())?;
            if !file.starts_with(root) || !file.is_file() {
                return Err(t!("packaging.input").into_owned());
            }
            let mode = if file
                .metadata()
                .map_err(|e| e.to_string())?
                .permissions()
                .mode()
                & 0o111
                != 0
            {
                "755"
            } else {
                "644"
            };
            writeln!(
                commands,
                "\tinstall -Dm{mode} -- {} {}",
                make_quote(origin),
                make_quote(&format!("debian/{name}{destination}"))
            )
            .unwrap();
        }
        for (index, (field, mapping)) in recipe
            .local_files
            .iter()
            .map(|m| ("local_files", m))
            .chain(
                package
                    .into_iter()
                    .flat_map(|p| p.local_files.iter().map(|m| ("package.local_files", m))),
            )
            .enumerate()
        {
            let (origin, destination) = mapping.split_once(':').expect("validated mapping");
            if !destinations.insert(Path::new(destination)) {
                return Err(t!("packaging.input").into_owned());
            }
            let input = prepared
                .inputs
                .iter()
                .find(|input| input.field == field && input.declared == origin)
                .ok_or_else(|| t!("packaging.input").into_owned())?;
            let source = prepared
                .root
                .join(&input.snapshot)
                .canonicalize()
                .map_err(|e| e.to_string())?;
            let input_root = prepared
                .root
                .join("inputs")
                .canonicalize()
                .map_err(|e| e.to_string())?;
            if !source.starts_with(input_root) {
                return Err(t!("packaging.input").into_owned());
            }
            std::fs::create_dir_all(debian.join("local-files")).map_err(|e| e.to_string())?;
            let file = format!("{name}-{index}");
            copy_verified(
                &source,
                &debian.join("local-files").join(&file),
                &input.sha256,
            )?;
            let mode = if input.mode & 0o111 != 0 {
                "755"
            } else {
                "644"
            };
            writeln!(
                commands,
                "\tinstall -Dm{mode} -- debian/local-files/{file} {}",
                make_quote(&format!("debian/{name}{destination}"))
            )
            .unwrap();
        }
    }
    let target = "override_dh_auto_install:\n";
    let start = rules.find(target).expect("backend install phase") + target.len();
    let end = rules[start..]
        .find("\noverride_")
        .map(|offset| start + offset)
        .unwrap_or(rules.len());
    rules.insert_str(end, &commands);
    Ok(())
}
