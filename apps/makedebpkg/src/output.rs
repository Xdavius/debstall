// SPDX-License-Identifier: GPL-3.0-or-later

//! Publish a complete invocation by a single rename without replacement.

use rust_i18n::t;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub file: String,
    pub sha256: String,
    pub debug: bool,
}

/// Copy a build output through an O_NOFOLLOW descriptor into a new root-owned
/// file. A build process cannot redirect the control process through a symlink.
pub fn snapshot(source: &Path, destination: &Path) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut input = fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(source)
        .map_err(|e| e.to_string())?;
    if !input.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err(t!("engine.output_invalid").into_owned());
    }
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(destination)
        .map_err(|e| e.to_string())?;
    std::io::copy(&mut input, &mut output).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn digest(path: &Path) -> Result<String, String> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(path)
        .map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err(t!("engine.output_invalid").into_owned());
    }
    let mut digest = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

pub fn publish(groups: &[PathBuf], output: &Path) -> Result<Vec<PathBuf>, String> {
    publish_checked(groups, output, || Ok(()))
}

pub fn publish_checked(
    groups: &[PathBuf],
    output: &Path,
    check: impl Fn() -> Result<(), String>,
) -> Result<Vec<PathBuf>, String> {
    fs::create_dir_all(output).map_err(|e| e.to_string())?;
    let output = output.canonicalize().map_err(|e| e.to_string())?;
    let pending = tempfile::Builder::new()
        .prefix(".pending-")
        .tempdir_in(&output)
        .map_err(|e| e.to_string())?;
    let mut names = BTreeMap::<String, (String, bool)>::new();
    for group in groups {
        check()?;
        let records: Vec<Record> = serde_json::from_slice(
            &fs::read(group.join("artifacts.json")).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        if records.is_empty() {
            return Err(t!("engine.output_invalid").into_owned());
        }
        for record in records {
            check()?;
            let path = Path::new(&record.file);
            if path.components().count() != 1
                || path.file_name().and_then(|n| n.to_str()) != Some(&record.file)
                || !matches!(
                    path.extension().and_then(|e| e.to_str()),
                    Some("deb" | "ddeb")
                )
            {
                return Err(t!("engine.output_invalid").into_owned());
            }
            let source = group.join(&record.file);
            if digest(&source)? != record.sha256 {
                return Err(t!("engine.output_invalid").into_owned());
            }
            if let Some(previous) = names.get(&record.file) {
                if previous != &(record.sha256, record.debug) {
                    return Err(t!("engine.output_conflict", name = record.file).into_owned());
                }
                continue;
            }
            snapshot(&source, &pending.path().join(&record.file))?;
            if digest(&pending.path().join(&record.file))? != record.sha256 {
                return Err(t!("engine.output_invalid").into_owned());
            }
            names.insert(record.file, (record.sha256, record.debug));
        }
    }
    fs::write(
        pending.path().join("artifacts.json"),
        serde_json::to_vec_pretty(&names).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let suffix = pending
        .path()
        .file_name()
        .expect("temporary name")
        .to_string_lossy()
        .replace(".pending-", "build-");
    let destination = output.join(suffix);
    check()?;
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        pending.path(),
        rustix::fs::CWD,
        &destination,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(|e| e.to_string())?;
    Ok(names
        .into_iter()
        .filter(|(_, (_, debug))| !debug)
        .map(|(name, _)| destination.join(name))
        .collect())
}

pub fn print_paths(paths: &[PathBuf], nul: bool) -> Result<(), String> {
    use std::os::unix::ffi::OsStrExt;
    let mut stdout = std::io::stdout().lock();
    for path in paths {
        stdout
            .write_all(path.as_os_str().as_bytes())
            .and_then(|_| stdout.write_all(if nul { b"\0" } else { b"\n" }))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
