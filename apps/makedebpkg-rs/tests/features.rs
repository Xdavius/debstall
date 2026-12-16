// SPDX-License-Identifier: GPL-3.0-or-later

#[test]
fn help_reports_the_compiled_pacstall_capability() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_makedebpkg-rs"))
        .arg("--help")
        .env("LC_ALL", "C")
        .env("LANGUAGE", "en")
        .output()
        .unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(
        help.contains(if cfg!(feature = "pacstall") {
            "Optional Pacstall component: enabled"
        } else {
            "Optional Pacstall component: disabled"
        }),
        "{help}"
    );
}

#[cfg(not(feature = "pacstall"))]
#[test]
fn disabled_pacstall_fails_before_downloads_chroots_or_recipe_execution() {
    use std::{fs, process::Command};
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("probe.pacscript");
    let sentinel = root.path().join("must-not-exist");
    fs::write(&path, format!("touch '{}'\n", sentinel.display())).unwrap();
    for mode in [
        "--validate",
        "--metadata",
        "--shell-metadata",
        "--candidate-row",
        "--plan",
        "build",
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_makedebpkg-rs"));
        if ["--plan", "build"].contains(&mode) {
            command
                .args(["--suite", "trixie", "--arch", "amd64", "--cache-dir"])
                .arg(root.path().join("cache"));
        }
        if mode != "build" {
            command.arg(mode);
        }
        let output = command
            .arg(&path)
            .env("LC_ALL", "C")
            .env("LANGUAGE", "en")
            .env("XDG_CONFIG_HOME", root.path().join("config"))
            .current_dir(root.path())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{mode}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("--features pacstall"),
            "{mode}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let recipe = root.path().join("consumer.debscript");
    fs::write(
        &recipe,
        "pkgname='consumer'\nsource='consumer'\nfrom='sid'\nextramakedepends=['probe.pacscript']\n",
    )
    .unwrap();
    assert!(
        makedebpkg_rs::debscript::Recipe::load(&recipe)
            .unwrap_err()
            .to_string()
            .contains("--features pacstall")
    );
    assert!(!sentinel.exists());
    assert!(!root.path().join("cache").exists());
    assert!(!root.path().join("packages").exists());
}
