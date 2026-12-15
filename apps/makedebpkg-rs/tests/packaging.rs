// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;
use std::process::Command;

use makedebpkg_rs::{
    cache::{Cache, CachePolicy},
    packaging::generate_makefile,
    sources::{GitReference, GitRemote, GitSource, PreparedRecipe},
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

fn prepared(root: &Path, fields: &str, split: bool) -> PreparedRecipe {
    let origin = root.join("origin");
    std::fs::create_dir(&origin).unwrap();
    git(&origin, &["init", "--quiet", "-b", "main"]);
    git(&origin, &["config", "user.name", "Packaging Test"]);
    git(
        &origin,
        &["config", "user.email", "packaging@example.invalid"],
    );
    let source = if split {
        origin.join("app")
    } else {
        origin.clone()
    };
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(
        source.join("hello.c"),
        "#include <stdio.h>\nint main(void) { puts(\"hello from debscript\"); return 0; }\n",
    )
    .unwrap();
    std::fs::write(source.join("Makefile"), "all: hello\nhello: hello.c\n\t$(CC) $(CPPFLAGS) $(CFLAGS) $(LDFLAGS) -o $@ $<\ntest: hello\n\t./hello\ninstall: hello\n\tinstall -Dm755 hello $(DESTDIR)$(PREFIX)/bin/hello-debscript\n\tinstall -Dm644 example.conf $(DESTDIR)/etc/example.conf\n\tinstall -Dm644 example.conf $(DESTDIR)$(PREFIX)/share/hello-debscript/settings.conf\nclean:\n\trm -f hello\n").unwrap();
    std::fs::write(source.join("example.conf"), "enabled=yes\n").unwrap();
    if split {
        std::fs::create_dir(origin.join("data")).unwrap();
        std::fs::write(origin.join("data/message"), "packaged data\n").unwrap();
        std::fs::write(origin.join("data/Makefile"), "all:\n\ttrue\ninstall:\n\tinstall -Dm644 message $(DESTDIR)$(PREFIX)/share/hello-debscript/message\nclean:\n\ttrue\n").unwrap();
    }
    std::fs::write(origin.join("LICENSE"), "Copyright 2026 Packaging Test\nPermission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby granted.\n").unwrap();
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "--quiet", "-m", "Test project"]);
    let recipe = root.join("example.debscript");
    let checksum = makedebpkg_rs::sources::git_source_sha256(&origin, "HEAD").unwrap();
    std::fs::write(&recipe, format!("source = 'https://example.invalid/project.git'\nfrom = 'git'\nbranch = 'main'\nsha256 = '{checksum}'\nbuildsystem = 'makefile'\n{fields}")).unwrap();
    GitSource {
        remote: GitRemote::Local(origin),
        reference: GitReference::Branch("main".into()),
    }
    .prepare_recipe(
        &recipe,
        &Cache::new(root.join("cache")),
        &CachePolicy::default(),
        &root.join("prepared"),
    )
    .unwrap()
}

#[test]
fn makefile_metadata_uses_debscript_versions_and_native_dependency_fields() {
    let directory = tempfile::tempdir().unwrap();
    let prepared = prepared(
        directory.path(),
        "pkgname = 'hello-native'\npkgver = '1.2.3'\npkgrel = '2'\nmakedepends = ['gcc>=12']\ndepends = ['libc6>=2.36']\npkgdesc = '''Small test\nLong description\n\nLast paragraph'''\nbackup = ['etc/example.conf', 'usr/share/hello-debscript/settings.conf']",
        false,
    );
    let generated = generate_makefile(&prepared, "trixie").unwrap();
    assert_eq!(generated.version, "1.2.3-debscript2");
    let control = std::fs::read_to_string(generated.directory.join("control")).unwrap();
    assert!(control.contains("debhelper-compat (= 13), gcc (>= 12), make"));
    assert!(control.contains("${misc:Depends}, ${shlibs:Depends}, libc6 (>= 2.36)"));
    assert!(control.contains("\n .\n Last paragraph\n"));
    assert_eq!(
        std::fs::read_to_string(generated.directory.join("hello-native.conffiles")).unwrap(),
        "/usr/share/hello-debscript/settings.conf\n"
    );
}

#[test]
fn split_packages_use_separate_destinations_and_package_metadata() {
    let directory = tempfile::tempdir().unwrap();
    let prepared = prepared(
        directory.path(),
        "pkgbase = 'hello-source'\npkgname = ['hello-native', 'hello-data']\npkgver = '1.0'\ndepends = ['shared-library']\n[package.hello-native]\nsourcedir = 'app'\ndepends = ['native-library']\n[package.hello-data]\nsourcedir = 'data'\npkgdesc = 'Project data'",
        true,
    );
    let generated = generate_makefile(&prepared, "trixie").unwrap();
    let rules = std::fs::read_to_string(generated.directory.join("rules")).unwrap();
    assert!(rules.contains("--sourcedirectory='app' --destdir=debian/hello-native"));
    assert!(rules.contains("--sourcedirectory='data' --destdir=debian/hello-data"));
    let control = std::fs::read_to_string(generated.directory.join("control")).unwrap();
    assert!(control.contains("Source: hello-source"));
    assert!(control.contains("shared-library, native-library"));
    assert!(control.contains("Description: Project data"));
}

#[test]
fn existing_packaging_and_modified_snapshots_are_never_silently_overwritten() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("local"), "original").unwrap();
    let prepared = prepared(
        directory.path(),
        "pkgname = 'hello-native'\npkgver = '1.0'\nlocal_files = ['local:/usr/share/hello-debscript/local']",
        false,
    );
    std::fs::write(prepared.root.join(&prepared.inputs[0].snapshot), "modified").unwrap();
    assert!(generate_makefile(&prepared, "trixie").is_err());
    assert!(!prepared.source.directory.join("debian").exists());
    std::fs::create_dir(prepared.source.directory.join("debian")).unwrap();
    std::fs::write(
        prepared.source.directory.join("debian/control"),
        "existing metadata",
    )
    .unwrap();
    assert!(generate_makefile(&prepared, "trixie").is_err());
    assert_eq!(
        std::fs::read_to_string(prepared.source.directory.join("debian/control")).unwrap(),
        "existing metadata"
    );
}

#[test]
fn shell_metacharacters_in_source_paths_do_not_become_make_expansions() {
    let directory = tempfile::tempdir().unwrap();
    let mut prepared = prepared(
        directory.path(),
        "pkgname = 'hello-native'\npkgver = '1.0'",
        false,
    );
    let name = "source $(shell touch SHOULD_NOT_EXIST) with ' quote";
    std::fs::create_dir(prepared.source.directory.join(name)).unwrap();
    prepared.recipe.sourcedir = Some(name.into());
    let generated = generate_makefile(&prepared, "trixie").unwrap();
    let rules = std::fs::read_to_string(generated.directory.join("rules")).unwrap();
    assert!(rules.contains("$$(shell touch SHOULD_NOT_EXIST)"));
    let output = Command::new("make")
        .args(["-f", "debian/rules", "-n", "override_dh_auto_build"])
        .current_dir(&prepared.source.directory)
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(!prepared.source.directory.join("SHOULD_NOT_EXIST").exists());
}

#[cfg(unix)]
#[test]
fn local_executable_modes_survive_private_input_snapshots() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("local"), "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(
        directory.path().join("local"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let prepared = prepared(
        directory.path(),
        "pkgname = 'hello-native'\npkgver = '1.0'\nlocal_files = ['local:/usr/bin/local-example']",
        false,
    );
    assert_eq!(prepared.inputs[0].mode, 0o755);
    assert_eq!(
        std::fs::metadata(prepared.root.join(&prepared.inputs[0].snapshot))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    let generated = generate_makefile(&prepared, "trixie").unwrap();
    assert!(
        std::fs::read_to_string(generated.directory.join("rules"))
            .unwrap()
            .contains("install -Dm755 -- debian/local-files/0")
    );
}

#[test]
#[ignore = "requires Debian packaging tools, compiler and an unprivileged user"]
fn native_makefile_build_produces_inspectable_split_debs() {
    for (new, relation, old) in [
        ("1.0-debscript2", "gt", "1.0-debscript1"),
        ("1.0-debscript1", "lt", "1.0-debstall1"),
        ("1.0-debscript1", "lt", "1.0-pacstall1"),
        ("2.0-debscript1", "gt", "1.0-debstall1"),
    ] {
        assert!(
            Command::new("dpkg")
                .args(["--compare-versions", new, relation, old])
                .status()
                .unwrap()
                .success()
        );
    }
    let directory = tempfile::tempdir().unwrap();
    let prepared = prepared(
        directory.path(),
        "pkgbase = 'hello-source'\npkgname = ['hello-native', 'hello-data']\npkgver = '1.0'\nmakedepends = ['gcc']\n[package.hello-native]\nsourcedir = 'app'\nbackup = ['etc/example.conf', 'usr/share/hello-debscript/settings.conf']\n[package.hello-data]\nsourcedir = 'data'",
        true,
    );
    let generated = generate_makefile(&prepared, "trixie").unwrap();
    let artifacts = makedebpkg_rs::build::debian::build(&prepared, &generated, 1).unwrap();
    assert_eq!(artifacts.packages.len(), 2);
    let extracted = directory.path().join("installed");
    for package in &artifacts.packages {
        assert!(
            Command::new("dpkg-deb")
                .arg("--extract")
                .arg(package)
                .arg(&extracted)
                .status()
                .unwrap()
                .success()
        );
    }
    let output = Command::new(extracted.join("usr/bin/hello-debscript"))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "hello from debscript\n"
    );
    assert_eq!(
        std::fs::read_to_string(extracted.join("usr/share/hello-debscript/message")).unwrap(),
        "packaged data\n"
    );
    let control = directory.path().join("control");
    assert!(
        Command::new("dpkg-deb")
            .arg("--control")
            .arg(&artifacts.packages[0])
            .arg(&control)
            .status()
            .unwrap()
            .success()
    );
    let conffiles = std::fs::read_to_string(control.join("conffiles")).unwrap();
    assert_eq!(
        conffiles
            .lines()
            .filter(|line| *line == "/etc/example.conf")
            .count(),
        1
    );
    assert!(conffiles.contains("/usr/share/hello-debscript/settings.conf"));
    let fields = Command::new("dpkg-deb")
        .arg("--field")
        .arg(&artifacts.packages[0])
        .arg("Depends")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&fields.stdout).contains("libc6"));
    let data_fields = Command::new("dpkg-deb")
        .arg("--field")
        .arg(&artifacts.packages[1])
        .arg("Depends")
        .output()
        .unwrap();
    assert!(data_fields.status.success());
    assert!(!String::from_utf8_lossy(&data_fields.stdout).contains("libc6"));
}

#[test]
fn split_installation_ambiguity_fails_before_metadata_publication() {
    let directory = tempfile::tempdir().unwrap();
    let prepared = prepared(
        directory.path(),
        "pkgname = ['hello-native', 'hello-data']\npkgver = '1.0'",
        false,
    );
    assert!(generate_makefile(&prepared, "trixie").is_err());
    assert!(!prepared.source.directory.join("debian").exists());
}

#[test]
fn branch_versions_and_architecture_independent_metadata_have_explicit_defaults() {
    let directory = tempfile::tempdir().unwrap();
    let prepared = prepared(
        directory.path(),
        "pkgname = 'hello-native'\narch = ['all']",
        false,
    );
    let generated = generate_makefile(&prepared, "trixie").unwrap();
    assert!(generated.version.starts_with("0~git"));
    assert!(
        generated
            .version
            .ends_with(&format!(".{}-debscript1", &prepared.source.commit[..12]))
    );
    let control = std::fs::read_to_string(generated.directory.join("control")).unwrap();
    assert!(control.contains("Architecture: all"));
    assert!(!control.contains("${shlibs:Depends}"));
}

#[test]
fn unsupported_compat_levels_and_zero_build_jobs_fail_before_execution() {
    let directory = tempfile::tempdir().unwrap();
    let mut prepared = prepared(
        directory.path(),
        "pkgname = 'hello-native'\npkgver = '1.0'\nmakedepends = ['debhelper-compat>=14']",
        false,
    );
    assert!(generate_makefile(&prepared, "trixie").is_err());
    assert!(!prepared.source.directory.join("debian").exists());
    prepared.recipe.makedepends.clear();
    let generated = generate_makefile(&prepared, "trixie").unwrap();
    assert!(makedebpkg_rs::build::debian::build(&prepared, &generated, 0).is_err());
}
