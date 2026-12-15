// SPDX-License-Identifier: GPL-3.0-or-later

use makedebpkg_rs::config::{Config, FileConfig, cache_ttl};
use std::fs;

#[test]
fn missing_optional_configuration_is_allowed_but_explicit_file_is_required() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("missing.toml");
    assert!(FileConfig::read(&path, true).is_ok());
    assert!(FileConfig::read(&path, false).is_err());
}

#[test]
fn configuration_rejects_unknown_fields_invalid_types_and_targets() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.toml");
    for text in [
        "sutie = 'trixie'",
        "arch = 'amd64'",
        "suite = 'all'",
        "arch = ['any']",
        "cache_dir = 'relative'",
        "cache_ttl_hours = -1",
        "cache_ttl_hours = 1.5",
        "cache_ttl_hours = 9223372036854775807",
    ] {
        fs::write(&path, text).unwrap();
        assert!(FileConfig::read(&path, false).is_err(), "{text}");
    }
    assert!(cache_ttl(u64::MAX).is_err());
    assert_eq!(cache_ttl(24).unwrap().as_secs(), 86400);
}

#[test]
fn file_settings_supply_defaults_without_overwriting_cli_values() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.toml");
    fs::write(&path, "suite = 'bookworm'\narch = ['i386']\nbackports = true\ncache_ttl_hours = 24\ncache_dir = '/tmp/default-cache'").unwrap();
    let mut config = Config {
        suite: Some("trixie".into()),
        architectures: vec!["amd64".into()],
        cache_dir: Some(directory.path().join("explicit")),
        cache_ttl_hours: Some(12),
        ..Config::default()
    };
    config.apply_file(FileConfig::read(&path, false).unwrap());
    assert_eq!(config.suite.as_deref(), Some("trixie"));
    assert_eq!(config.default_suite.as_deref(), Some("bookworm"));
    assert_eq!(config.architectures, ["amd64"]);
    assert_eq!(config.default_architectures, ["i386"]);
    assert_eq!(config.cache_policy().unwrap().ttl.as_secs(), 12 * 3600);
    assert!(config.backports);
    assert_eq!(config.cache_dir.unwrap(), directory.path().join("explicit"));
}
