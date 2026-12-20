// SPDX-License-Identifier: GPL-3.0-or-later

//! Repackage a native Debian artifact, retaining its original payload metadata.

use crate::{debscript::Recipe, packaging::GeneratedPackaging};
use rust_i18n::t;
use std::{fs, path::Path, process::Command};

pub(super) fn repack(
    source: &Path,
    recipe: &Recipe,
    packaging: &GeneratedPackaging,
    target: &str,
) -> Result<(), String> {
    let architecture = if packaging.architecture == "all" {
        "all"
    } else {
        target
    };
    let name = &packaging.binaries[0];
    let input = source.join("debian/artifact.input");
    let tree = source.join("debian/repack-tree");
    let output =
        crate::process::output(Command::new("dpkg-deb").arg("--field").arg(&input).args([
            "Package",
            "Version",
            "Architecture",
        ]))?;
    if !output.status.success() {
        return Err(t!("artifact.deb_metadata").into_owned());
    }
    let fields = crate::sources_debian::fields(
        std::str::from_utf8(&output.stdout).map_err(|error| error.to_string())?,
    )?;
    let actual_version = fields
        .get("Version")
        .ok_or_else(|| t!("artifact.deb_metadata").into_owned())?;
    let upstream = recipe.version_with_epoch(recipe.pkgver.as_deref().expect("validated version"));
    if fields.get("Package") != Some(name)
        || fields.get("Architecture").map(String::as_str) != Some(architecture)
        || !Command::new("dpkg")
            .args(["--compare-versions", actual_version, "eq", &upstream])
            .status()
            .map_err(|error| error.to_string())?
            .success()
    {
        return Err(t!("artifact.deb_metadata").into_owned());
    }
    // Preserve fakeroot's ownership database across the native extraction and
    // rebuild. Editing control in place also preserves its inode.
    let state = tempfile::NamedTempFile::new_in(source).map_err(|error| error.to_string())?;
    crate::engine::checked(
        Command::new("fakeroot")
            .arg("-s")
            .arg(state.path())
            .args(["--", "dpkg-deb", "--raw-extract"])
            .arg(&input)
            .arg(&tree),
    )?;
    let path = tree.join("DEBIAN/control");
    // Independent-architecture packages may be rebuilt in several target
    // chroots. Use their upstream control timestamp for identical archives.
    let timestamp = if architecture == "all" {
        Some(
            fs::metadata(&path)
                .and_then(|metadata| metadata.modified())
                .map_err(|error| error.to_string())?
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        )
    } else {
        None
    };
    let original = fs::read_to_string(&path).map_err(|error| error.to_string())?;
    let generated =
        fs::read_to_string(source.join("debian/control")).map_err(|error| error.to_string())?;
    fs::write(
        &path,
        merge_control(&original, &generated, recipe, packaging)?,
    )
    .map_err(|error| error.to_string())?;
    let version = packaging
        .version
        .split_once(':')
        .map_or(packaging.version.as_str(), |(_, version)| version);
    let output = source
        .parent()
        .expect("source parent")
        .join(format!("{name}_{version}_{architecture}.deb"));
    let mut command = Command::new("fakeroot");
    command.arg("-i").arg(state.path()).args(["--", "dpkg-deb"]);
    if let Some(timestamp) = timestamp {
        command
            .env("SOURCE_DATE_EPOCH", timestamp.to_string())
            .arg("--threads-max=1");
    }
    crate::engine::checked(command.arg("--build").arg(&tree).arg(output))
}

/// Keep unmodified fields and continuation lines, including unknown fields.
fn parse_control(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut fields: Vec<(String, String)> = Vec::new();
    for line in text.trim_end_matches(['\r', '\n']).lines() {
        if line.starts_with([' ', '\t']) {
            let (_, value) = fields
                .last_mut()
                .ok_or_else(|| t!("artifact.deb_metadata").into_owned())?;
            value.push('\n');
            value.push_str(line);
        } else {
            let (key, value) = line
                .split_once(':')
                .ok_or_else(|| t!("artifact.deb_metadata").into_owned())?;
            if key.is_empty()
                || fields
                    .iter()
                    .any(|(existing, _)| existing.eq_ignore_ascii_case(key))
            {
                return Err(t!("artifact.deb_metadata").into_owned());
            }
            fields.push((key.into(), value.trim_start().into()));
        }
    }
    Ok(fields)
}

fn get<'a>(fields: &'a [(String, String)], name: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn set(fields: &mut Vec<(String, String)>, name: &str, value: &str) {
    if let Some((_, previous)) = fields
        .iter_mut()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
    {
        *previous = value.into();
    } else {
        fields.push((name.into(), value.into()));
    }
}

fn merge_control(
    original: &str,
    generated: &str,
    recipe: &Recipe,
    packaging: &GeneratedPackaging,
) -> Result<String, String> {
    let mut original = parse_control(original)?;
    let (source, binary) = generated
        .split_once("\n\n")
        .ok_or_else(|| t!("artifact.deb_metadata").into_owned())?;
    let source = parse_control(source)?;
    let binary = parse_control(binary)?;
    set(&mut original, "Version", &packaging.version);
    set(&mut original, "Source", &packaging.source_name);
    for (enabled, fields, name) in [
        (recipe.pkgdesc.is_some(), &binary, "Description"),
        (!recipe.maintainer.is_empty(), &source, "Maintainer"),
        (recipe.url.is_some(), &source, "Homepage"),
    ] {
        if enabled {
            let value =
                get(fields, name).ok_or_else(|| t!("artifact.deb_metadata").into_owned())?;
            set(&mut original, name, value);
        }
    }
    for key in [
        "Depends",
        "Pre-Depends",
        "Provides",
        "Conflicts",
        "Breaks",
        "Replaces",
        "Recommends",
        "Suggests",
        "Enhances",
    ] {
        let additions: Vec<_> = get(&binary, key)
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|value| {
                !(value.is_empty() || value.starts_with("${") && value.ends_with(":Depends}"))
            })
            .collect();
        if additions.is_empty() {
            continue;
        }
        let mut relations = Vec::new();
        for value in get(&original, key)
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .chain(additions)
        {
            if !value.is_empty() && !relations.contains(&value) {
                relations.push(value);
            }
        }
        let value = relations.join(", ");
        set(&mut original, key, &value);
    }
    for (key, value) in binary {
        if key.to_ascii_lowercase().starts_with("xb-x-debstall-") {
            set(&mut original, &key[3..], &value);
        }
    }
    Ok(original
        .into_iter()
        .map(|(key, value)| format!("{key}: {value}\n"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_merge_preserves_unknown_fields_and_applies_explicit_overrides() {
        let recipe = Recipe::parse(Path::new("probe.debscript"), "pkgname='probe'\ntype='deb'\nsource='probe.deb'\npkgver='1'\npkgdesc='New description'\nmaintainer=['New Maintainer <new@example.org>']\nurl='https://example.org'").unwrap();
        let package = GeneratedPackaging {
            directory: "debian".into(),
            source_name: "probe".into(),
            version: "1+makedebpkg1".into(),
            architecture: "any".into(),
            binaries: vec!["probe".into()],
            optional_binaries: vec![],
            discover_binaries: false,
            binary_architectures: Default::default(),
        };
        let original = "Package: probe\nVersion: 1\nArchitecture: amd64\nMaintainer: Old Maintainer <old@example.org>\nDescription: Old description\n Extra line\nDepends: libc6,\n shared (>= 1)\nX-Unknown-Field: original\n  indented continuation\n";
        let generated = "Source: probe\nMaintainer: New Maintainer <new@example.org>\nHomepage: https://example.org\n\nPackage: probe\nDepends: ${misc:Depends}, shared (>= 1), new-dependency\nDescription: New description\n New extra line\nXB-X-Debstall-Required-Repositories: repo\n";
        let merged = merge_control(original, generated, &recipe, &package).unwrap();
        for field in [
            "Version: 1+makedebpkg1\n",
            "Source: probe\n",
            "Description: New description\n New extra line\n",
            "Maintainer: New Maintainer <new@example.org>\n",
            "Homepage: https://example.org\n",
            "Depends: libc6, shared (>= 1), new-dependency\n",
            "X-Unknown-Field: original\n  indented continuation\n",
            "X-Debstall-Required-Repositories: repo\n",
        ] {
            assert!(merged.contains(field), "{merged}");
        }
        assert!(!merged.contains("${misc:Depends}"));
    }
}
