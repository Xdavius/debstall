// SPDX-License-Identifier: GPL-3.0-or-later

//! Resolve compatible build groups without creating build environments.

use rust_i18n::t;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::config::{self, Config};
use crate::debscript::Recipe;

pub mod cargo;
pub mod debian;
pub mod dkms;
#[cfg(feature = "pacstall")]
pub(crate) mod pacscript;
pub(crate) mod standard;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecipeFormat {
    Debscript,
    Pacscript,
}

impl RecipeFormat {
    pub fn from_path(path: &Path) -> Result<Self, String> {
        match path.extension().and_then(|extension| extension.to_str()) {
            Some("debscript") => Ok(Self::Debscript),
            #[cfg(feature = "pacstall")]
            Some("pacscript") => Ok(Self::Pacscript),
            #[cfg(not(feature = "pacstall"))]
            Some("pacscript") => Err(t!("pacscript.disabled").into_owned()),
            _ => Err(t!("engine.dependency_format", path = path.display()).into_owned()),
        }
    }
}

/// A local recipe path can optionally select a group or a binary package.
pub(crate) fn dependency_reference(value: &str) -> Result<(&str, Option<&str>), String> {
    let (path, selector) = match value.rsplit_once(':') {
        Some((path, selector))
            if matches!(
                Path::new(path).extension().and_then(|ext| ext.to_str()),
                Some("debscript" | "pacscript")
            ) =>
        {
            let valid = if let Some(name) = selector.strip_prefix("package=") {
                crate::dependencies::package_name(name)
            } else {
                config::valid_optional_group(selector)
                    || crate::dependencies::package_name(selector)
            };
            if !valid {
                return Err(t!("recipe.dependency_selector", selector = selector).into_owned());
            }
            (path, Some(selector))
        }
        _ => (value, None),
    };
    RecipeFormat::from_path(Path::new(path))?;
    Ok((path, selector))
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum DependencySelection {
    Primary,
    Group(String),
    Package(String),
}

pub(crate) fn resolve_dependency_selection(
    recipe: &Recipe,
    selector: Option<&str>,
) -> Result<DependencySelection, String> {
    let Some(selector) = selector else {
        return Ok(DependencySelection::Primary);
    };
    if recipe.optional_groups.contains_key(selector) {
        return Ok(DependencySelection::Group(selector.into()));
    }
    let name = selector.strip_prefix("package=").unwrap_or(selector);
    if recipe.binary_names().iter().any(|binary| binary == name)
        || (selector.starts_with("package=")
            && crate::dependencies::package_name(name)
            && (recipe.automatic_packages() || recipe.is_pacscript()))
    {
        return Ok(DependencySelection::Package(name.into()));
    }
    Err(t!(
        "plan.dependency_selector_unknown",
        selector = format!("{}:{selector}", recipe.pkgname)
    )
    .into_owned())
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Environment {
    pub suite: String,
    pub architecture: String,
    pub backports: bool,
    pub repositories: Vec<PathBuf>,
}

#[derive(Debug)]
pub struct Job {
    pub path: PathBuf,
    pub recipe: Recipe,
}

#[derive(Debug)]
pub struct Plan {
    pub groups: BTreeMap<Environment, Vec<Job>>,
}

impl Plan {
    pub fn prepare(paths: &[PathBuf], config: &Config) -> Result<Self, String> {
        if paths.is_empty() {
            return Err(t!("plan.recipe_required").into());
        }
        if config
            .suite
            .iter()
            .chain(&config.default_suite)
            .any(|s| !config::valid_target(s) || s == "all")
        {
            return Err(t!("plan.suite").into());
        }
        for architecture in config
            .architectures
            .iter()
            .chain(&config.default_architectures)
        {
            if !config::valid_target(architecture) || matches!(architecture.as_str(), "any" | "all")
            {
                return Err(t!("plan.arch").into());
            }
        }
        let architectures: BTreeSet<String> = if config.architectures.is_empty() {
            if config.default_architectures.is_empty() {
                [config::native_architecture()?].into()
            } else {
                config.default_architectures.iter().cloned().collect()
            }
        } else {
            config.architectures.iter().cloned().collect()
        };
        let mut groups: BTreeMap<Environment, Vec<Job>> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let paths = ordered_paths(paths)?;
        let repositories = repository_profiles(&paths)?;
        for path in &paths {
            let canonical = std::fs::canonicalize(path)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            if !seen.insert(canonical.clone()) {
                return Err(t!("plan.duplicate", path = path.display()).into_owned());
            }
            // Read once, then resolve declarative variants for each target.
            let text = std::fs::read_to_string(&canonical)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            let recipe = Recipe::parse(path, &text).map_err(|e| e.to_string())?;
            let suite = resolve_suite(path, &recipe, config)?;
            for architecture in &architectures {
                let recipe = recipe.for_target(&suite, architecture)?;
                crate::sources::inspect_local_inputs(&canonical, &recipe)
                    .map_err(|message| format!("{}: {message}", path.display()))?;
                #[cfg(feature = "pacstall")]
                if let Some(program) = &recipe.pacscript {
                    for metadata in program.package_maps().values() {
                        let allowed = crate::pacscript::values(metadata, "arch");
                        if !allowed.is_empty()
                            && !allowed.iter().any(|a| {
                                a == "all"
                                    || a == "any"
                                    || crate::pacscript_context::debian_architecture(a)
                                        == architecture
                            })
                        {
                            return Err(t!(
                                "plan.arch_conflict",
                                path = path.display(),
                                architecture = architecture
                            )
                            .into_owned());
                        }
                    }
                }
                if !recipe.arch.is_empty()
                    && !recipe
                        .arch
                        .iter()
                        .any(|a| a == "all" || a == "any" || a == architecture)
                {
                    return Err(t!(
                        "plan.arch_conflict",
                        path = path.display(),
                        architecture = architecture
                    )
                    .into_owned());
                }
                let environment = Environment {
                    suite: suite.clone(),
                    architecture: architecture.clone(),
                    backports: recipe.debian_backports || config.backports,
                    repositories: repositories[&canonical].iter().cloned().collect(),
                };
                let jobs = groups.entry(environment).or_default();
                for name in &recipe.binary_names() {
                    if let Some(previous) = jobs
                        .iter()
                        .find(|job| job.recipe.binary_names().contains(name))
                    {
                        return Err(t!(
                            "plan.output_conflict",
                            path = path.display(),
                            name = name,
                            previous = previous.path.display()
                        )
                        .into_owned());
                    }
                }
                jobs.push(Job {
                    path: canonical.clone(),
                    recipe: recipe.clone(),
                });
            }
        }
        for jobs in groups.values() {
            let present: BTreeSet<_> = jobs.iter().map(|job| job.path.clone()).collect();
            for job in jobs {
                for dependency in local_dependencies(&job.path, &job.recipe)? {
                    if !present.contains(&dependency) {
                        return Err(t!(
                            "engine.incompatible",
                            path = job.path.display(),
                            dependency = dependency.display()
                        )
                        .into_owned());
                    }
                }
            }
        }
        for name in &config.selected_packages {
            if !groups.values().flatten().any(|job| {
                if job.recipe.automatic_packages() {
                    !job.recipe.patches.is_empty()
                        || crate::sources_debian::local_binary_names(&job.path, &job.recipe)
                            .is_none_or(|names| names.contains(name))
                } else {
                    job.recipe.binary_names().contains(name)
                }
            }) {
                return Err(t!("plan.package_unknown", name = name).into_owned());
            }
        }
        let plan = Self { groups };
        for selector in &config.selected_optional_groups {
            plan.optional_group(selector)?;
        }
        Ok(plan)
    }

    pub(crate) fn optional_group(&self, selector: &str) -> Result<&[String], String> {
        let (recipe, group) = config::optional_selector(selector)
            .ok_or_else(|| t!("cli.optional_value").into_owned())?;
        let mut jobs = self
            .groups
            .values()
            .flatten()
            .filter(|job| job.recipe.pkgname == recipe);
        let job = jobs
            .next()
            .ok_or_else(|| t!("plan.optional_unknown", selector = selector).into_owned())?;
        if jobs.any(|other| other.path != job.path) {
            return Err(t!("plan.optional_ambiguous", selector = selector).into_owned());
        }
        job.recipe
            .optional_groups
            .get(group)
            .map(Vec::as_slice)
            .ok_or_else(|| t!("plan.optional_unknown", selector = selector).into_owned())
    }

    pub fn print(&self) {
        for (index, (environment, jobs)) in self.groups.iter().enumerate() {
            println!(
                "{}",
                t!(
                    "plan.group",
                    index = index + 1,
                    suite = &environment.suite,
                    architecture = &environment.architecture,
                    enabled = if environment.backports {
                        t!("common.yes")
                    } else {
                        t!("common.no")
                    }
                )
            );
            for job in jobs {
                println!(
                    "  {} → {}",
                    job.path.display(),
                    if job.recipe.automatic_packages() {
                        t!(
                            "plan.automatic_packages",
                            name = job.recipe.pkgname.as_str()
                        )
                        .into_owned()
                    } else {
                        job.recipe.primary_packages().join(", ")
                    }
                );
                if !job.recipe.optional_packages.is_empty() {
                    println!(
                        "    {}",
                        t!(
                            "plan.optional_packages",
                            names = job.recipe.optional_packages.join(", ")
                        )
                    );
                }
                for (group, names) in &job.recipe.optional_groups {
                    println!(
                        "    {}",
                        t!(
                            "plan.optional_group",
                            group = group,
                            names = names.join(", ")
                        )
                    );
                }
                for (field, references) in [
                    ("extramakedepends", &job.recipe.extramakedepends),
                    ("extradepends", &job.recipe.extradepends),
                ] {
                    for reference in references {
                        let Ok((path, selector)) = dependency_reference(reference) else {
                            continue;
                        };
                        if selector.is_some() {
                            println!("    {field}: {reference}");
                        } else if field == "extramakedepends"
                            && job
                                .path
                                .parent()
                                .and_then(|parent| parent.join(path).canonicalize().ok())
                                .is_some_and(|path| {
                                    jobs.iter().any(|dependency| {
                                        dependency.path == path
                                            && dependency.recipe.optional_groups.contains_key("dev")
                                    })
                                })
                        {
                            println!("    {field}: {reference} ({})", t!("plan.automatic_dev"));
                        }
                    }
                }
            }
        }
        println!("{}", t!("plan.not_executed"));
    }
}

pub fn local_dependencies(path: &Path, recipe: &Recipe) -> Result<Vec<PathBuf>, String> {
    Ok(extra_recipes(path, recipe, false)?
        .into_iter()
        .filter(|(_, recipe)| recipe.kind.as_deref() != Some("repository"))
        .map(|(path, _)| path)
        .collect())
}

pub(crate) fn repository_dependencies(
    path: &Path,
    recipe: &Recipe,
    runtime_only: bool,
) -> Result<Vec<PathBuf>, String> {
    extra_recipes(path, recipe, runtime_only)?
        .into_iter()
        .filter(|(_, recipe)| recipe.kind.as_deref() == Some("repository"))
        .map(|(path, recipe)| {
            crate::repository::validate(&recipe)?;
            Ok(path)
        })
        .collect()
}

fn extra_recipes(
    path: &Path,
    recipe: &Recipe,
    runtime_only: bool,
) -> Result<Vec<(PathBuf, Recipe)>, String> {
    recipe
        .extramakedepends
        .iter()
        .filter(|_| !runtime_only)
        .chain(&recipe.extradepends)
        .map(|name| {
            let (name, selector) = dependency_reference(name)?;
            let path = path
                .parent()
                .expect("recipe parent")
                .join(name)
                .canonicalize()
                .map_err(|e| e.to_string())?;
            let recipe = Recipe::load(&path).map_err(|e| e.to_string())?;
            resolve_dependency_selection(&recipe, selector)?;
            Ok((path, recipe))
        })
        .collect()
}

/// A recipe and its ordinary prerequisites share the repository configuration
/// needed by their connected dependency graph, while independent jobs stay separate.
fn repository_profiles(paths: &[PathBuf]) -> Result<BTreeMap<PathBuf, BTreeSet<PathBuf>>, String> {
    let mut profiles = BTreeMap::<PathBuf, BTreeSet<PathBuf>>::new();
    let mut edges = Vec::new();
    for path in paths {
        let recipe = Recipe::load(path).map_err(|e| e.to_string())?;
        profiles.insert(
            path.clone(),
            repository_dependencies(path, &recipe, false)?
                .into_iter()
                .collect(),
        );
        for (dependency, _) in extra_recipes(path, &recipe, false)? {
            if paths.contains(&dependency) {
                edges.push((path.clone(), dependency));
            }
        }
    }
    loop {
        let mut changed = false;
        for (left, right) in &edges {
            let combined: BTreeSet<_> = profiles[left].union(&profiles[right]).cloned().collect();
            for path in [left, right] {
                if profiles[path] != combined {
                    profiles.insert(path.clone(), combined.clone());
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    Ok(profiles)
}

fn ordered_paths(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    fn visit(
        path: PathBuf,
        active: &mut BTreeSet<PathBuf>,
        done: &mut BTreeSet<PathBuf>,
        ordered: &mut Vec<PathBuf>,
    ) -> Result<(), String> {
        if active.contains(&path) {
            return Err(t!("engine.cycle", path = path.display()).into_owned());
        }
        if done.contains(&path) {
            return Ok(());
        }
        active.insert(path.clone());
        let recipe = Recipe::load(&path).map_err(|e| e.to_string())?;
        for dependency in local_dependencies(&path, &recipe)? {
            visit(dependency, active, done, ordered)?;
        }
        active.remove(&path);
        done.insert(path.clone());
        ordered.push(path);
        Ok(())
    }
    let mut requested = BTreeSet::new();
    let mut ordered = Vec::new();
    let mut active = BTreeSet::new();
    let mut done = BTreeSet::new();
    for path in paths {
        let canonical = path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if !requested.insert(canonical.clone()) {
            return Err(t!("plan.duplicate", path = path.display()).into_owned());
        }
        visit(canonical, &mut active, &mut done, &mut ordered)?;
    }
    Ok(ordered)
}

fn resolve_suite(path: &Path, recipe: &Recipe, config: &Config) -> Result<String, String> {
    let target = recipe.target.as_deref().filter(|target| *target != "all");
    match (target, config.suite.as_deref()) {
        (Some(target), Some(suite)) if target != suite => Err(t!(
            "plan.target_conflict",
            path = path.display(),
            target = target,
            suite = suite
        )
        .into_owned()),
        (Some(target), _) => Ok(target.into()),
        (None, Some(suite)) => Ok(suite.into()),
        (None, None) => config
            .default_suite
            .clone()
            .map(Ok)
            .unwrap_or_else(config::native_suite),
    }
}
