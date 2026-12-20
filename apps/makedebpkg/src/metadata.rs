// SPDX-License-Identifier: GPL-3.0-or-later

//! Data-only bridges for the existing Bash client and catalog index format.

use crate::debscript::Recipe;
use std::path::Path;

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub fn shell(recipe: &Recipe) -> String {
    let names = recipe.binary_names();
    let optional_names = recipe.optional_names();
    let groups = optional_group_entries(recipe);
    let base = recipe.pkgname.as_str();
    let mut output = String::new();
    let nproc_limit = recipe
        .nproc_limit
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or_default();
    let epoch = recipe
        .epoch
        .map(|epoch| epoch.to_string())
        .unwrap_or_default();
    for (name, value) in [
        ("debscript_pkgbase", base),
        ("pkgname", base),
        ("pkgbase", base),
        (
            "debscript_automatic_packages",
            if recipe.automatic_packages() {
                "true"
            } else {
                "false"
            },
        ),
        ("nproc_limit", nproc_limit.as_str()),
        ("debscript_source", &recipe.source),
        ("debscript_from", recipe.from.as_deref().unwrap_or("")),
        ("debscript_branch", recipe.branch.as_deref().unwrap_or("")),
        ("debscript_tag", recipe.tag.as_deref().unwrap_or("")),
        (
            "debscript_buildsystem",
            recipe.buildsystem.as_deref().unwrap_or(""),
        ),
        ("debscript_type", recipe.kind.as_deref().unwrap_or("")),
        (
            "debscript_target",
            recipe.target.as_deref().unwrap_or("all"),
        ),
        (
            "debscript_sourcedir",
            recipe.sourcedir.as_deref().unwrap_or("."),
        ),
        ("pkgver", recipe.pkgver.as_deref().unwrap_or("")),
        ("epoch", epoch.as_str()),
        ("pkgrel", recipe.pkgrel.as_deref().unwrap_or("1")),
        ("pkgdesc", recipe.pkgdesc.as_deref().unwrap_or("")),
        ("url", recipe.url.as_deref().unwrap_or("")),
        (
            "debscript_dkms_name",
            recipe.dkms_name.as_deref().unwrap_or(""),
        ),
        (
            "debscript_dkms_config",
            recipe.dkms_config.as_deref().unwrap_or(""),
        ),
    ] {
        output.push_str(&format!("{name}={}\n", quote(value)));
    }
    for (name, values) in [
        ("debscript_pkgnames", names.as_slice()),
        ("debian_runtime", recipe.primary_packages()),
        ("debscript_optional_pkgnames", &optional_names),
        ("debscript_optional_groups", &groups),
        ("debscript_arch", &recipe.arch),
        ("debian_source_patches", &recipe.patches),
        ("extramakedepends", &recipe.extramakedepends),
        ("extradepends", &recipe.extradepends),
        ("prepare", &recipe.overrides.prepare),
        ("configure", &recipe.overrides.configure),
        ("build", &recipe.overrides.build),
        ("install", &recipe.overrides.install),
        ("makedepends", &recipe.makedepends),
        ("dh_libdir", &recipe.dh_libdir),
        ("depends", &recipe.depends),
        ("license", &recipe.license),
        ("maintainer", &recipe.maintainer),
        ("repology", &recipe.repology),
        ("provides", &recipe.provides),
        ("conflicts", &recipe.conflicts),
        ("breaks", &recipe.breaks),
        ("replaces", &recipe.replaces),
        ("recommends", &recipe.recommends),
        ("suggests", &recipe.suggests),
        ("enhances", &recipe.enhances),
        ("debscript_files", &recipe.files),
        ("debscript_folders", &recipe.folders),
        ("debscript_local_files", &recipe.local_files),
        ("debscript_dkms_sources", &recipe.dkms_sources),
    ] {
        output.push_str(&format!(
            "{name}=({})\n",
            values
                .iter()
                .map(|value| quote(value))
                .collect::<Vec<_>>()
                .join(" ")
        ));
    }
    output.push_str(&format!(
        "debian_backports={}\nclean_build_on_disk={}\n",
        recipe.debian_backports, recipe.clean_build_on_disk
    ));
    output
}

pub fn candidate(path: &Path, recipe: &Recipe) -> String {
    let names = if recipe.automatic_packages() {
        crate::sources_debian::local_binary_names(path, recipe).unwrap_or_else(|| {
            let mut names = vec![recipe.pkgname.clone()];
            names.extend(
                recipe
                    .binary_names()
                    .into_iter()
                    .filter(|name| name != &recipe.pkgname),
            );
            names
        })
    } else {
        recipe.binary_names()
    };
    let base = recipe.pkgname.as_str();
    let kind = if recipe.kind.as_deref() == Some("repository") {
        "repository"
    } else {
        "recipe"
    };
    let architecture = recipe
        .repository
        .as_ref()
        .map(|repository| &repository.architectures)
        .filter(|architectures| !architectures.is_empty())
        .unwrap_or(&recipe.arch)
        .join(",");
    let upstream = recipe
        .pkgver
        .as_deref()
        .filter(|version| crate::dependencies::valid_version(version))
        .or_else(|| {
            recipe
                .tag
                .as_deref()
                .or(recipe.release.as_deref())
                .map(|value| value.trim_start_matches('v'))
                .filter(|version| crate::dependencies::valid_version(version))
        });
    let version = upstream
        .map(|version| recipe.generated_version(version))
        .unwrap_or_default();
    let source = if recipe.from.as_deref() == Some("git") || recipe.artifact_type() {
        base
    } else {
        &recipe.source
    };
    let description = recipe
        .pkgdesc
        .as_deref()
        .unwrap_or("")
        .replace(['\n', '\r', '\t'], " ")
        .replace('|', "/");
    let target = recipe
        .repository
        .as_ref()
        .filter(|repository| !repository.targets.is_empty())
        .map(|repository| {
            repository
                .targets
                .iter()
                .map(|target| format!("debian:{target}"))
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_else(|| recipe.target.as_deref().unwrap_or("all").to_string());
    let outputs = names
        .iter()
        .map(|name| {
            if recipe
                .package
                .get(name)
                .is_some_and(|package| package.arch == ["all"])
            {
                format!("{name}~all")
            } else {
                name.clone()
            }
        })
        .collect::<Vec<_>>();
    format!(
        "{base}|{kind}|{source}|{}|{}|{architecture}|{version}|{description}|{}|true|{}|{}|{}|{}|{}",
        recipe.from.as_deref().unwrap_or(""),
        target,
        path.file_name().unwrap_or_default().to_string_lossy(),
        recipe.debian_backports,
        outputs.join(";"),
        recipe.optional_names().join(";"),
        recipe.automatic_packages(),
        optional_group_entries(recipe).join(";")
    )
}

fn optional_group_entries(recipe: &Recipe) -> Vec<String> {
    recipe
        .optional_groups
        .iter()
        .map(|(group, names)| format!("{group}={}", names.join(",")))
        .collect()
}

pub fn require_repositories(control: &Path, names: &[String]) -> Result<(), String> {
    // XB- requests binary propagation; dpkg strips it, retaining X-Debstall-*.
    if names.is_empty() {
        return Ok(());
    }
    let text = std::fs::read_to_string(control).map_err(|e| e.to_string())?;
    let paragraphs: Vec<_> = text
        .split("\n\n")
        .filter(|paragraph| !paragraph.trim().is_empty())
        .map(|paragraph| {
            if paragraph.lines().any(|line| line.starts_with("Package: ")) {
                format!(
                    "{}\nXB-X-Debstall-Required-Repositories: {}",
                    paragraph.trim_end(),
                    names.join(" ")
                )
            } else {
                paragraph.to_string()
            }
        })
        .collect();
    std::fs::write(control, paragraphs.join("\n\n") + "\n").map_err(|e| e.to_string())
}
