// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs;
use std::path::Path;

use makedebpkg::{debscript::Recipe, sources::inspect_local_inputs};

const BASE: &str = "pkgname = 'example'\nsource = 'https://example.org/project.git'\nfrom = 'git'\npkgver = 'latest'\n";

fn write_recipe(directory: &Path, suffix: &str) -> std::path::PathBuf {
    let path = directory.join("example.debscript");
    fs::write(&path, format!("{BASE}{suffix}")).unwrap();
    path
}

#[test]
fn local_inputs_are_resolved_without_executing_prerequisites() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("change.patch"), "patch content").unwrap();
    fs::write(directory.path().join("rule"), "udev rule").unwrap();
    fs::write(directory.path().join("prereq.debscript"), "exit 99").unwrap();
    let path = write_recipe(
        directory.path(),
        "patches = ['change.patch']\nlocal_files = ['rule:/usr/lib/udev/rules.d/rule']\nextramakedepends = ['prereq.debscript']",
    );
    let recipe = Recipe::load(&path).unwrap();
    let inputs = inspect_local_inputs(&path, &recipe).unwrap();
    assert_eq!(inputs.len(), 3);
    assert!(
        inputs
            .iter()
            .all(|input| input.path.is_absolute() && input.path.is_file())
    );
}

#[test]
fn missing_files_and_directories_report_the_recipe_and_field() {
    let directory = tempfile::tempdir().unwrap();
    let path = write_recipe(directory.path(), "patches = ['missing.patch']");
    let error = Recipe::load(&path).unwrap_err().to_string();
    assert!(
        error.contains("example.debscript")
            && error.contains("patches")
            && error.contains("missing.patch")
    );
    fs::create_dir(directory.path().join("missing.patch")).unwrap();
    assert!(Recipe::load(&path).is_err());
}

#[test]
fn maintainer_scripts_are_checked_and_snapshotted_without_execution() {
    let directory = tempfile::tempdir().unwrap();
    let path = write_recipe(directory.path(), "[scripts]\npostinst = 'postinst'");
    let script = directory.path().join("postinst");
    assert!(
        Recipe::load(&path)
            .unwrap_err()
            .to_string()
            .contains("scripts.postinst")
    );
    for invalid in [
        "echo missing-shebang\n#DEBHELPER#\n",
        "#!/bin/sh\nexit 0\n",
        "#!/bin/sh\n#DEBHELPER#\n#DEBHELPER#\n",
        "#!/bin/sh\n echo '#DEBHELPER#'\n",
        "#!/bin/sh\n#DEBHELPER#\n\0",
        "#!/bin/sh\r\n#DEBHELPER#\r\n",
    ] {
        fs::write(&script, invalid).unwrap();
        assert!(Recipe::load(&path).is_err(), "{invalid:?}");
    }
    let content = "#!/bin/sh\nset -e\ntouch SHOULD_NOT_EXIST\n#DEBHELPER#\nexit 0\n";
    fs::write(&script, content).unwrap();
    let recipe = Recipe::load(&path).unwrap();
    let destination = directory.path().join("snapshot");
    let records = makedebpkg::sources::snapshot_recipe(&path, &recipe, &destination).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].field, "scripts.postinst");
    assert_eq!(
        fs::read_to_string(destination.join(&records[0].snapshot)).unwrap(),
        content
    );
    assert!(!directory.path().join("SHOULD_NOT_EXIST").exists());
}

#[test]
fn local_dsc_must_exist_but_remote_dsc_is_not_downloaded() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("example.debscript");
    fs::write(&path, "pkgname = 'example'\nsource = 'example.dsc'").unwrap();
    assert!(Recipe::load(&path).is_err());
    fs::write(
        directory.path().join("example.dsc"),
        "Format: 3.0 (quilt)\n",
    )
    .unwrap();
    assert!(Recipe::load(&path).is_ok());
    fs::write(
        &path,
        "pkgname = 'example'\nsource = 'https://example.invalid/example.dsc'",
    )
    .unwrap();
    assert!(Recipe::load(&path).is_ok());
}

#[cfg(unix)]
#[test]
fn symlinks_must_stay_inside_the_recipe_directory() {
    use std::os::unix::fs::symlink;
    let directory = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("outside.patch"), "outside").unwrap();
    symlink(
        outside.path().join("outside.patch"),
        directory.path().join("change.patch"),
    )
    .unwrap();
    let path = write_recipe(directory.path(), "patches = ['change.patch']");
    assert!(Recipe::load(&path).is_err());
    fs::remove_file(directory.path().join("change.patch")).unwrap();
    fs::write(directory.path().join("inside.patch"), "inside").unwrap();
    symlink("inside.patch", directory.path().join("change.patch")).unwrap();
    assert!(Recipe::load(&path).is_ok());
    fs::remove_file(directory.path().join("change.patch")).unwrap();
    symlink(outside.path(), directory.path().join("external")).unwrap();
    let path = write_recipe(
        directory.path(),
        "local_files = ['external/outside.patch:/usr/share/example/patch']",
    );
    assert!(Recipe::load(&path).is_err());
}
