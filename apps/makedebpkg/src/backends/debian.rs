// SPDX-License-Identifier: GPL-3.0-or-later

//! Native binary package execution. The caller supplies an isolated build user.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;

use rust_i18n::t;

use crate::packaging::GeneratedPackaging;
use crate::sources::PreparedRecipe;

#[derive(Debug)]
pub struct Artifacts {
    pub packages: Vec<PathBuf>,
    pub debug_packages: Vec<PathBuf>,
}

/// Execute inside the target session as an unprivileged user. This does not
/// install build dependencies, create a chroot or publish into a user output dir.
pub fn build(
    prepared: &PreparedRecipe,
    packaging: &GeneratedPackaging,
    jobs: usize,
) -> Result<Artifacts, String> {
    if rustix::process::geteuid().is_root() {
        return Err(t!("build.root").into_owned());
    }
    if jobs == 0 {
        return Err(t!("build.jobs").into_owned());
    }
    let jobs = prepared.recipe.build_jobs(jobs)?;
    if packaging.directory != prepared.source.directory.join("debian") {
        return Err(t!("build.packaging").into_owned());
    }
    let status = native("dpkg-buildpackage")
        .args(["-b", "-us", "-uc"])
        .arg(format!("-j{jobs}"))
        .current_dir(&prepared.source.directory)
        .env("HOME", &prepared.root)
        .env("DEB_BUILD_OPTIONS", format!("parallel={jobs}"))
        .env("CARGO_BUILD_JOBS", jobs.to_string())
        .status()
        .map_err(|error| t!("build.start", error = error).into_owned())?;
    if !status.success() {
        return Err(t!("build.failed", status = status).into_owned());
    }
    let architecture = if packaging.architecture == "all" {
        "all".to_string()
    } else {
        let output = native("dpkg")
            .arg("--print-architecture")
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(t!("build.architecture").into_owned());
        }
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    };
    collect(&prepared.root, packaging, &architecture, None)
}

/// Inspect native package metadata; `chroot` selects the target's dpkg-deb.
pub fn collect(
    root: &std::path::Path,
    packaging: &GeneratedPackaging,
    architecture: &str,
    chroot: Option<&std::path::Path>,
) -> Result<Artifacts, String> {
    let architecture = if packaging.architecture == "all" {
        "all"
    } else {
        architecture
    };
    let required: BTreeSet<_> = packaging.binaries.iter().cloned().collect();
    let expected: BTreeSet<_> = required
        .iter()
        .chain(&packaging.optional_binaries)
        .cloned()
        .collect();
    let mut found = BTreeMap::new();
    let mut debug_packages = Vec::new();
    for entry in std::fs::read_dir(root).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if !path
            .extension()
            .is_some_and(|ext| ext == "deb" || ext == "ddeb")
        {
            continue;
        }
        if !path
            .symlink_metadata()
            .map_err(|e| e.to_string())?
            .file_type()
            .is_file()
        {
            return Err(t!("build.artifact", path = path.display()).into_owned());
        }
        let mut command = if let Some(chroot) = chroot {
            let mut command = native("chroot");
            command.arg(chroot).arg("/usr/bin/dpkg-deb");
            command
        } else {
            native("dpkg-deb")
        };
        let inspected = if let Some(chroot) = chroot {
            std::path::Path::new("/").join(path.strip_prefix(chroot).map_err(|e| e.to_string())?)
        } else {
            path.clone()
        };
        let output = command
            .arg("--field")
            .arg(&inspected)
            .args(["Package", "Version", "Architecture", "Source"])
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(t!("build.artifact", path = path.display()).into_owned());
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let fields: BTreeMap<_, _> = text
            .lines()
            .filter_map(|line| line.split_once(':'))
            .map(|(key, value)| (key, value.trim()))
            .collect();
        let Some(name) = fields.get("Package") else {
            return Err(t!("build.artifact", path = path.display()).into_owned());
        };
        if path
            .file_name()
            .and_then(|file| file.to_str())
            .and_then(|file| file.split_once('_'))
            .map(|(name, _)| name)
            != Some(*name)
        {
            return Err(t!("build.artifact", path = path.display()).into_owned());
        }
        let declared_name =
            if packaging.binary_architectures.contains_key(*name) || expected.contains(*name) {
                *name
            } else {
                name.strip_suffix("-dbgsym").unwrap_or(name)
            };
        let package_architecture = if packaging
            .binary_architectures
            .get(declared_name)
            .is_some_and(|architecture| architecture == "all")
        {
            "all"
        } else {
            architecture
        };
        if fields.get("Version") != Some(&packaging.version.as_str())
            || fields.get("Architecture") != Some(&package_architecture)
        {
            return Err(t!("build.artifact", path = path.display()).into_owned());
        }
        let source = fields.get("Source").copied().unwrap_or(name);
        if source != packaging.source_name
            && source != format!("{} ({})", packaging.source_name, packaging.version)
        {
            return Err(t!("build.artifact", path = path.display()).into_owned());
        }
        if expected.contains(*name)
            || (packaging.discover_binaries && packaging.binary_architectures.contains_key(*name))
        {
            if found.insert(name.to_string(), path.clone()).is_some() {
                return Err(t!("build.artifact", path = path.display()).into_owned());
            }
        } else if name.strip_suffix("-dbgsym").is_some_and(|base| {
            expected.contains(base)
                || (packaging.discover_binaries
                    && packaging.binary_architectures.contains_key(base))
        }) {
            debug_packages.push(path);
        } else if !packaging.binary_architectures.contains_key(declared_name) {
            return Err(t!("build.artifact", path = path.display()).into_owned());
        }
    }
    if found.is_empty() || required.iter().any(|name| !found.contains_key(name)) {
        return Err(t!("build.missing").into_owned());
    }
    debug_packages.sort();
    Ok(Artifacts {
        packages: if packaging.discover_binaries {
            found.into_values().collect()
        } else {
            packaging
                .binaries
                .iter()
                .chain(&packaging.optional_binaries)
                .filter_map(|name| found.get(name).cloned())
                .collect()
        },
        debug_packages,
    })
}

fn native(program: &str) -> Command {
    let mut command = Command::new(program);
    command.env_clear();
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    command
        .env("LC_ALL", "C.UTF-8")
        .env("DEBIAN_FRONTEND", "noninteractive");
    command
}
