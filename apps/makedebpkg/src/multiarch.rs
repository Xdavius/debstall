// SPDX-License-Identifier: GPL-3.0-or-later

//! Emit a native-tool payload filter into generated packaging only.
//!
//! Debian source packaging never calls this module. The orchestrator supplies
//! the native architecture from outside the target chroot. Debhelper runs the
//! filter without privileges after installing files and before fixing modes,
//! stripping objects, calculating dependencies or building binary archives.

use crate::debscript::Recipe;
use rust_i18n::t;
use std::{fmt::Write, fs, path::Path};

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub(crate) fn install(recipe: &Recipe, debian: &Path, rules: &mut String) -> Result<(), String> {
    let names: Vec<_> = recipe
        .pkgname
        .as_slice()
        .iter()
        .filter(|name| recipe.coinstallable(name) == Some(true))
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    let mut script = String::from(
        r#"#!/bin/sh
set -eu

keep() {
    case "$1" in
        usr/lib/"$multiarch"/*|lib/"$multiarch"/*|usr/include/"$multiarch"/*|\
        usr/include/finclude/"$multiarch"/*|usr/lib/gcc/"$gnu_type"/*/*|\
        usr/share/gdb/auto-load/usr/lib/"$multiarch"/*) return 0;;
    esac
    if [ -n "$rust_target" ]; then
        case "$1" in usr/lib/rustlib/"$rust_target"/lib/*) return 0;; esac
    fi
    case "$architecture:$package:$1" in
"#,
    );
    for name in &names {
        for (architecture, path) in recipe.coinstallable_files(name) {
            writeln!(
                script,
                "        {}) return 0;;",
                architecture.map_or_else(
                    || format!("*:{}", quote(&format!("{name}:{path}"))),
                    |architecture| quote(&format!("{architecture}:{name}:{path}"))
                )
            )
            .unwrap();
        }
    }
    script.push_str(
        r#"    esac
    return 1
}

if [ "${1:-}" = --files ]; then
    package=$2; architecture=$3; multiarch=$4; gnu_type=$5; rust_target=$6
    shift 6
    for file do
        relative=${file#"debian/$package/"}
        if ! keep "$relative"; then
            rm -f -- "$file"
            printf '  - %s/%s\n' "$package" "$relative"
        fi
    done
    exit 0
fi

architecture=$(dpkg --print-architecture)
native=${MAKEDEBPKG_NATIVE_ARCH:-$architecture}
multiarch=$(dpkg-architecture -qDEB_HOST_MULTIARCH)
gnu_type=$(dpkg-architecture -qDEB_HOST_GNU_TYPE)
case "$architecture:$multiarch:$gnu_type:$native" in
    *[!a-z0-9_:-]*|:*|*::*|*:) exit 1;;
esac
rust_target=
case "$architecture" in
    amd64) rust_target=x86_64-unknown-linux-gnu;;
    i386) rust_target=i686-unknown-linux-gnu;;
    arm64) rust_target=aarch64-unknown-linux-gnu;;
    armhf) rust_target=armv7-unknown-linux-gnueabihf;;
    armel) rust_target=arm-unknown-linux-gnueabi;;
    ppc64el) rust_target=powerpc64le-unknown-linux-gnu;;
    ppc64) rust_target=powerpc64-unknown-linux-gnu;;
    s390x) rust_target=s390x-unknown-linux-gnu;;
    riscv64) rust_target=riscv64gc-unknown-linux-gnu;;
    loong64) rust_target=loongarch64-unknown-linux-gnu;;
esac

# Validate exact extra files even for native builds. Never traverse a symlink
# ancestor or mistake a directory declaration for a recursive exception.
check_file() {
    stage=$1; relative=$2
    parent=${relative%/*}
    if [ "$parent" != "$relative" ]; then
        while :; do
            [ ! -L "$stage/$parent" ] || return 1
            case "$parent" in */*) parent=${parent%/*};; *) break;; esac
        done
    fi
    [ -f "$stage/$relative" ] || [ -L "$stage/$relative" ]
}

[ ! -L debian ]
"#,
    );
    // Validate every declaration before pruning any output.
    for name in &names {
        let stage = format!("debian/{name}");
        writeln!(
            script,
            "[ -d {} ] && [ ! -L {} ]",
            quote(&stage),
            quote(&stage)
        )
        .unwrap();
        for (architecture, path) in recipe.coinstallable_files(name) {
            writeln!(
                script,
                "{}check_file {} {} || {{ printf '%s\\n' {} >&2; exit 1; }}",
                architecture.map_or_else(String::new, |architecture| format!(
                    "[ \"$architecture\" != {} ] || ",
                    quote(architecture)
                )),
                quote(&stage),
                quote(path),
                quote(&t!(
                    "multiarch.missing",
                    package = name.as_str(),
                    path = path
                ))
            )
            .unwrap();
        }
    }
    script.push_str("[ \"$native\" != \"$architecture\" ] || exit 0\n");
    for name in &names {
        let stage = quote(&format!("debian/{name}"));
        writeln!(
            script,
            "printf '%s\\n' {}",
            quote(&t!("multiarch.filtering", package = name.as_str()))
        )
        .unwrap();
        writeln!(script, "find {stage} -depth ! -type d -exec /bin/sh debian/coinstallable-filter.sh --files {} \"$architecture\" \"$multiarch\" \"$gnu_type\" \"$rust_target\" {{}} +", quote(name)).unwrap();
        writeln!(
            script,
            "find {stage} -mindepth 1 -depth -type d -empty -delete"
        )
        .unwrap();
        // Generated conffiles entries must not name files removed by the policy.
        let conffiles = quote(&format!("debian/{name}.conffiles"));
        writeln!(
            script,
            r#"if [ -f {conffiles} ]; then
    [ ! -L {conffiles} ]
    while IFS= read -r file; do
        if [ -e {stage}"$file" ] || [ -L {stage}"$file" ]; then
            printf '%s\n' "$file"
        fi
    done < {conffiles} > {conffiles}.filtered
    mv -- {conffiles}.filtered {conffiles}
fi"#
        )
        .unwrap();
    }
    fs::write(debian.join("coinstallable-filter.sh"), script).map_err(|error| error.to_string())?;
    rules.push_str("\nexecute_before_dh_fixperms:\n\t/bin/sh debian/coinstallable-filter.sh\n");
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
            "pkgname='probe'\nsource='https://example.invalid/probe.git'\nfrom='git'\ncoinstallable=true\n{extra}\n"
        )).unwrap();
        let mut rules = String::new();
        install(&recipe, &debian, &mut rules).unwrap();
        assert!(rules.contains("execute_before_dh_fixperms:\n"));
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
        Command::new("/bin/sh")
            .arg("debian/coinstallable-filter.sh")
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
