// SPDX-License-Identifier: GPL-3.0-or-later

//! Acquire Debian descriptors and verify every component before native unpacking.

use crate::{debscript::Recipe, packaging::GeneratedPackaging, sources::InputRecord};
use rust_i18n::t;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

pub struct Component {
    pub sha256: String,
    pub size: u64,
    pub file: String,
}

pub fn acquire_cached(
    root: &Path,
    directory: &str,
    recipe: &Recipe,
    inputs: &[InputRecord],
    policy: &crate::cache::CachePolicy,
) -> Result<PathBuf, String> {
    use sha2::{Digest, Sha256};
    let identity = format!(
        "{}\n{}\n{}",
        recipe.source,
        recipe.from.as_deref().unwrap_or(""),
        recipe
            .sha256
            .as_deref()
            .or_else(|| inputs
                .iter()
                .find(|input| input.field == "source")
                .map(|input| input.sha256.as_str()))
            .unwrap_or("")
    );
    let cache_root = root
        .join("sources-cache")
        .join(format!("{:x}", Sha256::digest(identity.as_bytes())));
    let cache = crate::cache::Cache::new(cache_root.clone());
    let descriptor = cache_root.join("descriptor.dsc");
    let immutable = recipe.source.ends_with(".dsc");
    let fresh = immutable
        || cache.status_at("descriptor", policy, std::time::SystemTime::now())?
            == crate::cache::Status::Fresh;
    if fresh {
        if let Ok(expected) = fs::read_to_string(cache_root.join("descriptor.sha256")) {
            // Every cached descriptor and component is checked again before reuse.
            let pinned = recipe.sha256.as_deref().or_else(|| {
                inputs
                    .iter()
                    .find(|input| input.field == "source")
                    .map(|input| input.sha256.as_str())
            });
            if crate::output::digest(&descriptor).is_ok_and(|digest| {
                digest == expected && pinned.is_none_or(|pin| digest.eq_ignore_ascii_case(pin))
            }) {
                let text = fs::read_to_string(&descriptor).map_err(|e| e.to_string())?;
                let components = components(&text)?;
                let valid = components.iter().all(|component| {
                    fs::metadata(cache_root.join(&component.file))
                        .is_ok_and(|metadata| metadata.len() == component.size)
                        && crate::output::digest(&cache_root.join(&component.file))
                            .is_ok_and(|digest| digest.eq_ignore_ascii_case(&component.sha256))
                });
                if valid {
                    let target = root.join(directory.trim_start_matches('/'));
                    for component in components {
                        crate::output::snapshot(
                            &cache_root.join(&component.file),
                            &target.join(component.file),
                        )?;
                    }
                    let destination = target.join("input.dsc");
                    crate::output::snapshot(&descriptor, &destination)?;
                    return Ok(destination);
                }
            }
        }
    }
    let started = std::time::SystemTime::now();
    let acquired = acquire(root, directory, recipe, inputs)?;
    if let Some(expected) = recipe.sha256.as_deref() {
        crate::sources::verify_file_sha256(&acquired, expected)?;
    }
    fs::create_dir_all(&cache_root).map_err(|e| e.to_string())?;
    for component in components(&fs::read_to_string(&acquired).map_err(|e| e.to_string())?)? {
        atomic_copy(
            &acquired
                .parent()
                .expect("descriptor parent")
                .join(&component.file),
            &cache_root.join(component.file),
        )?;
    }
    atomic_copy(&acquired, &descriptor)?;
    fs::write(
        cache_root.join("descriptor.sha256"),
        crate::output::digest(&descriptor)?,
    )
    .map_err(|e| e.to_string())?;
    cache.record_success("descriptor", started)?;
    Ok(acquired)
}

fn atomic_copy(source: &Path, destination: &Path) -> Result<(), String> {
    let temporary = tempfile::NamedTempFile::new_in(destination.parent().expect("cache parent"))
        .map_err(|e| e.to_string())?;
    fs::copy(source, temporary.path()).map_err(|e| e.to_string())?;
    temporary.persist(destination).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn fields(text: &str) -> Result<BTreeMap<String, String>, String> {
    let mut fields = BTreeMap::<String, String>::new();
    let mut current = None::<String>;
    let mut started = !text.starts_with("-----BEGIN PGP SIGNED MESSAGE-----");
    for line in text.lines() {
        if !started {
            if line.is_empty() {
                started = true;
            }
            continue;
        }
        if line.starts_with("-----BEGIN PGP SIGNATURE-----") {
            break;
        }
        if line.is_empty() {
            current = None;
            continue;
        }
        if line.starts_with([' ', '\t']) {
            let key = current
                .as_ref()
                .ok_or_else(|| t!("debian.descriptor").into_owned())?;
            let value = fields.get_mut(key).expect("current field");
            value.push('\n');
            value.push_str(line.trim());
        } else {
            let (key, value) = line
                .split_once(':')
                .ok_or_else(|| t!("debian.descriptor").into_owned())?;
            if key.is_empty() || fields.insert(key.into(), value.trim().into()).is_some() {
                return Err(t!("debian.descriptor").into_owned());
            }
            current = Some(key.into());
        }
    }
    Ok(fields)
}

/// Local descriptors can supply candidate names without fetching or unpacking sources.
pub(crate) fn local_binary_names(path: &Path, recipe: &Recipe) -> Option<Vec<String>> {
    if !recipe.automatic_packages()
        || !recipe.source.ends_with(".dsc")
        || recipe.source.starts_with("https://")
    {
        return None;
    }
    let text = fs::read_to_string(path.parent()?.join(&recipe.source)).ok()?;
    let descriptor = fields(&text).ok()?;
    let names = if let Some(list) = descriptor.get("Package-List") {
        list.lines()
            .filter_map(|line| {
                let mut columns = line.split_whitespace();
                let name = columns.next()?;
                (columns.next()? == "deb").then(|| name.to_string())
            })
            .collect::<Vec<_>>()
    } else {
        descriptor
            .get("Binary")?
            .split(',')
            .map(|name| name.trim().to_string())
            .collect()
    };
    (!names.is_empty()
        && names
            .iter()
            .all(|name| crate::dependencies::package_name(name)))
    .then_some(names)
}

pub fn components(text: &str) -> Result<Vec<Component>, String> {
    let fields = fields(text)?;
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    for line in fields
        .get("Checksums-Sha256")
        .ok_or_else(|| t!("debian.descriptor").into_owned())?
        .lines()
        .filter(|line| !line.trim().is_empty())
    {
        let columns: Vec<_> = line.split_whitespace().collect();
        if columns.len() != 3
            || columns[0].len() != 64
            || !columns[0].bytes().all(|c| c.is_ascii_hexdigit())
            || !safe_filename(columns[2])
            || !seen.insert(columns[2])
        {
            return Err(t!("debian.descriptor").into_owned());
        }
        result.push(Component {
            sha256: columns[0].into(),
            size: columns[1]
                .parse()
                .map_err(|_| t!("debian.descriptor").into_owned())?,
            file: columns[2].into(),
        });
    }
    if result.is_empty() {
        return Err(t!("debian.descriptor").into_owned());
    }
    Ok(result)
}

fn safe_filename(name: &str) -> bool {
    !name.is_empty()
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".+~_-".contains(&c))
}

fn download(root: &Path, uri: &str, path: &str) -> Result<(), String> {
    if !uri.starts_with("https://") {
        return Err(t!("debian.https").into_owned());
    }
    crate::engine::checked(crate::engine::target(root, "/usr/bin/curl").args([
        "--disable",
        "--fail",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "15",
        "--max-time",
        "300",
        "--output",
        path,
        uri,
    ]))
}

pub fn acquire(
    root: &Path,
    directory: &str,
    recipe: &Recipe,
    inputs: &[InputRecord],
) -> Result<PathBuf, String> {
    let target = root.join(directory.trim_start_matches('/'));
    fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let descriptor = if recipe.source.ends_with(".dsc") {
        let path = target.join("input.dsc");
        if recipe.source.starts_with("https://") {
            if recipe.sha256.is_none() {
                return Err(t!("debian.remote_hash").into_owned());
            }
            download(root, &recipe.source, &format!("{directory}/input.dsc"))?;
        } else {
            let input = inputs
                .iter()
                .find(|input| input.field == "source")
                .ok_or_else(|| t!("debian.descriptor").into_owned())?;
            crate::output::snapshot(&target.join(&input.snapshot), &path)?;
        }
        if let Some(expected) = &recipe.sha256 {
            crate::sources::verify_file_sha256(&path, expected)?;
        }
        path
    } else {
        let suite = recipe
            .from
            .as_deref()
            .filter(|suite| crate::config::valid_target(suite))
            .ok_or_else(|| t!("debian.descriptor").into_owned())?;
        fs::write(target.join("source.list"), format!("deb-src [signed-by=/usr/share/keyrings/debian-archive-keyring.gpg] https://deb.debian.org/debian {suite} main contrib non-free non-free-firmware\n")).map_err(|e| e.to_string())?;
        let list = format!("Dir::Etc::sourcelist={directory}/source.list");
        let lists = format!("Dir::State::lists={directory}/lists");
        fs::create_dir_all(target.join("lists/partial")).map_err(|e| e.to_string())?;
        let options = [
            "-o",
            &list,
            "-o",
            &lists,
            "-o",
            "Dir::Etc::sourceparts=-",
            "-o",
            "APT::Update::Error-Mode=any",
        ];
        crate::engine::checked(
            crate::engine::target(root, "/usr/bin/apt-get")
                .args(options)
                .arg("update"),
        )?;
        crate::engine::checked(
            crate::engine::target(root, "/bin/sh")
                .args([
                    "-c",
                    "cd \"$1\" && shift && exec apt-get \"$@\"",
                    "source",
                    directory,
                ])
                .args(options)
                .args([
                    "--download-only",
                    "--only-source",
                    "source",
                    &format!("{}/{suite}", recipe.source),
                ]),
        )?;
        let descriptors = fs::read_dir(&target)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "dsc"))
            .collect::<Vec<_>>();
        if descriptors.len() != 1 {
            return Err(t!("debian.descriptor").into_owned());
        }
        descriptors[0].clone()
    };
    let text = fs::read_to_string(&descriptor).map_err(|e| e.to_string())?;
    let descriptor_fields = fields(&text)?;
    let source = descriptor_fields
        .get("Source")
        .filter(|source| crate::dependencies::package_name(source))
        .ok_or_else(|| t!("debian.descriptor").into_owned())?;
    let prefix = if source.starts_with("lib") {
        &source[..source.len().min(4)]
    } else {
        &source[..1]
    };
    for component in components(&text)? {
        let file = target.join(&component.file);
        if !file.exists() {
            if let Some(input) = inputs.iter().find(|input| {
                input.field == "source_component"
                    && Path::new(&input.declared).file_name()
                        == Some(std::ffi::OsStr::new(&component.file))
            }) {
                crate::output::snapshot(&target.join(&input.snapshot), &file)?;
            } else {
                let base = if recipe.source.starts_with("https://") {
                    recipe
                        .source
                        .rsplit_once('/')
                        .expect("HTTPS descriptor")
                        .0
                        .to_string()
                } else {
                    format!("https://deb.debian.org/debian/pool/main/{prefix}/{source}")
                };
                if download(
                    root,
                    &format!("{base}/{}", component.file),
                    &format!("{directory}/{}", component.file),
                )
                .is_err()
                {
                    let sha1 = descriptor_fields
                        .get("Checksums-Sha1")
                        .and_then(|value| {
                            value.lines().find_map(|line| {
                                let columns: Vec<_> = line.split_whitespace().collect();
                                (columns.len() == 3
                                    && columns[2] == component.file
                                    && columns[0].len() == 40
                                    && columns[0].bytes().all(|c| c.is_ascii_hexdigit()))
                                .then(|| columns[0].to_string())
                            })
                        })
                        .ok_or_else(|| t!("debian.descriptor").into_owned())?;
                    download(
                        root,
                        &format!("https://snapshot.debian.org/file/{sha1}"),
                        &format!("{directory}/{}", component.file),
                    )?;
                }
            }
        }
        if !file
            .symlink_metadata()
            .map_err(|e| e.to_string())?
            .is_file()
            || file.metadata().map_err(|e| e.to_string())?.len() != component.size
        {
            return Err(t!("debian.descriptor").into_owned());
        }
        crate::sources::verify_file_sha256(&file, &component.sha256)?;
    }
    Ok(descriptor)
}

pub fn adapt(
    root: &Path,
    directory: &str,
    recipe: &Recipe,
    inputs: &[InputRecord],
    suite: &str,
) -> Result<GeneratedPackaging, String> {
    let bundle = root.join(directory.trim_start_matches('/'));
    let source = bundle.join("source");
    let debian = source.join("debian");
    let original = fs::read_to_string(debian.join("control")).map_err(|e| e.to_string())?;
    let mut paragraphs = Vec::new();
    let automatic = recipe.automatic_packages();
    let expected: BTreeSet<_> = recipe.binary_names().into_iter().collect();
    let mut present = BTreeSet::new();
    let mut binary_architectures = BTreeMap::new();
    for paragraph in original
        .split("\n\n")
        .filter(|paragraph| !paragraph.trim().is_empty())
    {
        let mut record = fields(paragraph)?;
        if record.contains_key("Source") {
            append_relations(
                &mut record,
                "Build-Depends",
                "makedepends",
                &recipe.makedepends,
            )?;
        } else if let Some(name) = record.get("Package").cloned() {
            binary_architectures.insert(
                name.clone(),
                record
                    .get("Architecture")
                    .cloned()
                    .ok_or_else(|| t!("debian.descriptor").into_owned())?,
            );
            if expected.contains(&name) {
                present.insert(name.clone());
            }
            if let Some(coinstallable) = recipe.coinstallable(&name) {
                if coinstallable && record.get("Architecture").is_some_and(|arch| arch == "all") {
                    return Err(t!("recipe.coinstallable").into_owned());
                }
                record.insert(
                    "Multi-Arch".into(),
                    if coinstallable { "same" } else { "no" }.into(),
                );
            }
            append_relations(&mut record, "Depends", "depends", &recipe.depends)?;
            if let Some(package) = recipe.package.get(&name) {
                append_relations(&mut record, "Depends", "depends", &package.depends)?;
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
                append_relations(&mut record, field, &field.to_lowercase(), values)?;
            }
            if let Some(description) = recipe
                .package
                .get(&name)
                .and_then(|package| package.pkgdesc.as_ref())
                .or(recipe.pkgdesc.as_ref())
            {
                record.insert(
                    "Description".into(),
                    crate::packaging::description_value(description),
                );
            }
        }
        paragraphs.push(
            record
                .into_iter()
                .map(|(key, value)| format!("{key}: {}", value.replace('\n', "\n ")))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    if present != expected {
        return Err(t!("build.missing").into_owned());
    }
    fs::write(debian.join("control"), paragraphs.join("\n\n") + "\n").map_err(|e| e.to_string())?;
    let original = fs::read_to_string(debian.join("changelog")).map_err(|e| e.to_string())?;
    let line = original
        .lines()
        .next()
        .ok_or_else(|| t!("debian.descriptor").into_owned())?;
    let (name, rest) = line
        .split_once(" (")
        .ok_or_else(|| t!("debian.descriptor").into_owned())?;
    let version = rest
        .split_once(')')
        .ok_or_else(|| t!("debian.descriptor").into_owned())?
        .0;
    if !crate::dependencies::valid_version(version) {
        return Err(t!("recipe.version").into_owned());
    }
    let version = recipe.generated_version(version);
    let maintainer = recipe
        .maintainer
        .first()
        .map_or("Debstall Builder <debstall@localhost>", String::as_str);
    let changelog = format!(
        "{name} ({version}) {suite}; urgency=medium\n\n  * Rebuild with debscript.\n\n -- {maintainer}  Thu, 01 Jan 1970 00:00:00 +0000\n\n{original}"
    );
    fs::write(debian.join("changelog"), changelog).map_err(|e| e.to_string())?;
    // Patches are applied by the unprivileged worker before this adaptation.
    for input in inputs {
        crate::sources::verify_file_sha256(&bundle.join(&input.snapshot), &input.sha256)?;
    }
    if automatic {
        let mut effective = recipe.clone();
        effective.packages = Some(binary_architectures.keys().cloned().collect());
        effective.optional_packages.clear();
        effective.optional_groups.clear();
        crate::maintscripts::install(&effective, &bundle, inputs, &debian)?;
    } else {
        crate::maintscripts::install(recipe, &bundle, inputs, &debian)?;
    }
    Ok(GeneratedPackaging {
        directory: debian,
        source_name: name.into(),
        version,
        architecture: if recipe.arch.contains(&"all".into()) {
            "all".into()
        } else {
            "any".into()
        },
        binaries: if automatic {
            Vec::new()
        } else {
            recipe.primary_packages().to_vec()
        },
        optional_binaries: recipe.optional_names(),
        discover_binaries: automatic,
        binary_architectures,
    })
}

/// Add dependency names resolved from previously built local recipes.
pub(crate) fn add_local_dependencies(
    control: &Path,
    build: &[String],
    runtime: &[String],
) -> Result<(), String> {
    if build.is_empty() && runtime.is_empty() {
        return Ok(());
    }
    let text = fs::read_to_string(control).map_err(|e| e.to_string())?;
    let mut paragraphs = Vec::new();
    for paragraph in text.split("\n\n").filter(|p| !p.trim().is_empty()) {
        let mut record = fields(paragraph)?;
        if record.contains_key("Source") {
            append_relations(&mut record, "Build-Depends", "makedepends", build)?;
        } else if record.contains_key("Package") {
            append_relations(&mut record, "Depends", "depends", runtime)?;
        }
        paragraphs.push(
            record
                .into_iter()
                .map(|(key, value)| format!("{key}: {}", value.replace('\n', "\n ")))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    fs::write(control, paragraphs.join("\n\n") + "\n").map_err(|e| e.to_string())
}

fn append_relations(
    fields: &mut BTreeMap<String, String>,
    key: &str,
    field: &str,
    values: &[String],
) -> Result<(), String> {
    if values.is_empty() {
        return Ok(());
    }
    let value = fields.entry(key.into()).or_default();
    for relation in values {
        if !value.is_empty() {
            value.push_str(", ");
        }
        value.push_str(&crate::dependencies::Relation::parse(field, relation)?.to_string());
    }
    Ok(())
}
