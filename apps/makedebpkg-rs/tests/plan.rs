// SPDX-License-Identifier: GPL-3.0-or-later

use makedebpkg_rs::{
    build::Plan,
    config::{Config, suite_from_os_release},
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
    assert_eq!(jobs[3].recipe.pkgbase.as_deref(), Some("mesa"));
    assert_eq!(jobs[3].recipe.from.as_deref(), Some("sid"));
    assert_eq!(jobs[4].recipe.pkgname.as_slice(), ["xboxctl"]);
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
    let plan = Plan::prepare(&[recipe("debstall")], &config()).unwrap();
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
