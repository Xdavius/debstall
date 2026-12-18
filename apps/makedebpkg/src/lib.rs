// SPDX-License-Identifier: GPL-3.0-or-later

//! Package build engine modules for the incremental Rust migration.

pub mod build;
pub mod cache;
pub mod checksums;
pub mod chroot;
pub mod cli;
pub mod config;
pub mod debscript;
pub mod dependencies;
pub mod engine;
pub mod output;
pub mod packaging;
#[cfg(feature = "pacstall")]
pub mod pacscript;
#[cfg(feature = "pacstall")]
mod pacscript_context;
#[cfg(feature = "pacstall")]
mod pacscript_git;
#[cfg(feature = "pacstall")]
mod pacscript_lfs;
#[cfg(feature = "pacstall")]
mod pacscript_sources;
#[cfg(feature = "pacstall")]
mod pacscript_values;
pub mod parallelism;
pub mod patches;
pub mod process;
pub mod releases;
pub mod repository;
pub mod sources;
pub mod sources_debian;

pub mod i18n;
mod maintscripts;
pub mod metadata;
mod multiarch;

rust_i18n::i18n!("locales", fallback = "en");
