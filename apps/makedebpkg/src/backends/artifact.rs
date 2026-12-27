// SPDX-License-Identifier: GPL-3.0-or-later

//! Direct packaging of prebuilt artifacts and dependency-only packages.

use crate::{
    debscript::Recipe,
    packaging::GeneratedPackaging,
    sources::{InputRecord, PreparedGit, PreparedRecipe},
};
use rust_i18n::t;
use std::{
    fs,
    path::{Component, Path},
};

pub(crate) fn filename(source: &str) -> Result<&str, String> {
    let name = source
        .split('?')
        .next()
        .unwrap_or(source)
        .rsplit('/')
        .next()
        .unwrap_or("");
    if source.chars().any(|c| c.is_control() || c.is_whitespace())
        || name.is_empty()
        || name == "."
        || name == ".."
        || name.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(t!("artifact.source").into_owned());
    }
    Ok(name)
}

pub(crate) fn archive(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        ".tar", ".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tgz", ".tbz2", ".txz", ".zip",
        ".7z",
    ]
    .iter()
    .any(|ext| name.ends_with(ext))
}

pub(crate) fn release_source(recipe: &Recipe) -> Option<(&str, crate::releases::ReleaseSelection)> {
    use crate::releases::{ReleaseSelection, github_repository, latest_repository};
    use crate::sources::GitReference;

    if !matches!(recipe.kind.as_deref(), Some("deb" | "appimage" | "binary")) {
        return None;
    }
    let selection = if recipe.git_source() {
        match recipe.git_reference().ok()? {
            GitReference::LatestTag => ReleaseSelection::LatestTag,
            GitReference::Release(value) if value == "latest" => ReleaseSelection::Stable,
            GitReference::Head if latest_repository(&recipe.source).is_some() => {
                ReleaseSelection::Stable
            }
            _ => return None,
        }
    } else if recipe.from.is_none()
        && recipe.tag.is_none()
        && matches!(recipe.release.as_deref(), None | Some("latest"))
    {
        ReleaseSelection::Stable
    } else {
        return None;
    };
    let repository = match selection {
        ReleaseSelection::Stable => latest_repository(&recipe.source).or_else(|| {
            (recipe.git_source() || recipe.release.is_some())
                .then(|| github_repository(&recipe.source))
                .flatten()
        }),
        ReleaseSelection::LatestTag => github_repository(&recipe.source),
    }?;
    Some((repository, selection))
}

fn validate_location(source: &str, checksum: Option<&str>, latest: bool) -> Result<(), String> {
    if checksum == Some("skip") && !source.starts_with("https://") {
        return Err(t!("recipe.sha_skip").into_owned());
    }
    if source.starts_with("https://") {
        if !latest && checksum.is_none() {
            return Err(t!("artifact.checksum").into_owned());
        }
    } else if source.contains("://")
        || Path::new(source)
            .components()
            .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
    {
        return Err(t!("artifact.source").into_owned());
    }
    Ok(())
}

fn validate_templates(
    recipe: &Recipe,
    source: &str,
    checksum: Option<&str>,
    sourcedir: Option<&str>,
) -> Result<(), String> {
    let version = match recipe.pkgver.as_deref() {
        Some("latest") => "1",
        Some(version) => version,
        None => "",
    };
    if source.starts_with("https://") {
        crate::artifact_metadata::version_template(source, version)?;
        if recipe.pkgver.as_deref() == Some("latest")
            && !checksum.is_some_and(|value| value.starts_with("remote:") || value == "skip")
        {
            return Err(t!("artifact.latest_checksum").into_owned());
        }
    }
    if let Some(directory) = sourcedir {
        crate::artifact_metadata::version_template(directory, version)?;
    }
    if let Some(value) = checksum {
        crate::artifact_metadata::remote_url(source, value, version)?;
    }
    Ok(())
}

fn validate_named_archive(
    recipe: &Recipe,
    source: &str,
    checksum: Option<&str>,
    sourcedir: Option<&str>,
) -> Result<(), String> {
    validate_location(source, checksum, false)?;
    validate_templates(recipe, source, checksum, sourcedir)?;
    if !archive(filename(source)?) {
        return Err(t!("artifact.named_sources").into_owned());
    }
    if checksum.is_some_and(|digest| {
        digest != "skip"
            && !digest.starts_with("remote:")
            && (digest.len() != 64 || !digest.bytes().all(|c| c.is_ascii_hexdigit()))
    }) {
        return Err(t!("recipe.sha_value").into_owned());
    }
    if sourcedir.is_some_and(|directory| {
        directory.is_empty()
            || directory.chars().any(char::is_control)
            || Path::new(directory)
                .components()
                .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
    }) {
        return Err(t!("artifact.sourcedir").into_owned());
    }
    Ok(())
}

fn validate_named_sources(recipe: &Recipe) -> Result<(), String> {
    for (name, source) in &recipe.sources {
        if !crate::config::valid_optional_group(name) && !crate::dependencies::package_name(name) {
            return Err(t!("artifact.source_name", name = name).into_owned());
        }
        validate_named_archive(
            recipe,
            &source.source,
            source.sha256.as_deref(),
            source.sourcedir.as_deref(),
        )?;
        for (architecture, variant) in &source.variants {
            if matches!(architecture.as_str(), "any" | "all")
                || !crate::config::valid_target(architecture)
                || (!recipe.arch.is_empty()
                    && !recipe
                        .arch
                        .iter()
                        .any(|arch| arch == "any" || arch == architecture))
            {
                return Err(t!("artifact.variant").into_owned());
            }
            validate_named_archive(
                recipe,
                &variant.source,
                variant.sha256.as_deref(),
                variant.sourcedir.as_deref().or(source.sourcedir.as_deref()),
            )?;
        }
    }
    let mut mappings = recipe
        .files
        .iter()
        .chain(&recipe.folders)
        .chain(
            recipe
                .package
                .values()
                .flat_map(|package| package.files.iter().chain(&package.folders)),
        )
        .peekable();
    if mappings.peek().is_none() {
        return Err(t!("artifact.mapping").into_owned());
    }
    for mapping in mappings {
        let origin = mapping
            .split_once(':')
            .map(|(origin, _)| origin)
            .unwrap_or("");
        let name = origin.split('/').next().unwrap_or("");
        if !recipe.sources.contains_key(name) {
            return Err(t!("artifact.named_mapping", mapping = mapping).into_owned());
        }
    }
    Ok(())
}

pub(crate) fn validate(recipe: &Recipe) -> Result<(), String> {
    let kind = recipe.kind.as_deref().unwrap();
    let latest = release_source(recipe).is_some() || recipe.apt_artifact();
    if recipe.apt_artifact() {
        crate::apt_artifact::validate(recipe)?;
    }
    if latest
        && ((!recipe.apt_artifact() && !recipe.source_variants.is_empty())
            || (kind == "deb" && recipe.fixed_pkgver().is_none() && recipe.epoch.is_some()))
    {
        return Err(t!("artifact.latest_fields").into_owned());
    }
    if kind == "deb"
        && recipe.pkgver.as_deref() == Some("latest")
        && recipe.sha256.as_deref() == Some("skip")
        && !latest
        && recipe.epoch.is_some()
    {
        return Err(t!("artifact.latest_fields").into_owned());
    }
    if !latest && (!matches!(recipe.from.as_deref(), None | Some("url")) || recipe.pkgver.is_none())
    {
        return Err(t!("artifact.metadata").into_owned());
    }
    if let Some(name) = &recipe.filename {
        if name.is_empty()
            || name
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\'))
        {
            return Err(t!("artifact.filename").into_owned());
        }
    }
    if !recipe.patches.is_empty()
        || recipe
            .package
            .values()
            .any(|p| p.sourcedir.is_some() || !p.install_files.is_empty())
    {
        return Err(t!("artifact.fields").into_owned());
    }
    if recipe.sourcedir.is_some() && kind != "binary" {
        return Err(t!("artifact.sourcedir").into_owned());
    }
    if kind == "meta" {
        if recipe.source != "meta"
            || !recipe.arch.iter().all(|arch| arch == "all")
            || !recipe.files.is_empty()
            || !recipe.folders.is_empty()
            || recipe
                .package
                .values()
                .any(|p| !p.files.is_empty() || !p.folders.is_empty())
        {
            return Err(t!("artifact.meta").into_owned());
        }
        return Ok(());
    }
    if !recipe.sources.is_empty() {
        return validate_named_sources(recipe);
    }
    let name = filename(&recipe.source)?;
    if recipe.sourcedir.is_some() && !latest && !archive(name) {
        return Err(t!("artifact.sourcedir").into_owned());
    }
    validate_location(&recipe.source, recipe.sha256.as_deref(), latest)?;
    if !latest {
        validate_templates(
            recipe,
            &recipe.source,
            recipe.sha256.as_deref(),
            recipe.sourcedir.as_deref(),
        )?;
        if recipe.pkgver.as_deref() == Some("latest") && !recipe.source.starts_with("https://") {
            return Err(t!("artifact.latest_checksum").into_owned());
        }
    }
    if matches!(kind, "deb" | "appimage") && recipe.binary_names().len() != 1 {
        return Err(t!("backend.single").into_owned());
    }
    if !latest
        && !(recipe.source.starts_with("https://") && recipe.sha256.as_deref() == Some("skip"))
        && (kind == "deb" && !name.to_ascii_lowercase().ends_with(".deb")
            || kind == "appimage" && !name.to_ascii_lowercase().ends_with(".appimage"))
    {
        return Err(t!("artifact.source").into_owned());
    }
    if kind == "deb"
        && (!recipe.files.is_empty()
            || !recipe.folders.is_empty()
            || !recipe.local_files.is_empty()
            || !recipe.backup.is_empty()
            || recipe.scripts.entries().iter().any(|(_, v)| v.is_some())
            || !recipe.package.is_empty()
            || recipe.coinstallable.is_some()
            || recipe.systemd.is_some())
    {
        return Err(t!("artifact.deb_fields").into_owned());
    }
    if kind == "appimage" && recipe.arch.iter().any(|arch| arch == "all") {
        return Err(t!("artifact.metadata").into_owned());
    }
    if kind == "binary"
        && (archive(name) || recipe.binary_names().len() > 1)
        && recipe.files.is_empty()
        && recipe.folders.is_empty()
        && recipe
            .package
            .values()
            .all(|p| p.files.is_empty() && p.folders.is_empty())
    {
        return Err(t!("artifact.mapping").into_owned());
    }
    Ok(())
}

pub(crate) fn prepare(
    recipe: &Recipe,
    suite: &str,
    destination: &Path,
    inputs: &[InputRecord],
) -> Result<GeneratedPackaging, String> {
    let directory = destination.join("source");
    fs::create_dir(&directory).map_err(|e| e.to_string())?;
    let prepared = PreparedRecipe {
        root: destination.to_path_buf(),
        recipe: recipe.clone(),
        source: PreparedGit {
            directory,
            commit: String::new(),
            reference: String::new(),
            refreshed: false,
        },
        inputs: inputs.to_vec(),
    };
    crate::packaging::generate(&prepared, suite)
}

/// Acquire a pinned input without extracting any untrusted archive as root.
pub(crate) fn acquire(
    root: &Path,
    directory: &str,
    recipe: &Recipe,
    inputs: &[InputRecord],
    dest: &Path,
    policy: &crate::cache::CachePolicy,
) -> Result<(), String> {
    let bundle = root.join(directory.trim_start_matches('/'));
    if recipe.sources.is_empty() {
        acquire_source(
            root,
            &bundle,
            &recipe.source,
            recipe.sha256.as_deref(),
            inputs,
            dest,
            policy,
        )
    } else {
        fs::create_dir(dest).map_err(|error| error.to_string())?;
        for (name, source) in &recipe.sources {
            acquire_source(
                root,
                &bundle,
                &source.source,
                source.sha256.as_deref(),
                inputs,
                &dest.join(name),
                policy,
            )?;
        }
        Ok(())
    }
}

fn acquire_source(
    root: &Path,
    bundle: &Path,
    source: &str,
    checksum: Option<&str>,
    inputs: &[InputRecord],
    dest: &Path,
    policy: &crate::cache::CachePolicy,
) -> Result<(), String> {
    if source.starts_with("https://") {
        acquire_remote(
            &root.join("sources-cache"),
            source,
            checksum.expect("validated checksum"),
            dest,
            policy,
            |temporary| {
                let target = format!(
                    "/{}",
                    temporary
                        .strip_prefix(root)
                        .map_err(|error| error.to_string())?
                        .display()
                );
                crate::sources_debian::download(root, source, &target)
            },
        )?;
    } else {
        let input = inputs
            .iter()
            .find(|input| input.field == "source" && input.declared == source)
            .ok_or_else(|| t!("packaging.input").into_owned())?;
        fs::copy(bundle.join(&input.snapshot), dest).map_err(|e| e.to_string())?;
        crate::sources::verify_file_sha256(dest, &input.sha256)?;
        if let Some(expected) = checksum {
            crate::sources::verify_file_sha256(dest, expected)?;
        }
    }
    Ok(())
}

/// A mutable URL has a TTL and a recorded digest; a pinned artifact remains
/// content-addressed and can be reused indefinitely after verification.
fn acquire_remote(
    cache_root: &Path,
    source: &str,
    checksum: &str,
    dest: &Path,
    policy: &crate::cache::CachePolicy,
    download: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let mutable = checksum == "skip";
    let expected = checksum.to_ascii_lowercase();
    let key = if mutable {
        format!("artifact-url-{:x}", Sha256::digest(source.as_bytes()))
    } else {
        format!("artifact-{expected}")
    };
    let cache = cache_root.join(key);
    fs::create_dir_all(&cache).map_err(|error| error.to_string())?;
    let cached = cache.join("source");
    let verified = if mutable {
        crate::cache::mutable_source_digest(&cache, policy)?
    } else if !policy.force_refresh
        && crate::sources::verify_file_sha256(&cached, &expected).is_ok()
    {
        Some(expected.clone())
    } else {
        None
    };
    let sha256 = if let Some(sha256) = verified {
        sha256
    } else {
        let temporary =
            tempfile::NamedTempFile::new_in(&cache).map_err(|error| error.to_string())?;
        download(temporary.path())?;
        let sha256 = if mutable {
            crate::output::digest(temporary.path())?
        } else {
            crate::sources::verify_file_sha256(temporary.path(), &expected)?;
            expected
        };
        temporary
            .persist(&cached)
            .map_err(|error| error.to_string())?;
        if mutable {
            crate::cache::record_source_digest(&cache, &sha256)?;
        }
        sha256
    };
    fs::copy(&cached, dest).map_err(|error| error.to_string())?;
    crate::sources::verify_file_sha256(dest, &sha256)
}

/// A floating release is versioned by the actual Debian package metadata.
pub(crate) fn resolve_deb_version(
    root: &Path,
    path: &Path,
    recipe: &Recipe,
    architecture: &str,
) -> Result<String, String> {
    let target_path =
        Path::new("/").join(path.strip_prefix(root).map_err(|error| error.to_string())?);
    let output = crate::process::output(
        crate::engine::target(root, "/usr/bin/dpkg-deb")
            .arg("--field")
            .arg(target_path)
            .args(["Package", "Version", "Architecture"])
            .stdout(std::process::Stdio::piped()),
    )?;
    if !output.status.success() {
        return Err(t!("artifact.deb_metadata").into_owned());
    }
    let text = std::str::from_utf8(&output.stdout).map_err(|error| error.to_string())?;
    deb_version(text, recipe, architecture)
}

fn deb_version(text: &str, recipe: &Recipe, architecture: &str) -> Result<String, String> {
    let fields = crate::sources_debian::fields(text)?;
    let expected_architecture = if recipe.arch.iter().any(|arch| arch == "all") {
        "all"
    } else {
        architecture
    };
    let version = fields
        .get("Version")
        .filter(|version| crate::dependencies::valid_version(version));
    if fields.get("Package") != recipe.binary_names().first()
        || fields.get("Architecture").map(String::as_str) != Some(expected_architecture)
        || version.is_none()
    {
        return Err(t!("artifact.deb_metadata").into_owned());
    }
    Ok(version.expect("checked version").clone())
}

pub(crate) fn rules(recipe: &Recipe, backend: &str, timestamp: u64) -> String {
    use crate::packaging::make_quote;
    let mut rules = format!(
        "#!/usr/bin/make -f\nexport SOURCE_DATE_EPOCH = {timestamp}\n%:\n\tdh $@\noverride_dh_auto_configure:\noverride_dh_auto_clean:\noverride_dh_auto_build:\noverride_dh_auto_test:\noverride_dh_auto_install:\n"
    );
    if matches!(backend, "binary" | "appimage") {
        for name in recipe.binary_names() {
            rules.push_str(&format!(
                "\tinstall -d -- {}\n\tcp -a --no-preserve=ownership -- {} {}/\n",
                make_quote(&format!("debian/{name}")),
                make_quote(&format!(".makedebpkg-stage/{name}/.")),
                make_quote(&format!("debian/{name}")),
            ));
        }
        rules.push_str("\noverride_dh_strip:\noverride_dh_dwz:\n");
    }
    rules
}

pub(crate) fn execute(
    root: &Path,
    uid: &str,
    directory: &str,
    recipe: &Recipe,
    packaging: &GeneratedPackaging,
    architecture: &str,
) -> Result<(), String> {
    crate::target_worker::execute(
        root,
        uid,
        directory,
        crate::target_worker::Task::Artifact {
            recipe: Box::new(recipe.clone()),
            packaging: packaging.clone(),
            architecture: architecture.into(),
        },
    )
}

pub(crate) fn stage(
    source: &Path,
    recipe: &Recipe,
    packaging: &GeneratedPackaging,
    architecture: &str,
) -> Result<(), String> {
    match recipe.kind.as_deref() {
        Some("binary" | "appimage") => super::artifact_stage::stage(source, recipe, architecture),
        Some("deb") => super::repack::repack(source, recipe, packaging, architecture),
        _ => Err(t!("artifact.fields").into_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn recipe(text: &str) -> Recipe {
        Recipe::parse(Path::new("probe.debscript"), text).unwrap()
    }

    fn run(command: &mut Command) {
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn direct_types_and_target_sources() {
        let recipe = recipe(&format!(
            "pkgname='probe'\ntype='binary'\npkgver='1.0'\narch=['amd64','arm64']\nsource='https://example.invalid/probe-x64'\nsha256='{}'\n[source_variants.arm64]\nsource='https://example.invalid/probe-arm64'\nsha256='{}'\n",
            "a".repeat(64),
            "b".repeat(64)
        ));
        let arm = recipe.for_target("trixie", "arm64").unwrap();
        assert_eq!(arm.source, "https://example.invalid/probe-arm64");
        assert_eq!(arm.sha256, Some("b".repeat(64)));
        assert!(arm.source_variants.is_empty());
        assert_eq!(
            recipe.for_target("trixie", "amd64").unwrap().source,
            recipe.source
        );
        assert_eq!(recipe.primary_packages(), &["probe".to_owned()]);
        assert_eq!(recipe.generated_version("1.0"), "1.0-makedebpkg1");
        for invalid in [
            "pkgname='probe'\ntype='binary'\npkgver='1'\nsource='http://example.invalid/probe'",
            "pkgname='probe'\ntype='binary'\npkgver='1'\nsource='https://example.invalid/probe'",
            "pkgname='probe'\ntype='binary'\npkgver='1'\nsource='file.zip'",
            "pkgname='probe'\ntype='appimage'\npkgver='1'\narch=['all']\nsource='file.AppImage'",
            "pkgname='probe'\ntype='meta'\npkgver='1'\nsource='file'",
        ] {
            assert!(
                Recipe::parse(Path::new("probe.debscript"), invalid).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn direct_https_artifacts_accept_explicit_skip() {
        for (kind, url) in [
            ("deb", "https://example.invalid/installer/latest?format=deb"),
            ("binary", "https://example.invalid/tool"),
            ("appimage", "https://example.invalid/download/latest"),
        ] {
            let text = format!(
                "pkgname='probe'\ntype='{kind}'\npkgver='1'\nsource='{url}'\nsha256='skip'"
            );
            assert!(
                Recipe::parse(Path::new("probe.debscript"), &text).is_ok(),
                "{text}"
            );
            assert!(
                Recipe::parse(
                    Path::new("probe.debscript"),
                    &text.replace(url, "local.deb")
                )
                .is_err()
            );
            assert!(
                Recipe::parse(
                    Path::new("probe.debscript"),
                    &text.replace("https://", "http://")
                )
                .is_err()
            );
            let latest = text.replace("pkgver='1'", "pkgver='latest'");
            assert_eq!(
                Recipe::parse(Path::new("probe.debscript"), &latest).is_ok(),
                kind == "deb"
            );
            assert!(
                Recipe::parse(
                    Path::new("probe.debscript"),
                    &format!("{latest}\nrepology=['project: probe']")
                )
                .is_ok()
            );
        }
        let named = "pkgname='probe'\ntype='binary'\npkgver='1'\nsha256='skip'\nfiles=['tool/bin/probe:/usr/bin/probe']\n[sources.tool]\nsource='https://example.invalid/tool.tar.xz'";
        let named = recipe(named);
        assert_eq!(named.sources["tool"].sha256.as_deref(), Some("skip"));
    }

    #[test]
    fn mutable_remote_artifacts_cache_verified_bytes_and_refresh_safely() {
        let root = tempfile::tempdir().unwrap();
        let url = "https://example.invalid/download/latest?format=deb";
        let cache_root = root.path().join("cache");
        let output = root.path().join("output");
        let policy = crate::cache::CachePolicy::default();
        let fetch =
            |path: &Path| fs::write(path, b"first package").map_err(|error| error.to_string());
        acquire_remote(&cache_root, url, "skip", &output, &policy, fetch).unwrap();
        let cache = fs::read_dir(&cache_root)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let hash = fs::read_to_string(cache.join("source.sha256")).unwrap();
        crate::sources::verify_file_sha256(&output, &hash).unwrap();
        acquire_remote(&cache_root, url, "skip", &output, &policy, |_| {
            panic!("fresh verified cache must be reused")
        })
        .unwrap();
        let refresh = crate::cache::CachePolicy {
            force_refresh: true,
            ..policy.clone()
        };
        assert!(
            acquire_remote(&cache_root, url, "skip", &output, &refresh, |_| Err(
                "download failed".into()
            ))
            .is_err()
        );
        acquire_remote(&cache_root, url, "skip", &output, &policy, |_| {
            panic!("failed refresh preserves cache")
        })
        .unwrap();
        fs::write(cache.join("source"), b"corrupt").unwrap();
        acquire_remote(&cache_root, url, "skip", &output, &policy, fetch).unwrap();
        let expired = crate::cache::CachePolicy {
            ttl: std::time::Duration::ZERO,
            ..policy.clone()
        };
        acquire_remote(&cache_root, url, "skip", &output, &expired, |path| {
            fs::write(path, b"second package").map_err(|error| error.to_string())
        })
        .unwrap();
        assert_eq!(fs::read(&output).unwrap(), b"second package");
        assert_ne!(
            fs::read_to_string(cache.join("source.sha256")).unwrap(),
            hash
        );
        acquire_remote(&cache_root, url, "skip", &output, &refresh, fetch).unwrap();
        assert_eq!(fs::read(&output).unwrap(), b"first package");
    }

    #[test]
    fn architecture_source_fields_select_shared_and_specific_values() {
        let content = r#"
pkgname = "probe"
type = "binary"
pkgver = "1"
arch = ["amd64", "arm64", "i386"]
files = ["tool:/usr/bin/probe"]
source.all = "https://example.invalid/shared.tar.xz"
source.amd64 = "https://example.invalid/amd64.tar.xz"
sha256.all = "remote:${source}.sha256"
sha256.amd64 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
sourcedir.all = "auto"
sourcedir.amd64 = "payload"
"#;
        let parsed = recipe(content);
        let amd64 = parsed.for_target("trixie", "amd64").unwrap();
        assert_eq!(amd64.source, "https://example.invalid/amd64.tar.xz");
        assert_eq!(amd64.sha256, Some("a".repeat(64)));
        assert_eq!(amd64.sourcedir.as_deref(), Some("payload"));
        for architecture in ["arm64", "i386"] {
            let shared = parsed.for_target("trixie", architecture).unwrap();
            assert_eq!(shared.source, "https://example.invalid/shared.tar.xz");
            assert_eq!(shared.sha256.as_deref(), Some("remote:${source}.sha256"));
            assert_eq!(shared.sourcedir.as_deref(), Some("auto"));
        }
        let incomplete = content.replace("source.all =", "source.arm64 =");
        assert!(Recipe::parse(Path::new("probe.debscript"), &incomplete).is_err());
    }

    #[test]
    fn latest_deb_uses_the_package_version_instead_of_the_release_tag() {
        let recipe = recipe(
            "pkgname='heroic-games-launcher'\npackages=['heroic']\ntype='deb'\nsource='https://github.com/owner/project/releases/latest'\narch=['amd64','arm64']",
        );
        assert!(recipe.pkgver.is_none());
        assert_eq!(
            deb_version(
                "Package: heroic\nVersion: 2:2.22.4-3\nArchitecture: amd64\n",
                &recipe,
                "amd64"
            )
            .unwrap(),
            "2:2.22.4-3"
        );
        assert!(
            deb_version(
                "Package: other\nVersion: 1\nArchitecture: amd64\n",
                &recipe,
                "amd64"
            )
            .is_err()
        );
        assert!(
            deb_version(
                "Package: heroic\nVersion: 1\nArchitecture: arm64\n",
                &recipe,
                "amd64"
            )
            .is_err()
        );
        assert!(Recipe::parse(Path::new("probe.debscript"), "pkgname='probe'\ntype='deb'\npkgver='1'\nsource='https://github.com/owner/project/releases/latest'").is_ok());
    }

    #[test]
    fn latest_tag_artifacts_require_a_github_repository_and_exclusive_selector() {
        for kind in ["binary", "appimage", "deb"] {
            let text = format!(
                "pkgname='probe'\ntype='{kind}'\nsource='https://github.com/owner/project.git'\nfrom='git'\ntag='latest'\nfilename='probe-*'\nsha256='skip'"
            );
            assert_eq!(
                release_source(&recipe(&text)),
                Some((
                    "owner/project",
                    crate::releases::ReleaseSelection::LatestTag
                ))
            );
            for invalid in [
                format!("{text}\nrelease='latest'"),
                format!("{text}\nbranch='main'"),
                text.replace("tag='latest'", "tag='v1'"),
                text.replace("github.com", "example.invalid"),
                text.replace("from='git'\n", ""),
            ] {
                assert!(
                    Recipe::parse(Path::new("probe.debscript"), &invalid).is_err(),
                    "{invalid}"
                );
            }
        }
    }

    #[test]
    fn explicit_git_deb_selectors_keep_stable_and_prerelease_channels_distinct() {
        for (selector, selection) in [
            ("git:release", crate::releases::ReleaseSelection::Stable),
            ("git:tag", crate::releases::ReleaseSelection::LatestTag),
        ] {
            let recipe = recipe(&format!(
                "pkgname='probe'\ntype='deb'\nsource='https://github.com/owner/project.git'\nfrom='{selector}'\npkgver='latest'"
            ));
            assert_eq!(release_source(&recipe), Some(("owner/project", selection)));
            assert!(!recipe.version_from_download());
        }
    }

    #[test]
    fn latest_artifacts_share_git_release_selector() {
        for kind in ["binary", "appimage", "deb"] {
            let text = format!(
                "pkgname='probe'\ntype='{kind}'\nsource='https://github.com/owner/project.git'\nfrom='git'\nrelease='latest'\nfilename='probe-*'\nsha256='skip'"
            );
            let recipe = recipe(&text);
            assert_eq!(
                release_source(&recipe),
                Some(("owner/project", crate::releases::ReleaseSelection::Stable))
            );
            assert!(recipe.pkgver.is_none());
            assert!(
                Recipe::parse(
                    Path::new("probe.debscript"),
                    &format!("{text}\nbranch='main'")
                )
                .is_err()
            );
            assert!(
                Recipe::parse(
                    Path::new("probe.debscript"),
                    &text.replace("release='latest'", "release='v1'")
                )
                .is_err()
            );
            assert!(
                Recipe::parse(
                    Path::new("probe.debscript"),
                    &text.replace("filename='probe-*'", "filename='../probe'")
                )
                .is_err()
            );
        }
    }

    #[test]
    fn named_archive_declarations_reject_ambiguous_and_unverified_sources() {
        let content = "pkgname='probe'\ntype='binary'\npkgver='1'\narch=['amd64','i386']\nfiles=['tool/bin/probe:/usr/bin/probe']\n[sources.tool]\nsource='https://example.invalid/tool.tar.xz'\nsha256='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'\n[sources.tool.variants.i386]\nsource='https://example.invalid/tool-i386.tar.xz'\nsha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb'";
        let recipe = recipe(content);
        assert_eq!(
            recipe.for_target("trixie", "i386").unwrap().sources["tool"].source,
            "https://example.invalid/tool-i386.tar.xz"
        );
        for invalid in [
            content.replace("tool/bin/probe:", "unknown/bin/probe:"),
            content.replace(
                "[sources.tool.variants.i386]",
                "[sources.tool.variants.arm64]",
            ),
            content.replace("type='binary'", "type='deb'"),
            content.replace("pkgver='1'", "pkgver='1'\nsource='tool.tar.xz'"),
            content
                .replace("https://example.invalid/tool.tar.xz", "tool.tar.xz")
                .replace(
                    "sha256='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'",
                    "sha256='skip'",
                ),
            content.replace(
                "sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb'",
                "",
            ),
        ] {
            assert!(
                Recipe::parse(Path::new("probe.debscript"), &invalid).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    #[ignore = "requires bsdtar and make; uses only local fixture archives"]
    fn named_archives_use_verified_inputs_and_target_specific_roots() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let recipe_dir = root.join("recipe");
        fs::create_dir(&recipe_dir).unwrap();
        for (archive, path, contents) in [
            ("tool-amd64.tar", "tool-1/bin/tool", "amd64 tool"),
            (
                "tool-i386.tar",
                "tool-1-i386/component/bin/tool",
                "i386 tool",
            ),
            ("data.tar", "data-1/docs/message", "common data"),
        ] {
            let tree = root.join(format!("tree-{archive}"));
            let file = tree.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, contents).unwrap();
            run(Command::new("bsdtar")
                .args(["-cf"])
                .arg(recipe_dir.join(archive))
                .arg("-C")
                .arg(&tree)
                .arg(path.split('/').next().unwrap()));
        }
        let digest = |file: &str| crate::output::digest(&recipe_dir.join(file)).unwrap();
        let content = format!(
            r#"
pkgname = "probe"
type = "binary"
pkgver = "1"
arch = ["amd64", "i386"]
packages = ["probe", "probe-data"]
dh_libdir = ["debian/probe/usr/lib/private dir", "debian/probe/usr/lib/other"]
[sources.tool]
source = "tool-amd64.tar"
sha256 = "{}"
[sources.tool.variants.i386]
source = "tool-i386.tar"
sha256 = "{}"
sourcedir = "tool-1-i386/component"
[sources.data]
source = "data.tar"
sha256 = "{}"
[package.probe]
files = ["tool/bin/tool:/usr/bin/probe"]
[package.probe-data]
arch = ["all"]
folders = ["data/docs:/usr/share/probe"]
"#,
            digest("tool-amd64.tar"),
            digest("tool-i386.tar"),
            digest("data.tar")
        );
        let path = recipe_dir.join("probe.debscript");
        fs::write(&path, &content).unwrap();
        let parsed = Recipe::load(&path).unwrap();
        for (architecture, payload) in [("amd64", "amd64 tool"), ("i386", "i386 tool")] {
            let resolved = parsed.for_target("trixie", architecture).unwrap();
            assert!(
                resolved
                    .sources
                    .values()
                    .all(|source| source.variants.is_empty())
            );
            let bundle = root.join(architecture);
            fs::create_dir(&bundle).unwrap();
            let inputs = crate::sources::snapshot_recipe(&path, &resolved, &bundle).unwrap();
            assert_eq!(inputs.len(), 2);
            let packaging = prepare(&resolved, "trixie", &bundle, &inputs).unwrap();
            let changelog = fs::read_to_string(packaging.directory.join("changelog")).unwrap();
            assert!(!changelog.contains("tool-amd64.tar"));
            assert!(!changelog.contains("tool-i386.tar"));
            let common_copyright =
                fs::read_to_string(packaging.directory.join("probe-data.copyright")).unwrap();
            assert!(common_copyright.starts_with("Source: data.tar\n"));
            assert!(!common_copyright.contains("tool-"));
            let native_copyright =
                fs::read_to_string(packaging.directory.join("probe.copyright")).unwrap();
            assert!(native_copyright.starts_with(&format!("Source: tool-{architecture}.tar\n")));
            acquire(
                root,
                architecture,
                &resolved,
                &inputs,
                &packaging.directory.join("artifact.input"),
                &crate::cache::CachePolicy::default(),
            )
            .unwrap();
            let source = bundle.join("source");
            super::super::artifact_stage::stage(&source, &resolved, architecture).unwrap();
            run(Command::new("make").current_dir(&source).args([
                "-f",
                "debian/rules",
                "override_dh_auto_install",
            ]));
            assert_eq!(
                fs::read_to_string(packaging.directory.join("probe/usr/bin/probe")).unwrap(),
                payload
            );
            assert_eq!(
                fs::read_to_string(
                    packaging
                        .directory
                        .join("probe-data/usr/share/probe/message")
                )
                .unwrap(),
                "common data"
            );
            // Exercise the generated Makefile with a stand-in for debhelper.
            let bin = bundle.join("bin");
            fs::create_dir(&bin).unwrap();
            let hook = bin.join("dh_shlibdeps");
            fs::write(&hook, "#!/bin/sh\nprintf '%s\\n' \"$@\" > shlibdeps-args\n").unwrap();
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
            let mut paths = vec![bin];
            paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
            run(Command::new("make")
                .current_dir(&source)
                .env("PATH", std::env::join_paths(paths).unwrap())
                .args(["-f", "debian/rules", "override_dh_shlibdeps"]));
            let args = fs::read_to_string(source.join("shlibdeps-args")).unwrap();
            assert_eq!(
                args.lines().collect::<Vec<_>>(),
                vec![
                    "--".to_owned(),
                    format!("-l{}/debian/probe/usr/lib/private dir", source.display()),
                    format!("-l{}/debian/probe/usr/lib/other", source.display()),
                ]
            );
        }
        fs::write(recipe_dir.join("tool-i386.tar"), "tampered").unwrap();
        assert!(Recipe::load(&path).is_err());
        for invalid in [
            content.replace("tool/bin/tool:", "unknown/bin/tool:"),
            content.replace(
                "[sources.tool.variants.i386]",
                "[sources.tool.variants.arm64]",
            ),
            content.replace("type = \"binary\"", "type = \"deb\""),
            content.replace("private dir", "../private dir"),
            content
                .replace(
                    "source = \"tool-amd64.tar\"",
                    "source = \"https://example.invalid/tool.tar\"",
                )
                .replace(&format!("sha256 = \"{}\"\n", digest("tool-amd64.tar")), ""),
        ] {
            assert!(Recipe::parse(&path, &invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn split_binary_artifact_can_include_architecture_independent_data() {
        let temp = tempfile::tempdir().unwrap();
        let content = "pkgname='probe'\ntype='binary'\npkgver='1.2'\nsource='probe-bin'\narch=['amd64','i386']\npackages=['probe','probe-data']\ndh_libdir=['debian/probe/usr/lib']\n[package.probe]\nfiles=['probe-bin:/usr/bin/probe']\n[package.probe-data]\narch=['all']\nfiles=['probe-bin:/usr/share/probe/data']";
        let recipe = recipe(content);
        let packaging = prepare(&recipe, "trixie", temp.path(), &[]).unwrap();
        let control = fs::read_to_string(packaging.directory.join("control")).unwrap();
        assert_eq!(packaging.architecture, "any");
        assert_eq!(packaging.binary_architectures["probe"], "any");
        assert_eq!(packaging.binary_architectures["probe-data"], "all");
        assert!(control.contains(
            "Package: probe\nArchitecture: any\nDepends: ${misc:Depends}, ${shlibs:Depends}"
        ));
        assert!(
            control.contains("Package: probe-data\nArchitecture: all\nDepends: ${misc:Depends}\n")
        );
        let rules = fs::read_to_string(packaging.directory.join("rules")).unwrap();
        assert!(rules.contains("dh_shlibdeps -- -l\"$$(pwd)\"/'debian/probe/usr/lib'"));
        let candidate = crate::metadata::candidate(Path::new("probe.debscript"), &recipe);
        assert_eq!(candidate.split('|').nth(11), Some("probe;probe-data~all"));

        for invalid in [
            content.replace("arch=['all']", "arch=['amd64']"),
            content.replace("arch=['all']", "arch=['all','i386']"),
            content.replace("arch=['all']", "arch=['all']\ncoinstallable=true"),
        ] {
            assert!(Recipe::parse(Path::new("probe.debscript"), &invalid).is_err());
        }
    }

    #[test]
    fn raw_binary_and_meta_generate_native_packaging() {
        let temp = tempfile::tempdir().unwrap();
        let binary = temp.path().join("binary");
        fs::create_dir(&binary).unwrap();
        let raw = recipe(
            "pkgname='probe'\ntype='binary'\npkgver='1.2'\nsource='probe-bin'\narch=['all']\nfiles=['probe-bin:/usr/bin/probe']",
        );
        let pkg = prepare(&raw, "trixie", &binary, &[]).unwrap();
        fs::write(
            pkg.directory.join("artifact.input"),
            "#!/bin/sh\necho probe\n",
        )
        .unwrap();
        super::super::artifact_stage::stage(&binary.join("source"), &raw, "amd64").unwrap();
        run(Command::new("make")
            .current_dir(binary.join("source"))
            .args(["-f", "debian/rules", "override_dh_auto_install"]));
        let installed = pkg.directory.join("probe/usr/bin/probe");
        assert_eq!(
            fs::read_to_string(&installed).unwrap(),
            "#!/bin/sh\necho probe\n"
        );
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(installed).unwrap().permissions().mode() & 0o777,
            0o755
        );

        let meta = temp.path().join("meta");
        fs::create_dir(&meta).unwrap();
        let recipe = recipe(
            "pkgname='probe-meta'\ntype='meta'\npkgver='1'\ndepends=['probe','other | fallback']",
        );
        let pkg = prepare(&recipe, "trixie", &meta, &[]).unwrap();
        assert_eq!(pkg.architecture, "all");
        assert_eq!(pkg.version, "1-makedebpkg1");
        let control = fs::read_to_string(pkg.directory.join("control")).unwrap();
        assert!(control.contains("Depends: ${misc:Depends}, probe, other | fallback"));
        let rules = fs::read_to_string(pkg.directory.join("rules")).unwrap();
        assert!(!rules.contains("\tdh_auto_build"));
    }

    #[test]
    fn sourcedir_is_available_for_binary_archives() {
        let latest = "pkgname='probe'\ntype='binary'\nsource='https://github.com/owner/project.git'\nfrom='git'\nrelease='latest'\nsourcedir='auto'\nfiles=['bin/probe:/usr/bin/probe']";
        assert_eq!(recipe(latest).sourcedir.as_deref(), Some("auto"));
        let invalid = [
            "pkgname='probe'\ntype='binary'\npkgver='1'\nsource='probe-bin'\nsourcedir='auto'",
            "pkgname='probe'\ntype='binary'\npkgver='1'\nsource='probe.zip'\nsourcedir='../outside'\nfiles=['bin/probe:/usr/bin/probe']",
            "pkgname='probe'\ntype='appimage'\npkgver='1'\nsource='probe.AppImage'\nsourcedir='auto'",
            "pkgname='probe'\ntype='meta'\npkgver='1'\nsourcedir='auto'",
        ];
        for text in invalid {
            assert!(
                Recipe::parse(Path::new("probe.debscript"), text).is_err(),
                "{text}"
            );
        }
    }

    #[test]
    #[ignore = "requires bsdtar"]
    fn archive_sourcedir_keeps_file_mappings_stable_across_versions() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        for (version, enclosing, sourcedir) in [
            ("1.2", "tool-1.2", "auto"),
            ("1.3", "tool-1.3", "auto"),
            ("1.4", ".", "auto"),
            ("1.5", "tool-1.5", "tool-1.5"),
        ] {
            let bundle = temp.path().join(version);
            let input = bundle.join("input");
            let tree = input.join(enclosing);
            fs::create_dir_all(tree.join("bin")).unwrap();
            fs::create_dir_all(tree.join("share/icons")).unwrap();
            fs::write(tree.join("bin/tool"), "#!/bin/sh\nexit 0\n").unwrap();
            fs::set_permissions(tree.join("bin/tool"), fs::Permissions::from_mode(0o755)).unwrap();
            fs::write(tree.join("share/icons/icon.png"), "icon").unwrap();
            let recipe = recipe(&format!(
                "pkgname='probe'\ntype='binary'\npkgver='{version}'\nsource='tool.tar.gz'\narch=['all']\nsourcedir='{sourcedir}'\nfiles=['bin/tool:/usr/bin/tool']\nfolders=['share/icons:/usr/share/icons']"
            ));
            let pkg = prepare(&recipe, "trixie", &bundle, &[]).unwrap();
            run(Command::new("bsdtar")
                .arg("-czf")
                .arg(pkg.directory.join("artifact.input"))
                .arg("-C")
                .arg(&input)
                .arg(enclosing));
            super::super::artifact_stage::stage(&bundle.join("source"), &recipe, "amd64").unwrap();
            run(Command::new("make")
                .current_dir(bundle.join("source"))
                .args(["-f", "debian/rules", "override_dh_auto_install"]));
            assert!(pkg.directory.join("probe/usr/bin/tool").is_file());
            assert_eq!(
                fs::metadata(pkg.directory.join("probe/usr/bin/tool"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o755
            );
            assert!(
                pkg.directory
                    .join("probe/usr/share/icons/icon.png")
                    .is_file()
            );
        }
    }

    #[test]
    #[ignore = "requires bsdtar and rustc"]
    fn archive_and_appimage_install_payload_and_desktop_entries() {
        use std::os::unix::fs::FileExt;
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("archive");
        fs::create_dir(&archive).unwrap();
        let input = temp.path().join("input");
        fs::create_dir(&input).unwrap();
        fs::write(input.join("message"), "archive data\n").unwrap();
        let recipe = recipe(
            "pkgname='probe-archive'\ntype='binary'\npkgver='1'\nsource='probe.tar.gz'\narch=['all']\nfiles=['message:/usr/share/probe/message']",
        );
        let pkg = prepare(&recipe, "trixie", &archive, &[]).unwrap();
        run(Command::new("bsdtar")
            .args(["-czf"])
            .arg(pkg.directory.join("artifact.input"))
            .arg("-C")
            .arg(&input)
            .arg("message"));
        super::super::artifact_stage::stage(&archive.join("source"), &recipe, "amd64").unwrap();
        run(Command::new("make")
            .current_dir(archive.join("source"))
            .args(["-f", "debian/rules", "override_dh_auto_install"]));
        assert_eq!(
            fs::read_to_string(pkg.directory.join("probe-archive/usr/share/probe/message"))
                .unwrap(),
            "archive data\n"
        );

        let appimage = temp.path().join("image");
        fs::create_dir(&appimage).unwrap();
        let recipe = Recipe::parse(Path::new("image.debscript"), "pkgname='probe-image'\ntype='appimage'\npkgver='1'\nsource='probe.AppImage'\narch=['any']").unwrap();
        let pkg = prepare(&recipe, "trixie", &appimage, &[]).unwrap();
        let runtime = temp.path().join("runtime.rs");
        fs::write(&runtime, r#"use std::{fs, os::unix::fs::PermissionsExt};
fn main() {
    fs::create_dir_all("squashfs-root/usr/share/metainfo").unwrap();
    fs::copy(std::env::current_exe().unwrap(), "squashfs-root/AppRun").unwrap();
    fs::set_permissions("squashfs-root/AppRun", fs::Permissions::from_mode(0o755)).unwrap();
    fs::write("squashfs-root/probe.desktop", "[Desktop Entry]\nExec=probe %F\nTryExec=probe\nIcon=probe\n").unwrap();
    fs::write("squashfs-root/probe.png", "").unwrap();
    fs::write("squashfs-root/usr/share/metainfo/probe.metainfo.xml", "").unwrap();
}
"#).unwrap();
        let artifact = pkg.directory.join("artifact.input");
        run(Command::new("rustc").arg(&runtime).arg("-o").arg(&artifact));
        fs::OpenOptions::new()
            .write(true)
            .open(artifact)
            .unwrap()
            .write_at(b"AI\x02", 8)
            .unwrap();
        let architecture = match std::env::consts::ARCH {
            "x86_64" => "amd64",
            "x86" => "i386",
            "aarch64" => "arm64",
            "arm" => "armhf",
            "riscv64" => "riscv64",
            "s390x" => "s390x",
            _ => "any",
        };
        super::super::artifact_stage::stage(&appimage.join("source"), &recipe, architecture)
            .unwrap();
        run(Command::new("make")
            .current_dir(appimage.join("source"))
            .args(["-f", "debian/rules", "override_dh_auto_install"]));
        let output = pkg.directory.join("probe-image");
        assert!(output.join("opt/probe-image/AppRun").is_file());
        assert_eq!(
            &fs::read(output.join("usr/bin/probe-image")).unwrap()[..4],
            b"\x7fELF"
        );
        assert!(output.join("usr/share/pixmaps/probe.png").is_file());
        assert!(
            output
                .join("usr/share/metainfo/probe.metainfo.xml")
                .is_file()
        );
        let desktop =
            fs::read_to_string(output.join("usr/share/applications/probe.desktop")).unwrap();
        assert!(desktop.contains("Exec=/usr/bin/probe-image %F"));
        assert!(desktop.contains("TryExec=/usr/bin/probe-image"));
    }

    #[test]
    #[ignore = "requires HTTPS, native dpkg-deb, dpkg, fakeroot and the actual recipes repository"]
    fn discord_latest_url_repackages_the_current_bootstrapper() {
        let recipes = std::path::PathBuf::from(
            std::env::var_os("MAKEDEBPKG_RECIPES").expect("recipes repository"),
        );
        let path = recipes.join("packages/discord-latest-deb/discord-latest-deb.debscript");
        let root = tempfile::tempdir().unwrap();
        let cache = crate::cache::Cache::new(root.path().join("cache"));
        let policy = crate::cache::CachePolicy::default();
        let mut recipe = Recipe::load(&path).unwrap();
        crate::artifact_metadata::Resolver::default()
            .resolve(&mut recipe, &cache, &policy)
            .unwrap();
        assert!(recipe.pkgver.is_none());
        let input = root.path().join("upstream.deb");
        let checksum = recipe.sha256.as_deref().unwrap();
        acquire_remote(
            cache.root(),
            &recipe.source,
            checksum,
            &input,
            &policy,
            |path| {
                crate::engine::checked(
                    Command::new("curl")
                        .args([
                            "--disable",
                            "--fail",
                            "--silent",
                            "--show-error",
                            "--location",
                            "--proto",
                            "=https",
                            "--proto-redir",
                            "=https",
                            "--output",
                        ])
                        .arg(path)
                        .arg(&recipe.source),
                )
            },
        )
        .unwrap();
        let cached = root.path().join("cached.deb");
        acquire_remote(
            cache.root(),
            &recipe.source,
            checksum,
            &cached,
            &policy,
            |_| panic!("fresh verified URL cache must be reused"),
        )
        .unwrap();
        let digest = crate::output::digest(&input).unwrap();
        crate::sources::verify_file_sha256(&cached, &digest).unwrap();
        let control = Command::new("dpkg-deb")
            .arg("--field")
            .arg(&input)
            .args(["Package", "Version", "Architecture"])
            .output()
            .unwrap();
        assert!(control.status.success());
        recipe.pkgver = Some(
            deb_version(
                std::str::from_utf8(&control.stdout).unwrap(),
                &recipe,
                "amd64",
            )
            .unwrap(),
        );
        recipe.validate().unwrap();
        let original = root.path().join("original-control");
        run(Command::new("dpkg-deb")
            .arg("--control")
            .arg(&input)
            .arg(&original));
        let packaging = prepare(&recipe, "trixie", root.path(), &[]).unwrap();
        fs::rename(input, packaging.directory.join("artifact.input")).unwrap();
        stage(&root.path().join("source"), &recipe, &packaging, "amd64").unwrap();
        let version = packaging
            .version
            .split_once(':')
            .map_or(packaging.version.as_str(), |(_, version)| version);
        let output = root.path().join(format!("discord_{version}_amd64.deb"));
        let rebuilt = root.path().join("rebuilt-control");
        run(Command::new("dpkg-deb")
            .arg("--control")
            .arg(output)
            .arg(&rebuilt));
        assert_eq!(
            fs::read(original.join("postinst")).ok(),
            fs::read(rebuilt.join("postinst")).ok()
        );
        let before =
            crate::sources_debian::fields(&fs::read_to_string(original.join("control")).unwrap())
                .unwrap();
        let after =
            crate::sources_debian::fields(&fs::read_to_string(rebuilt.join("control")).unwrap())
                .unwrap();
        for field in ["Package", "Architecture", "Depends", "Recommends"] {
            assert_eq!(before.get(field), after.get(field), "{field}");
        }
        assert_eq!(after["Version"], packaging.version);
        eprintln!(
            "Discord {} reconditioned, downloaded SHA256 {digest}",
            packaging.version
        );
    }

    #[test]
    #[ignore = "requires HTTPS, Git, dpkg-deb, dpkg and fakeroot"]
    fn freetube_latest_tag_repackages_official_debs() {
        let original = recipe(
            "pkgname='freetube-latest-deb'\npackages=['freetube']\ntype='deb'\nsource='https://github.com/FreeTubeApp/FreeTube.git'\nfrom='git'\ntag='latest'\narch=['amd64','arm64']",
        );
        repack_latest_github_debs(
            &original,
            "FreeTubeApp/FreeTube",
            crate::releases::ReleaseSelection::LatestTag,
            &["amd64", "arm64"],
        );
    }

    #[test]
    #[ignore = "requires HTTPS, native dpkg-deb, dpkg, fakeroot and the actual recipes repository"]
    fn faugus_latest_release_repackages_architecture_all() {
        let recipes = std::path::PathBuf::from(
            std::env::var_os("MAKEDEBPKG_RECIPES").expect("recipes repository"),
        );
        let original = Recipe::load(
            &recipes
                .join("packages/faugus-launcher-latest-deb/faugus-launcher-latest-deb.debscript"),
        )
        .unwrap();
        repack_latest_github_debs(
            &original,
            "Faugus/faugus-launcher",
            crate::releases::ReleaseSelection::Stable,
            &["amd64"],
        );
    }

    fn repack_latest_github_debs(
        original: &Recipe,
        repository: &str,
        selection: crate::releases::ReleaseSelection,
        architectures: &[&str],
    ) {
        let temp = tempfile::tempdir().unwrap();
        let cache = crate::cache::Cache::new(temp.path().join("cache"));
        let release = crate::releases::cached_latest_release(
            repository,
            selection,
            &cache,
            &crate::cache::CachePolicy::default(),
        )
        .unwrap();
        for &architecture in architectures {
            let output_arch = if original.arch == ["all"] {
                "all"
            } else {
                architecture
            };
            let (asset, sha256) = release
                .artifact(
                    repository,
                    "deb",
                    output_arch,
                    original.filename.as_deref(),
                    original.sha256.as_deref(),
                )
                .unwrap();
            let bundle = temp.path().join(architecture);
            fs::create_dir(&bundle).unwrap();
            let input = bundle.join("upstream.deb");
            run(Command::new("curl")
                .args([
                    "--disable",
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--location",
                    "--proto",
                    "=https",
                    "--proto-redir",
                    "=https",
                    "--max-time",
                    "300",
                    "--output",
                ])
                .arg(&input)
                .arg(&asset.browser_download_url));
            crate::sources::verify_file_sha256(&input, &sha256).unwrap();
            let control = Command::new("dpkg-deb")
                .arg("--field")
                .arg(&input)
                .args(["Package", "Version", "Architecture"])
                .output()
                .unwrap();
            assert!(control.status.success());
            let mut recipe = original.clone();
            recipe.pkgver = Some(
                deb_version(
                    std::str::from_utf8(&control.stdout).unwrap(),
                    &recipe,
                    architecture,
                )
                .unwrap(),
            );
            recipe.source = asset.browser_download_url.clone();
            recipe.sha256 = Some(sha256);
            recipe.from = None;
            recipe.tag = None;
            recipe.release = None;
            recipe.filename = None;
            recipe.validate().unwrap();
            let packaging = prepare(&recipe, "trixie", &bundle, &[]).unwrap();
            fs::rename(input, packaging.directory.join("artifact.input")).unwrap();
            stage(&bundle.join("source"), &recipe, &packaging, architecture).unwrap();
            let package = &recipe.primary_packages()[0];
            let version = packaging
                .version
                .split_once(':')
                .map_or(packaging.version.as_str(), |(_, version)| version);
            let output = bundle.join(format!("{package}_{version}_{output_arch}.deb"));
            let fields = Command::new("dpkg-deb")
                .arg("--field")
                .arg(output)
                .args(["Package", "Version", "Architecture"])
                .output()
                .unwrap();
            assert!(fields.status.success());
            let fields = String::from_utf8(fields.stdout).unwrap();
            assert!(fields.contains(&format!("Package: {package}\n")));
            assert!(fields.contains(&format!("Version: {}\n", packaging.version)));
            assert!(fields.contains(&format!("Architecture: {output_arch}\n")));
            eprintln!("{fields}");
        }
    }

    #[test]
    #[ignore = "requires native dpkg-deb and fakeroot"]
    fn repack_preserves_upstream_control_scripts_and_payload() {
        let temp = tempfile::tempdir().unwrap();
        let upstream = temp.path().join("upstream");
        fs::create_dir_all(upstream.join("DEBIAN")).unwrap();
        fs::create_dir_all(upstream.join("usr/share/probe")).unwrap();
        fs::write(upstream.join("DEBIAN/control"), "Package: probe\nVersion: 1.2-3\nArchitecture: all\nMaintainer: Upstream <upstream@example.org>\nDepends: libc6 (>= 2), old-dependency\nDescription: upstream description\n Extra line\nX-Probe: keep\n").unwrap();
        let script = upstream.join("DEBIAN/postinst");
        fs::write(&script, "#!/bin/sh\nexit 0\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(upstream.join("usr/share/probe/file"), "original data\n").unwrap();
        let input = temp.path().join("upstream.deb");
        let state = temp.path().join("upstream.ownership");
        run(Command::new("fakeroot")
            .arg("-s")
            .arg(&state)
            .args(["--", "chown", "1234:2345"])
            .arg(upstream.join("usr/share/probe/file")));
        run(Command::new("fakeroot")
            .arg("-i")
            .arg(&state)
            .args(["--", "dpkg-deb", "--build"])
            .arg(&upstream)
            .arg(&input));

        let bundle = temp.path().join("bundle");
        fs::create_dir(&bundle).unwrap();
        let recipe = recipe(
            "pkgname='probe'\ntype='deb'\npkgver='1.2-3'\nsource='upstream.deb'\narch=['all']\ndepends=['new-dependency']",
        );
        let pkg = prepare(&recipe, "trixie", &bundle, &[]).unwrap();
        fs::copy(input, pkg.directory.join("artifact.input")).unwrap();
        super::super::repack::repack(&bundle.join("source"), &recipe, &pkg, "amd64").unwrap();
        let output = bundle.join("probe_1.2-3+makedebpkg1_all.deb");
        let contents = Command::new("dpkg-deb")
            .arg("--contents")
            .arg(&output)
            .output()
            .unwrap();
        assert!(contents.status.success());
        let contents = String::from_utf8_lossy(&contents.stdout);
        assert!(
            contents
                .lines()
                .any(|line| line.contains("1234/2345") && line.ends_with("./usr/share/probe/file")),
            "{contents}"
        );
        let extracted = temp.path().join("extracted");
        run(Command::new("dpkg-deb")
            .arg("--raw-extract")
            .arg(output)
            .arg(&extracted));
        let control = fs::read_to_string(extracted.join("DEBIAN/control")).unwrap();
        assert!(control.contains("Version: 1.2-3+makedebpkg1"));
        assert!(control.contains("Depends: libc6 (>= 2), old-dependency, new-dependency"));
        assert!(control.contains("Description: upstream description\n Extra line"));
        assert!(control.contains("X-Probe: keep"));
        assert_eq!(
            fs::read_to_string(extracted.join("DEBIAN/postinst")).unwrap(),
            "#!/bin/sh\nexit 0\n"
        );
        assert_eq!(
            fs::read_to_string(extracted.join("usr/share/probe/file")).unwrap(),
            "original data\n"
        );
    }
}
