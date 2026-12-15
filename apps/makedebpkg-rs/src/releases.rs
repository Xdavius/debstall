// SPDX-License-Identifier: GPL-3.0-or-later

//! Resolve fixed Git releases and published GitHub releases.

use crate::sources::{GitReference, GitRemote, GitSource, is_commit, run_git};
use rust_i18n::t;

impl GitSource {
    pub(crate) fn resolve_reference(
        &self,
        remote: &std::ffi::OsStr,
        latest: impl FnOnce(&GitRemote) -> Result<String, String>,
    ) -> Result<String, String> {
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

pub fn github_release_tag(json: &[u8]) -> Result<String, String> {
    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
        draft: bool,
        prerelease: bool,
    }
    let release: Release = serde_json::from_slice(json)
        .map_err(|error| t!("release.response", error = error).into_owned())?;
    if release.draft
        || release.prerelease
        || release.tag_name.is_empty()
        || release
            .tag_name
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(t!("release.missing").into_owned());
    }
    Ok(release.tag_name)
}

pub(crate) fn github_latest_release(remote: &GitRemote) -> Result<String, String> {
    let GitRemote::Https(url) = remote else {
        return Err(t!("release.provider").into_owned());
    };
    let path = url
        .strip_prefix("https://github.com/")
        .ok_or_else(|| t!("release.provider").into_owned())?;
    let parts: Vec<_> = path
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .split('/')
        .collect();
    if parts.len() != 2
        || parts.iter().any(|part| {
            part.is_empty()
                || !part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        })
    {
        return Err(t!("release.provider").into_owned());
    }
    let endpoint = format!(
        "https://api.github.com/repos/{}/{}/releases/latest",
        parts[0], parts[1]
    );
    let output = std::process::Command::new("curl")
        .args([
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
        ])
        .output()
        .map_err(|error| t!("release.response", error = error).into_owned())?;
    if !output.status.success() {
        return Err(t!(
            "release.response",
            error = String::from_utf8_lossy(&output.stderr)
        )
        .into_owned());
    }
    github_release_tag(&output.stdout)
}
