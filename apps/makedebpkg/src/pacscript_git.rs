// SPDX-License-Identifier: GPL-3.0-or-later

//! PAC Git selectors and preparation through the common native Git cache.

use crate::{
    cache::{Cache, CachePolicy},
    pacscript::{Program, values},
    sources::{GitReference, GitRemote, GitSource},
};
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

const MANIFEST: &str = ".makedebpkg-git.json";

pub(crate) struct GitInput {
    pub source: GitSource,
    pub directory: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreparedInput {
    pub index: usize,
    pub directory: String,
    pub commit: String,
    pub sha256: String,
    #[serde(default)]
    pub submodules: Vec<Submodule>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Submodule {
    pub directory: String,
    pub commit: String,
}

pub(crate) fn parse(rename: Option<&str>, location: &str) -> Result<Option<GitInput>, String> {
    let (url, selector) = location
        .split_once('#')
        .map_or((location, None), |(url, selector)| (url, Some(selector)));
    let path = url.split('?').next().unwrap_or(url);
    if !url.starts_with("git+") && !path.ends_with(".git") {
        return Ok(None);
    }
    let url = url.strip_prefix("git+").unwrap_or(url);
    if !url.starts_with("https://")
        || url.len() <= 8
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(t!("pacscript.git_https").into_owned());
    }
    let reference = match selector {
        None => GitReference::Head,
        Some(value) => {
            let (kind, name) = value
                .split_once('=')
                .ok_or_else(|| t!("pacscript.git_selector").into_owned())?;
            if name.is_empty() || name.contains('#') {
                return Err(t!("pacscript.git_selector").into_owned());
            }
            match kind {
                "branch" | "tag" => {
                    validate_reference(name)?;
                    if kind == "branch" {
                        GitReference::Branch(name.into())
                    } else {
                        GitReference::Tag(name.into())
                    }
                }
                "commit" if crate::sources::is_commit(name) => {
                    GitReference::Release(name.to_ascii_lowercase())
                }
                "commit" => {
                    return Err(t!("pacscript.git_commit").into_owned());
                }
                _ => {
                    return Err(t!("pacscript.git_selector").into_owned());
                }
            }
        }
    };
    let basename = url
        .split('?')
        .next()
        .unwrap_or(url)
        .rsplit('/')
        .next()
        .unwrap_or("");
    let basename = basename.strip_suffix(".git").unwrap_or(basename);
    // PAC extraction suffixes (@directory) do not apply to Git sources.
    let directory = rename
        .and_then(|name| name.split('@').next())
        .filter(|name| !name.is_empty())
        .unwrap_or(basename);
    crate::pacscript_sources::filename(directory)?;
    Ok(Some(GitInput {
        source: GitSource {
            remote: GitRemote::Https(url.into()),
            reference,
        },
        directory: directory.into(),
    }))
}

fn validate_reference(name: &str) -> Result<(), String> {
    if name.starts_with('-')
        || name == "@"
        || name.ends_with('.')
        || name.contains("..")
        || name.contains("@{")
        || name
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "~^:?*[\\".contains(c))
        || name
            .split('/')
            .any(|part| part.is_empty() || part.starts_with('.') || part.ends_with(".lock"))
    {
        return Err(t!("pacscript.git_reference").into_owned());
    }
    Ok(())
}

pub(crate) fn prepare(
    program: &Program,
    architecture: &str,
    suite: &str,
    root: &Path,
    cache: &Cache,
    policy: &CachePolicy,
) -> Result<(), String> {
    prepare_with(program, architecture, suite, root, cache, policy, Ok)
}

fn prepare_with(
    program: &Program,
    architecture: &str,
    suite: &str,
    root: &Path,
    cache: &Cache,
    policy: &CachePolicy,
    resolve: impl Fn(GitSource) -> Result<GitSource, String>,
) -> Result<(), String> {
    let mut records = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for (index, (declared, sums)) in program
        .sources(Some(architecture), Some(suite))?
        .iter()
        .enumerate()
    {
        let (rename, location) = crate::pacscript_sources::source_parts(declared)?;
        let Some(input) = parse(rename, location)? else {
            continue;
        };
        if !names.insert(input.directory.clone()) {
            return Err(t!("pacscript.git_duplicate").into_owned());
        }
        let destination = root.join("src").join(&input.directory);
        let declared_remote = match &input.source.remote {
            GitRemote::Https(url) => url.clone(),
            GitRemote::Local(_) => unreachable!(),
        };
        let source = resolve(input.source)?;
        let prepared = source.prepare(cache, policy, &destination)?;
        let result = (|| {
            let sha256 = crate::sources::git_source_sha256(&prepared.directory, &prepared.commit)?;
            if let Some(expected) = sums.sha256.as_deref().filter(|sum| *sum != "SKIP") {
                if !sha256.eq_ignore_ascii_case(expected) {
                    return Err(
                        t!("source.sha_mismatch", expected = expected, actual = sha256)
                            .into_owned(),
                    );
                }
            }
            if let Some(expected) = sums.sha512.as_deref().filter(|sum| *sum != "SKIP") {
                let actual =
                    crate::checksums::git_source_sha512(&prepared.directory, &prepared.commit)?;
                if !actual.eq_ignore_ascii_case(expected) {
                    return Err(t!(
                        "source.sha512_mismatch",
                        expected = expected,
                        actual = actual
                    )
                    .into_owned());
                }
            }
            crate::sources::run_git(
                Some(&prepared.directory),
                &[
                    "remote".into(),
                    "add".into(),
                    "origin".into(),
                    declared_remote.clone().into(),
                ],
            )?;
            let mut submodules = Vec::new();
            if !values(program.globals(), "nosubmodules").contains(&input.directory) {
                let context = SubmoduleContext {
                    cache,
                    policy,
                    resolve: &resolve,
                };
                context.prepare(
                    &prepared.directory,
                    &declared_remote,
                    &prepared.commit,
                    "",
                    &mut Vec::new(),
                    &mut submodules,
                )?;
            }
            Ok(PreparedInput {
                index,
                directory: input.directory,
                commit: prepared.commit,
                sha256,
                submodules,
            })
        })();
        match result {
            Ok(record) => records.push(record),
            Err(error) => {
                let _ = fs::remove_dir_all(&destination);
                return Err(error);
            }
        }
    }
    fs::write(
        root.join(MANIFEST),
        serde_json::to_vec(&records).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

struct SubmoduleContext<'a, F> {
    cache: &'a Cache,
    policy: &'a CachePolicy,
    resolve: &'a F,
}

fn submodule_url(parent: &str, declared: &str) -> Result<String, String> {
    let url = if declared.starts_with("./") || declared.starts_with("../") {
        let (authority, path) = parent
            .strip_prefix("https://")
            .and_then(|value| value.split_once('/'))
            .ok_or_else(|| t!("pacscript.git_submodules").into_owned())?;
        let mut parts: Vec<_> = path.split('/').filter(|part| !part.is_empty()).collect();
        for part in declared.split('/') {
            match part {
                "." => {}
                ".." => {
                    if parts.pop().is_none() {
                        return Err(t!("pacscript.git_submodules").into_owned());
                    }
                }
                "" => return Err(t!("pacscript.git_submodules").into_owned()),
                part => parts.push(part),
            }
        }
        format!("https://{authority}/{}", parts.join("/"))
    } else {
        declared.into()
    };
    if !url.starts_with("https://")
        || url.len() <= 8
        || url.contains(['#', '?'])
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(t!("pacscript.git_https").into_owned());
    }
    Ok(url)
}

impl<F: Fn(GitSource) -> Result<GitSource, String>> SubmoduleContext<'_, F> {
    fn prepare(
        &self,
        root: &Path,
        remote: &str,
        commit: &str,
        prefix: &str,
        ancestors: &mut Vec<(String, String)>,
        records: &mut Vec<Submodule>,
    ) -> Result<(), String> {
        if ancestors.len() >= 16
            || records.len() >= 1000
            || ancestors.contains(&(remote.into(), commit.into()))
        {
            return Err(t!("pacscript.git_submodules").into_owned());
        }
        ancestors.push((remote.into(), commit.into()));
        let tree = crate::sources::run_git(
            Some(root),
            &[
                "ls-tree".into(),
                "-rz".into(),
                "--full-tree".into(),
                commit.into(),
            ],
        )?;
        for entry in tree
            .split(|byte| *byte == 0)
            .filter(|entry| entry.starts_with(b"160000 "))
        {
            let entry = std::str::from_utf8(entry).map_err(|e| e.to_string())?;
            let (header, path) = entry
                .split_once('\t')
                .ok_or_else(|| t!("pacscript.git_submodules").into_owned())?;
            let oid = header
                .split_whitespace()
                .nth(2)
                .filter(|oid| crate::sources::is_commit(oid))
                .ok_or_else(|| t!("pacscript.git_submodules").into_owned())?;
            if path.is_empty()
                || path.chars().any(char::is_control)
                || Path::new(path)
                    .components()
                    .any(|c| !matches!(c, std::path::Component::Normal(value) if value != ".git"))
            {
                return Err(t!("pacscript.git_submodules").into_owned());
            }
            let modules = root.join(".gitmodules");
            if !fs::symlink_metadata(&modules)
                .is_ok_and(|m| m.is_file() && !m.file_type().is_symlink())
            {
                return Err(t!("pacscript.git_submodules").into_owned());
            }
            let config = crate::sources::run_git(
                Some(root),
                &[
                    "config".into(),
                    "--no-includes".into(),
                    "--file".into(),
                    ".gitmodules".into(),
                    "--null".into(),
                    "--get-regexp".into(),
                    r"^submodule\..*\.path$".into(),
                ],
            )?;
            let mut keys = Vec::new();
            for entry in config.split(|b| *b == 0).filter(|entry| !entry.is_empty()) {
                let entry = std::str::from_utf8(entry).map_err(|e| e.to_string())?;
                if let Some((key, value)) = entry.split_once('\n') {
                    if value == path {
                        keys.push(key.trim_end_matches(".path").to_owned() + ".url");
                    }
                }
            }
            if keys.len() != 1 {
                return Err(t!("pacscript.git_submodules").into_owned());
            }
            let url = crate::sources::run_git(
                Some(root),
                &[
                    "config".into(),
                    "--no-includes".into(),
                    "--file".into(),
                    ".gitmodules".into(),
                    "--get".into(),
                    keys[0].clone().into(),
                ],
            )?;
            let url = String::from_utf8(url).map_err(|e| e.to_string())?;
            let url = submodule_url(remote, url.trim_end_matches('\n'))?;
            let destination = root.join(path);
            if destination.exists() {
                fs::remove_dir(&destination).map_err(|e| e.to_string())?;
            }
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let source = (self.resolve)(GitSource {
                remote: GitRemote::Https(url.clone()),
                reference: GitReference::Release(oid.into()),
            })?;
            let prepared = source.prepare(self.cache, self.policy, &destination)?;
            crate::sources::run_git(
                Some(&destination),
                &[
                    "remote".into(),
                    "add".into(),
                    "origin".into(),
                    url.clone().into(),
                ],
            )?;
            let relative = if prefix.is_empty() {
                path.into()
            } else {
                format!("{prefix}/{path}")
            };
            records.push(Submodule {
                directory: relative.clone(),
                commit: prepared.commit.clone(),
            });
            self.prepare(
                &destination,
                &url,
                &prepared.commit,
                &relative,
                ancestors,
                records,
            )?;
        }
        ancestors.pop();
        Ok(())
    }
}

pub(crate) fn first_commit(root: &Path) -> Result<Option<String>, String> {
    let records = prepared_inputs(root)?;
    Ok(records
        .into_iter()
        .find(|record| record.index == 0)
        .map(|record| record.commit))
}

pub(crate) fn prepared_inputs(root: &Path) -> Result<Vec<PreparedInput>, String> {
    serde_json::from_slice(&fs::read(root.join(MANIFEST)).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::PathBuf, process::Command};

    fn git(root: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(root)
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().into()
    }
    fn commit(root: &Path, content: &str) -> String {
        fs::write(root.join("content"), content).unwrap();
        git(root, &["add", "content"]);
        git(root, &["commit", "-qm", content]);
        git(root, &["rev-parse", "HEAD"])
    }
    fn origin(root: &Path) -> PathBuf {
        let origin = root.join("origin");
        fs::create_dir(&origin).unwrap();
        git(&origin, &["init", "-q", "-b", "main"]);
        git(&origin, &["config", "user.name", "Git PAC Test"]);
        git(&origin, &["config", "user.email", "test@example.invalid"]);
        commit(&origin, "one");
        origin
    }
    fn program(source: &str, sum: &str) -> Program {
        crate::pacscript::parse(&format!("source=('{source}')\nsha256sums=('{sum}')\n")).unwrap()
    }
    fn prepare_local(
        program: &Program,
        root: &Path,
        remote: &Path,
        cache: &Cache,
        policy: &CachePolicy,
    ) -> Result<(), String> {
        fs::create_dir_all(root.join("src")).unwrap();
        prepare_with(
            program,
            "amd64",
            "trixie",
            root,
            cache,
            policy,
            |mut source| {
                source.remote = GitRemote::Local(remote.into());
                Ok(source)
            },
        )
    }

    #[test]
    fn git_selectors_and_renames_are_parsed_without_acquisition() {
        for (location, expected) in [
            ("https://example.org/repo.git", GitReference::Head),
            (
                "git+https://example.org/repo#branch=feature/new",
                GitReference::Branch("feature/new".into()),
            ),
            (
                "https://example.org/repo.git#tag=v1.0",
                GitReference::Tag("v1.0".into()),
            ),
            (
                "git+https://example.org/repo.git#commit=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                GitReference::Release("a".repeat(40)),
            ),
        ] {
            let parsed = parse(None, location).unwrap().unwrap();
            assert_eq!(parsed.directory, "repo");
            assert_eq!(parsed.source.reference, expected);
        }
        assert_eq!(
            parse(Some("renamed@unused"), "https://example.org/repo.git")
                .unwrap()
                .unwrap()
                .directory,
            "renamed"
        );
        assert_eq!(
            parse(Some("@unused"), "https://example.org/repo.git")
                .unwrap()
                .unwrap()
                .directory,
            "repo"
        );
        for location in [
            "git+file:///tmp/repo",
            "git+ssh://example.org/repo",
            "https://example.org/repo.git#commit=short",
            "https://example.org/repo.git#branch=../main",
            "https://example.org/repo.git#tag=",
            "https://example.org/repo.git#unknown=main",
            "https://example.org/repo.git#tag=v1#branch=main",
        ] {
            assert!(parse(None, location).is_err(), "{location}");
        }
    }

    #[test]
    fn pac_git_shares_cached_objects_and_respects_ttl_refresh_and_isolation() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let remote = origin(root);
        let first = git(&remote, &["rev-parse", "HEAD"]);
        let program = program("repo::https://example.org/repo.git#branch=main", "SKIP");
        let cache = Cache::new(root.join("cache"));
        prepare_local(
            &program,
            &root.join("first"),
            &remote,
            &cache,
            &CachePolicy::default(),
        )
        .unwrap();
        let second = commit(&remote, "two");
        prepare_local(
            &program,
            &root.join("cached"),
            &remote,
            &cache,
            &CachePolicy::default(),
        )
        .unwrap();
        assert_eq!(first_commit(&root.join("cached")).unwrap(), Some(first));
        fs::write(root.join("first/src/repo/content"), "private edit").unwrap();
        assert_eq!(
            fs::read_to_string(root.join("cached/src/repo/content")).unwrap(),
            "one"
        );
        let refresh = CachePolicy {
            force_refresh: true,
            ..CachePolicy::default()
        };
        prepare_local(&program, &root.join("refreshed"), &remote, &cache, &refresh).unwrap();
        assert_eq!(first_commit(&root.join("refreshed")).unwrap(), Some(second));
        let third = commit(&remote, "three");
        let expired = CachePolicy {
            ttl: std::time::Duration::ZERO,
            force_refresh: false,
        };
        prepare_local(&program, &root.join("expired"), &remote, &cache, &expired).unwrap();
        assert_eq!(
            first_commit(&root.join("expired")).unwrap(),
            Some(third.clone())
        );
        fs::remove_dir_all(cache.root()).unwrap();
        assert_eq!(
            git(&root.join("expired/src/repo"), &["rev-parse", "HEAD"]),
            third
        );
    }

    #[test]
    fn head_annotated_tags_and_full_commits_use_verified_independent_checkouts() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let remote = origin(root);
        let first = git(&remote, &["rev-parse", "HEAD"]);
        git(&remote, &["tag", "-a", "v1", "-m", "release"]);
        let hash = crate::sources::git_source_sha256(&remote, &first).unwrap();
        let head = commit(&remote, "two");
        let program = crate::pacscript::parse(&format!("source=('head::git+https://example.org/repo' 'tagged::https://example.org/repo.git#tag=v1' 'fixed::https://example.org/repo.git#commit={first}')\nsha256sums=('SKIP' '{hash}' '{hash}')\n")).unwrap();
        let cache = Cache::new(root.join("cache"));
        let prepared = root.join("prepared");
        prepare_local(
            &program,
            &prepared,
            &remote,
            &cache,
            &CachePolicy::default(),
        )
        .unwrap();
        assert_eq!(first_commit(&prepared).unwrap(), Some(head));
        assert_eq!(
            git(
                &prepared.join("src/tagged"),
                &["describe", "--exact-match", "--tags"]
            ),
            "v1"
        );
        assert_eq!(
            git(&prepared.join("src/fixed"), &["rev-parse", "HEAD"]),
            first
        );
        assert_eq!(fs::read_dir(cache.root().join("git")).unwrap().count(), 1);
        let invalid = program_with_bad_sum();
        let failed = root.join("failed");
        let error =
            prepare_local(&invalid, &failed, &remote, &cache, &CachePolicy::default()).unwrap_err();
        assert!(error.contains("sha256"), "{error}");
        assert!(!failed.join("src/repo").exists());
        assert!(!failed.join(MANIFEST).exists());
    }
    #[test]
    fn sha512_git_pins_verify_committed_contents() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let remote = origin(root);
        let hash = crate::checksums::git_source_sha512(&remote, "HEAD").unwrap();
        let cache = Cache::new(root.join("cache"));
        let policy = CachePolicy::default();
        let recipe = |sum: &str| {
            crate::pacscript::parse(&format!(
                "source=('https://example.org/repo.git')\nsha512sums=('{sum}')\n"
            ))
            .unwrap()
        };
        prepare_local(
            &recipe(&hash),
            &root.join("verified"),
            &remote,
            &cache,
            &policy,
        )
        .unwrap();
        let invalid = recipe(&"0".repeat(128));
        let error =
            prepare_local(&invalid, &root.join("failed"), &remote, &cache, &policy).unwrap_err();
        assert!(error.contains("sha512"), "{error}");
        assert!(!root.join("failed/src/repo").exists());
    }

    fn program_with_bad_sum() -> Program {
        program("https://example.org/repo.git", &"0".repeat(64))
    }

    #[test]
    fn gitlinks_require_an_explicit_nosubmodules_entry() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let remote = origin(root);
        let commit = git(&remote, &["rev-parse", "HEAD"]);
        git(
            &remote,
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("160000,{commit},child"),
            ],
        );
        git(&remote, &["commit", "-qm", "gitlink"]);
        let mut program = program("repo::https://example.org/repo.git", "SKIP");
        let cache = Cache::new(root.join("cache"));
        assert!(
            prepare_local(
                &program,
                &root.join("refused"),
                &remote,
                &cache,
                &CachePolicy::default()
            )
            .unwrap_err()
            .contains("nosubmodules")
        );
        program.variables.insert(
            "nosubmodules".into(),
            crate::pacscript::Value::Array(vec!["repo".into()]),
        );
        prepare_local(
            &program,
            &root.join("allowed"),
            &remote,
            &cache,
            &CachePolicy::default(),
        )
        .unwrap();
    }

    #[test]
    fn recursive_submodules_use_declared_urls_exact_commits_and_independent_checkouts() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let remote = origin(root);
        let leaf = git(&remote, &["rev-parse", "HEAD"]);
        fs::write(
            remote.join(".gitmodules"),
            "[submodule \"dependency\"]\npath = nested/child\nurl = ../repo.git\n",
        )
        .unwrap();
        git(&remote, &["add", ".gitmodules"]);
        git(
            &remote,
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("160000,{leaf},nested/child"),
            ],
        );
        git(&remote, &["commit", "-qm", "first submodule"]);
        let middle = git(&remote, &["rev-parse", "HEAD"]);
        git(
            &remote,
            &[
                "update-index",
                "--cacheinfo",
                &format!("160000,{middle},nested/child"),
            ],
        );
        git(&remote, &["commit", "-qm", "nested submodule"]);
        let program = program("repo::https://example.org/repo.git", "SKIP");
        let cache = Cache::new(root.join("cache"));
        let destination = root.join("prepared");
        prepare_local(
            &program,
            &destination,
            &remote,
            &cache,
            &CachePolicy::default(),
        )
        .unwrap();
        let records = prepared_inputs(&destination).unwrap();
        assert_eq!(records[0].submodules.len(), 2);
        assert_eq!(records[0].submodules[0].commit, middle);
        assert_eq!(records[0].submodules[1].commit, leaf);
        let child = destination.join("src/repo/nested/child/nested/child");
        assert_eq!(git(&child, &["rev-parse", "HEAD"]), leaf);
        assert_eq!(
            git(&child, &["remote", "get-url", "origin"]),
            "https://example.org/repo.git"
        );
        fs::remove_dir_all(cache.root()).unwrap();
        assert_eq!(fs::read_to_string(child.join("content")).unwrap(), "one");
        assert_eq!(git(&child, &["rev-parse", "HEAD"]), leaf);
        for url in [
            "file:///tmp/child",
            "ssh://example.org/child",
            "../../outside.git",
        ] {
            assert!(
                submodule_url("https://example.org/repo.git", url).is_err(),
                "{url}"
            );
        }
    }
}
