// SPDX-License-Identifier: GPL-3.0-or-later

//! Stage prebuilt payloads as the isolated build user, before debhelper runs.

use crate::debscript::Recipe;
use rust_i18n::t;
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) fn stage(source: &Path, recipe: &Recipe, architecture: &str) -> Result<(), String> {
    let source = source.canonicalize().map_err(|error| error.to_string())?;
    let input = source.join("debian/artifact.input");
    let work = source.join("artifact-work");
    let stage = source.join(".makedebpkg-stage");
    fs::create_dir(&work).map_err(|error| error.to_string())?;
    fs::create_dir(&stage).map_err(|error| error.to_string())?;

    let mut archives = BTreeMap::new();
    let artifact = if !recipe.sources.is_empty() {
        for (name, source) in &recipe.sources {
            let directory = work.join(name);
            fs::create_dir(&directory).map_err(|error| error.to_string())?;
            let root = extract_archive(
                &input.join(name),
                &directory,
                source.sourcedir.as_deref().unwrap_or("auto"),
            )?;
            archives.insert(name.as_str(), root);
        }
        work
    } else if recipe.kind.as_deref() == Some("appimage") {
        extract_appimage(&input, &work, architecture)?
    } else {
        let filename = super::artifact::filename(&recipe.source)?;
        if super::artifact::archive(filename) {
            extract_archive(&input, &work, recipe.sourcedir.as_deref().unwrap_or("."))?
        } else {
            install_file(&input, &work.join(filename), 0o755)?;
            work
        }
    };
    for name in recipe.binary_names() {
        let destination = stage.join(&name);
        fs::create_dir(&destination).map_err(|error| error.to_string())?;
        if recipe.kind.as_deref() == Some("appimage") {
            install_appimage(&artifact, &destination, &name)?;
        }
        let package = recipe.package.get(&name);
        let files = recipe
            .files
            .iter()
            .chain(package.into_iter().flat_map(|package| &package.files));
        let folders = recipe
            .folders
            .iter()
            .chain(package.into_iter().flat_map(|package| &package.folders));
        if recipe.kind.as_deref() == Some("binary")
            && archives.is_empty()
            && recipe.files.is_empty()
            && recipe.folders.is_empty()
            && recipe
                .package
                .values()
                .all(|package| package.files.is_empty() && package.folders.is_empty())
            && !super::artifact::archive(super::artifact::filename(&recipe.source)?)
        {
            install_file(
                &artifact.join(super::artifact::filename(&recipe.source)?),
                &destination.join("usr/bin").join(&name),
                0o755,
            )?;
        }
        for mapping in folders {
            let (origin, target) = mapping.split_once(':').expect("validated mapping");
            let origin = mapped_origin(&artifact, &archives, origin)?;
            if !origin.is_dir() {
                return Err(t!("packaging.input").into_owned());
            }
            copy_directory(&origin, &destination.join(target.trim_start_matches('/')))?;
        }
        for mapping in files {
            let (origin, target) = mapping.split_once(':').expect("validated mapping");
            let origin = mapped_origin(&artifact, &archives, origin)?;
            let metadata = fs::metadata(&origin).map_err(|error| error.to_string())?;
            if !metadata.is_file() {
                return Err(t!("packaging.input").into_owned());
            }
            let mode = if metadata.permissions().mode() & 0o111 != 0 {
                0o755
            } else {
                0o644
            };
            install_file(
                &origin,
                &destination.join(target.trim_start_matches('/')),
                mode,
            )?;
        }
    }
    Ok(())
}

fn extract_archive(input: &Path, work: &Path, sourcedir: &str) -> Result<PathBuf, String> {
    crate::engine::checked(
        Command::new("bsdtar")
            .args(["--no-same-owner", "-xf"])
            .arg(input)
            .arg("-C")
            .arg(work),
    )?;
    archive_root(work, sourcedir)
}

fn mapped_origin(
    artifact: &Path,
    archives: &BTreeMap<&str, PathBuf>,
    origin: &str,
) -> Result<PathBuf, String> {
    if archives.is_empty() {
        return contained(artifact, &artifact.join(origin));
    }
    let (name, relative) = origin.split_once('/').unwrap_or((origin, ""));
    let root = archives
        .get(name)
        .ok_or_else(|| t!("artifact.named_mapping", mapping = origin).into_owned())?;
    contained(root, &root.join(relative))
}

fn contained(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let path = path.canonicalize().map_err(|error| error.to_string())?;
    if !path.starts_with(root) {
        return Err(t!("packaging.input").into_owned());
    }
    Ok(path)
}

fn archive_root(root: &Path, selected: &str) -> Result<PathBuf, String> {
    if selected == "auto" {
        let entries = fs::read_dir(root)
            .map_err(|error| error.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?;
        if entries.len() == 1
            && entries[0]
                .file_type()
                .map_err(|error| error.to_string())?
                .is_dir()
        {
            return Ok(entries[0].path());
        }
        return Ok(root.into());
    }
    let path = contained(root, &root.join(selected))?;
    if !path.is_dir() {
        return Err(t!("packaging.input").into_owned());
    }
    Ok(path)
}

fn install_file(input: &Path, destination: &Path, mode: u32) -> Result<(), String> {
    crate::engine::checked(
        Command::new("install")
            .arg(format!("-Dm{mode:o}"))
            .arg("--")
            .arg(input)
            .arg(destination),
    )
}

fn copy_directory(input: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    // Preserve symlinks, hardlinks, modes and timestamps using native cp.
    crate::engine::checked(
        Command::new("cp")
            .args(["-a", "--no-preserve=ownership", "--"])
            .arg(input.join("."))
            .arg(destination),
    )
}

fn extract_appimage(input: &Path, work: &Path, architecture: &str) -> Result<PathBuf, String> {
    let mut header = [0; 20];
    fs::File::open(input)
        .and_then(|mut file| file.read_exact(&mut header))
        .map_err(|error| error.to_string())?;
    let machine = match header[5] {
        1 => u16::from_le_bytes([header[18], header[19]]),
        2 => u16::from_be_bytes([header[18], header[19]]),
        _ => return Err(t!("artifact.appimage_header").into_owned()),
    };
    let expected = match architecture {
        "amd64" => Some(62),
        "i386" => Some(3),
        "arm64" => Some(183),
        "armhf" | "armel" => Some(40),
        "riscv64" => Some(243),
        "ppc64el" => Some(21),
        "s390x" => Some(22),
        _ => None,
    };
    if &header[..4] != b"\x7fELF"
        || &header[8..11] != b"AI\x02"
        || expected.is_some_and(|expected| machine != expected)
    {
        return Err(t!("artifact.appimage_header").into_owned());
    }
    fs::set_permissions(input, fs::Permissions::from_mode(0o755))
        .map_err(|error| error.to_string())?;
    crate::engine::checked(
        Command::new(input)
            .current_dir(work)
            .arg("--appimage-extract"),
    )?;
    let root = work.join("squashfs-root");
    if !root
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.is_dir())
    {
        return Err(t!("artifact.appimage_header").into_owned());
    }
    let run = contained(&root, &root.join("AppRun"))?;
    if !run.is_file()
        || fs::metadata(run)
            .map_err(|error| error.to_string())?
            .permissions()
            .mode()
            & 0o111
            == 0
    {
        return Err(t!("artifact.appimage_header").into_owned());
    }
    Ok(root)
}

fn install_appimage(root: &Path, stage: &Path, name: &str) -> Result<(), String> {
    copy_directory(root, &stage.join("opt").join(name))?;
    // A native Rust launcher preserves argv[0] and forwards the arguments to
    // AppRun, including when AppRun relies on its own absolute path.
    let launcher = stage.join("usr/bin").join(name);
    fs::create_dir_all(launcher.parent().unwrap()).map_err(|error| error.to_string())?;
    let mut source = tempfile::Builder::new()
        .suffix(".rs")
        .tempfile_in(stage)
        .map_err(|error| error.to_string())?;
    use std::io::Write;
    source
        .write_all(include_bytes!("appimage_launcher.rs"))
        .map_err(|error| error.to_string())?;
    crate::engine::checked(
        Command::new("rustc")
            .args([
                "--edition=2021",
                "--crate-name",
                "appimage_launcher",
                "-C",
                "opt-level=s",
                "-C",
                "strip=symbols",
            ])
            .env("MAKEDEBPKG_APPRUN", format!("/opt/{name}/AppRun"))
            .arg(source.path())
            .arg("-o")
            .arg(&launcher),
    )?;
    drop(source);

    for directory in ["icons", "metainfo", "appdata", "mime"] {
        let candidate = root.join("usr/share").join(directory);
        if candidate.is_dir() {
            copy_directory(
                &contained(root, &candidate)?,
                &stage.join("usr/share").join(directory),
            )?;
        }
    }
    for directory in [root.to_path_buf(), root.join("usr/share/applications")] {
        if !directory.is_dir() {
            continue;
        }
        for entry in
            fs::read_dir(contained(root, &directory)?).map_err(|error| error.to_string())?
        {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            if path
                .extension()
                .is_some_and(|extension| extension == "desktop")
                && path.is_file()
            {
                let content = fs::read_to_string(contained(root, &path)?)
                    .map_err(|error| error.to_string())?;
                let dest = stage.join("usr/share/applications").join(entry.file_name());
                fs::create_dir_all(dest.parent().unwrap()).map_err(|error| error.to_string())?;
                fs::write(&dest, rewrite_desktop(&content, name))
                    .map_err(|error| error.to_string())?;
                fs::set_permissions(dest, fs::Permissions::from_mode(0o644))
                    .map_err(|error| error.to_string())?;
            }
        }
    }
    for entry in fs::read_dir(root).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| matches!(extension, "png" | "svg" | "xpm"))
            && path.is_file()
        {
            install_file(
                &contained(root, &path)?,
                &stage.join("usr/share/pixmaps").join(entry.file_name()),
                0o644,
            )?;
        }
    }
    Ok(())
}

fn rewrite_desktop(content: &str, name: &str) -> String {
    let launcher = format!("/usr/bin/{name}");
    let mut result = String::new();
    for line in content.lines() {
        if let Some(command) = line.strip_prefix("Exec=") {
            let end = if let Some(quoted) = command.strip_prefix('"') {
                quoted
                    .find('"')
                    .map(|index| index + 2)
                    .unwrap_or(command.len())
            } else {
                command.find(char::is_whitespace).unwrap_or(command.len())
            };
            result.push_str(&format!("Exec={launcher}{}", &command[end..]));
        } else if line.starts_with("TryExec=") {
            result.push_str(&format!("TryExec={launcher}"));
        } else {
            result.push_str(line);
        }
        result.push('\n');
    }
    result
}
