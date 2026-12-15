// SPDX-License-Identifier: GPL-3.0-or-later

//! Native mmdebstrap sessions. One process owns the group's temporary root.
//! Recipe builds run in customize hooks before root cleanup.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use rust_i18n::t;

use crate::build::{Environment, Plan};

#[derive(Debug)]
pub struct Session {
    pub cache_directory: PathBuf,
    pub arguments: Vec<OsString>,
}

impl Session {
    /// Prepare arguments without creating directories or executing commands.
    pub fn check(
        environment: &Environment,
        jobs: usize,
        cache_root: &Path,
    ) -> Result<Self, String> {
        if jobs == 0
            || !cache_root.is_absolute()
            || !crate::config::valid_target(&environment.suite)
            || !crate::config::valid_target(&environment.architecture)
            || matches!(environment.suite.as_str(), "all" | "git")
            || matches!(environment.architecture.as_str(), "all" | "any")
        {
            return Err(t!("session.invalid").into_owned());
        }
        let key = format!(
            "debian-v1-{}-{}-{}",
            environment.suite,
            environment.architecture,
            if environment.backports {
                "backports"
            } else {
                "base"
            }
        );
        let cache_directory = cache_root.join("apt").join(key);
        let archives = shell_quote(&cache_directory.join("archives"))?;
        let mut arguments: Vec<OsString> = [
            "--mode=unshare",
            "--variant=apt",
            "--format=null",
            "--components=main",
            "--keyring=/usr/share/keyrings/debian-archive-keyring.gpg",
            "--include=ca-certificates",
            "--skip=essential/unlink",
            "--aptopt=APT::Keep-Downloaded-Packages \"true\";",
            "--aptopt=Binary::apt::APT::Keep-Downloaded-Packages \"true\";",
            "--setup-hook=mkdir -p \"$1/var/cache/apt/archives\"",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        arguments.push(format!("--setup-hook=sync-in {archives} /var/cache/apt/archives/").into());
        arguments.push(format!("--customize-hook=test \"$(chroot \"$1\" /usr/bin/dpkg --print-architecture)\" = '{}'", environment.architecture).into());
        arguments.push("--customize-hook=test ! -e \"$1/tmp/makedebpkg-rs-session-check\" && touch \"$1/tmp/makedebpkg-rs-session-check\"".into());
        for _ in 0..jobs {
            arguments.push("--customize-hook=test -f \"$1/tmp/makedebpkg-rs-session-check\" && chroot \"$1\" /usr/bin/test -x /usr/bin/apt-get".into());
        }
        arguments
            .push(format!("--customize-hook=sync-out /var/cache/apt/archives/ {archives}").into());
        arguments.push(environment.suite.clone().into());
        arguments.push("/dev/null".into());
        arguments.push("https://deb.debian.org/debian".into());
        if environment.backports {
            arguments.push(
                format!(
                    "deb https://deb.debian.org/debian {}-backports main",
                    environment.suite
                )
                .into(),
            );
        }
        Ok(Self {
            cache_directory,
            arguments,
        })
    }

    pub fn run(&self) -> Result<(), String> {
        self.run_with(Path::new("mmdebstrap"))
    }

    /// The tool override is intended for integration tests and installed tool
    /// locations. Recipe text is never interpolated into a shell command.
    pub fn run_with(&self, mmdebstrap: &Path) -> Result<(), String> {
        std::fs::create_dir_all(self.cache_directory.join("archives"))
            .map_err(|error| format!("{}: {error}", self.cache_directory.display()))?;
        // flock serializes writers to this environment's cache for the entire
        // bootstrap. The kernel releases the lock when the process exits.
        let status = crate::process::session(
            Command::new("flock")
                .arg("--no-fork")
                .arg("--exclusive")
                .arg(self.cache_directory.join("session.lock"))
                .arg(mmdebstrap)
                .args(&self.arguments)
                .env("DEBIAN_FRONTEND", "noninteractive"),
        )
        .map_err(|error| t!("session.start", error = error).into_owned())?;
        if !status.success() {
            return Err(t!("session.failed", status = status).into_owned());
        }
        Ok(())
    }
}

pub fn check_plan(plan: &Plan, cache_root: &Path) -> Result<(), String> {
    // Validate every session specification before starting the first bootstrap.
    let sessions: Vec<_> = plan
        .groups
        .iter()
        .map(|(environment, jobs)| Session::check(environment, jobs.len(), cache_root))
        .collect::<Result<_, _>>()?;
    for (index, session) in sessions.iter().enumerate() {
        eprintln!(
            "{}",
            t!(
                "session.checking",
                index = index + 1,
                total = sessions.len()
            )
        );
        session.run()?;
    }
    Ok(())
}

pub(crate) fn shell_quote(path: &Path) -> Result<String, String> {
    let value = path
        .to_str()
        .filter(|value| !value.chars().any(char::is_control))
        .ok_or_else(|| t!("session.cache_path").into_owned())?;
    Ok(format!("'{}'", value.replace('\'', "'\\''")))
}
