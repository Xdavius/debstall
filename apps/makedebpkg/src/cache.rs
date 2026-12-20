// SPDX-License-Identifier: GPL-3.0-or-later

//! Persistent freshness metadata. Reading a cache never renews its lifetime.
//! Cached payloads require their own integrity checks before reuse.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rust_i18n::t;

#[derive(Debug, Clone)]
pub struct CachePolicy {
    pub ttl: Duration,
    pub force_refresh: bool,
}

pub fn record_tree(root: &Path) -> Result<(), String> {
    let mut records = std::collections::BTreeMap::new();
    for entry in std::fs::read_dir(root).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.file_name().is_some_and(|name| {
            name == ".integrity" || name == "lock" || name == "partial" || name == "auxfiles"
        }) {
            continue;
        }
        if !path
            .symlink_metadata()
            .map_err(|e| e.to_string())?
            .is_file()
        {
            return Err(t!("engine.output_invalid").into_owned());
        }
        records.insert(
            path.file_name()
                .expect("cache filename")
                .to_string_lossy()
                .into_owned(),
            crate::output::digest(&path)?,
        );
    }
    let bytes = serde_json::to_vec(&records).map_err(|e| e.to_string())?;
    let temporary = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
    std::fs::write(temporary.path(), bytes).map_err(|e| e.to_string())?;
    temporary
        .persist(root.join(".integrity"))
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn verify_tree(root: &Path) -> Result<(), String> {
    let records: std::collections::BTreeMap<String, String> =
        serde_json::from_slice(&std::fs::read(root.join(".integrity")).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    if records.is_empty() {
        return Err(t!("engine.output_invalid").into_owned());
    }
    let expected: std::collections::BTreeSet<_> = records.keys().cloned().collect();
    let actual: std::collections::BTreeSet<_> = std::fs::read_dir(root)
        .map_err(|e| e.to_string())?
        .map(|entry| {
            entry
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .map_err(|e| e.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter(|name| ![".integrity", "lock", "partial", "auxfiles"].contains(&name.as_str()))
        .collect();
    if actual != expected {
        return Err(t!("engine.output_invalid").into_owned());
    }
    for (name, expected) in records {
        if Path::new(&name).components().count() != 1
            || Path::new(&name)
                .file_name()
                .and_then(|value| value.to_str())
                != Some(&name)
            || crate::output::digest(&root.join(name))? != expected
        {
            return Err(t!("engine.output_invalid").into_owned());
        }
    }
    Ok(())
}

impl Default for CachePolicy {
    fn default() -> Self {
        Self {
            ttl: Duration::from_secs(24 * 3600),
            force_refresh: false,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    Missing,
    Fresh,
    Expired,
    Invalid,
    RefreshRequested,
}

#[derive(Debug)]
pub struct Cache {
    root: PathBuf,
}

impl Cache {
    /// Constructing a cache handle has no filesystem side effects.
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn status_at(
        &self,
        key: &str,
        policy: &CachePolicy,
        now: SystemTime,
    ) -> Result<Status, String> {
        let path = self.marker(key)?;
        if policy.force_refresh {
            return Ok(Status::RefreshRequested);
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Status::Missing);
            }
            Err(error) => return Err(format!("{}: {error}", path.display())),
        };
        let Some(last_success) = text
            .trim()
            .parse::<u64>()
            .ok()
            .and_then(|seconds| UNIX_EPOCH.checked_add(Duration::from_secs(seconds)))
        else {
            return Ok(Status::Invalid);
        };
        // Clock rollback or a future timestamp cannot prove freshness.
        let Ok(age) = now.duration_since(last_success) else {
            return Ok(Status::Invalid);
        };
        Ok(if age < policy.ttl {
            Status::Fresh
        } else {
            Status::Expired
        })
    }

    /// Publish only after a successful metadata refresh. Replace atomically so
    /// readers cannot see a partially written timestamp.
    pub fn record_success(&self, key: &str, completed: SystemTime) -> Result<(), String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let marker = self.marker(key)?;
        let seconds = completed
            .duration_since(UNIX_EPOCH)
            .map_err(|_| t!("cache.clock").into_owned())?
            .as_secs();
        let parent = marker.parent().expect("cache marker has a parent");
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
        let mut temporary = None;
        for _ in 0..32 {
            let path = parent.join(format!(
                ".refresh-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => {
                    temporary = Some((Temporary(path), file));
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("{}: {error}", path.display())),
            }
        }
        let (temporary, mut file) = temporary.ok_or_else(|| t!("cache.temporary").into_owned())?;
        writeln!(file, "{seconds}")
            .and_then(|_| file.sync_all())
            .map_err(|error| format!("{}: {error}", temporary.0.display()))?;
        drop(file);
        std::fs::rename(&temporary.0, &marker)
            .map_err(|error| format!("{}: {error}", marker.display()))?;
        Ok(())
    }

    /// A failed refresh never updates the success marker. Payload publication
    /// and concurrent-writer locking remain the caller's responsibility.
    pub fn refresh_if_needed(
        &self,
        key: &str,
        policy: &CachePolicy,
        refresh: impl FnOnce() -> Result<(), String>,
    ) -> Result<bool, String> {
        if self.status_at(key, policy, SystemTime::now())? == Status::Fresh {
            return Ok(false);
        }
        refresh()?;
        self.record_success(key, SystemTime::now())?;
        Ok(true)
    }

    fn marker(&self, key: &str) -> Result<PathBuf, String> {
        if key.is_empty()
            || matches!(key, "." | "..")
            || !key
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        {
            return Err(t!("cache.key").into_owned());
        }
        Ok(self.root.join("metadata").join(format!("{key}.success")))
    }
}

/// Return the recorded SHA256 only when a mutable source is fresh and intact.
pub(crate) fn mutable_source_digest(
    directory: &Path,
    policy: &CachePolicy,
) -> Result<Option<String>, String> {
    let state = Cache::new(directory.into());
    if state.status_at("source", policy, SystemTime::now())? != Status::Fresh {
        return Ok(None);
    }
    Ok(std::fs::read_to_string(directory.join("source.sha256"))
        .ok()
        .filter(|hash| crate::sources::verify_file_sha256(&directory.join("source"), hash).is_ok()))
}

/// Record the checksum of a successfully downloaded source atomically, then its freshness.
pub(crate) fn record_source_digest(directory: &Path, digest: &str) -> Result<(), String> {
    let mut temporary =
        tempfile::NamedTempFile::new_in(directory).map_err(|error| error.to_string())?;
    temporary
        .write_all(digest.as_bytes())
        .map_err(|error| error.to_string())?;
    temporary
        .persist(directory.join("source.sha256"))
        .map_err(|error| error.to_string())?;
    Cache::new(directory.into()).record_success("source", SystemTime::now())
}

struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
