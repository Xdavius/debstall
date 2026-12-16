// SPDX-License-Identifier: GPL-3.0-or-later

use makedebpkg_rs::{build::Environment, chroot::Session};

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
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_makedebpkg-rs"))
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
            "tests/fixtures/debstall.debscript",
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
