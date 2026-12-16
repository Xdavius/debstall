// SPDX-License-Identifier: GPL-3.0-or-later

//! Cargo dependency acquisition, offline builds, tests and binary installation.
//!
//! Migration reference: `apps/makedebpkg/lib/cargo.sh`.

use crate::{
    packaging::{make_arguments, make_quote},
    sources::PreparedRecipe,
};
use rust_i18n::t;

pub fn rules(prepared: &PreparedRecipe, timestamp: u64, version: &str) -> Result<String, String> {
    let relative = prepared.recipe.sourcedir.as_deref().unwrap_or(".");
    let directory = prepared.source.source_directory(relative)?;
    if !directory.join("Cargo.toml").is_file()
        || !(directory.join("Cargo.lock").is_file()
            || prepared.source.directory.join("Cargo.lock").is_file())
    {
        return Err(t!("backend.cargo_lock").into_owned());
    }
    let directory = make_quote(relative);
    let name = &prepared.recipe.pkgname.as_slice()[0];
    let build_arguments = make_arguments(&prepared.recipe.overrides.build);
    let test_arguments = make_arguments(&prepared.recipe.overrides.test);
    let install_arguments = make_arguments(&prepared.recipe.overrides.install);
    Ok(format!(
        "#!/usr/bin/make -f\n\nexport SOURCE_DATE_EPOCH = {timestamp}\nexport CARGO_TARGET_DIR = $(CURDIR)/debian/cargo-target\nexport CARGO_BUILD_JOBS = 1\nexport CI_VERSION = {version}\n\n%:\n\tdh $@\n\noverride_dh_auto_configure:\n\noverride_dh_auto_clean:\n\trm -rf debian/cargo-target\n\noverride_dh_auto_build:\n\tcd {directory} && cargo build --release --frozen --bins {build_arguments}\n\noverride_dh_auto_test:\n\tcd {directory} && cargo test --release --frozen {test_arguments}\n\noverride_dh_auto_install:\n\tcd {directory} && cargo install --path . --root $(CURDIR)/debian/{name}/usr --frozen --no-track --bins {install_arguments}\n"
    ))
}
