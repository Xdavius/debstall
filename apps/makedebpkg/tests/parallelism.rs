// SPDX-License-Identifier: GPL-3.0-or-later

use makedebpkg::{
    config::Config,
    planner::Plan,
    sources::{GitRemote, GitSource},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn checked(command: &mut Command) {
    assert!(command.status().unwrap().success(), "{command:?}");
}

#[test]
#[ignore = "requires native Debian, network and Linux namespace permissions; tiny data packages only"]
fn native_builds_apply_each_recipe_limit_and_pac_ncpu_matches_nproc() {
    let root = tempfile::tempdir().unwrap();
    let origin = root.path().join("origin");
    fs::create_dir(&origin).unwrap();
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.name", "Parallelism Test"],
        vec!["config", "user.email", "test@example.invalid"],
    ] {
        checked(Command::new("git").arg("-C").arg(&origin).args(args));
    }
    fs::write(origin.join("Makefile"), "all:\n\tprintf '%s\\n' \"$$DEB_BUILD_OPTIONS\" \"$$CARGO_BUILD_JOBS\" '$(MAKEFLAGS)' > tasks\n\tnproc >> tasks\ntest:\n\ttest -s tasks\ninstall:\n\tinstall -Dm644 tasks $(DESTDIR)/usr/share/parallelism-probe/tasks\nclean:\n\trm -f tasks\n").unwrap();
    checked(
        Command::new("git")
            .arg("-C")
            .arg(&origin)
            .args(["add", "."]),
    );
    checked(Command::new("git").arg("-C").arg(&origin).args([
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qm",
        "tiny parallelism fixture",
    ]));
    let detected = Command::new("nproc")
        .env_remove("OMP_NUM_THREADS")
        .env_remove("OMP_THREAD_LIMIT")
        .output()
        .unwrap();
    assert!(detected.status.success());
    let available = String::from_utf8(detected.stdout)
        .unwrap()
        .trim()
        .parse::<usize>()
        .unwrap();
    let cases = [
        ("tasks-all", None, available),
        ("tasks-fixed", Some("'3'"), 3),
        (
            "tasks-subtract",
            Some("'-2'"),
            available.saturating_sub(2).max(1),
        ),
        ("tasks-divide", Some("':3'"), (available / 3).max(1)),
        ("tasks-floor", Some("0"), 1),
    ];
    let mut paths = Vec::new();
    for (name, limit, _) in cases {
        let path = root.path().join(format!("{name}.debscript"));
        let limit = limit
            .map(|value| format!("nproc_limit = {value}\n"))
            .unwrap_or_default();
        fs::write(&path, format!("pkgname='{name}'\npkgver='1'\nsource='https://example.invalid/parallelism.git'\nfrom='git'\nsha256='skip'\nbuildsystem='makefile'\narch=['all']\n{limit}")).unwrap();
        paths.push(path);
    }
    if makedebpkg::translator::executable("pacscript").is_some() {
        let path = root.path().join("tasks-pac.pacscript");
        fs::write(&path, "pkgname=tasks-pac\npkgver=1\narch=(all)\nbuild() { test \"$NCPU\" = \"$(nproc)\"; printf '%s\\n' \"$DEB_BUILD_OPTIONS\" \"$CARGO_BUILD_JOBS\" \"$NCPU\" > tasks; }\npackage() { install -Dm644 tasks \"$pkgdir/usr/share/parallelism-probe/tasks\"; }\n").unwrap();
        paths.push(path);
    }
    let config = Config {
        suite: Some("trixie".into()),
        architectures: vec!["amd64".into()],
        cache_dir: Some(
            std::env::var_os("MAKEDEBPKG_TEST_CACHE")
                .map(PathBuf::from)
                .unwrap_or_else(|| root.path().join("cache")),
        ),
        ..Config::default()
    };
    let plan = Plan::prepare(&paths, &config).unwrap();
    assert_eq!(
        plan.groups.len(),
        1,
        "different CPU limits must still share a chroot"
    );
    let executable = std::env::var_os("MAKEDEBPKG_TEST_ENGINE")
        .map(PathBuf::from)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_makedebpkg").into());
    let packages = makedebpkg::engine::run_with_sources(
        &plan,
        &config,
        &root.path().join("output"),
        &executable,
        |job| {
            let mut source = GitSource::from_recipe(&job.recipe)?;
            source.remote = GitRemote::Local(origin.clone());
            Ok(source)
        },
    )
    .unwrap();
    assert_eq!(packages.len(), paths.len());
    for package in packages {
        let name = Command::new("dpkg-deb")
            .arg("-f")
            .arg(&package)
            .arg("Package")
            .output()
            .unwrap();
        assert!(name.status.success());
        let name = String::from_utf8(name.stdout).unwrap();
        let name = name.trim();
        let expected = cases
            .iter()
            .find(|(candidate, _, _)| *candidate == name)
            .map(|(_, _, count)| *count)
            .unwrap_or(available);
        let extracted = root.path().join(format!("extracted-{name}"));
        checked(
            Command::new("dpkg-deb")
                .arg("-x")
                .arg(&package)
                .arg(&extracted),
        );
        let values =
            fs::read_to_string(extracted.join(Path::new("usr/share/parallelism-probe/tasks")))
                .unwrap();
        let lines: Vec<_> = values.lines().collect();
        assert!(
            lines[0]
                .split_whitespace()
                .any(|option| option == format!("parallel={expected}")),
            "{name}: {values}"
        );
        assert_eq!(lines[1], expected.to_string(), "{name}");
        if name == "tasks-pac" {
            assert_eq!(lines[2], available.to_string());
        } else {
            assert!(
                lines[2]
                    .split_whitespace()
                    .any(|flag| flag == format!("-j{expected}") || expected == 1 && flag == "-j1"),
                "{name}: {values}"
            );
            assert_eq!(lines[3], available.to_string());
        }
        eprintln!("{name}: {expected} tasks validated (nproc={available})");
    }
}
