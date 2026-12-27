// SPDX-License-Identifier: GPL-3.0-or-later

//! One native bootstrap per group; recipes execute only in its target root.

use crate::{
    chroot::{Session, shell_quote},
    config::Config,
    output::Record,
    packaging::GeneratedPackaging,
    planner::{DependencySelection, Plan},
};
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Work {
    architecture: String,
    native_architecture: Option<String>,
    suite: String,
    lintian: bool,
    cache_ttl_seconds: u64,
    refresh: bool,
    selected_packages: Vec<String>,
    selected_optional_packages: Vec<String>,
    jobs: Vec<WorkJob>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkJob {
    packaging: Option<GeneratedPackaging>,
    dependencies: Vec<LocalDependency>,
    recipe: crate::debscript::Recipe,
    inputs: Vec<crate::sources::InputRecord>,
    cargo: bool,
    required_repositories: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalDependency {
    job: usize,
    build: bool,
    selection: DependencySelection,
}

#[derive(Default)]
struct BuiltJob {
    packages: BTreeMap<String, PathBuf>,
    primary: Vec<String>,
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
    source_for: impl Fn(&crate::planner::Job) -> Result<crate::sources::GitSource, String>,
) -> Result<Vec<PathBuf>, String> {
    // Reject unsupported recipes across all groups before any download/bootstrap.
    for jobs in plan.groups.values() {
        if jobs.len() > 1000 {
            return Err(t!("engine.too_many").into_owned());
        }
    }
    let cancellation = crate::process::Cancellation::new()?;
    let native_architecture = if plan.groups.values().flatten().any(|job| {
        (job.recipe.from.as_deref() == Some("git")
            || job.recipe.is_translated()
            || job.recipe.artifact_type())
            && job
                .recipe
                .binary_names()
                .iter()
                .any(|name| job.recipe.coinstallable(name) == Some(true))
    }) {
        Some(crate::config::native_architecture()?)
    } else {
        None
    };
    use std::os::unix::fs::PermissionsExt;
    let staging = tempfile::Builder::new()
        .prefix("makedebpkg-rs-")
        .tempdir_in(
            if plan
                .groups
                .values()
                .flatten()
                .any(|job| job.recipe.clean_build_on_disk)
            {
                PathBuf::from("/var/tmp")
            } else {
                std::env::temp_dir()
            },
        )
        .map_err(|e| e.to_string())?;
    fs::set_permissions(staging.path(), fs::Permissions::from_mode(0o700))
        .map_err(|e| e.to_string())?;
    let cache_root = config
        .cache_dir
        .as_ref()
        .ok_or_else(|| t!("config.cache_missing").into_owned())?;
    let cache = crate::cache::Cache::new(cache_root.clone());
    let policy = config.cache_policy()?;
    let mut latest_releases = BTreeMap::new();
    let mut artifact_metadata = crate::artifact_metadata::Resolver::default();
    let mut apt_artifacts = crate::apt_artifact::Resolver::default();
    let mut sessions = Vec::new();
    let mut outputs = Vec::new();
    for (group_index, (environment, jobs)) in plan.groups.iter().enumerate() {
        let group = staging.path().join(format!("group-{group_index}"));
        fs::create_dir(&group).map_err(|e| e.to_string())?;
        let inputs = group.join("inputs");
        fs::create_dir(&inputs).map_err(|e| e.to_string())?;
        let mut selected_optional_packages = Vec::new();
        for selector in &config.selected_optional_groups {
            let names = plan.optional_group(selector)?;
            let (recipe, _) =
                crate::config::optional_selector(selector).expect("validated selection");
            if jobs.iter().any(|job| job.recipe.pkgname == recipe) {
                selected_optional_packages.extend(names.iter().cloned());
            }
        }
        let mut work = Work {
            architecture: environment.architecture.clone(),
            native_architecture: native_architecture.clone(),
            suite: environment.suite.clone(),
            lintian: config.lintian,
            cache_ttl_seconds: policy.ttl.as_secs(),
            refresh: policy.force_refresh,
            selected_packages: config.selected_packages.clone(),
            selected_optional_packages,
            jobs: Vec::new(),
        };
        for (index, job) in jobs.iter().enumerate() {
            cancellation.check()?;
            eprintln!("{}", t!("engine.preparing", path = job.path.display()));
            let destination = inputs.join(index.to_string());
            let mut recipe = job.recipe.clone();
            let mut dependencies = Vec::new();
            for (paths, build) in [
                (&job.recipe.extramakedepends, true),
                (&job.recipe.extradepends, false),
            ] {
                for name in paths {
                    let (name, selector) = crate::planner::dependency_reference(name)?;
                    let path = job
                        .path
                        .parent()
                        .expect("recipe parent")
                        .join(name)
                        .canonicalize()
                        .map_err(|e| e.to_string())?;
                    let dependency_recipe =
                        crate::debscript::Recipe::load(&path).map_err(|e| e.to_string())?;
                    if dependency_recipe.kind.as_deref() == Some("repository") {
                        continue;
                    }
                    let candidates: Vec<_> = jobs
                        .iter()
                        .enumerate()
                        .filter(|(_, candidate)| candidate.path == path)
                        .collect();
                    if candidates.is_empty() {
                        return Err(t!("engine.cycle", path = path.display()).into_owned());
                    }
                    let selection_recipe = match candidates.as_slice() {
                        [(_, candidate)] => &candidate.recipe,
                        _ => &dependency_recipe,
                    };
                    let selection =
                        crate::planner::resolve_dependency_selection(selection_recipe, selector)?;
                    let mut matched = false;
                    for (dependency_index, candidate) in candidates {
                        if crate::apt_artifact::grouped(&dependency_recipe)
                            && matches!(&selection, DependencySelection::Package(name)
                                if !candidate.recipe.binary_names().contains(name))
                        {
                            continue;
                        }
                        if dependency_index >= index {
                            return Err(t!("engine.cycle", path = path.display()).into_owned());
                        }
                        matched = true;
                        dependencies.push(LocalDependency {
                            job: dependency_index,
                            build,
                            selection: selection.clone(),
                        });
                    }
                    if !matched {
                        return Err(t!("engine.cycle", path = path.display()).into_owned());
                    }
                }
            }
            let translated_prepared = if recipe.is_translated() {
                if crate::debscript::Recipe::load(&job.path)
                    .map_err(|e| e.to_string())?
                    .for_target(&environment.suite, &environment.architecture)?
                    != job.recipe
                {
                    return Err(t!("engine.recipe_changed", path = job.path.display()).into_owned());
                }
                let snapshots = crate::sources::snapshot_recipe(&job.path, &recipe, &destination)?;
                let packaging = crate::translator::prepare(
                    &recipe,
                    &destination,
                    &snapshots,
                    &environment.suite,
                    &environment.architecture,
                    &cache,
                    &policy,
                )?;
                Some((packaging, snapshots))
            } else {
                None
            };
            let (packaging, snapshots, cargo) = if let Some((packaging, snapshots)) =
                translated_prepared
            {
                (Some(packaging), snapshots, false)
            } else if job.recipe.from.as_deref() == Some("git") && !job.recipe.artifact_type() {
                let source = source_for(job)?;
                let mut prepared =
                    source.prepare_recipe(&job.path, &cache, &policy, &destination)?;
                if prepared.recipe != job.recipe {
                    return Err(t!("engine.recipe_changed", path = job.path.display()).into_owned());
                }
                prepared.recipe = recipe.clone();
                let packaging = crate::packaging::generate(&prepared, &environment.suite)?;
                let cargo = std::fs::read_to_string(packaging.directory.join("rules"))
                    .map_err(|e| e.to_string())?
                    .contains("cargo build --release --frozen");
                (Some(packaging), prepared.inputs, cargo)
            } else {
                let current = crate::debscript::Recipe::load(&job.path)
                    .map_err(|e| e.to_string())?
                    .for_target(&environment.suite, &environment.architecture)?;
                if !crate::apt_artifact::build_recipes(&current)?.contains(&job.recipe) {
                    return Err(t!("engine.recipe_changed", path = job.path.display()).into_owned());
                }
                let snapshots = crate::sources::snapshot_recipe(&job.path, &recipe, &destination)?;
                if let Some(repository) = crate::backends::artifact::latest_repository(&recipe) {
                    let selection = if recipe.tag.as_deref() == Some("latest") {
                        crate::releases::ReleaseSelection::LatestTag
                    } else {
                        crate::releases::ReleaseSelection::Stable
                    };
                    let release =
                        match latest_releases.entry((repository.to_ascii_lowercase(), selection)) {
                            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                            std::collections::btree_map::Entry::Vacant(entry) => {
                                entry.insert(crate::releases::cached_latest_release(
                                    repository, selection, &cache, &policy,
                                )?)
                            }
                        };
                    let architecture = if recipe.arch.iter().any(|arch| arch == "all") {
                        "all"
                    } else {
                        &environment.architecture
                    };
                    let kind = recipe.kind.as_deref().expect("release artifact kind");
                    let (asset, sha256) = release.artifact(
                        repository,
                        kind,
                        architecture,
                        recipe.filename.as_deref(),
                        recipe.sha256.as_deref(),
                    )?;
                    if kind != "deb" && recipe.pkgver.is_none() {
                        recipe.pkgver = Some(release.package_version()?);
                    }
                    recipe.source = asset.browser_download_url.clone();
                    recipe.sha256 = Some(sha256);
                    recipe.from = None;
                    recipe.release = None;
                    recipe.tag = None;
                    recipe.filename = None;
                    if recipe.pkgver.is_some() {
                        recipe.validate()?;
                    }
                }
                if recipe.apt_artifact() {
                    apt_artifacts.resolve(
                        &mut recipe,
                        &environment.architecture,
                        &cache,
                        &policy,
                    )?;
                }
                artifact_metadata.resolve(&mut recipe, &cache, &policy)?;
                let packaging = if recipe.kind.as_deref() == Some("repository") {
                    Some(crate::repository::prepare_with_inputs(
                        &job.path,
                        &recipe,
                        &environment.suite,
                        &destination,
                        &snapshots,
                    )?)
                } else if recipe.artifact_type() && recipe.pkgver.is_some() {
                    Some(crate::backends::artifact::prepare(
                        &recipe,
                        &environment.suite,
                        &destination,
                        &snapshots,
                    )?)
                } else {
                    None
                };
                (packaging, snapshots, false)
            };
            work.jobs.push(WorkJob {
                packaging,
                dependencies,
                recipe,
                inputs: snapshots,
                cargo,
                required_repositories: crate::planner::repository_dependencies(
                    &job.path,
                    &job.recipe,
                    true,
                )?
                .into_iter()
                .map(|path| {
                    let recipe =
                        crate::debscript::Recipe::load(&path).map_err(|e| e.to_string())?;
                    Ok(recipe.binary_names()[0].clone())
                })
                .collect::<Result<_, String>>()?,
            });
        }
        // Runtime repository packages travel with the build results so the
        // client can include activation in the same reviewed APT transaction.
        let mut runtime_repositories = std::collections::BTreeSet::new();
        for job in jobs {
            runtime_repositories.extend(crate::planner::repository_dependencies(
                &job.path,
                &job.recipe,
                true,
            )?);
        }
        for path in runtime_repositories {
            let recipe = crate::debscript::Recipe::load(&path).map_err(|e| e.to_string())?;
            if work
                .jobs
                .iter()
                .any(|job| job.recipe.binary_names() == recipe.binary_names())
            {
                continue;
            }
            let destination = inputs.join(work.jobs.len().to_string());
            let packaging =
                crate::repository::prepare(&path, &recipe, &environment.suite, &destination)?;
            work.jobs.push(WorkJob {
                packaging: Some(packaging),
                dependencies: Vec::new(),
                recipe,
                inputs: Vec::new(),
                cargo: false,
                required_repositories: Vec::new(),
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
        let mut session = Session::check(environment, jobs.len(), cache_root)?
            .with_policy(config.cache_policy()?)
            .on_disk(jobs.iter().any(|job| job.recipe.clean_build_on_disk));
        let cargo_cache = session.cache_directory.join("cargo");
        fs::create_dir_all(&cargo_cache).map_err(|e| e.to_string())?;
        let sources_cache = session.cache_directory.join("sources");
        fs::create_dir_all(&sources_cache).map_err(|e| e.to_string())?;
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
            "--customize-hook=mkdir -p \"$1/sources-cache\"".to_string(),
            format!(
                "--customize-hook=sync-in {} /sources-cache/",
                shell_quote(&sources_cache)?
            ),
            "--customize-hook=mkdir -p \"$1/build\" \"$1/output\" && chmod 700 \"$1/output\""
                .to_string(),
            format!("--customize-hook=sync-in {} /build/", shell_quote(&inputs)?),
            "--customize-hook=mkdir -p \"$1/cargo-cache\"".to_string(),
            format!(
                "--customize-hook=sync-in {} /cargo-cache/",
                shell_quote(&cargo_cache)?
            ),
            "--customize-hook=\"$1/build/control\" --session-worker \"$1\" \"$1/build/work.json\""
                .to_string(),
            format!(
                "--customize-hook=sync-out /output/ {}",
                shell_quote(&result)?
            ),
            format!(
                "--customize-hook=sync-out /cargo-cache/ {}",
                shell_quote(&cargo_cache)?
            ),
            format!(
                "--customize-hook=sync-out /sources-cache/ {}",
                shell_quote(&sources_cache)?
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
    let mut selected = Vec::new();
    let mut published_names = std::collections::BTreeSet::new();
    for group in outputs {
        let records: Vec<Record> = serde_json::from_slice(
            &fs::read(group.join("artifacts.json")).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        if !records.is_empty() {
            published_names.extend(
                records
                    .iter()
                    .filter(|record| !record.debug)
                    .filter_map(|record| record.file.split('_').next().map(String::from)),
            );
            selected.push(group);
        }
    }
    for name in &config.selected_packages {
        if !published_names.contains(name) {
            return Err(t!("plan.package_unknown", name = name).into_owned());
        }
    }
    for selector in &config.selected_optional_groups {
        if !plan
            .optional_group(selector)?
            .iter()
            .any(|name| published_names.contains(name))
        {
            return Err(t!("engine.optional_missing", selector = selector).into_owned());
        }
    }
    if selected.is_empty() {
        return Err(t!("engine.output_invalid").into_owned());
    }
    crate::output::publish_checked(&selected, output, || cancellation.check())
}

pub(crate) fn target(root: &Path, program: &str) -> Command {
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

pub(crate) fn checked(command: &mut Command) -> Result<(), String> {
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
    let mut install = target(root, "/usr/bin/apt-get");
    install.args([
        "-y",
        "--no-install-recommends",
        "install",
        "build-essential",
        "debhelper",
        "git",
        "passwd",
        "curl",
    ]);
    if work
        .jobs
        .iter()
        .any(|job| job.recipe.kind.as_deref() == Some("appimage") && job.recipe.pkgver.is_none())
    {
        install.arg("squashfs-tools");
    }
    checked(&mut install)?;
    if work.lintian {
        checked(target(root, "/usr/bin/apt-get").args([
            "-y",
            "--no-install-recommends",
            "install",
            "lintian",
        ]))?;
    }
    let mut built: Vec<BuiltJob> = Vec::new();
    let mut records = Vec::new();
    let mut runtime_dependencies = std::collections::BTreeMap::new();
    for (index, job) in work.jobs.iter().enumerate() {
        if let Some(translation) = &job.recipe.translation {
            crate::translated_sources::check_kernel(root, translation)?;
        }
        let directory = format!("/build/{index}");
        let uid = (50000 + index).to_string();
        let name = format!("builder-{index}");
        let mut install_names = BTreeSet::new();
        let mut build_names = BTreeSet::new();
        let mut runtime_names = BTreeSet::new();
        for dependency in &job.dependencies {
            let output = built
                .get(dependency.job)
                .ok_or_else(|| t!("engine.output_invalid").into_owned())?;
            let prerequisite = &work.jobs[dependency.job].recipe;
            let (selected, explicit) = selected_dependency_packages(
                prerequisite,
                &dependency.selection,
                output,
                dependency.build,
            )?;
            if prerequisite.optional_groups.is_empty()
                && dependency.selection == DependencySelection::Primary
            {
                // Flat legacy lists remain available in dependent builds.
                install_names.extend(output.packages.keys().cloned());
            } else {
                install_names.extend(selected.iter().cloned());
            }
            if dependency.build {
                build_names.extend(selected);
            } else if job.recipe.from.as_deref() == Some("git")
                || job.recipe.is_translated()
                || job.recipe.artifact_type()
            {
                runtime_names.extend(selected);
            } else {
                // Native sources retain upstream runtime relations and include explicitly selected binaries.
                runtime_names.extend(explicit);
            }
        }
        expand_dependencies(&mut install_names, &runtime_dependencies);
        let packages: Vec<_> = built
            .iter()
            .flat_map(|job| job.packages.iter())
            .filter(|(name, _)| install_names.contains(*name))
            .map(|(_, path)| path)
            .collect();
        if !packages.is_empty() {
            checked(
                target(root, "/usr/bin/apt-get")
                    .args(["-y", "--no-install-recommends", "install"])
                    .args(packages),
            )?;
        }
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
        let bundle = root.join(directory.trim_start_matches('/'));
        let source_policy = crate::cache::CachePolicy {
            ttl: std::time::Duration::from_secs(work.cache_ttl_seconds),
            force_refresh: work.refresh,
        };
        let mut build_recipe = job.recipe.clone();
        let deferred_version = matches!(build_recipe.kind.as_deref(), Some("deb" | "appimage"))
            && build_recipe.pkgver.is_none();
        let mut prepared_packaging = None;
        let packaging = if let Some(packaging) = &job.packaging {
            packaging
        } else if deferred_version {
            let artifact = bundle.join("artifact.input");
            crate::backends::artifact::acquire(
                root,
                &directory,
                &build_recipe,
                &job.inputs,
                &artifact,
                &source_policy,
            )?;
            let version = if build_recipe.kind.as_deref() == Some("appimage") {
                crate::backends::appimage_version::resolve(root, &uid, &directory, &artifact)?
            } else {
                crate::backends::artifact::resolve_deb_version(
                    root,
                    &artifact,
                    &build_recipe,
                    &work.architecture,
                )?
            };
            build_recipe.pkgver = Some(version.clone());
            crate::artifact_metadata::expand_relations(&mut build_recipe, &version)?;
            build_recipe.validate()?;
            let packaging = crate::backends::artifact::prepare(
                &build_recipe,
                &work.suite,
                &bundle,
                &job.inputs,
            )?;
            fs::rename(&artifact, packaging.directory.join("artifact.input"))
                .map_err(|error| error.to_string())?;
            prepared_packaging.insert(packaging)
        } else {
            let descriptor = crate::sources_debian::acquire_cached(
                root,
                &directory,
                &job.recipe,
                &job.inputs,
                &source_policy,
            )?;
            checked(target(root, "/usr/bin/chown").args([
                "-R",
                &format!("{uid}:65534"),
                &directory,
            ]))?;
            let descriptor = format!(
                "/{}",
                descriptor
                    .strip_prefix(root)
                    .map_err(|e| e.to_string())?
                    .display()
            );
            checked(
                unprivileged(root, &uid, &directory, &directory, "dpkg-source").args([
                    "--require-strong-checksums",
                    "-x",
                    &descriptor,
                    "source",
                ]),
            )?;
            for input in job.inputs.iter().filter(|input| input.field == "patches") {
                crate::sources::verify_file_sha256(
                    &root
                        .join(directory.trim_start_matches('/'))
                        .join(&input.snapshot),
                    &input.sha256,
                )?;
                let patch = format!("{directory}/{}", input.snapshot.display());
                checked(
                    unprivileged(
                        root,
                        &uid,
                        &directory,
                        &format!("{directory}/source"),
                        "patch",
                    )
                    .args(["--strip=1", "--batch", "--forward", "--fuzz=0"])
                    .arg(format!("--input={patch}")),
                )?;
            }
            let packaging = crate::sources_debian::adapt(
                root,
                &directory,
                &job.recipe,
                &job.inputs,
                &work.suite,
            )?;
            // This local value lives until collection at the end of the job.
            prepared_packaging.insert(packaging)
        };
        crate::metadata::require_repositories(
            &root
                .join(directory.trim_start_matches('/'))
                .join("source/debian/control"),
            &job.required_repositories,
        )?;
        crate::sources_debian::add_local_dependencies(
            &root
                .join(directory.trim_start_matches('/'))
                .join("source/debian/control"),
            &build_names.into_iter().collect::<Vec<_>>(),
            &runtime_names.into_iter().collect::<Vec<_>>(),
        )?;
        checked(target(root, "/usr/bin/apt-get").args([
            "-y",
            "--no-install-recommends",
            "build-dep",
            &format!("{directory}/source"),
        ]))?;
        if job.recipe.artifact_type()
            && job.recipe.kind.as_deref() != Some("meta")
            && !deferred_version
        {
            crate::backends::artifact::acquire(
                root,
                &directory,
                &job.recipe,
                &job.inputs,
                &bundle.join("source/debian/artifact.input"),
                &source_policy,
            )?;
        }
        // A separate PID namespace kills all remaining descendants when its
        // init exits, without touching another session using the same UID map.
        if let Some(translation) = &job.recipe.translation {
            crate::translated_sources::acquire(
                root,
                &directory,
                &uid,
                translation,
                &job.inputs,
                &source_policy,
            )?;
        }
        if job.cargo {
            merge_tree(
                &root.join("cargo-cache/registry/cache"),
                &root
                    .join(directory.trim_start_matches('/'))
                    .join(".cargo/registry/cache"),
            )?;
            checked(target(root, "/usr/bin/chown").args([
                "-R",
                &format!("{uid}:65534"),
                &directory,
            ]))?;
            let manifest = format!(
                "{directory}/source/{}/Cargo.toml",
                job.recipe.sourcedir.as_deref().unwrap_or(".")
            );
            let fetched = checked(
                unprivileged(root, &uid, &directory, &directory, "cargo").args([
                    "fetch",
                    "--locked",
                    "--manifest-path",
                    &manifest,
                ]),
            );
            merge_tree(
                &root
                    .join(directory.trim_start_matches('/'))
                    .join(".cargo/registry/cache"),
                &root.join("cargo-cache/registry/cache"),
            )?;
            fetched?;
        }
        checked(target(root, "/usr/bin/chown").args(["-R", &format!("{uid}:65534"), &directory]))?;
        let available = crate::parallelism::target_nproc(root)?;
        let jobs = job.recipe.build_jobs(available)?;
        eprintln!(
            "{}",
            t!(
                "engine.parallelism",
                name = job.recipe.pkgname.as_str(),
                jobs = jobs,
                available = available
            )
        );
        let mut build = unprivileged(
            root,
            &uid,
            &directory,
            &format!("{directory}/source"),
            "dpkg-buildpackage",
        );
        build.args(["-b", "-us", "-uc", &format!("-j{jobs}")]);
        build.env("DEB_BUILD_OPTIONS", format!("parallel={jobs}"));
        build.env("CARGO_BUILD_JOBS", jobs.to_string());
        build.env(
            "MAKEDEBPKG_NATIVE_ARCH",
            work.native_architecture
                .as_deref()
                .unwrap_or(&work.architecture),
        );
        if matches!(
            job.recipe.kind.as_deref(),
            Some("binary" | "appimage" | "deb")
        ) {
            crate::backends::artifact::execute(
                root,
                &uid,
                &directory,
                &build_recipe,
                packaging,
                &work.architecture,
            )?;
        }
        if job.recipe.kind.as_deref() != Some("deb") {
            checked(&mut build)?;
        }
        if work.lintian {
            let mut lintian = unprivileged(root, &uid, &directory, &directory, "lintian");
            lintian.args(["--fail-on", "error"]);
            for entry in fs::read_dir(&bundle).map_err(|error| error.to_string())? {
                let entry = entry.map_err(|error| error.to_string())?;
                if entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "deb")
                {
                    lintian.arg(Path::new(&directory).join(entry.file_name()));
                }
            }
            checked(&mut lintian)?;
        }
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
        let artifacts = crate::backends::debian::collect(
            &protected,
            packaging,
            &work.architecture,
            Some(root),
        )?;
        let mut local = BuiltJob::default();
        let optional_names = job.recipe.optional_names();
        for (debug, paths) in [
            (false, artifacts.packages),
            (true, artifacts.debug_packages),
        ] {
            for path in paths {
                if !debug {
                    let name = path
                        .file_name()
                        .and_then(|value| value.to_str())
                        .and_then(|value| value.split('_').next())
                        .ok_or_else(|| t!("engine.output_invalid").into_owned())?;
                    if runtime_dependencies
                        .insert(name.to_string(), binary_dependencies(root, &path)?)
                        .is_some()
                    {
                        return Err(t!("engine.output_conflict", name = name).into_owned());
                    }
                    if !optional_names.iter().any(|optional| optional == name) {
                        local.primary.push(name.to_string());
                    }
                }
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
                    let name = file
                        .split('_')
                        .next()
                        .expect("validated artifact name")
                        .to_string();
                    local.packages.insert(name, Path::new("/output").join(file));
                }
            }
        }
        // Native sources may also produce validated but unrequested binaries.
        fs::remove_dir_all(&protected).map_err(|e| e.to_string())?;
        built.push(local);
    }
    let mut selected = if work.selected_packages.is_empty() {
        built
            .into_iter()
            .flat_map(|job| job.primary)
            .collect::<Vec<_>>()
    } else {
        work.selected_packages
    };
    selected.extend(work.selected_optional_packages);
    retain_selected(&mut records, &runtime_dependencies, &selected);
    fs::write(
        root.join("output/artifacts.json"),
        serde_json::to_vec(&records).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn selected_dependency_packages(
    recipe: &crate::debscript::Recipe,
    selection: &DependencySelection,
    output: &BuiltJob,
    build: bool,
) -> Result<(BTreeSet<String>, Vec<String>), String> {
    let mut selected: BTreeSet<_> = output.primary.iter().cloned().collect();
    let extra = match selection {
        DependencySelection::Primary if build => recipe
            .optional_groups
            .get("dev")
            .into_iter()
            .flatten()
            .filter(|name| output.packages.contains_key(*name))
            .cloned()
            .collect(),
        DependencySelection::Primary => Vec::new(),
        DependencySelection::Group(group) => {
            let selector = format!("{}:{group}", recipe.pkgname);
            let names = recipe
                .optional_groups
                .get(group)
                .ok_or_else(|| t!("plan.optional_unknown", selector = &selector).into_owned())?;
            let available: Vec<_> = names
                .iter()
                .filter(|name| output.packages.contains_key(*name))
                .cloned()
                .collect();
            if available.is_empty() {
                return Err(t!("engine.optional_missing", selector = selector).into_owned());
            }
            available
        }
        DependencySelection::Package(name) => {
            if !output.packages.contains_key(name) {
                return Err(t!(
                    "engine.dependency_package_missing",
                    name = name,
                    recipe = recipe.pkgname.as_str()
                )
                .into_owned());
            }
            selected.clear();
            vec![name.clone()]
        }
    };
    selected.extend(extra.iter().cloned());
    Ok((selected, extra))
}

fn binary_dependencies(
    root: &Path,
    path: &Path,
) -> Result<std::collections::BTreeSet<String>, String> {
    let relative = Path::new("/").join(path.strip_prefix(root).map_err(|e| e.to_string())?);
    let mut names = std::collections::BTreeSet::new();
    for field in ["Depends", "Pre-Depends", "X-Debstall-Required-Repositories"] {
        let output = target(root, "/usr/bin/dpkg-deb")
            .arg("--field")
            .arg(&relative)
            .arg(field)
            .stdout(Stdio::piped())
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(t!("engine.output_invalid").into_owned());
        }
        let text = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
        if field == "X-Debstall-Required-Repositories" {
            names.extend(text.split_whitespace().map(String::from));
        } else {
            for value in text.split(',').filter(|value| !value.trim().is_empty()) {
                let relation = crate::dependencies::Relation::parse("depends", value.trim())?;
                names.extend(
                    relation
                        .alternatives
                        .into_iter()
                        .map(|dependency| dependency.name),
                );
            }
        }
    }
    Ok(names)
}

fn retain_selected(
    records: &mut Vec<Record>,
    dependencies: &std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    selected: &[String],
) {
    let mut names: std::collections::BTreeSet<_> = selected.iter().cloned().collect();
    expand_dependencies(&mut names, dependencies);
    records.retain(|record| {
        let package = record.file.split('_').next().unwrap_or("");
        let package = if record.debug {
            package.strip_suffix("-dbgsym").unwrap_or(package)
        } else {
            package
        };
        names.contains(package)
    });
}

fn expand_dependencies(
    names: &mut BTreeSet<String>,
    dependencies: &BTreeMap<String, BTreeSet<String>>,
) {
    loop {
        let before = names.len();
        let extra: Vec<_> = names
            .iter()
            .filter_map(|name| dependencies.get(name))
            .flatten()
            .cloned()
            .collect();
        names.extend(extra);
        if names.len() == before {
            break;
        }
    }
}

fn merge_tree(source: &Path, destination: &Path) -> Result<(), String> {
    if !source.exists() {
        return Ok(());
    }
    if !source
        .symlink_metadata()
        .map_err(|e| e.to_string())?
        .is_dir()
    {
        return Err(t!("engine.output_invalid").into_owned());
    }
    fs::create_dir_all(destination).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(source).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let target = destination.join(entry.file_name());
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            merge_tree(&entry.path(), &target)?;
        } else if entry.file_type().map_err(|e| e.to_string())?.is_file()
            && entry.path().extension().is_some_and(|ext| ext == "crate")
        {
            if target.exists() {
                if crate::output::digest(&entry.path())? != crate::output::digest(&target)? {
                    return Err(t!("engine.output_invalid").into_owned());
                }
            } else {
                crate::output::snapshot(&entry.path(), &target)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn unprivileged(
    root: &Path,
    uid: &str,
    directory: &str,
    current_dir: &str,
    program: &str,
) -> Command {
    let mut command = Command::new("unshare");
    command
        .args(["--pid", "--fork", "--kill-child=KILL"])
        .arg("chroot")
        .args(["--userspec", &format!("{uid}:65534"), "--groups=65534"])
        .arg(root)
        .args(["/usr/bin/env", "--chdir", current_dir, program])
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("HOME", directory)
        .env("LC_ALL", "C.UTF-8")
        .stdout(Stdio::from(std::io::stderr()));
    command
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    #[test]
    fn grouped_prerequisite_installs_main_and_requested_group_with_runtime_closure() {
        let recipe = crate::debscript::Recipe::parse(Path::new("library.debscript"), "pkgname='library'\nsource='library'\nfrom='sid'\npackage.optional.dev=['library-dev','library-foreign']\npackage.optional.tests=['library-tests']\npackage.optional.data=['library-common']\n").unwrap();
        let output = BuiltJob {
            packages: ["library", "library-dev", "library-tests", "library-common"]
                .into_iter()
                .map(|name| {
                    (
                        name.into(),
                        PathBuf::from(format!("/output/{name}_1_all.deb")),
                    )
                })
                .collect(),
            primary: vec!["library".into()],
        };
        let (mut selected, group) = selected_dependency_packages(
            &recipe,
            &DependencySelection::Group("dev".into()),
            &output,
            true,
        )
        .unwrap();
        assert_eq!(group, ["library-dev"]);
        let dependencies = [("library-dev".into(), ["library-common".into()].into())].into();
        expand_dependencies(&mut selected, &dependencies);
        assert_eq!(
            selected,
            [
                "library".into(),
                "library-dev".into(),
                "library-common".into()
            ]
            .into()
        );
        assert!(
            selected_dependency_packages(
                &recipe,
                &DependencySelection::Group("unknown".into()),
                &output,
                true,
            )
            .is_err()
        );
        let (mut exact, explicit) = selected_dependency_packages(
            &recipe,
            &DependencySelection::Package("library-dev".into()),
            &output,
            true,
        )
        .unwrap();
        assert_eq!(explicit, ["library-dev"]);
        expand_dependencies(&mut exact, &dependencies);
        assert_eq!(
            exact,
            ["library-dev".into(), "library-common".into()].into()
        );
        assert!(
            selected_dependency_packages(
                &recipe,
                &DependencySelection::Package("library-foreign".into()),
                &output,
                true,
            )
            .is_err()
        );

        let directory = tempfile::tempdir().unwrap();
        let control = directory.path().join("control");
        fs::write(&control, "Source: app\nBuild-Depends: debhelper-compat (= 13)\n\nPackage: app\nDepends: ${misc:Depends}\nDescription: Application\n").unwrap();
        crate::sources_debian::add_local_dependencies(
            &control,
            &["library".into(), "library-dev".into()],
            &["library".into()],
        )
        .unwrap();
        let text = fs::read_to_string(control).unwrap();
        assert!(text.contains("Build-Depends: debhelper-compat (= 13), library, library-dev"));
        assert!(text.contains("Depends: ${misc:Depends}, library\n"));
    }

    #[test]
    fn bare_build_reference_includes_dev_group_but_runtime_and_explicit_references_keep_their_selection()
     {
        let recipe = crate::debscript::Recipe::parse(Path::new("library.debscript"), "pkgname='library'\nsource='library'\nfrom='sid'\npackage.optional.dev=['library-dev','library-foreign']\npackage.optional.tests=['library-tests']\n").unwrap();
        let output = BuiltJob {
            packages: ["library", "library-dev", "library-tests"]
                .into_iter()
                .map(|name| {
                    (
                        name.into(),
                        PathBuf::from(format!("/output/{name}_1_all.deb")),
                    )
                })
                .collect(),
            primary: vec!["library".into()],
        };
        let (build, _) =
            selected_dependency_packages(&recipe, &DependencySelection::Primary, &output, true)
                .unwrap();
        assert_eq!(build, ["library".into(), "library-dev".into()].into());
        let (runtime, _) =
            selected_dependency_packages(&recipe, &DependencySelection::Primary, &output, false)
                .unwrap();
        assert_eq!(runtime, ["library".into()].into());
        let (explicit, _) = selected_dependency_packages(
            &recipe,
            &DependencySelection::Group("tests".into()),
            &output,
            true,
        )
        .unwrap();
        assert_eq!(explicit, ["library".into(), "library-tests".into()].into());
        let (exact, _) = selected_dependency_packages(
            &recipe,
            &DependencySelection::Package("library-tests".into()),
            &output,
            true,
        )
        .unwrap();
        assert_eq!(exact, ["library-tests".into()].into());
        let without_dev = BuiltJob {
            packages: [("library".into(), PathBuf::from("/output/library_1_all.deb"))].into(),
            primary: vec!["library".into()],
        };
        let (available, _) = selected_dependency_packages(
            &recipe,
            &DependencySelection::Primary,
            &without_dev,
            true,
        )
        .unwrap();
        assert_eq!(available, ["library".into()].into());
    }

    #[test]
    fn selected_outputs_keep_transitive_runtime_dependencies_and_matching_debug_only() {
        let mut records: Vec<Record> = [
            "app",
            "app-dbgsym",
            "library",
            "library-dbgsym",
            "repository-repo",
            "build-tool",
            "unused",
            "unused-dbgsym",
        ]
        .into_iter()
        .map(|name| Record {
            file: format!("{name}_1_all.deb"),
            sha256: "digest".into(),
            debug: name.ends_with("-dbgsym"),
        })
        .collect();
        let graph = [
            ("app".into(), ["library".into()].into()),
            (
                "library".into(),
                ["app".into(), "repository-repo".into()].into(),
            ),
        ]
        .into();
        retain_selected(&mut records, &graph, &["app".into()]);
        assert_eq!(records.len(), 5);
        assert!(
            records
                .iter()
                .all(|record| !record.file.starts_with("unused")
                    && !record.file.starts_with("build-tool"))
        );
    }
}
