// SPDX-License-Identifier: GPL-3.0-or-later

//! Run legacy pacscripts with Bash in the build environment.

use rust_i18n::t;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Keep imperative recipes out of the declarative parser. Shared-session
/// execution needs its own worker; the standalone adapter creates a chroot.
pub(crate) fn check_shared_prerequisite(path: &Path) -> Result<(), String> {
    Err(t!("engine.unsupported", path = path.display()).into_owned())
}

/// Transitional imperative backend: retain the audited Bash batch worker.
/// No pacscript is sourced by this process or by a host metadata inspection.
pub fn build(
    paths: &[PathBuf],
    config: &crate::config::Config,
    output: &Path,
) -> Result<Vec<PathBuf>, String> {
    use std::os::unix::ffi::OsStrExt;
    if paths.iter().any(|path| {
        path.extension()
            .is_none_or(|extension| extension != "pacscript")
    }) || !config.selected_packages.is_empty()
        || config.lintian
        || config.cache_explicit
        || config.backports
        || config.refresh
        || config.cache_ttl_hours.is_some()
        || config.architectures.len() > 1
        || config.default_architectures.len() > 1
    {
        return Err(t!("pacscript.adapter_scope").into_owned());
    }
    let staging = tempfile::Builder::new()
        .prefix("makedebpkg-rs-pacscript-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let manifest = staging.path().join("recipes");
    let mut names = String::new();
    for path in paths {
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        let name = path
            .to_str()
            .filter(|name| !name.chars().any(char::is_control))
            .ok_or_else(|| t!("pacscript.adapter_scope").into_owned())?;
        names.push_str(name);
        names.push('\n');
    }
    fs::write(&manifest, names).map_err(|e| e.to_string())?;
    let archives = staging.path().join("archives");
    fs::create_dir(&archives).map_err(|e| e.to_string())?;
    let mut command = Command::new("makedebpkg");
    command
        .arg("--batch")
        .arg(manifest)
        .arg("--output")
        .arg(&archives)
        .arg("--print0");
    if let Some(suite) = config.suite.as_ref().or(config.default_suite.as_ref()) {
        command.args(["--suite", suite]);
    }
    if let Some(architecture) = config
        .architectures
        .first()
        .or(config.default_architectures.first())
    {
        command.args(["--arch", architecture]);
    }
    let result = crate::process::paths(&mut command)?;
    if !result.status.success() {
        return Err(t!("engine.command", status = result.status).into_owned());
    }
    if !result.stdout.ends_with(&[0]) {
        return Err(t!("engine.output_invalid").into_owned());
    }
    let group = staging.path().join("verified");
    fs::create_dir(&group).map_err(|e| e.to_string())?;
    let mut records = Vec::new();
    for bytes in result
        .stdout
        .split(|byte| *byte == 0)
        .filter(|bytes| !bytes.is_empty())
    {
        let path = PathBuf::from(std::ffi::OsStr::from_bytes(bytes));
        if !path.starts_with(&archives)
            || !path
                .canonicalize()
                .map_err(|e| e.to_string())?
                .starts_with(&archives)
            || path.extension().is_none_or(|extension| extension != "deb")
        {
            return Err(t!("engine.output_invalid").into_owned());
        }
        let file = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| t!("engine.output_invalid").into_owned())?;
        let destination = group.join(file);
        crate::output::snapshot(&path, &destination)?;
        records.push(crate::output::Record {
            file: file.into(),
            sha256: crate::output::digest(&destination)?,
            debug: file.contains("-dbgsym_"),
        });
    }
    fs::write(
        group.join("artifacts.json"),
        serde_json::to_vec(&records).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    crate::output::publish(&[group], output)
}
