// SPDX-License-Identifier: GPL-3.0-or-later

use makedebpkg_rs::{
    build::Plan,
    config::Config,
    sources::{GitRemote, GitSource},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn checked(command: &mut Command) -> String {
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{command:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}

#[test]
#[ignore = "requires native Debian amd64, network and Linux namespaces; tiny C and data packages only"]
fn native_and_foreign_debs_filter_before_dependencies_and_remain_installable() {
    assert_eq!(
        checked(Command::new("dpkg").arg("--print-architecture")),
        "amd64"
    );
    let root = tempfile::tempdir().unwrap();
    let origin = root.path().join("origin");
    fs::create_dir(&origin).unwrap();
    for args in [
        vec!["init", "-qb", "main"],
        vec!["config", "user.name", "Multiarch Test"],
        vec!["config", "user.email", "test@example.invalid"],
    ] {
        checked(Command::new("git").arg("-C").arg(&origin).args(args));
    }
    fs::write(origin.join("library.c"), "int probe(void) { return 42; }\n").unwrap();
    fs::write(
        origin.join("meson_options.txt"),
        "option('probe', type: 'boolean', value: false)\n",
    )
    .unwrap();
    fs::write(
        origin.join("meson.build"),
        r#"project('coinstallable-probe', 'c')
assert(get_option('probe'), 'configure arguments were not applied')
assert(import('fs').exists('PREPARED'), 'prepare did not run')
shared_library('coinstallable-probe', 'library.c', soversion: '1', install: true)
helper = executable('coinstallable-probe', 'helper.c', install: true)
test('probe', helper)
install_data('library.c', install_dir: 'share/coinstallable-probe', rename: 'extra')
install_data('library.c', install_dir: 'share/coinstallable-probe', rename: 'removed')
install_data('library.c', install_dir: '/etc', rename: 'coinstallable-probe.conf')
"#,
    )
    .unwrap();
    fs::write(
        origin.join("helper.c"),
        "#include <stdio.h>\nint main(void) { puts(\"native helper\"); return 0; }\n",
    )
    .unwrap();
    fs::write(origin.join("Makefile"), r#"MULTIARCH := $(shell dpkg-architecture -qDEB_HOST_MULTIARCH)
all:
	$(CC) -fPIC -shared $(CFLAGS) $(LDFLAGS) -Wl,-soname,libcoinstallable-probe.so.1 -o library.so library.c
	$(CC) $(CFLAGS) $(LDFLAGS) -o helper helper.c
install:
	install -Dm755 library.so $(DESTDIR)/usr/lib/$(MULTIARCH)/libcoinstallable-probe.so.1
	ln -s libcoinstallable-probe.so.1 $(DESTDIR)/usr/lib/$(MULTIARCH)/libcoinstallable-probe.so
	install -Dm755 helper $(DESTDIR)/usr/bin/coinstallable-probe
	install -Dm644 library.c $(DESTDIR)/usr/share/coinstallable-probe/extra
	install -Dm644 library.c $(DESTDIR)/usr/share/coinstallable-probe/removed
	install -Dm644 library.c $(DESTDIR)/etc/coinstallable-probe.conf
test:
	./helper
clean:
	rm -f helper library.so
"#).unwrap();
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
        "tiny multiarch fixture",
    ]));
    let path = root.path().join("probe.debscript");
    fs::write(&path, "pkgname='coinstallable-probe'\npkgver='1'\nsource='https://example.invalid/probe.git'\nfrom='git'\nsha256='skip'\nbuildsystem='meson'\narch=['amd64','i386']\ncoinstallable=true\ncoinstallable_files=['usr/share/coinstallable-probe/extra']\nbackup=['usr/share/coinstallable-probe/removed']\n[overrides]\nprepare=['touch PREPARED']\nconfigure=['-Dprobe=true', '--wrap-mode=default']\ntest=['--verbose']\n").unwrap();
    let ordinary = root.path().join("ordinary.debscript");
    fs::write(&ordinary, "pkgname='ordinary-probe'\npkgver='1'\nsource='https://example.invalid/probe.git'\nfrom='git'\nsha256='skip'\nbuildsystem='makefile'\narch=['amd64','i386']\n").unwrap();
    let paths = vec![path, ordinary];
    #[cfg(feature = "pacstall")]
    let paths = {
        let mut paths = paths;
        let pac = root.path().join("pac.pacscript");
        fs::write(
            &pac,
            r#"pkgname=coinstallable-pac
pkgver=1
arch=(amd64 i386)
custom_fields=('Multi-Arch: same')
package() {
    install -Dm644 "$srcdir/../debian/control" "$pkgdir$libdir/pac-marker"
    install -Dm644 "$srcdir/../debian/control" "$pkgdir/usr/share/coinstallable-pac/removed"
}
"#,
        )
        .unwrap();
        paths.push(pac);
        paths
    };
    let config = Config {
        suite: Some("trixie".into()),
        architectures: vec!["amd64".into(), "i386".into()],
        cache_dir: Some(
            std::env::var_os("MAKEDEBPKG_TEST_CACHE")
                .map(PathBuf::from)
                .unwrap_or_else(|| root.path().join("cache")),
        ),
        ..Config::default()
    };
    let plan = Plan::prepare(&paths, &config).unwrap();
    assert_eq!(plan.groups.len(), 2);
    let output = root.path().join("packages");
    let artifacts = makedebpkg_rs::engine::run_with_sources(
        &plan,
        &config,
        &output,
        Path::new(env!("CARGO_BIN_EXE_makedebpkg-rs")),
        |_| {
            Ok(GitSource {
                remote: GitRemote::Local(origin.clone()),
                reference: makedebpkg_rs::sources::GitReference::Head,
            })
        },
    )
    .unwrap();
    let mut probes = 0;
    for artifact in artifacts {
        let name = checked(
            Command::new("dpkg-deb")
                .arg("-f")
                .arg(&artifact)
                .arg("Package"),
        );
        if name.ends_with("-dbgsym") {
            continue;
        }
        let architecture = checked(
            Command::new("dpkg-deb")
                .arg("-f")
                .arg(&artifact)
                .arg("Architecture"),
        );
        let inspected = root.path().join(format!("{name}-{architecture}"));
        checked(
            Command::new("dpkg-deb")
                .arg("-x")
                .arg(&artifact)
                .arg(&inspected),
        );
        let foreign = architecture == "i386";
        let multiarch = if foreign {
            "i386-linux-gnu"
        } else {
            "x86_64-linux-gnu"
        };
        if name == "coinstallable-probe" {
            probes += 1;
            assert_eq!(
                checked(
                    Command::new("dpkg-deb")
                        .arg("-f")
                        .arg(&artifact)
                        .arg("Multi-Arch")
                ),
                "same"
            );
            assert!(
                inspected
                    .join(format!("usr/lib/{multiarch}/libcoinstallable-probe.so.1"))
                    .is_file()
            );
            assert!(
                inspected
                    .join("usr/share/coinstallable-probe/extra")
                    .is_file()
            );
            for path in [
                "usr/bin/coinstallable-probe",
                "usr/share/coinstallable-probe/removed",
                "etc/coinstallable-probe.conf",
            ] {
                assert_eq!(
                    inspected.join(path).exists(),
                    !foreign,
                    "{architecture}: {path}"
                );
            }
            let depends = checked(
                Command::new("dpkg-deb")
                    .arg("-f")
                    .arg(&artifact)
                    .arg("Depends"),
            );
            assert_eq!(
                depends.contains("libc6"),
                !foreign,
                "{architecture}: {depends}"
            );
            let control = root.path().join(format!("control-{architecture}"));
            checked(
                Command::new("dpkg-deb")
                    .arg("-e")
                    .arg(&artifact)
                    .arg(&control),
            );
            let conffiles = fs::read_to_string(control.join("conffiles")).unwrap_or_default();
            assert_eq!(
                conffiles.contains("/usr/share/coinstallable-probe/removed"),
                !foreign
            );
            if let Some(destination) = std::env::var_os("MAKEDEBPKG_MULTIARCH_RESULTS") {
                fs::create_dir_all(&destination).unwrap();
                fs::copy(
                    &artifact,
                    Path::new(&destination).join(artifact.file_name().unwrap()),
                )
                .unwrap();
            }
        } else if name == "ordinary-probe" {
            assert!(inspected.join("usr/bin/coinstallable-probe").is_file());
            assert!(
                inspected
                    .join("usr/share/coinstallable-probe/removed")
                    .is_file()
            );
        } else {
            assert_eq!(name, "coinstallable-pac");
            assert!(
                inspected
                    .join(format!("usr/lib/{multiarch}/pac-marker"))
                    .is_file()
            );
            assert_eq!(
                inspected
                    .join("usr/share/coinstallable-pac/removed")
                    .is_file(),
                !foreign
            );
        }
    }
    assert_eq!(probes, 2);
}
