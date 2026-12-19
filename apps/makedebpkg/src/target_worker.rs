// SPDX-License-Identifier: GPL-3.0-or-later

//! Run Rust filesystem operations in the target, as the isolated build user.

use crate::{debscript::Recipe, packaging::GeneratedPackaging, translator::Translation};
use rust_i18n::t;
use std::path::{Component, Path};

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) enum Task {
    Artifact {
        recipe: Box<Recipe>,
        packaging: GeneratedPackaging,
        architecture: String,
    },
    ExtractSources(Translation),
}

pub(crate) fn execute(root: &Path, uid: &str, directory: &str, task: Task) -> Result<(), String> {
    use std::io::{Seek, SeekFrom};
    let mut input = tempfile::tempfile().map_err(|error| error.to_string())?;
    serde_json::to_writer(&mut input, &task).map_err(|error| error.to_string())?;
    input
        .seek(SeekFrom::Start(0))
        .map_err(|error| error.to_string())?;
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    crate::engine::checked(
        std::process::Command::new("unshare")
            .args(["--pid", "--fork", "--kill-child=KILL"])
            .arg(executable)
            .arg("--target-worker")
            .arg(root)
            .args([uid, directory])
            .stdin(input)
            .stdout(std::process::Stdio::from(std::io::stderr()))
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .env("HOME", directory)
            .env("LC_ALL", "C.UTF-8"),
    )
}

/// Enter the target before dropping all privileges. The already-loaded Rust
/// executable works even when the target uses a different CPU architecture.
pub(crate) fn worker(root: &Path, uid: &str, directory: &str) -> Result<(), String> {
    use rustix::{
        process::{Gid, Uid},
        thread,
    };
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let uid: u32 = uid
        .parse()
        .map_err(|_| t!("engine.worker_root").into_owned())?;
    if !rustix::process::geteuid().is_root()
        || root == Path::new("/")
        || !root.join("tmp/makedebpkg-rs-session-check").is_file()
        || uid < 50000
        || !directory.starts_with("/build/")
        || Path::new(directory)
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::CurDir))
    {
        return Err(t!("engine.worker_root").into_owned());
    }
    let task: Task =
        serde_json::from_reader(std::io::stdin().lock()).map_err(|error| error.to_string())?;
    rustix::process::chroot(&root).map_err(|error| error.to_string())?;
    std::env::set_current_dir("/").map_err(|error| error.to_string())?;
    // This internal mode is single-threaded until credentials have been dropped.
    let gid = Gid::from_raw(65534);
    thread::set_thread_groups(&[gid]).map_err(|error| error.to_string())?;
    thread::set_thread_gid(gid).map_err(|error| error.to_string())?;
    thread::set_thread_uid(Uid::from_raw(uid)).map_err(|error| error.to_string())?;
    let directory = Path::new(directory);
    match task {
        Task::Artifact {
            recipe,
            packaging,
            architecture,
        } => crate::backends::artifact::stage(
            &directory.join("source"),
            &recipe,
            &packaging,
            &architecture,
        ),
        Task::ExtractSources(translation) => {
            crate::translated_sources::extract(directory, &translation)
        }
    }
}
