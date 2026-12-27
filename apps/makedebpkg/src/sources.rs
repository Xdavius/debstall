// SPDX-License-Identifier: GPL-3.0-or-later

//! Acquire Git sources and prepare recipe inputs before build execution.

use std::path::{Path, PathBuf};

use rust_i18n::t;

pub use crate::checksums::{git_source_sha256, verify_file_sha256};
use crate::debscript::Recipe;
use crate::releases::github_latest_release;
pub use crate::releases::github_release_tag;

#[derive(Debug, PartialEq, Eq)]
pub struct LocalInput {
    pub declared: String,
    pub field: &'static str,
    pub path: PathBuf,
}

/// Inspect only local inputs. Git-tree paths and remote sources are checked
/// later, after acquisition. Inspection does not execute prerequisite recipes.
/// Files must be checked again when copied to prevent replacement races.
pub fn inspect_local_inputs(
    recipe_path: &Path,
    recipe: &Recipe,
) -> Result<Vec<LocalInput>, String> {
    let canonical = std::fs::canonicalize(recipe_path)
        .map_err(|error| format!("{}: {error}", recipe_path.display()))?;
    let directory = canonical.parent().expect("canonical recipe has a parent");
    let mut inputs = Vec::new();
    if let Some(translation) = &recipe.translation {
        for location in &translation.local_sources {
            inputs.push(check_file(directory, "translator.source", location)?);
        }
    }
    for (field, values) in [
        ("patches", &recipe.patches),
        ("extramakedepends", &recipe.extramakedepends),
        ("extradepends", &recipe.extradepends),
    ] {
        for value in values {
            let (file, selector) = if field == "patches" {
                (value.as_str(), None)
            } else {
                crate::planner::dependency_reference(value)?
            };
            let input = check_file(directory, field, file)?;
            if let Some(selector) = selector {
                let text = std::fs::read_to_string(&input.path).map_err(|e| e.to_string())?;
                let prerequisite = Recipe::parse(&input.path, &text).map_err(|e| e.to_string())?;
                crate::planner::resolve_dependency_selection(&prerequisite, Some(selector))?;
            }
            inputs.push(input);
        }
    }
    if let Some(repository) = &recipe.repository {
        for key in std::iter::once(&repository.key).chain(
            repository
                .variants
                .values()
                .filter_map(|variant| variant.key.as_ref()),
        ) {
            inputs.push(check_file(directory, "repository.key", key)?);
        }
    }
    for value in &recipe.local_files {
        let (source, _) = value
            .split_once(':')
            .ok_or_else(|| t!("recipe.mapping", field = "local_files").into_owned())?;
        inputs.push(check_file(directory, "local_files", source)?);
    }
    for package in recipe.package.values() {
        for value in &package.local_files {
            let (source, _) = value.split_once(':').expect("validated mapping");
            inputs.push(check_file(directory, "package.local_files", source)?);
        }
    }
    for (scripts, package) in std::iter::once((&recipe.scripts, false)).chain(
        recipe
            .package
            .values()
            .map(|package| (&package.scripts, true)),
    ) {
        for (name, value) in scripts.entries() {
            if let Some(value) = value {
                let field = crate::maintscripts::input_field(name, package);
                let input = check_file(directory, field, value)?;
                let content = std::fs::read(&input.path).map_err(|e| e.to_string())?;
                crate::maintscripts::validate(field, &content)?;
                inputs.push(input);
            }
        }
    }
    if !recipe.artifact_type()
        && !recipe.git_source()
        && recipe.source.ends_with(".dsc")
        && !recipe.source.starts_with("https://")
        && !recipe.source.starts_with("http://")
    {
        inputs.push(check_file(directory, "source", &recipe.source)?);
        let descriptor =
            std::fs::read_to_string(directory.join(&recipe.source)).map_err(|e| e.to_string())?;
        for component in crate::sources_debian::components(&descriptor).unwrap_or_default() {
            let relative = Path::new(&recipe.source)
                .parent()
                .unwrap_or(Path::new(""))
                .join(&component.file);
            if directory.join(&relative).exists() {
                inputs.push(check_file(
                    directory,
                    "source_component",
                    relative.to_str().ok_or_else(|| {
                        t!("source.snapshot", path = relative.display()).into_owned()
                    })?,
                )?);
            }
        }
    }
    if recipe.artifact_type() && recipe.kind.as_deref() != Some("meta") {
        for (source, _) in recipe
            .source_inputs()
            .filter(|(source, _)| !source.starts_with("https://"))
        {
            if !inputs
                .iter()
                .any(|input| input.field == "source" && input.declared == source)
            {
                inputs.push(check_file(directory, "source", source)?);
            }
        }
    }
    Ok(inputs)
}

/// Snapshot non-Git recipes before entering the privileged bootstrap.
pub fn snapshot_recipe(
    path: &Path,
    recipe: &Recipe,
    destination: &Path,
) -> Result<Vec<InputRecord>, String> {
    std::fs::create_dir_all(destination.join("inputs")).map_err(|e| e.to_string())?;
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    let directory = path.parent().expect("recipe parent");
    let directory_fd = std::fs::File::open(directory).map_err(|e| e.to_string())?;
    let mut records = Vec::new();
    for (index, input) in inspect_local_inputs(&path, recipe)?.iter().enumerate() {
        let relative = PathBuf::from(format!("inputs/{index}.input"));
        let (sha256, mode) = snapshot_input(
            directory,
            &directory_fd,
            input,
            &destination.join(&relative),
        )?;
        records.push(InputRecord {
            field: input.field.into(),
            declared: input.declared.clone(),
            snapshot: relative,
            sha256,
            mode,
        });
    }
    Ok(records)
}

fn check_file(directory: &Path, field: &'static str, value: &str) -> Result<LocalInput, String> {
    let path = directory.join(value).canonicalize().map_err(|error| {
        t!(
            "source.local_missing",
            field = field,
            value = value,
            error = error
        )
        .into_owned()
    })?;
    if !path.starts_with(directory) || !path.is_file() {
        return Err(t!("source.local_outside", field = field, value = value).into_owned());
    }
    Ok(LocalInput {
        field,
        declared: value.into(),
        path,
    })
}

#[derive(Debug, Clone)]
pub enum GitRemote {
    Https(String),
    /// Explicit local transport for native tests and trusted local repositories.
    /// Recipe loading continues to require HTTPS Git sources.
    Local(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitReference {
    Head,
    Branch(String),
    Tag(String),
    LatestTag,
    Commit(String),
    Release(String),
}

impl GitReference {
    fn accepts_resolved(&self, reference: &str) -> bool {
        match self {
            Self::Head => reference == "HEAD",
            Self::Branch(name) => reference == format!("refs/heads/{name}"),
            Self::LatestTag => Self::accepts_tag(reference),
            Self::Release(value) if value == "latest" => Self::accepts_tag(reference),
            Self::Tag(name) => reference == format!("refs/tags/{name}"),
            Self::Commit(value) => reference.eq_ignore_ascii_case(value),
            Self::Release(value) if is_commit(value) => reference.eq_ignore_ascii_case(value),
            Self::Release(value) => {
                reference == format!("refs/tags/{value}")
                    || (!value.starts_with('v') && reference == format!("refs/tags/v{value}"))
            }
        }
    }

    fn accepts_tag(reference: &str) -> bool {
        reference.starts_with("refs/tags/")
            && run_git(None, &["check-ref-format".into(), reference.into()]).is_ok()
    }

    pub(crate) fn pinned(&self) -> bool {
        match self {
            Self::Commit(_) | Self::Tag(_) => true,
            Self::Release(value) => value != "latest",
            _ => false,
        }
    }

    pub(crate) fn remote_ref(&self) -> Result<String, String> {
        if let Self::Release(value) = self {
            if value == "latest" || is_commit(value) {
                return Ok(format!("release:{value}"));
            }
            run_git(
                None,
                &[
                    "check-ref-format".into(),
                    format!("refs/tags/{value}").into(),
                ],
            )?;
            return Ok(format!("release:{value}"));
        }
        let reference = match self {
            Self::Head => return Ok("HEAD".into()),
            Self::Branch(name) if !name.starts_with('-') => format!("refs/heads/{name}"),
            Self::LatestTag => return Ok("tag:latest".into()),
            Self::Commit(id) if is_commit(id) => return Ok(id.to_ascii_lowercase()),
            Self::Tag(name) => format!("refs/tags/{name}"),
            _ => return Err(t!("git.reference").into_owned()),
        };
        run_git(None, &["check-ref-format".into(), reference.clone().into()])?;
        Ok(reference)
    }
}

#[derive(Debug)]
pub struct GitSource {
    pub remote: GitRemote,
    pub reference: GitReference,
}

#[derive(Debug)]
pub struct PreparedGit {
    pub directory: PathBuf,
    pub commit: String,
    pub reference: String,
    pub refreshed: bool,
}

impl GitSource {
    pub fn from_recipe(recipe: &Recipe) -> Result<Self, String> {
        if !recipe.git_source() || recipe.artifact_type() {
            return Err(t!("git.recipe").into_owned());
        }
        Ok(Self {
            remote: GitRemote::Https(recipe.source.clone()),
            reference: recipe.git_reference()?,
        })
    }

    /// Acquire with native Git and produce an independent checkout. The control
    /// process prepares source data here; recipe build functions execute later
    /// in the target chroot. This method never runs recipe commands.
    pub fn prepare(
        &self,
        cache: &crate::cache::Cache,
        policy: &crate::cache::CachePolicy,
        destination: &Path,
    ) -> Result<PreparedGit, String> {
        self.prepare_with_latest(cache, policy, destination, github_latest_release)
    }

    pub fn prepare_with_latest(
        &self,
        cache: &crate::cache::Cache,
        policy: &crate::cache::CachePolicy,
        destination: &Path,
        latest: impl FnOnce(&GitRemote) -> Result<String, String>,
    ) -> Result<PreparedGit, String> {
        use sha2::{Digest, Sha256};
        use std::ffi::OsString;
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        use std::time::SystemTime;

        if !cache.root().is_absolute() || !destination.is_absolute() {
            return Err(t!("git.absolute").into_owned());
        }
        ensure_absent(destination)?;
        let parent = destination
            .parent()
            .ok_or_else(|| t!("git.destination").into_owned())?;
        let parent = parent
            .canonicalize()
            .map_err(|error| format!("{}: {error}", parent.display()))?;
        let name = destination
            .file_name()
            .ok_or_else(|| t!("git.destination").into_owned())?;
        let destination = parent.join(name);
        let remote: OsString = match &self.remote {
            GitRemote::Https(url)
                if url.starts_with("https://")
                    && url.len() > 8
                    && !url.chars().any(|c| c.is_control() || c.is_whitespace()) =>
            {
                url.into()
            }
            GitRemote::Local(path) if path.is_absolute() => path
                .canonicalize()
                .map_err(|error| format!("{}: {error}", path.display()))?
                .into(),
            _ => return Err(t!("git.remote").into_owned()),
        };
        let selector = self.reference.remote_ref()?;
        let remote_key = format!("{:x}", Sha256::digest(remote.as_encoded_bytes()));
        let reference_key = format!("{:x}", Sha256::digest(selector.as_bytes()));
        let entry = cache.root().join("git").join(&remote_key);
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&entry)
            .map_err(|error| format!("{}: {error}", entry.display()))?;
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(entry.join("repository.lock"))
            .map_err(|error| error.to_string())?;
        rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)
            .map_err(|error| t!("git.lock", error = error).into_owned())?;
        let repository = entry.join("repository.git");
        if !repository.exists() {
            let refs = run_git(None, &["ls-remote".into(), "--".into(), remote.clone()])?;
            let format = if String::from_utf8_lossy(&refs)
                .lines()
                .filter_map(|line| line.split_once('\t'))
                .any(|(oid, _)| oid.len() == 64)
            {
                "sha256"
            } else {
                "sha1"
            };
            let staging = tempfile::Builder::new()
                .prefix(".initialize-")
                .tempdir_in(&entry)
                .map_err(|error| error.to_string())?;
            let temporary = staging.path().join("repository.git");
            run_git(
                None,
                &[
                    "init".into(),
                    "--bare".into(),
                    format!("--object-format={format}").into(),
                    "--quiet".into(),
                    temporary.as_os_str().into(),
                ],
            )?;
            publish_directory(&temporary, &repository)?;
        }
        let cache_ref = format!("refs/debstall/{reference_key}");
        let metadata_key = format!("git-{remote_key}-{reference_key}");
        // Missing cached objects or refs must not be hidden by a fresh marker.
        let reference_file = entry.join(format!("reference-{reference_key}"));
        let cached_reference = std::fs::read_to_string(&reference_file)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| self.reference.accepts_resolved(value));
        let cached = resolve_commit(&repository, &cache_ref);
        let fixed_commit_matches = match &self.reference {
            GitReference::Commit(value) => cached
                .as_ref()
                .is_ok_and(|commit| commit.eq_ignore_ascii_case(value)),
            GitReference::Release(value) if is_commit(value) => cached
                .as_ref()
                .is_ok_and(|commit| commit.eq_ignore_ascii_case(value)),
            _ => true,
        };
        let refresh = cached.is_err()
            || !fixed_commit_matches
            || cached_reference.is_none()
            || cache.status_at(&metadata_key, policy, SystemTime::now())?
                != crate::cache::Status::Fresh;
        let reference = if refresh {
            let reference = self.resolve_reference(&remote, latest)?;
            run_git(
                Some(&repository),
                &[
                    "fetch".into(),
                    "--quiet".into(),
                    "--no-tags".into(),
                    "--depth=1".into(),
                    "--force".into(),
                    "--atomic".into(),
                    "--".into(),
                    remote,
                    format!("{reference}:{cache_ref}").into(),
                ],
            )?;
            resolve_commit(&repository, &cache_ref)?;
            {
                use std::io::Write;
                let mut file =
                    tempfile::NamedTempFile::new_in(&entry).map_err(|error| error.to_string())?;
                writeln!(file, "{reference}").map_err(|error| error.to_string())?;
                file.persist(&reference_file)
                    .map_err(|error| error.to_string())?;
            }
            cache.record_success(&metadata_key, SystemTime::now())?;
            reference
        } else {
            cached_reference.expect("cached reference checked")
        };
        let commit = resolve_commit(&repository, &cache_ref)?;
        let staging = tempfile::Builder::new()
            .prefix(".source-")
            .tempdir_in(&parent)
            .map_err(|error| error.to_string())?;
        let tree = staging.path().join("tree");
        let format = run_git(
            Some(&repository),
            &["rev-parse".into(), "--show-object-format".into()],
        )?;
        let format = String::from_utf8_lossy(&format).trim().to_string();
        if !matches!(format.as_str(), "sha1" | "sha256") {
            return Err(t!("git.commit").into_owned());
        }
        run_git(
            None,
            &[
                "init".into(),
                "--quiet".into(),
                format!("--object-format={format}").into(),
                tree.as_os_str().into(),
            ],
        )?;
        std::fs::set_permissions(&tree, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| error.to_string())?;
        // A local fetch copies objects. The worktree never depends on alternates,
        // hardlinks or the lifetime of the persistent source cache.
        let target_ref = if reference.starts_with("refs/tags/") {
            reference.clone()
        } else {
            "refs/debstall/source".into()
        };
        run_git(
            Some(&tree),
            &[
                "fetch".into(),
                "--quiet".into(),
                "--no-tags".into(),
                "--depth=1".into(),
                "--update-shallow".into(),
                "--".into(),
                repository.as_os_str().into(),
                format!("{cache_ref}:{target_ref}").into(),
            ],
        )?;
        run_git(
            Some(&tree),
            &[
                "checkout".into(),
                "--quiet".into(),
                "--detach".into(),
                commit.clone().into(),
                "--".into(),
            ],
        )?;
        // Keep the cache lock until the independent checkout has been produced.
        publish_directory(&tree, &destination)?;
        Ok(PreparedGit {
            directory: destination,
            commit,
            reference,
            refreshed: refresh,
        })
    }
}

fn ensure_absent(path: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{}: {error}", path.display())),
        Ok(_) => Err(t!("git.exists", path = path.display()).into_owned()),
    }
}

fn publish_directory(source: &Path, destination: &Path) -> Result<(), String> {
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        source,
        rustix::fs::CWD,
        destination,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(|error| t!("git.publish", path = destination.display(), error = error).into_owned())
}

fn resolve_commit(repository: &Path, reference: &str) -> Result<String, String> {
    let output = run_git(
        Some(repository),
        &[
            "rev-parse".into(),
            "--verify".into(),
            format!("{reference}^{{commit}}").into(),
        ],
    )?;
    let commit = String::from_utf8_lossy(&output).trim().to_string();
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(t!("git.commit").into_owned());
    }
    Ok(commit)
}

pub fn git_command(directory: Option<&Path>) -> std::process::Command {
    let mut command = std::process::Command::new("git");
    // Do not inherit Git configuration overrides, executable filters, hooks,
    // alternate object stores or certificate-verification bypasses.
    command.env_clear();
    for key in [
        "PATH",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "https_proxy",
        "http_proxy",
        "all_proxy",
        "no_proxy",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
    ] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    command
        .env("LC_ALL", "C")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.autocrlf=false",
            "-c",
            "gc.auto=0",
            "-c",
            "submodule.recurse=false",
            "-c",
            "fetch.recurseSubmodules=false",
            "-c",
            "maintenance.auto=false",
            "-c",
            "protocol.ext.allow=never",
            "-c",
            "protocol.file.allow=always",
        ]);
    if let Some(directory) = directory {
        command.arg("-C").arg(directory);
    }
    command
}

pub fn run_git(
    directory: Option<&Path>,
    arguments: &[std::ffi::OsString],
) -> Result<Vec<u8>, String> {
    let output = crate::process::output(git_command(directory).args(arguments))
        .map_err(|error| t!("git.start", error = error).into_owned())?;
    if !output.status.success() {
        let stderr =
            String::from_utf8_lossy(&output.stderr[output.stderr.len().saturating_sub(4096)..]);
        return Err(t!(
            "git.failed",
            status = output.status,
            details = stderr.trim()
        )
        .into_owned());
    }
    Ok(output.stdout)
}

impl PreparedGit {
    /// Resolve a source subdirectory only after checkout, when symlinks exist.
    pub fn source_directory(&self, relative: &str) -> Result<PathBuf, String> {
        use std::path::Component;
        let path = Path::new(relative);
        if relative.is_empty()
            || path.components().any(|part| {
                matches!(
                    part,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(t!("git.source_directory", path = relative).into_owned());
        }
        let root = self
            .directory
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let resolved = root.join(path).canonicalize().map_err(|error| {
            t!(
                "git.source_directory_missing",
                path = relative,
                error = error
            )
            .into_owned()
        })?;
        if !resolved.starts_with(&root) || !resolved.is_dir() {
            return Err(t!("git.source_directory", path = relative).into_owned());
        }
        Ok(resolved)
    }

    pub(crate) fn extra_folder(&self, relative: &str) -> Result<PathBuf, String> {
        let root = self
            .directory
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let directory = self.source_directory(relative)?;
        if directory == root || directory.starts_with(root.join(".git")) {
            return Err(t!("git.source_directory", path = relative).into_owned());
        }
        Ok(directory)
    }
}

#[derive(Debug)]
pub struct PreparedRecipe {
    pub root: PathBuf,
    pub source: PreparedGit,
    pub recipe: Recipe,
    pub inputs: Vec<InputRecord>,
}

/// Snapshot paths are relative to the published recipe bundle.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct InputRecord {
    pub field: String,
    pub declared: String,
    pub snapshot: PathBuf,
    pub sha256: String,
    pub mode: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Provenance {
    pub format_version: u32,
    pub recipe_sha256: String,
    pub source_commit: String,
    pub source_sha256: String,
    pub source_reference: String,
    pub inputs: Vec<InputRecord>,
}

impl GitSource {
    /// Prepare sources and inputs, reporting errors against the recipe file.
    pub fn prepare_recipe(
        &self,
        recipe_path: &Path,
        cache: &crate::cache::Cache,
        policy: &crate::cache::CachePolicy,
        destination: &Path,
    ) -> Result<PreparedRecipe, String> {
        self.prepare_recipe_inner(recipe_path, cache, policy, destination)
            .map_err(|message| format!("{}: {message}", recipe_path.display()))
    }

    /// Prepare a complete recipe source bundle. No build is performed.
    /// The local remote variant is an explicit transport override for tests.
    fn prepare_recipe_inner(
        &self,
        recipe_path: &Path,
        cache: &crate::cache::Cache,
        policy: &crate::cache::CachePolicy,
        destination: &Path,
    ) -> Result<PreparedRecipe, String> {
        use sha2::{Digest, Sha256};
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;

        if !destination.is_absolute() {
            return Err(t!("git.absolute").into_owned());
        }
        ensure_absent(destination)?;
        let parent = destination
            .parent()
            .ok_or_else(|| t!("git.destination").into_owned())?
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let destination = parent.join(
            destination
                .file_name()
                .ok_or_else(|| t!("git.destination").into_owned())?,
        );
        let canonical = recipe_path
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let text = std::fs::read_to_string(&canonical).map_err(|error| error.to_string())?;
        let recipe = Recipe::parse(recipe_path, &text).map_err(|error| error.message)?;
        let expected = Self::from_recipe(&recipe)?;
        if self.reference != expected.reference
            || matches!(&self.remote, GitRemote::Https(url) if url != &recipe.source)
        {
            return Err(t!("git.recipe_mismatch").into_owned());
        }
        let declared_inputs = inspect_local_inputs(&canonical, &recipe)?;
        let directory = canonical.parent().expect("canonical recipe has a parent");
        let directory_fd = std::fs::File::open(directory).map_err(|error| error.to_string())?;
        let staging = tempfile::Builder::new()
            .prefix(".recipe-")
            .tempdir_in(parent)
            .map_err(|error| error.to_string())?;
        std::fs::create_dir(staging.path().join("inputs")).map_err(|error| error.to_string())?;
        let mut inputs = Vec::new();
        for (index, input) in declared_inputs.iter().enumerate() {
            let relative = PathBuf::from(format!("inputs/{index:04}.input"));
            let file = staging.path().join(&relative);
            let (digest, mode) = snapshot_input(directory, &directory_fd, input, &file)?;
            inputs.push(InputRecord {
                field: input.field.into(),
                declared: input.declared.clone(),
                snapshot: relative,
                sha256: digest,
                mode,
            });
        }
        let mut recipe_snapshot = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(staging.path().join("recipe.debscript"))
            .map_err(|error| error.to_string())?;
        recipe_snapshot
            .write_all(text.as_bytes())
            .map_err(|error| error.to_string())?;
        let mut source = self.prepare(cache, policy, &staging.path().join("source"))?;
        let source_sha256 = git_source_sha256(&source.directory, &source.commit)?;
        if let Some(expected) = recipe.sha256.as_deref().filter(|value| *value != "skip") {
            if !source_sha256.eq_ignore_ascii_case(expected) {
                return Err(t!(
                    "source.sha_mismatch",
                    expected = expected,
                    actual = source_sha256
                )
                .into_owned());
            }
        }
        let patches: Vec<_> = inputs
            .iter()
            .filter(|input| input.field == "patches")
            .map(|input| (input.declared.clone(), staging.path().join(&input.snapshot)))
            .collect();
        crate::patches::apply(&source, &patches)?;
        source.source_directory(recipe.sourcedir.as_deref().unwrap_or("."))?;
        for package in recipe.package.values() {
            if let Some(directory) = &package.sourcedir {
                source.source_directory(directory)?;
            }
        }
        for mapping in &recipe.files {
            let (origin, _) = mapping.split_once(':').expect("validated file mapping");
            check_file(&source.directory, "files", origin)?;
        }
        for mapping in recipe
            .folders
            .iter()
            .chain(recipe.package.values().flat_map(|package| &package.folders))
        {
            let (origin, _) = mapping.split_once(':').expect("validated folder mapping");
            source.extra_folder(origin)?;
        }
        let provenance = Provenance {
            format_version: 3,
            recipe_sha256: format!("{:x}", Sha256::digest(text.as_bytes())),
            source_commit: source.commit.clone(),
            source_sha256,
            source_reference: source.reference.clone(),
            inputs,
        };
        let metadata = toml::to_string(&provenance).map_err(|error| error.to_string())?;
        std::fs::write(staging.path().join("provenance.toml"), metadata)
            .map_err(|error| error.to_string())?;
        publish_directory(staging.path(), &destination)?;
        // The entire directory has moved. Disable cleanup of the former name.
        let _ = staging.keep();
        source.directory = destination.join("source");
        Ok(PreparedRecipe {
            root: destination,
            source,
            recipe,
            inputs: provenance.inputs,
        })
    }
}

pub(crate) fn snapshot_input(
    directory: &Path,
    directory_fd: &std::fs::File,
    input: &LocalInput,
    destination: &Path,
) -> Result<(String, u32), String> {
    use rustix::fs::{Mode, OFlags, openat};
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    use std::os::unix::fs::OpenOptionsExt;

    // Resolve permitted links, then reopen the resolved path by directory FDs
    // without following replacement symlinks in any component.
    let checked = check_file(directory, input.field, &input.declared)?;
    let relative = checked.path.strip_prefix(directory).map_err(|_| {
        t!(
            "source.local_outside",
            field = input.field,
            value = &input.declared
        )
        .into_owned()
    })?;
    let components: Vec<_> = relative.components().collect();
    let mut parent = directory_fd
        .try_clone()
        .map_err(|error| error.to_string())?;
    for component in &components[..components.len().saturating_sub(1)] {
        let fd = openat(
            &parent,
            component.as_os_str(),
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|error| {
            t!(
                "source.snapshot",
                field = input.field,
                value = &input.declared,
                error = error
            )
            .into_owned()
        })?;
        parent = fd.into();
    }
    let name = components.last().ok_or_else(|| {
        t!(
            "source.local_outside",
            field = input.field,
            value = &input.declared
        )
        .into_owned()
    })?;
    let fd = openat(
        &parent,
        name.as_os_str(),
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|error| {
        t!(
            "source.snapshot",
            field = input.field,
            value = &input.declared,
            error = error
        )
        .into_owned()
    })?;
    let mut reader = std::fs::File::from(fd);
    let metadata = reader.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err(t!(
            "source.local_outside",
            field = input.field,
            value = &input.declared
        )
        .into_owned());
    }
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(destination)
        .map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        output
            .write_all(&buffer[..count])
            .map_err(|error| error.to_string())?;
        hasher.update(&buffer[..count]);
    }
    Ok((
        format!("{:x}", hasher.finalize()),
        std::os::unix::fs::PermissionsExt::mode(&metadata.permissions()) & 0o777,
    ))
}

pub fn is_commit(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|c| c.is_ascii_hexdigit())
}
