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

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Environment {
    pub suite: String,
    pub architecture: String,
    pub backports: bool,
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
        for path in &ordered_paths(paths)? {
            let canonical = std::fs::canonicalize(path)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            if !seen.insert(canonical.clone()) {
                return Err(t!("plan.duplicate", path = path.display()).into_owned());
            }
            // Read once. A recipe's identity and metadata must be identical across architectures.
            let text = std::fs::read_to_string(&canonical)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            let recipe = Recipe::parse(path, &text).map_err(|e| e.to_string())?;
            crate::sources::inspect_local_inputs(&canonical, &recipe)
                .map_err(|message| format!("{}: {message}", path.display()))?;
            let suite = resolve_suite(path, &recipe, config)?;
            for architecture in &architectures {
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
                };
                let jobs = groups.entry(environment).or_default();
                for name in recipe.pkgname.as_slice() {
                    if let Some(previous) = jobs
                        .iter()
                        .find(|job| job.recipe.pkgname.as_slice().contains(name))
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
        Ok(Self { groups })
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
                    job.recipe.pkgname.as_slice().join(", ")
                );
                if !job.recipe.pacbuilddeps.is_empty() || !job.recipe.pacdeps.is_empty() {
                    println!("    {}", t!("plan.local_dependencies"));
                }
            }
        }
        println!("{}", t!("plan.not_executed"));
    }
}

pub fn local_dependencies(path: &Path, recipe: &Recipe) -> Result<Vec<PathBuf>, String> {
    recipe
        .build_recipes
        .iter()
        .chain(&recipe.runtime_recipes)
        .map(|name| {
            if !name.ends_with(".debscript") {
                return Err(t!("engine.dependency_format", path = name).into_owned());
            }
            path.parent()
                .expect("recipe parent")
                .join(name)
                .canonicalize()
                .map_err(|e| e.to_string())
        })
        .collect()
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
