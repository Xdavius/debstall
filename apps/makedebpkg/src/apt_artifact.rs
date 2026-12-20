// SPDX-License-Identifier: GPL-3.0-or-later

//! Resolve Debian binary artifacts directly from HTTPS Packages indexes.

use crate::{
    artifact_metadata::{cached_value, digest, fetch_https},
    cache::{Cache, CachePolicy},
    debscript::Recipe,
};
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path, process::Command};

fn index_url(template: &str, architecture: &str) -> Result<String, String> {
    let url = template.replace("${arch}", architecture);
    if !url.starts_with("https://")
        || !url.ends_with("/Packages")
        || url.len() <= "https:///Packages".len()
        || url.contains("${")
        || url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '?' | '#' | '\\'))
    {
        return Err(t!("apt_artifact.invalid").into_owned());
    }
    Ok(url)
}

pub(crate) fn validate(recipe: &Recipe) -> Result<(), String> {
    if recipe.binary_names().len() != 1
        || !matches!(recipe.pkgver.as_deref(), None | Some("latest"))
        || recipe.epoch.is_some()
        || recipe.sha256.as_deref().is_some_and(|value| !digest(value))
    {
        return Err(t!("apt_artifact.invalid").into_owned());
    }
    index_url(&recipe.source, "amd64")?;
    Ok(())
}

pub(crate) fn grouped(recipe: &Recipe) -> bool {
    recipe.apt_artifact() && (recipe.primary_packages().len() > 1 || !recipe.sources.is_empty())
}

/// Turn a collection of upstream binaries into independent repackaging jobs.
/// Each job resolves its own Debian version, checksum and archive.
pub(crate) fn build_recipes(recipe: &Recipe) -> Result<Vec<Recipe>, String> {
    if !grouped(recipe) {
        return Ok(vec![recipe.clone()]);
    }
    let names = recipe.primary_packages();
    if !recipe.optional_names().is_empty()
        || recipe.package.keys().any(|name| !names.contains(name))
        || (!recipe.sources.is_empty()
            && (!recipe.source.is_empty()
                || recipe.sha256.is_some()
                || !recipe.source_variants.is_empty()
                || names.iter().any(|name| !recipe.sources.contains_key(name))
                || recipe.sources.keys().any(|name| !names.contains(name))))
        || (names.len() > 1
            && (recipe.sha256.is_some()
                || recipe
                    .source_variants
                    .values()
                    .any(|variant| variant.sha256.is_some())))
    {
        return Err(t!("apt_artifact.grouped").into_owned());
    }
    names
        .iter()
        .map(|name| {
            let mut binary = recipe.clone();
            binary.packages = Some(vec![name.clone()]);
            binary.sources.clear();
            binary.package.clear();
            if let Some(source) = recipe.sources.get(name) {
                if source.sourcedir.is_some()
                    || source
                        .variants
                        .values()
                        .any(|variant| variant.sourcedir.is_some())
                {
                    return Err(t!("artifact.deb_fields").into_owned());
                }
                binary.source = source.source.clone();
                binary.sha256 = source.sha256.clone();
                binary.source_variants = source.variants.clone();
            }
            if let Some(package) = recipe.package.get(name) {
                let mut package = package.clone();
                if let Some(description) = package.pkgdesc.take() {
                    binary.pkgdesc = Some(description);
                }
                binary.depends.append(&mut package.depends);
                if package.arch == ["all"] {
                    binary.arch = std::mem::take(&mut package.arch);
                }
                if package != crate::debscript::Package::default() {
                    return Err(t!("artifact.deb_fields").into_owned());
                }
            }
            Ok(binary)
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Candidate {
    version: String,
    filename: String,
    sha256: String,
}

/// The package filename in a Packages index is relative to the repository URI.
fn archive_path(filename: &str) -> Option<&str> {
    let filename = filename.strip_prefix("./").unwrap_or(filename);
    (filename.ends_with(".deb")
        && filename.split('/').all(|segment| {
            !segment.is_empty()
                && !matches!(segment, "." | "..")
                && segment
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-._+~".contains(&c))
        }))
    .then_some(filename)
}

fn paragraphs(text: &str) -> impl Iterator<Item = Result<BTreeMap<String, String>, String>> {
    text.split("\n\n")
        .filter(|paragraph| !paragraph.trim().is_empty())
        .map(crate::sources_debian::fields)
}

/// A Packages index can also serve as a regular remote checksum list.
pub(crate) fn checksum_for_index(text: &str, filename: &str) -> Option<String> {
    let mut selected = None;
    for paragraph in paragraphs(text) {
        let fields = paragraph.ok()?;
        let Some(path) = fields.get("Filename") else {
            continue;
        };
        if Path::new(path).file_name().and_then(|name| name.to_str()) == Some(filename) {
            archive_path(path)?;
            let hash = fields.get("SHA256").filter(|hash| digest(hash))?;
            if selected.replace(hash.to_ascii_lowercase()).is_some() {
                return None;
            }
        }
    }
    selected
}

fn compare_versions(left: &str, operator: &str, right: &str) -> Result<bool, String> {
    let status = Command::new("dpkg")
        .args(["--compare-versions", left, operator, right])
        .status()
        .map_err(|error| error.to_string())?;
    match status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(t!("engine.command", status = status).into_owned()),
    }
}

fn latest_candidate(text: &str, package: &str, architecture: &str) -> Result<Candidate, String> {
    let invalid = || t!("apt_artifact.metadata", package = package).into_owned();
    let mut selected: Option<Candidate> = None;
    for paragraph in paragraphs(text) {
        let fields = paragraph?;
        let field = |key| fields.get(key).map(String::as_str).ok_or_else(invalid);
        if field("Package")? != package || field("Architecture")? != architecture {
            continue;
        }
        let version = field("Version")?;
        let sha256 = field("SHA256")?;
        let filename = archive_path(field("Filename")?).ok_or_else(invalid)?;
        if !crate::dependencies::valid_version(version) || !digest(sha256) {
            return Err(invalid());
        }
        let candidate = Candidate {
            version: version.into(),
            filename: filename.into(),
            sha256: sha256.to_ascii_lowercase(),
        };
        if let Some(previous) = &selected {
            if compare_versions(&candidate.version, "gt", &previous.version)? {
                selected = Some(candidate);
            } else if compare_versions(&candidate.version, "eq", &previous.version)?
                && *previous != candidate
            {
                return Err(invalid());
            }
        } else {
            selected = Some(candidate);
        }
    }
    selected.ok_or_else(|| {
        t!(
            "apt_artifact.architecture",
            package = package,
            architecture = architecture
        )
        .into_owned()
    })
}

fn artifact_url(index: &str, filename: &str) -> String {
    let root = index
        .rsplit_once("/dists/")
        .map(|(root, _)| root)
        .unwrap_or_else(|| index.rsplit_once('/').expect("validated index URL").0);
    format!("{}/{}", root.trim_end_matches('/'), filename)
}

#[derive(Default)]
pub(crate) struct Resolver {
    candidates: BTreeMap<String, Candidate>,
}

impl Resolver {
    pub(crate) fn resolve(
        &mut self,
        recipe: &mut Recipe,
        target_architecture: &str,
        cache: &Cache,
        policy: &CachePolicy,
    ) -> Result<(), String> {
        validate(recipe)?;
        let architecture = if recipe.arch == ["all"] {
            "all"
        } else {
            target_architecture
        };
        let url = index_url(&recipe.source, target_architecture)?;
        let package = recipe.primary_packages()[0].clone();
        let identity = format!("apt-binary:{url}\0{package}\0{architecture}");
        let candidate = match self.candidates.entry(identity.clone()) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                let value = cached_value(
                    cache,
                    policy,
                    &identity,
                    |value| {
                        serde_json::from_str::<Candidate>(value).is_ok_and(|candidate| {
                            crate::dependencies::valid_version(&candidate.version)
                                && archive_path(&candidate.filename).is_some()
                                && digest(&candidate.sha256)
                        })
                    },
                    || {
                        let bytes = fetch_https(&url)?;
                        let text =
                            std::str::from_utf8(&bytes).map_err(|error| error.to_string())?;
                        let candidate = latest_candidate(text, &package, architecture)?;
                        serde_json::to_string(&candidate).map_err(|error| error.to_string())
                    },
                )?;
                entry.insert(serde_json::from_str(&value).map_err(|error| error.to_string())?)
            }
        };
        if recipe
            .sha256
            .as_ref()
            .is_some_and(|expected| !expected.eq_ignore_ascii_case(&candidate.sha256))
        {
            return Err(t!("apt_artifact.metadata", package = package).into_owned());
        }
        recipe.source = artifact_url(&url, &candidate.filename);
        recipe.pkgver = Some(candidate.version.clone());
        recipe.sha256 = Some(candidate.sha256.clone());
        recipe.from = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "765aba9a0ed339a50226ceb614fcc9879a991ba184098bc8de920efb12c714a4";

    fn stanza(version: &str, architecture: &str, path: &str, hash: &str) -> String {
        format!(
            "Package: steam-launcher\nVersion: {version}\nArchitecture: {architecture}\nFilename: {path}\nSHA256: {hash}\n"
        )
    }

    #[test]
    fn packages_index_supplies_checksum_by_exact_filename() {
        let first = stanza(
            "1:1.0.0.87",
            "amd64",
            "pool/steam/steam-launcher_1.0.0.87_amd64.deb",
            HASH,
        );
        let checksum = checksum_for_index(&first, "steam-launcher_1.0.0.87_amd64.deb").unwrap();
        assert_eq!(checksum, HASH);
        assert!(checksum_for_index(&first, "steam-launcher_1.0.0.87_arm64.deb").is_none());
        assert!(
            checksum_for_index(
                &format!("{first}\n{first}"),
                "steam-launcher_1.0.0.87_amd64.deb"
            )
            .is_none()
        );
        assert!(
            checksum_for_index(
                &first.replace(HASH, "bad"),
                "steam-launcher_1.0.0.87_amd64.deb"
            )
            .is_none()
        );
    }

    #[test]
    #[ignore = "requires native dpkg --compare-versions"]
    fn apt_index_selects_latest_by_debian_version_and_exact_architecture() {
        let older = stanza("1:1.9", "amd64", "pool/steam/older.deb", HASH);
        let newer = stanza("1:1.10", "amd64", "pool/steam/newer.deb", HASH);
        let foreign = stanza("2:9.0", "arm64", "pool/steam/foreign.deb", HASH);
        let prerelease = stanza("1:1.10~beta1", "amd64", "pool/steam/beta.deb", HASH);
        let index = format!("{newer}\n{older}\n{foreign}\n{prerelease}");
        let selected = latest_candidate(&index, "steam-launcher", "amd64").unwrap();
        assert_eq!(selected.version, "1:1.10");
        assert_eq!(selected.filename, "pool/steam/newer.deb");
        assert!(latest_candidate(&index, "steam-launcher", "i386").is_err());
        assert!(
            latest_candidate(
                &index.replace("pool/steam/newer.deb", "../newer.deb"),
                "steam-launcher",
                "amd64"
            )
            .is_err()
        );
        assert!(
            latest_candidate(
                &format!("{index}\n{}", newer.replace("newer.deb", "duplicate.deb")),
                "steam-launcher",
                "amd64"
            )
            .is_err()
        );
    }

    #[test]
    fn apt_artifact_recipe_uses_https_index_without_repology_or_key() {
        let text = "pkgname='steam-latest-deb'\npackages=['steam-launcher']\nsource='https://repo.steampowered.com/steam/dists/stable/steam/binary-${arch}/Packages'\nfrom='apt'\ntype='deb'\npkgver='latest'\narch=['amd64','arm64']";
        let path = Path::new("steam-latest-deb.debscript");
        let recipe = Recipe::parse(path, text).unwrap();
        assert!(recipe.apt_artifact());
        let url = index_url(&recipe.source, "amd64").unwrap();
        assert_eq!(
            artifact_url(&url, "pool/steam/steam.deb"),
            "https://repo.steampowered.com/steam/pool/steam/steam.deb"
        );
        for invalid in [
            text.replace("https://", "http://"),
            text.replace("/Packages", "/Packages.gz"),
            text.replace("pkgver='latest'", "pkgver='1.0.0.87'"),
            format!("{text}\nepoch=1"),
            format!("{text}\nsha256='skip'"),
        ] {
            assert!(Recipe::parse(path, &invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    #[ignore = "requires HTTPS, native dpkg, dpkg-deb, fakeroot and the actual recipes repository"]
    fn packages_indexes_resolve_real_recipes() {
        resolve_real_recipes(&[
            "steam-latest-deb",
            "element-latest-deb",
            "signal-latest-deb",
            "brave-latest-deb",
        ]);
    }

    #[test]
    #[ignore = "requires HTTPS, native dpkg, dpkg-deb, fakeroot and the actual recipes repository"]
    fn mozilla_index_resolves_and_repackages_firefox() {
        resolve_real_recipes(&["firefox-latest-deb"]);
    }

    #[test]
    #[ignore = "requires HTTPS, native dpkg, dpkg-deb, fakeroot and the actual recipes repository"]
    fn vscodium_index_resolves_and_repackages_both_channels() {
        resolve_real_recipes(&["vscodium-latest-deb"]);
    }

    fn resolve_real_recipes(names: &[&str]) {
        let recipes = std::path::PathBuf::from(
            std::env::var_os("MAKEDEBPKG_RECIPES").expect("recipes repository"),
        );
        let root = tempfile::tempdir().unwrap();
        let cache = Cache::new(root.path().join("cache"));
        let policy = CachePolicy::default();
        let mut resolver = Resolver::default();
        let mut keyring_digest = None;
        for &name in names {
            let path = recipes
                .join("packages")
                .join(name)
                .join(format!("{name}.debscript"));
            let original = Recipe::load(&path).unwrap();
            for arch in &original.arch {
                let target = original.for_target("trixie", arch).unwrap();
                for unresolved in build_recipes(&target).unwrap() {
                    let mut recipe = unresolved.clone();
                    resolver
                        .resolve(&mut recipe, arch, &cache, &policy)
                        .unwrap();
                    let output_arch = if recipe.arch == ["all"] {
                        "all"
                    } else {
                        arch.as_str()
                    };
                    assert!(recipe.source.ends_with(".deb"));
                    assert!(recipe.sha256.as_deref().is_some_and(digest));
                    recipe.validate().unwrap();
                    let mut cached = unresolved;
                    Resolver::default()
                        .resolve(&mut cached, arch, &cache, &policy)
                        .unwrap();
                    assert_eq!(recipe, cached);
                    if name == "steam-latest-deb"
                        || (name == "brave-latest-deb" && (arch == "amd64" || output_arch == "all"))
                        || (name == "firefox-latest-deb"
                            && recipe.primary_packages() == ["firefox"]
                            && arch == "amd64")
                        || (name == "vscodium-latest-deb" && arch == "amd64")
                    {
                        let bundle = tempfile::tempdir_in(root.path()).unwrap();
                        let destination = bundle.path();
                        let input = destination.join("upstream.deb");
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
                                .arg(&input)
                                .arg(&recipe.source),
                        )
                        .unwrap();
                        crate::sources::verify_file_sha256(
                            &input,
                            recipe.sha256.as_deref().unwrap(),
                        )
                        .unwrap();
                        let original_control = destination.join("original-control");
                        crate::engine::checked(
                            Command::new("dpkg-deb")
                                .arg("--control")
                                .arg(&input)
                                .arg(&original_control),
                        )
                        .unwrap();
                        let packaging =
                            crate::backends::artifact::prepare(&recipe, "trixie", destination, &[])
                                .unwrap();
                        std::fs::rename(input, packaging.directory.join("artifact.input")).unwrap();
                        crate::backends::artifact::stage(
                            &destination.join("source"),
                            &recipe,
                            &packaging,
                            arch,
                        )
                        .unwrap();
                        let version = packaging
                            .version
                            .split_once(':')
                            .map_or(packaging.version.as_str(), |(_, version)| version);
                        let package = &recipe.primary_packages()[0];
                        let output =
                            destination.join(format!("{package}_{version}_{output_arch}.deb"));
                        let rebuilt_control = destination.join("rebuilt-control");
                        crate::engine::checked(
                            Command::new("dpkg-deb")
                                .arg("--control")
                                .arg(&output)
                                .arg(&rebuilt_control),
                        )
                        .unwrap();
                        for script in ["conffiles", "preinst", "postinst", "prerm", "postrm"] {
                            assert_eq!(
                                std::fs::read(original_control.join(script)).ok(),
                                std::fs::read(rebuilt_control.join(script)).ok()
                            );
                        }
                        let original_fields = crate::sources_debian::fields(
                            &std::fs::read_to_string(original_control.join("control")).unwrap(),
                        )
                        .unwrap();
                        let rebuilt_fields = crate::sources_debian::fields(
                            &std::fs::read_to_string(rebuilt_control.join("control")).unwrap(),
                        )
                        .unwrap();
                        for field in ["Package", "Architecture", "Depends", "Recommends"] {
                            assert_eq!(
                                original_fields.get(field),
                                rebuilt_fields.get(field),
                                "{field}"
                            );
                        }
                        assert_eq!(rebuilt_fields["Version"], packaging.version);
                        if package == "brave-keyring" {
                            let digest = crate::output::digest(&output).unwrap();
                            if let Some(previous) = &keyring_digest {
                                assert_eq!(previous, &digest);
                            }
                            keyring_digest = Some(digest);
                        }
                        eprintln!("Repackaged {package}: {}", packaging.version);
                    }
                    eprintln!(
                        "{} {arch}: {} {} sha256:{}",
                        recipe.primary_packages()[0],
                        recipe.pkgver.as_deref().unwrap(),
                        recipe.source,
                        recipe.sha256.as_deref().unwrap()
                    );
                }
            }
        }
    }
}
