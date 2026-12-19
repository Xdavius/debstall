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
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[ignore = "requires native Debian, network and Linux namespace permissions"]
fn native_configured_backends_split_installation_and_selected_outputs() {
    let root = tempfile::tempdir().unwrap();
    let origin = root.path().join("origin");
    for directory in ["cmake", "autoconf", "make"] {
        fs::create_dir_all(origin.join(directory)).unwrap();
    }
    fs::write(
        origin.join("cmake/CMakeLists.txt"),
        r#"cmake_minimum_required(VERSION 3.16)
project(cmake_probe C)
option(ENABLE_PROBE "Build the probe" OFF)
if(NOT ENABLE_PROBE)
  message(FATAL_ERROR "configure arguments were not applied")
endif()
if(NOT EXISTS "${CMAKE_CURRENT_SOURCE_DIR}/PREPARED")
  message(FATAL_ERROR "prepare did not run")
endif()
add_executable(cmake-probe main.c)
install(TARGETS cmake-probe RUNTIME DESTINATION bin)
install(FILES message extra DESTINATION share/cmake-probe)
enable_testing()
add_test(NAME probe COMMAND cmake-probe)
"#,
    )
    .unwrap();
    fs::write(
        origin.join("cmake/main.c"),
        "#include <stdio.h>\nint main(void) { puts(\"cmake-ok\"); return 0; }\n",
    )
    .unwrap();
    fs::write(origin.join("cmake/message"), "cmake data\n").unwrap();
    fs::write(origin.join("cmake/extra"), "unselected cmake data\n").unwrap();
    fs::write(
        origin.join("autoconf/configure.ac"),
        r#"AC_INIT([autoconf-probe], [1.0])
AM_INIT_AUTOMAKE([foreign])
AC_PROG_CC
AC_ARG_ENABLE([probe], [], [], [enable_probe=no])
AS_IF([test "x$enable_probe" != xyes], [AC_MSG_ERROR([configure arguments were not applied])])
AS_IF([test ! -f "$srcdir/PREPARED"], [AC_MSG_ERROR([prepare did not run])])
AC_CONFIG_FILES([Makefile])
AC_OUTPUT
"#,
    )
    .unwrap();
    fs::write(
        origin.join("autoconf/Makefile.am"),
        "bin_PROGRAMS = autoconf-probe\nautoconf_probe_SOURCES = main.c\nTESTS = autoconf-probe\n",
    )
    .unwrap();
    fs::write(
        origin.join("autoconf/main.c"),
        "#include <stdio.h>\nint main(void) { puts(\"autoconf-ok\"); return 0; }\n",
    )
    .unwrap();
    fs::write(origin.join("make/Makefile"), "all clean test:\n\ttrue\ninstall:\n\tinstall -Dm644 message $(DESTDIR)/usr/share/make-probe/message\n\tinstall -Dm644 extra $(DESTDIR)/usr/share/make-probe/extra\n").unwrap();
    fs::write(origin.join("make/message"), "make data\n").unwrap();
    fs::write(origin.join("make/extra"), "unselected make data\n").unwrap();
    checked(
        Command::new("git")
            .arg("-C")
            .arg(&origin)
            .args(["init", "-q", "-b", "main"]),
    );
    checked(
        Command::new("git")
            .arg("-C")
            .arg(&origin)
            .args(["add", "."]),
    );
    checked(Command::new("git").arg("-C").arg(&origin).args([
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qm",
        "native fixtures",
    ]));
    fs::write(root.path().join("local-note"), "local snapshot\n").unwrap();
    let mut paths = Vec::new();
    for (backend, fields) in [
        (
            "cmake",
            r#"pkgname = ['cmake-probe', 'cmake-probe-data', 'cmake-probe-extra']
sourcedir = 'cmake'
[overrides]
prepare = ['test ! -e PREPARED', 'touch PREPARED']
configure = ['-DENABLE_PROBE=ON']
test = ['-R', 'probe']
[package.cmake-probe]
install_files = ['usr/bin/cmake-probe']
depends = ['cmake-probe-data | missing-external-fallback']
[package.cmake-probe-data]
install_files = ['usr/share/cmake-probe/message']
files = ['cmake/message:/usr/share/cmake-probe/source-note']
local_files = ['local-note:/usr/share/cmake-probe/local-note']
[package.cmake-probe-extra]
install_files = ['usr/share/cmake-probe/extra']
"#,
        ),
        (
            "autoconf",
            r#"pkgname = 'autoconf-probe'
sourcedir = 'autoconf'
[overrides]
prepare = ['test ! -e PREPARED', 'touch PREPARED']
configure = ['--enable-probe']
"#,
        ),
        (
            "makefile",
            r#"pkgname = ['make-probe', 'make-extra']
sourcedir = 'make'
[package.make-probe]
install_files = ['usr/share/make-probe/message']
[package.make-extra]
install_files = ['usr/share/make-probe/extra']
"#,
        ),
    ] {
        let path = root.path().join(format!("{backend}.debscript"));
        fs::write(&path, format!("source = 'https://example.invalid/origin.git'\nfrom = 'git'\nsha256 = 'skip'\npkgver = '1.0'\nbuildsystem = '{backend}'\n{fields}")).unwrap();
        paths.push(path);
    }
    let native = root.path().join("native-1.0");
    fs::create_dir_all(native.join("debian/source")).unwrap();
    fs::write(native.join("message"), "native data\n").unwrap();
    fs::write(native.join("debian/source/format"), "3.0 (native)\n").unwrap();
    fs::write(native.join("debian/control"), "Source: native-probe\nMaintainer: Test <test@example.invalid>\nBuild-Depends: debhelper-compat (= 13)\nRules-Requires-Root: no\n\nPackage: native-selected\nArchitecture: all\nDescription: Selected data\n\nPackage: native-extra\nArchitecture: all\nDescription: Unselected data\n").unwrap();
    fs::write(native.join("debian/changelog"), "native-probe (1.0) unstable; urgency=medium\n\n  * Fixture.\n\n -- Test <test@example.invalid>  Sat, 01 Jan 2000 00:00:00 +0000\n").unwrap();
    fs::write(native.join("debian/rules"), "#!/usr/bin/make -f\n%:\n\tdh $@\noverride_dh_auto_configure:\noverride_dh_auto_build:\noverride_dh_auto_test:\noverride_dh_auto_install:\n\tinstall -Dm644 message debian/native-selected/usr/share/native-selected/message\n\tinstall -Dm644 message debian/native-extra/usr/share/native-extra/message\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(
        native.join("debian/rules"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    checked(
        Command::new("dpkg-source")
            .arg("-b")
            .arg(&native)
            .current_dir(root.path()),
    );
    let native_recipe = root.path().join("native.debscript");
    fs::write(
        &native_recipe,
        "pkgname = 'native-probe'\nsource = 'native-probe_1.0.dsc'\narch = ['all']\npackage.optional = ['native-extra']\n",
    )
    .unwrap();
    paths.push(native_recipe);
    let config = Config {
        suite: Some("trixie".into()),
        architectures: vec!["amd64".into()],
        cache_dir: Some(
            std::env::var_os("MAKEDEBPKG_TEST_CACHE")
                .map(PathBuf::from)
                .unwrap_or_else(|| root.path().join("cache")),
        ),
        selected_packages: vec![
            "cmake-probe".into(),
            "autoconf-probe".into(),
            "make-probe".into(),
            "native-selected".into(),
        ],
        ..Config::default()
    };
    let plan = Plan::prepare(&paths, &config).unwrap();
    assert_eq!(plan.groups.len(), 1);
    let engine = std::env::var_os("MAKEDEBPKG_TEST_ENGINE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_makedebpkg")));
    let packages = makedebpkg::engine::run_with_sources(
        &plan,
        &config,
        &root.path().join("output"),
        &engine,
        |job| {
            let mut source = GitSource::from_recipe(&job.recipe)?;
            source.remote = GitRemote::Local(origin.clone());
            Ok(source)
        },
    )
    .unwrap();
    assert_eq!(
        packages.len(),
        5,
        "selection retains the real cmake-probe-data dependency"
    );
    assert!(packages.iter().all(|path| {
        !path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .contains("extra_")
    }));
    let extracted = root.path().join("extracted");
    for package in &packages {
        checked(
            Command::new("dpkg-deb")
                .arg("-x")
                .arg(package)
                .arg(&extracted),
        );
    }
    for (binary, expected) in [
        ("cmake-probe", b"cmake-ok\n".as_slice()),
        ("autoconf-probe", b"autoconf-ok\n".as_slice()),
    ] {
        let output = Command::new(extracted.join("usr/bin").join(binary))
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, expected);
    }
    assert_eq!(
        fs::read_to_string(extracted.join("usr/share/cmake-probe/local-note")).unwrap(),
        "local snapshot\n"
    );
    assert_eq!(
        fs::read_to_string(extracted.join("usr/share/cmake-probe/source-note")).unwrap(),
        "cmake data\n"
    );
    assert!(extracted.join("usr/share/make-probe/message").is_file());
    assert!(
        extracted
            .join("usr/share/native-selected/message")
            .is_file()
    );
    assert!(!extracted.join("usr/share/native-extra/message").exists());
    assert!(!extracted.join("usr/share/cmake-probe/extra").exists());
    assert!(!extracted.join("usr/share/make-probe/extra").exists());
    let published = packages[0].parent().unwrap();
    assert!(!fs::read_dir(published).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("extra_")
    }));
    assert!(Path::new(&published.join("artifacts.json")).is_file());

    // Installing an unassigned file must fail even when its binary is not
    // selected. Selection controls publication, not packaging validation.
    let makefile = origin.join("make/Makefile");
    let original = fs::read_to_string(&makefile).unwrap();
    fs::write(
        &makefile,
        format!("{original}\n\tinstall -Dm644 extra $(DESTDIR)/usr/share/make-probe/unassigned\n"),
    )
    .unwrap();
    checked(
        Command::new("git")
            .arg("-C")
            .arg(&origin)
            .args(["add", "."]),
    );
    checked(Command::new("git").arg("-C").arg(&origin).args([
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qm",
        "unassigned fixture",
    ]));
    let failing_config = Config {
        suite: Some("trixie".into()),
        architectures: vec!["amd64".into()],
        cache_dir: config.cache_dir.clone(),
        refresh: true,
        selected_packages: vec!["make-probe".into()],
        ..Config::default()
    };
    let failing_plan =
        Plan::prepare(&[root.path().join("makefile.debscript")], &failing_config).unwrap();
    assert!(
        makedebpkg::engine::run_with_sources(
            &failing_plan,
            &failing_config,
            &root.path().join("output"),
            &engine,
            |job| {
                let mut source = GitSource::from_recipe(&job.recipe)?;
                source.remote = GitRemote::Local(origin.clone());
                Ok(source)
            }
        )
        .is_err()
    );
    assert_eq!(fs::read_dir(root.path().join("output")).unwrap().count(), 1);
}
