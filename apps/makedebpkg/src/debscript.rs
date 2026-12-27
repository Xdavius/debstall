// SPDX-License-Identifier: GPL-3.0-or-later

//! Declarative debscript parsing and validation. Recipes are never executed.

use rust_i18n::t;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::dependencies::package_name;
use crate::sources::{GitReference, is_commit};

#[derive(Debug)]
pub struct RecipeError {
    pub path: PathBuf,
    pub message: String,
}

impl fmt::Display for RecipeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.path.display(), self.message)
    }
}

impl std::error::Error for RecipeError {}

/// A common list, or exact file lists selected by Debian binary architecture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CoinstallableFiles {
    Common(Vec<String>),
    Architectures(BTreeMap<String, Vec<String>>),
}

impl Default for CoinstallableFiles {
    fn default() -> Self {
        Self::Common(Vec::new())
    }
}

impl CoinstallableFiles {
    fn entries(&self) -> Vec<(Option<&str>, &str)> {
        match self {
            Self::Common(paths) => paths.iter().map(|path| (None, path.as_str())).collect(),
            Self::Architectures(targets) => targets
                .iter()
                .flat_map(|(arch, paths)| {
                    paths
                        .iter()
                        .map(move |path| (Some(arch.as_str()), path.as_str()))
                })
                .collect(),
        }
    }

    fn is_empty(&self) -> bool {
        self.entries().is_empty()
    }

    fn valid_architectures(&self) -> bool {
        match self {
            Self::Common(_) => true,
            Self::Architectures(targets) => targets.keys().all(|arch| {
                crate::config::valid_target(arch) && !matches!(arch.as_str(), "any" | "all")
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Package {
    pub pkgdesc: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub arch: Vec<String>,
    pub coinstallable: Option<bool>,
    pub coinstallable_files: CoinstallableFiles,
    pub sourcedir: Option<String>,
    pub depends: Vec<String>,
    pub backup: Vec<String>,
    pub install_files: Vec<String>,
    pub files: Vec<String>,
    pub folders: Vec<String>,
    pub local_files: Vec<String>,
    #[serde(default)]
    pub scripts: Scripts,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Scripts {
    pub preinst: Option<String>,
    pub postinst: Option<String>,
    pub prerm: Option<String>,
    pub postrm: Option<String>,
}

impl Scripts {
    pub fn entries(&self) -> [(&'static str, Option<&str>); 4] {
        [
            ("preinst", self.preinst.as_deref()),
            ("postinst", self.postinst.as_deref()),
            ("prerm", self.prerm.as_deref()),
            ("postrm", self.postrm.as_deref()),
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Overrides {
    pub prepare: Vec<String>,
    pub configure: Vec<String>,
    pub build: Vec<String>,
    pub test: Vec<String>,
    pub install: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Systemd {
    pub enable: bool,
    pub start: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactSource {
    pub source: String,
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sourcedir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedArtifactSource {
    pub source: String,
    pub sha256: Option<String>,
    pub sourcedir: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub variants: BTreeMap<String, ArtifactSource>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<crate::translator::Translation>,
    pub pkgname: String,
    pub packages: Option<Vec<String>>,
    #[serde(default)]
    pub optional_packages: Vec<String>,
    #[serde(default)]
    pub optional_groups: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub source: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub source_variants: BTreeMap<String, ArtifactSource>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sources: BTreeMap<String, NamedArtifactSource>,
    pub pkgver: Option<String>,
    pub epoch: Option<u64>,
    pub pkgrel: Option<String>,
    pub pkgdesc: Option<String>,
    pub url: Option<String>,
    #[serde(default)]
    pub license: Vec<String>,
    #[serde(default)]
    pub maintainer: Vec<String>,
    #[serde(default)]
    pub repology: Vec<String>,
    pub from: Option<String>,
    pub branch: Option<String>,
    pub tag: Option<String>,
    pub release: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    pub sha256: Option<String>,
    pub target: Option<String>,
    #[serde(default)]
    pub arch: Vec<String>,
    pub coinstallable: Option<bool>,
    #[serde(default)]
    pub coinstallable_files: CoinstallableFiles,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub buildsystem: Option<String>,
    pub sourcedir: Option<String>,
    pub dkms_name: Option<String>,
    #[serde(default)]
    pub overrides: Overrides,
    pub systemd: Option<Systemd>,
    #[serde(default)]
    pub scripts: Scripts,
    pub dkms_config: Option<String>,
    #[serde(default)]
    pub dkms_sources: Vec<String>,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub folders: Vec<String>,
    #[serde(default)]
    pub local_files: Vec<String>,
    #[serde(default)]
    pub debian_backports: bool,
    #[serde(default)]
    pub clean_build_on_disk: bool,
    pub nproc_limit: Option<crate::parallelism::NprocLimit>,
    #[serde(default)]
    pub makedepends: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dh_libdir: Vec<String>,
    #[serde(default)]
    pub depends: Vec<String>,
    #[serde(default)]
    pub extramakedepends: Vec<String>,
    #[serde(default)]
    pub extradepends: Vec<String>,
    pub repository: Option<crate::repository::Repository>,
    #[serde(default)]
    pub provides: Vec<String>,
    #[serde(default)]
    pub conflicts: Vec<String>,
    #[serde(default)]
    pub breaks: Vec<String>,
    #[serde(default)]
    pub replaces: Vec<String>,
    #[serde(default)]
    pub recommends: Vec<String>,
    #[serde(default)]
    pub suggests: Vec<String>,
    #[serde(default)]
    pub enhances: Vec<String>,
    #[serde(default)]
    pub patches: Vec<String>,
    #[serde(default)]
    pub backup: Vec<String>,
    #[serde(default)]
    pub package: BTreeMap<String, Package>,
}

impl Recipe {
    pub(crate) fn git_source(&self) -> bool {
        self.from
            .as_deref()
            .is_some_and(|from| from == "git" || from.starts_with("git:"))
    }

    pub(crate) fn git_reference(&self) -> Result<GitReference, String> {
        match self.from.as_deref() {
            Some("git") => Ok(if let Some(release) = &self.release {
                GitReference::Release(release.clone())
            } else if let Some(tag) = &self.tag {
                if tag == "latest" {
                    GitReference::LatestTag
                } else {
                    GitReference::Tag(tag.clone())
                }
            } else if let Some(branch) = &self.branch {
                GitReference::Branch(branch.clone())
            } else {
                GitReference::Head
            }),
            Some("git:release") => Ok(GitReference::Release("latest".into())),
            Some("git:tag") => Ok(GitReference::LatestTag),
            Some(from) => match from
                .strip_prefix("git:")
                .and_then(|selector| selector.split_once(':'))
            {
                Some(("branch", name)) if !name.is_empty() => Ok(GitReference::Branch(name.into())),
                Some(("tag", name)) if !name.is_empty() => Ok(GitReference::Tag(name.into())),
                Some(("commit", id)) if is_commit(id) => {
                    Ok(GitReference::Commit(id.to_ascii_lowercase()))
                }
                _ => Err(t!("recipe.git_from").into_owned()),
            },
            None => Err(t!("recipe.git_from").into_owned()),
        }
    }

    pub(crate) fn fixed_pkgver(&self) -> Option<&str> {
        self.pkgver
            .as_deref()
            .filter(|version| *version != "latest")
    }

    pub(crate) fn artifact_type(&self) -> bool {
        matches!(
            self.kind.as_deref(),
            Some("binary" | "appimage" | "deb" | "meta")
        )
    }

    pub(crate) fn apt_artifact(&self) -> bool {
        self.kind.as_deref() == Some("deb") && self.from.as_deref() == Some("apt")
    }

    pub(crate) fn version_from_download(&self) -> bool {
        matches!(
            (self.kind.as_deref(), self.from.as_deref()),
            (Some("deb"), None | Some("url")) | (Some("appimage"), Some("url"))
        ) && self.sha256.as_deref() == Some("skip")
            && self.source.starts_with("https://")
            && !self.source.contains("${pkgver}")
            && crate::backends::artifact::release_source(self).is_none()
    }

    pub(crate) fn source_inputs(&self) -> impl Iterator<Item = (&str, Option<&str>)> {
        std::iter::once((self.source.as_str(), self.sha256.as_deref()))
            .filter(|(source, _)| !source.is_empty())
            .chain(
                self.source_variants
                    .values()
                    .map(|variant| (variant.source.as_str(), variant.sha256.as_deref())),
            )
            .chain(self.sources.values().flat_map(|source| {
                std::iter::once((source.source.as_str(), source.sha256.as_deref())).chain(
                    source
                        .variants
                        .values()
                        .map(|variant| (variant.source.as_str(), variant.sha256.as_deref())),
                )
            }))
    }

    pub fn automatic_packages(&self) -> bool {
        self.packages.is_none()
            && !self.git_source()
            && !self.is_translated()
            && self.kind.as_deref() != Some("repository")
            && !self.artifact_type()
    }

    pub fn primary_packages(&self) -> &[String] {
        if self.automatic_packages() {
            &[]
        } else {
            self.packages
                .as_deref()
                .unwrap_or(std::slice::from_ref(&self.pkgname))
        }
    }

    pub fn optional_names(&self) -> Vec<String> {
        let mut seen = std::collections::BTreeSet::new();
        self.optional_packages
            .iter()
            .chain(self.optional_groups.values().flatten())
            .filter(|name| seen.insert(*name))
            .cloned()
            .collect()
    }

    /// Names known before acquisition, in declaration order.
    pub fn binary_names(&self) -> Vec<String> {
        let mut names = self.primary_packages().to_vec();
        names.extend(self.optional_names());
        if self.automatic_packages() {
            for name in self.package.keys() {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
        }
        names
    }

    pub(crate) fn coinstallable_files(&self, name: &str) -> Vec<(Option<&str>, &str)> {
        self.coinstallable_files
            .entries()
            .into_iter()
            .chain(
                self.package
                    .get(name)
                    .into_iter()
                    .flat_map(|package| package.coinstallable_files.entries()),
            )
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub(crate) fn coinstallable(&self, name: &str) -> Option<bool> {
        self.package
            .get(name)
            .and_then(|package| package.coinstallable)
            .or(self.coinstallable)
    }

    pub fn build_jobs(&self, available: usize) -> Result<usize, String> {
        self.nproc_limit
            .as_ref()
            .map_or_else(|| Ok(available.max(1)), |limit| limit.resolve(available))
    }
    pub(crate) fn for_target(&self, _suite: &str, _architecture: &str) -> Result<Self, String> {
        if self.is_translated() {
            return crate::translator::resolve(self, _suite, _architecture);
        }
        let mut recipe = self.clone();
        if let Some(variant) = recipe.source_variants.remove(_architecture) {
            recipe.source = variant.source;
            recipe.sha256 = variant.sha256;
            if variant.sourcedir.is_some() {
                recipe.sourcedir = variant.sourcedir;
            }
        }
        recipe.source_variants.clear();
        for source in recipe.sources.values_mut() {
            if let Some(variant) = source.variants.remove(_architecture) {
                source.source = variant.source;
                source.sha256 = variant.sha256;
                if variant.sourcedir.is_some() {
                    source.sourcedir = variant.sourcedir;
                }
            }
            source.variants.clear();
        }
        Ok(recipe)
    }
    pub(crate) fn binary_architecture<'a>(&self, name: &str, fallback: &'a str) -> &'a str {
        if let Some(translation) = &self.translation {
            if let Some(architectures) = translation.architectures.get(name) {
                return if architectures.iter().any(|arch| arch == "all") {
                    "all"
                } else {
                    "any"
                };
            }
        }
        if self
            .package
            .get(name)
            .is_some_and(|package| package.arch == ["all"])
        {
            return "all";
        }
        fallback
    }

    pub(crate) fn autodepends(&self, _name: &str) -> bool {
        self.translation
            .as_ref()
            .and_then(|translation| translation.autodepends.get(_name))
            .copied()
            .unwrap_or(true)
    }

    pub(crate) fn is_translated(&self) -> bool {
        self.translation.is_some()
    }

    /// Preserve a source epoch by default, or replace it when explicitly set.
    pub fn version_with_epoch(&self, version: &str) -> String {
        let without_epoch = version.split_once(':').map_or(version, |(_, rest)| rest);
        match self.epoch {
            Some(0) => without_epoch.into(),
            Some(epoch) => format!("{epoch}:{without_epoch}"),
            None if version
                .split_once(':')
                .is_some_and(|(epoch, _)| epoch.bytes().all(|c| c == b'0')) =>
            {
                without_epoch.into()
            }
            None => version.into(),
        }
    }

    pub fn generated_version(&self, upstream: &str) -> String {
        let separator = if self.kind.as_deref() == Some("deb") {
            '+'
        } else if self.is_translated()
            || self.git_source()
            || matches!(
                self.kind.as_deref(),
                Some("repository" | "binary" | "appimage" | "meta")
            )
        {
            '-'
        } else {
            '+'
        };
        self.version_with_epoch(&format!(
            "{upstream}{separator}makedebpkg{}",
            self.pkgrel.as_deref().unwrap_or("1")
        ))
    }

    pub fn load(path: &Path) -> Result<Self, RecipeError> {
        let text = std::fs::read_to_string(path).map_err(|error| RecipeError {
            path: path.into(),
            message: error.to_string(),
        })?;
        let recipe = Self::parse(path, &text)?;
        let inputs =
            crate::sources::inspect_local_inputs(path, &recipe).map_err(|message| RecipeError {
                path: path.into(),
                message,
            })?;
        for (source, checksum) in recipe.source_inputs() {
            if let (Some(expected), Some(input)) = (
                checksum,
                inputs
                    .iter()
                    .find(|input| input.field == "source" && input.declared == source),
            ) {
                crate::sources::verify_file_sha256(&input.path, expected).map_err(|message| {
                    RecipeError {
                        path: path.into(),
                        message,
                    }
                })?;
            }
        }
        if let Some(repository) = &recipe.repository {
            for candidate in std::iter::once(repository.clone()).chain(
                repository
                    .variants
                    .keys()
                    .map(|suite| repository.resolved(suite)),
            ) {
                let key = inputs
                    .iter()
                    .find(|input| {
                        input.field == "repository.key" && input.declared == candidate.key
                    })
                    .expect("inspected key");
                crate::sources::verify_file_sha256(&key.path, &candidate.key_sha256).map_err(
                    |message| RecipeError {
                        path: path.into(),
                        message,
                    },
                )?;
            }
        }
        Ok(recipe)
    }

    pub fn parse(path: &Path, text: &str) -> Result<Self, RecipeError> {
        if let Some(format) = path
            .extension()
            .and_then(|extension| extension.to_str())
            .filter(|format| *format != "debscript")
        {
            return crate::translator::translate(format, path, text).map_err(|message| {
                RecipeError {
                    path: path.into(),
                    message,
                }
            });
        }
        let error = |message: String| RecipeError {
            path: path.into(),
            message,
        };
        let mut table: toml::Table = toml::from_str(text).map_err(|err| error(err.to_string()))?;
        // Accept previous declarations so existing catalogs can be migrated independently.
        let base = table.remove("pkgbase");
        if base.is_some() || table.get("pkgname").is_some_and(toml::Value::is_array) {
            if table.contains_key("packages") {
                return Err(error(t!("recipe.legacy_packages").into_owned()));
            }
            let names = match table.remove("pkgname") {
                Some(toml::Value::Array(names)) => names,
                Some(name) => vec![name],
                None => return Err(error(t!("recipe.package_required").into_owned())),
            };
            let root = base
                .or_else(|| names.first().cloned())
                .ok_or_else(|| error(t!("recipe.package_required").into_owned()))?;
            table.insert("pkgname".into(), root);
            table.insert("packages".into(), toml::Value::Array(names));
        }
        if table.contains_key("optional_packages") || table.contains_key("optional_groups") {
            return Err(error(t!("recipe.optional_field").into_owned()));
        }
        if let Some(optional) = table
            .get_mut("package")
            .and_then(toml::Value::as_table_mut)
            .and_then(|package| package.remove("optional"))
        {
            let field = if optional.is_table() {
                "optional_groups"
            } else {
                "optional_packages"
            };
            table.insert(field.into(), optional);
        }
        if table.get("type").and_then(toml::Value::as_str) == Some("meta") {
            table
                .entry("source")
                .or_insert_with(|| toml::Value::String("meta".into()));
            table
                .entry("arch")
                .or_insert_with(|| toml::Value::Array(vec![toml::Value::String("all".into())]));
        }
        normalize_architecture_sources(&mut table).map_err(&error)?;
        normalize_package_sources(&mut table).map_err(&error)?;
        let mut recipe: Self =
            toml::Value::Table(table)
                .try_into()
                .map_err(|error: toml::de::Error| RecipeError {
                    path: path.into(),
                    message: error.to_string(),
                })?;
        if recipe.translation.is_some() {
            return Err(RecipeError {
                path: path.into(),
                message: t!("translator.internal").into_owned(),
            });
        }
        if recipe.from.as_deref() == Some("url") {
            recipe.sha256.get_or_insert_with(|| "skip".into());
            if recipe.pkgver.as_deref() != Some("latest")
                || !recipe.source_variants.is_empty()
                || !recipe.repology.is_empty()
                || !recipe.version_from_download()
            {
                return Err(error(t!("artifact.url_fields").into_owned()));
            }
        }
        recipe.validate().map_err(|message| RecipeError {
            path: path.into(),
            message,
        })?;
        Ok(recipe)
    }

    pub fn validate(&self) -> Result<(), String> {
        if let Some(limit) = &self.nproc_limit {
            limit.resolve(1)?;
        }
        if !package_name(&self.pkgname) {
            return Err(t!("recipe.invalid_base").into());
        }
        for (group, members) in &self.optional_groups {
            if !crate::config::valid_optional_group(group) || members.is_empty() {
                return Err(t!("recipe.optional_group", group = group).into_owned());
            }
            let mut seen = std::collections::BTreeSet::new();
            for name in members {
                if !package_name(name) || !seen.insert(name) {
                    return Err(t!("recipe.invalid_name", name = format!("{name:?}")).into_owned());
                }
            }
        }
        if self
            .optional_packages
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != self.optional_packages.len()
        {
            return Err(t!("recipe.optional_duplicate").into_owned());
        }
        let names = &self.binary_names();
        if self.packages.as_ref().is_some_and(Vec::is_empty)
            || (!self.automatic_packages() && names.is_empty())
        {
            return Err(t!("recipe.package_required").into());
        }
        if let Some(translation) = &self.translation {
            if !crate::translator::valid_format(&translation.format)
                || translation.format == "debscript"
                || translation
                    .architectures
                    .iter()
                    .any(|(name, architectures)| {
                        !names.contains(name)
                            || architectures
                                .iter()
                                .any(|architecture| !crate::config::valid_target(architecture))
                    })
                || translation
                    .autodepends
                    .keys()
                    .any(|name| !names.contains(name))
            {
                return Err(t!("translator.protocol", format = &translation.format).into_owned());
            }
            crate::translated_sources::validate(translation)?;
        }
        let mut seen = std::collections::BTreeSet::new();
        for name in names {
            if !package_name(name) || !seen.insert(name) {
                return Err(t!("recipe.invalid_name", name = format!("{name:?}")).into_owned());
            }
            if self.coinstallable(name) == Some(true)
                && (self.binary_architecture(
                    name,
                    if self.arch.iter().any(|arch| arch == "all") {
                        "all"
                    } else {
                        "any"
                    },
                ) == "all"
                    || self.kind.as_deref() == Some("dkms")
                    || self.kind.as_deref() == Some("repository"))
            {
                return Err(t!("recipe.coinstallable").into_owned());
            }
        }
        if crate::apt_artifact::grouped(self) {
            for recipe in crate::apt_artifact::build_recipes(self)? {
                recipe.validate()?;
            }
            return Ok(());
        }
        if self.source.is_empty() && self.sources.is_empty() {
            return Err(t!("recipe.empty_source").into());
        }
        if !self.sources.is_empty()
            && (self.kind.as_deref() != Some("binary")
                || !self.source.is_empty()
                || self.sha256.is_some()
                || !self.source_variants.is_empty()
                || self.sourcedir.is_some()
                || self.from.is_some())
        {
            return Err(t!("artifact.named_sources").into_owned());
        }
        let artifact = self.artifact_type();
        let git = self.git_source() && !artifact;
        let legacy_git = self.branch.is_some() || self.tag.is_some() || self.release.is_some();
        let git_reference = self
            .git_source()
            .then(|| self.git_reference())
            .transpose()?;
        let pinned_git = git_reference.as_ref().is_some_and(GitReference::pinned);
        if let Some(reference) = &git_reference {
            if self.from.as_deref() != Some("git") && legacy_git {
                return Err(t!("recipe.git_mixed").into_owned());
            }
            if pinned_git && self.pkgver.as_deref() == Some("latest")
                || !legacy_git && self.pkgver.is_none()
            {
                return Err(t!("recipe.git_pkgver").into_owned());
            }
            if self.from.as_deref() != Some("git") {
                reference.remote_ref()?;
            }
        }
        let latest_artifact = crate::backends::artifact::release_source(self).is_some();
        if self.filename.is_some() && !latest_artifact {
            return Err(t!("artifact.filename").into_owned());
        }
        if !self.source_variants.is_empty() {
            if !matches!(self.kind.as_deref(), Some("binary" | "appimage" | "deb")) {
                return Err(t!("artifact.variant").into_owned());
            }
            for (architecture, variant) in &self.source_variants {
                if matches!(architecture.as_str(), "any" | "all")
                    || !crate::config::valid_target(architecture)
                    || (!self.arch.is_empty()
                        && !self
                            .arch
                            .iter()
                            .any(|arch| arch == "any" || arch == architecture))
                {
                    return Err(t!("artifact.variant").into_owned());
                }
                let mut candidate = self.clone();
                candidate.source_variants.clear();
                candidate.source = variant.source.clone();
                candidate.sha256 = variant.sha256.clone();
                if variant.sourcedir.is_some() {
                    candidate.sourcedir = variant.sourcedir.clone();
                }
                candidate.validate()?;
            }
        }
        if !self.dh_libdir.is_empty()
            && !(self.kind.as_deref() == Some("binary") || (git && self.kind.is_none()))
        {
            return Err(t!("recipe.dh_libdir").into_owned());
        }
        for directory in &self.dh_libdir {
            relative_path("dh_libdir", directory)?;
            if !Path::new(directory)
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
                || directory.contains(':')
            {
                return Err(t!("recipe.dh_libdir").into_owned());
            }
        }
        let direct_files =
            git || matches!(self.kind.as_deref(), Some("binary" | "appimage" | "meta"));
        let has_extra_files = !self.coinstallable_files.is_empty()
            || self
                .package
                .values()
                .any(|package| !package.coinstallable_files.is_empty());
        if has_extra_files && (!git || self.is_translated()) {
            return Err(t!("multiarch.debscript_only").into_owned());
        }
        if has_extra_files
            && !names
                .iter()
                .any(|name| self.coinstallable(name) == Some(true))
        {
            return Err(t!("multiarch.file_path", path = "coinstallable_files").into_owned());
        }
        for name in names {
            let package_files = self
                .package
                .get(name)
                .map(|package| package.coinstallable_files.entries())
                .unwrap_or_default();
            if !self.coinstallable_files.valid_architectures()
                || self
                    .package
                    .get(name)
                    .is_some_and(|package| !package.coinstallable_files.valid_architectures())
            {
                return Err(t!("recipe.arch").into_owned());
            }
            if !package_files.is_empty() && self.coinstallable(name) != Some(true) {
                return Err(t!("multiarch.file_path", path = name.as_str()).into_owned());
            }
            for (_, path) in self.coinstallable_files(name) {
                if path.is_empty()
                    || path.ends_with('/')
                    || path
                        .split('/')
                        .any(|part| part.is_empty() || part == "." || part == "..")
                    || path
                        .chars()
                        .any(|c| c.is_control() || "*?[]{}\\".contains(c))
                    || Path::new(path).is_absolute()
                    || path.split('/').next() == Some("DEBIAN")
                {
                    return Err(t!("multiarch.file_path", path = path).into_owned());
                }
            }
        }
        if self.repository.is_some() && self.kind.as_deref() != Some("repository") {
            return Err(t!("repository.invalid").into_owned());
        }
        if git {
            if !self.source.starts_with("https://") || self.source.len() <= 8 {
                return Err(t!("recipe.git_https").into());
            }
        } else if self.kind.as_deref() == Some("repository") {
            crate::repository::validate(self)?;
        } else if artifact {
            crate::backends::artifact::validate(self)?;
        } else if self.source.ends_with(".dsc") {
            if self.source.starts_with("http://") {
                return Err(t!("debian.https").into_owned());
            }
            if self.from.is_some() {
                return Err(t!("recipe.dsc_from").into());
            }
            if !self.source.starts_with("https://") && !self.source.starts_with("http://") {
                relative_path("source", &self.source)?;
            }
        } else if !package_name(&self.source) || self.from.as_deref().is_none_or(str::is_empty) {
            return Err(t!("recipe.debian_source").into());
        }
        if self.release.is_some()
            && ((!git && !latest_artifact) || self.branch.is_some() || self.tag.is_some())
        {
            return Err(t!("recipe.release_selector").into_owned());
        }
        if self.release.as_deref().is_some_and(|value| {
            value.is_empty() || value.chars().any(|c| c.is_control() || c.is_whitespace())
        }) {
            return Err(t!("recipe.release_value").into_owned());
        }
        let floating_git = git && !pinned_git;
        let direct_https_artifact =
            matches!(self.kind.as_deref(), Some("deb" | "binary" | "appimage"))
                && matches!(self.from.as_deref(), None | Some("url"))
                && self.source.starts_with("https://");
        match self.sha256.as_deref() {
            Some("skip") if !floating_git && !latest_artifact && !direct_https_artifact => {
                return Err(t!("recipe.sha_skip").into_owned());
            }
            Some("skip") => {}
            Some(value) if value.starts_with("remote:") && artifact && !latest_artifact => {
                crate::artifact_metadata::remote_url(
                    &self.source,
                    value,
                    self.pkgver.as_deref().unwrap_or("1"),
                )?;
            }
            Some(value) if value.len() == 64 && value.bytes().all(|c| c.is_ascii_hexdigit()) => {}
            Some(_) => return Err(t!("recipe.sha_value").into_owned()),
            None if git && !floating_git => return Err(t!("recipe.sha_required").into_owned()),
            None => {}
        }
        if (self.branch.is_some() && !git) || (self.tag.is_some() && !git && !latest_artifact) {
            return Err(t!("recipe.git_refs").into());
        }
        if self.branch.is_some() && self.tag.is_some() {
            return Err(t!("recipe.exclusive_refs").into());
        }
        for (field, value) in [
            ("branch", &self.branch),
            ("tag", &self.tag),
            ("target", &self.target),
        ] {
            if value
                .as_deref()
                .is_some_and(|value| value.is_empty() || value.chars().any(char::is_whitespace))
            {
                return Err(t!("recipe.whitespace", field = field).into_owned());
            }
        }
        if let Some(kind) = &self.kind {
            if !(kind == "dkms" && git || (kind == "repository" || artifact) && !git) {
                return Err(t!("recipe.dkms_type").into());
            }
        }
        if let Some(system) = &self.buildsystem {
            if !matches!(
                system.as_str(),
                "auto" | "cargo" | "makefile" | "cmake" | "meson" | "autoconf"
            ) || !git
                || self.kind.is_some()
            {
                return Err(t!("recipe.buildsystem").into());
            }
        }
        if git
            && self.kind.is_none()
            && self.buildsystem.is_none()
            && [
                &self.overrides.configure,
                &self.overrides.build,
                &self.overrides.test,
                &self.overrides.install,
            ]
            .iter()
            .any(|values| !values.is_empty())
        {
            return Err(t!("recipe.buildsystem_required").into_owned());
        }
        if git
            && self.kind.is_none()
            && self.buildsystem.is_none()
            && self
                .package
                .values()
                .any(|package| !package.install_files.is_empty())
        {
            return Err(t!("recipe.package_files").into_owned());
        }
        if self.systemd.is_some() && !direct_files {
            return Err(t!("recipe.systemd_git").into_owned());
        }
        for (field, values) in [
            ("prepare", &self.overrides.prepare),
            ("configure", &self.overrides.configure),
            ("build", &self.overrides.build),
            ("test", &self.overrides.test),
            ("install", &self.overrides.install),
        ] {
            if !values.is_empty()
                && (!git || self.kind.as_deref() == Some("dkms") && field != "prepare")
            {
                return Err(t!("recipe.git_phase", field = field).into_owned());
            }
            for value in values {
                if value.trim().is_empty()
                    || value.chars().any(|c| {
                        c.is_control() && !(field == "prepare" && matches!(c, '\n' | '\t'))
                    })
                {
                    return Err(t!("recipe.phase_value", field = field).into_owned());
                }
            }
        }
        if matches!(self.buildsystem.as_deref(), Some("makefile" | "cargo"))
            && !self.overrides.configure.is_empty()
        {
            return Err(t!(
                "recipe.no_configure",
                backend = self.buildsystem.as_deref().unwrap()
            )
            .into_owned());
        }
        if let Some(description) = &self.pkgdesc {
            validate_description("pkgdesc", description)?;
        }
        for (name, package) in &self.package {
            if let Some(description) = &package.pkgdesc {
                validate_description(&format!("package.{name}.pkgdesc"), description)?;
            }
        }
        if self.kind.as_deref() != Some("dkms")
            && (self.dkms_name.is_some()
                || self.dkms_config.is_some()
                || !self.dkms_sources.is_empty())
        {
            return Err(t!("recipe.dkms_fields").into());
        }
        for (field, value) in [
            ("sourcedir", &self.sourcedir),
            ("dkms_config", &self.dkms_config),
        ] {
            if let Some(value) = value {
                relative_path(field, value)?;
            }
        }
        for (name, value) in self.scripts.entries() {
            if let Some(value) = value {
                relative_path(&format!("scripts.{name}"), value)?;
            }
        }
        if !self.folders.is_empty() {
            if !direct_files {
                return Err(t!("recipe.package_files").into_owned());
            }
            if names.len() > 1 {
                return Err(t!("packaging.split_files").into_owned());
            }
        }
        for (field, values) in [
            ("patches", &self.patches),
            ("local_files", &self.local_files),
            ("files", &self.files),
            ("folders", &self.folders),
            ("backup", &self.backup),
            ("dkms_sources", &self.dkms_sources),
            ("extramakedepends", &self.extramakedepends),
            ("extradepends", &self.extradepends),
        ] {
            for value in values {
                if field == "folders" {
                    folder_mapping(field, value, artifact)?;
                } else if matches!(field, "files" | "local_files") {
                    mapping(field, value)?;
                } else if matches!(field, "extramakedepends" | "extradepends") {
                    let (path, _) = crate::planner::dependency_reference(value)
                        .map_err(|message| format!("{field}: {message}"))?;
                    relative_path(field, path)?;
                } else {
                    relative_path(field, value)?;
                }
            }
        }
        for (name, package) in &self.package {
            if !package_name(name) || (!self.automatic_packages() && !names.contains(name)) {
                return Err(t!("recipe.unlisted_package", name = name).into_owned());
            }
            if !package.arch.is_empty()
                && (package.arch != ["all"]
                    || !(self.kind.as_deref() == Some("binary")
                        || (git
                            && self.kind.is_none()
                            && self.buildsystem.as_deref() != Some("cargo"))))
            {
                return Err(t!("recipe.package_arch", name = name).into_owned());
            }
            for (script, value) in package.scripts.entries() {
                if let Some(value) = value {
                    relative_path(&format!("package.{name}.scripts.{script}"), value)?;
                }
            }
            if let Some(value) = &package.sourcedir {
                relative_path(&format!("package.{name}.sourcedir"), value)?;
            }
            for value in &package.backup {
                relative_path(&format!("package.{name}.backup"), value)?;
            }
            for value in &package.install_files {
                let field = format!("package.{name}.install_files");
                relative_path(&field, value)?;
                if value
                    .chars()
                    .any(|c| c.is_whitespace() || "*?[]{}$#\\".contains(c))
                    || !Path::new(value)
                        .components()
                        .all(|c| matches!(c, Component::Normal(_)))
                {
                    return Err(t!("recipe.install_path", field = field).into_owned());
                }
            }
            for (field, values) in [
                ("files", &package.files),
                ("folders", &package.folders),
                ("local_files", &package.local_files),
            ] {
                for value in values {
                    let field_name = format!("package.{name}.{field}");
                    if field == "folders" {
                        folder_mapping(&field_name, value, artifact)?;
                    } else {
                        mapping(&field_name, value)?;
                    }
                }
            }
            if (!package.install_files.is_empty()
                || !package.files.is_empty()
                || !package.folders.is_empty()
                || !package.local_files.is_empty())
                && !direct_files
            {
                return Err(t!("recipe.package_files").into_owned());
            }
        }
        for (field, value) in [("target", &self.target), ("from", &self.from)] {
            if !(field == "from" && self.git_source())
                && value
                    .as_deref()
                    .is_some_and(|s| !crate::config::valid_target(s))
            {
                return Err(t!("recipe.invalid_target", field = field).into_owned());
            }
        }
        if self.pkgrel.as_deref().is_some_and(|s| {
            s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) || s.bytes().all(|c| c == b'0')
        }) {
            return Err(t!("recipe.revision").into());
        }
        if self.pkgver.as_deref() == Some("latest") {
            if !git && !latest_artifact && !self.apt_artifact() && !self.version_from_download() {
                if !matches!(self.kind.as_deref(), Some("binary" | "deb" | "appimage")) {
                    return Err(t!("artifact.repology_project").into_owned());
                }
                crate::artifact_metadata::repology_project(self)?;
            }
        } else if self
            .pkgver
            .as_deref()
            .is_some_and(|s| !crate::dependencies::valid_version(s))
        {
            return Err(t!("recipe.version").into());
        }
        if self.epoch.is_some()
            && self
                .pkgver
                .as_deref()
                .is_some_and(|version| version.contains(':'))
        {
            return Err(t!("recipe.epoch_duplicate").into_owned());
        }
        if self
            .arch
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != self.arch.len()
            || (self.arch.len() > 1 && self.arch.iter().any(|a| a == "any" || a == "all"))
        {
            return Err(t!("recipe.arch_mix").into());
        }
        if self.buildsystem.as_deref() == Some("cargo") && self.arch.iter().any(|a| a == "all") {
            return Err(t!("recipe.cargo_arch").into());
        }
        for (field, values) in [
            ("depends", &self.depends),
            ("makedepends", &self.makedepends),
            ("provides", &self.provides),
            ("conflicts", &self.conflicts),
            ("breaks", &self.breaks),
            ("replaces", &self.replaces),
            ("recommends", &self.recommends),
            ("suggests", &self.suggests),
            ("enhances", &self.enhances),
            ("license", &self.license),
            ("maintainer", &self.maintainer),
            ("repology", &self.repology),
        ] {
            for value in values {
                single_line(field, value)?;
            }
        }
        let template_version = match self.pkgver.as_deref() {
            Some("latest") => "1",
            Some(version) => version,
            None => "",
        };
        for (field, values) in [
            ("depends", &self.depends),
            ("makedepends", &self.makedepends),
            ("provides", &self.provides),
            ("conflicts", &self.conflicts),
            ("breaks", &self.breaks),
            ("replaces", &self.replaces),
            ("recommends", &self.recommends),
            ("suggests", &self.suggests),
            ("enhances", &self.enhances),
        ] {
            for value in values {
                let value =
                    crate::artifact_metadata::relation_template(self, value, template_version)?;
                crate::dependencies::Relation::parse(field, &value)?;
            }
        }
        for (name, package) in &self.package {
            for value in &package.depends {
                let value =
                    crate::artifact_metadata::relation_template(self, value, template_version)?;
                crate::dependencies::Relation::parse(&format!("package.{name}.depends"), &value)?;
            }
        }
        for value in [&self.url, &self.dkms_name].into_iter().flatten() {
            single_line("url/dkms_name", value)?;
        }
        for (name, package) in &self.package {
            for value in &package.depends {
                single_line(&format!("package.{name}.depends"), value)?;
            }
        }
        if self.arch.iter().any(|arch| {
            arch.is_empty()
                || !arch
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        }) {
            return Err(t!("recipe.arch").into());
        }
        Ok(())
    }
}

fn normalize_architecture_sources(table: &mut toml::Table) -> Result<(), String> {
    let architectures: Vec<String> = table
        .get("arch")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .map(str::to_owned)
        .collect();
    normalize_source_fields(table, "source_variants", &architectures)?;
    for (field, variants) in [("package", "source_variants"), ("sources", "variants")] {
        if let Some(entries) = table.get_mut(field).and_then(toml::Value::as_table_mut) {
            for (_, entry) in entries.iter_mut() {
                if let Some(entry) = entry.as_table_mut() {
                    normalize_source_fields(entry, variants, &architectures)?;
                }
            }
        }
    }
    Ok(())
}

// Keep the internal artifact model shared with legacy recipes and translated inputs.
fn normalize_source_fields(
    table: &mut toml::Table,
    variants_field: &str,
    architectures: &[String],
) -> Result<(), String> {
    let fields = ["source", "sha256", "sourcedir"];
    if !fields
        .iter()
        .any(|field| table.get(*field).is_some_and(toml::Value::is_table))
    {
        return Ok(());
    }
    if table.contains_key(variants_field) || !table.contains_key("source") {
        return Err(t!("artifact.architecture_fields").into_owned());
    }
    let unrestricted = architectures.is_empty() || architectures.iter().any(|arch| arch == "any");
    let mut targets = BTreeSet::new();
    for field in fields {
        if let Some(map) = table.get(field).and_then(toml::Value::as_table) {
            if map.is_empty() || map.values().any(|value| !value.is_str()) {
                return Err(t!("artifact.architecture_fields").into_owned());
            }
            for architecture in map.keys().filter(|arch| arch.as_str() != "all") {
                if architecture == "any"
                    || !crate::config::valid_target(architecture)
                    || (!unrestricted && !architectures.contains(architecture))
                {
                    return Err(t!("artifact.variant").into_owned());
                }
                targets.insert(architecture.clone());
            }
            if !map.contains_key("all")
                && (unrestricted || architectures.iter().any(|arch| !map.contains_key(arch)))
            {
                return Err(t!("artifact.architecture_missing", field = field).into_owned());
            }
        }
    }
    let select = |architecture: &str| -> toml::Table {
        fields
            .iter()
            .filter_map(|field| {
                let value = table.get(*field)?;
                let selected = match value.as_table() {
                    Some(map) => map.get(architecture).or_else(|| map.get("all"))?,
                    None => value,
                };
                Some(((*field).to_owned(), selected.clone()))
            })
            .collect()
    };
    let has_common_defaults = fields.iter().all(|field| {
        table
            .get(*field)
            .and_then(toml::Value::as_table)
            .is_none_or(|map| map.contains_key("all"))
    });
    let default_arch = if has_common_defaults {
        "all"
    } else {
        architectures.first().map_or("all", String::as_str)
    };
    let defaults = select(default_arch);
    targets.remove(default_arch);
    let variants: toml::Table = targets
        .into_iter()
        .map(|architecture| {
            let values = select(&architecture);
            (architecture, toml::Value::Table(values))
        })
        .collect();
    for field in fields {
        table.remove(field);
    }
    table.extend(defaults);
    if !variants.is_empty() {
        table.insert(variants_field.into(), toml::Value::Table(variants));
    }
    Ok(())
}

fn normalize_package_sources(table: &mut toml::Table) -> Result<(), String> {
    let mut package_sources = toml::Table::new();
    if let Some(packages) = table.get_mut("package").and_then(toml::Value::as_table_mut) {
        for (name, value) in packages {
            let Some(package) = value.as_table_mut() else {
                continue;
            };
            let Some(source) = package.remove("source") else {
                continue;
            };
            let mut archive = toml::Table::new();
            archive.insert("source".into(), source);
            for field in ["sha256", "sourcedir"] {
                if let Some(value) = package.remove(field) {
                    archive.insert(field.into(), value);
                }
            }
            if let Some(variants) = package.remove("source_variants") {
                archive.insert("variants".into(), variants);
            }
            for field in ["files", "folders"] {
                if let Some(mappings) = package.get_mut(field).and_then(toml::Value::as_array_mut) {
                    for value in mappings {
                        if let Some(mapping) = value.as_str() {
                            let qualified = if let Some(shared) = mapping.strip_prefix('@') {
                                shared.to_owned()
                            } else {
                                format!("{name}/{mapping}")
                            };
                            *value = toml::Value::String(qualified);
                        }
                    }
                }
            }
            package_sources.insert(name.clone(), toml::Value::Table(archive));
        }
    }
    let default = table
        .get("sha256")
        .and_then(toml::Value::as_str)
        .filter(|value| value.starts_with("remote:") || *value == "skip")
        .map(str::to_owned);
    if package_sources.is_empty() && !table.contains_key("sources") {
        if let Some(checksum) = default {
            if let Some(variants) = table
                .get_mut("source_variants")
                .and_then(toml::Value::as_table_mut)
            {
                for variant in variants
                    .iter_mut()
                    .filter_map(|(_, value)| value.as_table_mut())
                {
                    variant
                        .entry("sha256")
                        .or_insert_with(|| toml::Value::String(checksum.clone()));
                }
            }
        }
        return Ok(());
    }
    if default.is_some() {
        table.remove("sha256");
    }
    let sources = table
        .entry("sources")
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .ok_or_else(|| t!("artifact.named_sources").into_owned())?;
    for (name, source) in package_sources {
        if sources.insert(name.clone(), source).is_some() {
            return Err(t!("artifact.duplicate_source", name = name).into_owned());
        }
    }
    for (_, value) in sources.iter_mut() {
        let Some(source) = value.as_table_mut() else {
            continue;
        };
        if let Some(default) = &default {
            source
                .entry("sha256")
                .or_insert_with(|| toml::Value::String(default.clone()));
        }
        let inherited = source
            .get("sha256")
            .and_then(toml::Value::as_str)
            .filter(|value| value.starts_with("remote:") || *value == "skip")
            .map(str::to_owned)
            .or_else(|| default.clone());
        if let Some(checksum) = inherited {
            if let Some(variants) = source
                .get_mut("variants")
                .and_then(toml::Value::as_table_mut)
            {
                for variant in variants
                    .iter_mut()
                    .filter_map(|(_, value)| value.as_table_mut())
                {
                    variant
                        .entry("sha256")
                        .or_insert_with(|| toml::Value::String(checksum.clone()));
                }
            }
        }
    }
    Ok(())
}

fn validate_description(field: &str, description: &str) -> Result<(), String> {
    if description
        .lines()
        .next()
        .is_none_or(|line| line.trim().is_empty())
        || description.chars().any(|c| c.is_control() && c != '\n')
    {
        return Err(t!("recipe.description", field = field).into_owned());
    }
    Ok(())
}

fn relative_path(field: &str, value: &str) -> Result<(), String> {
    if value.is_empty()
        || value.chars().any(char::is_control)
        || Path::new(value).components().any(|part| {
            matches!(
                part,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(t!(
            "recipe.relative_path",
            field = field,
            value = format!("{value:?}")
        )
        .into_owned());
    }
    Ok(())
}

fn mapping(field: &str, value: &str) -> Result<(), String> {
    let (source, destination) = value
        .split_once(':')
        .ok_or_else(|| t!("recipe.mapping", field = field).into_owned())?;
    relative_path(field, source)?;
    let destination = destination
        .strip_prefix('/')
        .ok_or_else(|| t!("recipe.absolute_destination", field = field).into_owned())?;
    relative_path(field, destination)?;
    if destination == "DEBIAN" || destination.starts_with("DEBIAN/") || destination.ends_with('/') {
        return Err(t!("recipe.invalid_destination", field = field).into_owned());
    }
    Ok(())
}

fn folder_mapping(field: &str, value: &str, allow_root: bool) -> Result<(), String> {
    mapping(field, value)?;
    let (source, destination) = value.split_once(':').expect("validated mapping");
    let source = Path::new(source);
    if (!allow_root
        && !source
            .components()
            .any(|part| matches!(part, Component::Normal(_))))
        || source.starts_with(".git")
    {
        return Err(t!("recipe.relative_path", field = field, value = value).into_owned());
    }
    let destination = Path::new(destination);
    if destination == Path::new("/") || destination.starts_with("/DEBIAN") {
        return Err(t!("recipe.invalid_destination", field = field).into_owned());
    }
    Ok(())
}

fn single_line(field: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.chars().any(char::is_control) {
        return Err(t!("recipe.single_line", field = field).into_owned());
    }
    Ok(())
}
