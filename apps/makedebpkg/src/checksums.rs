// SPDX-License-Identifier: GPL-3.0-or-later

//! Source checksum computation and verification.

use crate::sources::{git_command, is_commit, run_git};
use rust_i18n::t;
use std::path::Path;

/// Hash committed Git contents, modes and paths before recipe patches.
/// The format includes every tracked entry, ignoring export-ignore/subst.
pub fn git_source_sha256(repository: &Path, revision: &str) -> Result<String, String> {
    git_source_digest::<sha2::Sha256>(repository, revision)
}

pub(crate) fn git_source_sha512(repository: &Path, revision: &str) -> Result<String, String> {
    git_source_digest::<sha2::Sha512>(repository, revision)
}

fn git_source_digest<D: sha2::Digest>(repository: &Path, revision: &str) -> Result<String, String>
where
    sha2::digest::Output<D>: std::fmt::LowerHex,
{
    use std::io::{BufRead, Read, Write};
    use std::process::Stdio;
    let resolved = run_git(
        Some(repository),
        &[
            "rev-parse".into(),
            "--verify".into(),
            "--end-of-options".into(),
            format!("{revision}^{{commit}}").into(),
        ],
    )?;
    let commit = String::from_utf8_lossy(&resolved).trim().to_string();
    if !is_commit(&commit) {
        return Err(t!("git.commit").into_owned());
    }
    let entries = run_git(
        Some(repository),
        &[
            "ls-tree".into(),
            "-rz".into(),
            "--full-tree".into(),
            commit.into(),
        ],
    )?;
    let child = git_command(Some(repository))
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| t!("git.start", error = error).into_owned())?;
    let mut child = GitBatch(child);
    let mut input = child.0.stdin.take().expect("piped stdin");
    let mut output = std::io::BufReader::new(child.0.stdout.take().expect("piped stdout"));
    let mut digest = D::new();
    digest.update(b"makedebpkg-rs git source sha256 v1\0");
    for entry in entries
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
    {
        let tab = entry
            .iter()
            .position(|byte| *byte == b'\t')
            .ok_or_else(|| t!("source.hash_stream").into_owned())?;
        let header = std::str::from_utf8(&entry[..tab]).map_err(|error| error.to_string())?;
        let parts: Vec<_> = header.split(' ').collect();
        if parts.len() != 3 {
            return Err(t!("source.hash_stream").into_owned());
        }
        let path = &entry[tab + 1..];
        digest.update(parts[0].as_bytes());
        digest.update([0]);
        digest.update((path.len() as u64).to_be_bytes());
        digest.update(path);
        if parts[1] == "commit" {
            digest.update((parts[2].len() as u64).to_be_bytes());
            digest.update(parts[2].as_bytes());
            continue;
        }
        if parts[1] != "blob" {
            return Err(t!("source.hash_stream").into_owned());
        }
        writeln!(input, "{}", parts[2]).map_err(|error| error.to_string())?;
        input.flush().map_err(|error| error.to_string())?;
        let mut response = String::new();
        output
            .read_line(&mut response)
            .map_err(|error| error.to_string())?;
        let response: Vec<_> = response.split_whitespace().collect();
        if response.len() != 3 || response[0] != parts[2] || response[1] != "blob" {
            return Err(t!("source.hash_stream").into_owned());
        }
        let mut remaining = response[2]
            .parse::<u64>()
            .map_err(|_| t!("source.hash_stream").into_owned())?;
        digest.update(remaining.to_be_bytes());
        let mut buffer = [0u8; 65536];
        while remaining != 0 {
            let count = usize::try_from(remaining.min(buffer.len() as u64)).expect("bounded read");
            output
                .read_exact(&mut buffer[..count])
                .map_err(|error| error.to_string())?;
            digest.update(&buffer[..count]);
            remaining -= count as u64;
        }
        let mut newline = [0u8];
        output
            .read_exact(&mut newline)
            .map_err(|error| error.to_string())?;
        if newline[0] != b'\n' {
            return Err(t!("source.hash_stream").into_owned());
        }
    }
    drop(input);
    if !child.0.wait().map_err(|error| error.to_string())?.success() {
        return Err(t!("source.hash_stream").into_owned());
    }
    Ok(format!("{:x}", digest.finalize()))
}

struct GitBatch(std::process::Child);
impl Drop for GitBatch {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn verify_file_sha256(path: &Path, expected: &str) -> Result<(), String> {
    verify_file_digest::<sha2::Sha256>(path, expected, "source.sha_mismatch")
}

#[cfg(feature = "pacstall")]
pub(crate) fn verify_file_sha512(path: &Path, expected: &str) -> Result<(), String> {
    verify_file_digest::<sha2::Sha512>(path, expected, "source.sha512_mismatch")
}

fn verify_file_digest<D: sha2::Digest>(
    path: &Path,
    expected: &str,
    message: &str,
) -> Result<(), String>
where
    sha2::digest::Output<D>: std::fmt::LowerHex,
{
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    if !file
        .metadata()
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Err(t!("source.hash_stream").into_owned());
    }
    let mut digest = D::new();
    let mut buffer = [0u8; 65536];
    loop {
        let count = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    let actual = format!("{:x}", digest.finalize());
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(t!(message, expected = expected, actual = actual).into_owned());
    }
    Ok(())
}
