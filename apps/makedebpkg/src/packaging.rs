// SPDX-License-Identifier: GPL-3.0-or-later

//! Generate binary Debian packaging from prepared Makefile recipes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use rust_i18n::t;
use sha2::{Digest, Sha256};

use crate::dependencies::Relation;
use crate::sources::{PreparedRecipe, run_git};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GeneratedPackaging {
    pub directory: PathBuf,
    pub source_name: String,
    pub version: String,
    pub architecture: String,
    pub binaries: Vec<String>,
    #[serde(default)]
    pub optional_binaries: Vec<String>,
    #[serde(default)]
    pub discover_binaries: bool,
    #[serde(default)]
    pub binary_architectures: std::collections::BTreeMap<String, String>,
}

pub fn generate_makefile(
    prepared: &PreparedRecipe,
    suite: &str,
) -> Result<GeneratedPackaging, String> {
    if prepared.recipe.buildsystem.as_deref() != Some("makefile") || prepared.recipe.kind.is_some()
    {
        return Err(t!("packaging.makefile").into_owned());
    }
    generate(prepared, suite)
}

pub fn generate(prepared: &PreparedRecipe, suite: &str) -> Result<GeneratedPackaging, String> {
    generate_inner(prepared, suite, None, |_| {
        Err("Missing translator rules".into())
    })
}

#[derive(Default)]
pub struct TranslatedPackaging {
    pub build_conflicts: Vec<String>,
    pub binary: BTreeMap<String, TranslatedBinaryMetadata>,
    pub change: String,
    pub private_libdirs: Vec<String>,
}

#[derive(Default)]
pub struct TranslatedBinaryMetadata {
    pub homepage: Option<String>,
    pub custom_fields: BTreeMap<String, String>,
    pub priority: Option<String>,
    pub relations: BTreeMap<String, Vec<String>>,
}

pub fn generate_translated(
    prepared: &PreparedRecipe,
    suite: &str,
    extra: &TranslatedPackaging,
    rules: impl FnOnce(&Path) -> Result<String, String>,
) -> Result<GeneratedPackaging, String> {
    generate_inner(prepared, suite, Some(extra), rules)
}

fn generate_inner(
    prepared: &PreparedRecipe,
    suite: &str,
    translated: Option<&TranslatedPackaging>,
    translated_rules: impl FnOnce(&Path) -> Result<String, String>,
) -> Result<GeneratedPackaging, String> {
    let recipe = &prepared.recipe;
    if !crate::config::valid_target(suite) || suite == "all" {
        return Err(t!("packaging.makefile").into_owned());
    }
    let root = prepared
        .source
        .directory
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let destination = root.join("debian");
    if destination.symlink_metadata().is_ok() {
        return Err(t!("packaging.exists").into_owned());
    }
    let names = &recipe.binary_names();
    let backend = if recipe.is_translated() {
        "translated"
    } else {
        crate::backends::standard::detect(prepared)?
    };
    if matches!(backend, "makefile" | "cargo") && !recipe.overrides.configure.is_empty() {
        return Err(t!("recipe.no_configure", backend = backend).into_owned());
    }
    if matches!(backend, "cargo" | "dkms") && names.len() != 1 {
        return Err(t!("backend.single").into_owned());
    }
    if matches!(backend, "cargo" | "dkms")
        && recipe.package.values().any(|p| !p.install_files.is_empty())
    {
        return Err(t!("recipe.package_files").into_owned());
    }
    if names.len() > 1
        && (!recipe.files.is_empty()
            || !recipe.folders.is_empty()
            || !recipe.local_files.is_empty())
    {
        return Err(t!("packaging.split_files").into_owned());
    }
    let commit = &prepared.source.commit;
    if backend != "translated"
        && !recipe.artifact_type()
        && (!matches!(commit.len(), 40 | 64) || !commit.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return Err(t!("git.commit").into_owned());
    }
    let dates = if backend == "translated" || recipe.artifact_type() {
        b"946684800\nSat, 01 Jan 2000 00:00:00 +0000\n".to_vec()
    } else {
        run_git(
            Some(&root),
            &[
                "show".into(),
                "--no-patch".into(),
                "--format=%ct%n%cD".into(),
                commit.into(),
                "--".into(),
            ],
        )?
    };
    let dates = String::from_utf8(dates).map_err(|e| e.to_string())?;
    let mut dates = dates.lines();
    let timestamp: u64 = dates
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| t!("packaging.date").into_owned())?;
    let date = dates
        .next()
        .ok_or_else(|| t!("packaging.date").into_owned())?;
    if recipe.is_translated() && recipe.pkgver.is_none() {
        return Err(t!(
            "translator.protocol",
            format = &recipe.translation.as_ref().unwrap().format
        )
        .into_owned());
    }
    let upstream = recipe
        .fixed_pkgver()
        .map(String::from)
        .or_else(|| {
            prepared
                .source
                .reference
                .strip_prefix("refs/tags/")
                .map(|tag| tag.strip_prefix('v').unwrap_or(tag))
                .filter(|version| crate::dependencies::valid_version(version))
                .map(String::from)
        })
        .unwrap_or_else(|| format!("0~git{timestamp}.{}", &commit[..12]));
    let version = recipe.generated_version(&upstream);
    let base = recipe.pkgname.as_str();
    let maintainer = recipe
        .maintainer
        .first()
        .map(String::as_str)
        .unwrap_or("Debstall Builder <debstall@localhost>");
    for value in &recipe.maintainer {
        let valid = value.rsplit_once(" <").is_some_and(|(name, email)| {
            !name.trim().is_empty()
                && email.strip_suffix('>').is_some_and(|email| {
                    email.contains('@')
                        && !email.chars().any(|c| c.is_whitespace() || "<>".contains(c))
                })
        });
        if !valid {
            return Err(t!("packaging.maintainer").into_owned());
        }
    }
    let mut build_depends = Vec::new();
    for value in &recipe.makedepends {
        let relation = Relation::parse("makedepends", value)?;
        if relation
            .alternatives
            .iter()
            .any(|dep| dep.name == "debhelper-compat")
        {
            if relation.to_string() != "debhelper-compat (= 13)" {
                return Err(t!("packaging.compat").into_owned());
            }
        } else {
            build_depends.push(relation.to_string());
        }
    }
    build_depends.insert(0, "debhelper-compat (= 13)".into());
    if !build_depends.iter().any(|value| {
        Relation::parse("makedepends", value).is_ok_and(|relation| {
            relation.alternatives.len() == 1 && relation.alternatives[0].name == "make"
        })
    }) {
        build_depends.push("make".into());
    }
    for dependency in match backend {
        "cargo" => &["cargo", "rustc", "pkgconf"][..],
        "dkms" => &["dh-sequence-dkms"][..],
        "cmake" => &["cmake"][..],
        "meson" => &["meson", "ninja-build", "pkgconf"][..],
        "autoconf" => &["autoconf", "automake", "libtool", "dh-autoreconf"][..],
        "binary"
            if !recipe.sources.is_empty()
                || crate::backends::artifact::archive(crate::backends::artifact::filename(
                    &recipe.source,
                )?) =>
        {
            &["libarchive-tools"][..]
        }
        "deb" => &["fakeroot"][..],
        _ => &[][..],
    } {
        if !build_depends.iter().any(|value| {
            Relation::parse("makedepends", value)
                .is_ok_and(|r| r.alternatives.iter().any(|d| d.name == *dependency))
        }) {
            build_depends.push(dependency.to_string());
        }
    }
    if (backend == "appimage"
        || names
            .iter()
            .any(|name| recipe.coinstallable(name) == Some(true)))
        && !build_depends.iter().any(|value| {
            Relation::parse("makedepends", value).is_ok_and(|relation| {
                relation.alternatives.len() == 1 && relation.alternatives[0].name == "rustc"
            })
        })
    {
        build_depends.push("rustc".into());
    }
    let default_architecture = if translated.is_none() && recipe.arch.iter().any(|a| a == "all") {
        "all"
    } else {
        "any"
    };
    let independent = names
        .iter()
        .all(|name| recipe.binary_architecture(name, default_architecture) == "all");
    if backend == "cargo" && independent {
        return Err(t!("recipe.cargo_arch").into_owned());
    }
    let architecture = if matches!(backend, "dkms" | "meta") || independent {
        "all"
    } else {
        "any"
    };
    let section = if backend == "meta" {
        "metapackages"
    } else {
        "utils"
    };
    let mut control = format!(
        "Source: {base}\nSection: {section}\nPriority: optional\nMaintainer: {maintainer}\nBuild-Depends: {}\nRules-Requires-Root: no\n",
        build_depends.join(", ")
    );
    if let Some(extra) = translated {
        if !extra.build_conflicts.is_empty() {
            writeln!(
                control,
                "Build-Conflicts: {}",
                extra.build_conflicts.join(", ")
            )
            .unwrap();
        }
    }
    if recipe.maintainer.len() > 1 {
        writeln!(control, "Uploaders: {}", recipe.maintainer[1..].join(", ")).unwrap();
    }
    if let Some(url) = &recipe.url {
        writeln!(control, "Homepage: {url}").unwrap();
    }
    for name in names {
        let architecture = recipe.binary_architecture(name, architecture);
        let autodepends = recipe.autodepends(name);
        let package = recipe.package.get(name);
        let sourcedir = package
            .and_then(|p| p.sourcedir.as_deref())
            .or(recipe.sourcedir.as_deref())
            .unwrap_or(".");
        if backend != "binary" {
            prepared.source.source_directory(sourcedir)?;
        }
        let description = package
            .and_then(|p| p.pkgdesc.as_deref())
            .or(recipe.pkgdesc.as_deref())
            .unwrap_or(name);
        let mut lines = description.split('\n');
        let short = lines.next().unwrap_or("");
        if short.trim().is_empty() || description.chars().any(|c| c.is_control() && c != '\n') {
            return Err(t!("packaging.description").into_owned());
        }
        let mut depends = vec!["${misc:Depends}".to_string()];
        if backend == "dkms" {
            depends.push("dkms".into());
        }
        if architecture == "any" && autodepends && !matches!(backend, "appimage" | "deb") {
            depends.push("${shlibs:Depends}".into());
        }
        for value in recipe
            .depends
            .iter()
            .chain(package.into_iter().flat_map(|p| &p.depends))
        {
            let relation = Relation::parse("depends", value)?.to_string();
            if !depends.contains(&relation) {
                depends.push(relation);
            }
        }
        write!(
            control,
            "\nPackage: {name}\nArchitecture: {architecture}\nDepends: {}\n",
            depends.join(", ")
        )
        .unwrap();
        if recipe.coinstallable(name) == Some(true) {
            if architecture == "all" {
                return Err(t!("recipe.coinstallable").into_owned());
            }
            writeln!(control, "Multi-Arch: same").unwrap();
        }
        let metadata = translated.and_then(|extra| extra.binary.get(name));
        if let Some(metadata) = metadata {
            if let Some(url) = &metadata.homepage {
                writeln!(control, "Homepage: {url}").unwrap();
            }
            for (field, value) in &metadata.custom_fields {
                if field != "Multi-Arch" {
                    writeln!(control, "XB-{field}: {value}").unwrap();
                }
            }
            if let Some(priority) = &metadata.priority {
                writeln!(control, "Priority: {priority}").unwrap();
            }
        }
        for (field, values) in [
            ("Provides", &recipe.provides),
            ("Conflicts", &recipe.conflicts),
            ("Breaks", &recipe.breaks),
            ("Replaces", &recipe.replaces),
            ("Recommends", &recipe.recommends),
            ("Suggests", &recipe.suggests),
            ("Enhances", &recipe.enhances),
        ] {
            let values = metadata
                .and_then(|metadata| metadata.relations.get(field))
                .unwrap_or(values);
            if !values.is_empty() {
                let values = values
                    .iter()
                    .map(|value| {
                        Relation::parse(&field.to_lowercase(), value).map(|r| r.to_string())
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                writeln!(control, "{field}: {}", values.join(", ")).unwrap();
            }
        }
        writeln!(control, "Description: {short}").unwrap();
        for line in lines {
            writeln!(control, " {}", if line.is_empty() { "." } else { line }).unwrap();
        }
    }
    let staging = tempfile::Builder::new()
        .prefix(".packaging-")
        .tempdir_in(&root)
        .map_err(|e| e.to_string())?;
    let debian = staging.path().join("debian");
    std::fs::create_dir_all(debian.join("source")).map_err(|e| e.to_string())?;
    std::fs::write(debian.join("control"), control).map_err(|e| e.to_string())?;
    std::fs::write(debian.join("source/format"), "3.0 (quilt)\n").map_err(|e| e.to_string())?;
    let change = if let Some(extra) = translated {
        extra.change.clone()
    } else if !recipe.sources.is_empty() {
        // A shared changelog must also be identical for architecture-independent outputs.
        "Package verified archives from a debscript recipe.".to_owned()
    } else if recipe.artifact_type() {
        format!("Package {} from a debscript recipe.", recipe.source)
    } else {
        format!("Build Git commit {commit} from a debscript recipe.")
    };
    std::fs::write(debian.join("changelog"), format!("{base} ({version}) {suite}; urgency=medium\n\n  * {change}\n\n -- {maintainer}  {date}\n")).map_err(|e| e.to_string())?;
    let mut rules = match backend {
        "translated" => translated_rules(&debian)?,
        "cargo" => crate::backends::cargo::rules(prepared, timestamp, &upstream)?,
        "dkms" => crate::backends::dkms::rules(
            prepared,
            &debian,
            version
                .split_once(':')
                .map_or(version.as_str(), |(_, rest)| rest),
        )?,
        "binary" | "appimage" | "meta" | "deb" | "none" => {
            crate::backends::artifact::rules(recipe, backend, timestamp)
        }
        _ => crate::backends::standard::rules(prepared, backend, timestamp, &debian)?,
    };
    for name in names {
        let backup: BTreeSet<_> = recipe
            .backup
            .iter()
            .chain(recipe.package.get(name).into_iter().flat_map(|p| &p.backup))
            .filter(|path| !path.starts_with("etc/"))
            .collect();
        if !backup.is_empty() {
            let text = backup
                .into_iter()
                .map(|path| format!("/{path}\n"))
                .collect::<String>();
            std::fs::write(debian.join(format!("{name}.conffiles")), text)
                .map_err(|e| e.to_string())?;
        }
    }
    if !recipe.overrides.prepare.is_empty() {
        let script = format!(
            "#!/bin/sh\nset -eu\ncd -- \"$1\"\n{}\n",
            recipe.overrides.prepare.join("\n")
        );
        std::fs::write(debian.join("recipe-prepare.sh"), script).map_err(|e| e.to_string())?;
        let target = if backend == "autoconf" {
            "override_dh_autoreconf"
        } else {
            "override_dh_auto_configure"
        };
        rules = rules.replacen(
            &format!("{target}:\n"),
            &format!(
                "{target}:\n\t/bin/sh debian/recipe-prepare.sh {}\n",
                make_quote(recipe.sourcedir.as_deref().unwrap_or("."))
            ),
            1,
        );
    }
    append_file_mappings(prepared, &debian, &mut rules)?;
    crate::multiarch::install(recipe, &debian, &mut rules)?;
    crate::maintscripts::install(recipe, &prepared.root, &prepared.inputs, &debian)?;
    let systemd = recipe.systemd.clone().unwrap_or_default();
    rules.push_str("\noverride_dh_installsystemd:\n\tdh_installsystemd");
    if !systemd.enable {
        rules.push_str(" --no-enable");
    }
    if !systemd.start {
        rules.push_str(" --no-start");
    }
    rules.push('\n');
    if architecture == "any" && !matches!(backend, "appimage" | "deb") {
        rules.push_str("\noverride_dh_shlibdeps:\n");
        for name in names {
            writeln!(rules, "\tgrep -q '^shlibs:Depends=' debian/{name}.substvars 2>/dev/null || printf 'shlibs:Depends=\\n' >> debian/{name}.substvars").unwrap();
        }
        if let Some(extra) = translated {
            for name in names {
                if recipe.binary_architecture(name, "any") != "all" && recipe.autodepends(name) {
                    write!(rules, "\tdh_shlibdeps -p{name}").unwrap();
                    for directory in &extra.private_libdirs {
                        write!(rules, " -l{}", make_quote(&format!("src/{directory}"))).unwrap();
                    }
                    rules.push('\n');
                }
            }
        }
        if !recipe.is_translated() {
            rules.push_str("\tdh_shlibdeps");
            if !recipe.dh_libdir.is_empty() {
                rules.push_str(" --");
                for directory in &recipe.dh_libdir {
                    write!(rules, " -l\"$$(pwd)\"/{}", make_quote(directory)).unwrap();
                }
            }
            rules.push('\n');
        }
    }
    if backend == "appimage" {
        rules.push_str("\noverride_dh_shlibdeps:\noverride_dh_makeshlibs:\n");
    }
    std::fs::write(debian.join("rules"), rules).map_err(|e| e.to_string())?;
    std::fs::set_permissions(debian.join("rules"), std::fs::Permissions::from_mode(0o755))
        .map_err(|e| e.to_string())?;
    let license = ["LICENSE", "LICENSE.txt", "COPYING"]
        .into_iter()
        .map(|name| root.join(name))
        .find(|path| path.is_file());
    if let Some(license) = license {
        let license = license.canonicalize().map_err(|e| e.to_string())?;
        if !license.starts_with(&root) {
            return Err(t!("packaging.input").into_owned());
        }
        std::fs::copy(license, debian.join("copyright")).map_err(|e| e.to_string())?;
    } else {
        let source = if recipe.sources.is_empty() {
            recipe.source.clone()
        } else {
            recipe
                .sources
                .values()
                .map(|source| source.source.as_str())
                .collect::<Vec<_>>()
                .join("\n ")
        };
        let copyright = |source: &str| {
            format!(
                "Source: {source}\nLicense identifiers declared by the recipe: {}\nRefer to upstream source files for copyright and full license text.\n",
                recipe.license.join(", ")
            )
        };
        std::fs::write(debian.join("copyright"), copyright(&source)).map_err(|e| e.to_string())?;
        if !recipe.sources.is_empty() {
            for name in names {
                let package = recipe.package.get(name);
                let sources: BTreeSet<_> = recipe
                    .files
                    .iter()
                    .chain(&recipe.folders)
                    .chain(
                        package
                            .into_iter()
                            .flat_map(|p| p.files.iter().chain(&p.folders)),
                    )
                    .filter_map(|mapping| mapping.split_once(':'))
                    .filter_map(|(origin, _)| recipe.sources.get(origin.split('/').next()?))
                    .map(|source| source.source.as_str())
                    .collect();
                if !sources.is_empty() {
                    let sources = sources.into_iter().collect::<Vec<_>>().join("\n ");
                    std::fs::write(
                        debian.join(format!("{name}.copyright")),
                        copyright(&sources),
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }
    }
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        &debian,
        rustix::fs::CWD,
        &destination,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(|e| e.to_string())?;
    let binary_architectures = if translated.is_some()
        || recipe
            .package
            .values()
            .any(|package| !package.arch.is_empty())
    {
        names
            .iter()
            .map(|name| {
                (
                    name.clone(),
                    recipe.binary_architecture(name, architecture).into(),
                )
            })
            .collect()
    } else {
        Default::default()
    };
    Ok(GeneratedPackaging {
        directory: destination,
        source_name: base.into(),
        version,
        architecture: architecture.into(),
        binaries: names.to_vec(),
        optional_binaries: Vec::new(),
        discover_binaries: false,
        binary_architectures,
    })
}

/// Escape for both GNU make expansion and the recipe's POSIX shell.
pub(crate) fn make_quote(value: &str) -> String {
    format!("'{}'", value.replace('$', "$$").replace('\'', "'\\''"))
}

pub(crate) fn make_arguments(arguments: &[String]) -> String {
    arguments
        .iter()
        .map(|argument| make_quote(argument))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn description_value(description: &str) -> String {
    description
        .split('\n')
        .enumerate()
        .map(|(index, line)| {
            if index != 0 && line.is_empty() {
                "."
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn copy_verified(
    source: &std::path::Path,
    destination: &std::path::Path,
    expected: &str,
) -> Result<(), String> {
    use std::io::{Read, Write};
    let mut input = std::fs::File::open(source).map_err(|e| e.to_string())?;
    let mut output = std::fs::File::create(destination).map_err(|e| e.to_string())?;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        let count = input.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        output
            .write_all(&buffer[..count])
            .map_err(|e| e.to_string())?;
        digest.update(&buffer[..count]);
    }
    if format!("{:x}", digest.finalize()) != expected {
        return Err(t!("packaging.input").into_owned());
    }
    Ok(())
}

fn append_file_mappings(
    prepared: &PreparedRecipe,
    debian: &std::path::Path,
    rules: &mut String,
) -> Result<(), String> {
    let recipe = &prepared.recipe;
    let root = &prepared.source.directory;
    let mut commands = String::new();
    for name in &recipe.binary_names() {
        let package = recipe.package.get(name);
        let mut destinations = BTreeSet::new();
        for mapping in recipe
            .folders
            .iter()
            .chain(package.into_iter().flat_map(|p| &p.folders))
        {
            let (origin, destination) = mapping.split_once(':').expect("validated folder mapping");
            if !destinations.insert(Path::new(destination)) {
                return Err(t!("packaging.input").into_owned());
            }
            if recipe.artifact_type() {
                continue;
            }
            prepared.source.extra_folder(origin)?;
            let target = make_quote(&format!("debian/{name}{destination}"));
            writeln!(commands, "\tinstall -d -- {target}").unwrap();
            writeln!(
                commands,
                "\tcp -a --no-preserve=ownership -- {} {target}/",
                make_quote(&format!("{origin}/."))
            )
            .unwrap();
        }
        for mapping in recipe
            .files
            .iter()
            .chain(package.into_iter().flat_map(|p| &p.files))
        {
            let (origin, destination) = mapping.split_once(':').expect("validated mapping");
            if !destinations.insert(Path::new(destination)) {
                return Err(t!("packaging.input").into_owned());
            }
            if recipe.artifact_type() {
                continue;
            }
            let file = root
                .join(origin)
                .canonicalize()
                .map_err(|e| e.to_string())?;
            if !file.starts_with(root) || !file.is_file() {
                return Err(t!("packaging.input").into_owned());
            }
            let mode = if file
                .metadata()
                .map_err(|e| e.to_string())?
                .permissions()
                .mode()
                & 0o111
                != 0
            {
                "755"
            } else {
                "644"
            };
            writeln!(
                commands,
                "\tinstall -Dm{mode} -- {} {}",
                make_quote(origin),
                make_quote(&format!("debian/{name}{destination}"))
            )
            .unwrap();
        }
        for (index, (field, mapping)) in recipe
            .local_files
            .iter()
            .map(|m| ("local_files", m))
            .chain(
                package
                    .into_iter()
                    .flat_map(|p| p.local_files.iter().map(|m| ("package.local_files", m))),
            )
            .enumerate()
        {
            let (origin, destination) = mapping.split_once(':').expect("validated mapping");
            if !destinations.insert(Path::new(destination)) {
                return Err(t!("packaging.input").into_owned());
            }
            let input = prepared
                .inputs
                .iter()
                .find(|input| input.field == field && input.declared == origin)
                .ok_or_else(|| t!("packaging.input").into_owned())?;
            let source = prepared
                .root
                .join(&input.snapshot)
                .canonicalize()
                .map_err(|e| e.to_string())?;
            let input_root = prepared
                .root
                .join("inputs")
                .canonicalize()
                .map_err(|e| e.to_string())?;
            if !source.starts_with(input_root) {
                return Err(t!("packaging.input").into_owned());
            }
            std::fs::create_dir_all(debian.join("local-files")).map_err(|e| e.to_string())?;
            let file = format!("{name}-{index}");
            copy_verified(
                &source,
                &debian.join("local-files").join(&file),
                &input.sha256,
            )?;
            let mode = if input.mode & 0o111 != 0 {
                "755"
            } else {
                "644"
            };
            writeln!(
                commands,
                "\tinstall -Dm{mode} -- debian/local-files/{file} {}",
                make_quote(&format!("debian/{name}{destination}"))
            )
            .unwrap();
        }
    }
    let target = "override_dh_auto_install:\n";
    let start = rules.find(target).expect("backend install phase") + target.len();
    let end = rules[start..]
        .find("\noverride_")
        .map(|offset| start + offset)
        .unwrap_or(rules.len());
    rules.insert_str(end, &commands);
    Ok(())
}
