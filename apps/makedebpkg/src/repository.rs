// SPDX-License-Identifier: GPL-3.0-or-later

//! Generate repository packages with APT sources, keys and pinning preferences.

use crate::{debscript::Recipe, packaging::GeneratedPackaging};
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repository {
    pub uri: String,
    #[serde(default)]
    pub targets: Vec<String>,
    #[serde(default)]
    pub suites: Vec<String>,
    #[serde(default)]
    pub components: Vec<String>,
    #[serde(default)]
    pub architectures: Vec<String>,
    pub key: String,
    pub key_sha256: String,
    pub pin_priority: Option<u16>,
    #[serde(default)]
    pub packages: Vec<String>,
    #[serde(default)]
    pub variants: BTreeMap<String, Variant>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    pub uri: Option<String>,
    pub key: Option<String>,
    pub key_sha256: Option<String>,
}

impl Repository {
    pub fn resolved(&self, suite: &str) -> Self {
        let mut repository = self.clone();
        if let Some(variant) = self.variants.get(suite) {
            if let Some(value) = &variant.uri {
                repository.uri = value.clone();
            }
            if let Some(value) = &variant.key {
                repository.key = value.clone();
            }
            if let Some(value) = &variant.key_sha256 {
                repository.key_sha256 = value.clone();
            }
        }
        repository.variants.clear();
        repository
    }
}

pub fn validate(recipe: &Recipe) -> Result<(), String> {
    let invalid = || t!("repository.invalid").into_owned();
    let repository = recipe.repository.as_ref().ok_or_else(invalid)?;
    if repository
        .targets
        .iter()
        .chain(repository.variants.keys())
        .any(|target| !crate::config::valid_target(target))
    {
        return Err(invalid());
    }
    if recipe.source != "repository"
        || recipe.binary_names().len() != 1
        || !recipe.binary_names()[0].ends_with("-repo")
        || recipe.pkgver.is_none()
        || !recipe.arch.iter().all(|arch| arch == "all")
    {
        return Err(invalid());
    }
    for candidate in std::iter::once(repository.clone()).chain(
        repository
            .variants
            .keys()
            .map(|suite| repository.resolved(suite)),
    ) {
        if !candidate.uri.starts_with("https://")
            || candidate.uri.len() < 9
            || candidate.uri.chars().any(|c| {
                c.is_whitespace() || c.is_control() || matches!(c, '\'' | '"' | '\\' | '#' | '?')
            })
            || candidate.key_sha256.len() != 64
            || !candidate.key_sha256.bytes().all(|c| c.is_ascii_hexdigit())
            || candidate.key.contains("..")
            || Path::new(&candidate.key).is_absolute()
            || !matches!(
                Path::new(&candidate.key)
                    .extension()
                    .and_then(|value| value.to_str()),
                Some("gpg" | "asc")
            )
        {
            return Err(invalid());
        }
        if candidate.suites.is_empty()
            || candidate
                .suites
                .iter()
                .any(|suite| !crate::config::valid_target(suite) && suite != "./")
            || candidate
                .components
                .iter()
                .chain(&candidate.architectures)
                .any(|s| !crate::config::valid_target(s))
            || candidate.suites.contains(&"./".into())
                && (!candidate.components.is_empty() || candidate.suites.len() != 1)
            || !candidate.suites.contains(&"./".into()) && candidate.components.is_empty()
            || candidate
                .pin_priority
                .is_some_and(|pin| pin == 0 || pin > 1000)
        {
            return Err(invalid());
        }
    }
    for package in &repository.packages {
        if !crate::dependencies::package_name(
            package
                .split_once(": ")
                .map_or(package.as_str(), |(name, _)| name),
        ) || package.chars().any(char::is_control)
        {
            return Err(invalid());
        }
    }
    Ok(())
}

pub fn write_tree(
    recipe_path: &Path,
    recipe: &Recipe,
    suite: &str,
    tree: &Path,
) -> Result<(), String> {
    validate(recipe)?;
    let repository = recipe
        .repository
        .as_ref()
        .expect("validated repository")
        .resolved(suite);
    if !repository.targets.is_empty() && !repository.targets.iter().any(|target| target == suite) {
        return Err(t!("repository.invalid").into_owned());
    }
    let name = &recipe.binary_names()[0];
    let parent = recipe_path
        .parent()
        .ok_or_else(|| t!("repository.invalid").into_owned())?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let key = parent
        .join(&repository.key)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !key.starts_with(&parent) {
        return Err(t!("repository.invalid").into_owned());
    }
    let key_bytes = fs::read(&key).map_err(|e| e.to_string())?;
    use sha2::{Digest, Sha256};
    if !format!("{:x}", Sha256::digest(&key_bytes)).eq_ignore_ascii_case(&repository.key_sha256) {
        return Err(t!("repository.invalid").into_owned());
    }
    let extension = key
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("gpg");
    let key_path = format!("/usr/share/keyrings/{name}.{extension}");
    let mut sources = format!(
        "Types: deb\nURIs: {}\nSuites: {}\nSigned-By: {key_path}\n",
        repository.uri,
        repository.suites.join(" ")
    );
    if !repository.components.is_empty() {
        sources.push_str(&format!(
            "Components: {}\n",
            repository.components.join(" ")
        ));
    }
    if !repository.architectures.is_empty() {
        sources.push_str(&format!(
            "Architectures: {}\n",
            repository.architectures.join(" ")
        ));
    }
    write(
        tree,
        &format!("etc/apt/sources.list.d/{name}.sources"),
        sources.as_bytes(),
    )?;
    write(tree, key_path.trim_start_matches('/'), &key_bytes)?;
    let mut manifest = format!("{}\n", repository.uri);
    for package in &repository.packages {
        manifest.push_str(package);
        manifest.push('\n');
    }
    write(
        tree,
        &format!("usr/share/debstall/apt-repositories/{name}.list"),
        manifest.as_bytes(),
    )?;
    if let Some(priority) = repository.pin_priority {
        let preference = repository
            .suites
            .iter()
            .map(|suite| {
                if suite == "./" {
                    format!(
                        "Package: *\nPin: origin {}\nPin-Priority: {priority}\n",
                        repository
                            .uri
                            .trim_start_matches("https://")
                            .split('/')
                            .next()
                            .unwrap()
                    )
                } else {
                    format!("Package: *\nPin: release n={suite}\nPin-Priority: {priority}\n")
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        write(
            tree,
            &format!("etc/apt/preferences.d/{name}.pref"),
            preference.as_bytes(),
        )?;
    }
    Ok(())
}

pub fn prepare(
    path: &Path,
    recipe: &Recipe,
    suite: &str,
    destination: &Path,
) -> Result<GeneratedPackaging, String> {
    let inputs = crate::sources::snapshot_recipe(path, recipe, destination)?;
    prepare_with_inputs(path, recipe, suite, destination, &inputs)
}

pub(crate) fn prepare_with_inputs(
    path: &Path,
    recipe: &Recipe,
    suite: &str,
    destination: &Path,
    inputs: &[crate::sources::InputRecord],
) -> Result<GeneratedPackaging, String> {
    use std::os::unix::fs::PermissionsExt;
    let name = &recipe.binary_names()[0];
    let source = &recipe.pkgname;
    let version = recipe.generated_version(
        recipe
            .pkgver
            .as_deref()
            .ok_or_else(|| t!("repository.invalid").into_owned())?,
    );
    let debian = destination.join("source/debian");
    let payload = debian.join("payload");
    write_tree(path, recipe, suite, &payload)?;
    let mut control = format!(
        "Source: {source}\nSection: admin\nPriority: optional\nMaintainer: {}\nBuild-Depends: debhelper-compat (= 13)\nRules-Requires-Root: no\n\nPackage: {name}\nArchitecture: all\nDepends: ${{misc:Depends}}\nXB-X-Debstall-Kind: repository\n",
        recipe
            .maintainer
            .first()
            .map_or("Debstall Builder <debstall@localhost>", String::as_str)
    );
    control.push_str("XB-X-Debstall-Engine: makedebpkg-rs\n");
    let mut dependencies = vec!["${misc:Depends}".to_string(), "ca-certificates".into()];
    for relation in &recipe.depends {
        dependencies.push(crate::dependencies::Relation::parse("depends", relation)?.to_string());
    }
    control = control.replace(
        "Depends: ${misc:Depends}\n",
        &format!("Depends: {}\n", dependencies.join(", ")),
    );
    for (field, values) in [
        ("Provides", &recipe.provides),
        ("Conflicts", &recipe.conflicts),
        ("Breaks", &recipe.breaks),
        ("Replaces", &recipe.replaces),
        ("Recommends", &recipe.recommends),
        ("Suggests", &recipe.suggests),
        ("Enhances", &recipe.enhances),
    ] {
        if !values.is_empty() {
            control.push_str(&format!(
                "{field}: {}\n",
                values
                    .iter()
                    .map(
                        |value| crate::dependencies::Relation::parse(&field.to_lowercase(), value)
                            .map(|r| r.to_string())
                    )
                    .collect::<Result<Vec<_>, _>>()?
                    .join(", ")
            ));
        }
    }
    let description = recipe.pkgdesc.as_deref().unwrap_or(name);
    let description = if description.contains('\n') {
        description.to_string()
    } else {
        format!(
            "{description}\nInstalls APT repository configuration and its scoped signing key.\nRepository preferences, when declared, are installed with the configuration."
        )
    };
    control.push_str(&format!(
        "Description: {}\n",
        crate::packaging::description_value(&description).replace('\n', "\n ")
    ));
    write(&debian, "control", control.as_bytes())?;
    write(&debian, "source/format", b"3.0 (quilt)\n")?;
    // A stable non-ancient epoch keeps generated data packages reproducible.
    write(&debian, "changelog", format!("{source} ({version}) {suite}; urgency=medium\n\n  * Package repository configuration from a debscript.\n\n -- {}  Sat, 01 Jan 2000 00:00:00 +0000\n", recipe.maintainer.first().map_or("Debstall Builder <debstall@localhost>", String::as_str)).as_bytes())?;
    write(&debian, "copyright", b"Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/\nUpstream-Name: Repository configuration\nCopyright: 2026 Debstall contributors\nLicense: GPL-3+\n See /usr/share/common-licenses/GPL-3 for the full license.\n")?;
    write(&debian, "rules", format!("#!/usr/bin/make -f\nexport SOURCE_DATE_EPOCH = 946684800\n%:\n\tdh $@\noverride_dh_auto_configure:\noverride_dh_auto_clean:\noverride_dh_auto_build:\noverride_dh_auto_test:\noverride_dh_auto_install:\n\tmkdir -p debian/{name}\n\tcp -a debian/payload/. debian/{name}/\n").as_bytes())?;
    fs::set_permissions(debian.join("rules"), fs::Permissions::from_mode(0o755))
        .map_err(|e| e.to_string())?;
    let mut overrides = format!(
        "# Explicit repository configuration is the purpose of this package.\n{name}: package-installs-apt-sources [etc/apt/sources.list.d/{name}.sources]\n"
    );
    if recipe
        .repository
        .as_ref()
        .and_then(|repository| repository.pin_priority)
        .is_some()
    {
        overrides.push_str(&format!(
            "# Only the preferences declared by this repository recipe are installed.\n{name}: package-installs-apt-preferences [etc/apt/preferences.d/{name}.pref]\n"
        ));
    }
    write(
        &debian,
        &format!("{name}.lintian-overrides"),
        overrides.as_bytes(),
    )?;
    crate::maintscripts::install(recipe, destination, inputs, &debian)?;
    Ok(GeneratedPackaging {
        directory: debian,
        source_name: source.clone(),
        version,
        architecture: "all".into(),
        binaries: vec![name.clone()],
        optional_binaries: Vec::new(),
        discover_binaries: false,
        binary_architectures: Default::default(),
    })
}

fn write(tree: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    let path = tree.join(name);
    fs::create_dir_all(path.parent().expect("file parent")).map_err(|e| e.to_string())?;
    fs::write(path, bytes).map_err(|e| e.to_string())
}
