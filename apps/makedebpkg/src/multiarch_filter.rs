// SPDX-License-Identifier: GPL-3.0-or-later

//! Standalone target-side filter, compiled by debhelper when needed.

use std::{fs, path::Path, process::Command};

struct Package {
    name: &'static str,
    message: &'static str,
    exceptions: &'static [Exception],
}

struct Exception {
    architecture: Option<&'static str>,
    path: &'static str,
    message: &'static str,
}

fn query(program: &str, argument: &str) -> Result<String, String> {
    let output = Command::new(program)
        .arg(argument)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!("{program} {argument} failed"));
    }
    let value = String::from_utf8(output.stdout).map_err(|error| error.to_string())?;
    let value = value.trim();
    if value.is_empty()
        || !value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
    {
        return Err(format!("Invalid target value: {value}"));
    }
    Ok(value.into())
}

fn check_file(stage: &Path, relative: &Path) -> bool {
    for parent in relative.ancestors().skip(1) {
        if stage
            .join(parent)
            .symlink_metadata()
            .map_or(true, |metadata| metadata.file_type().is_symlink())
        {
            return false;
        }
    }
    // A symlink is an explicit file exception; its target need not exist.
    stage
        .join(relative)
        .symlink_metadata()
        .map_or(false, |metadata| {
            metadata.is_file() || metadata.file_type().is_symlink()
        })
}

fn prune(directory: &Path, stage: &Path, keep: &impl Fn(&Path) -> bool) -> Result<bool, String> {
    let mut empty = true;
    for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if entry
            .file_type()
            .map_err(|error| error.to_string())?
            .is_dir()
        {
            if prune(&path, stage, keep)? {
                fs::remove_dir(&path).map_err(|error| error.to_string())?;
            } else {
                empty = false;
            }
        } else if keep(path.strip_prefix(stage).expect("stage root")) {
            empty = false;
        } else {
            fs::remove_file(&path).map_err(|error| error.to_string())?;
            println!("  - {}", path.display());
        }
    }
    Ok(empty)
}

fn filter() -> Result<(), String> {
    let architecture = query("dpkg", "--print-architecture")?;
    let native = std::env::var("MAKEDEBPKG_NATIVE_ARCH").unwrap_or_else(|_| architecture.clone());
    let multiarch = query("dpkg-architecture", "-qDEB_HOST_MULTIARCH")?;
    let gnu_type = query("dpkg-architecture", "-qDEB_HOST_GNU_TYPE")?;
    let rust_target = match architecture.as_str() {
        "amd64" => Some("x86_64-unknown-linux-gnu"),
        "i386" => Some("i686-unknown-linux-gnu"),
        "arm64" => Some("aarch64-unknown-linux-gnu"),
        "armhf" => Some("armv7-unknown-linux-gnueabihf"),
        "armel" => Some("arm-unknown-linux-gnueabi"),
        "ppc64el" => Some("powerpc64le-unknown-linux-gnu"),
        "ppc64" => Some("powerpc64-unknown-linux-gnu"),
        "s390x" => Some("s390x-unknown-linux-gnu"),
        "riscv64" => Some("riscv64gc-unknown-linux-gnu"),
        "loong64" => Some("loongarch64-unknown-linux-gnu"),
        _ => None,
    };
    if native.is_empty()
        || !native.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
        || !Path::new("debian")
            .symlink_metadata()
            .map_or(false, |metadata| metadata.is_dir())
    {
        return Err("Invalid target or Debian packaging directory".into());
    }
    // Check every declaration before pruning any output.
    for package in PACKAGES {
        let stage = Path::new("debian").join(package.name);
        if !stage
            .symlink_metadata()
            .map_or(false, |metadata| metadata.is_dir())
        {
            return Err(format!(
                "Invalid package staging directory: {}",
                package.name
            ));
        }
        for exception in package.exceptions {
            if exception
                .architecture
                .map_or(true, |target| target == architecture)
                && !check_file(&stage, Path::new(exception.path))
            {
                return Err(exception.message.into());
            }
        }
    }
    if native == architecture {
        return Ok(());
    }
    let mut prefixes = vec![
        format!("usr/lib/{multiarch}"),
        format!("lib/{multiarch}"),
        format!("usr/include/{multiarch}"),
        format!("usr/include/finclude/{multiarch}"),
        format!("usr/share/gdb/auto-load/usr/lib/{multiarch}"),
    ];
    if let Some(target) = rust_target {
        prefixes.push(format!("usr/lib/rustlib/{target}/lib"));
    }
    let gcc = format!("usr/lib/gcc/{gnu_type}");
    for package in PACKAGES {
        let name = package.name;
        let stage = Path::new("debian").join(name);
        println!("{}", package.message);
        prune(&stage, &stage, &|relative| {
            prefixes.iter().any(|prefix| {
                relative
                    .strip_prefix(prefix)
                    .map_or(false, |rest| rest.components().count() > 0)
            }) || relative
                .strip_prefix(&gcc)
                .map_or(false, |rest| rest.components().count() >= 2)
                || package.exceptions.iter().any(|exception| {
                    exception
                        .architecture
                        .map_or(true, |target| target == architecture)
                        && Path::new(exception.path) == relative
                })
        })?;
        let conffiles = Path::new("debian").join(format!("{name}.conffiles"));
        if conffiles.is_file() {
            if conffiles
                .symlink_metadata()
                .map_err(|error| error.to_string())?
                .file_type()
                .is_symlink()
            {
                return Err(format!("Invalid conffiles: {name}"));
            }
            let original = fs::read_to_string(&conffiles).map_err(|error| error.to_string())?;
            let mut retained = String::new();
            for line in original.lines() {
                if stage
                    .join(line.trim_start_matches('/'))
                    .symlink_metadata()
                    .is_ok()
                {
                    retained.push_str(line);
                    retained.push('\n');
                }
            }
            fs::write(conffiles, retained).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn main() {
    if let Err(error) = filter() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
