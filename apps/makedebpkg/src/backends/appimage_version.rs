// SPDX-License-Identifier: GPL-3.0-or-later
//! Read a type 2 AppImage's desktop metadata without executing its runtime.

use rust_i18n::t;
use std::{
    fs::File,
    io::{Read, Seek},
    path::Path,
};

fn invalid() -> String {
    t!("artifact.appimage_version").into_owned()
}

// The AppImage runtime ends at the end of the ELF section header table.
fn offset(header: &[u8; 64]) -> Option<u64> {
    if &header[..4] != b"\x7fELF" || &header[8..11] != b"AI\x02" {
        return None;
    }
    let number = |bytes: &[u8]| match header[5] {
        1 => Some(
            bytes
                .iter()
                .rev()
                .fold(0u64, |n, b| (n << 8) | u64::from(*b)),
        ),
        2 => Some(bytes.iter().fold(0u64, |n, b| (n << 8) | u64::from(*b))),
        _ => None,
    };
    let (start, size) = match header[4] {
        1 => (number(&header[32..36])?, 46),
        2 => (number(&header[40..48])?, 58),
        _ => return None,
    };
    let length = number(&header[size..size + 2])? * number(&header[size + 2..size + 4])?;
    if length == 0 {
        return None;
    }
    start.checked_add(length)
}

fn desktop_version(text: &str) -> Result<String, String> {
    let mut entry = false;
    let mut version = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            entry = line == "[Desktop Entry]";
        }
        if !entry {
            continue;
        }
        if let Some(value) = line.strip_prefix("X-AppImage-Version=") {
            if version.is_some() || !crate::dependencies::valid_version(value) {
                return Err(invalid());
            }
            version = Some(value.to_owned());
        }
    }
    version.ok_or_else(invalid)
}

pub(crate) fn resolve(
    root: &Path,
    uid: &str,
    directory: &str,
    artifact: &Path,
) -> Result<String, String> {
    let mut header = [0; 64];
    File::open(artifact)
        .and_then(|mut f| f.read_exact(&mut header))
        .map_err(|e| e.to_string())?;
    let pos = offset(&header).ok_or_else(|| t!("artifact.appimage_header").into_owned())?;
    // The acquired copy can inherit mode 0600 from the download cache.
    crate::engine::checked(
        crate::engine::target(root, "/usr/bin/chown")
            .args([uid, &format!("{directory}/artifact.input")]),
    )?;
    // Bound untrusted decompressed metadata and keep it outside the build tree.
    let mut output = tempfile::tempfile().map_err(|e| e.to_string())?;
    let fd = output.try_clone().map_err(|e| e.to_string())?;
    crate::engine::checked(
        crate::engine::unprivileged(root, uid, directory, directory, "prlimit")
            .args([
                "--fsize=1048576",
                "--",
                "unsquashfs",
                "-cat",
                "-offset",
                &pos.to_string(),
                "artifact.input",
                "*.desktop",
            ])
            .stdout(fd),
    )
    .map_err(|_| invalid())?;
    let mut text = String::new();
    output
        .rewind()
        .and_then(|_| output.read_to_string(&mut text))
        .map_err(|e| e.to_string())?;
    desktop_version(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_unique_desktop_application_version_is_used() {
        let desktop = "[Desktop Entry]\nVersion=1.0\nX-AppImage-Version=2.3.4\n";
        assert_eq!(desktop_version(desktop).unwrap(), "2.3.4");
        for bad in [
            desktop.repeat(2),
            desktop.replace("2.3.4", "unknown"),
            desktop.replace("Desktop Entry", "Desktop Action"),
            "[Desktop Entry]\nVersion=1.0".into(),
        ] {
            assert!(desktop_version(&bad).is_err());
        }
    }
    #[test]
    fn payload_follows_elf_sections() {
        let mut h = [0; 64];
        h[..6].copy_from_slice(b"\x7fELF\x02\x01");
        h[8..11].copy_from_slice(b"AI\x02");
        h[40] = 128;
        h[58] = 64;
        h[60] = 2;
        assert_eq!(offset(&h), Some(256));
        h[10] = 1;
        assert_eq!(offset(&h), None);
    }
}
