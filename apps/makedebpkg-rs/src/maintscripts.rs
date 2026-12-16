// SPDX-License-Identifier: GPL-3.0-or-later

//! Install snapshotted maintainer scripts without executing recipe code.

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use rust_i18n::t;
use sha2::{Digest, Sha256};

use crate::{debscript::Recipe, sources::InputRecord};

pub(crate) fn input_field(name: &str, package: bool) -> &'static str {
    match (package, name) {
        (false, "preinst") => "scripts.preinst",
        (false, "postinst") => "scripts.postinst",
        (false, "prerm") => "scripts.prerm",
        (false, "postrm") => "scripts.postrm",
        (true, "preinst") => "package.scripts.preinst",
        (true, "postinst") => "package.scripts.postinst",
        (true, "prerm") => "package.scripts.prerm",
        (true, "postrm") => "package.scripts.postrm",
        _ => unreachable!("known maintainer script"),
    }
}

pub(crate) fn validate(field: &str, content: &[u8]) -> Result<(), String> {
    let text = std::str::from_utf8(content)
        .map_err(|_| t!("scripts.invalid", field = field).into_owned())?;
    let interpreter = text.lines().next().unwrap_or("");
    if !matches!(
        interpreter,
        "#!/bin/sh" | "#!/bin/sh -e" | "#!/bin/bash" | "#!/bin/bash -e"
    ) || text.contains(['\0', '\r'])
        || text.lines().filter(|line| *line == "#DEBHELPER#").count() != 1
        || text.matches("#DEBHELPER#").count() != 1
    {
        return Err(t!("scripts.invalid", field = field).into_owned());
    }
    Ok(())
}

pub(crate) fn install(
    recipe: &Recipe,
    bundle: &Path,
    inputs: &[InputRecord],
    debian: &Path,
) -> Result<(), String> {
    let input_root = bundle.join("inputs").canonicalize().ok();
    for name in recipe.pkgname.as_slice() {
        let package = recipe.package.get(name);
        for ((script, global), (_, local)) in recipe.scripts.entries().into_iter().zip(
            package.map(|p| p.scripts.entries()).unwrap_or([
                ("preinst", None),
                ("postinst", None),
                ("prerm", None),
                ("postrm", None),
            ]),
        ) {
            let Some(declared) = local.or(global) else {
                continue;
            };
            let field = input_field(script, local.is_some());
            let input = inputs
                .iter()
                .find(|input| input.field == field && input.declared == declared)
                .ok_or_else(|| t!("packaging.input").into_owned())?;
            let path = bundle
                .join(&input.snapshot)
                .canonicalize()
                .map_err(|e| e.to_string())?;
            if !input_root
                .as_ref()
                .is_some_and(|root| path.starts_with(root))
            {
                return Err(t!("packaging.input").into_owned());
            }
            let content = std::fs::read(&path).map_err(|e| e.to_string())?;
            if format!("{:x}", Sha256::digest(&content)) != input.sha256 {
                return Err(t!("packaging.input").into_owned());
            }
            validate(field, &content)?;
            let mut temporary =
                tempfile::NamedTempFile::new_in(debian).map_err(|e| e.to_string())?;
            temporary.write_all(&content).map_err(|e| e.to_string())?;
            temporary
                .as_file()
                .set_permissions(std::fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
            temporary
                .persist(debian.join(format!("{name}.{script}")))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
