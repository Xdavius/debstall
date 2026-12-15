// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::process::Command;

use makedebpkg_rs::{
    cache::{Cache, CachePolicy},
    sources::{GitReference, GitRemote, GitSource, Provenance},
};
use sha2::{Digest, Sha256};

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

fn setup(root: &Path) -> (GitSource, Cache, PathBuf) {
    let origin = root.join("origin");
    std::fs::create_dir(&origin).unwrap();
    git(&origin, &["init", "--quiet", "-b", "main"]);
    git(&origin, &["config", "user.name", "Recipe Test"]);
    git(&origin, &["config", "user.email", "recipe@example.invalid"]);
    std::fs::write(origin.join("value"), "one\n").unwrap();
    git(&origin, &["add", "value"]);
    git(&origin, &["commit", "--quiet", "-m", "Initial source"]);
    let recipes = root.join("recipe");
    std::fs::create_dir(&recipes).unwrap();
    let source = GitSource {
        remote: GitRemote::Local(origin),
        reference: GitReference::Branch("main".into()),
    };
    (source, Cache::new(root.join("cache")), recipes)
}

fn recipe(directory: &Path, extra: &str) -> PathBuf {
    let path = directory.join("example.debscript");
    let checksum = makedebpkg_rs::sources::git_source_sha256(
        &directory.parent().unwrap().join("origin"),
        "HEAD",
    )
    .unwrap();
    std::fs::write(&path, format!("pkgname = 'example'\nsource = 'https://example.invalid/repo.git'\nfrom = 'git'\nbranch = 'main'\nsha256 = '{checksum}'\nbuildsystem = 'makefile'\n{extra}")).unwrap();
    path
}

fn patch(old: &str, new: &str) -> String {
    format!("diff --git a/value b/value\n--- a/value\n+++ b/value\n@@ -1 +1 @@\n-{old}\n+{new}\n")
}

#[test]
fn recipe_bundle_applies_ordered_patches_and_snapshots_exact_inputs() {
    let directory = tempfile::tempdir().unwrap();
    let (source, cache, recipes) = setup(directory.path());
    std::fs::write(recipes.join("first.patch"), patch("one", "two")).unwrap();
    std::fs::write(recipes.join("second.patch"), patch("two", "three")).unwrap();
    let firmware = [0, 0xff, 1, 0, 7];
    std::fs::write(recipes.join("firmware.bin"), firmware).unwrap();
    let path = recipe(
        &recipes,
        "patches = ['first.patch', 'second.patch']\nlocal_files = ['firmware.bin:/usr/lib/firmware/example.bin']\nfiles = ['value:/usr/share/example/value']",
    );
    let text = std::fs::read(&path).unwrap();
    let prepared = source
        .prepare_recipe(
            &path,
            &cache,
            &CachePolicy::default(),
            &directory.path().join("prepared"),
        )
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(prepared.source.directory.join("value")).unwrap(),
        "three\n"
    );
    assert_eq!(
        std::fs::read_to_string(directory.path().join("origin/value")).unwrap(),
        "one\n"
    );
    assert_eq!(prepared.inputs.len(), 3);
    let provenance: Provenance =
        toml::from_str(&std::fs::read_to_string(prepared.root.join("provenance.toml")).unwrap())
            .unwrap();
    assert_eq!(provenance.format_version, 3);
    assert_eq!(
        provenance.recipe_sha256,
        format!("{:x}", Sha256::digest(&text))
    );
    assert_eq!(
        provenance.source_commit,
        git(&directory.path().join("origin"), &["rev-parse", "HEAD"])
    );
    assert_eq!(provenance.source_reference, "refs/heads/main");
    for input in &provenance.inputs {
        let bytes = std::fs::read(prepared.root.join(&input.snapshot)).unwrap();
        assert_eq!(input.sha256, format!("{:x}", Sha256::digest(&bytes)));
    }
    let local = prepared
        .inputs
        .iter()
        .find(|input| input.field == "local_files")
        .unwrap();
    std::fs::write(recipes.join("firmware.bin"), "modified later").unwrap();
    std::fs::remove_dir_all(recipes).unwrap();
    assert_eq!(
        std::fs::read(prepared.root.join(&local.snapshot)).unwrap(),
        firmware
    );
    assert_eq!(
        std::fs::read(prepared.root.join("recipe.debscript")).unwrap(),
        text
    );
}

#[test]
fn failure_after_a_successful_patch_publishes_no_partial_bundle() {
    let directory = tempfile::tempdir().unwrap();
    let (source, cache, recipes) = setup(directory.path());
    std::fs::write(recipes.join("first.patch"), patch("one", "two")).unwrap();
    std::fs::write(recipes.join("bad.patch"), patch("not present", "three")).unwrap();
    let path = recipe(&recipes, "patches = ['first.patch', 'bad.patch']");
    let destination = directory.path().join("prepared");
    let error = source
        .prepare_recipe(&path, &cache, &CachePolicy::default(), &destination)
        .unwrap_err();
    assert!(error.contains("bad.patch"), "{error}");
    assert!(!destination.exists());
    assert!(!std::fs::read_dir(directory.path()).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".recipe-")
    }));
    assert_eq!(
        std::fs::read_to_string(directory.path().join("origin/value")).unwrap(),
        "one\n"
    );
}

#[test]
fn patches_cannot_write_outside_the_prepared_tree() {
    let directory = tempfile::tempdir().unwrap();
    let (source, cache, recipes) = setup(directory.path());
    let patch = "diff --git a/../../escaped b/../../escaped\nnew file mode 100644\n--- /dev/null\n+++ b/../../escaped\n@@ -0,0 +1 @@\n+escaped\n";
    std::fs::write(recipes.join("unsafe.patch"), patch).unwrap();
    let path = recipe(&recipes, "patches = ['unsafe.patch']");
    assert!(
        source
            .prepare_recipe(
                &path,
                &cache,
                &CachePolicy::default(),
                &directory.path().join("prepared")
            )
            .is_err()
    );
    assert!(!directory.path().join("escaped").exists());
    assert!(!directory.path().join("prepared").exists());
}

#[test]
fn post_patch_directory_and_file_checks_happen_before_publication() {
    let directory = tempfile::tempdir().unwrap();
    let (source, cache, recipes) = setup(directory.path());
    for extra in [
        "sourcedir = 'missing'",
        "files = ['missing:/usr/share/example/file']",
        "[package.example]\nsourcedir = 'missing'",
    ] {
        let path = recipe(&recipes, extra);
        assert!(
            source
                .prepare_recipe(
                    &path,
                    &cache,
                    &CachePolicy::default(),
                    &directory.path().join("prepared")
                )
                .is_err()
        );
        assert!(!directory.path().join("prepared").exists());
    }
}

#[cfg(unix)]
#[test]
fn local_links_are_snapshotted_only_when_they_resolve_inside_the_recipe() {
    use std::os::unix::fs::symlink;
    let directory = tempfile::tempdir().unwrap();
    let (source, cache, recipes) = setup(directory.path());
    std::fs::write(recipes.join("actual"), "local data").unwrap();
    symlink(recipes.join("actual"), recipes.join("linked")).unwrap();
    let path = recipe(&recipes, "local_files = ['linked:/usr/share/example/data']");
    let prepared = source
        .prepare_recipe(
            &path,
            &cache,
            &CachePolicy::default(),
            &directory.path().join("inside"),
        )
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(prepared.root.join(&prepared.inputs[0].snapshot)).unwrap(),
        "local data"
    );
    std::fs::remove_file(recipes.join("linked")).unwrap();
    symlink(
        directory.path().join("origin/value"),
        recipes.join("linked"),
    )
    .unwrap();
    assert!(
        source
            .prepare_recipe(
                &path,
                &cache,
                &CachePolicy::default(),
                &directory.path().join("outside")
            )
            .is_err()
    );
    assert!(!directory.path().join("outside").exists());
}

#[cfg(unix)]
#[test]
fn patches_and_file_mappings_cannot_follow_source_links_outside() {
    use std::os::unix::fs::symlink;
    let directory = tempfile::tempdir().unwrap();
    let (source, cache, recipes) = setup(directory.path());
    let outside = directory.path().join("protected");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("value"), "protected\n").unwrap();
    let origin = directory.path().join("origin");
    symlink(&outside, origin.join("linked")).unwrap();
    git(&origin, &["add", "linked"]);
    git(&origin, &["commit", "--quiet", "-m", "Add link"]);
    let change = "diff --git a/linked/value b/linked/value\n--- a/linked/value\n+++ b/linked/value\n@@ -1 +1 @@\n-protected\n+changed\n";
    std::fs::write(recipes.join("outside.patch"), change).unwrap();
    for extra in [
        "patches = ['outside.patch']",
        "files = ['linked/value:/usr/share/example/value']",
    ] {
        let path = recipe(&recipes, extra);
        assert!(
            source
                .prepare_recipe(
                    &path,
                    &cache,
                    &CachePolicy::default(),
                    &directory.path().join("prepared")
                )
                .is_err()
        );
        assert!(!directory.path().join("prepared").exists());
        assert_eq!(
            std::fs::read_to_string(outside.join("value")).unwrap(),
            "protected\n"
        );
    }
}

#[test]
fn changed_recipe_references_fail_before_acquisition() {
    let directory = tempfile::tempdir().unwrap();
    let (source, cache, recipes) = setup(directory.path());
    let path = recipe(&recipes, "");
    let text = std::fs::read_to_string(&path)
        .unwrap()
        .replace("branch = 'main'", "tag = 'v1'");
    std::fs::write(&path, text).unwrap();
    let error = source
        .prepare_recipe(
            &path,
            &cache,
            &CachePolicy::default(),
            &directory.path().join("prepared"),
        )
        .unwrap_err();
    assert!(error.contains("example.debscript"));
    assert!(!cache.root().exists());
    assert!(!directory.path().join("prepared").exists());
}
