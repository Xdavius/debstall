// SPDX-License-Identifier: GPL-3.0-or-later

#[test]
fn help_reports_installed_translators() {
    let root = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_makedebpkg"))
        .arg("--help")
        .env("MAKEDEBPKG_TRANSLATOR_DIR", root.path())
        .env("LC_ALL", "C")
        .env("LANGUAGE", "en")
        .output()
        .unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(
        help.contains("Installed recipe translators: none"),
        "{help}"
    );
}

#[test]
fn missing_translator_fails_before_downloads_chroots_or_recipe_execution() {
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
        let mut command = Command::new(env!("CARGO_BIN_EXE_makedebpkg"));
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
            .env("MAKEDEBPKG_TRANSLATOR_DIR", root.path())
            .env("LANGUAGE", "en")
            .env("XDG_CONFIG_HOME", root.path().join("config"))
            .current_dir(root.path())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{mode}");
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("No translator installed for .pacscript"),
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
    let output = Command::new(env!("CARGO_BIN_EXE_makedebpkg"))
        .arg("--validate")
        .arg(&recipe)
        .env("LC_ALL", "C")
        .env("MAKEDEBPKG_TRANSLATOR_DIR", root.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("No translator installed for .pacscript")
    );
    assert!(!sentinel.exists());
    assert!(!root.path().join("cache").exists());
    assert!(!root.path().join("packages").exists());
}

#[test]
fn detects_an_external_translator_for_an_arbitrary_extension() {
    use makedebpkg::{
        debscript::Recipe,
        translator::{PROTOCOL_VERSION, Reply, Response, Translation},
    };
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};

    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("probe.custom");
    fs::write(&path, "custom recipe content").unwrap();
    let mut recipe = Recipe::parse(
        std::path::Path::new("probe.debscript"),
        "pkgname='probe'\npkgver='1'\nsource='probe'\nfrom='sid'\narch=['all']\n",
    )
    .unwrap();
    recipe.translation = Some(Translation {
        format: "custom".into(),
        state: serde_json::json!({"custom": true}),
        local_sources: Vec::new(),
        architectures: Default::default(),
        autodepends: Default::default(),
        sources: Vec::new(),
        kernel_constraint: None,
    });
    let plugin = root.path().join("custom");
    let response = serde_json::to_string(&Response {
        version: PROTOCOL_VERSION,
        result: Reply::Recipe(Box::new(recipe)),
    })
    .unwrap();
    fs::write(
        &plugin,
        format!("#!/bin/sh\ncat >/dev/null\ncat <<'EOF'\n{response}\nEOF\n"),
    )
    .unwrap();
    fs::set_permissions(&plugin, fs::Permissions::from_mode(0o755)).unwrap();
    let consumer = root.path().join("consumer.debscript");
    fs::write(
        &consumer,
        "pkgname='consumer'\nsource='consumer'\nfrom='sid'\nextramakedepends=['probe.custom']\n",
    )
    .unwrap();
    let run = |arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_makedebpkg"))
            .args(arguments)
            .env("LC_ALL", "C")
            .env("MAKEDEBPKG_TRANSLATOR_DIR", root.path())
            .current_dir(root.path())
            .output()
            .unwrap()
    };
    let help = run(&["--help"]);
    assert!(String::from_utf8_lossy(&help.stdout).contains("Installed recipe translators: custom"));
    let plan = run(&[
        "--plan",
        "--suite",
        "sid",
        "--arch",
        "amd64",
        "consumer.debscript",
    ]);
    assert!(
        plan.status.success(),
        "{}",
        String::from_utf8_lossy(&plan.stderr)
    );
    assert!(String::from_utf8_lossy(&plan.stdout).contains("probe"));
    fs::write(
        &plugin,
        "#!/bin/sh\ncat >/dev/null\nprintf '%s' '{\"version\":2,\"result\":{\"kind\":\"error\",\"data\":\"bad\"}}'\n",
    )
    .unwrap();
    let invalid = run(&["--validate", "probe.custom"]);
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("Incompatible translator protocol"));
}

#[test]
fn does_not_discover_plugins_on_path() {
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};
    let root = tempfile::tempdir().unwrap();
    let name = "test-path-only";
    let executable = root.path().join(name);
    fs::write(&executable, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink(
        &executable,
        root.path().join(format!("makedebpkg-translate-{name}")),
    )
    .unwrap();
    let path = root.path().join(format!("probe.{name}"));
    fs::write(&path, "custom recipe content").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_makedebpkg"))
        .args(["--validate"])
        .arg(path)
        .env_remove("MAKEDEBPKG_TRANSLATOR_DIR")
        .env("PATH", root.path())
        .env("LC_ALL", "C")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("No translator installed for .test-path-only")
    );
}
