// SPDX-License-Identifier: GPL-3.0-or-later

use makedebpkg::{chroot::Session, planner::Environment};

fn environment(backports: bool) -> Environment {
    Environment {
        suite: "trixie".into(),
        architecture: "amd64".into(),
        backports,
        repositories: Vec::new(),
    }
}

#[test]
fn invalid_sessions_fail_before_filesystem_changes() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("cache");
    assert!(Session::check(&environment(false), 0, &root).is_err());
    assert!(Session::check(&environment(false), 1, std::path::Path::new("relative")).is_err());
    let mut invalid = environment(false);
    invalid.architecture = "amd64'; exit 99; '".into();
    assert!(Session::check(&invalid, 1, &root).is_err());
    assert!(!root.exists());
}

#[test]
fn target_and_repository_policy_separate_persistent_archive_caches() {
    let directory = tempfile::tempdir().unwrap();
    let base = Session::check(&environment(false), 2, directory.path()).unwrap();
    let backports = Session::check(&environment(true), 2, directory.path()).unwrap();
    assert_ne!(base.cache_directory, backports.cache_directory);
    let mut i386 = environment(false);
    i386.architecture = "i386".into();
    let foreign = Session::check(&i386, 1, directory.path()).unwrap();
    assert_ne!(base.cache_directory, foreign.cache_directory);
    assert!(!base.cache_directory.exists());
}

#[cfg(unix)]
fn fake_tool(directory: &std::path::Path, status: u8) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let tool = directory.join("mmdebstrap");
    std::fs::write(
        &tool,
        format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.arguments\"\nexit {status}\n"),
    )
    .unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    tool
}

#[cfg(unix)]
#[test]
fn bootstrap_receives_the_requested_architecture_before_creating_the_chroot() {
    let directory = tempfile::tempdir().unwrap();
    let tool = fake_tool(directory.path(), 0);
    for architecture in ["amd64", "i386", "arm64"] {
        let target = Environment {
            architecture: architecture.into(),
            ..environment(false)
        };
        let session = Session::check(&target, 1, directory.path()).unwrap();
        session.run_with(&tool).unwrap();
        let args = std::fs::read_to_string(directory.path().join("mmdebstrap.arguments")).unwrap();
        let architectures: Vec<_> = args
            .lines()
            .filter(|arg| arg.starts_with("--architectures="))
            .collect();
        assert_eq!(
            architectures,
            [format!("--architectures={architecture}")],
            "{args}"
        );
        assert!(
            args.contains(&format!("= '{architecture}'")),
            "the target verification hook must remain enabled"
        );
    }
}

#[cfg(unix)]
#[test]
fn bootstrap_runs_once_for_multiple_jobs_and_preserves_failures() {
    let directory = tempfile::tempdir().unwrap();
    let tool = fake_tool(directory.path(), 0);
    let session = Session::check(&environment(true), 2, directory.path()).unwrap();
    session.run_with(&tool).unwrap();
    let args = std::fs::read_to_string(directory.path().join("mmdebstrap.arguments")).unwrap();
    assert!(args.contains("--mode=unshare\n"));
    assert!(args.contains("--format=null\n"));
    assert_eq!(args.matches("test -f").count(), 2);
    assert!(args.contains("trixie-backports main"));
    assert!(session.cache_directory.join("archives").is_dir());
    fake_tool(directory.path(), 37);
    assert!(session.run_with(&tool).unwrap_err().contains("37"));
}

#[cfg(unix)]
#[test]
fn explicit_session_check_mode_is_separate_from_recipe_builds() {
    let directory = tempfile::tempdir().unwrap();
    fake_tool(directory.path(), 0);
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_makedebpkg"))
        .args([
            "--check-chroots",
            "--suite",
            "trixie",
            "--arch",
            "amd64",
            "--cache-dir",
        ])
        .arg(directory.path().join("cache"))
        .args([
            "tests/fixtures/debstall-sh.debscript",
            "tests/fixtures/it87-dkms.debscript",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env(
            "PATH",
            format!("{}:/usr/bin:/bin", directory.path().display()),
        )
        .env("XDG_CONFIG_HOME", directory.path())
        .env("LC_ALL", "C")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("No recipe was built"));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr)
            .matches("Checking chroot ")
            .count(),
        1
    );
}

#[test]
#[ignore = "requires native Debian tools, network and Linux namespace permissions"]
fn native_sessions_share_one_root_then_recreate_it_with_cached_archives() {
    let directory = tempfile::tempdir().unwrap();
    let session = Session::check(&environment(false), 2, directory.path()).unwrap();
    session.run().unwrap();
    let count = std::fs::read_dir(session.cache_directory.join("archives"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "deb"))
        .count();
    assert!(count > 0);
    // The marker created by the previous bootstrap must be absent in the new
    // temporary root. Both per-job probes must find the marker in each session.
    session.run().unwrap();
}

#[test]
#[ignore = "requires native Debian, network and Linux namespace permissions"]
fn native_index_cache_refresh_integrity_and_repository_checks() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let cache = std::env::var_os("MAKEDEBPKG_TEST_CACHE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.path().join("cache"));
    let tool = root.path().join("mmdebstrap");
    std::fs::write(
        &tool,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.arguments\"\nexec /usr/bin/mmdebstrap \"$@\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::copy(
        "/usr/share/keyrings/debian-archive-keyring.gpg",
        root.path().join("key.gpg"),
    )
    .unwrap();
    let hash = makedebpkg::output::digest(&root.path().join("key.gpg")).unwrap();
    let repository = root.path().join("security.debscript");
    std::fs::write(&repository, format!("pkgname = 'security-probe-repo'\npkgver = '1.0'\nsource = 'repository'\ntype = 'repository'\narch = ['all']\n[repository]\nuri = 'https://security.debian.org/debian-security'\nsuites = ['trixie-security']\ncomponents = ['main']\nkey = 'key.gpg'\nkey_sha256 = '{hash}'\n")).unwrap();
    let mut target = environment(false);
    target.repositories.push(repository);
    let session = Session::check(&target, 2, &cache).unwrap();
    let run = |session: &Session| {
        session.run_with(&tool).unwrap();
        std::fs::read_to_string(tool.with_extension("arguments")).unwrap()
    };
    assert!(!run(&session).contains("--skip=update"));
    let lists = session.cache_directory.join("lists");
    assert!(std::fs::read_dir(&lists).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("trixie-security")
    }));
    let stamp = session.cache_directory.join("metadata/indexes.success");
    let before = std::fs::read(&stamp).unwrap();
    assert!(run(&session).contains("--skip=update"));
    assert_eq!(std::fs::read(&stamp).unwrap(), before);
    std::fs::write(&stamp, "0\n").unwrap();
    assert!(!run(&session).contains("--skip=update"));
    std::fs::write(lists.join("unexpected-index"), "altered").unwrap();
    assert!(!run(&session).contains("--skip=update"));
    assert!(!lists.join("unexpected-index").exists());
    let forced =
        Session::check(&target, 2, &cache)
            .unwrap()
            .with_policy(makedebpkg::cache::CachePolicy {
                force_refresh: true,
                ..Default::default()
            });
    assert!(!run(&forced).contains("--skip=update"));
}

#[test]
fn check_cli_applies_cache_policy_and_prepares_declared_repositories() {
    let directory = tempfile::tempdir().unwrap();
    fake_tool(directory.path(), 0);
    std::fs::write(directory.path().join("key.gpg"), "fixture key").unwrap();
    let hash = makedebpkg::output::digest(&directory.path().join("key.gpg")).unwrap();
    std::fs::write(directory.path().join("mirror.debscript"), format!("pkgname = 'mirror-repo'\npkgver = '1.0'\nsource = 'repository'\ntype = 'repository'\narch = ['all']\n[repository]\nuri = 'https://example.invalid/debian'\nsuites = ['stable']\ncomponents = ['main']\nkey = 'key.gpg'\nkey_sha256 = '{hash}'\n")).unwrap();
    let recipe = directory.path().join("probe.debscript");
    std::fs::write(&recipe, "pkgname = 'probe'\nsource = 'https://example.invalid/probe.git'\nfrom = 'git'\npkgver = 'latest'\nextramakedepends = ['mirror.debscript']\n").unwrap();
    let run = |options: &[&str]| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_makedebpkg"))
            .args([
                "--check-chroots",
                "--suite",
                "trixie",
                "--arch",
                "amd64",
                "--cache-dir",
            ])
            .arg(directory.path().join("cache"))
            .args(options)
            .arg(&recipe)
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", directory.path().display()),
            )
            .env("XDG_CONFIG_HOME", directory.path())
            .env("LC_ALL", "C")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        // The fake bootstrap exports no lists; provide one checked payload.
        let cache = std::fs::read_dir(directory.path().join("cache/apt"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        std::fs::write(cache.join("lists/fixture"), "verified index").unwrap();
        makedebpkg::cache::record_tree(&cache.join("lists")).unwrap();
        std::fs::read_to_string(directory.path().join("mmdebstrap.arguments")).unwrap()
    };
    let first = run(&[]);
    assert!(first.contains("makedebpkg-rs-repositories-"));
    assert!(first.contains("APT::Update::Error-Mode=any update"));
    assert!(!first.contains("--skip=update"));
    assert!(run(&[]).contains("--skip=update"));
    assert!(!run(&["--cache-ttl-hours", "0"]).contains("--skip=update"));
    assert!(!run(&["--refresh"]).contains("--skip=update"));
    assert!(run(&[]).contains("--skip=update"));
}

#[cfg(unix)]
#[test]
fn cache_writers_are_serialized_for_the_whole_bootstrap() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let tool = directory.path().join("mmdebstrap");
    std::fs::write(
        &tool,
        "#!/bin/sh\nmkdir \"$0.running\" || exit 49\nsleep 0.1\nrmdir \"$0.running\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let session = Session::check(&environment(false), 2, directory.path()).unwrap();
    std::thread::scope(|scope| {
        let first = scope.spawn(|| session.run_with(&tool));
        let second = scope.spawn(|| session.run_with(&tool));
        first.join().unwrap().unwrap();
        second.join().unwrap().unwrap();
    });
}
