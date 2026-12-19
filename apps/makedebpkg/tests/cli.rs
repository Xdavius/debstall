// SPDX-License-Identifier: GPL-3.0-or-later

use std::process::Command;

fn cli(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_makedebpkg"))
        .args(args)
        .env("LC_ALL", "C")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env(
            "XDG_CONFIG_HOME",
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/no-config"),
        )
        .output()
        .unwrap()
}

#[test]
fn validation_accepts_multiple_recipes_and_checks_after_a_failure() {
    let output = cli(&[
        "--validate",
        "tests/fixtures/mesa.debscript",
        "tests/fixtures/xboxctl.debscript",
    ]);
    assert!(output.status.success());
    let output = cli(&[
        "--validate",
        "missing.debscript",
        "tests/fixtures/mesa.debscript",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stdout).contains("mesa.debscript: valid"));
    assert!(String::from_utf8_lossy(&output.stderr).contains("missing.debscript"));
}

#[test]
fn usage_errors_are_distinct_from_recipe_errors() {
    for args in [&["--validate"][..], &["--validate", "--unknown"]] {
        assert_eq!(cli(args).status.code(), Some(2));
    }
    let help = cli(&["--help"]);
    assert!(help.status.success());
    let help = String::from_utf8_lossy(&help.stdout);
    assert!(help.contains("The default mode builds recipes"));
    assert!(help.contains("--lintian"));
    assert!(help.contains("--metadata"));
    assert!(help.contains("--optional RECIPE:GROUP"));
    assert!(help.contains("TTL/refresh policy as builds"));
    assert!(cli(&["--version"]).status.success());
    assert_eq!(
        cli(&[
            "--suite",
            "trixie",
            "--arch",
            "amd64",
            "tests/fixtures/missing.debscript"
        ])
        .status
        .code(),
        Some(1)
    );
}

#[test]
fn optional_groups_can_be_selected_alongside_explicit_binaries() {
    let output = cli(&[
        "--plan",
        "--suite",
        "trixie",
        "--arch",
        "amd64",
        "--optional",
        "mesa:dev",
        "--optional",
        "libdrm:dev",
        "--package",
        "mesa-vulkan-drivers",
        "tests/fixtures/mesa.debscript",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("Include optional groups: mesa:dev, libdrm:dev"));
    assert!(
        text.contains("extramakedepends: libdrm/libdrm-backport.debscript (automatic dev group)")
    );
    assert!(text.contains("Publish: mesa-vulkan-drivers"));
    for selector in ["mesa", "mesa:", "mesa:bad group", "mesa:dev:tests"] {
        assert_eq!(
            cli(&[
                "--plan",
                "--optional",
                selector,
                "tests/fixtures/mesa.debscript"
            ])
            .status
            .code(),
            Some(2)
        );
    }
    let output = cli(&[
        "--plan",
        "--suite",
        "trixie",
        "--arch",
        "amd64",
        "--optional",
        "mesa:missing",
        "tests/fixtures/mesa.debscript",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("unknown optional package group mesa:missing")
    );
}

#[test]
fn planning_groups_multiple_recipes_without_starting_builds() {
    let output = cli(&[
        "--plan",
        "--suite",
        "trixie",
        "--arch",
        "amd64",
        "tests/fixtures/mesa.debscript",
        "tests/fixtures/xboxctl.debscript",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(text.matches("Group ").count(), 1);
    assert!(text.contains("No chroot created"));
    assert!(text.contains("APT package resolution takes place during the build"));
    assert!(text.contains("venus-protocol-backport"));
    for args in [
        vec!["--plan", "--suite"],
        vec![
            "--validate",
            "--arch",
            "amd64",
            "tests/fixtures/mesa.debscript",
        ],
        vec!["--plan", "--validate", "tests/fixtures/mesa.debscript"],
    ] {
        assert_eq!(cli(&args).status.code(), Some(2));
    }
}

#[test]
fn french_locale_translates_help_errors_and_plan() {
    for (args, expected, success) in [
        (vec!["--help"], "Vérifier les recettes", true),
        (
            vec!["--validate", "tests/fixtures/mesa.debscript"],
            "mesa.debscript: valide",
            true,
        ),
        (
            vec![
                "--plan",
                "--suite",
                "trixie",
                "--arch",
                "amd64",
                "tests/fixtures/mesa.debscript",
            ],
            "Groupe 1",
            true,
        ),
        (
            vec![
                "--plan",
                "--suite",
                "bookworm",
                "--arch",
                "amd64",
                "tests/fixtures/mesa.debscript",
            ],
            "target trixie contredit --suite bookworm",
            false,
        ),
        (vec!["--invalid"], "option inconnue --invalid", false),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_makedebpkg"))
            .args(args)
            .env("LC_ALL", "fr_FR.UTF-8")
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .env(
                "XDG_CONFIG_HOME",
                concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/no-config"),
            )
            .output()
            .unwrap();
        assert_eq!(output.status.success(), success);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(text.contains(expected), "{text}");
    }
}

#[test]
fn english_fallback_and_locale_precedence_are_applied() {
    for (all, messages, lang, expected) in [
        ("C", "fr_FR.UTF-8", "fr_FR.UTF-8", "Validate recipes"),
        ("", "fr_CA.UTF-8", "en_US.UTF-8", "Vérifier les recettes"),
        ("", "", "fr_FR.UTF-8", "Vérifier les recettes"),
        ("de_DE.UTF-8", "", "", "Validate recipes"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_makedebpkg"))
            .arg("--help")
            .env("LC_ALL", all)
            .env("LC_MESSAGES", messages)
            .env("LANG", lang)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains(expected));
    }
}

#[test]
fn planning_loads_configuration_and_has_no_cache_write_side_effects() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.toml");
    let cache = directory.path().join("persistent-cache");
    std::fs::write(
        &path,
        format!(
            "suite = 'bookworm'\narch = ['amd64']\ncache_ttl_hours = 12\ncache_dir = {:?}",
            cache.to_str().unwrap()
        ),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_makedebpkg"))
        .args(["--plan", "--refresh", "--config"])
        .arg(&path)
        .arg("tests/fixtures/it87-dkms.debscript")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("LC_ALL", "C")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("bookworm / amd64"), "{text}");
    assert!(text.contains("validity 12 h / forced refresh yes"));
    assert!(!cache.exists());
}

#[test]
fn package_selection_is_validated_without_downloads_or_cache_creation() {
    let directory = tempfile::tempdir().unwrap();
    let cache = directory.path().join("cache");
    let output = Command::new(env!("CARGO_BIN_EXE_makedebpkg"))
        .args([
            "--plan",
            "--suite",
            "trixie",
            "--arch",
            "amd64",
            "--package",
            "debstall-sh",
            "--package",
            "makedebpkg",
            "--cache-dir",
        ])
        .arg(&cache)
        .arg("tests/fixtures/debstall-sh.debscript")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("LC_ALL", "C")
        .env("XDG_CONFIG_HOME", directory.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Publish: debstall-sh, makedebpkg"));
    assert!(!cache.exists());
    let output = cli(&[
        "--plan",
        "--suite",
        "trixie",
        "--arch",
        "amd64",
        "--package",
        "unknown",
        "tests/fixtures/debstall-sh.debscript",
    ]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("not declared"));
    assert_eq!(cli(&["--package"]).status.code(), Some(2));
    assert_eq!(
        cli(&[
            "--validate",
            "--package",
            "debstall-sh",
            "tests/fixtures/debstall-sh.debscript"
        ])
        .status
        .code(),
        Some(2)
    );
}
