// SPDX-License-Identifier: GPL-3.0-or-later

use makedebpkg_rs::debscript::Recipe;
use std::path::Path;

fn parse(text: &str) -> Result<Recipe, String> {
    Recipe::parse(Path::new("example.debscript"), text).map_err(|error| error.to_string())
}

const BASE: &str =
    "pkgname = 'example'\nsource = 'https://example.org/project.git'\nfrom = 'git'\n";

#[test]
fn existing_recipe_families_are_readable() {
    for (name, text) in [
        ("mesa", include_str!("fixtures/mesa.debscript")),
        ("xboxctl", include_str!("fixtures/xboxctl.debscript")),
        ("it87", include_str!("fixtures/it87-dkms.debscript")),
        ("xonedo", include_str!("fixtures/xonedo-dkms.debscript")),
        ("debstall", include_str!("fixtures/debstall.debscript")),
    ] {
        Recipe::parse(Path::new(name), text).unwrap();
    }
    let mesa = parse(include_str!("fixtures/mesa.debscript")).unwrap();
    assert_eq!(mesa.pkgname.as_slice().len(), 9);
    assert_eq!(mesa.from.as_deref(), Some("sid"));
    assert_eq!(mesa.target.as_deref(), Some("trixie"));
    let split = parse(include_str!("fixtures/debstall.debscript")).unwrap();
    assert_eq!(
        split.package["debstall"].sourcedir.as_deref(),
        Some("apps/debstall")
    );
}

#[test]
fn syntax_types_and_unknown_fields_report_the_file() {
    for (suffix, field) in [
        ("arch = 'amd64'", "arch"),
        ("debian_backports = 'yes'", "debian_backports"),
        ("makedepndes = []", "makedepndes"),
        ("[package.example]\nsourcedri = '.'", "sourcedri"),
    ] {
        let error = parse(&format!("{BASE}{suffix}")).unwrap_err();
        assert!(error.contains("example.debscript"), "{error}");
        assert!(error.contains(field), "{error}");
    }
    assert!(parse("pkgname = [").is_err());
    assert!(parse("pkgname = 'example'").unwrap_err().contains("source"));
}

#[test]
fn conflicting_git_references_and_invalid_backends_fail() {
    for suffix in [
        "branch = 'main'\ntag = 'v1'",
        "buildsystem = 'unknown'",
        "type = 'other'",
        "dkms_name = 'module'",
    ] {
        assert!(parse(&format!("{BASE}{suffix}")).is_err());
    }
}

#[test]
fn split_outputs_must_be_named_and_unique() {
    assert!(parse(&BASE.replace("'example'", "['example', 'example']")).is_err());
    assert!(parse(&BASE.replace("'example'", "[]")).is_err());
    assert!(parse(&format!("{BASE}[package.unlisted]\ndepends = []")).is_err());
}

#[test]
fn recipe_paths_cannot_escape_their_directory() {
    for suffix in [
        "sourcedir = '../outside'",
        "patches = ['/outside.patch']",
        "local_files = ['../key:/usr/share/key']",
        "files = ['file:/usr/../etc/file']",
        "local_files = ['file:/DEBIAN/postinst']",
        "[package.example]\nsourcedir = '../../outside'",
    ] {
        assert!(parse(&format!("{BASE}{suffix}")).is_err(), "{suffix}");
    }
    assert!(
        parse(&format!(
            "{BASE}sourcedir = '.'\nlocal_files = ['rule:/usr/lib/udev/rules.d/rule']"
        ))
        .is_ok()
    );
}

#[test]
fn explicit_dsc_and_debian_sources_have_distinct_rules() {
    assert!(parse("pkgname = 'example'\nsource = 'example'\nfrom = 'sid'").is_ok());
    assert!(parse("pkgname = 'example'\nsource = 'example'").is_err());
    assert!(parse("pkgname = 'example'\nsource = 'example.dsc'").is_ok());
    assert!(parse("pkgname = 'example'\nsource = 'example.dsc'\nfrom = 'sid'").is_err());
}

#[test]
fn metadata_and_target_settings_reject_invalid_values() {
    for suffix in [
        "pkgrel = '0'",
        "pkgver = 'invalid'",
        "target = '../trixie'",
        "arch = ['all', 'amd64']",
        "arch = ['amd64', 'amd64']",
        "buildsystem = 'cargo'\narch = ['all']",
        "depends = [\"libc6\\nInjected: yes\"]",
        "[package.example]\ndepends = ['']",
    ] {
        assert!(parse(&format!("{BASE}{suffix}")).is_err(), "{suffix}");
    }
}

#[test]
fn all_dependency_fields_and_split_overrides_use_the_relation_parser() {
    for suffix in [
        "depends = ['foo |']",
        "makedepends = ['foo>=']",
        "provides = ['virtual-foo>=1']",
        "conflicts = ['foo | bar']",
        "[package.example]\ndepends = ['foo, bar']",
    ] {
        assert!(parse(&format!("{BASE}{suffix}")).is_err(), "{suffix}");
    }
}
