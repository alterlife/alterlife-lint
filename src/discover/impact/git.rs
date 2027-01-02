use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::file_discovery::normalize_match_path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitChangeKind {
    Added,
    Deleted,
    Modified,
    Renamed,
    Copied,
    TypeChanged,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitDiffEntry {
    pub kind: GitChangeKind,
    pub prior_mode: String,
    pub next_mode: String,
    pub prior_oid: String,
    pub next_oid: String,
    pub prior_path: Option<String>,
    pub path: String,
}

pub fn resolve_commit(root: &Path, revision: &str) -> io::Result<String> {
    let spec = format!("{revision}^{{commit}}");
    let output = run_git(root, &["rev-parse", "--verify", "--quiet", &spec])?;
    if !output.status.success() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Could not resolve git commit '{revision}'"),
        ));
    }
    let sha = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if sha.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Could not resolve git commit '{revision}'"),
        ));
    }
    Ok(sha)
}

pub fn resolve_repo_prefix(canonical_root: &Path) -> io::Result<Option<PathBuf>> {
    let output = run_git(canonical_root, &["rev-parse", "--show-toplevel"])?;
    if !output.status.success() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "Root is not inside a git repository: {}",
                canonical_root.display()
            ),
        ));
    }
    let raw_top = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let canonical_top = std::fs::canonicalize(PathBuf::from(raw_top))?;
    let relative = canonical_root.strip_prefix(&canonical_top).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "Root '{}' is outside git toplevel '{}'",
                canonical_root.display(),
                canonical_top.display()
            ),
        )
    })?;
    if relative.as_os_str().is_empty() {
        Ok(None)
    } else {
        Ok(Some(relative.to_path_buf()))
    }
}

pub fn collect_diff_entries(
    root: &Path,
    base_sha: &str,
    head_sha: Option<&str>,
    repo_prefix: Option<&Path>,
) -> io::Result<Vec<GitDiffEntry>> {
    let mut arguments = vec![
        "diff",
        "--raw",
        "-z",
        "--no-relative",
        "--no-ext-diff",
        "--no-textconv",
        base_sha,
    ];
    if let Some(target_sha) = head_sha {
        arguments.push(target_sha);
    }
    let output = run_git(root, &arguments)?;
    if !output.status.success() {
        return Err(git_command_error("git diff", &output.stderr));
    }
    parse_raw_diff(&output.stdout, repo_prefix)
}

pub fn collect_untracked_files(root: &Path, repo_prefix: Option<&Path>) -> io::Result<Vec<String>> {
    let output = run_git(root, &["status", "--porcelain", "-z", "-uall"])?;
    if !output.status.success() {
        return Err(git_command_error("git status", &output.stderr));
    }
    Ok(parse_porcelain_untracked(&output.stdout, repo_prefix))
}

pub fn read_git_blob(root: &Path, oid: &str) -> io::Result<Vec<u8>> {
    let output = run_git(root, &["cat-file", "blob", oid])?;
    if !output.status.success() {
        return Err(git_command_error("git cat-file blob", &output.stderr));
    }
    Ok(output.stdout)
}

fn run_git(root: &Path, arguments: &[&str]) -> io::Result<std::process::Output> {
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(arguments)
        .output()
        .map_err(|error| io::Error::new(error.kind(), format!("Failed to execute git: {error}")))
}

fn git_command_error(command_name: &str, stderr: &[u8]) -> io::Error {
    let detail = String::from_utf8_lossy(stderr).trim().to_string();
    io::Error::other(format!("{command_name} failed: {detail}"))
}

fn parse_raw_diff(raw: &[u8], repo_prefix: Option<&Path>) -> io::Result<Vec<GitDiffEntry>> {
    let tokens: Vec<&[u8]> = raw.split(|&byte| byte == 0).collect();
    let mut entries = Vec::new();
    let mut index = 0usize;
    while index < tokens.len() {
        let header_bytes = tokens[index];
        if header_bytes.is_empty() {
            index += 1;
            continue;
        }
        let header = parse_raw_header(header_bytes)?;
        let (consumed, maybe_entry) = build_diff_entry(header, &tokens, index + 1, repo_prefix)?;
        if let Some(entry) = maybe_entry {
            entries.push(entry);
        }
        index += 1 + consumed;
    }
    Ok(entries)
}

struct RawHeader {
    prior_mode: String,
    next_mode: String,
    prior_oid: String,
    next_oid: String,
    kind: GitChangeKind,
}

fn parse_raw_header(bytes: &[u8]) -> io::Result<RawHeader> {
    let text = String::from_utf8_lossy(bytes);
    let trimmed = text.strip_prefix(':').unwrap_or(&text);
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.len() < 5 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Unexpected git diff --raw header: '{text}'"),
        ));
    }
    Ok(RawHeader {
        prior_mode: parts[0].to_string(),
        next_mode: parts[1].to_string(),
        prior_oid: parts[2].to_string(),
        next_oid: parts[3].to_string(),
        kind: parse_change_kind(parts[4]),
    })
}

fn parse_change_kind(status: &str) -> GitChangeKind {
    match status.as_bytes().first().copied() {
        Some(b'A') => GitChangeKind::Added,
        Some(b'D') => GitChangeKind::Deleted,
        Some(b'M') => GitChangeKind::Modified,
        Some(b'R') => GitChangeKind::Renamed,
        Some(b'C') => GitChangeKind::Copied,
        Some(b'T') => GitChangeKind::TypeChanged,
        _ => GitChangeKind::Other,
    }
}

fn build_diff_entry(
    header: RawHeader,
    tokens: &[&[u8]],
    path_index: usize,
    repo_prefix: Option<&Path>,
) -> io::Result<(usize, Option<GitDiffEntry>)> {
    if matches!(header.kind, GitChangeKind::Renamed | GitChangeKind::Copied) {
        let first = require_token(tokens, path_index)?;
        let second = require_token(tokens, path_index + 1)?;
        let entry = map_paired_entry(header, first, second, repo_prefix);
        return Ok((2, entry));
    }
    let single = require_token(tokens, path_index)?;
    let entry = strip_repo_prefix(single, repo_prefix).map(|path| GitDiffEntry {
        kind: header.kind,
        prior_mode: header.prior_mode,
        next_mode: header.next_mode,
        prior_oid: header.prior_oid,
        next_oid: header.next_oid,
        prior_path: None,
        path,
    });
    Ok((1, entry))
}

fn require_token<'a>(tokens: &'a [&'a [u8]], index: usize) -> io::Result<String> {
    let bytes = tokens.get(index).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "Truncated git diff --raw -z record",
        )
    })?;
    Ok(String::from_utf8_lossy(bytes).into_owned())
}

fn map_paired_entry(
    header: RawHeader,
    raw_prior: String,
    raw_next: String,
    repo_prefix: Option<&Path>,
) -> Option<GitDiffEntry> {
    let prior = strip_repo_prefix(raw_prior, repo_prefix);
    let next = strip_repo_prefix(raw_next, repo_prefix);
    if header.kind == GitChangeKind::Copied {
        return next.map(|path| GitDiffEntry {
            kind: GitChangeKind::Copied,
            prior_mode: header.prior_mode,
            next_mode: header.next_mode,
            prior_oid: header.prior_oid,
            next_oid: header.next_oid,
            prior_path: None,
            path,
        });
    }
    match (prior, next) {
        (Some(prior_path), Some(path)) => Some(GitDiffEntry {
            kind: GitChangeKind::Renamed,
            prior_mode: header.prior_mode,
            next_mode: header.next_mode,
            prior_oid: header.prior_oid,
            next_oid: header.next_oid,
            prior_path: Some(prior_path),
            path,
        }),
        (None, Some(path)) => Some(GitDiffEntry {
            kind: GitChangeKind::Added,
            prior_mode: "000000".to_string(),
            next_mode: header.next_mode,
            prior_oid: header.prior_oid,
            next_oid: header.next_oid,
            prior_path: None,
            path,
        }),
        (Some(path), None) => Some(GitDiffEntry {
            kind: GitChangeKind::Deleted,
            prior_mode: header.prior_mode,
            next_mode: "000000".to_string(),
            prior_oid: header.prior_oid,
            next_oid: header.next_oid,
            prior_path: None,
            path,
        }),
        (None, None) => None,
    }
}

fn parse_porcelain_untracked(raw: &[u8], repo_prefix: Option<&Path>) -> Vec<String> {
    let tokens: Vec<&[u8]> = raw.split(|&byte| byte == 0).collect();
    let mut untracked = Vec::new();
    let mut index = 0usize;
    while index < tokens.len() {
        let entry = tokens[index];
        if entry.len() < 4 {
            index += 1;
            continue;
        }
        let status_pair = &entry[..2];
        if status_pair == b"??" {
            let raw_path = String::from_utf8_lossy(&entry[3..]).into_owned();
            if let Some(relative) = strip_repo_prefix(raw_path, repo_prefix) {
                untracked.push(relative);
            }
            index += 1;
            continue;
        }
        let has_extra_path = status_pair.contains(&b'R') || status_pair.contains(&b'C');
        index += if has_extra_path { 2 } else { 1 };
    }
    untracked
}

fn strip_repo_prefix(raw_path: String, repo_prefix: Option<&Path>) -> Option<String> {
    let normalized = normalize_match_path(Path::new(&raw_path));
    let Some(prefix) = repo_prefix else {
        return Some(normalized);
    };
    let relative = Path::new(&normalized).strip_prefix(prefix).ok()?;
    Some(normalize_match_path(relative))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_raw_diff_records_and_applies_repo_prefix() {
        let raw = b":100644 100644 aaa bbb M\0sub/src/a.py\0:100644 100644 ccc ddd R100\0sub/src/before.py\0sub/src/after.py\0:100644 100644 eee fff M\0other/b.py\0";
        let entries = parse_raw_diff(raw, Some(Path::new("sub"))).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].kind, GitChangeKind::Modified);
        assert_eq!(entries[0].path, "src/a.py");
        assert_eq!(entries[1].kind, GitChangeKind::Renamed);
        assert_eq!(entries[1].prior_path.as_deref(), Some("src/before.py"));
        assert_eq!(entries[1].path, "src/after.py");
    }

    #[test]
    fn parses_porcelain_untracked_skipping_rename_extra_path() {
        let raw = b"R  new.py\0old.py\0?? src/new_file.py\0 M src/mod.py\0?? docs/note.md\0";
        let untracked = parse_porcelain_untracked(raw, None);
        assert_eq!(untracked, vec!["src/new_file.py", "docs/note.md"]);
    }
}
