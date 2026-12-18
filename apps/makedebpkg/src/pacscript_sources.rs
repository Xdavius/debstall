// SPDX-License-Identifier: GPL-3.0-or-later

//! Acquire and verify PAC inputs, then extract them as the target build user.

use crate::{
    debscript::Recipe,
    pacscript::{SourceChecksums, quote, values},
};
use rust_i18n::t;
use std::path::Path;

pub(crate) fn source_parts(source: &str) -> Result<(Option<&str>, &str), String> {
    let (rename, location) = source
        .split_once("::")
        .map_or((None, source), |(a, b)| (Some(a), b));
    if let Some(rename) = rename {
        for name in rename.split('@').filter(|s| !s.is_empty()) {
            filename(name)?;
        }
    }
    if crate::pacscript_git::parse(rename, location)?.is_some() {
        return Ok((rename, location));
    }
    if location.starts_with("https://") {
        return Ok((rename, location));
    }
    if location.contains("://") || location.contains('#') {
        return Err(t!("pacscript.source_transport", value = location).into_owned());
    }
    if std::path::Path::new(location)
        .components()
        .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err(t!("pacscript.source_path").into_owned());
    }
    Ok((rename, location))
}
pub(crate) fn filename(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.chars().any(|c| c.is_control())
    {
        return Err(t!("pacscript.source_filename").into_owned());
    }
    Ok(())
}

/// Download verified inputs outside the build user's permissions, then extract
/// with Debian libarchive as the isolated build user. Never unpack on the host.
#[allow(clippy::too_many_arguments)]
pub(crate) fn acquire(
    root: &Path,
    directory: &str,
    uid: &str,
    recipe: &Recipe,
    inputs: &[crate::sources::InputRecord],
    architecture: &str,
    suite: &str,
    policy: &crate::cache::CachePolicy,
) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    use std::{fs, process::Command};
    let program = recipe.pacscript.as_ref().unwrap();
    let bundle = root.join(directory.trim_start_matches('/'));
    fs::create_dir_all(bundle.join("downloads")).map_err(|e| e.to_string())?;
    let mut script = String::from("set -eu\ncd \"$1/source/src\"\n");
    let mut names = std::collections::BTreeSet::new();
    for (index, (source, sums)) in program
        .sources(Some(architecture), Some(suite))?
        .iter()
        .enumerate()
    {
        let (rename, location) = source_parts(source)?;
        if let Some(input) = crate::pacscript_git::parse(rename, location)? {
            if !names.insert(input.directory.clone()) {
                return Err(t!("pacscript.source_duplicate", value = input.directory).into_owned());
            }
            if !bundle
                .join("source/src")
                .join(&input.directory)
                .join(".git")
                .is_dir()
            {
                return Err(t!("pacscript.git_missing").into_owned());
            }
            continue;
        }
        let remote_name = location
            .rsplit('/')
            .next()
            .unwrap_or("")
            .split('?')
            .next()
            .unwrap_or("");
        let (download_name, extract_name) = match rename {
            Some(rename) => match rename.split_once('@') {
                Some((file, dest)) => {
                    (if file.is_empty() { remote_name } else { file }, Some(dest))
                }
                None => (rename, None),
            },
            None => (remote_name, None),
        };
        filename(download_name)?;
        if !names.insert(download_name.to_string()) {
            return Err(t!("pacscript.source_duplicate", value = download_name).into_owned());
        }
        let destination = bundle.join(format!("downloads/{index}.input"));
        if location.starts_with("https://") {
            let pins = sums.pinned().collect::<Vec<_>>();
            let identity = if pins.is_empty() {
                "SKIP".to_owned()
            } else {
                pins.join("\n")
            };
            let key = format!(
                "{:x}",
                Sha256::digest(format!("{location}\n{identity}").as_bytes())
            );
            let cache = root.join("sources-cache").join(format!("pacscript-{key}"));
            fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
            let cached = cache.join("source");
            let state = crate::cache::Cache::new(cache.clone());
            let valid = verified_cache(&cache, sums, policy)?;
            if !valid {
                let temporary =
                    tempfile::NamedTempFile::new_in(&cache).map_err(|e| e.to_string())?;
                let path = format!(
                    "/{}",
                    temporary
                        .path()
                        .strip_prefix(root)
                        .map_err(|e| e.to_string())?
                        .display()
                );
                crate::engine::checked(Command::new("chroot").arg(root).args([
                    "/usr/bin/curl",
                    "--fail",
                    "--location",
                    "--proto",
                    "=https",
                    "--proto-redir",
                    "=https",
                    "--output",
                    &path,
                    location,
                ]))?;
                verify_checksums(temporary.path(), sums)?;
                temporary.persist(&cached).map_err(|e| e.to_string())?;
                fs::write(cache.join("source.sha256"), crate::output::digest(&cached)?)
                    .map_err(|e| e.to_string())?;
                state.record_success("source", std::time::SystemTime::now())?;
            }
            crate::output::snapshot(&cached, &destination)?;
        } else {
            let input = inputs
                .iter()
                .find(|i| i.field == "pacscript.source" && i.declared == location)
                .ok_or_else(|| t!("pacscript.snapshot_missing").into_owned())?;
            let path = bundle.join(&input.snapshot);
            crate::sources::verify_file_sha256(&path, &input.sha256)?;
            crate::output::snapshot(&path, &destination)?;
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&destination, fs::Permissions::from_mode(input.mode & 0o777))
                .map_err(|e| e.to_string())?;
        }
        verify_checksums(&destination, sums)?;
        let downloaded = format!("{directory}/downloads/{index}.input");
        script.push_str(&format!(
            "cp -- {} {}\n",
            quote(&downloaded),
            quote(download_name)
        ));
        let noextract = values(program.globals(), "noextract").contains(&download_name.to_owned());
        let archive = [
            ".tar", ".tar.gz", ".tgz", ".tar.xz", ".tar.bz2", ".tar.zst", ".zip",
        ]
        .iter()
        .any(|suffix| download_name.ends_with(suffix));
        if archive && !noextract {
            // A private extraction directory also keeps @rename unambiguous.
            let staging = format!("../extract-{index}");
            script.push_str(&format!(
                "mkdir -- {}\nbsdtar --no-same-owner -xf {} -C {}\n",
                quote(&staging),
                quote(download_name),
                quote(&staging)
            ));
            if let Some(name) = extract_name {
                filename(name)?;
                script.push_str(&format!("set -- {}/* {}/.[!.]* {}/..?*\n_makedebpkg_count=0\nfor _makedebpkg_path do if [ -e \"$_makedebpkg_path\" ] || [ -L \"$_makedebpkg_path\" ]; then _makedebpkg_count=$((_makedebpkg_count+1)); _makedebpkg_only=$_makedebpkg_path; fi; done\nif [ \"$_makedebpkg_count\" -eq 1 ]; then mv -- \"$_makedebpkg_only\" {}; else mv -- {} {}; fi\n", quote(&staging), quote(&staging), quote(&staging), quote(name), quote(&staging), quote(name)));
            } else {
                script.push_str(&format!("cp -a -- {}/. .\n", quote(&staging)));
            }
            script.push_str(&format!("rm -rf -- {}\n", quote(&staging)));
        }
    }
    crate::engine::checked(Command::new("chroot").arg(root).args([
        "/usr/bin/chown",
        "-R",
        &format!("{uid}:65534"),
        directory,
    ]))?;
    crate::pacscript_lfs::hydrate(root, &bundle.join("source"), directory, uid)?;
    crate::engine::checked(&mut crate::engine::unprivileged(
        root,
        uid,
        directory,
        &script,
        &[],
    ))
}

fn verify_checksums(path: &Path, sums: &SourceChecksums) -> Result<(), String> {
    if let Some(expected) = sums.sha256.as_deref().filter(|sum| *sum != "SKIP") {
        crate::checksums::verify_file_sha256(path, expected)?;
    }
    if let Some(expected) = sums.sha512.as_deref().filter(|sum| *sum != "SKIP") {
        crate::checksums::verify_file_sha512(path, expected)?;
    }
    Ok(())
}

fn verified_cache(
    cache: &Path,
    expected: &SourceChecksums,
    policy: &crate::cache::CachePolicy,
) -> Result<bool, String> {
    let source = cache.join("source");
    if expected.pinned().next().is_some() {
        return Ok(verify_checksums(&source, expected).is_ok());
    }
    let state = crate::cache::Cache::new(cache.into());
    Ok(
        state.status_at("source", policy, std::time::SystemTime::now())?
            == crate::cache::Status::Fresh
            && std::fs::read_to_string(cache.join("source.sha256"))
                .is_ok_and(|hash| crate::sources::verify_file_sha256(&source, &hash).is_ok()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sha512_and_sha256_are_both_verified_for_pinned_files() {
        use sha2::{Digest, Sha256, Sha512};
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let source = root.join("source");
        let payload = b"verified bytes";
        std::fs::write(&source, payload).unwrap();
        let mut sums = SourceChecksums {
            sha256: Some(format!("{:x}", Sha256::digest(payload))),
            sha512: Some(format!("{:x}", Sha512::digest(payload))),
        };
        let policy = crate::cache::CachePolicy::default();
        assert!(verified_cache(root, &sums, &policy).unwrap());
        sums.sha256 = Some("0".repeat(64));
        assert!(!verified_cache(root, &sums, &policy).unwrap());
        sums.sha256 = None;
        assert!(verified_cache(root, &sums, &policy).unwrap());
        std::fs::write(&source, b"corrupt").unwrap();
        assert!(!verified_cache(root, &sums, &policy).unwrap());
    }

    #[test]
    fn mutable_sources_follow_ttl_refresh_and_integrity_without_renewing_reads() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        std::fs::write(root.join("source"), b"verified bytes").unwrap();
        let hash = crate::output::digest(&root.join("source")).unwrap();
        std::fs::write(root.join("source.sha256"), &hash).unwrap();
        let cache = crate::cache::Cache::new(root.into());
        let now = std::time::SystemTime::now();
        cache
            .record_success("source", now - std::time::Duration::from_secs(3600))
            .unwrap();
        let policy = crate::cache::CachePolicy::default();
        let skip = SourceChecksums {
            sha256: Some("SKIP".into()),
            sha512: None,
        };
        let pinned = SourceChecksums {
            sha256: Some(hash),
            sha512: None,
        };
        assert!(verified_cache(root, &skip, &policy).unwrap());
        assert_eq!(
            cache
                .status_at(
                    "source",
                    &policy,
                    now + policy.ttl - std::time::Duration::from_secs(3600)
                )
                .unwrap(),
            crate::cache::Status::Expired
        );
        let expired = crate::cache::CachePolicy {
            ttl: std::time::Duration::ZERO,
            force_refresh: false,
        };
        assert!(!verified_cache(root, &skip, &expired).unwrap());
        let refresh = crate::cache::CachePolicy {
            force_refresh: true,
            ..policy
        };
        assert!(!verified_cache(root, &skip, &refresh).unwrap());
        assert!(verified_cache(root, &pinned, &expired).unwrap());
        std::fs::write(root.join("source"), b"corrupted bytes").unwrap();
        assert!(!verified_cache(root, &skip, &policy).unwrap());
        assert!(!verified_cache(root, &pinned, &policy).unwrap());
    }
}
