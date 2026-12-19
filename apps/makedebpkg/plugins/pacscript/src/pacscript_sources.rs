// SPDX-License-Identifier: GPL-3.0-or-later

//! Acquire and verify PAC inputs, then extract them as the target build user.

use crate::{
    pacscript::{Program, values},
    translator::{TranslatedSource, Translation},
};
use rust_i18n::t;

pub(crate) fn source_parts(source: &str) -> Result<(Option<&str>, &str), String> {
    let (rename, location) = source
        .split_once("::")
        .map_or((None, source), |(a, b)| (Some(a), b));
    if let Some(rename) = rename {
        for name in rename.split('@').filter(|s| !s.is_empty()) {
            filename(name)?;
        }
    }
    if crate::pacscript_git::parse(rename, location)?.is_some() {
        return Ok((rename, location));
    }
    if location.starts_with("https://") {
        return Ok((rename, location));
    }
    if location.contains("://") || location.contains('#') {
        return Err(t!("pacscript.source_transport", value = location).into_owned());
    }
    if std::path::Path::new(location)
        .components()
        .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err(t!("pacscript.source_path").into_owned());
    }
    Ok((rename, location))
}
pub(crate) fn filename(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.chars().any(|c| c.is_control())
    {
        return Err(t!("pacscript.source_filename").into_owned());
    }
    Ok(())
}

pub(crate) fn translation(program: &Program, names: &[String]) -> Result<Translation, String> {
    let mut local_sources = std::collections::BTreeSet::new();
    for (name, value) in program.globals() {
        if name == "source" || name.starts_with("source_") {
            for source in value.values() {
                let (_, location) = source_parts(&source)?;
                if !location.contains("://") {
                    local_sources.insert(location.to_owned());
                }
            }
        }
    }
    let mut sources = Vec::new();
    for (source, sums) in program.sources(None, None)? {
        let (rename, location) = source_parts(&source)?;
        if let Some(input) = crate::pacscript_git::parse(rename, location)? {
            sources.push(TranslatedSource::Git {
                directory: input.directory,
            });
            continue;
        }
        let remote_name = location
            .rsplit('/')
            .next()
            .unwrap_or("")
            .split('?')
            .next()
            .unwrap_or("");
        let (name, extract_to) = match rename {
            Some(rename) => match rename.split_once('@') {
                Some((file, dest)) => (
                    if file.is_empty() { remote_name } else { file },
                    Some(dest.to_owned()),
                ),
                None => (rename, None),
            },
            None => (remote_name, None),
        };
        filename(name)?;
        let extract = !values(program.globals(), "noextract").contains(&name.to_owned())
            && [
                ".tar", ".tar.gz", ".tgz", ".tar.xz", ".tar.bz2", ".tar.zst", ".zip",
            ]
            .iter()
            .any(|suffix| name.ends_with(suffix));
        sources.push(TranslatedSource::File {
            location: location.to_owned(),
            filename: name.to_owned(),
            extract,
            extract_to: extract_to.filter(|_| extract),
            sha256: sums.sha256.filter(|sum| sum != "SKIP"),
            sha512: sums.sha512.filter(|sum| sum != "SKIP"),
        });
    }
    Ok(Translation {
        format: "pacscript".into(),
        state: serde_json::to_value(program).map_err(|error| error.to_string())?,
        local_sources: local_sources.into_iter().collect(),
        architectures: names
            .iter()
            .map(|name| {
                (
                    name.clone(),
                    values(program.metadata(name), "arch")
                        .iter()
                        .map(|arch| crate::pacscript_context::debian_architecture(arch).to_owned())
                        .collect(),
                )
            })
            .collect(),
        autodepends: names
            .iter()
            .map(|name| (name.clone(), program.autodepends(name)))
            .collect(),
        sources,
        kernel_constraint: crate::pacscript::scalar(program.globals(), "limit_kver"),
    })
}
