// SPDX-License-Identifier: GPL-3.0-or-later

//! Resolve artifact versions and published checksums before acquisition.

use crate::{
    cache::{Cache, CachePolicy, Status},
    debscript::Recipe,
    dependencies::valid_version,
};
use rust_i18n::t;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    process::Command,
    time::SystemTime,
};

pub(crate) fn digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(crate) fn version_template(value: &str, version: &str) -> Result<String, String> {
    let expanded = value.replace("${pkgver}", version);
    if expanded.contains("${") {
        return Err(t!("artifact.template", value = value).into_owned());
    }
    Ok(expanded)
}

pub(crate) fn remote_url(
    source: &str,
    checksum: &str,
    version: &str,
) -> Result<Option<String>, String> {
    let Some(template) = checksum.strip_prefix("remote:") else {
        return Ok(None);
    };
    if !source.starts_with("https://") {
        return Err(t!("artifact.remote_checksum").into_owned());
    }
    let url = version_template(&template.replace("${source}", source), version)?;
    if !url.starts_with("https://")
        || url.len() <= 8
        || url.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(t!("artifact.remote_checksum").into_owned());
    }
    Ok(Some(url))
}

pub(crate) fn repology_project(recipe: &Recipe) -> Result<&str, String> {
    let mut projects = recipe
        .repology
        .iter()
        .filter_map(|value| value.strip_prefix("project:").map(str::trim));
    let project = projects
        .next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| t!("artifact.repology_project").into_owned())?;
    if projects.next().is_some() {
        return Err(t!("artifact.repology_project").into_owned());
    }
    Ok(project)
}

fn project_url(project: &str) -> String {
    use std::fmt::Write;
    let mut url = String::from("https://repology.org/api/v1/project/");
    for byte in project.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            url.push(char::from(byte));
        } else {
            write!(url, "%{byte:02X}").unwrap();
        }
    }
    url
}

fn latest_version(bytes: &[u8]) -> Result<String, String> {
    let entries: Vec<serde_json::Value> =
        serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let versions: BTreeSet<_> = entries
        .iter()
        .filter(|entry| entry.get("status").and_then(|v| v.as_str()) == Some("newest"))
        .filter_map(|entry| entry.get("version").and_then(|v| v.as_str()))
        .collect();
    if versions.len() != 1 {
        return Err(t!("artifact.repology_version").into_owned());
    }
    let version = versions.into_iter().next().unwrap();
    if !valid_version(version) {
        return Err(t!("artifact.repology_version").into_owned());
    }
    Ok(version.into())
}

fn checksum_for(bytes: &[u8], filename: &str) -> Result<String, String> {
    let error = || t!("artifact.checksum_response", filename = filename).into_owned();
    let text = std::str::from_utf8(bytes).map_err(|_| error())?;
    if digest(text.trim()) {
        return Ok(text.trim().to_ascii_lowercase());
    }
    if text.lines().any(|line| line.starts_with("Filename:"))
        && text.lines().any(|line| line.starts_with("SHA256:"))
    {
        return crate::apt_artifact::checksum_for_index(text, filename).ok_or_else(error);
    }
    let mut selected = None;
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (hash, name) = line.split_once(char::is_whitespace).ok_or_else(&error)?;
        let name = name
            .trim_start()
            .strip_prefix('*')
            .unwrap_or(name.trim_start());
        if !digest(hash) || name.is_empty() {
            return Err(error());
        }
        if name.strip_prefix("./").unwrap_or(name) == filename {
            if selected.is_some() {
                return Err(error());
            }
            selected = Some(hash.to_ascii_lowercase());
        }
    }
    selected.ok_or_else(error)
}

pub(crate) fn fetch_https(url: &str) -> Result<Vec<u8>, String> {
    let output = crate::process::output(Command::new("curl").args([
        "--disable",
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "15",
        "--max-time",
        "60",
        "--max-filesize",
        "4194304",
        "--user-agent",
        "makedebpkg/0.1.0 (+https://github.com/Xdavius/debstall)",
        "--",
        url,
    ]))?;
    if !output.status.success() {
        return Err(t!(
            "artifact.metadata_fetch",
            url = url,
            error = String::from_utf8_lossy(&output.stderr)
        )
        .into_owned());
    }
    Ok(output.stdout)
}

pub(crate) fn cached_value(
    cache: &Cache,
    policy: &CachePolicy,
    identity: &str,
    valid: impl Fn(&str) -> bool,
    fetch: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    let key = format!("artifact-metadata-{:x}", Sha256::digest(identity));
    let directory = cache.root().join("artifact-metadata").join(&key);
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(directory.join("lock"))
        .map_err(|e| e.to_string())?;
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)
        .map_err(|e| e.to_string())?;
    let path = directory.join("value");
    if cache.status_at(&key, policy, SystemTime::now())? == Status::Fresh {
        if let Ok(value) = fs::read_to_string(&path) {
            if valid(&value) {
                return Ok(value);
            }
        }
    }
    let value = fetch()?;
    let mut temporary = tempfile::NamedTempFile::new_in(&directory).map_err(|e| e.to_string())?;
    temporary
        .write_all(value.as_bytes())
        .map_err(|e| e.to_string())?;
    temporary.persist(&path).map_err(|e| e.to_string())?;
    cache.record_success(&key, SystemTime::now())?;
    Ok(value)
}

#[derive(Default)]
pub(crate) struct Resolver {
    versions: BTreeMap<String, String>,
    checksums: BTreeMap<String, String>,
    last_repology_request: Option<std::time::Instant>,
}

impl Resolver {
    pub(crate) fn resolve(
        &mut self,
        recipe: &mut Recipe,
        cache: &Cache,
        policy: &CachePolicy,
    ) -> Result<(), String> {
        self.resolve_with(recipe, cache, policy, fetch_https)
    }

    fn resolve_with(
        &mut self,
        recipe: &mut Recipe,
        cache: &Cache,
        policy: &CachePolicy,
        mut fetch: impl FnMut(&str) -> Result<Vec<u8>, String>,
    ) -> Result<(), String> {
        if !matches!(recipe.kind.as_deref(), Some("binary" | "deb" | "appimage")) {
            return Ok(());
        }
        let deferred_version = (recipe.kind.as_deref() == Some("deb")
            || recipe.version_from_download())
            && recipe.pkgver.as_deref() == Some("latest");
        if recipe.pkgver.as_deref() == Some("latest") && !recipe.version_from_download() {
            let project = repology_project(recipe)?.to_owned();
            let version = if let Some(version) = self.versions.get(&project) {
                version.clone()
            } else {
                let url = project_url(&project);
                let version = cached_value(
                    cache,
                    policy,
                    &format!("version:{url}"),
                    valid_version,
                    || {
                        if let Some(last) = self.last_repology_request {
                            std::thread::sleep(
                                std::time::Duration::from_millis(1100)
                                    .saturating_sub(last.elapsed()),
                            );
                        }
                        self.last_repology_request = Some(std::time::Instant::now());
                        latest_version(&fetch(&url)?)
                    },
                )?;
                self.versions.insert(project, version.clone());
                version
            };
            recipe.pkgver = Some(version);
        }
        // A floating GitHub DEB obtains its version from its own control metadata.
        let version = recipe.pkgver.clone().unwrap_or_default();
        self.resolve_source(
            &mut recipe.source,
            &mut recipe.sha256,
            &mut recipe.sourcedir,
            &version,
            cache,
            policy,
            &mut fetch,
        )?;
        for source in recipe.sources.values_mut() {
            self.resolve_source(
                &mut source.source,
                &mut source.sha256,
                &mut source.sourcedir,
                &version,
                cache,
                policy,
                &mut fetch,
            )?;
        }
        if !deferred_version {
            expand_relations(recipe, &version)?;
        }
        if recipe.pkgver.is_some() {
            recipe.validate()?;
        }
        if deferred_version {
            // Read the version from the downloaded artifact.
            recipe.from = None;
            recipe.pkgver = None;
        }
        Ok(())
    }

    fn resolve_source(
        &mut self,
        source: &mut String,
        checksum: &mut Option<String>,
        sourcedir: &mut Option<String>,
        version: &str,
        cache: &Cache,
        policy: &CachePolicy,
        fetch: &mut impl FnMut(&str) -> Result<Vec<u8>, String>,
    ) -> Result<(), String> {
        if source.starts_with("https://") {
            *source = version_template(source, version)?;
        }
        if let Some(directory) = sourcedir {
            *directory = version_template(directory, version)?;
        }
        if let Some(url) = checksum
            .as_deref()
            .map(|value| remote_url(source, value, version))
            .transpose()?
            .flatten()
        {
            let filename = crate::backends::artifact::filename(source)?;
            let key = format!("checksum:{url}\0{filename}");
            let value = if let Some(value) = self.checksums.get(&key) {
                value.clone()
            } else {
                let value = cached_value(cache, policy, &key, digest, || {
                    checksum_for(&fetch(&url)?, filename)
                })?;
                self.checksums.insert(key, value.clone());
                value
            };
            *checksum = Some(value);
        }
        Ok(())
    }
}

pub(crate) fn relation_template(
    recipe: &Recipe,
    value: &str,
    version: &str,
) -> Result<String, String> {
    if !matches!(recipe.kind.as_deref(), Some("binary" | "deb" | "appimage"))
        || !value.contains("${")
    {
        return Ok(value.to_owned());
    }
    if version.is_empty() {
        return Err(t!("artifact.template", value = value).into_owned());
    }
    version_template(
        &value.replace("${version}", &recipe.generated_version(version)),
        version,
    )
}

pub(crate) fn expand_relations(recipe: &mut Recipe, version: &str) -> Result<(), String> {
    let generated = recipe.generated_version(version);
    for values in [
        &mut recipe.depends,
        &mut recipe.makedepends,
        &mut recipe.provides,
        &mut recipe.conflicts,
        &mut recipe.breaks,
        &mut recipe.replaces,
        &mut recipe.recommends,
        &mut recipe.suggests,
        &mut recipe.enhances,
    ]
    .into_iter()
    .chain(
        recipe
            .package
            .values_mut()
            .map(|package| &mut package.depends),
    ) {
        for value in values {
            if value.contains("${") {
                if version.is_empty() {
                    return Err(t!("artifact.template", value = value).into_owned());
                }
                *value = version_template(&value.replace("${version}", &generated), version)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    #[ignore = "requires HTTPS, bsdtar and verified release archives under MAKEDEBPKG_RUST_TEST_ARCHIVES"]
    fn live_rust_recipe_resolves_and_stages_both_architectures() {
        let recipe_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../recipes/packages/rust-latest-bin/rust-latest-bin.debscript");
        let parsed = Recipe::load(&recipe_path).unwrap();
        let archives =
            std::path::PathBuf::from(std::env::var_os("MAKEDEBPKG_RUST_TEST_ARCHIVES").unwrap());
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let cache = Cache::new(root.join("metadata-cache"));
        let policy = CachePolicy::default();
        let mut resolver = Resolver::default();
        for (architecture, target) in [
            ("amd64", "x86_64-unknown-linux-gnu"),
            ("i386", "i686-unknown-linux-gnu"),
        ] {
            let mut recipe = parsed.for_target("trixie", architecture).unwrap();
            resolver.resolve(&mut recipe, &cache, &policy).unwrap();
            let version = recipe.pkgver.as_deref().unwrap();
            for source in recipe.sources.values() {
                let expected = source.sha256.as_deref().unwrap();
                let filename = crate::backends::artifact::filename(&source.source).unwrap();
                let archive = archives.join(filename);
                assert_eq!(crate::output::digest(&archive).unwrap(), expected);
                let directory = root
                    .join("sources-cache")
                    .join(format!("artifact-{expected}"));
                fs::create_dir_all(&directory).unwrap();
                let copied = directory.join("source");
                if !copied.exists() {
                    fs::hard_link(&archive, &copied)
                        .or_else(|_| fs::copy(&archive, &copied).map(|_| ()))
                        .unwrap();
                }
            }
            let bundle = root.join(architecture);
            fs::create_dir(&bundle).unwrap();
            let packaging =
                crate::backends::artifact::prepare(&recipe, "trixie", &bundle, &[]).unwrap();
            crate::backends::artifact::acquire(
                root,
                architecture,
                &recipe,
                &[],
                &packaging.directory.join("artifact.input"),
                &policy,
            )
            .unwrap();
            crate::backends::artifact::stage(
                &bundle.join("source"),
                &recipe,
                &packaging,
                architecture,
            )
            .unwrap();
            let stage = bundle.join("source/.makedebpkg-stage");
            for path in [
                "rustc/usr/bin/rustc",
                "cargo/usr/bin/cargo",
                "rustfmt/usr/bin/rustfmt",
                "rust-clippy/usr/bin/clippy-driver",
                "rust-src/usr/lib/rustlib/src/rust/library/std/src/lib.rs",
            ] {
                assert!(stage.join(path).is_file(), "{path}");
            }
            assert!(
                stage
                    .join(format!("libstd-rust-dev/usr/lib/rustlib/{target}/lib"))
                    .is_dir()
            );
            assert_eq!(packaging.binary_architectures["rust-src"], "all");
            let control = fs::read_to_string(packaging.directory.join("control")).unwrap();
            assert!(control.contains(&format!("rustc (= {version}-makedebpkg2)")));
            assert!(control.contains("Multi-Arch: same"));
            eprintln!("Rust {version} {architecture}: six archives verified and staged");
            fs::remove_dir_all(bundle).unwrap();
        }
    }

    #[test]
    fn repology_deb_uses_the_release_for_the_url_and_defers_the_package_version() {
        let mut recipe = Recipe::parse(Path::new("probe.debscript"), "pkgname='probe'\ntype='deb'\npkgver='latest'\nrepology=['project: probe']\nsource='https://example.invalid/probe-${pkgver}.deb'\nsha256='remote:${source}.sha256'\nprovides=['upstream-probe=${version}']").unwrap();
        let temp = tempfile::tempdir().unwrap();
        Resolver::default()
            .resolve_with(
                &mut recipe,
                &Cache::new(temp.path().to_path_buf()),
                &CachePolicy::default(),
                |url| {
                    if url.starts_with("https://repology.org/") {
                        Ok(br#"[{"status":"newest","version":"2.0"}]"#.to_vec())
                    } else {
                        assert_eq!(url, "https://example.invalid/probe-2.0.deb.sha256");
                        Ok(format!("{}  probe-2.0.deb", "a".repeat(64)).into_bytes())
                    }
                },
            )
            .unwrap();
        assert_eq!(recipe.source, "https://example.invalid/probe-2.0.deb");
        assert!(recipe.pkgver.is_none());
        assert_eq!(recipe.provides, ["upstream-probe=${version}"]);
        recipe.pkgver = Some("2.0-1".into());
        expand_relations(&mut recipe, "2.0-1").unwrap();
        assert_eq!(recipe.provides, ["upstream-probe=2.0-1+makedebpkg1"]);
        recipe.validate().unwrap();
    }

    #[test]
    fn url_installer_rejects_incompatible_sources() {
        for fields in [
            "type='binary'\npkgver='latest'\nsource='https://example.org/app'",
            "type='deb'\npkgver='1'\nsource='https://example.org/app.deb'",
            "type='deb'\npkgver='latest'\nsource='http://example.org/app'",
            "type='deb'\npkgver='latest'\nsource='https://example.org/${pkgver}'",
            "type='deb'\npkgver='latest'\nsource='https://example.org/app'\nsha256='remote:https://example.org/hash'",
        ] {
            let text = format!("pkgname='probe'\nfrom='url'\n{fields}");
            assert!(Recipe::parse(Path::new("probe.debscript"), &text).is_err());
        }
    }

    #[test]
    fn direct_url_defers_version_resolution_without_repology() {
        let temp = tempfile::tempdir().unwrap();
        let cache = Cache::new(temp.path().to_path_buf());
        let policy = CachePolicy::default();
        let url = "https://example.invalid/installers/latest?format=deb";
        for (kind, mode) in [
            ("deb", "from='url'"),
            ("deb", "sha256='skip'"),
            ("appimage", "from='url'"),
        ] {
            let mut recipe = Recipe::parse(
                Path::new("probe.debscript"),
                &format!("pkgname='probe'\ntype='{kind}'\npkgver='latest'\nsource='{url}'\n{mode}"),
            )
            .unwrap();
            Resolver::default()
                .resolve_with(&mut recipe, &cache, &policy, |_| {
                    panic!("a mutable DEB URL does not need Repology or remote checksum metadata")
                })
                .unwrap();
            assert_eq!(recipe.source, url);
            assert_eq!(recipe.sha256.as_deref(), Some("skip"));
            assert!(recipe.pkgver.is_none());
        }
        let mut binary = Recipe::parse(Path::new("probe.debscript"), "pkgname='probe'\ntype='binary'\npkgver='latest'\nrepology=['project: probe']\nsource='https://example.invalid/probe-${pkgver}'\nsha256='skip'").unwrap();
        Resolver::default()
            .resolve_with(&mut binary, &cache, &policy, |_| {
                Ok(br#"[{"status":"newest","version":"2.0"}]"#.to_vec())
            })
            .unwrap();
        assert_eq!(binary.pkgver.as_deref(), Some("2.0"));
        assert_eq!(binary.source, "https://example.invalid/probe-2.0");
        assert_eq!(binary.sha256.as_deref(), Some("skip"));
    }

    #[test]
    fn remote_checksum_reads_debian_packages_index() {
        let hash = "a".repeat(64);
        let index = format!(
            "Package: probe\nVersion: 1.0\nArchitecture: amd64\nFilename: pool/main/p/probe/probe_1.0_amd64.deb\nSHA256: {hash}\n"
        );
        assert_eq!(
            checksum_for(index.as_bytes(), "probe_1.0_amd64.deb").unwrap(),
            hash
        );
        assert!(checksum_for(index.as_bytes(), "probe_1.0_arm64.deb").is_err());
        let fields = format!("Filename: pool/main/p/probe/probe_1.0_amd64.deb\nSHA256: {hash}\n");
        assert_eq!(
            checksum_for(fields.as_bytes(), "probe_1.0_amd64.deb").unwrap(),
            hash
        );
    }

    #[test]
    fn checksum_response_is_bound_to_the_requested_filename() {
        let hash = "a".repeat(64);
        assert_eq!(checksum_for(hash.as_bytes(), "file.deb").unwrap(), hash);
        let other = "b".repeat(64);
        let sums = format!("{other}  other.deb\n{hash} *file.deb\n");
        assert_eq!(checksum_for(sums.as_bytes(), "file.deb").unwrap(), hash);
        assert!(checksum_for(sums.as_bytes(), "missing.deb").is_err());
        assert!(
            checksum_for(
                format!("{hash}  file.deb\n{other}  file.deb\n").as_bytes(),
                "file.deb"
            )
            .is_err()
        );
        assert!(checksum_for(b"not a checksum", "file.deb").is_err());
    }

    #[test]
    fn per_package_sources_latest_version_and_checksums_share_cached_resolution() {
        let content = r#"
pkgname = "rust-latest-bin"
packages = ["rustc", "rust-src"]
pkgver = "latest"
pkgrel = "2"
repology = ["project: rust"]
type = "binary"
arch = ["amd64", "i386"]
sha256 = "remote:${source}.sha256"
[package.rustc]
source.amd64 = "https://example.invalid/rustc-${pkgver}-amd64.tar.xz"
source.i386 = "https://example.invalid/rustc-${pkgver}-i386.tar.xz"
sourcedir.all = "auto"
sourcedir.i386 = "rust-${pkgver}/component"
depends = ["rust-src=${version}"]
folders = ["bin:/usr/bin"]
[package.rust-src]
source = "https://example.invalid/rust-src-${pkgver}.tar.xz"
arch = ["all"]
folders = ["lib:/usr/lib"]
files = ["@rustc/LICENSE:/usr/share/doc/rust-src/LICENSE"]
"#;
        let parsed = Recipe::parse(Path::new("probe.debscript"), content).unwrap();
        assert!(parsed.source.is_empty());
        assert_eq!(parsed.sources.len(), 2);
        assert_eq!(parsed.package["rustc"].folders, ["rustc/bin:/usr/bin"]);
        assert_eq!(
            parsed.package["rust-src"].files,
            ["rustc/LICENSE:/usr/share/doc/rust-src/LICENSE"]
        );
        assert_eq!(
            crate::metadata::candidate(Path::new("probe.debscript"), &parsed)
                .split('|')
                .nth(6),
            Some("")
        );
        let temp = tempfile::tempdir().unwrap();
        let cache = Cache::new(temp.path().to_path_buf());
        let policy = CachePolicy {
            force_refresh: true,
            ..CachePolicy::default()
        };
        let mut resolver = Resolver::default();
        let mut requests = Vec::new();
        for architecture in ["amd64", "i386"] {
            let mut recipe = parsed.for_target("trixie", architecture).unwrap();
            resolver.resolve_with(&mut recipe, &cache, &policy, |url| {
                requests.push(url.to_owned());
                if url.starts_with("https://repology.org/") {
                    return Ok(br#"[{"status":"outdated","version":"1.0"},{"status":"newest","version":"1.100.1"}]"#.to_vec());
                }
                let filename = url.rsplit('/').next().unwrap().strip_suffix(".sha256").unwrap();
                Ok(format!("{}  {filename}\n", "a".repeat(64)).into_bytes())
            }).unwrap();
            assert_eq!(recipe.pkgver.as_deref(), Some("1.100.1"));
            assert_eq!(
                recipe.package["rustc"].depends,
                ["rust-src=1.100.1-makedebpkg2"]
            );
            assert_eq!(
                recipe.sources["rustc"].source,
                format!("https://example.invalid/rustc-1.100.1-{architecture}.tar.xz")
            );
            assert_eq!(
                recipe.sources["rustc"].sha256.as_deref(),
                Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
            );
            if architecture == "i386" {
                assert_eq!(
                    recipe.sources["rustc"].sourcedir.as_deref(),
                    Some("rust-1.100.1/component")
                );
            }
        }
        assert_eq!(
            requests.len(),
            4,
            "one version, two targets and one common archive"
        );
        let mut cached = parsed.for_target("trixie", "i386").unwrap();
        Resolver::default()
            .resolve_with(&mut cached, &cache, &CachePolicy::default(), |_| {
                panic!("fresh metadata should be reused")
            })
            .unwrap();
        assert_eq!(cached.pkgver.as_deref(), Some("1.100.1"));
        for invalid in [
            content.replace("repology = [\"project: rust\"]", "repology = []"),
            content.replace(
                "remote:${source}.sha256",
                "remote:http://example.invalid/checksums",
            ),
            content.replace(
                "remote:${source}.sha256",
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            ),
        ] {
            assert!(Recipe::parse(Path::new("probe.debscript"), &invalid).is_err());
        }
    }
}
