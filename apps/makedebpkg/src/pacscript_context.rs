// SPDX-License-Identifier: GPL-3.0-or-later

//! Resolve Debian-only PAC variants before planning or executing a target.

use crate::{
    debscript::Recipe,
    pacscript::{Program, Value, values},
};
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

type Variables = BTreeMap<String, Value>;
pub(crate) const ARRAYS: &[&str] = &[
    "source",
    "sha256sums",
    "sha512sums",
    "depends",
    "makedepends",
    "checkdepends",
    "optdepends",
    "provides",
    "conflicts",
    "makeconflicts",
    "checkconflicts",
    "breaks",
    "replaces",
    "recommends",
    "suggests",
    "enhances",
    "license",
    "repology",
    "backup",
    "custom_fields",
    "nosubmodules",
    "noextract",
    "private_libdirs",
];
pub(crate) const SCALARS: &[&str] = &["gives", "pkgdesc", "url", "priority", "autodepends"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Resolved {
    pub suite: String,
    pub architecture: String,
    pub variables: Variables,
    pub packages: BTreeMap<String, Variables>,
}

pub(crate) fn debian_architecture(architecture: &str) -> &str {
    match architecture {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "i686" => "i386",
        "armv7h" => "armhf",
        _ => architecture,
    }
}

pub(crate) fn source_suffixes(architecture: Option<&str>, suite: Option<&str>) -> Vec<String> {
    let mut suffixes = Vec::new();
    let architectures = architecture
        .map(|architecture| {
            let alias = match architecture {
                "amd64" => "x86_64",
                "arm64" => "aarch64",
                "i386" => "i686",
                "armhf" => "armv7h",
                _ => architecture,
            };
            if alias == architecture {
                vec![architecture]
            } else {
                vec![alias, architecture]
            }
        })
        .unwrap_or_default();
    for arch in &architectures {
        suffixes.push(format!("_{arch}"));
    }
    if let Some(suite) = suite {
        suffixes.extend(["_debian".into(), format!("_{suite}")]);
        for prefix in ["debian", suite] {
            for arch in &architectures {
                suffixes.push(format!("_{prefix}_{arch}"));
            }
        }
    }
    suffixes
}

fn variables(raw: &Variables, architecture: &str, suite: &str) -> Result<Variables, String> {
    let mut resolved = raw.clone();
    let suffixes = source_suffixes(Some(architecture), Some(suite));
    for key in ARRAYS.iter().chain(SCALARS) {
        if ["source", "sha256sums", "sha512sums"].contains(key) {
            resolved.retain(|name, _| name != *key && !name.starts_with(&format!("{key}_")));
            continue;
        }
        let mut value = raw.get(*key).cloned();
        for suffix in &suffixes {
            if let Some(extra) = raw.get(&format!("{key}{suffix}")) {
                if ARRAYS.contains(key) {
                    let mut joined = value.as_ref().map(Value::values).unwrap_or_default();
                    joined.extend(extra.values());
                    value = Some(Value::Array(joined));
                } else {
                    value = Some(extra.clone());
                }
            }
        }
        resolved.retain(|name, _| !name.starts_with(&format!("{key}_")));
        if let Some(value) = value {
            resolved.insert((*key).into(), value);
        }
    }
    let sources = crate::pacscript::select_sources(raw, Some(architecture), Some(suite))?;
    let has_field = |field: &str| {
        raw.contains_key(field)
            || suffixes
                .iter()
                .any(|suffix| raw.contains_key(&format!("{field}{suffix}")))
    };
    if !sources.is_empty() || has_field("source") {
        resolved.insert(
            "source".into(),
            Value::Array(sources.iter().map(|(source, _)| source.clone()).collect()),
        );
        for (field, sha512) in [("sha256sums", false), ("sha512sums", true)] {
            let sums: Vec<_> = sources
                .iter()
                .map(|(_, sums)| if sha512 { &sums.sha512 } else { &sums.sha256 })
                .collect();
            if sums.iter().any(|sum| sum.is_some()) || sources.is_empty() && has_field(field) {
                resolved.insert(
                    field.into(),
                    Value::Array(
                        sums.into_iter()
                            .map(|sum| sum.clone().unwrap_or_else(|| "SKIP".into()))
                            .collect(),
                    ),
                );
            }
        }
    }
    Ok(resolved)
}

pub(crate) fn resolve(recipe: &Recipe, suite: &str, architecture: &str) -> Result<Recipe, String> {
    let Some(program) = &recipe.pacscript else {
        return Ok(recipe.clone());
    };
    check_compatibility(&program.variables, suite)?;
    let resolved = Resolved {
        suite: suite.into(),
        architecture: architecture.into(),
        variables: variables(&program.variables, architecture, suite)?,
        packages: program
            .packages
            .iter()
            .map(|(name, raw)| Ok((name.clone(), variables(raw, architecture, suite)?)))
            .collect::<Result<_, String>>()?,
    };
    let mut program = program.clone();
    program.resolved = Some(resolved);
    crate::pacscript::model(program)
}

pub(crate) fn known_variant(name: &str) -> bool {
    ARRAYS
        .iter()
        .chain(SCALARS)
        .any(|key| name.starts_with(&format!("{key}_")))
}

fn selector_parts(selector: &str) -> Result<(&str, &str), String> {
    let (distribution, release) = selector.split_once(':').unwrap_or((selector, "*"));
    if distribution.is_empty()
        || release.is_empty()
        || distribution == "*" && release == "*"
        || selector
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(t!("pacscript.selector", value = selector).into_owned());
    }
    Ok((distribution, release))
}

pub(crate) fn validate_selectors(program: &Program) -> Result<(), String> {
    for name in ["compatible", "incompatible"] {
        for selector in values(&program.variables, name) {
            selector_parts(&selector)?;
        }
    }
    let compatible = values(&program.variables, "compatible");
    if !compatible.is_empty()
        && !compatible.iter().any(|selector| {
            selector_parts(selector).is_ok_and(|(distribution, _)| glob(distribution, "debian"))
        })
    {
        return Err(t!("pacscript.no_debian").into_owned());
    }
    Ok(())
}

pub(crate) fn check_compatibility(raw: &Variables, suite: &str) -> Result<(), String> {
    let aliases = match suite {
        "buster" => vec![suite, "10"],
        "bullseye" => vec![suite, "11"],
        "bookworm" => vec![suite, "12"],
        "trixie" => vec![suite, "13"],
        "forky" => vec![suite, "14"],
        _ => vec![suite],
    };
    let matches = |selector: &str| -> Result<bool, String> {
        let (distribution, release) = selector_parts(selector)?;
        Ok(glob(distribution, "debian") && aliases.iter().any(|value| glob(release, value)))
    };
    let compatible = values(raw, "compatible");
    let allowed = compatible.is_empty()
        || compatible
            .iter()
            .map(|s| matches(s))
            .collect::<Result<Vec<_>, _>>()?
            .iter()
            .any(|m| *m);
    let denied = values(raw, "incompatible")
        .iter()
        .map(|s| matches(s))
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .any(|m| *m);
    if !allowed || denied {
        return Err(t!("pacscript.incompatible", suite = suite).into_owned());
    }
    Ok(())
}

// A deterministic glob matcher; it never consults host files or invokes Bash.
pub(crate) fn glob(pattern: &str, text: &str) -> bool {
    fn walk(p: &[char], s: &[char], memo: &mut BTreeMap<(usize, usize), bool>) -> bool {
        let key = (p.len(), s.len());
        if let Some(result) = memo.get(&key) {
            return *result;
        }
        let result = match p.first() {
            None => s.is_empty(),
            Some('*') => walk(&p[1..], s, memo) || !s.is_empty() && walk(p, &s[1..], memo),
            Some('?') => !s.is_empty() && walk(&p[1..], &s[1..], memo),
            Some('[') if !s.is_empty() => {
                if let Some(end) = p.iter().position(|c| *c == ']') {
                    let mut set = &p[1..end];
                    let invert = matches!(set.first(), Some('!' | '^'));
                    if invert {
                        set = &set[1..];
                    }
                    let mut found = false;
                    let mut index = 0;
                    while index < set.len() {
                        if index + 2 < set.len() && set[index + 1] == '-' {
                            found |= set[index] <= s[0] && s[0] <= set[index + 2];
                            index += 3;
                        } else {
                            found |= set[index] == s[0];
                            index += 1;
                        }
                    }
                    (found != invert) && walk(&p[end + 1..], &s[1..], memo)
                } else {
                    false
                }
            }
            Some(c) => !s.is_empty() && *c == s[0] && walk(&p[1..], &s[1..], memo),
        };
        memo.insert(key, result);
        result
    }
    walk(
        &pattern.chars().collect::<Vec<_>>(),
        &text.chars().collect::<Vec<_>>(),
        &mut BTreeMap::new(),
    )
}

pub(crate) fn inferred_suite(program: &Program) -> Option<String> {
    if values(&program.variables, "compatible")
        .iter()
        .any(|value| value == "debian" || value == "debian:*" || value.starts_with("*:"))
    {
        return None;
    }
    let selectors: Vec<_> = values(&program.variables, "compatible")
        .into_iter()
        .filter(|s| s.starts_with("debian:"))
        .collect();
    if selectors.len() != 1 {
        return None;
    }
    let suite = selectors[0].strip_prefix("debian:")?;
    if suite.contains(['*', '?', '[']) {
        return None;
    }
    Some(
        match suite {
            "10" => "buster",
            "11" => "bullseye",
            "12" => "bookworm",
            "13" => "trixie",
            "14" => "forky",
            _ => suite,
        }
        .into(),
    )
}

pub(crate) fn custom_fields(raw: &Variables) -> Result<BTreeMap<String, String>, String> {
    let mut fields = BTreeMap::new();
    const RESERVED: &[&str] = &[
        "depends",
        "package",
        "version",
        "architecture",
        "section",
        "priority",
        "essential",
        "source",
        "vcs-git",
        "build-depends",
        "build-depends-arch",
        "build-depends-indep",
        "build-conflicts",
        "build-conflicts-arch",
        "build-conflicts-indep",
        "provides",
        "conflicts",
        "breaks",
        "enhances",
        "recommends",
        "suggests",
        "replaces",
        "homepage",
        "license",
        "maintainer",
        "uploaders",
        "description",
        "installed-size",
        "pre-depends",
        "built-using",
        "package-type",
        "auto-built-package",
        "standards-version",
        "rules-requires-root",
        "testsuite",
        "testsuite-triggers",
        "vcs-browser",
        "vcs-svn",
        "vcs-hg",
        "vcs-bzr",
        "vcs-cvs",
        "vcs-darcs",
        "vcs-arch",
        "binary",
        "binary-only",
        "built-for-profiles",
        "build-profiles",
        "build-essential",
        "protected",
        "static-built-using",
        "package-list",
        "checksums-sha256",
        "files",
        "format",
        "directory",
        "subarchitecture",
        "kernel-version",
        "installer-menu-item",
    ];
    for entry in values(raw, "custom_fields") {
        let (name, value) = entry
            .split_once(':')
            .ok_or_else(|| t!("pacscript.custom_field", value = entry).into_owned())?;
        let lower = name.to_ascii_lowercase();
        let valid = name.split('-').all(|part| {
            !part.is_empty()
                && part.as_bytes()[0].is_ascii_uppercase()
                && part[1..].bytes().all(|c| c.is_ascii_lowercase())
        });
        if !valid
            || RESERVED.contains(&lower.as_str())
            || lower == "multi-arch" && !matches!(value.trim(), "same" | "no")
            || lower.starts_with("x-debstall-")
            || lower.starts_with("xb-")
            || value.trim().is_empty()
            || value.chars().any(|c| c.is_control() && c != '\n')
            || fields
                .keys()
                .any(|key: &String| key.eq_ignore_ascii_case(name))
        {
            return Err(t!("pacscript.custom_field", value = entry).into_owned());
        }
        let value = value
            .trim()
            .lines()
            .map(|line| {
                if line.trim().is_empty() {
                    "."
                } else {
                    line.trim()
                }
            })
            .collect::<Vec<_>>()
            .join("\n ");
        fields.insert(name.into(), value);
    }
    Ok(fields)
}

pub(crate) fn coinstallable(raw: &Variables) -> Result<Option<bool>, String> {
    Ok(custom_fields(raw)?
        .get("Multi-Arch")
        .map(|value| value == "same"))
}

pub(crate) fn validate_kernel(raw: &Variables) -> Result<(), String> {
    if let Some(value) = crate::pacscript::scalar(raw, "limit_kver") {
        let relation =
            crate::dependencies::Relation::parse("limit_kver", &format!("kernel{value}"))?;
        if relation.alternatives.len() != 1 || relation.alternatives[0].constraint.is_none() {
            return Err(t!("pacscript.kernel_constraint").into_owned());
        }
    }
    Ok(())
}

pub(crate) fn check_kernel(root: &std::path::Path, program: &Program) -> Result<(), String> {
    let Some(value) = crate::pacscript::scalar(program.globals(), "limit_kver") else {
        return Ok(());
    };
    validate_kernel(program.globals())?;
    let relation = crate::dependencies::Relation::parse("limit_kver", &format!("kernel{value}"))?;
    let (operator, version) = relation.alternatives[0].constraint.as_ref().unwrap();
    let kernel = crate::engine::target(root, "/usr/bin/uname")
        .arg("-r")
        .stdout(std::process::Stdio::piped())
        .output()
        .map_err(|e| e.to_string())?;
    if !kernel.status.success() {
        return Err(t!("pacscript.kernel_constraint").into_owned());
    }
    let kernel = String::from_utf8(kernel.stdout).map_err(|e| e.to_string())?;
    let status = crate::engine::target(root, "/usr/bin/dpkg")
        .args([
            "--compare-versions",
            kernel.trim(),
            &operator.to_string(),
            version,
        ])
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(t!(
            "pacscript.kernel_incompatible",
            kernel = kernel.trim(),
            constraint = value
        )
        .into_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_fields_and_build_conflicts_reach_native_control_without_injection() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("probe.pacscript");
        let source = r#"pkgname=probe
pkgver=1
makeconflicts=('obsolete-build>=2')
checkconflicts=(obsolete-test)
custom_fields=('Banana: portable value' 'Multi-Arch: same')
package() {
    checkconflicts+=(extra-test)
    custom_fields+=('Build-Note: first line

second line')
    url=https://example.org/package
    :
}
"#;
        std::fs::write(&path, source).unwrap();
        let recipe = crate::pacscript::translate(&path, source).unwrap();
        let recipe = resolve(&recipe, "trixie", "amd64").unwrap();
        assert_eq!(recipe.package["probe"].coinstallable, Some(true));
        let destination = root.path().join("prepared");
        let cache = crate::cache::Cache::new(root.path().join("cache"));
        crate::build::pacscript::prepare(
            &path,
            &recipe,
            &destination,
            "trixie",
            "amd64",
            &cache,
            &crate::cache::CachePolicy::default(),
        )
        .unwrap();
        let control = std::fs::read_to_string(destination.join("source/debian/control")).unwrap();
        assert!(
            control.contains("Build-Conflicts: extra-test, obsolete-build (>= 2), obsolete-test\n"),
            "{control}"
        );
        assert!(control.contains("XB-Banana: portable value\n"));
        assert_eq!(control.matches("Multi-Arch: same\n").count(), 1);
        assert!(!control.contains("XB-Multi-Arch"));
        assert!(control.contains("XB-Build-Note: first line\n .\n second line\n"));
        assert!(control.contains("Homepage: https://example.org/package\n"));
        let runner =
            std::fs::read_to_string(destination.join("source/debian/pacscript-build.bash"))
                .unwrap();
        assert!(!runner.contains("custom_fields+=("));
        assert!(
            runner.contains(
                "custom_fields=('Banana: portable value' 'Multi-Arch: same' 'Build-Note:"
            )
        );
        for field in [
            "Depends: injected",
            "Standards-Version: injected",
            "Bad2: injected",
            "lowercase: value",
            "Banana: value\rHeader: injection",
        ] {
            let raw = BTreeMap::from([("custom_fields".into(), Value::Array(vec![field.into()]))]);
            assert!(custom_fields(&raw).is_err(), "{field}");
        }
    }

    #[test]
    fn multiarch_translation_resolves_targets_and_split_outputs() {
        let source = r#"pkgname=(probe probe-data)
pkgver=1
arch=(amd64 i386)
custom_fields_i386=('Multi-Arch: same')
package_probe() { :; }
package_probe-data() {
    arch=(all)
    custom_fields_i386=('Multi-Arch: no')
    :
}
"#;
        let recipe =
            crate::pacscript::translate(std::path::Path::new("probe.pacscript"), source).unwrap();
        let native = resolve(&recipe, "trixie", "amd64").unwrap();
        assert_eq!(native.package["probe"].coinstallable, None);
        let foreign = resolve(&recipe, "trixie", "i386").unwrap();
        assert_eq!(foreign.package["probe"].coinstallable, Some(true));
        assert_eq!(foreign.package["probe-data"].coinstallable, Some(false));
    }

    #[test]
    fn unsupported_multiarch_declarations_and_legacy_pac_fields_are_rejected() {
        let path = std::path::Path::new("probe.pacscript");
        for field in [
            "coinstallable=true",
            "coinstallable=false",
            "coinstallable_i386=true",
            "coinstallable_ubuntu=true",
            "coinstallable_files=('usr/share/probe/exact')",
            "coinstallable_files_i386=('usr/share/probe/exact')",
            "coinstallable_files_ubuntu=('usr/share/probe/exact')",
            "custom_fields=('Multi-Arch: foreign')",
            "custom_fields=('Multi-Arch: allowed')",
            "custom_fields=('Multi-Arch: same' 'Multi-Arch: no')",
            "custom_fields=('Multi-Arch: same'); arch=(all)",
        ] {
            for source in [
                format!("pkgname=probe\npkgver=1\n{field}\npackage() {{ :; }}\n"),
                format!("pkgname=probe\npkgver=1\npackage() {{\n{field}\n:;\n}}\n"),
            ] {
                assert!(
                    crate::pacscript::translate(path, &source).is_err(),
                    "{source}"
                );
            }
        }
    }

    #[test]
    fn selectors_match_numeric_aliases_and_exclusions_override_compatibility() {
        let program = crate::pacscript::parse(
            "compatible=('debian:1[23]' 'ubuntu:noble')\nincompatible=('debian:book*')\n",
        )
        .unwrap();
        validate_selectors(&program).unwrap();
        assert!(check_compatibility(&program.variables, "trixie").is_ok());
        assert!(check_compatibility(&program.variables, "bookworm").is_err());
        assert!(check_compatibility(&program.variables, "sid").is_err());
    }
}
