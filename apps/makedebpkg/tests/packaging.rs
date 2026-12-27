// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;
use std::process::Command;

use makedebpkg::{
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
    std::fs::create_dir_all(origin.join("docs/nested")).unwrap();
    std::fs::write(origin.join("docs/.hidden"), "hidden").unwrap();
    std::fs::write(origin.join("docs/nested/a file"), "nested").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(
        origin.join("docs/nested/a file"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    std::os::unix::fs::symlink("nested/a file", origin.join("docs/link")).unwrap();
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "--quiet", "-m", "Test project"]);
    let recipe = root.join("example.debscript");
    let checksum = makedebpkg::sources::git_source_sha256(&origin, "HEAD").unwrap();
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
fn folder_mappings_install_complete_trees_into_the_selected_package() {
    use std::os::unix::fs::PermissionsExt;
    for (fields, name, split) in [
        (
            "pkgname = 'hello-native'\nfolders = ['docs:/usr/share/example/docs']",
            "hello-native",
            false,
        ),
        (
            "pkgname = ['hello-native', 'hello-data']\n[package.hello-native]\nsourcedir = 'app'\n[package.hello-data]\nsourcedir = 'data'\nfolders = ['docs:/usr/share/example/docs']",
            "hello-data",
            true,
        ),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let prepared = prepared(directory.path(), fields, split);
        let generated = generate_makefile(&prepared, "trixie").unwrap();
        let tools = directory.path().join("tools");
        std::fs::create_dir(&tools).unwrap();
        let install = tools.join("dh_auto_install");
        std::fs::write(&install, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&install, std::fs::Permissions::from_mode(0o755)).unwrap();
        let status = Command::new("make")
            .args(["-s", "-f", "debian/rules", "override_dh_auto_install"])
            .current_dir(&prepared.source.directory)
            .env(
                "PATH",
                format!("{}:{}", tools.display(), std::env::var("PATH").unwrap()),
            )
            .status()
            .unwrap();
        assert!(status.success());
        let installed = generated
            .directory
            .join(name)
            .join("usr/share/example/docs");
        assert_eq!(
            std::fs::read_to_string(installed.join(".hidden")).unwrap(),
            "hidden"
        );
        assert_eq!(
            std::fs::read_to_string(installed.join("nested/a file")).unwrap(),
            "nested"
        );
        assert_ne!(
            std::fs::metadata(installed.join("nested/a file"))
                .unwrap()
                .permissions()
                .mode()
                & 0o111,
            0
        );
        assert_eq!(
            std::fs::read_link(installed.join("link")).unwrap(),
            Path::new("nested/a file")
        );
        if split {
            assert!(
                !generated
                    .directory
                    .join("hello-native/usr/share/example/docs")
                    .exists()
            );
        }
    }
}

#[test]
fn coinstallability_is_explicit_and_package_overrides_replace_global_defaults() {
    for (fields, expected) in [
        ("", 0),
        ("coinstallable = false", 0),
        ("coinstallable = true", 2),
        (
            "coinstallable = true\n[package.hello-data]\ncoinstallable = false",
            1,
        ),
        ("[package.hello-data]\ncoinstallable = true", 1),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let mut prepared = prepared(
            directory.path(),
            &format!(
                "pkgname = ['hello-native', 'hello-data']\npkgver = '1'\narch = ['amd64', 'i386']\n{fields}"
            ),
            true,
        );
        for (name, source) in [("hello-native", "app"), ("hello-data", "data")] {
            prepared
                .recipe
                .package
                .entry(name.into())
                .or_default()
                .sourcedir = Some(source.into());
        }
        let generated = generate_makefile(&prepared, "trixie").unwrap();
        let control = std::fs::read_to_string(generated.directory.join("control")).unwrap();
        assert_eq!(
            control.matches("Multi-Arch: same\n").count(),
            expected,
            "{control}"
        );
    }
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
    assert_eq!(generated.version, "1.2.3-makedebpkg2");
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
fn systemd_rules_keep_enable_and_start_independent_without_running_services() {
    use std::os::unix::fs::PermissionsExt;
    for (settings, expected) in [
        ("", vec!["--no-enable", "--no-start"]),
        (
            "[systemd]\nenable = false\nstart = false",
            vec!["--no-enable", "--no-start"],
        ),
        ("[systemd]\nenable = true", vec!["--no-start"]),
        ("[systemd]\nstart = true", vec!["--no-enable"]),
        ("[systemd]\nenable = true\nstart = true", vec![]),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let prepared = prepared(
            directory.path(),
            &format!("pkgname = 'hello-native'\npkgver = '1.0'\n{settings}"),
            false,
        );
        let generated = generate_makefile(&prepared, "trixie").unwrap();
        let helpers = directory.path().join("helpers");
        std::fs::create_dir(&helpers).unwrap();
        let helper = helpers.join("dh_installsystemd");
        std::fs::write(&helper, "#!/bin/sh\nset -eu\n: > \"$SYSTEMD_ARGUMENTS\"\nfor argument do\n printf '%s\\n' \"$argument\" >> \"$SYSTEMD_ARGUMENTS\"\ndone\n").unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let recorded = directory.path().join("arguments");
        let path = std::env::join_paths(
            std::iter::once(helpers)
                .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        let output = Command::new("make")
            .args(["-f", "debian/rules", "override_dh_installsystemd"])
            .current_dir(generated.directory.parent().unwrap())
            .env("PATH", path)
            .env("SYSTEMD_ARGUMENTS", &recorded)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let arguments = std::fs::read_to_string(recorded).unwrap();
        assert_eq!(
            arguments.lines().collect::<Vec<_>>(),
            expected,
            "{settings}"
        );
    }
}

#[test]
fn maintainer_scripts_use_verified_snapshots_and_package_overrides() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    for name in ["preinst", "postinst", "prerm", "postrm", "custom"] {
        std::fs::write(
            directory.path().join(name),
            format!("#!/bin/sh\nset -e\n# {name}\ntouch SHOULD_NOT_EXIST\n#DEBHELPER#\nexit 0\n"),
        )
        .unwrap();
    }
    let prepared = prepared(
        directory.path(),
        "pkgname = ['hello-native', 'hello-data']\npkgver = '1.0'\n[scripts]\npreinst = 'preinst'\npostinst = 'postinst'\nprerm = 'prerm'\npostrm = 'postrm'\n[package.hello-native]\nsourcedir = 'app'\n[package.hello-data]\nsourcedir = 'data'\n[package.hello-data.scripts]\npostinst = 'custom'",
        true,
    );
    std::fs::write(directory.path().join("postinst"), "modified after snapshot").unwrap();
    let generated = generate_makefile(&prepared, "trixie").unwrap();
    for package in ["hello-native", "hello-data"] {
        for script in ["preinst", "postinst", "prerm", "postrm"] {
            let path = generated.directory.join(format!("{package}.{script}"));
            let content = std::fs::read_to_string(&path).unwrap();
            let expected = if package == "hello-data" && script == "postinst" {
                "custom"
            } else {
                script
            };
            assert!(content.contains(&format!("# {expected}\n")));
            assert!(content.contains("#DEBHELPER#"));
            assert_eq!(
                std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o755
            );
        }
    }
    assert!(!prepared.source.directory.join("SHOULD_NOT_EXIST").exists());

    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("postinst"),
        "#!/bin/sh\n#DEBHELPER#\n",
    )
    .unwrap();
    let prepared = self::prepared(
        directory.path(),
        "pkgname = 'hello-native'\npkgver = '1.0'\n[scripts]\npostinst = 'postinst'",
        false,
    );
    std::fs::write(
        prepared.root.join(&prepared.inputs[0].snapshot),
        "#!/bin/sh\n# changed\n#DEBHELPER#\n",
    )
    .unwrap();
    assert!(generate_makefile(&prepared, "trixie").is_err());
    assert!(!prepared.source.directory.join("debian").exists());
}

#[test]
fn phase_arguments_stay_literal_and_prepare_precedes_standard_build_commands() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let prepared = prepared(
        directory.path(),
        r#"pkgname = 'hello-native'
pkgver = '1.0'
[overrides]
prepare = ['state=ready', 'printf "%s" "$state" > prepared-status']
build = ['FEATURE=a b', 'LITERAL=$(touch SHOULD_NOT_EXIST)', "QUOTE=it's"]
test = ['CHECK=value with spaces', 'LITERAL=$(touch SHOULD_NOT_EXIST)', "QUOTE=it's"]
install = ['EXTRA_INSTALL=value with spaces']
"#,
        false,
    );
    let generated = generate_makefile(&prepared, "trixie").unwrap();
    assert!(
        !prepared.source.directory.join("prepared-status").exists(),
        "packaging must not execute preparation on the host"
    );
    let rules = std::fs::read_to_string(generated.directory.join("rules")).unwrap();
    assert!(rules.contains("dh_auto_build --buildsystem=makefile"));
    assert!(rules.contains("--destdir=debian/hello-native"));
    assert!(rules.contains("/bin/sh debian/recipe-prepare.sh '.'"));
    let tools = directory.path().join("tools");
    let captured = directory.path().join("captured");
    std::fs::create_dir(&tools).unwrap();
    std::fs::create_dir(&captured).unwrap();
    for program in ["dh_auto_build", "dh_auto_test", "dh_auto_install"] {
        let path = tools.join(program);
        // Exercise only controlled test commands, never the upstream build.
        std::fs::write(&path, "#!/bin/sh\nset -eu\ntest \"$(cat prepared-status)\" = ready\nprintf '%s\\000' \"$@\" > \"$TEST_CAPTURE/${0##*/}\"\n").unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let status = Command::new("make")
        .args([
            "-s",
            "-f",
            "debian/rules",
            "override_dh_auto_configure",
            "override_dh_auto_build",
            "override_dh_auto_test",
            "override_dh_auto_install",
        ])
        .current_dir(&prepared.source.directory)
        .env("TEST_CAPTURE", &captured)
        .env(
            "PATH",
            format!("{}:{}", tools.display(), std::env::var("PATH").unwrap()),
        )
        .status()
        .unwrap();
    assert!(status.success());
    let arguments = std::fs::read(captured.join("dh_auto_build")).unwrap();
    let arguments: Vec<_> = arguments
        .split(|byte| *byte == 0)
        .filter(|bytes| !bytes.is_empty())
        .map(|bytes| std::str::from_utf8(bytes).unwrap())
        .collect();
    assert!(arguments.contains(&"FEATURE=a b"));
    assert!(arguments.contains(&"LITERAL=$(touch SHOULD_NOT_EXIST)"));
    assert!(arguments.contains(&"QUOTE=it's"));
    assert!(!prepared.source.directory.join("SHOULD_NOT_EXIST").exists());
    let test = std::fs::read(captured.join("dh_auto_test")).unwrap();
    let test: Vec<_> = test
        .split(|byte| *byte == 0)
        .filter(|bytes| !bytes.is_empty())
        .collect();
    assert!(test.contains(&b"CHECK=value with spaces".as_slice()));
    assert!(test.contains(&b"LITERAL=$(touch SHOULD_NOT_EXIST)".as_slice()));
    assert!(test.contains(&b"QUOTE=it's".as_slice()));
    let install = std::fs::read(captured.join("dh_auto_install")).unwrap();
    assert!(
        install
            .split(|byte| *byte == 0)
            .any(|argument| argument == b"EXTRA_INSTALL=value with spaces")
    );
}

#[test]
fn cargo_arguments_extend_the_locked_standard_commands() {
    let directory = tempfile::tempdir().unwrap();
    let mut prepared = prepared(
        directory.path(),
        "pkgname = 'cargo-example'\npkgver = '1.0'\nepoch = 7",
        false,
    );
    prepared.recipe.buildsystem = Some("cargo".into());
    prepared.recipe.overrides.build = vec!["--features".into(), "example-feature".into()];
    prepared.recipe.overrides.test = vec![
        "--features".into(),
        "example-feature".into(),
        "--".into(),
        "name with spaces".into(),
    ];
    prepared.recipe.overrides.install = vec!["--no-default-features".into()];
    std::fs::write(
        prepared.source.directory.join("Cargo.toml"),
        "[package]\nname = 'cargo-example'\nversion = '1.0.0'\n",
    )
    .unwrap();
    std::fs::write(
        prepared.source.directory.join("Cargo.lock"),
        "version = 3\n",
    )
    .unwrap();
    let generated = makedebpkg::packaging::generate(&prepared, "trixie").unwrap();
    assert_eq!(generated.version, "7:1.0-makedebpkg1");
    let rules = std::fs::read_to_string(generated.directory.join("rules")).unwrap();
    assert!(rules.contains("export CI_VERSION = 1.0\n"));
    assert!(
        !rules.contains("export CARGO_BUILD_JOBS"),
        "Cargo must inherit the task count selected by the worker"
    );
    assert!(!rules.contains("7:1.0"));
    assert!(rules.contains("cargo build --release --frozen --bins '--features' 'example-feature'"));
    assert!(rules.contains(
        "cargo test --release --frozen '--features' 'example-feature' '--' 'name with spaces'"
    ));
    assert!(rules.contains("--root $(CURDIR)/debian/cargo-example/usr --frozen --no-track --bins '--no-default-features'"));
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
            .contains("install -Dm755 -- debian/local-files/hello-native-0")
    );
}

#[test]
#[ignore = "requires Debian packaging tools, compiler and an unprivileged user"]
fn native_makefile_build_produces_inspectable_split_debs() {
    for (new, relation, old) in [
        ("1.0-makedebpkg2", "gt", "1.0-makedebpkg1"),
        ("1.0-makedebpkg1", "gt", "1.0-debstall1"),
        ("1.0-makedebpkg1", "lt", "1.0-pacstall1"),
        ("1.0-makedebpkg1", "lt", "1.0-pacscript1"),
        ("1.0-makedebpkg1", "gt", "1.0-debscript1"),
        ("2.0-makedebpkg1", "gt", "1.0-debstall1"),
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
    for script in ["preinst", "postinst", "prerm", "postrm"] {
        std::fs::write(directory.path().join(script), format!("#!/bin/sh\nset -e\n# fixture-{script}\ntouch /tmp/MAINTAINER_SCRIPT_WAS_EXECUTED\n#DEBHELPER#\nexit 0\n")).unwrap();
    }
    let prepared = prepared(
        directory.path(),
        "pkgbase = 'hello-source'\npkgname = ['hello-native', 'hello-data']\npkgver = '1.0'\nmakedepends = ['gcc']\n[scripts]\npreinst = 'preinst'\npostinst = 'postinst'\nprerm = 'prerm'\npostrm = 'postrm'\n[package.hello-native]\nsourcedir = 'app'\nbackup = ['etc/example.conf', 'usr/share/hello-debscript/settings.conf']\n[package.hello-data]\nsourcedir = 'data'",
        true,
    );
    let generated = generate_makefile(&prepared, "trixie").unwrap();
    let artifacts = makedebpkg::backends::debian::build(&prepared, &generated, 1).unwrap();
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
    for script in ["preinst", "postinst", "prerm", "postrm"] {
        let content = std::fs::read_to_string(control.join(script)).unwrap();
        assert!(content.contains(&format!("# fixture-{script}")));
        assert!(!content.contains("#DEBHELPER#"));
    }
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
        "pkgname = 'hello-native'\narch = ['all']\npkgver = 'latest'",
        false,
    );
    let generated = generate_makefile(&prepared, "trixie").unwrap();
    assert!(generated.version.starts_with("0~git"));
    assert!(
        generated
            .version
            .ends_with(&format!(".{}-makedebpkg1", &prepared.source.commit[..12]))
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
    assert!(makedebpkg::backends::debian::build(&prepared, &generated, 0).is_err());
}

#[test]
fn configured_backends_keep_arguments_literal_and_run_after_prepare() {
    for backend in ["cmake", "meson", "autoconf"] {
        let directory = tempfile::tempdir().unwrap();
        let mut prepared = prepared(
            directory.path(),
            "pkgname = 'hello-native'\npkgver = '1.0'",
            false,
        );
        prepared.recipe.buildsystem = Some(backend.into());
        prepared.recipe.overrides.configure = vec![
            "VALUE=a b".into(),
            "LITERAL=$(touch SHOULD_NOT_EXIST)".into(),
        ];
        prepared.recipe.overrides.prepare = vec!["touch PREPARED".into()];
        if backend == "cmake" {
            std::fs::write(
                prepared.source.directory.join("CMakeLists.txt"),
                "cmake_minimum_required(VERSION 3.16)\n",
            )
            .unwrap();
        } else if backend == "meson" {
            std::fs::write(
                prepared.source.directory.join("meson.build"),
                "project('example', 'c')\n",
            )
            .unwrap();
            std::fs::remove_file(prepared.source.directory.join("Makefile")).unwrap();
            prepared.recipe.buildsystem = Some("auto".into());
        } else {
            std::fs::write(
                prepared.source.directory.join("configure.ac"),
                "AC_INIT([example], [1.0])\n",
            )
            .unwrap();
        }
        let generated = makedebpkg::packaging::generate(&prepared, "trixie").unwrap();
        let rules = std::fs::read_to_string(generated.directory.join("rules")).unwrap();
        assert!(rules.contains(&format!("dh_auto_configure --buildsystem={backend}")));
        assert!(rules.contains("--builddirectory=debian/build-0"));
        if backend == "cmake" {
            assert!(rules.contains("ctest --test-dir debian/build-0 --output-on-failure"));
        }
        if backend == "meson" {
            let control = std::fs::read_to_string(generated.directory.join("control")).unwrap();
            assert!(control.contains(", meson, ninja-build, pkgconf"));
            for phase in ["clean", "build", "test", "install"] {
                assert!(rules.contains(&format!("dh_auto_{phase} --buildsystem=meson")));
            }
        }
        assert!(rules.contains("'VALUE=a b' 'LITERAL=$$(touch SHOULD_NOT_EXIST)'"));
        let phase = if backend == "autoconf" {
            "override_dh_autoreconf:"
        } else {
            "override_dh_auto_configure:"
        };
        let phase = rules.split(phase).nth(1).unwrap();
        assert!(phase.starts_with("\n\t/bin/sh debian/recipe-prepare.sh"));
        assert!(!prepared.source.directory.join("PREPARED").exists());
        assert!(!prepared.source.directory.join("SHOULD_NOT_EXIST").exists());
    }
}

#[test]
fn shared_source_installs_once_and_rejects_overlapping_assignments() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("note"), "private local content").unwrap();
    let mut prepared = prepared(
        directory.path(),
        "pkgname = 'hello-source'\npackages = ['hello-native']\npackage.optional = ['hello-data']\npkgver = '1.0'\n[package.hello-native]\ninstall_files = ['usr/bin/hello-debscript']\n[package.hello-data]\ninstall_files = ['etc', 'usr/share']\nfiles = ['example.conf:/usr/share/hello-data/source.conf']\nlocal_files = ['note:/usr/share/hello-data/note']",
        false,
    );
    prepared
        .recipe
        .package
        .get_mut("hello-data")
        .unwrap()
        .install_files
        .push("usr/bin/hello-debscript".into());
    assert!(generate_makefile(&prepared, "trixie").is_err());
    assert!(!prepared.source.directory.join("debian").exists());
    prepared
        .recipe
        .package
        .get_mut("hello-data")
        .unwrap()
        .install_files
        .pop();
    std::fs::write(directory.path().join("note"), "modified after preparation").unwrap();
    let generated = generate_makefile(&prepared, "trixie").unwrap();
    assert_eq!(generated.source_name, "hello-source");
    assert_eq!(generated.binaries, ["hello-native", "hello-data"]);
    let rules = std::fs::read_to_string(generated.directory.join("rules")).unwrap();
    assert_eq!(rules.matches("\tdh_auto_build ").count(), 1);
    assert_eq!(rules.matches("\tdh_auto_install ").count(), 1);
    assert!(rules.contains("dh_missing --sourcedir=debian/stage-0 --fail-missing"));
    assert_eq!(
        std::fs::read_to_string(generated.directory.join("hello-native.install")).unwrap(),
        "usr/bin/hello-debscript\n"
    );
    assert_eq!(
        std::fs::read_to_string(generated.directory.join("local-files/hello-data-0")).unwrap(),
        "private local content"
    );
    let install = rules
        .split("override_dh_auto_install:")
        .nth(1)
        .unwrap()
        .split("override_dh_install:")
        .next()
        .unwrap();
    assert!(install.contains("debian/hello-data/usr/share/hello-data/note"));
}

#[test]
fn automatic_detection_refuses_competing_manifests() {
    let directory = tempfile::tempdir().unwrap();
    let mut prepared = prepared(
        directory.path(),
        "pkgname = 'hello-native'\npkgver = '1.0'",
        false,
    );
    prepared.recipe.buildsystem = Some("auto".into());
    std::fs::write(
        prepared.source.directory.join("CMakeLists.txt"),
        "cmake_minimum_required(VERSION 3.16)\n",
    )
    .unwrap();
    assert!(makedebpkg::packaging::generate(&prepared, "trixie").is_err());
    std::fs::remove_file(prepared.source.directory.join("Makefile")).unwrap();
    let generated = makedebpkg::packaging::generate(&prepared, "trixie").unwrap();
    assert!(
        std::fs::read_to_string(generated.directory.join("control"))
            .unwrap()
            .contains(", cmake")
    );
}

#[test]
fn omitted_buildsystem_only_installs_declared_files() {
    let temp = tempfile::tempdir().unwrap();
    let mut recipe = prepared(
        temp.path(),
        "pkgname = 'hello'\nfiles = ['example.conf:/usr/share/hello/example.conf']",
        false,
    );
    recipe.recipe.buildsystem = None;
    let generated = makedebpkg::packaging::generate(&recipe, "trixie").unwrap();
    let rules = std::fs::read_to_string(generated.directory.join("rules")).unwrap();
    assert!(!rules.contains("\tdh_auto_build"));
    assert!(!rules.contains("\tdh_auto_install"));
    assert!(
        std::process::Command::new("make")
            .current_dir(&recipe.source.directory)
            .args(["-f", "debian/rules", "override_dh_auto_install"])
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(
        std::fs::read_to_string(
            generated
                .directory
                .join("hello/usr/share/hello/example.conf")
        )
        .unwrap(),
        "enabled=yes\n"
    );
}

#[test]
fn generated_changelog_and_metadata_include_epoch_without_changing_upstream() {
    let directory = tempfile::tempdir().unwrap();
    let prepared = prepared(
        directory.path(),
        "pkgname = 'hello-native'\npkgver = '1.2.3'\npkgrel = '2'\nepoch = 3",
        false,
    );
    let generated = generate_makefile(&prepared, "trixie").unwrap();
    assert_eq!(generated.version, "3:1.2.3-makedebpkg2");
    assert!(
        std::fs::read_to_string(generated.directory.join("changelog"))
            .unwrap()
            .starts_with("hello-native (3:1.2.3-makedebpkg2)")
    );
    assert_eq!(prepared.recipe.pkgver.as_deref(), Some("1.2.3"));
    assert!(makedebpkg::metadata::shell(&prepared.recipe).contains("epoch='3'\n"));
    assert_eq!(
        makedebpkg::metadata::candidate(Path::new("hello.debscript"), &prepared.recipe)
            .split('|')
            .nth(6),
        Some("3:1.2.3-makedebpkg2")
    );
    assert_eq!(serde_json::to_value(&prepared.recipe).unwrap()["epoch"], 3);
}

#[test]
fn dkms_module_paths_and_versions_exclude_package_epoch() {
    let directory = tempfile::tempdir().unwrap();
    let mut prepared = prepared(
        directory.path(),
        "pkgname = 'hello-dkms'\npkgver = '1.2'\nepoch = 4",
        false,
    );
    prepared.recipe.kind = Some("dkms".into());
    prepared.recipe.buildsystem = None;
    std::fs::write(
        prepared.source.directory.join("dkms.conf"),
        "BUILT_MODULE_NAME[0]=hello\n",
    )
    .unwrap();
    let generated = makedebpkg::packaging::generate(&prepared, "trixie").unwrap();
    assert_eq!(generated.version, "4:1.2-makedebpkg1");
    let rules = std::fs::read_to_string(generated.directory.join("rules")).unwrap();
    assert!(rules.contains("usr/src/hello-1.2-makedebpkg1"));
    assert!(rules.contains("dh_dkms -V '1.2-makedebpkg1'"));
    assert!(!rules.contains("4:1.2"));
}
