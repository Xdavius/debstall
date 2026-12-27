// SPDX-License-Identifier: GPL-3.0-or-later

//! Generate the native Rust co-installability filter for debhelper.

use crate::debscript::Recipe;
use rust_i18n::t;
use std::{fmt::Write, fs, path::Path};

pub(crate) fn install(recipe: &Recipe, debian: &Path, rules: &mut String) -> Result<(), String> {
    let names: Vec<_> = recipe
        .binary_names()
        .into_iter()
        .filter(|name| recipe.coinstallable(name) == Some(true))
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    let mut source = String::from(include_str!("multiarch_filter.rs"));
    source.push_str("\nconst PACKAGES: &[Package] = &[\n");
    for name in &names {
        writeln!(
            source,
            "    Package {{ name: {name:?}, message: {:?}, exceptions: &[",
            t!("multiarch.filtering", package = name)
        )
        .unwrap();
        for (architecture, path) in recipe.coinstallable_files(name) {
            writeln!(source, "        Exception {{ architecture: {architecture:?}, path: {path:?}, message: {:?} }},",
                t!("multiarch.missing", package = name, path = path)).unwrap();
        }
        source.push_str("    ] },\n");
    }
    source.push_str("];\n");
    fs::write(debian.join("coinstallable-filter.rs"), source).map_err(|error| error.to_string())?;
    rules.push_str("\nexecute_before_dh_fixperms:\n\trustc --edition=2021 --crate-name coinstallable_filter -C opt-level=1 -o debian/coinstallable-filter debian/coinstallable-filter.rs\n\tdebian/coinstallable-filter\n");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::fs::{PermissionsExt, symlink},
        process::{Command, Output},
    };

    fn fixture(extra: &str) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        let debian = root.path().join("debian");
        fs::create_dir_all(debian.join("probe")).unwrap();
        let recipe = Recipe::parse(Path::new("probe.debscript"), &format!(
            "pkgname='probe'\nsource='https://example.invalid/probe.git'\nfrom='git'\npkgver = 'latest'\ncoinstallable=true\n{extra}\n"
        )).unwrap();
        let mut rules = String::new();
        install(&recipe, &debian, &mut rules).unwrap();
        assert!(rules.contains("execute_before_dh_fixperms:\n"));
        assert!(
            Command::new("rustc")
                .current_dir(root.path())
                .args([
                    "--edition=2021",
                    "--crate-name",
                    "coinstallable_filter",
                    "-o",
                    "debian/coinstallable-filter",
                    "debian/coinstallable-filter.rs"
                ])
                .status()
                .unwrap()
                .success()
        );
        let bin = root.path().join("bin");
        fs::create_dir(&bin).unwrap();
        for (name, script) in [
            ("dpkg", "#!/bin/sh\nprintf '%s\\n' i386\n"),
            (
                "dpkg-architecture",
                "#!/bin/sh\ncase $1 in -qDEB_HOST_MULTIARCH) echo i386-linux-gnu;; -qDEB_HOST_GNU_TYPE) echo i686-linux-gnu;; *) exit 1;; esac\n",
            ),
        ] {
            let path = bin.join(name);
            fs::write(&path, script).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        root
    }

    fn write(root: &Path, relative: &str) {
        let path = root.join("debian/probe").join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "payload\n").unwrap();
    }

    fn run(root: &Path, native: &str) -> Output {
        Command::new(root.join("debian/coinstallable-filter"))
            .current_dir(root)
            .env_clear()
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", root.join("bin").display()),
            )
            .env("MAKEDEBPKG_NATIVE_ARCH", native)
            .output()
            .unwrap()
    }

    #[test]
    fn foreign_policy_keeps_target_namespaces_and_exact_files_without_following_links() {
        let root = fixture(
            "coinstallable_files=['usr/share/probe/exact', 'usr/share/probe/literal$(id)']",
        );
        let kept = [
            "usr/lib/i386-linux-gnu/libprobe.so",
            "lib/i386-linux-gnu/libprobe-legacy.so",
            "usr/include/i386-linux-gnu/probe.h",
            "usr/include/finclude/i386-linux-gnu/probe.h",
            "usr/lib/gcc/i686-linux-gnu/14/crtbegin.o",
            "usr/lib/rustlib/i686-unknown-linux-gnu/lib/libstd.rlib",
            "usr/share/gdb/auto-load/usr/lib/i386-linux-gnu/probe-gdb.py",
            "usr/share/probe/exact",
            "usr/share/probe/literal$(id)",
        ];
        let removed = [
            "usr/bin/probe",
            "usr/share/doc/probe/copyright",
            "etc/probe.conf",
            "usr/share/probe/other",
            "usr/lib/x86_64-linux-gnu/wrong.so",
            "usr/lib/i386-linux-gnu-other/wrong.so",
            "usr/lib32/wrong.so",
            "usr/lib/rustlib/x86_64-unknown-linux-gnu/lib/wrong.rlib",
            "usr/share/vulkan/implicit_layer.d/MangoHud.x86_64.json",
            "usr/share/vulkan/implicit_layer.d/MangoHud.x86.json",
            "usr/share/vulkan/implicit_layer.d/shared.json",
        ];
        for path in kept.iter().chain(&removed) {
            write(root.path(), path);
        }
        let external = root.path().join("external");
        fs::create_dir(&external).unwrap();
        fs::write(external.join("untouched"), "external\n").unwrap();
        symlink(
            &external,
            root.path().join("debian/probe/usr/lib/i386-linux-gnu/link"),
        )
        .unwrap();
        symlink(
            "libprobe.so",
            root.path()
                .join("debian/probe/usr/lib/i386-linux-gnu/libprobe.so.1"),
        )
        .unwrap();
        fs::write(
            root.path().join("debian/probe.conffiles"),
            "/etc/probe.conf\n/usr/share/probe/exact\n",
        )
        .unwrap();
        let output = run(root.path(), "amd64");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        for path in kept {
            assert!(
                root.path().join("debian/probe").join(path).is_file(),
                "{path}"
            );
        }
        for path in removed {
            assert!(
                !root.path().join("debian/probe").join(path).exists(),
                "{path}"
            );
        }
        assert_eq!(
            fs::read_to_string(external.join("untouched")).unwrap(),
            "external\n"
        );
        assert_eq!(
            fs::read_link(
                root.path()
                    .join("debian/probe/usr/lib/i386-linux-gnu/libprobe.so.1")
            )
            .unwrap(),
            Path::new("libprobe.so")
        );
        assert_eq!(
            fs::read_to_string(root.path().join("debian/probe.conffiles")).unwrap(),
            "/usr/share/probe/exact\n"
        );
    }

    #[test]
    fn architecture_specific_exceptions_belong_to_the_debscript() {
        let root = fixture(
            "coinstallable_files={i386=['usr/share/vulkan/implicit_layer.d/MangoHud.x86.json'], amd64=['usr/share/vulkan/implicit_layer.d/MangoHud.x86_64.json']}",
        );
        write(
            root.path(),
            "usr/share/vulkan/implicit_layer.d/MangoHud.x86.json",
        );
        write(
            root.path(),
            "usr/share/vulkan/implicit_layer.d/unlisted.json",
        );
        let output = run(root.path(), "amd64");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            root.path()
                .join("debian/probe/usr/share/vulkan/implicit_layer.d/MangoHud.x86.json")
                .is_file()
        );
        assert!(
            !root
                .path()
                .join("debian/probe/usr/share/vulkan/implicit_layer.d/unlisted.json")
                .exists()
        );
    }

    #[test]
    fn native_outputs_are_complete_and_missing_explicit_files_fail_before_deletion() {
        let root = fixture("coinstallable_files=['usr/share/probe/exact']");
        write(root.path(), "usr/bin/probe");
        for native in ["amd64", "i386"] {
            let output = run(root.path(), native);
            assert!(!output.status.success());
            assert!(root.path().join("debian/probe/usr/bin/probe").is_file());
        }
        write(root.path(), "usr/share/probe/exact");
        let output = run(root.path(), "i386");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(root.path().join("debian/probe/usr/bin/probe").is_file());
    }

    #[test]
    fn directory_and_symlink_ancestor_exceptions_are_rejected() {
        for link in [false, true] {
            let root = fixture("coinstallable_files=['usr/share/probe/exact']");
            write(root.path(), "usr/bin/probe");
            if link {
                let external = root.path().join("external");
                fs::create_dir(&external).unwrap();
                fs::write(external.join("exact"), "external\n").unwrap();
                fs::create_dir_all(root.path().join("debian/probe/usr/share")).unwrap();
                symlink(&external, root.path().join("debian/probe/usr/share/probe")).unwrap();
            } else {
                fs::create_dir_all(root.path().join("debian/probe/usr/share/probe/exact")).unwrap();
            }
            assert!(!run(root.path(), "amd64").status.success());
            assert!(root.path().join("debian/probe/usr/bin/probe").is_file());
        }
    }
}
