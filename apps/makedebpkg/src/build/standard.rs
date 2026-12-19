// SPDX-License-Identifier: GPL-3.0-or-later

//! Native debhelper phases for Makefile, CMake, Meson and Autoconf recipes.

use crate::{
    packaging::{make_arguments, make_quote},
    sources::PreparedRecipe,
};
use rust_i18n::t;
use std::{collections::BTreeMap, fmt::Write, path::Path};

pub(crate) fn detect(prepared: &PreparedRecipe) -> Result<&'static str, String> {
    let recipe = &prepared.recipe;
    if recipe.kind.as_deref() == Some("dkms") {
        return Ok("dkms");
    }
    match recipe.buildsystem.as_deref().unwrap_or("auto") {
        "cargo" => return Ok("cargo"),
        "makefile" => return Ok("makefile"),
        "cmake" => return Ok("cmake"),
        "meson" => return Ok("meson"),
        "autoconf" => return Ok("autoconf"),
        "auto" => {}
        _ => return Err(t!("backend.ambiguous").into_owned()),
    }
    let directory = prepared
        .source
        .source_directory(recipe.sourcedir.as_deref().unwrap_or("."))?;
    let autoconf = ["configure", "configure.ac", "configure.in"]
        .iter()
        .any(|name| directory.join(name).is_file());
    let candidates: Vec<_> = [
        ("cargo", directory.join("Cargo.toml").is_file()),
        ("cmake", directory.join("CMakeLists.txt").is_file()),
        ("meson", directory.join("meson.build").is_file()),
        ("autoconf", autoconf),
        (
            "makefile",
            !autoconf
                && ["Makefile", "makefile", "GNUmakefile"]
                    .iter()
                    .any(|name| directory.join(name).is_file()),
        ),
    ]
    .into_iter()
    .filter_map(|(backend, present)| present.then_some(backend))
    .collect();
    match candidates.as_slice() {
        [backend] => Ok(*backend),
        _ => Err(t!("backend.ambiguous").into_owned()),
    }
}

pub(crate) fn rules(
    prepared: &PreparedRecipe,
    backend: &str,
    timestamp: u64,
    debian: &Path,
) -> Result<String, String> {
    let recipe = &prepared.recipe;
    let root = &prepared.source.directory;
    let names = recipe.binary_names();
    let mut groups = BTreeMap::<String, Vec<&str>>::new();
    for name in &names {
        let relative = recipe
            .package
            .get(name)
            .and_then(|p| p.sourcedir.as_deref())
            .or(recipe.sourcedir.as_deref())
            .unwrap_or(".");
        let canonical = prepared.source.source_directory(relative)?;
        let normalized = canonical
            .strip_prefix(root)
            .map_err(|e| e.to_string())?
            .to_str()
            .ok_or_else(|| t!("packaging.input").into_owned())?;
        groups
            .entry(if normalized.is_empty() {
                ".".into()
            } else {
                normalized.into()
            })
            .or_default()
            .push(name);
    }
    let mut rules = format!(
        "#!/usr/bin/make -f\n\nexport SOURCE_DATE_EPOCH = {timestamp}\n\n%:\n\tdh $@\n\noverride_dh_auto_configure:\n"
    );
    let mut options = Vec::new();
    let mut stages = Vec::new();
    let mut autoreconf = Vec::new();
    for (index, (directory, names)) in groups.iter().enumerate() {
        let mut option = format!(
            "--buildsystem={backend} --sourcedirectory={}",
            make_quote(directory)
        );
        if backend != "makefile" {
            write!(option, " --builddirectory=debian/build-{index}").unwrap();
        }
        if matches!(backend, "cmake" | "meson" | "autoconf") {
            writeln!(
                rules,
                "\tdh_auto_configure {option} -- {}",
                make_arguments(&recipe.overrides.configure)
            )
            .unwrap();
        }
        if backend == "autoconf"
            && ["configure.ac", "configure.in"]
                .iter()
                .any(|name| root.join(directory).join(name).is_file())
        {
            autoreconf.push(directory.clone());
        }
        let staged = names.len() > 1
            || names.iter().any(|name| {
                recipe
                    .package
                    .get(*name)
                    .is_some_and(|p| !p.install_files.is_empty())
            });
        if staged {
            let mut selected: Vec<&str> = Vec::new();
            for name in names {
                let files = recipe
                    .package
                    .get(*name)
                    .map(|p| p.install_files.as_slice())
                    .unwrap_or_default();
                if files.is_empty() {
                    return Err(t!("packaging.split_directory").into_owned());
                }
                for file in files {
                    if selected.iter().any(|previous| {
                        Path::new(file).starts_with(previous)
                            || Path::new(previous).starts_with(file)
                    }) {
                        return Err(t!("packaging.install_overlap", path = file).into_owned());
                    }
                    selected.push(file);
                }
                std::fs::write(
                    debian.join(format!("{name}.install")),
                    files.join("\n") + "\n",
                )
                .map_err(|e| e.to_string())?;
            }
            stages.push((format!("debian/stage-{index}"), names.clone()));
        } else {
            stages.push((format!("debian/{}", names[0]), Vec::new()));
        }
        options.push(option);
    }
    if backend == "autoconf" {
        rules.push_str("\noverride_dh_autoreconf:\n");
        if !autoreconf.is_empty() {
            let mut script = String::from("#!/bin/sh\nset -eu\n");
            for directory in autoreconf {
                writeln!(
                    script,
                    "autoreconf --force --install {}",
                    crate::chroot::shell_quote(Path::new(&directory))?
                )
                .unwrap();
            }
            std::fs::write(debian.join("recipe-autoreconf.sh"), script)
                .map_err(|e| e.to_string())?;
            rules.push_str("\tdh_autoreconf /bin/sh -- debian/recipe-autoreconf.sh\n");
        }
    }
    for phase in ["clean", "build", "test"] {
        writeln!(rules, "\noverride_dh_auto_{phase}:").unwrap();
        let args = match phase {
            "build" => &recipe.overrides.build[..],
            "test" => &recipe.overrides.test[..],
            _ => &[],
        };
        for (index, option) in options.iter().enumerate() {
            if backend == "cmake" && phase == "test" {
                writeln!(rules, "\tif [ -z \"$(filter nocheck,$(DEB_BUILD_OPTIONS))\" ]; then ctest --test-dir debian/build-{index} --output-on-failure {}; fi", make_arguments(args)).unwrap();
                continue;
            }
            let prefix = if backend == "makefile" {
                "PREFIX=/usr prefix=/usr "
            } else {
                ""
            };
            writeln!(
                rules,
                "\tdh_auto_{phase} {option} -- {prefix}{}",
                make_arguments(args)
            )
            .unwrap();
        }
    }
    rules.push_str("\noverride_dh_auto_install:\n");
    for (option, (stage, _)) in options.iter().zip(&stages) {
        let prefix = if backend == "makefile" {
            "PREFIX=/usr prefix=/usr "
        } else {
            ""
        };
        writeln!(
            rules,
            "\tdh_auto_install {option} --destdir={} -- {prefix}{}",
            stage,
            make_arguments(&recipe.overrides.install)
        )
        .unwrap();
    }
    if stages.iter().any(|(_, names)| !names.is_empty()) {
        rules.push_str("\noverride_dh_install:\n");
        for (stage, names) in &stages {
            for name in names {
                writeln!(rules, "\tdh_install -p{name} --sourcedir={stage}").unwrap();
            }
        }
        rules.push_str("\noverride_dh_missing:\n");
        for (stage, names) in &stages {
            if !names.is_empty() {
                writeln!(rules, "\tdh_missing --sourcedir={stage} --fail-missing").unwrap();
            }
        }
    }
    Ok(rules)
}
