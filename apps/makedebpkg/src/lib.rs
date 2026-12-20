// SPDX-License-Identifier: GPL-3.0-or-later

//! Package build engine modules for the incremental Rust migration.

mod apt_artifact;
mod artifact_metadata;
pub mod backends;
pub mod cache;
pub mod checksums;
pub mod chroot;
pub mod cli;
pub mod config;
pub mod debscript;
pub mod dependencies;
pub mod engine;
mod git_lfs;
pub mod output;
pub mod packaging;
pub mod parallelism;
pub mod patches;
pub mod planner;
pub mod process;
pub mod releases;
pub mod repository;
pub mod sources;
pub mod sources_debian;
mod target_worker;
pub mod translated_sources;
pub mod translator;

pub mod i18n;
mod maintscripts;
pub mod metadata;
mod multiarch;

rust_i18n::i18n!("locales", fallback = "en");
