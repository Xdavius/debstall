// SPDX-License-Identifier: GPL-3.0-or-later

//! Resolve fixed Git releases and published GitHub releases.

use crate::sources::{GitReference, GitRemote, GitSource, is_commit, run_git};
use rust_i18n::t;

#[derive(Debug, serde::Deserialize)]
pub(crate) struct GithubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct GithubAsset {
    name: String,
    pub(crate) browser_download_url: String,
    digest: Option<String>,
}

impl GitSource {
    pub(crate) fn resolve_reference(
        &self,
        remote: &std::ffi::OsStr,
        latest: impl FnOnce(&GitRemote) -> Result<String, String>,
    ) -> Result<String, String> {
        if matches!(&self.reference, GitReference::Tag(value) if value == "latest") {
            return Ok(format!("refs/tags/{}", latest_version_tag(remote)?));
        }
        let GitReference::Release(value) = &self.reference else {
            return self.reference.remote_ref();
        };
        if value == "latest" {
            let tag = latest(&self.remote)?;
            let reference = format!("refs/tags/{tag}");
            run_git(None, &["check-ref-format".into(), reference.clone().into()])?;
            return Ok(reference);
        }
        if is_commit(value) {
            return Ok(value.clone());
        }
        let mut candidates = vec![format!("refs/tags/{value}")];
        if !value.starts_with('v') {
            candidates.push(format!("refs/tags/v{value}"));
        }
        let mut arguments = vec![
            "ls-remote".into(),
            "--tags".into(),
            "--exit-code".into(),
            "--".into(),
            remote.into(),
        ];
        arguments.extend(candidates.iter().map(Into::into));
        let output = run_git(None, &arguments)?;
        let text = String::from_utf8_lossy(&output);
        candidates
            .into_iter()
            .find(|reference| {
                text.lines().any(|line| {
                    line.split_once('\t')
                        .is_some_and(|(_, name)| name == reference)
                })
            })
            .ok_or_else(|| t!("release.missing").into_owned())
    }
}

/// Select the highest version-like Git tag, including prerelease suffixes.
fn latest_version_tag(remote: &std::ffi::OsStr) -> Result<String, String> {
    let output = run_git(
        None,
        &[
            "ls-remote".into(),
            "--tags".into(),
            "--refs".into(),
            "--sort=-version:refname".into(),
            "--".into(),
            remote.into(),
        ],
    )?;
    String::from_utf8_lossy(&output)
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter_map(|(_, reference)| reference.strip_prefix("refs/tags/"))
        .find(|tag| {
            crate::dependencies::valid_version(tag.strip_prefix('v').unwrap_or(tag))
                && run_git(
                    None,
                    &["check-ref-format".into(), format!("refs/tags/{tag}").into()],
                )
                .is_ok()
        })
        .map(str::to_owned)
        .ok_or_else(|| t!("release.missing").into_owned())
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ReleaseSelection {
    Stable,
    LatestTag,
}

pub fn github_release_tag(json: &[u8]) -> Result<String, String> {
    Ok(parse_release(json, ReleaseSelection::Stable)?.tag_name)
}

fn parse_release(json: &[u8], selection: ReleaseSelection) -> Result<GithubRelease, String> {
    let release: GithubRelease = serde_json::from_slice(json)
        .map_err(|error| t!("release.response", error = error).into_owned())?;
    if release.draft
        || (release.prerelease && selection == ReleaseSelection::Stable)
        || release.tag_name.is_empty()
        || release
            .tag_name
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(t!("release.missing").into_owned());
    }
    Ok(release)
}

pub(crate) fn github_latest_release(remote: &GitRemote) -> Result<String, String> {
    let GitRemote::Https(url) = remote else {
        return Err(t!("release.provider").into_owned());
    };
    let repository = github_repository(url).ok_or_else(|| t!("release.provider").into_owned())?;
    github_release_tag(&fetch_release(repository, ReleaseSelection::Stable)?)
}

pub(crate) fn github_repository(url: &str) -> Option<&str> {
    let repository = url
        .strip_prefix("https://github.com/")?
        .trim_end_matches('/')
        .trim_end_matches(".git");
    valid_repository(repository).then_some(repository)
}

fn valid_repository(repository: &str) -> bool {
    let parts: Vec<_> = repository.split('/').collect();
    parts.len() == 2
        && parts.iter().all(|part| {
            !part.is_empty()
                && !matches!(*part, "." | "..")
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        })
}

pub(crate) fn latest_repository(url: &str) -> Option<&str> {
    let repository = url
        .trim_end_matches('/')
        .strip_prefix("https://github.com/")?
        .strip_suffix("/releases/latest")?;
    valid_repository(repository).then_some(repository)
}

fn fetch_release(repository: &str, selection: ReleaseSelection) -> Result<Vec<u8>, String> {
    if !valid_repository(repository) {
        return Err(t!("release.provider").into_owned());
    }
    let tag = if selection == ReleaseSelection::LatestTag {
        Some(latest_version_tag(std::ffi::OsStr::new(&format!(
            "https://github.com/{repository}.git"
        )))?)
    } else {
        None
    };
    // Version tags contain only Debian version characters. Escape '+' and ':',
    // the reserved URL characters allowed by that syntax.
    let selector = tag.as_ref().map_or_else(
        || "latest".to_owned(),
        |tag| format!("tags/{}", tag.replace('+', "%2B").replace(':', "%3A")),
    );
    let endpoint = format!("https://api.github.com/repos/{repository}/releases/{selector}");
    let output = crate::process::output(std::process::Command::new("curl").args([
        "--disable",
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "15",
        "--max-time",
        "60",
        "--header",
        "Accept: application/vnd.github+json",
        "--user-agent",
        "makedebpkg-rs",
        &endpoint,
    ]))
    .map_err(|error| t!("release.response", error = error).into_owned())?;
    if !output.status.success() {
        return Err(t!(
            "release.response",
            error = String::from_utf8_lossy(&output.stderr)
        )
        .into_owned());
    }
    if let Some(tag) = tag {
        if parse_release(&output.stdout, selection)?.tag_name != tag {
            return Err(t!("release.missing").into_owned());
        }
    }
    Ok(output.stdout)
}

/// Keep fetched release metadata consistent across architectures and invocations.
pub(crate) fn cached_latest_release(
    repository: &str,
    selection: ReleaseSelection,
    cache: &crate::cache::Cache,
    policy: &crate::cache::CachePolicy,
) -> Result<GithubRelease, String> {
    cached_release_with(repository, selection, cache, policy, || {
        fetch_release(repository, selection)
    })
}

fn cached_release_with(
    repository: &str,
    selection: ReleaseSelection,
    cache: &crate::cache::Cache,
    policy: &crate::cache::CachePolicy,
    fetch: impl FnOnce() -> Result<Vec<u8>, String>,
) -> Result<GithubRelease, String> {
    use sha2::{Digest, Sha256};
    use std::{fs, io::Write, time::SystemTime};
    let prefix = match selection {
        ReleaseSelection::Stable => "github-release",
        ReleaseSelection::LatestTag => "github-tag-release",
    };
    let key = format!(
        "{prefix}-{:x}",
        Sha256::digest(repository.to_ascii_lowercase())
    );
    let directory = cache.root().join("github-releases").join(&key);
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(directory.join("lock"))
        .map_err(|error| error.to_string())?;
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)
        .map_err(|error| error.to_string())?;
    let path = directory.join("latest.json");
    if cache.status_at(&key, policy, SystemTime::now())? == crate::cache::Status::Fresh {
        if let Ok(release) = fs::read(&path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| parse_release(&bytes, selection))
        {
            return Ok(release);
        }
    }
    let bytes = fetch()?;
    let release = parse_release(&bytes, selection)?;
    let mut temporary =
        tempfile::NamedTempFile::new_in(&directory).map_err(|error| error.to_string())?;
    temporary
        .write_all(&bytes)
        .map_err(|error| error.to_string())?;
    temporary
        .persist(&path)
        .map_err(|error| error.to_string())?;
    cache.record_success(&key, SystemTime::now())?;
    Ok(release)
}

fn architecture_aliases(architecture: &str) -> &[&str] {
    match architecture {
        "amd64" => &["amd64", "x86_64", "x86-64", "x64"],
        "arm64" => &["arm64", "aarch64"],
        "i386" => &["i386", "i686", "ia32", "x86"],
        "armhf" => &["armhf", "armv7", "armv7l"],
        "ppc64el" => &["ppc64el", "ppc64le"],
        "all" => &["all", "noarch"],
        _ => &[],
    }
}

fn name_token(name: &str, token: &str) -> bool {
    name.match_indices(token).any(|(start, _)| {
        (start == 0 || name[..start].ends_with(['-', '_', '.']))
            && (start + token.len() == name.len()
                || name[start + token.len()..].starts_with(['-', '_', '.']))
    })
}

fn architecture_match(name: &str, architecture: &str) -> usize {
    std::iter::once(architecture)
        .chain(architecture_aliases(architecture).iter().copied())
        .filter(|alias| name_token(name, alias))
        .map(str::len)
        .max()
        .unwrap_or(0)
}

fn asset_architectures(name: &str, target: &str) -> (usize, usize) {
    let known = [
        "amd64", "arm64", "i386", "armhf", "armel", "ppc64el", "s390x", "riscv64", "all",
    ];
    let target_match = architecture_match(name, target);
    let best = known
        .iter()
        .map(|architecture| architecture_match(name, architecture))
        .max()
        .unwrap_or(0)
        .max(target_match);
    (target_match, best)
}

fn matches_asset_pattern(name: &str, pattern: &str) -> bool {
    let Some((prefix, remaining)) = pattern.split_once('*') else {
        return name == pattern;
    };
    let Some(mut name) = name.strip_prefix(prefix) else {
        return false;
    };
    let mut parts = remaining.split('*').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            return name.ends_with(part);
        }
        let Some((_, rest)) = name.split_once(part) else {
            return false;
        };
        name = rest;
    }
    true
}

fn asset_kind(name: &str, kind: &str) -> bool {
    match kind {
        "deb" => name.ends_with(".deb"),
        "appimage" => name.ends_with(".appimage"),
        "binary" => {
            let other_formats = [
                ".deb",
                ".appimage",
                ".rpm",
                ".msi",
                ".exe",
                ".dmg",
                ".pkg",
                ".apk",
                ".pacman",
                ".snap",
                ".flatpak",
                ".flatpakref",
                ".ddeb",
                ".sig",
                ".asc",
                ".sha256",
                ".sha512",
                ".sha256sum",
                ".sha512sum",
                ".md5",
                ".txt",
                ".json",
                ".yml",
                ".yaml",
                ".blockmap",
                ".spdx",
                ".xml",
            ];
            let other_platforms = [
                "windows", "win", "win32", "win64", "darwin", "macos", "osx", "apple", "freebsd",
                "openbsd", "netbsd", "android", "ios",
            ];
            !other_formats.iter().any(|suffix| name.ends_with(suffix))
                && ![
                    "checksums",
                    "checksum",
                    "sha256sums",
                    "sha512sums",
                    "sbom",
                    "readme",
                    "license",
                ]
                .iter()
                .any(|token| name_token(name, token))
                && !other_platforms
                    .iter()
                    .any(|platform| name_token(name, platform))
        }
        _ => false,
    }
}

impl GithubRelease {
    pub(crate) fn package_version(&self) -> Result<String, String> {
        let version = self.tag_name.strip_prefix('v').unwrap_or(&self.tag_name);
        if !crate::dependencies::valid_version(version) {
            return Err(t!("release.asset_version", tag = &self.tag_name).into_owned());
        }
        Ok(version.into())
    }

    pub(crate) fn artifact(
        &self,
        repository: &str,
        kind: &str,
        architecture: &str,
        pattern: Option<&str>,
        pinned: Option<&str>,
    ) -> Result<(&GithubAsset, String), String> {
        let eligible: Vec<_> = self
            .assets
            .iter()
            .filter(|asset| {
                asset_kind(&asset.name.to_ascii_lowercase(), kind)
                    && pattern.is_none_or(|pattern| matches_asset_pattern(&asset.name, pattern))
            })
            .collect();
        let candidates: Vec<_> = eligible
            .iter()
            .copied()
            .filter(|asset| {
                let (matched, best) =
                    asset_architectures(&asset.name.to_ascii_lowercase(), architecture);
                matched > 0 && matched == best
            })
            .collect();
        let asset = match candidates.as_slice() {
            [asset] => *asset,
            [] if eligible.len() == 1
                && asset_architectures(&eligible[0].name.to_ascii_lowercase(), architecture).1
                    == 0 =>
            {
                eligible[0]
            }
            _ => {
                return Err(
                    t!("release.asset", kind = kind, architecture = architecture).into_owned(),
                );
            }
        };
        let published = asset
            .digest
            .as_deref()
            .and_then(|value| value.strip_prefix("sha256:"))
            .filter(|value| value.len() == 64 && value.bytes().all(|c| c.is_ascii_hexdigit()));
        let pinned = pinned.filter(|value| *value != "skip");
        if let (Some(expected), Some(actual)) = (pinned, published) {
            if !expected.eq_ignore_ascii_case(actual) {
                return Err(t!("release.asset_mismatch", name = &asset.name).into_owned());
            }
        }
        let digest = pinned
            .or(published)
            .ok_or_else(|| t!("release.asset_checksum", name = &asset.name).into_owned())?;
        let prefix = format!("https://github.com/{repository}/releases/download/");
        if !asset
            .browser_download_url
            .get(..prefix.len())
            .is_some_and(|value| value.eq_ignore_ascii_case(&prefix))
            || !asset_kind(
                &crate::backends::artifact::filename(&asset.browser_download_url)?
                    .to_ascii_lowercase(),
                kind,
            )
        {
            return Err(t!("release.asset_url", name = &asset.name).into_owned());
        }
        Ok((asset, digest.to_owned()))
    }
}

#[cfg(test)]
mod asset_tests {
    use super::*;

    fn response() -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "tag_name": "v2.22.4", "draft": false, "prerelease": false,
            "assets": [
                {"name": "Heroic-2.22.4-linux-amd64.deb", "browser_download_url": "https://github.com/owner/project/releases/download/v2.22.4/Heroic-2.22.4-linux-amd64.deb", "digest": format!("sha256:{}", "a".repeat(64))},
                {"name": "Heroic-2.22.4-linux-aarch64.deb", "browser_download_url": "https://github.com/owner/project/releases/download/v2.22.4/Heroic-2.22.4-linux-aarch64.deb", "digest": format!("sha256:{}", "b".repeat(64))},
                {"name": "Heroic-2.22.4-linux-x64.AppImage", "browser_download_url": "https://github.com/owner/project/releases/download/v2.22.4/Heroic-2.22.4-linux-x64.AppImage", "digest": format!("sha256:{}", "c".repeat(64))},
                {"name": "tool-2.22.4-x86_64-unknown-linux-gnu.tar.gz", "browser_download_url": "https://github.com/owner/project/releases/download/v2.22.4/tool-2.22.4-x86_64-unknown-linux-gnu.tar.gz", "digest": format!("sha256:{}", "d".repeat(64))},
                {"name": "tool-2.22.4-aarch64-apple-darwin.tar.gz", "browser_download_url": "https://github.com/owner/project/releases/download/v2.22.4/tool-2.22.4-aarch64-apple-darwin.tar.gz", "digest": format!("sha256:{}", "e".repeat(64))},
                {"name": "tool-2.22.4-linux-amd64.zip", "browser_download_url": "https://github.com/owner/project/releases/download/v2.22.4/tool-2.22.4-linux-amd64.zip", "digest": format!("sha256:{}", "f".repeat(64))}
            ]
        })).unwrap()
    }

    #[test]
    fn latest_asset_selects_architecture_and_rejects_ambiguous_or_unverified_files() {
        let mut release = parse_release(&response(), ReleaseSelection::Stable).unwrap();
        assert_eq!(
            latest_repository("https://github.com/owner/project/releases/latest"),
            Some("owner/project")
        );
        assert_eq!(
            latest_repository("https://github.com/../project/releases/latest"),
            None
        );
        let (asset, digest) = release
            .artifact("owner/project", "deb", "amd64", None, None)
            .unwrap();
        assert_eq!(asset.name, "Heroic-2.22.4-linux-amd64.deb");
        assert_eq!(digest, "a".repeat(64));
        assert!(
            release
                .artifact("owner/project", "deb", "arm64", None, None)
                .unwrap()
                .0
                .name
                .contains("aarch64")
        );
        assert!(
            release
                .artifact("owner/project", "deb", "i386", None, None)
                .is_err()
        );
        assert_eq!(
            release
                .artifact("owner/project", "appimage", "amd64", None, None)
                .unwrap()
                .1,
            "c".repeat(64)
        );
        assert!(
            release
                .artifact("owner/project", "appimage", "arm64", None, None)
                .is_err()
        );
        assert_eq!(release.package_version().unwrap(), "2.22.4");
        assert!(
            release
                .artifact("owner/project", "binary", "amd64", None, None)
                .is_err()
        );
        assert_eq!(
            release
                .artifact("owner/project", "binary", "amd64", Some("*.tar.gz"), None)
                .unwrap()
                .1,
            "d".repeat(64)
        );
        assert!(
            release
                .artifact("owner/project", "binary", "i386", Some("*.tar.gz"), None)
                .is_err()
        );
        assert!(
            release
                .artifact("owner/project", "binary", "arm64", None, None)
                .is_err()
        );
        assert!(
            release
                .artifact("owner/project", "deb", "amd64", None, Some(&"b".repeat(64)))
                .is_err()
        );
        release.assets[0].digest = None;
        assert!(
            release
                .artifact("owner/project", "deb", "amd64", None, None)
                .is_err()
        );
        assert_eq!(
            release
                .artifact("owner/project", "deb", "amd64", None, Some(&"a".repeat(64)))
                .unwrap()
                .1,
            "a".repeat(64)
        );
        release.assets[0].digest = Some(format!("sha256:{}", "a".repeat(64)));
        release.assets[0].browser_download_url = "https://example.invalid/heroic.deb".into();
        assert!(
            release
                .artifact("owner/project", "deb", "amd64", None, None)
                .is_err()
        );
        release.assets[1].name = "other-amd64.deb".into();
        assert!(
            release
                .artifact("owner/project", "deb", "amd64", None, None)
                .is_err()
        );
    }

    #[test]
    fn latest_release_cache_respects_refresh_and_keeps_good_metadata_on_failure() {
        let temp = tempfile::tempdir().unwrap();
        let cache = crate::cache::Cache::new(temp.path().to_path_buf());
        let policy = crate::cache::CachePolicy::default();
        cached_release_with(
            "owner/project",
            ReleaseSelection::Stable,
            &cache,
            &policy,
            || Ok(response()),
        )
        .unwrap();
        let cached = cached_release_with(
            "owner/project",
            ReleaseSelection::Stable,
            &cache,
            &policy,
            || panic!("fresh metadata reused"),
        )
        .unwrap();
        assert_eq!(cached.tag_name, "v2.22.4");
        let refresh = crate::cache::CachePolicy {
            force_refresh: true,
            ..policy.clone()
        };
        assert!(
            cached_release_with(
                "owner/project",
                ReleaseSelection::Stable,
                &cache,
                &refresh,
                || Err("unavailable".into())
            )
            .is_err()
        );
        let cached = cached_release_with(
            "owner/project",
            ReleaseSelection::Stable,
            &cache,
            &policy,
            || panic!("failed refresh preserves metadata"),
        )
        .unwrap();
        assert_eq!(cached.tag_name, "v2.22.4");
    }

    #[test]
    fn tag_release_cache_accepts_prereleases_without_affecting_stable_selection() {
        let temp = tempfile::tempdir().unwrap();
        let cache = crate::cache::Cache::new(temp.path().to_path_buf());
        let policy = crate::cache::CachePolicy::default();
        let repository = "owner/project";
        let mut prerelease: serde_json::Value = serde_json::from_slice(&response()).unwrap();
        prerelease["prerelease"] = true.into();
        prerelease["tag_name"] = "v2.23.0-beta".into();
        let bytes = serde_json::to_vec(&prerelease).unwrap();
        assert!(parse_release(&bytes, ReleaseSelection::Stable).is_err());
        let tag = cached_release_with(
            repository,
            ReleaseSelection::LatestTag,
            &cache,
            &policy,
            || Ok(bytes),
        )
        .unwrap();
        assert_eq!(tag.tag_name, "v2.23.0-beta");
        let stable = cached_release_with(
            repository,
            ReleaseSelection::Stable,
            &cache,
            &policy,
            || Ok(response()),
        )
        .unwrap();
        assert_eq!(stable.tag_name, "v2.22.4");
        let cached = cached_release_with(
            repository,
            ReleaseSelection::LatestTag,
            &cache,
            &policy,
            || panic!("fresh tag release cached"),
        )
        .unwrap();
        assert_eq!(cached.tag_name, tag.tag_name);
        prerelease["draft"] = true.into();
        assert!(
            parse_release(
                &serde_json::to_vec(&prerelease).unwrap(),
                ReleaseSelection::LatestTag
            )
            .is_err()
        );
    }

    #[test]
    #[ignore = "requires HTTPS access to live FreeTube Git tags and the GitHub release API"]
    fn freetube_latest_tag_publishes_verified_debs_for_both_architectures() {
        let temp = tempfile::tempdir().unwrap();
        let cache = crate::cache::Cache::new(temp.path().to_path_buf());
        let repository = "FreeTubeApp/FreeTube";
        let release = cached_latest_release(
            repository,
            ReleaseSelection::LatestTag,
            &cache,
            &crate::cache::CachePolicy::default(),
        )
        .unwrap();
        for architecture in ["amd64", "arm64"] {
            let (asset, sha256) = release
                .artifact(repository, "deb", architecture, None, None)
                .unwrap();
            eprintln!(
                "{} {architecture}: {} sha256:{sha256}",
                release.tag_name, asset.name
            );
        }
    }

    #[test]
    #[ignore = "requires HTTPS access to the live GitHub release API"]
    fn heroic_latest_publishes_verified_artifacts_for_both_architectures() {
        let temp = tempfile::tempdir().unwrap();
        let cache = crate::cache::Cache::new(temp.path().to_path_buf());
        let repository = "Heroic-Games-Launcher/HeroicGamesLauncher";
        let release = cached_latest_release(
            repository,
            ReleaseSelection::Stable,
            &cache,
            &crate::cache::CachePolicy::default(),
        )
        .unwrap();
        for kind in ["deb", "appimage", "binary"] {
            for architecture in ["amd64", "arm64"] {
                let (asset, sha256) = release
                    .artifact(repository, kind, architecture, None, None)
                    .unwrap();
                eprintln!(
                    "{} {kind} {architecture}: {} sha256:{sha256}",
                    release.tag_name, asset.name
                );
            }
        }
    }
}
