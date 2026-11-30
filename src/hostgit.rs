//! R102 D1: every host-side git call on a candidate's workspace.
//!
//! A workspace's `.git` is writable by the candidate, so its config is
//! untrusted: `core.hooksPath`, `core.fsmonitor`, `commit.gpgSign`, a
//! filter driver named by `.gitattributes` or `.git/info/attributes` and
//! an attributes file named by `core.attributesFile` would run host
//! programs. The workspace is a plain directory and git runs on the host
//! (the sandbox needs no git), so the hardening lives here, once, and
//! every product git call goes through it.
//!
//! What this does:
//! - hooks are disabled with `core.hooksPath=/dev/null`;
//! - `core.fsmonitor` and signing are off;
//! - `--attr-source=<empty tree>` makes git ignore the worktree's
//!   `.gitattributes` entirely (the pattern matching itself is not ours to
//!   trust), and `core.attributesFile=/dev/null` removes the global file;
//! - `.git/info/attributes` is per-repository, not per-worktree, so
//!   `--attr-source` still reads it; every `filter=<name>` named there is
//!   neutralized with an empty `process` and `cat` clean/smudge drivers;
//! - system and global config (which can set every key above) are off.
//!
//! Command-specific flags still matter: a diff that may run an external
//! driver needs `--no-ext-diff`/`--no-textconv` at the call site (see
//! `campaign::git_head_patch` and the pipeline's diffs).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The empty tree for a SHA-1 repository (`git mktree </dev/null`).
const EMPTY_TREE_SHA1: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
/// The empty tree for a SHA-256 repository.
const EMPTY_TREE_SHA256: &str = "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321";

/// A `git` command in `dir` with the workspace's config neutralized.
pub fn command_in(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir);
    // System and global config can name hooks, fsmonitors, filters and
    // attribute files; neither may reach a workspace command.
    cmd.env("GIT_CONFIG_NOSYSTEM", "1");
    cmd.env("GIT_CONFIG_GLOBAL", "/dev/null");
    cmd.env("GIT_ATTR_NOSYSTEM", "1");
    // `--attr-source` is a global option and must precede the subcommand.
    cmd.args(["--attr-source", empty_tree(dir)]);
    for (key, value) in [
        ("core.hooksPath", "/dev/null"),
        ("core.fsmonitor", "false"),
        ("core.attributesFile", "/dev/null"),
        ("commit.gpgSign", "false"),
        ("core.pager", "cat"),
        // A fresh repo is SHA-1; the empty-tree constant above matches.
        ("init.defaultObjectFormat", "sha1"),
    ] {
        cmd.args(["-c", &format!("{key}={value}")]);
    }
    for name in attribute_filters(dir) {
        // An empty process disables the driver; clean/smudge are the
        // harmless fallback for the filter protocol.
        cmd.args(["-c", &format!("filter.{name}.process=")]);
        cmd.args(["-c", &format!("filter.{name}.clean=cat")]);
        cmd.args(["-c", &format!("filter.{name}.smudge=cat")]);
    }
    cmd
}

/// Run git in `dir` and return its stdout, with the same error shape the
/// pipeline's `git_in` used.
pub fn run_in(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = command_in(dir)
        .args(args)
        .output()
        .map_err(|e| format!("git {args:?}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Run git in `dir` and return the raw output (status included).
pub fn output_in(dir: &Path, args: &[&str]) -> std::io::Result<Output> {
    command_in(dir).args(args).output()
}

/// The repository directory behind `dir/.git`, following a worktree's
/// `gitdir:` file.
fn git_dir(dir: &Path) -> Option<PathBuf> {
    let dot = dir.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    let text = std::fs::read_to_string(&dot).ok()?;
    let target = text.lines().next()?.strip_prefix("gitdir:")?.trim();
    let path = Path::new(target);
    Some(if path.is_absolute() {
        path.to_path_buf()
    } else {
        dir.join(path)
    })
}

/// The object format decides the empty tree's hash. A candidate may have
/// initialized its own SHA-256 repository; the default is SHA-1.
fn empty_tree(dir: &Path) -> &'static str {
    if let Some(gd) = git_dir(dir) {
        if let Ok(config) = std::fs::read_to_string(gd.join("config")) {
            let mut extensions = false;
            for line in config.lines() {
                let line = line.trim();
                if line.starts_with('[') {
                    extensions = line
                        .trim_start_matches('[')
                        .split(']')
                        .next()
                        .map(|s| s.trim().eq_ignore_ascii_case("extensions"))
                        .unwrap_or(false);
                    continue;
                }
                if !extensions {
                    continue;
                }
                if let Some((key, value)) = line.split_once('=') {
                    if key.trim().eq_ignore_ascii_case("objectformat")
                        && value.trim().eq_ignore_ascii_case("sha256")
                    {
                        return EMPTY_TREE_SHA256;
                    }
                }
            }
        }
    }
    EMPTY_TREE_SHA1
}

/// Filter driver names activated by `.git/info/attributes`. Patterns are
/// not evaluated: every named driver is neutralized, matching or not.
fn attribute_filters(dir: &Path) -> Vec<String> {
    let Some(gd) = git_dir(dir) else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(gd.join("info/attributes")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        for field in line.split_whitespace().skip(1) {
            if let Some(name) = field.strip_prefix("filter=") {
                if !name.is_empty() && !names.iter().any(|n| n == name) {
                    names.push(name.to_string());
                }
            }
        }
    }
    names
}

#[cfg(test)]
mod tests;
