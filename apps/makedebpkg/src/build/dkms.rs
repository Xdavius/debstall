// SPDX-License-Identifier: GPL-3.0-or-later

//! DKMS source packaging and module metadata.
//!
//! Migration reference: `apps/makedebpkg/lib/dkms.sh`.

use crate::{packaging::make_quote, sources::PreparedRecipe};
use rust_i18n::t;
use std::{fmt::Write, path::Path};

pub fn rules(prepared: &PreparedRecipe, debian: &Path, version: &str) -> Result<String, String> {
    let recipe = &prepared.recipe;
    let name = &recipe.pkgname.as_slice()[0];
    let module = recipe
        .dkms_name
        .as_deref()
        .unwrap_or_else(|| name.strip_suffix("-dkms").unwrap_or(name));
    if !crate::dependencies::package_name(module) {
        return Err(t!("backend.dkms_config").into_owned());
    }
    let root = &prepared.source.directory;
    let config = root
        .join(recipe.dkms_config.as_deref().unwrap_or("dkms.conf"))
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !config.starts_with(root) || !config.is_file() {
        return Err(t!("backend.dkms_config").into_owned());
    }
    let mut text = format!("PACKAGE_NAME=\"{module}\"\nPACKAGE_VERSION=\"#MODULE_VERSION#\"\n");
    for line in std::fs::read_to_string(config)
        .map_err(|e| e.to_string())?
        .lines()
    {
        let trimmed = line.trim_start();
        if ["PACKAGE_NAME", "PACKAGE_VERSION"].iter().any(|key| {
            trimmed
                .strip_prefix(key)
                .is_some_and(|tail| tail.trim_start().starts_with('='))
        }) {
            continue;
        }
        writeln!(text, "{line}").unwrap();
    }
    std::fs::write(debian.join(format!("{name}.dkms")), text).map_err(|e| e.to_string())?;
    let mut rules = format!(
        "#!/usr/bin/make -f\n\n%:\n\tdh $@\n\noverride_dh_auto_configure:\noverride_dh_auto_clean:\noverride_dh_auto_build:\noverride_dh_auto_test:\n\noverride_dh_dkms:\n\tdh_dkms -V {}\n\noverride_dh_auto_install:\n\tinstall -d debian/{name}/usr/src/{module}-{version}\n\ttar --exclude=./debian --exclude=./.git --exclude=./dkms.conf -cf - --",
        make_quote(version)
    );
    let entries = if recipe.dkms_sources.is_empty() {
        vec![".".to_string()]
    } else {
        recipe.dkms_sources.clone()
    };
    for entry in entries {
        let path = root
            .join(&entry)
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if !path.starts_with(root)
            || path.starts_with(root.join("debian"))
            || path.starts_with(root.join(".git"))
        {
            return Err(t!("backend.dkms_config").into_owned());
        }
        write!(rules, " {}", make_quote(&entry)).unwrap();
    }
    writeln!(
        rules,
        " | tar -xf - -C debian/{name}/usr/src/{module}-{version}"
    )
    .unwrap();
    writeln!(
        rules,
        "\tprintf '%s\\n' {} > debian/{name}/usr/src/{module}-{version}/VERSION",
        make_quote(version)
    )
    .unwrap();
    Ok(rules)
}
