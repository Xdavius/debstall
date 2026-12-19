// SPDX-License-Identifier: GPL-3.0-or-later

//! Versioned, data-only interface for external recipe translators.

use crate::{debscript::Recipe, packaging::GeneratedPackaging, sources::InputRecord};
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Translation {
    pub format: String,
    pub state: serde_json::Value,
    #[serde(default)]
    pub local_sources: Vec<String>,
    #[serde(default)]
    pub architectures: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub autodepends: BTreeMap<String, bool>,
    #[serde(default)]
    pub sources: Vec<TranslatedSource>,
    pub kernel_constraint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TranslatedSource {
    Git {
        directory: String,
    },
    File {
        location: String,
        filename: String,
        extract: bool,
        extract_to: Option<String>,
        sha256: Option<String>,
        sha512: Option<String>,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedGitInput {
    pub index: usize,
    pub directory: String,
    pub commit: String,
    pub sha256: String,
    #[serde(default)]
    pub submodules: Vec<PreparedSubmodule>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedSubmodule {
    pub directory: String,
    pub commit: String,
}

pub const GIT_MANIFEST: &str = ".makedebpkg-git.json";

pub fn prepared_git_inputs(root: &Path) -> Result<Vec<PreparedGitInput>, String> {
    let inputs: Vec<PreparedGitInput> = serde_json::from_slice(
        &std::fs::read(root.join(GIT_MANIFEST)).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    for input in &inputs {
        let relative = |value: &str| {
            !value.is_empty()
                && Path::new(value)
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_)))
        };
        if !relative(&input.directory)
            || input.directory.contains('/')
            || !crate::sources::is_commit(&input.commit)
            || input.sha256.len() != 64
            || !input.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
            || input.submodules.iter().any(|module| {
                !relative(&module.directory) || !crate::sources::is_commit(&module.commit)
            })
        {
            return Err(t!("translator.source_path").into_owned());
        }
    }
    Ok(inputs)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u32,
    pub operation: Operation,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Operation {
    Translate {
        path: PathBuf,
        text: String,
    },
    Resolve {
        recipe: Box<Recipe>,
        suite: String,
        architecture: String,
    },
    Prepare {
        recipe: Box<Recipe>,
        destination: PathBuf,
        inputs: Vec<InputRecord>,
        suite: String,
        architecture: String,
        cache: PathBuf,
        ttl_seconds: u64,
        refresh: bool,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub version: u32,
    pub result: Reply,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum Reply {
    Recipe(Box<Recipe>),
    Packaging(GeneratedPackaging),
    Error(String),
}

pub fn valid_format(format: &str) -> bool {
    !format.is_empty()
        && format
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn directory() -> PathBuf {
    std::env::var_os("MAKEDEBPKG_TRANSLATOR_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(
                option_env!("MAKEDEBPKG_DEFAULT_PLUGIN_DIR")
                    .unwrap_or("/usr/lib/makedebpkg/plugins"),
            )
        })
}

pub(crate) fn missing(format: &str) -> String {
    t!(
        "translator.missing",
        format = format,
        directory = directory().display()
    )
    .into_owned()
}

pub fn executable(format: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    if !valid_format(format) || format == "debscript" {
        return None;
    }
    let path = directory().join(format).canonicalize().ok()?;
    path.metadata()
        .ok()
        .filter(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .map(|_| path)
}

pub fn available_formats() -> Vec<String> {
    let mut formats = std::collections::BTreeSet::new();
    for entry in std::fs::read_dir(directory())
        .into_iter()
        .flatten()
        .flatten()
    {
        if let Some(format) = entry.file_name().to_str() {
            if executable(format).is_some() {
                formats.insert(format.to_owned());
            }
        }
    }
    formats.into_iter().collect()
}

fn invoke(format: &str, operation: Operation) -> Result<Reply, String> {
    let executable = executable(format).ok_or_else(|| missing(format))?;
    let request = serde_json::to_vec(&Request {
        version: PROTOCOL_VERSION,
        operation,
    })
    .map_err(|error| error.to_string())?;
    let output =
        crate::process::output_with_input(&mut std::process::Command::new(executable), &request)?;
    if !output.status.success() {
        return Err(t!(
            "translator.failed",
            format = format,
            detail = String::from_utf8_lossy(&output.stderr).trim()
        )
        .into_owned());
    }
    let response: Response = serde_json::from_slice(&output.stdout)
        .map_err(|error| t!("translator.response", format = format, detail = error).into_owned())?;
    if response.version != PROTOCOL_VERSION {
        return Err(t!("translator.protocol", format = format).into_owned());
    }
    match response.result {
        Reply::Error(error) => Err(error),
        result => Ok(result),
    }
}

fn recipe_reply(format: &str, reply: Reply) -> Result<Recipe, String> {
    let Reply::Recipe(recipe) = reply else {
        return Err(t!("translator.protocol", format = format).into_owned());
    };
    if recipe
        .translation
        .as_ref()
        .is_none_or(|translation| translation.format != format)
    {
        return Err(t!("translator.protocol", format = format).into_owned());
    }
    recipe.validate()?;
    Ok(*recipe)
}

pub(crate) fn translate(format: &str, path: &Path, text: &str) -> Result<Recipe, String> {
    recipe_reply(
        format,
        invoke(
            format,
            Operation::Translate {
                path: path.into(),
                text: text.into(),
            },
        )?,
    )
}

pub(crate) fn resolve(recipe: &Recipe, suite: &str, architecture: &str) -> Result<Recipe, String> {
    let format = &recipe
        .translation
        .as_ref()
        .expect("translated recipe")
        .format;
    recipe_reply(
        format,
        invoke(
            format,
            Operation::Resolve {
                recipe: Box::new(recipe.clone()),
                suite: suite.into(),
                architecture: architecture.into(),
            },
        )?,
    )
}

pub(crate) fn prepare(
    recipe: &Recipe,
    destination: &Path,
    inputs: &[InputRecord],
    suite: &str,
    architecture: &str,
    cache: &crate::cache::Cache,
    policy: &crate::cache::CachePolicy,
) -> Result<GeneratedPackaging, String> {
    let format = &recipe
        .translation
        .as_ref()
        .expect("translated recipe")
        .format;
    let reply = invoke(
        format,
        Operation::Prepare {
            recipe: Box::new(recipe.clone()),
            destination: destination.into(),
            inputs: inputs.to_vec(),
            suite: suite.into(),
            architecture: architecture.into(),
            cache: cache.root().into(),
            ttl_seconds: policy.ttl.as_secs(),
            refresh: policy.force_refresh,
        },
    )?;
    let Reply::Packaging(packaging) = reply else {
        return Err(t!("translator.protocol", format = format).into_owned());
    };
    let expected_directory = destination
        .canonicalize()
        .map_err(|error| error.to_string())?
        .join("source/debian");
    if packaging.directory != expected_directory
        || packaging.source_name != recipe.pkgname
        || packaging.binaries != recipe.binary_names()
        || !crate::dependencies::valid_version(&packaging.version)
        || !matches!(packaging.architecture.as_str(), "any" | "all")
        || packaging.binary_architectures.iter().any(|(name, arch)| {
            !packaging.binaries.contains(name) || !matches!(arch.as_str(), "any" | "all")
        })
        || !packaging.optional_binaries.is_empty()
        || packaging.discover_binaries
    {
        return Err(t!("translator.protocol", format = format).into_owned());
    }
    Ok(packaging)
}
