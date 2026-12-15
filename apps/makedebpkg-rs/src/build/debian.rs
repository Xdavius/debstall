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
    if packaging.directory != prepared.source.directory.join("debian") {
        return Err(t!("build.packaging").into_owned());
    }
    let status = native("dpkg-buildpackage")
        .args(["-b", "-us", "-uc"])
        .arg(format!("-j{jobs}"))
        .current_dir(&prepared.source.directory)
        .env("HOME", &prepared.root)
        .env("DEB_BUILD_OPTIONS", format!("parallel={jobs}"))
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
    let expected: BTreeSet<_> = packaging.binaries.iter().cloned().collect();
    let mut found = BTreeMap::new();
    let mut debug_packages = Vec::new();
    for entry in std::fs::read_dir(&prepared.root).map_err(|e| e.to_string())? {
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
        let output = native("dpkg-deb")
            .arg("--field")
            .arg(&path)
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
        if fields.get("Version") != Some(&packaging.version.as_str())
            || fields.get("Architecture") != Some(&architecture.as_str())
        {
            return Err(t!("build.artifact", path = path.display()).into_owned());
        }
        let source = fields.get("Source").copied().unwrap_or(name);
        if source != packaging.source_name
            && source != format!("{} ({})", packaging.source_name, packaging.version)
        {
            return Err(t!("build.artifact", path = path.display()).into_owned());
        }
        if expected.contains(*name) {
            if found.insert(name.to_string(), path.clone()).is_some() {
                return Err(t!("build.artifact", path = path.display()).into_owned());
            }
        } else if name
            .strip_suffix("-dbgsym")
            .is_some_and(|base| expected.contains(base))
        {
            debug_packages.push(path);
        } else {
            return Err(t!("build.artifact", path = path.display()).into_owned());
        }
    }
    if found.keys().cloned().collect::<BTreeSet<_>>() != expected {
        return Err(t!("build.missing").into_owned());
    }
    debug_packages.sort();
    Ok(Artifacts {
        packages: packaging
            .binaries
            .iter()
            .map(|name| found[name].clone())
            .collect(),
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
