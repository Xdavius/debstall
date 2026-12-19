// SPDX-License-Identifier: GPL-3.0-or-later

//! Native mmdebstrap sessions. One process owns the group's temporary root.
//! Recipe builds run in customize hooks before root cleanup.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use rust_i18n::t;

use crate::planner::{Environment, Plan};

#[derive(Debug)]
pub struct Session {
    pub cache_directory: PathBuf,
    pub arguments: Vec<OsString>,
    policy: crate::cache::CachePolicy,
    on_disk: bool,
    repositories: Vec<PathBuf>,
    suite: String,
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
        let mut key = format!(
            "debian-v1-{}-{}-{}",
            environment.suite,
            environment.architecture,
            if environment.backports {
                "backports"
            } else {
                "base"
            }
        );
        if !environment.repositories.is_empty() {
            use sha2::{Digest, Sha256};
            let mut digest = Sha256::new();
            for path in &environment.repositories {
                digest.update(std::fs::read(path).map_err(|e| e.to_string())?);
            }
            key.push_str(&format!("-{:x}", digest.finalize()));
        }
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
        arguments.push(format!("--architectures={}", environment.architecture).into());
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
            policy: crate::cache::CachePolicy::default(),
            on_disk: false,
            repositories: environment.repositories.clone(),
            suite: environment.suite.clone(),
        })
    }

    pub fn run(&self) -> Result<(), String> {
        self.run_with(Path::new("mmdebstrap"))
    }

    pub fn with_policy(mut self, policy: crate::cache::CachePolicy) -> Self {
        self.policy = policy;
        self
    }

    pub fn on_disk(mut self, enabled: bool) -> Self {
        self.on_disk = enabled;
        self
    }

    /// The tool override is intended for integration tests and installed tool
    /// locations. Recipe text is never interpolated into a shell command.
    pub fn run_with(&self, mmdebstrap: &Path) -> Result<(), String> {
        std::fs::create_dir_all(self.cache_directory.join("archives"))
            .map_err(|error| format!("{}: {error}", self.cache_directory.display()))?;
        let cancellation = crate::process::Cancellation::new()?;
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.cache_directory.join("session.lock"))
            .map_err(|e| e.to_string())?;
        loop {
            cancellation.check()?;
            match rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive) {
                Ok(()) => break,
                Err(rustix::io::Errno::WOULDBLOCK) => {
                    std::thread::sleep(std::time::Duration::from_millis(50))
                }
                Err(error) => return Err(error.to_string()),
            }
        }
        let lists = self.cache_directory.join("lists");
        std::fs::create_dir_all(&lists).map_err(|e| e.to_string())?;
        let cache = crate::cache::Cache::new(self.cache_directory.clone());
        let started = std::time::SystemTime::now();
        let fresh = cache.status_at("indexes", &self.policy, started)?
            == crate::cache::Status::Fresh
            && lists.join(".integrity").is_file()
            && crate::cache::verify_tree(&lists).is_ok();
        let mut arguments = self.arguments.clone();
        // Never merge stale list files into a newly trusted cache.
        let exported_lists = tempfile::Builder::new()
            .prefix(".indexes-")
            .tempdir_in(&self.cache_directory)
            .map_err(|e| e.to_string())?;
        let mut hooks = vec![format!(
            "--customize-hook=sync-out /var/lib/apt/lists/ {}",
            shell_quote(exported_lists.path())?
        )];
        if fresh {
            hooks.push("--skip=update".into());
            hooks.push(format!(
                "--setup-hook=sync-in {} /var/lib/apt/lists/",
                shell_quote(&lists)?
            ));
            hooks.push("--setup-hook=mkdir -p \"$1/build\" && touch \"$1/build/apt-fresh\"".into());
        }
        // Keep the configuration alive until mmdebstrap has consumed its hooks.
        let repositories = tempfile::Builder::new()
            .prefix("makedebpkg-rs-repositories-")
            .tempdir()
            .map_err(|e| e.to_string())?;
        if !self.repositories.is_empty() {
            for path in &self.repositories {
                let recipe = crate::debscript::Recipe::load(path).map_err(|e| e.to_string())?;
                crate::repository::write_tree(path, &recipe, &self.suite, repositories.path())?;
            }
            let customize = arguments
                .iter()
                .position(|argument| argument.to_string_lossy().starts_with("--customize-hook="))
                .expect("session check hook");
            arguments.splice(customize..customize, [
                format!("--customize-hook=sync-in {} /", shell_quote(repositories.path())?).into(),
                "--customize-hook=if [ ! -f \"$1/build/apt-fresh\" ]; then chroot \"$1\" /usr/bin/apt-get -o APT::Update::Error-Mode=any update; fi".into(),
            ]);
        }
        hooks.push("--customize-hook=test ! -f \"$1/build/failed\"".into());
        let position = arguments
            .iter()
            .position(|argument| !argument.to_string_lossy().starts_with("--"))
            .expect("suite argument");
        arguments.splice(position..position, hooks.into_iter().map(OsString::from));
        let logs = self.cache_directory.join("logs");
        std::fs::create_dir_all(&logs).map_err(|e| e.to_string())?;
        let (log, path) = tempfile::Builder::new()
            .prefix("session-")
            .suffix(".log")
            .tempfile_in(&logs)
            .map_err(|e| e.to_string())?
            .keep()
            .map_err(|e| e.to_string())?;
        eprintln!("{}", t!("session.log", path = path.display()));
        let mut command = Command::new(mmdebstrap);
        command
            .args(arguments)
            .env("DEBIAN_FRONTEND", "noninteractive");
        if self.on_disk {
            command.env("TMPDIR", "/var/tmp");
        }
        let status = crate::process::session_logged(&mut command, log)
            .map_err(|error| t!("session.start", error = error).into_owned())?;
        if !status.success() {
            return Err(t!("session.failed", status = status).into_owned());
        }
        crate::cache::record_tree(exported_lists.path())?;
        std::fs::remove_dir_all(&lists).map_err(|e| e.to_string())?;
        std::fs::rename(exported_lists.path(), &lists).map_err(|e| e.to_string())?;
        if !fresh {
            cache.record_success("indexes", started)?;
        }
        Ok(())
    }
}

pub fn check_plan(plan: &Plan, config: &crate::config::Config) -> Result<(), String> {
    let cache_root = config
        .cache_dir
        .as_ref()
        .ok_or_else(|| t!("config.cache_missing").into_owned())?;
    let policy = config.cache_policy()?;
    // Validate every session specification before starting the first bootstrap.
    let sessions: Vec<_> = plan
        .groups
        .iter()
        .map(|(environment, jobs)| {
            Ok(Session::check(environment, jobs.len(), cache_root)?
                .with_policy(policy.clone())
                .on_disk(jobs.iter().any(|job| job.recipe.clean_build_on_disk)))
        })
        .collect::<Result<_, String>>()?;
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
