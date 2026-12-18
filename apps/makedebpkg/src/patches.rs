// SPDX-License-Identifier: GPL-3.0-or-later

//! Apply recipe patches inside a private Git staging tree before publication.

use std::path::PathBuf;

use rust_i18n::t;

use crate::sources::{PreparedGit, run_git};

pub(crate) fn apply(sources: &PreparedGit, patches: &[(String, PathBuf)]) -> Result<(), String> {
    for (declared, patch) in patches {
        // Updating the index makes later patches see earlier patches. Git's
        // default path checks remain enabled. Do not pass --unsafe-paths.
        for check in [true, false] {
            let mut arguments = vec!["apply".into(), "--index".into()];
            if check {
                arguments.push("--check".into());
            }
            arguments.extend(["--".into(), patch.as_os_str().into()]);
            run_git(Some(&sources.directory), &arguments)
                .map_err(|error| t!("patch.apply", path = declared, error = error).into_owned())?;
        }
    }
    Ok(())
}
