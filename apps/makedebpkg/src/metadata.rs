// SPDX-License-Identifier: GPL-3.0-or-later

//! Data-only bridges for the existing Bash client and catalog index format.

use crate::debscript::Recipe;
use std::path::Path;

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub fn shell(recipe: &Recipe) -> String {
    let names = recipe.pkgname.as_slice();
    let base = recipe.pkgbase.as_deref().unwrap_or(&names[0]);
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
        ("nproc_limit", nproc_limit.as_str()),
        ("debscript_source", &recipe.source),
        ("debscript_from", recipe.from.as_deref().unwrap_or("")),
        ("debscript_branch", recipe.branch.as_deref().unwrap_or("")),
        ("debscript_tag", recipe.tag.as_deref().unwrap_or("")),
        (
            "debscript_buildsystem",
            recipe.buildsystem.as_deref().unwrap_or("auto"),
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
        ("debscript_pkgnames", names),
        ("debian_runtime", names),
        ("debscript_arch", &recipe.arch),
        ("debian_source_patches", &recipe.patches),
        ("extramakedepends", &recipe.extramakedepends),
        ("extradepends", &recipe.extradepends),
        ("prepare", &recipe.overrides.prepare),
        ("configure", &recipe.overrides.configure),
        ("build", &recipe.overrides.build),
        ("install", &recipe.overrides.install),
        ("makedepends", &recipe.makedepends),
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
    let names = recipe.pkgname.as_slice();
    let base = recipe.pkgbase.as_deref().unwrap_or(&names[0]);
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
    let upstream = recipe.pkgver.as_deref().or_else(|| {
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
    let source = if recipe.from.as_deref() == Some("git") {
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
    format!(
        "{base}|{kind}|{source}|{}|{}|{architecture}|{version}|{description}|{}|true|{}|{}",
        recipe.from.as_deref().unwrap_or(""),
        target,
        path.file_name().unwrap_or_default().to_string_lossy(),
        recipe.debian_backports,
        names.join(";")
    )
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
