// SPDX-License-Identifier: GPL-3.0-or-later

//! Parse command-line options before reading recipes or preparing groups.

use rust_i18n::t;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::config::Config;

#[derive(PartialEq)]
enum Mode {
    Build,
    Validate,
    Plan,
    CheckChroots,
}

struct Options {
    mode: Mode,
    config: Config,
    paths: Vec<PathBuf>,
    config_path: Option<PathBuf>,
    output: PathBuf,
    print0: bool,
}

pub fn run(arguments: impl IntoIterator<Item = OsString>) -> ExitCode {
    crate::i18n::initialize();
    let arguments: Vec<_> = arguments.into_iter().collect();
    if arguments.first().is_some_and(|argument| {
        argument == "--shell-metadata" || argument == "--candidate-row" || argument == "--metadata"
    }) {
        if arguments.len() != 2 {
            return ExitCode::from(2);
        }
        let path = PathBuf::from(&arguments[1]);
        return match crate::debscript::Recipe::load(&path) {
            Ok(recipe) => {
                if arguments[0] == "--shell-metadata" {
                    print!("{}", crate::metadata::shell(&recipe));
                } else if arguments[0] == "--candidate-row" {
                    println!("{}", crate::metadata::candidate(&path, &recipe));
                } else {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&recipe).expect("recipe serialization")
                    );
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    if arguments
        .first()
        .is_some_and(|argument| argument == "--target-worker")
    {
        if arguments.len() != 4 {
            return ExitCode::from(2);
        }
        return match crate::target_worker::worker(
            &PathBuf::from(&arguments[1]),
            &arguments[2].to_string_lossy(),
            &arguments[3].to_string_lossy(),
        ) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("makedebpkg: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if arguments
        .first()
        .is_some_and(|argument| argument == "--session-worker")
    {
        if arguments.len() != 3 {
            return ExitCode::from(2);
        }
        return match crate::engine::worker(
            &PathBuf::from(&arguments[1]),
            &PathBuf::from(&arguments[2]),
        ) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("makedebpkg: {error}");
                let root = PathBuf::from(&arguments[1]);
                if root != std::path::Path::new("/")
                    && root.join("tmp/makedebpkg-rs-session-check").is_file()
                    && std::fs::write(root.join("build/failed"), &error).is_ok()
                {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                }
            }
        };
    }
    if arguments.is_empty()
        || (arguments.len() == 1 && (arguments[0] == "--help" || arguments[0] == "-h"))
    {
        return print_help();
    }
    if arguments.len() == 1 && (arguments[0] == "--version" || arguments[0] == "-V") {
        println!("makedebpkg {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if arguments
        .first()
        .is_some_and(|argument| argument == "--git-sha256" || argument == "--git-sha512")
    {
        if !(2..=3).contains(&arguments.len()) {
            eprintln!("{}", t!("cli.hash_usage"));
            return ExitCode::from(2);
        }
        let revision = match arguments.get(2) {
            None => "HEAD",
            Some(value) => match value.to_str() {
                Some(value) => value,
                None => {
                    eprintln!("{}", t!("cli.hash_usage"));
                    return ExitCode::from(2);
                }
            },
        };
        let repository = PathBuf::from(&arguments[1]);
        let result = if arguments[0] == "--git-sha512" {
            crate::checksums::git_source_sha512(&repository, revision)
        } else {
            crate::sources::git_source_sha256(&repository, revision)
        };
        return match result {
            Ok(value) => {
                println!("{value}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    let Options {
        mode,
        mut config,
        paths,
        config_path,
        output,
        print0,
    } = match parse(arguments) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("makedebpkg: {error}");
            return ExitCode::from(2);
        }
    };
    if mode != Mode::Validate {
        if let Err(error) = load_config(config_path, &mut config) {
            eprintln!("makedebpkg: {error}");
            return ExitCode::FAILURE;
        }
        return match crate::planner::Plan::prepare(&paths, &config) {
            Ok(plan) => {
                if mode == Mode::Build {
                    return match crate::engine::run(&plan, &config, &output)
                        .and_then(|paths| crate::output::print_paths(&paths, print0))
                    {
                        Ok(()) => ExitCode::SUCCESS,
                        Err(error) => {
                            eprintln!("makedebpkg: {error}");
                            ExitCode::FAILURE
                        }
                    };
                }
                if mode == Mode::CheckChroots {
                    return match crate::chroot::check_plan(&plan, &config) {
                        Ok(()) => {
                            println!("{}", t!("session.checked"));
                            ExitCode::SUCCESS
                        }
                        Err(error) => {
                            eprintln!("makedebpkg: {error}");
                            ExitCode::FAILURE
                        }
                    };
                }
                println!(
                    "{}",
                    t!(
                        "plan.cache",
                        directory = config
                            .cache_dir
                            .as_ref()
                            .expect("resolved cache directory")
                            .display(),
                        hours = config
                            .cache_ttl_hours
                            .unwrap_or(crate::config::DEFAULT_CACHE_TTL_HOURS),
                        refresh = if config.refresh {
                            t!("common.yes")
                        } else {
                            t!("common.no")
                        }
                    )
                );
                plan.print();
                if !config.selected_packages.is_empty() {
                    println!(
                        "{}",
                        t!(
                            "plan.selection",
                            names = config.selected_packages.join(", ")
                        )
                    );
                }
                if !config.selected_optional_groups.is_empty() {
                    println!(
                        "{}",
                        t!(
                            "plan.optional_selection",
                            names = config.selected_optional_groups.join(", ")
                        )
                    );
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("makedebpkg: {error}");
                ExitCode::FAILURE
            }
        };
    }
    let mut failed = false;
    for path in paths {
        match crate::debscript::Recipe::load(&path) {
            Ok(_) => println!("{}", t!("cli.valid", path = path.display())),
            Err(error) => {
                eprintln!("{error}");
                failed = true;
            }
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn parse(arguments: Vec<OsString>) -> Result<Options, String> {
    let mut arguments = arguments.into_iter();
    let mut mode = None;
    let mut config = Config::default();
    let mut config_path = None;
    let mut paths = Vec::new();
    let mut literal = false;
    let mut output = None;
    let mut print0 = false;
    while let Some(argument) = arguments.next() {
        if !literal && argument == "--" {
            literal = true;
        } else if !literal
            && (argument == "--validate" || argument == "--plan" || argument == "--check-chroots")
        {
            let selected = if argument == "--check-chroots" {
                Mode::CheckChroots
            } else if argument == "--plan" {
                Mode::Plan
            } else {
                Mode::Validate
            };
            if mode.replace(selected).is_some() {
                return Err(t!("cli.mode").into());
            }
        } else if !literal && (argument == "--suite" || argument == "--arch") {
            let value = arguments
                .next()
                .and_then(|value| value.into_string().ok())
                .filter(|value| {
                    crate::config::valid_target(value) && !matches!(value.as_str(), "any" | "all")
                })
                .ok_or(t!("cli.target_value"))?;
            if argument == "--suite" {
                if config.suite.replace(value).is_some() {
                    return Err(t!("cli.suite_once").into());
                }
            } else {
                config.architectures.push(value);
            }
        } else if !literal && argument == "--package" {
            let value = arguments
                .next()
                .and_then(|value| value.into_string().ok())
                .filter(|value| crate::dependencies::package_name(value))
                .ok_or_else(|| t!("cli.package_value").into_owned())?;
            if !config.selected_packages.contains(&value) {
                config.selected_packages.push(value);
            }
        } else if !literal && argument == "--optional" {
            let value = arguments
                .next()
                .and_then(|value| value.into_string().ok())
                .filter(|value| crate::config::optional_selector(value).is_some())
                .ok_or_else(|| t!("cli.optional_value").into_owned())?;
            if !config.selected_optional_groups.contains(&value) {
                config.selected_optional_groups.push(value);
            }
        } else if !literal && argument == "--print0" {
            print0 = true;
        } else if !literal
            && (argument == "--config" || argument == "--cache-dir" || argument == "--output-dir")
        {
            let value = arguments
                .next()
                .filter(|value| !value.is_empty() && !value.to_string_lossy().starts_with('-'))
                .map(PathBuf::from)
                .ok_or_else(|| t!("cli.path_value").into_owned())?;
            if argument == "--config" {
                if config_path.replace(value).is_some() {
                    return Err(t!("cli.config_once").into());
                }
            } else if argument == "--output-dir" {
                if output.replace(value).is_some() {
                    return Err(t!("engine.output_once").into_owned());
                }
            } else {
                if config.cache_dir.is_some() {
                    return Err(t!("cli.cache_once").into());
                }
                config.cache_dir = Some(if value.is_absolute() {
                    value
                } else {
                    std::env::current_dir()
                        .map_err(|error| error.to_string())?
                        .join(value)
                });
                config.cache_explicit = true;
            }
        } else if !literal && argument == "--cache-ttl-hours" {
            let hours = arguments
                .next()
                .and_then(|value| value.into_string().ok())
                .filter(|value| !value.is_empty() && value.bytes().all(|c| c.is_ascii_digit()))
                .and_then(|value| value.parse::<u64>().ok())
                .ok_or_else(|| t!("config.cache_ttl").into_owned())?;
            crate::config::cache_ttl(hours)?;
            if config.cache_ttl_hours.replace(hours).is_some() {
                return Err(t!("cli.ttl_once").into());
            }
        } else if !literal && argument == "--refresh" {
            config.refresh = true;
        } else if !literal && argument == "--lintian" {
            config.lintian = true;
        } else if !literal && argument == "--backports" {
            config.backports = true;
        } else if !literal && argument.to_string_lossy().starts_with('-') {
            return Err(t!(
                "cli.unknown_option",
                option = PathBuf::from(argument).display()
            )
            .into_owned());
        } else {
            paths.push(PathBuf::from(argument));
        }
    }
    let mode = mode.unwrap_or(Mode::Build);
    if paths.is_empty() {
        return Err(t!("cli.recipe_required").into());
    }
    if mode == Mode::Validate
        && (config.suite.is_some()
            || !config.architectures.is_empty()
            || config.backports
            || config_path.is_some()
            || config.cache_dir.is_some()
            || config.cache_ttl_hours.is_some()
            || config.refresh
            || !config.selected_packages.is_empty()
            || !config.selected_optional_groups.is_empty())
        || mode == Mode::Validate && config.lintian
    {
        return Err(t!("cli.target_mode").into());
    }
    if mode != Mode::Build && (output.is_some() || print0) {
        return Err(t!("engine.build_options").into_owned());
    }
    if mode == Mode::CheckChroots
        && (!config.selected_packages.is_empty() || !config.selected_optional_groups.is_empty())
    {
        return Err(t!("cli.package_mode").into_owned());
    }
    Ok(Options {
        mode,
        config,
        paths,
        config_path,
        output: output.unwrap_or_else(|| PathBuf::from("packages")),
        print0,
    })
}

fn print_help() -> ExitCode {
    println!("{}\n", t!("engine.help"));
    println!(
        "makedebpkg {}\n\n{}",
        env!("CARGO_PKG_VERSION"),
        format_args!(
            "{}\n\n{}\n{}\n\n{}\n\n{}\n\n{}",
            t!("cli.help"),
            t!("cli.package_help"),
            t!("cli.optional_help"),
            t!("cli.cache_help"),
            t!("cli.session_help"),
            t!("cli.hash_usage")
        )
    );
    let formats = crate::translator::available_formats();
    println!(
        "\n{}",
        if formats.is_empty() {
            t!("translator.none")
        } else {
            t!("translator.available", formats = formats.join(", "))
        }
    );
    ExitCode::SUCCESS
}

fn load_config(path: Option<PathBuf>, config: &mut Config) -> Result<(), String> {
    let explicit = path.is_some();
    let path = path.or_else(crate::config::default_config_path);
    if let Some(path) = path {
        config.apply_file(crate::config::FileConfig::read(&path, !explicit)?);
    }
    if config.cache_dir.is_none() {
        config.cache_dir = crate::config::default_cache_path();
    }
    if config.cache_dir.is_none() {
        return Err(t!("config.cache_missing").into());
    }
    config.cache_policy()?;
    Ok(())
}
