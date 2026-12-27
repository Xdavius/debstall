// SPDX-License-Identifier: GPL-3.0-or-later

use makedebpkg::{
    config::{Config, suite_from_os_release},
    planner::Plan,
};
use std::path::PathBuf;

fn recipe(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("{name}.debscript"))
}

fn config() -> Config {
    Config {
        suite: Some("trixie".into()),
        architectures: vec!["amd64".into()],
        backports: false,
        ..Config::default()
    }
}

#[test]
fn compatible_recipes_share_one_group_in_input_order() {
    let plan = Plan::prepare(&[recipe("mesa"), recipe("xboxctl")], &config()).unwrap();
    assert_eq!(plan.groups.len(), 1);
    let (environment, jobs) = plan.groups.first_key_value().unwrap();
    assert_eq!(environment.suite, "trixie");
    assert!(environment.backports);
    assert_eq!(jobs.len(), 5);
    assert_eq!(jobs[3].recipe.pkgname, "mesa");
    assert_eq!(jobs[3].recipe.from.as_deref(), Some("sid"));
    assert_eq!(jobs[4].recipe.binary_names(), ["xboxctl"]);
}

#[test]
fn repository_policies_and_architectures_split_groups() {
    let mut options = config();
    let plan = Plan::prepare(&[recipe("mesa"), recipe("it87-dkms")], &options).unwrap();
    assert_eq!(plan.groups.len(), 2);
    options.architectures.push("i386".into());
    let plan = Plan::prepare(&[recipe("mesa")], &options).unwrap();
    assert_eq!(plan.groups.len(), 2);
    options.backports = true;
    options.architectures.truncate(1);
    assert_eq!(
        Plan::prepare(&[recipe("mesa"), recipe("it87-dkms")], &options)
            .unwrap()
            .groups
            .len(),
        1
    );
}

#[test]
fn contradictions_and_duplicate_recipes_fail_before_execution() {
    let mut options = config();
    options.suite = Some("bookworm".into());
    assert!(
        Plan::prepare(&[recipe("mesa")], &options)
            .unwrap_err()
            .contains("target")
    );
    options.suite = Some("trixie".into());
    options.architectures = vec!["arm64".into()];
    assert!(
        Plan::prepare(&[recipe("xboxctl")], &options)
            .unwrap_err()
            .contains("arch")
    );
    assert!(
        Plan::prepare(&[recipe("it87-dkms"), recipe("it87-dkms")], &options)
            .unwrap_err()
            .contains("more than once")
    );
}

#[test]
fn all_package_architecture_uses_concrete_chroot_architecture() {
    let plan = Plan::prepare(&[recipe("debstall-sh")], &config()).unwrap();
    assert_eq!(plan.groups.keys().next().unwrap().architecture, "amd64");
}

#[test]
fn defaults_only_identify_debian_without_executing_os_release() {
    assert_eq!(
        suite_from_os_release("ID=debian\nVERSION_CODENAME=\"trixie\"\n").unwrap(),
        "trixie"
    );
    assert!(suite_from_os_release("ID=ubuntu\nVERSION_CODENAME=noble").is_err());
    assert!(suite_from_os_release("ID=debian\nVERSION_CODENAME=$(command)").is_err());
}

#[test]
fn different_recipes_cannot_publish_the_same_binary_in_one_target() {
    assert!(
        Plan::prepare(&[recipe("mesa"), recipe("overlap")], &config())
            .unwrap_err()
            .contains("already produced")
    );
}

#[test]
fn apt_package_collection_plans_independent_binaries_for_each_architecture() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("browser.debscript");
    let text = "pkgname='browser-latest-deb'\npackages=['browser','browser-beta','browser-keyring']\nfrom='apt'\ntype='deb'\npkgver='latest'\narch=['amd64','arm64']\n[package.browser]\nsource='https://example.org/stable/binary-${arch}/Packages'\n[package.browser-beta]\nsource.amd64='https://example.org/beta-amd64/Packages'\nsource.arm64='https://example.org/beta-arm64/Packages'\npkgdesc='Browser beta'\ndepends=['additional-library']\n[package.browser-keyring]\nsource='https://example.org/stable/binary-${arch}/Packages'\narch=['all']\n";
    std::fs::write(&path, text).unwrap();
    let mut options = config();
    options.architectures.push("arm64".into());
    options.selected_packages = vec!["browser-beta".into()];
    let plan = Plan::prepare(std::slice::from_ref(&path), &options).unwrap();
    assert_eq!(plan.groups.len(), 2);
    for (environment, jobs) in &plan.groups {
        assert_eq!(jobs.len(), 3);
        assert_eq!(jobs[0].recipe.binary_names(), ["browser"]);
        assert_eq!(jobs[1].recipe.binary_names(), ["browser-beta"]);
        assert_eq!(jobs[1].recipe.pkgver.as_deref(), Some("latest"));
        assert_eq!(jobs[1].recipe.pkgdesc.as_deref(), Some("Browser beta"));
        assert_eq!(jobs[1].recipe.depends, ["additional-library"]);
        assert_eq!(
            jobs[1].recipe.source,
            format!(
                "https://example.org/beta-{}/Packages",
                environment.architecture
            )
        );
        assert!(jobs[1].recipe.sources.is_empty());
        assert_eq!(jobs[2].recipe.binary_names(), ["browser-keyring"]);
        assert_eq!(jobs[2].recipe.arch, ["all"]);
    }
    for invalid in [
        text.replace("[package.browser-beta]", "[package.unlisted]"),
        text.replace(
            "https://example.org/beta-arm64/Packages",
            "http://example.org/beta-arm64/Packages",
        ),
        text.replace("source.amd64=", "sha256.amd64="),
    ] {
        std::fs::write(&path, invalid).unwrap();
        assert!(Plan::prepare(std::slice::from_ref(&path), &options).is_err());
    }
}

#[test]
fn optional_binaries_and_local_descriptor_outputs_can_be_selected() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("probe.debscript");
    std::fs::write(
        &path,
        "pkgname='probe-source'\nsource='probe.dsc'\npackage.optional=['probe-dev']\n",
    )
    .unwrap();
    std::fs::write(temp.path().join("probe.dsc"), "Source: probe-source\nBinary: probe-bin, probe-dev, probe-udeb\nPackage-List:\n probe-bin deb misc optional arch=any\n probe-dev deb libdevel optional arch=any\n probe-udeb udeb debian-installer optional arch=any\n").unwrap();
    let mut options = config();
    options.selected_packages = vec!["probe-bin".into(), "probe-dev".into()];
    let plan = Plan::prepare(std::slice::from_ref(&path), &options).unwrap();
    let job = &plan.groups.values().next().unwrap()[0];
    assert!(job.recipe.automatic_packages());
    let row = makedebpkg::metadata::candidate(&path, &job.recipe);
    let fields = row.split('|').collect::<Vec<_>>();
    assert_eq!(
        &fields[11..],
        ["probe-bin;probe-dev", "probe-dev", "true", ""]
    );
    options.selected_packages = vec!["probe-udeb".into()];
    assert!(Plan::prepare(&[path], &options).is_err());
}

#[test]
fn optional_group_selectors_and_grouped_prerequisites_are_resolved_without_acquisition() {
    let temp = tempfile::tempdir().unwrap();
    let prerequisite = temp.path().join("library.debscript");
    std::fs::write(&prerequisite, "pkgname='library'\nsource='library'\nfrom='sid'\npackage.optional.dev=['library-dev']\npackage.optional.tests=['library-tests']\n").unwrap();
    let consumer = temp.path().join("app.debscript");
    std::fs::write(&consumer, "pkgname='app'\nsource='https://example.invalid/app.git'\nfrom='git'\npkgver = 'latest'\nextramakedepends=['library.debscript:dev']\nextradepends=['library.debscript']\n").unwrap();
    let mut options = config();
    options.selected_optional_groups = vec!["library:dev".into()];
    let plan = Plan::prepare(std::slice::from_ref(&consumer), &options).unwrap();
    let jobs = plan.groups.values().next().unwrap();
    assert_eq!(jobs.len(), 2);
    assert_eq!(jobs[0].recipe.pkgname, "library");
    assert_eq!(jobs[0].recipe.optional_groups["dev"], ["library-dev"]);
    let inputs = makedebpkg::sources::inspect_local_inputs(&consumer, &jobs[1].recipe).unwrap();
    assert_eq!(inputs[0].declared, "library.debscript");
    assert_eq!(inputs[0].path, prerequisite);
    let row = makedebpkg::metadata::candidate(&prerequisite, &jobs[0].recipe);
    assert!(row.ends_with("|dev=library-dev;tests=library-tests"));
    std::fs::write(&consumer, "pkgname='app'\nsource='https://example.invalid/app.git'\nfrom='git'\npkgver = 'latest'\nextramakedepends=['library.debscript:library-dev','library.debscript:package=library']\n").unwrap();
    assert_eq!(
        Plan::prepare(std::slice::from_ref(&consumer), &options)
            .unwrap()
            .groups
            .values()
            .next()
            .unwrap()
            .len(),
        2
    );
    options.selected_optional_groups = vec!["library:missing".into()];
    assert!(Plan::prepare(std::slice::from_ref(&consumer), &options).is_err());
    std::fs::write(&consumer, "pkgname='app'\nsource='https://example.invalid/app.git'\nfrom='git'\npkgver = 'latest'\nextramakedepends=['library.debscript:missing']\n").unwrap();
    assert!(makedebpkg::debscript::Recipe::load(&consumer).is_err());
}

#[test]
fn recipe_target_takes_precedence_over_configuration_defaults() {
    let options = Config {
        default_suite: Some("bookworm".into()),
        default_architectures: vec!["amd64".into()],
        ..Config::default()
    };
    let plan = Plan::prepare(&[recipe("mesa")], &options).unwrap();
    assert_eq!(plan.groups.keys().next().unwrap().suite, "trixie");
    let plan = Plan::prepare(&[recipe("it87-dkms")], &options).unwrap();
    assert_eq!(plan.groups.keys().next().unwrap().suite, "bookworm");
}
