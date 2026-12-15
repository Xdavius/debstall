// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs;
use std::time::{Duration, UNIX_EPOCH};

use makedebpkg_rs::cache::{Cache, CachePolicy, Status};

#[test]
fn freshness_expires_at_24_hours_without_renewal_on_reads() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::new(directory.path().join("cache"));
    let policy = CachePolicy::default();
    let refreshed = UNIX_EPOCH + Duration::from_secs(10_000);
    assert!(!cache.root().exists());
    assert_eq!(
        cache
            .status_at("apt-trixie-amd64", &policy, refreshed)
            .unwrap(),
        Status::Missing
    );
    cache.record_success("apt-trixie-amd64", refreshed).unwrap();
    for age in [0, 3600, 86399] {
        assert_eq!(
            cache
                .status_at(
                    "apt-trixie-amd64",
                    &policy,
                    refreshed + Duration::from_secs(age)
                )
                .unwrap(),
            Status::Fresh
        );
    }
    assert_eq!(
        cache
            .status_at("apt-trixie-amd64", &policy, refreshed + policy.ttl)
            .unwrap(),
        Status::Expired
    );
    assert_eq!(
        fs::read_to_string(cache.root().join("metadata/apt-trixie-amd64.success")).unwrap(),
        "10000\n"
    );
}

#[test]
fn invalid_timestamps_and_clock_rollback_require_refresh() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::new(directory.path().into());
    cache
        .record_success("git-project", UNIX_EPOCH + Duration::from_secs(100))
        .unwrap();
    assert_eq!(
        cache
            .status_at("git-project", &CachePolicy::default(), UNIX_EPOCH)
            .unwrap(),
        Status::Invalid
    );
    for value in ["not a timestamp", "-1", "18446744073709551616"] {
        fs::write(directory.path().join("metadata/git-project.success"), value).unwrap();
        assert_eq!(
            cache
                .status_at("git-project", &CachePolicy::default(), UNIX_EPOCH)
                .unwrap(),
            Status::Invalid
        );
    }
}

#[test]
fn failed_refresh_preserves_the_last_success_and_does_not_run_on_fresh_cache() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::new(directory.path().into());
    cache.record_success("apt-index", UNIX_EPOCH).unwrap();
    let before = fs::read(directory.path().join("metadata/apt-index.success")).unwrap();
    assert!(
        cache
            .refresh_if_needed("apt-index", &CachePolicy::default(), || Err(
                "network failed".into()
            ))
            .is_err()
    );
    assert_eq!(
        before,
        fs::read(directory.path().join("metadata/apt-index.success")).unwrap()
    );
    assert!(
        cache
            .refresh_if_needed("apt-index", &CachePolicy::default(), || Ok(()))
            .unwrap()
    );
    assert!(
        !cache
            .refresh_if_needed("apt-index", &CachePolicy::default(), || panic!(
                "fresh metadata must be reused"
            ))
            .unwrap()
    );
    assert_eq!(
        fs::read_dir(directory.path().join("metadata"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn force_refresh_and_zero_lifetime_do_not_delete_payloads() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::new(directory.path().into());
    fs::write(directory.path().join("package.deb"), "cached archive").unwrap();
    let now = std::time::SystemTime::now();
    cache.record_success("apt", now).unwrap();
    let force = CachePolicy {
        force_refresh: true,
        ..CachePolicy::default()
    };
    assert_eq!(
        cache.status_at("apt", &force, now).unwrap(),
        Status::RefreshRequested
    );
    let zero = CachePolicy {
        ttl: Duration::ZERO,
        force_refresh: false,
    };
    assert_eq!(cache.status_at("apt", &zero, now).unwrap(), Status::Expired);
    assert_eq!(
        fs::read_to_string(directory.path().join("package.deb")).unwrap(),
        "cached archive"
    );
}

#[test]
fn cache_keys_cannot_escape_the_metadata_directory() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::new(directory.path().into());
    for key in ["", ".", "..", "../outside", "/absolute", "with/slash"] {
        assert!(cache.record_success(key, UNIX_EPOCH).is_err());
    }
    assert!(!directory.path().join("metadata").exists());
}
