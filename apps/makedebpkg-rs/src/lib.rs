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
pub mod pacscript;
pub mod patches;
pub mod process;
pub mod releases;
pub mod repository;
pub mod sources;

pub mod i18n;

rust_i18n::i18n!("locales", fallback = "en");
