// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::process::Command;

use makedebpkg::{
    cache::{Cache, CachePolicy},
    sources::{GitReference, GitRemote, GitSource},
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

fn origin(root: &Path, name: &str) -> PathBuf {
    let directory = root.join(name);
    std::fs::create_dir(&directory).unwrap();
    git(&directory, &["init", "--quiet", "-b", "main"]);
    git(&directory, &["config", "user.name", "Source Test"]);
    git(
        &directory,
        &["config", "user.email", "source@example.invalid"],
    );
    commit(&directory, "first");
    directory
}

fn commit(directory: &Path, text: &str) -> String {
    std::fs::write(directory.join("content"), text).unwrap();
    git(directory, &["add", "content"]);
    git(directory, &["commit", "--quiet", "-m", text]);
    git(directory, &["rev-parse", "HEAD"])
}

fn branch(origin: &Path) -> GitSource {
    GitSource {
        remote: GitRemote::Local(origin.into()),
        reference: GitReference::Branch("main".into()),
    }
}

#[test]
fn fresh_sources_are_reused_and_forced_refresh_resolves_new_commit() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path(), "origin");
    let cache = Cache::new(directory.path().join("cache"));
    let source = branch(&remote);
    let first = source
        .prepare(
            &cache,
            &CachePolicy::default(),
            &directory.path().join("first"),
        )
        .unwrap();
    assert!(first.refreshed);
    assert_eq!(first.reference, "refs/heads/main");
    let second_commit = commit(&remote, "second");
    let second = source
        .prepare(
            &cache,
            &CachePolicy::default(),
            &directory.path().join("second"),
        )
        .unwrap();
    assert!(!second.refreshed);
    assert_eq!(first.commit, second.commit);
    assert_eq!(
        std::fs::read_to_string(second.directory.join("content")).unwrap(),
        "first"
    );
    let policy = CachePolicy {
        force_refresh: true,
        ..CachePolicy::default()
    };
    let third = source
        .prepare(&cache, &policy, &directory.path().join("third"))
        .unwrap();
    assert!(third.refreshed);
    assert_eq!(third.commit, second_commit);
    assert_eq!(git(&third.directory, &["rev-parse", "HEAD"]), second_commit);
    assert!(
        !Command::new("git")
            .args(["symbolic-ref", "--quiet", "HEAD"])
            .current_dir(&third.directory)
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn annotated_tags_and_head_resolve_to_exact_commits() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path(), "origin");
    let original = git(&remote, &["rev-parse", "HEAD"]);
    git(&remote, &["tag", "--annotate", "v1", "-m", "Release one"]);
    commit(&remote, "second");
    let cache = Cache::new(directory.path().join("cache"));
    let tagged = GitSource {
        remote: GitRemote::Local(remote.clone()),
        reference: GitReference::Tag("v1".into()),
    };
    let tag = tagged
        .prepare(
            &cache,
            &CachePolicy::default(),
            &directory.path().join("tag"),
        )
        .unwrap();
    assert_eq!(tag.commit, original);
    assert_eq!(
        git(&tag.directory, &["cat-file", "-t", "refs/tags/v1"]),
        "tag"
    );
    let head = GitSource {
        remote: GitRemote::Local(remote.clone()),
        reference: GitReference::Head,
    };
    let head = head
        .prepare(
            &cache,
            &CachePolicy::default(),
            &directory.path().join("head"),
        )
        .unwrap();
    assert_eq!(head.commit, git(&remote, &["rev-parse", "HEAD"]));
    assert_ne!(head.commit, tag.commit);
}

#[test]
fn failed_refresh_does_not_publish_a_worktree_or_renew_metadata() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path(), "origin");
    let source = branch(&remote);
    let cache = Cache::new(directory.path().join("cache"));
    let first = source
        .prepare(
            &cache,
            &CachePolicy::default(),
            &directory.path().join("first"),
        )
        .unwrap();
    let marker = std::fs::read_dir(cache.root().join("metadata"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let previous = std::fs::read(&marker).unwrap();
    git(&remote, &["update-ref", "-d", "refs/heads/main"]);
    let policy = CachePolicy {
        force_refresh: true,
        ..CachePolicy::default()
    };
    assert!(
        source
            .prepare(&cache, &policy, &directory.path().join("failed"))
            .is_err()
    );
    assert!(!directory.path().join("failed").exists());
    assert_eq!(std::fs::read(&marker).unwrap(), previous);
    git(&remote, &["update-ref", "refs/heads/main", &first.commit]);
    assert!(
        source
            .prepare(&cache, &policy, &directory.path().join("recovered"))
            .is_ok()
    );
}

#[test]
fn worktrees_are_independent_and_existing_destinations_are_preserved() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path(), "origin");
    let cache = Cache::new(directory.path().join("cache"));
    let destination = directory.path().join("worktree");
    std::fs::create_dir(&destination).unwrap();
    std::fs::write(destination.join("user-file"), "preserve me").unwrap();
    assert!(
        branch(&remote)
            .prepare(&cache, &CachePolicy::default(), &destination)
            .is_err()
    );
    assert!(!cache.root().exists());
    assert_eq!(
        std::fs::read_to_string(destination.join("user-file")).unwrap(),
        "preserve me"
    );
    let prepared = branch(&remote)
        .prepare(
            &cache,
            &CachePolicy::default(),
            &directory.path().join("prepared"),
        )
        .unwrap();
    std::fs::remove_dir_all(cache.root()).unwrap();
    assert_eq!(
        git(&prepared.directory, &["rev-parse", "HEAD"]),
        prepared.commit
    );
    assert!(
        !prepared
            .directory
            .join(".git/objects/info/alternates")
            .exists()
    );
    assert_eq!(
        std::fs::read_to_string(prepared.directory.join("content")).unwrap(),
        "first"
    );
}

#[test]
fn concurrent_recipes_share_one_refresh_and_keep_separate_worktrees() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path(), "origin");
    let source = branch(&remote);
    let cache = Cache::new(directory.path().join("cache"));
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| source.prepare(&cache, &CachePolicy::default(), &first));
        let b = scope.spawn(|| source.prepare(&cache, &CachePolicy::default(), &second));
        (a.join().unwrap().unwrap(), b.join().unwrap().unwrap())
    });
    assert_eq!(a.commit, b.commit);
    assert_ne!(a.directory, b.directory);
    assert_ne!(a.refreshed, b.refreshed);
    std::fs::write(a.directory.join("content"), "recipe one changes").unwrap();
    assert_eq!(
        std::fs::read_to_string(b.directory.join("content")).unwrap(),
        "first"
    );
}

#[test]
fn invalid_references_are_rejected_before_cache_creation() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path(), "origin");
    let cache = Cache::new(directory.path().join("cache"));
    for reference in [
        GitReference::Branch("--option".into()),
        GitReference::Branch("../escape".into()),
        GitReference::Tag("invalid tag".into()),
    ] {
        let source = GitSource {
            remote: GitRemote::Local(remote.clone()),
            reference,
        };
        assert!(
            source
                .prepare(
                    &cache,
                    &CachePolicy::default(),
                    &directory.path().join("work")
                )
                .is_err()
        );
    }
    assert!(!cache.root().exists());
}

#[test]
fn branch_freshness_is_independent_while_objects_share_one_repository() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path(), "origin");
    git(&remote, &["branch", "stable"]);
    commit(&remote, "main changes");
    let cache = Cache::new(directory.path().join("cache"));
    let main = branch(&remote)
        .prepare(
            &cache,
            &CachePolicy::default(),
            &directory.path().join("main"),
        )
        .unwrap();
    let stable = GitSource {
        remote: GitRemote::Local(remote),
        reference: GitReference::Branch("stable".into()),
    }
    .prepare(
        &cache,
        &CachePolicy::default(),
        &directory.path().join("stable"),
    )
    .unwrap();
    assert!(stable.refreshed);
    assert_ne!(main.commit, stable.commit);
    assert_eq!(
        std::fs::read_dir(cache.root().join("git")).unwrap().count(),
        1
    );
    assert_eq!(
        std::fs::read_dir(cache.root().join("metadata"))
            .unwrap()
            .count(),
        2
    );
}

#[test]
fn existing_freshness_does_not_hide_a_missing_cached_repository() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path(), "origin");
    let source = branch(&remote);
    let cache = Cache::new(directory.path().join("cache"));
    source
        .prepare(
            &cache,
            &CachePolicy::default(),
            &directory.path().join("first"),
        )
        .unwrap();
    let entry = std::fs::read_dir(cache.root().join("git"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::remove_dir_all(entry.join("repository.git")).unwrap();
    let prepared = source
        .prepare(
            &cache,
            &CachePolicy::default(),
            &directory.path().join("recovered"),
        )
        .unwrap();
    assert!(prepared.refreshed);
    assert_eq!(prepared.commit, git(&remote, &["rev-parse", "HEAD"]));
}

#[cfg(unix)]
#[test]
fn source_subdirectories_cannot_follow_links_outside_the_checkout() {
    use std::os::unix::fs::symlink;
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path(), "origin");
    std::fs::create_dir(remote.join("inside")).unwrap();
    std::fs::write(remote.join("inside/file"), "source").unwrap();
    symlink(directory.path(), remote.join("outside")).unwrap();
    git(&remote, &["add", "inside", "outside"]);
    git(&remote, &["commit", "--quiet", "-m", "Add directories"]);
    let cache = Cache::new(directory.path().join("cache"));
    let prepared = branch(&remote)
        .prepare(
            &cache,
            &CachePolicy::default(),
            &directory.path().join("work"),
        )
        .unwrap();
    assert!(prepared.source_directory("inside").is_ok());
    for value in ["outside", "../origin", "/tmp", "missing", "content"] {
        assert!(prepared.source_directory(value).is_err(), "{value}");
    }
}

#[test]
fn concurrent_publications_cannot_overwrite_the_same_destination() {
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path(), "origin");
    let source = branch(&remote);
    let cache = Cache::new(directory.path().join("cache"));
    let destination = directory.path().join("same");
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| source.prepare(&cache, &CachePolicy::default(), &destination));
        let b = scope.spawn(|| source.prepare(&cache, &CachePolicy::default(), &destination));
        (a.join().unwrap(), b.join().unwrap())
    });
    assert_ne!(a.is_ok(), b.is_ok());
    assert_eq!(
        std::fs::read_to_string(destination.join("content")).unwrap(),
        "first"
    );
}

#[test]
fn inherited_git_environment_does_not_redirect_source_operations() {
    if std::env::var_os("DEBSTALL_GIT_ENV_TEST").is_none() {
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "inherited_git_environment_does_not_redirect_source_operations",
            ])
            .env("DEBSTALL_GIT_ENV_TEST", "1")
            .env("GIT_DIR", "/nonexistent-git-directory")
            .env("GIT_WORK_TREE", "/nonexistent-worktree")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path(), "origin");
    let cache = Cache::new(directory.path().join("cache"));
    assert!(
        branch(&remote)
            .prepare(
                &cache,
                &CachePolicy::default(),
                &directory.path().join("work")
            )
            .is_ok()
    );
}

#[cfg(unix)]
#[test]
fn new_cached_sources_and_worktrees_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path(), "origin");
    let cache = Cache::new(directory.path().join("cache"));
    let prepared = branch(&remote)
        .prepare(
            &cache,
            &CachePolicy::default(),
            &directory.path().join("work"),
        )
        .unwrap();
    let entry = std::fs::read_dir(cache.root().join("git"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    for path in [entry, prepared.directory] {
        assert_eq!(
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
}

#[test]
fn explicit_selectors_distinguish_an_exact_tag_and_commit_from_moving_refs() {
    use makedebpkg::debscript::Recipe;

    let directory = tempfile::tempdir().unwrap();
    let remote = origin(directory.path(), "origin");
    let older = git(&remote, &["rev-parse", "HEAD"]);
    git(&remote, &["tag", "latest"]);
    let newer = commit(&remote, "second");
    git(&remote, &["tag", "v2.0"]);

    let fields = "pkgname='example'\nsource='https://example.invalid/project.git'\n";
    let cache = Cache::new(directory.path().join("cache"));
    let digest = "a".repeat(64);
    for (selector, version, expected_commit, reference) in [
        ("git", "latest", &newer, "HEAD"),
        ("git:branch:main", "latest", &newer, "refs/heads/main"),
        ("git:tag", "latest", &newer, "refs/tags/v2.0"),
        ("git:tag:latest", "1.0", &older, "refs/tags/latest"),
        (
            &format!("git:commit:{}", older.to_ascii_uppercase()),
            "1.0",
            &older,
            &older,
        ),
    ] {
        let recipe = Recipe::parse(
            Path::new("example.debscript"),
            &format!("{fields}from='{selector}'\npkgver='{version}'\nsha256='{digest}'\n"),
        )
        .unwrap();
        let mut source = GitSource::from_recipe(&recipe).unwrap();
        source.remote = GitRemote::Local(remote.clone());
        let target = tempfile::tempdir_in(directory.path()).unwrap();
        let prepared = source
            .prepare(
                &cache,
                &CachePolicy::default(),
                &target.path().join("checkout"),
            )
            .unwrap();
        assert_eq!(&prepared.commit, expected_commit);
        assert_eq!(prepared.reference, reference);
    }

    for suffix in [
        "from='git'".to_owned(),
        "from='git:branch:main'".to_owned(),
        "from='git:branch:'\npkgver='latest'".to_owned(),
        "from='git:release'\npkgver='latest'\ntag='v1'".to_owned(),
        "from='git:commit:ab01'\npkgver='1.0'".to_owned(),
        format!("from='git:tag:latest'\npkgver='latest'\nsha256='{digest}'"),
        format!("from='git:commit:{older}'\npkgver='latest'\nsha256='{digest}'"),
    ] {
        assert!(
            Recipe::parse(
                Path::new("example.debscript"),
                &format!("{fields}{suffix}\n"),
            )
            .is_err(),
            "{suffix}"
        );
    }
}
