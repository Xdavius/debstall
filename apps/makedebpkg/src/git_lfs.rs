// SPDX-License-Identifier: GPL-3.0-or-later

//! Verify immutable LFS objects; native git-lfs runs only as the target user.

use rust_i18n::t;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug)]
struct Pointer {
    path: PathBuf,
    oid: String,
    size: u64,
}

fn git_args(repository: &Path, args: &[&str]) -> Vec<std::ffi::OsString> {
    std::iter::once(std::ffi::OsString::from("-c"))
        .chain(std::iter::once(std::ffi::OsString::from(format!(
            "safe.directory={}",
            repository.display()
        ))))
        .chain(args.iter().map(std::ffi::OsString::from))
        .collect()
}

fn pointers(repository: &Path) -> Result<Vec<Pointer>, String> {
    let files =
        crate::sources::run_git(Some(repository), &git_args(repository, &["ls-files", "-z"]))?;
    let mut pointers = Vec::new();
    for path in files.split(|b| *b == 0).filter(|path| !path.is_empty()) {
        use std::os::unix::ffi::OsStrExt;
        let relative = Path::new(std::ffi::OsStr::from_bytes(path));
        let absolute = repository.join(relative);
        let metadata = fs::symlink_metadata(&absolute).map_err(|e| e.to_string())?;
        if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > 1024 {
            continue;
        }
        let bytes = fs::read(&absolute).map_err(|e| e.to_string())?;
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        if !text.starts_with("version https://git-lfs.github.com/spec/v1\n") {
            continue;
        }
        let oid = text
            .lines()
            .find_map(|line| line.strip_prefix("oid sha256:"))
            .filter(|oid| oid.len() == 64 && oid.bytes().all(|c| c.is_ascii_hexdigit()));
        let size = text
            .lines()
            .find_map(|line| line.strip_prefix("size "))
            .and_then(|size| size.parse::<u64>().ok());
        let (Some(oid), Some(size)) = (oid, size) else {
            return Err(t!("translator.lfs_pointer").into_owned());
        };
        pointers.push(Pointer {
            path: relative.into(),
            oid: oid.to_ascii_lowercase(),
            size,
        });
    }
    Ok(pointers)
}

fn verified(path: &Path, pointer: &Pointer) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|m| m.is_file() && !m.file_type().is_symlink() && m.len() == pointer.size)
        && crate::output::digest(path).is_ok_and(|digest| digest == pointer.oid)
}

fn object(repository: &Path, oid: &str) -> PathBuf {
    repository
        .join(".git/lfs/objects")
        .join(&oid[..2])
        .join(&oid[2..4])
        .join(oid)
}

fn hydrate_objects(
    repository: &Path,
    cache: &Path,
    pointers: &[Pointer],
    execute: impl FnOnce(bool) -> Result<(), String>,
) -> Result<(), String> {
    fs::create_dir_all(cache).map_err(|e| e.to_string())?;
    let mut missing = false;
    for pointer in pointers {
        let destination = object(repository, &pointer.oid);
        let cached = cache.join(&pointer.oid);
        if verified(&cached, pointer) {
            if !verified(&destination, pointer) {
                if destination.exists() {
                    fs::remove_file(&destination).map_err(|e| e.to_string())?;
                }
                fs::create_dir_all(destination.parent().unwrap()).map_err(|e| e.to_string())?;
                crate::output::snapshot(&cached, &destination)?;
            }
        } else if !verified(&destination, pointer) {
            if destination.exists() {
                fs::remove_file(&destination).map_err(|e| e.to_string())?;
            }
            missing = true;
        }
    }
    execute(missing)?;
    for pointer in pointers {
        let downloaded = object(repository, &pointer.oid);
        if !verified(&downloaded, pointer) || !verified(&repository.join(&pointer.path), pointer) {
            return Err(t!("translator.lfs_integrity", path = pointer.path.display()).into_owned());
        }
        let destination = cache.join(&pointer.oid);
        if destination.exists() {
            fs::remove_file(&destination).map_err(|e| e.to_string())?;
        }
        crate::output::snapshot(&downloaded, &destination)?;
    }
    Ok(())
}

pub(crate) fn hydrate(
    root: &Path,
    source: &Path,
    directory: &str,
    uid: &str,
) -> Result<(), String> {
    let source_root = source
        .join("src")
        .canonicalize()
        .map_err(|error| error.to_string())?;
    for input in crate::translator::prepared_git_inputs(source)? {
        let base = source.join("src").join(&input.directory);
        let repositories = std::iter::once((base.clone(), input.commit)).chain(
            input
                .submodules
                .into_iter()
                .map(|module| (base.join(module.directory), module.commit)),
        );
        for (repository, commit) in repositories {
            let repository = repository
                .canonicalize()
                .map_err(|error| error.to_string())?;
            if !repository.starts_with(&source_root)
                || !repository
                    .join(".git")
                    .symlink_metadata()
                    .is_ok_and(|metadata| metadata.is_dir() && !metadata.file_type().is_symlink())
            {
                return Err(t!("translator.source_path").into_owned());
            }
            let pointers = pointers(&repository)?;
            if pointers.is_empty() {
                continue;
            }
            let cache = root.join("sources-cache/git-lfs");
            let endpoint = endpoint(&repository)?;
            let target = format!(
                "/{}",
                repository
                    .strip_prefix(root)
                    .map_err(|e| e.to_string())?
                    .display()
            );
            hydrate_objects(&repository, &cache, &pointers, |missing| {
                // Cache imports are controller-owned. Give the build user a private copy.
                crate::engine::checked(crate::engine::target(root, "/usr/bin/chown").args([
                    "-R",
                    &format!("{uid}:65534"),
                    &target,
                ]))?;
                let git = || {
                    let mut command =
                        crate::engine::unprivileged(root, uid, directory, &target, "git");
                    command
                        .env("GIT_CONFIG_NOSYSTEM", "1")
                        .env("GIT_CONFIG_GLOBAL", "/dev/null")
                        .env("GIT_TERMINAL_PROMPT", "0")
                        .args(["-c", "core.hooksPath=/dev/null"]);
                    command
                };
                crate::engine::checked(git().args([
                    "lfs",
                    "install",
                    "--local",
                    "--skip-smudge",
                    "--skip-repo",
                ]))?;
                if missing {
                    crate::engine::checked(git().args([
                        "-c",
                        &format!("lfs.url={endpoint}"),
                        "-c",
                        "lfs.fetchinclude=",
                        "-c",
                        "lfs.fetchexclude=",
                        "lfs",
                        "fetch",
                        "origin",
                        &commit,
                    ]))?;
                }
                crate::engine::checked(git().args(["lfs", "checkout"]))
            })?;
        }
    }
    Ok(())
}

fn endpoint(repository: &Path) -> Result<String, String> {
    let config = repository.join(".lfsconfig");
    let args: Vec<std::ffi::OsString> = if config.exists() {
        if !fs::symlink_metadata(config).is_ok_and(|m| m.is_file() && !m.file_type().is_symlink()) {
            return Err(t!("translator.lfs_endpoint").into_owned());
        }
        vec![
            "config".into(),
            "--no-includes".into(),
            "--file".into(),
            ".lfsconfig".into(),
            "--get".into(),
            "lfs.url".into(),
        ]
    } else {
        Vec::new()
    };
    let configured = if args.is_empty() {
        None
    } else {
        let output = crate::sources::git_command(Some(repository))
            .args(git_args(repository, &[]))
            .args(args)
            .output()
            .map_err(|e| e.to_string())?;
        match output.status.code() {
            Some(0) => Some(
                String::from_utf8(output.stdout)
                    .map_err(|e| e.to_string())?
                    .trim_end_matches('\n')
                    .to_owned(),
            ),
            Some(1) => None,
            _ => return Err(t!("translator.lfs_endpoint").into_owned()),
        }
    };
    let url = match configured {
        Some(url) => url,
        None => {
            let remote = crate::sources::run_git(
                Some(repository),
                &git_args(repository, &["remote", "get-url", "origin"]),
            )?;
            format!(
                "{}/info/lfs",
                String::from_utf8(remote)
                    .map_err(|e| e.to_string())?
                    .trim_end_matches('\n')
                    .trim_end_matches('/')
            )
        }
    };
    if !url.starts_with("https://")
        || url.len() <= 8
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(t!("translator.lfs_endpoint").into_owned());
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lfs_objects_are_content_addressed_and_revalidated_before_reuse() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("object");
        fs::write(&file, b"small LFS fixture\n").unwrap();
        let pointer = Pointer {
            path: "asset".into(),
            oid: crate::output::digest(&file).unwrap(),
            size: 18,
        };
        assert!(verified(&file, &pointer));
        fs::write(&file, b"tampered object\n").unwrap();
        assert!(!verified(&file, &pointer));
        fs::remove_file(&file).unwrap();
        assert!(!verified(&file, &pointer));
    }

    #[test]
    #[ignore = "requires native git-lfs; only tiny local sources are used"]
    fn native_lfs_download_checkout_and_verified_cache_reuse() {
        use std::process::Command;
        fn git(path: &Path, args: &[&str]) {
            assert!(
                Command::new("git")
                    .arg("-C")
                    .arg(path)
                    .args([
                        "-c",
                        "user.name=LFS Test",
                        "-c",
                        "user.email=test@example.invalid",
                        "-c",
                        "commit.gpgsign=false",
                        "-c",
                        "core.hooksPath=/dev/null"
                    ])
                    .args(args)
                    .env("GIT_CONFIG_NOSYSTEM", "1")
                    .env("GIT_CONFIG_GLOBAL", "/dev/null")
                    .status()
                    .unwrap()
                    .success(),
                "{args:?}"
            );
        }
        let root = tempfile::tempdir().unwrap();
        let origin = root.path().join("origin");
        fs::create_dir(&origin).unwrap();
        git(&origin, &["init", "-q"]);
        git(
            &origin,
            &["lfs", "install", "--local", "--skip-smudge", "--skip-repo"],
        );
        git(&origin, &["lfs", "track", "*.bin"]);
        fs::write(origin.join("asset.bin"), b"tiny verified LFS payload\n").unwrap();
        git(&origin, &["add", ".gitattributes", "asset.bin"]);
        git(&origin, &["commit", "-qm", "tiny LFS source"]);
        let cache = root.path().join("cache");
        for (index, expect_fetch) in [(0, true), (1, false), (2, true)] {
            if index == 2 {
                for entry in fs::read_dir(&cache).unwrap() {
                    fs::write(entry.unwrap().path(), b"corrupt cached object").unwrap();
                }
            }
            let checkout = root.path().join(format!("checkout-{index}"));
            git(
                root.path(),
                &[
                    "clone",
                    "--quiet",
                    origin.to_str().unwrap(),
                    checkout.to_str().unwrap(),
                ],
            );
            let pointers = pointers(&checkout).unwrap();
            assert_eq!(pointers.len(), 1);
            hydrate_objects(&checkout, &cache, &pointers, |missing| {
                assert_eq!(missing, expect_fetch);
                git(
                    &checkout,
                    &["lfs", "install", "--local", "--skip-smudge", "--skip-repo"],
                );
                if missing {
                    git(&checkout, &["lfs", "fetch", "origin", "HEAD"]);
                }
                git(&checkout, &["lfs", "checkout"]);
                Ok(())
            })
            .unwrap();
            assert_eq!(
                fs::read(checkout.join("asset.bin")).unwrap(),
                b"tiny verified LFS payload\n"
            );
            if index == 0 {
                fs::write(checkout.join("asset.bin"), b"private change").unwrap();
            }
        }
    }
}
