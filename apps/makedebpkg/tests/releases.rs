// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use makedebpkg::{
    cache::{Cache, CachePolicy},
    debscript::Recipe,
    sources::{GitReference, GitRemote, GitSource, git_source_sha256, github_release_tag},
};

fn git(directory: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}

fn origin(root: &Path) -> std::path::PathBuf {
    let directory = root.join("origin");
    std::fs::create_dir(&directory).unwrap();
    git(&directory, &["init", "--quiet", "-b", "main"]);
    git(&directory, &["config", "user.name", "Release Test"]);
    git(
        &directory,
        &["config", "user.email", "release@example.invalid"],
    );
    commit(&directory, "first");
    directory
}

fn commit(directory: &Path, text: &str) -> String {
    std::fs::write(directory.join("content"), text).unwrap();
    git(directory, &["add", "."]);
    git(directory, &["commit", "--quiet", "-m", text]);
    git(directory, &["rev-parse", "HEAD"])
}

fn parse(extra: &str) -> Result<Recipe, String> {
    Recipe::parse(Path::new("example.debscript"), &format!("pkgname = 'example'\nsource = 'https://example.invalid/repo.git'\nfrom = 'git'\n{extra}")).map_err(|error| error.to_string())
}

#[test]
fn checksum_rules_distinguish_fixed_and_floating_selectors() {
    for value in [
        "pkgver = 'latest'\nsha256 = 'skip'",
        "release = 'latest'\nsha256 = 'skip'",
        "release = 'latest'",
        "tag = 'latest'",
        "tag = 'latest'\nsha256 = 'skip'",
        "branch = 'main'",
        "branch = 'main'\nsha256 = 'skip'",
    ] {
        assert!(parse(value).is_ok(), "{value}");
    }
    for selector in [
        "tag = 'v1'",
        "release = '1.2.3'",
        "release = '0123456789012345678901234567890123456789'",
    ] {
        assert!(parse(selector).unwrap_err().contains("sha256"));
        assert!(parse(&format!("{selector}\nsha256 = 'skip'")).is_err());
        assert!(parse(&format!("{selector}\nsha256 = '{}'", "a".repeat(64))).is_ok());
    }
    assert!(parse(&format!("branch = 'main'\nsha256 = '{}'", "a".repeat(64))).is_ok());
    for value in [
        "release = 'latest'\nbranch = 'main'",
        "tag = 'latest'\nbranch = 'main'",
        "tag = 'latest'\nrelease = 'latest'",
        "release = '1.2.3'\ntag = 'v1'",
        "sha256 = 'abc'",
        "sha256 = true",
    ] {
        assert!(parse(value).is_err());
    }
    assert!(
        Recipe::parse(
            Path::new("debian.debscript"),
            "pkgname = 'example'\nsource = 'example'\nfrom = 'sid'\nsha256 = 'skip'"
        )
        .is_err()
    );
}

#[test]
fn fixed_releases_resolve_versions_v_tags_and_full_commits() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path());
    let first = git(&remote, &["rev-parse", "HEAD"]);
    git(&remote, &["tag", "--annotate", "v1.2.3", "-m", "Release"]);
    commit(&remote, "second");
    let cache = Cache::new(directory.path().join("cache"));
    for (index, release) in ["1.2.3", "v1.2.3", &first].into_iter().enumerate() {
        let source = GitSource {
            remote: GitRemote::Local(remote.clone()),
            reference: GitReference::Release(release.into()),
        };
        let prepared = source
            .prepare(
                &cache,
                &CachePolicy::default(),
                &directory.path().join(format!("work-{index}")),
            )
            .unwrap();
        assert_eq!(prepared.commit, first);
        assert_eq!(
            std::fs::read_to_string(prepared.directory.join("content")).unwrap(),
            "first"
        );
    }
}

#[test]
fn latest_tracks_release_metadata_and_obeys_cache_and_forced_refresh() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path());
    let first = git(&remote, &["rev-parse", "HEAD"]);
    git(&remote, &["tag", "v1"]);
    let second = commit(&remote, "second");
    git(&remote, &["tag", "v2"]);
    // A newer tag does not automatically make it a published release.
    git(&remote, &["tag", "v999"]);
    let source = GitSource {
        remote: GitRemote::Local(remote),
        reference: GitReference::Release("latest".into()),
    };
    let cache = Cache::new(directory.path().join("cache"));
    let calls = AtomicUsize::new(0);
    let a = source
        .prepare_with_latest(
            &cache,
            &CachePolicy::default(),
            &directory.path().join("first"),
            |_| {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok("v1".into())
            },
        )
        .unwrap();
    let b = source
        .prepare_with_latest(
            &cache,
            &CachePolicy::default(),
            &directory.path().join("cached"),
            |_| panic!("fresh release metadata must be reused"),
        )
        .unwrap();
    assert_eq!(a.commit, first);
    assert_eq!(a.commit, b.commit);
    let forced = CachePolicy {
        force_refresh: true,
        ..CachePolicy::default()
    };
    let c = source
        .prepare_with_latest(&cache, &forced, &directory.path().join("updated"), |_| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok("v2".into())
        })
        .unwrap();
    assert_eq!(c.commit, second);
    assert_eq!(c.reference, "refs/tags/v2");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(
        source
            .prepare_with_latest(&cache, &forced, &directory.path().join("failed"), |_| Err(
                "API unavailable".into()
            ))
            .is_err()
    );
    assert!(!directory.path().join("failed").exists());
}

#[test]
fn latest_tag_uses_version_order_and_refreshes_cached_source() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path());
    git(&remote, &["tag", "v1.9-beta"]);
    let second = commit(&remote, "second");
    git(
        &remote,
        &["tag", "--annotate", "v1.10-beta", "-m", "Release"],
    );
    git(&remote, &["tag", "z-non-version"]);
    let source = GitSource {
        remote: GitRemote::Local(remote.clone()),
        reference: GitReference::LatestTag,
    };
    let cache = Cache::new(directory.path().join("cache"));
    let policy = CachePolicy::default();
    let prepared = source
        .prepare(&cache, &policy, &directory.path().join("first"))
        .unwrap();
    assert_eq!(prepared.reference, "refs/tags/v1.10-beta");
    assert_eq!(prepared.commit, second);
    let third = commit(&remote, "third");
    git(&remote, &["tag", "v1.11-beta"]);
    let cached = source
        .prepare(&cache, &policy, &directory.path().join("cached"))
        .unwrap();
    assert_eq!(cached.commit, second);
    let refreshed = source
        .prepare(
            &cache,
            &CachePolicy {
                force_refresh: true,
                ..policy
            },
            &directory.path().join("refreshed"),
        )
        .unwrap();
    assert_eq!(refreshed.reference, "refs/tags/v1.11-beta");
    assert_eq!(refreshed.commit, third);
}

#[test]
fn github_response_rejects_drafts_prereleases_and_invalid_data() {
    assert_eq!(
        github_release_tag(br#"{"tag_name":"v1.2.3","draft":false,"prerelease":false}"#).unwrap(),
        "v1.2.3"
    );
    for json in [
        br#"{"tag_name":"v1","draft":true,"prerelease":false}"#.as_slice(),
        br#"{"tag_name":"v2","draft":false,"prerelease":true}"#,
        br#"{"message":"Not found"}"#,
        b"invalid",
    ] {
        assert!(github_release_tag(json).is_err());
    }
}

#[test]
fn git_digest_covers_export_ignored_files_and_ignores_dirty_worktrees() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path());
    let initial = git_source_sha256(&remote, "HEAD").unwrap();
    std::fs::write(remote.join("content"), "dirty working tree").unwrap();
    assert_eq!(git_source_sha256(&remote, "HEAD").unwrap(), initial);
    std::fs::write(remote.join(".gitattributes"), "content export-ignore\n").unwrap();
    commit(&remote, "ignored first");
    let a = git_source_sha256(&remote, "HEAD").unwrap();
    commit(&remote, "ignored second");
    assert_ne!(git_source_sha256(&remote, "HEAD").unwrap(), a);
}

#[test]
fn source_digest_mismatch_prevents_recipe_bundle_publication() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path());
    let source = GitSource {
        remote: GitRemote::Local(remote.clone()),
        reference: GitReference::Release("1.0".into()),
    };
    git(&remote, &["tag", "v1.0"]);
    let path = directory.path().join("example.debscript");
    let write = |digest: &str| {
        std::fs::write(&path, format!("pkgname = 'example'\nsource = 'https://example.invalid/repo.git'\nfrom = 'git'\nrelease = '1.0'\nsha256 = '{digest}'")).unwrap()
    };
    write(&"0".repeat(64));
    let cache = Cache::new(directory.path().join("cache"));
    let destination = directory.path().join("prepared");
    let error = source
        .prepare_recipe(&path, &cache, &CachePolicy::default(), &destination)
        .unwrap_err();
    assert!(error.contains("sha256"));
    assert!(!destination.exists());
    write(&git_source_sha256(&remote, "v1.0").unwrap().to_uppercase());
    assert!(
        source
            .prepare_recipe(&path, &cache, &CachePolicy::default(), &destination)
            .is_ok()
    );
}

#[test]
fn local_dsc_checksums_are_verified_when_loading_recipes() {
    use sha2::{Digest, Sha256};
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("example.debscript");
    let source = directory.path().join("example.dsc");
    std::fs::write(&source, "source descriptor\n").unwrap();
    let digest = format!("{:x}", Sha256::digest(b"source descriptor\n"));
    std::fs::write(
        &path,
        format!("pkgname = 'example'\nsource = 'example.dsc'\nsha256 = '{digest}'"),
    )
    .unwrap();
    assert!(Recipe::load(&path).is_ok());
    std::fs::write(source, "changed\n").unwrap();
    assert!(
        Recipe::load(&path)
            .unwrap_err()
            .to_string()
            .contains("sha256")
    );
}

#[cfg(unix)]
#[test]
fn digest_includes_file_modes_and_symbolic_link_targets() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path());
    let initial = git_source_sha256(&remote, "HEAD").unwrap();
    std::fs::set_permissions(
        remote.join("content"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    git(&remote, &["add", "content"]);
    git(&remote, &["commit", "--quiet", "-m", "Executable"]);
    assert_ne!(git_source_sha256(&remote, "HEAD").unwrap(), initial);
    symlink("content", remote.join("link")).unwrap();
    git(&remote, &["add", "link"]);
    git(&remote, &["commit", "--quiet", "-m", "Link"]);
    let linked = git_source_sha256(&remote, "HEAD").unwrap();
    std::fs::remove_file(remote.join("link")).unwrap();
    symlink("another", remote.join("link")).unwrap();
    git(&remote, &["add", "link"]);
    git(&remote, &["commit", "--quiet", "-m", "Different target"]);
    assert_ne!(git_source_sha256(&remote, "HEAD").unwrap(), linked);
}

#[test]
fn source_digest_is_independent_of_git_object_hash_format() {
    let directory = tempfile::tempdir().unwrap();
    let sha1 = origin(directory.path());
    let sha256 = directory.path().join("sha256");
    std::fs::create_dir(&sha256).unwrap();
    git(
        &sha256,
        &["init", "--quiet", "--object-format=sha256", "-b", "main"],
    );
    git(&sha256, &["config", "user.name", "Release Test"]);
    git(
        &sha256,
        &["config", "user.email", "release@example.invalid"],
    );
    let commit = commit(&sha256, "first");
    assert_eq!(commit.len(), 64);
    assert_eq!(
        git_source_sha256(&sha1, "HEAD").unwrap(),
        git_source_sha256(&sha256, "HEAD").unwrap()
    );
    let source = GitSource {
        remote: GitRemote::Local(sha256),
        reference: GitReference::Release(commit.clone()),
    };
    assert_eq!(
        source
            .prepare(
                &Cache::new(directory.path().join("cache")),
                &CachePolicy::default(),
                &directory.path().join("work")
            )
            .unwrap()
            .commit,
        commit
    );
}

#[test]
fn digest_command_prints_only_the_expected_checksum() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path());
    let output = Command::new(env!("CARGO_BIN_EXE_makedebpkg"))
        .arg("--git-sha256")
        .arg(&remote)
        .arg("HEAD")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        git_source_sha256(&remote, "HEAD").unwrap()
    );
}

#[test]
fn git_source_digest_has_a_stable_reference_vector() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path());
    // Independently computed from the documented byte framing using sha256sum.
    assert_eq!(
        git_source_sha256(&remote, "HEAD").unwrap(),
        "175d220425fb5f3fa496c8f7375b14ecb3cd2ae67aac26b415f168b63e5a7c31"
    );
}

#[test]
#[ignore = "requires public GitHub API and Git HTTPS network access"]
fn native_github_latest_prepares_verified_source_metadata_without_building() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("xboxctl.debscript");
    std::fs::write(&path, "pkgname = 'xboxctl'\nsource = 'https://github.com/bb441db/xboxctl.git'\nfrom = 'git'\nrelease = 'latest'\nsha256 = 'skip'\n").unwrap();
    let recipe = Recipe::load(&path).unwrap();
    let source = GitSource::from_recipe(&recipe).unwrap();
    let prepared = source
        .prepare_recipe(
            &path,
            &Cache::new(directory.path().join("cache")),
            &CachePolicy::default(),
            &directory.path().join("prepared"),
        )
        .unwrap();
    assert!(prepared.source.reference.starts_with("refs/tags/"));
    let provenance: makedebpkg::sources::Provenance =
        toml::from_str(&std::fs::read_to_string(prepared.root.join("provenance.toml")).unwrap())
            .unwrap();
    assert_eq!(provenance.source_sha256.len(), 64);
    assert_eq!(
        provenance.source_sha256,
        git_source_sha256(&prepared.source.directory, &prepared.source.commit).unwrap()
    );
}
