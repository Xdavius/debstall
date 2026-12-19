// SPDX-License-Identifier: GPL-3.0-or-later

//! Acquire translator-provided source descriptions with the normal build isolation.

use crate::{
    cache::{Cache, CachePolicy, Status},
    sources::InputRecord,
    translator::{TranslatedSource, Translation},
};
use rust_i18n::t;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path},
    time::SystemTime,
};

fn filename(name: &str) -> bool {
    !name.is_empty()
        && !matches!(name, "." | "..")
        && !name.contains('/')
        && !name.chars().any(char::is_control)
}

fn relative(path: &str) -> bool {
    !path.is_empty()
        && !path.chars().any(char::is_control)
        && Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

pub(crate) fn validate(translation: &Translation) -> Result<(), String> {
    if !crate::translator::valid_format(&translation.format) || translation.format == "debscript" {
        return Err(t!("translator.protocol", format = &translation.format).into_owned());
    }
    for location in &translation.local_sources {
        if !relative(location) {
            return Err(t!("translator.source_path").into_owned());
        }
    }
    for source in &translation.sources {
        match source {
            TranslatedSource::Git { directory } => {
                if !filename(directory) {
                    return Err(t!("translator.source_path").into_owned());
                }
            }
            TranslatedSource::File {
                location,
                filename: name,
                extract_to,
                sha256,
                sha512,
                ..
            } => {
                if !filename(name)
                    || extract_to.as_deref().is_some_and(|name| !filename(name))
                    || !(location.starts_with("https://")
                        && location.len() > 8
                        && !location.chars().any(char::is_control)
                        || relative(location)
                            && !location.contains("://")
                            && translation.local_sources.contains(location))
                    || [(sha256, 64), (sha512, 128)].iter().any(|(sum, length)| {
                        sum.as_deref().is_some_and(|value| {
                            value.len() != *length
                                || !value.bytes().all(|byte| byte.is_ascii_hexdigit())
                        })
                    })
                {
                    return Err(t!("translator.source_path").into_owned());
                }
            }
        }
    }
    if let Some(value) = &translation.kernel_constraint {
        let relation = crate::dependencies::Relation::parse("kernel", &format!("kernel{value}"))?;
        if relation.alternatives.len() != 1 || relation.alternatives[0].constraint.is_none() {
            return Err(t!("translator.kernel_constraint").into_owned());
        }
    }
    Ok(())
}

pub(crate) fn check_kernel(root: &Path, translation: &Translation) -> Result<(), String> {
    let Some(value) = &translation.kernel_constraint else {
        return Ok(());
    };
    let relation = crate::dependencies::Relation::parse("kernel", &format!("kernel{value}"))?;
    let (operator, version) = relation.alternatives[0]
        .constraint
        .as_ref()
        .ok_or_else(|| t!("translator.kernel_constraint").into_owned())?;
    let output = crate::engine::target(root, "/usr/bin/uname")
        .arg("-r")
        .stdout(std::process::Stdio::piped())
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(t!("translator.kernel_constraint").into_owned());
    }
    let kernel = String::from_utf8(output.stdout).map_err(|error| error.to_string())?;
    let status = crate::engine::target(root, "/usr/bin/dpkg")
        .args([
            "--compare-versions",
            kernel.trim(),
            &operator.to_string(),
            version,
        ])
        .status()
        .map_err(|error| error.to_string())?;
    if !status.success() {
        return Err(t!(
            "translator.kernel_incompatible",
            kernel = kernel.trim(),
            constraint = value
        )
        .into_owned());
    }
    Ok(())
}

pub(crate) fn acquire(
    root: &Path,
    directory: &str,
    uid: &str,
    translation: &Translation,
    inputs: &[InputRecord],
    policy: &CachePolicy,
) -> Result<(), String> {
    validate(translation)?;
    let bundle = root.join(directory.trim_start_matches('/'));
    fs::create_dir_all(bundle.join("downloads")).map_err(|error| error.to_string())?;
    let mut names = BTreeSet::new();
    let mut has_git = false;
    for (index, source) in translation.sources.iter().enumerate() {
        let TranslatedSource::File {
            location,
            filename: name,
            sha256,
            sha512,
            ..
        } = source
        else {
            if let TranslatedSource::Git {
                directory: checkout,
            } = source
            {
                if !names.insert(checkout.clone())
                    || !bundle
                        .join("source/src")
                        .join(checkout)
                        .join(".git")
                        .is_dir()
                {
                    return Err(t!("translator.git_missing", name = checkout).into_owned());
                }
                has_git = true;
            }
            continue;
        };
        if !names.insert(name.clone()) {
            return Err(t!("translator.source_duplicate", name = name).into_owned());
        }
        let destination = bundle.join(format!("downloads/{index}.input"));
        if location.starts_with("https://") {
            let identity = sha256
                .iter()
                .chain(sha512)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
            let identity = if identity.is_empty() {
                "SKIP"
            } else {
                &identity
            };
            let key = format!(
                "{:x}",
                Sha256::digest(format!("{location}\n{identity}").as_bytes())
            );
            let cache = root
                .join("sources-cache")
                .join(format!("{}-{key}", translation.format));
            fs::create_dir_all(&cache).map_err(|error| error.to_string())?;
            let cached = cache.join("source");
            let state = Cache::new(cache.clone());
            let valid = verified_cache(&cache, sha256.as_deref(), sha512.as_deref(), policy)?;
            if !valid {
                let temporary =
                    tempfile::NamedTempFile::new_in(&cache).map_err(|error| error.to_string())?;
                let path = format!(
                    "/{}",
                    temporary
                        .path()
                        .strip_prefix(root)
                        .map_err(|error| error.to_string())?
                        .display()
                );
                crate::sources_debian::download(root, location, &path)?;
                verify_checksums(temporary.path(), sha256.as_deref(), sha512.as_deref())?;
                temporary
                    .persist(&cached)
                    .map_err(|error| error.to_string())?;
                fs::write(cache.join("source.sha256"), crate::output::digest(&cached)?)
                    .map_err(|error| error.to_string())?;
                state.record_success("source", SystemTime::now())?;
            }
            crate::output::snapshot(&cached, &destination)?;
        } else {
            let input = inputs
                .iter()
                .find(|input| input.field == "translator.source" && input.declared == *location)
                .ok_or_else(|| t!("translator.snapshot_missing", name = location).into_owned())?;
            let path = bundle.join(&input.snapshot);
            crate::sources::verify_file_sha256(&path, &input.sha256)?;
            crate::output::snapshot(&path, &destination)?;
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&destination, fs::Permissions::from_mode(input.mode & 0o777))
                .map_err(|error| error.to_string())?;
        }
        verify_checksums(&destination, sha256.as_deref(), sha512.as_deref())?;
    }
    crate::engine::checked(crate::engine::target(root, "/usr/bin/chown").args([
        "-R",
        &format!("{uid}:65534"),
        directory,
    ]))?;
    if has_git {
        crate::git_lfs::hydrate(root, &bundle.join("source"), directory, uid)?;
    }
    if translation
        .sources
        .iter()
        .any(|source| matches!(source, TranslatedSource::File { .. }))
    {
        crate::target_worker::execute(
            root,
            uid,
            directory,
            crate::target_worker::Task::ExtractSources(translation.clone()),
        )?;
    }
    Ok(())
}

pub(crate) fn extract(directory: &Path, translation: &Translation) -> Result<(), String> {
    use std::process::Command;
    validate(translation)?;
    let source = directory.join("source/src");
    for (index, input) in translation.sources.iter().enumerate() {
        let TranslatedSource::File {
            filename,
            extract,
            extract_to,
            ..
        } = input
        else {
            continue;
        };
        let downloaded = directory.join(format!("downloads/{index}.input"));
        let file = source.join(filename);
        crate::engine::checked(Command::new("cp").arg("--").arg(downloaded).arg(&file))?;
        if !extract {
            continue;
        }
        let staging = directory.join("source").join(format!("extract-{index}"));
        fs::create_dir(&staging).map_err(|error| error.to_string())?;
        crate::engine::checked(
            Command::new("bsdtar")
                .args(["--no-same-owner", "-xf"])
                .arg(&file)
                .arg("-C")
                .arg(&staging),
        )?;
        if let Some(name) = extract_to {
            let entries = fs::read_dir(&staging)
                .map_err(|error| error.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| error.to_string())?;
            let origin = if entries.len() == 1 {
                entries[0].path()
            } else {
                staging.clone()
            };
            // Use mv's native replacement semantics for existing directories.
            crate::engine::checked(
                Command::new("mv")
                    .arg("--")
                    .arg(origin)
                    .arg(source.join(name)),
            )?;
        } else {
            crate::engine::checked(
                Command::new("cp")
                    .args(["-a", "--"])
                    .arg(staging.join("."))
                    .arg(&source),
            )?;
        }
        if staging.exists() {
            fs::remove_dir_all(staging).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

pub fn verify_checksums(
    path: &Path,
    sha256: Option<&str>,
    sha512: Option<&str>,
) -> Result<(), String> {
    if let Some(expected) = sha256 {
        crate::sources::verify_file_sha256(path, expected)?;
    }
    if let Some(expected) = sha512 {
        crate::checksums::verify_file_sha512(path, expected)?;
    }
    Ok(())
}

fn verified_cache(
    cache: &Path,
    sha256: Option<&str>,
    sha512: Option<&str>,
    policy: &CachePolicy,
) -> Result<bool, String> {
    let source = cache.join("source");
    if sha256.is_some() || sha512.is_some() {
        return Ok(verify_checksums(&source, sha256, sha512).is_ok());
    }
    let state = Cache::new(cache.into());
    Ok(
        state.status_at("source", policy, SystemTime::now())? == Status::Fresh
            && fs::read_to_string(cache.join("source.sha256"))
                .is_ok_and(|hash| crate::sources::verify_file_sha256(&source, &hash).is_ok()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Sha512;

    #[test]
    #[ignore = "requires bsdtar"]
    fn extracts_translated_sources_and_renames_the_enclosing_directory() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path();
        fs::create_dir_all(directory.join("source/src")).unwrap();
        fs::create_dir(directory.join("downloads")).unwrap();
        fs::create_dir_all(directory.join("fixture/enclosing")).unwrap();
        fs::write(directory.join("fixture/enclosing/.hidden"), "archive data").unwrap();
        crate::engine::checked(
            std::process::Command::new("bsdtar")
                .arg("-cf")
                .arg(directory.join("downloads/0.input"))
                .arg("-C")
                .arg(directory.join("fixture"))
                .arg("enclosing"),
        )
        .unwrap();
        fs::write(directory.join("downloads/1.input"), "plain data").unwrap();
        let translation = Translation {
            format: "custom".into(),
            state: serde_json::Value::Null,
            local_sources: vec!["archive.tar".into(), "plain.txt".into()],
            architectures: Default::default(),
            autodepends: Default::default(),
            sources: vec![
                TranslatedSource::File {
                    location: "archive.tar".into(),
                    filename: "archive.tar".into(),
                    extract: true,
                    extract_to: Some("selected".into()),
                    sha256: None,
                    sha512: None,
                },
                TranslatedSource::File {
                    location: "plain.txt".into(),
                    filename: "plain.txt".into(),
                    extract: false,
                    extract_to: None,
                    sha256: None,
                    sha512: None,
                },
            ],
            kernel_constraint: None,
        };
        extract(directory, &translation).unwrap();
        assert_eq!(
            fs::read_to_string(directory.join("source/src/selected/.hidden")).unwrap(),
            "archive data"
        );
        assert_eq!(
            fs::read_to_string(directory.join("source/src/plain.txt")).unwrap(),
            "plain data"
        );
        assert!(!directory.join("source/extract-0").exists());
    }

    #[test]
    fn both_checksums_are_verified_for_pinned_files() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let payload = b"verified bytes";
        fs::write(root.join("source"), payload).unwrap();
        let sha256 = format!("{:x}", Sha256::digest(payload));
        let sha512 = format!("{:x}", Sha512::digest(payload));
        let policy = CachePolicy::default();
        assert!(verified_cache(root, Some(&sha256), Some(&sha512), &policy).unwrap());
        assert!(!verified_cache(root, Some(&"0".repeat(64)), Some(&sha512), &policy).unwrap());
        assert!(verified_cache(root, None, Some(&sha512), &policy).unwrap());
        fs::write(root.join("source"), b"corrupt").unwrap();
        assert!(!verified_cache(root, None, Some(&sha512), &policy).unwrap());
    }

    #[test]
    fn mutable_sources_follow_ttl_refresh_and_integrity() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        fs::write(root.join("source"), b"verified bytes").unwrap();
        let hash = crate::output::digest(&root.join("source")).unwrap();
        fs::write(root.join("source.sha256"), &hash).unwrap();
        let cache = Cache::new(root.into());
        let policy = CachePolicy::default();
        let now = SystemTime::now();
        cache
            .record_success("source", now - std::time::Duration::from_secs(3600))
            .unwrap();
        assert!(verified_cache(root, None, None, &policy).unwrap());
        assert_eq!(
            cache
                .status_at(
                    "source",
                    &policy,
                    now + policy.ttl - std::time::Duration::from_secs(3600)
                )
                .unwrap(),
            Status::Expired
        );
        let expired = CachePolicy {
            ttl: std::time::Duration::ZERO,
            force_refresh: false,
        };
        assert!(!verified_cache(root, None, None, &expired).unwrap());
        let refresh = CachePolicy {
            force_refresh: true,
            ..policy
        };
        assert!(!verified_cache(root, None, None, &refresh).unwrap());
        assert!(verified_cache(root, Some(&hash), None, &expired).unwrap());
        fs::write(root.join("source"), b"corrupted bytes").unwrap();
        assert!(!verified_cache(root, None, None, &policy).unwrap());
        assert!(!verified_cache(root, Some(&hash), None, &policy).unwrap());
    }
}
