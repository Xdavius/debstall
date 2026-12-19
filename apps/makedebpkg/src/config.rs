// SPDX-License-Identifier: GPL-3.0-or-later

//! Explicit target settings and native Debian defaults.

use rust_i18n::t;

use std::process::Command;

#[derive(Debug, Default)]
pub struct Config {
    pub suite: Option<String>,
    pub architectures: Vec<String>,
    pub backports: bool,
    pub default_suite: Option<String>,
    pub default_architectures: Vec<String>,
    pub cache_dir: Option<std::path::PathBuf>,
    pub cache_ttl_hours: Option<u64>,
    pub refresh: bool,
    pub lintian: bool,
    pub cache_explicit: bool,
    pub selected_packages: Vec<String>,
    pub selected_optional_groups: Vec<String>,
}

pub(crate) fn optional_selector(value: &str) -> Option<(&str, &str)> {
    let (recipe, group) = value.split_once(':')?;
    (crate::dependencies::package_name(recipe) && valid_optional_group(group))
        .then_some((recipe, group))
}

pub(crate) fn valid_optional_group(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
}

pub fn valid_target(value: &str) -> bool {
    !value.is_empty()
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

pub fn native_architecture() -> Result<String, String> {
    let output = Command::new("dpkg")
        .arg("--print-architecture")
        .output()
        .map_err(|error| t!("config.dpkg_missing", error = error).into_owned())?;
    if !output.status.success() {
        return Err(t!("config.dpkg_failed").into());
    }
    let value = String::from_utf8(output.stdout).map_err(|_| t!("config.dpkg_utf8"))?;
    let value = value.trim();
    if !valid_target(value) || matches!(value, "any" | "all") {
        return Err(t!("config.dpkg_invalid").into());
    }
    Ok(value.into())
}

pub fn native_suite() -> Result<String, String> {
    let text = std::fs::read_to_string("/etc/os-release")
        .map_err(|error| t!("config.os_release", error = error).into_owned())?;
    suite_from_os_release(&text)
}

pub fn suite_from_os_release(text: &str) -> Result<String, String> {
    let entries: std::collections::BTreeMap<_, _> = text
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key, value.trim_matches(['\'', '"'])))
        .collect();
    if entries.get("ID") == Some(&"debian") {
        if let Some(value) = entries.get("VERSION_CODENAME") {
            if valid_target(value) && *value != "all" {
                return Ok((*value).into());
            }
        }
    }
    Err(t!("config.suite_unknown").into())
}

pub const DEFAULT_CACHE_TTL_HOURS: u64 = 24;

#[derive(Debug, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FileConfig {
    pub suite: Option<String>,
    pub arch: Vec<String>,
    pub backports: bool,
    pub cache_dir: Option<std::path::PathBuf>,
    pub cache_ttl_hours: Option<u64>,
}

impl FileConfig {
    pub fn read(path: &std::path::Path, optional: bool) -> Result<Self, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if optional && error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(format!("{}: {error}", path.display())),
        };
        let settings: Self =
            toml::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
        if settings
            .suite
            .as_deref()
            .is_some_and(|s| !valid_target(s) || s == "all")
            || settings
                .arch
                .iter()
                .any(|a| !valid_target(a) || matches!(a.as_str(), "any" | "all"))
        {
            return Err(t!("config.file_target", path = path.display()).into_owned());
        }
        if settings
            .cache_dir
            .as_ref()
            .is_some_and(|path| !path.is_absolute())
        {
            return Err(t!("config.cache_absolute", path = path.display()).into_owned());
        }
        cache_ttl(settings.cache_ttl_hours.unwrap_or(DEFAULT_CACHE_TTL_HOURS))?;
        Ok(settings)
    }
}

impl Config {
    /// CLI values remain explicit. File values only supply defaults for targets.
    pub fn apply_file(&mut self, settings: FileConfig) {
        self.default_suite = settings.suite;
        self.default_architectures = settings.arch;
        self.backports |= settings.backports;
        if self.cache_dir.is_none() {
            self.cache_explicit |= settings.cache_dir.is_some();
            self.cache_dir = settings.cache_dir;
        }
        if self.cache_ttl_hours.is_none() {
            self.cache_ttl_hours = settings.cache_ttl_hours;
        }
    }

    pub fn cache_policy(&self) -> Result<crate::cache::CachePolicy, String> {
        Ok(crate::cache::CachePolicy {
            ttl: cache_ttl(self.cache_ttl_hours.unwrap_or(DEFAULT_CACHE_TTL_HOURS))?,
            force_refresh: self.refresh,
        })
    }
}

pub fn cache_ttl(hours: u64) -> Result<std::time::Duration, String> {
    hours
        .checked_mul(3600)
        .map(std::time::Duration::from_secs)
        .ok_or_else(|| t!("config.cache_ttl").into_owned())
}

pub fn default_config_path() -> Option<std::path::PathBuf> {
    xdg_directory("XDG_CONFIG_HOME", ".config").map(|path| path.join("makedebpkg-rs/config.toml"))
}

pub fn default_cache_path() -> Option<std::path::PathBuf> {
    xdg_directory("XDG_CACHE_HOME", ".cache").map(|path| path.join("makedebpkg-rs"))
}

fn xdg_directory(variable: &str, fallback: &str) -> Option<std::path::PathBuf> {
    std::env::var_os(variable)
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|path| path.join(fallback))
        })
}
