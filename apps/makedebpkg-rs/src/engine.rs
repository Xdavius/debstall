// SPDX-License-Identifier: GPL-3.0-or-later

//! One native bootstrap per group; recipes execute only in its target root.

use crate::{
    build::Plan,
    chroot::{Session, shell_quote},
    config::Config,
    output::Record,
    packaging::GeneratedPackaging,
};
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Work {
    architecture: String,
    jobs: Vec<WorkJob>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkJob {
    packaging: GeneratedPackaging,
    dependencies: Vec<usize>,
}

pub fn run(plan: &Plan, config: &Config, output: &Path) -> Result<Vec<PathBuf>, String> {
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    run_with_sources(plan, config, output, &executable, |job| {
        crate::sources::GitSource::from_recipe(&job.recipe)
    })
}

/// Explicit tool/source injection for integration tests. CLI recipes always use
/// their declared HTTPS transport and the currently running engine executable.
pub fn run_with_sources(
    plan: &Plan,
    config: &Config,
    output: &Path,
    executable: &Path,
    source_for: impl Fn(&crate::build::Job) -> Result<crate::sources::GitSource, String>,
) -> Result<Vec<PathBuf>, String> {
    // Reject unsupported recipes across all groups before any download/bootstrap.
    for jobs in plan.groups.values() {
        for job in jobs {
            if job.recipe.from.as_deref() != Some("git")
                || job.recipe.buildsystem.as_deref() != Some("makefile")
                || job.recipe.kind.is_some()
                || !job.recipe.pacdeps.is_empty()
                || !job.recipe.pacbuilddeps.is_empty()
            {
                return Err(t!("engine.unsupported", path = job.path.display()).into_owned());
            }
        }
        if jobs.len() > 1000 {
            return Err(t!("engine.too_many").into_owned());
        }
    }
    let cancellation = crate::process::Cancellation::new()?;
    use std::os::unix::fs::PermissionsExt;
    let staging = tempfile::Builder::new()
        .prefix("makedebpkg-rs-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    fs::set_permissions(staging.path(), fs::Permissions::from_mode(0o700))
        .map_err(|e| e.to_string())?;
    let cache_root = config
        .cache_dir
        .as_ref()
        .ok_or_else(|| t!("config.cache_missing").into_owned())?;
    let cache = crate::cache::Cache::new(cache_root.clone());
    let policy = config.cache_policy()?;
    let mut sessions = Vec::new();
    let mut outputs = Vec::new();
    for (group_index, (environment, jobs)) in plan.groups.iter().enumerate() {
        let group = staging.path().join(format!("group-{group_index}"));
        fs::create_dir(&group).map_err(|e| e.to_string())?;
        let inputs = group.join("inputs");
        fs::create_dir(&inputs).map_err(|e| e.to_string())?;
        let mut work = Work {
            architecture: environment.architecture.clone(),
            jobs: Vec::new(),
        };
        for (index, job) in jobs.iter().enumerate() {
            cancellation.check()?;
            eprintln!("{}", t!("engine.preparing", path = job.path.display()));
            let source = source_for(job)?;
            let mut prepared = source.prepare_recipe(
                &job.path,
                &cache,
                &policy,
                &inputs.join(index.to_string()),
            )?;
            if prepared.recipe != job.recipe {
                return Err(t!("engine.recipe_changed", path = job.path.display()).into_owned());
            }
            for name in &job.recipe.runtime_recipes {
                let path = job
                    .path
                    .parent()
                    .expect("recipe parent")
                    .join(name)
                    .canonicalize()
                    .map_err(|e| e.to_string())?;
                let dependency = jobs
                    .iter()
                    .find(|candidate| candidate.path == path)
                    .expect("validated dependency");
                prepared
                    .recipe
                    .depends
                    .extend(dependency.recipe.pkgname.as_slice().iter().cloned());
            }
            for name in &job.recipe.build_recipes {
                let path = job
                    .path
                    .parent()
                    .expect("recipe parent")
                    .join(name)
                    .canonicalize()
                    .map_err(|e| e.to_string())?;
                let dependency = jobs
                    .iter()
                    .find(|candidate| candidate.path == path)
                    .expect("validated dependency");
                prepared
                    .recipe
                    .makedepends
                    .extend(dependency.recipe.pkgname.as_slice().iter().cloned());
            }
            let packaging = crate::packaging::generate_makefile(&prepared, &environment.suite)?;
            let dependencies = crate::build::local_dependencies(&job.path, &job.recipe)?
                .iter()
                .map(|path| {
                    jobs.iter()
                        .position(|candidate| candidate.path == *path)
                        .filter(|position| *position < index)
                        .ok_or_else(|| t!("engine.cycle", path = path.display()).into_owned())
                })
                .collect::<Result<_, _>>()?;
            work.jobs.push(WorkJob {
                packaging,
                dependencies,
            });
        }
        let manifest = inputs.join("work.json");
        fs::write(
            &manifest,
            serde_json::to_vec(&work).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        fs::copy(executable, inputs.join("control")).map_err(|e| e.to_string())?;
        let result = group.join("output");
        fs::create_dir(&result).map_err(|e| e.to_string())?;
        let mut session = Session::check(environment, jobs.len(), cache_root)?;
        // Insert real work before archive extraction and suite arguments.
        let position = session
            .arguments
            .iter()
            .position(|argument| {
                argument
                    .to_string_lossy()
                    .starts_with("--customize-hook=sync-out")
            })
            .expect("archive extraction hook");
        let hooks = [
            "--customize-hook=mkdir -p \"$1/build\" \"$1/output\" && chmod 700 \"$1/output\""
                .to_string(),
            format!("--customize-hook=sync-in {} /build/", shell_quote(&inputs)?),
            "--customize-hook=\"$1/build/control\" --session-worker \"$1\" \"$1/build/work.json\""
                .to_string(),
            format!(
                "--customize-hook=sync-out /output/ {}",
                shell_quote(&result)?
            ),
        ];
        session
            .arguments
            .splice(position..position, hooks.into_iter().map(Into::into));
        sessions.push(session);
        outputs.push(result);
    }
    for (index, session) in sessions.iter().enumerate() {
        cancellation.check()?;
        eprintln!(
            "{}",
            t!("engine.building", index = index + 1, total = sessions.len())
        );
        session.run()?;
    }
    crate::output::publish_checked(&outputs, output, || cancellation.check())
}

fn target(root: &Path, program: &str) -> Command {
    let mut command = Command::new("chroot");
    command
        .arg(root)
        .arg(program)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("LC_ALL", "C.UTF-8")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .stdout(Stdio::from(std::io::stderr()));
    command
}

fn checked(command: &mut Command) -> Result<(), String> {
    let status = command.status().map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(t!("engine.command", status = status).into_owned())
    }
}

/// Internal mmdebstrap hook. The Rust executable remains outside the chroot,
/// avoiding a dependency on the target architecture's ELF loader or libc.
pub fn worker(root: &Path, manifest: &Path) -> Result<(), String> {
    if !rustix::process::geteuid().is_root() {
        return Err(t!("engine.worker_root").into_owned());
    }
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    if root == Path::new("/") || !root.join("tmp/makedebpkg-rs-session-check").is_file() {
        return Err(t!("engine.worker_root").into_owned());
    }
    let root = root.as_path();
    let work: Work = serde_json::from_slice(&fs::read(manifest).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    checked(target(root, "/usr/bin/apt-get").args([
        "-y",
        "--no-install-recommends",
        "install",
        "build-essential",
        "debhelper",
        "git",
        "passwd",
    ]))?;
    let mut built: Vec<Vec<PathBuf>> = Vec::new();
    let mut records = Vec::new();
    for (index, job) in work.jobs.iter().enumerate() {
        let directory = format!("/build/{index}");
        let uid = (60000 + index).to_string();
        let name = format!("builder-{index}");
        let dependencies: Vec<_> = job
            .dependencies
            .iter()
            .map(|dependency| {
                built
                    .get(*dependency)
                    .ok_or_else(|| t!("engine.output_invalid").into_owned())
            })
            .collect::<Result<_, _>>()?;
        let packages: Vec<_> = dependencies.iter().flat_map(|paths| paths.iter()).collect();
        if !packages.is_empty() {
            checked(
                target(root, "/usr/bin/apt-get")
                    .args(["-y", "--no-install-recommends", "install"])
                    .args(packages),
            )?;
        }
        checked(target(root, "/usr/bin/apt-get").args([
            "-y",
            "--no-install-recommends",
            "build-dep",
            &format!("{directory}/source"),
        ]))?;
        checked(target(root, "/usr/sbin/useradd").args([
            "--no-create-home",
            "--no-user-group",
            "--gid",
            "65534",
            "--uid",
            &uid,
            "--home-dir",
            &directory,
            "--shell",
            "/bin/sh",
            &name,
        ]))?;
        checked(target(root, "/usr/bin/chown").args(["-R", &format!("{uid}:65534"), &directory]))?;
        // A separate PID namespace kills all remaining descendants when its
        // init exits, without touching another session using the same UID map.
        let mut build = Command::new("unshare");
        build
            .args(["--pid", "--fork", "--kill-child=KILL"])
            .arg("chroot")
            .args(["--userspec", &format!("{uid}:65534")])
            .arg(root)
            .args([
                "/bin/sh",
                "-c",
                "cd \"$1/source\" && exec dpkg-buildpackage -b -us -uc -j1",
                "build",
                &directory,
            ])
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .env("HOME", &directory)
            .env("LC_ALL", "C.UTF-8")
            .env("DEB_BUILD_OPTIONS", "parallel=1")
            .stdout(Stdio::from(std::io::stderr()));
        let result = checked(&mut build);
        result?;
        let protected = root.join("output").join(format!("job-{index}"));
        fs::create_dir(&protected).map_err(|e| e.to_string())?;
        for entry in
            fs::read_dir(root.join(directory.trim_start_matches('/'))).map_err(|e| e.to_string())?
        {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path
                .extension()
                .is_some_and(|extension| extension == "deb" || extension == "ddeb")
            {
                crate::output::snapshot(
                    &path,
                    &protected.join(path.file_name().expect("artifact name")),
                )?;
            }
        }
        let artifacts = crate::build::debian::collect(
            &protected,
            &job.packaging,
            &work.architecture,
            Some(root),
        )?;
        let mut local = Vec::new();
        for (debug, paths) in [
            (false, artifacts.packages),
            (true, artifacts.debug_packages),
        ] {
            for path in paths {
                let file = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .ok_or_else(|| t!("engine.output_invalid").into_owned())?
                    .to_string();
                let destination = root.join("output").join(&file);
                if destination.symlink_metadata().is_ok() {
                    return Err(t!("engine.output_conflict", name = file).into_owned());
                }
                fs::rename(&path, &destination).map_err(|e| e.to_string())?;
                records.push(Record {
                    file: file.clone(),
                    sha256: crate::output::digest(&destination)?,
                    debug,
                });
                if !debug {
                    local.push(Path::new("/output").join(file));
                }
            }
        }
        fs::remove_dir(&protected).map_err(|e| e.to_string())?;
        built.push(local);
    }
    fs::write(
        root.join("output/artifacts.json"),
        serde_json::to_vec(&records).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
