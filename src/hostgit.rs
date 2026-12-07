//! R102 D1: where git may run.
//!
//! Two kinds of repository exist:
//! - the harness's own repository (the checkout this binary runs from),
//!   which is trusted; `command_in` builds a plain `git` command for it
//!   with the shell's config isolated;
//! - a candidate's workspace, whose `.git` is writable by the candidate
//!   and whose config is therefore untrusted. Hooks, `core.fsmonitor`,
//!   `core.worktree`, filters, merge drivers, signing programs and
//!   promisor remotes can all run programs or touch paths outside the
//!   workspace. A host-side `git` with extra `-c` flags is not a boundary:
//!   `--attr-source` does not cover `.git/info/attributes` or a
//!   `commondir`, a filter name can contain `=`, and `core.worktree` is
//!   not a config key a flag can override.
//!
//! So every workspace git call runs in the sandbox image instead
//! (`run_in`, `run_status_in`): no network, only the workspace (and an
//! optional read-only file, the patch) mounted, the image's own user, a
//! hard time-out. The container is the boundary; a hook or filter that
//! runs there has the container's filesystem, not the host's. Its output
//! is untrusted text: the harness only writes it into the workspace or
//! compares it as data, never executes it.
//!
//! The harness's own repository keeps `command_in` (used by the
//! environment probe): no candidate controls it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

/// The empty tree for a SHA-1 repository (`git mktree </dev/null`).
const EMPTY_TREE_SHA1: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
/// The empty tree for a SHA-256 repository.
const EMPTY_TREE_SHA256: &str = "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321";
/// One workspace git call's hard cap. A malicious promisor or filter can
/// hang inside the container; past this, the container is killed.
pub const GIT_TIMEOUT_SECS: u64 = 60;
/// The run image. It has git, and the harness already requires it.
const SANDBOX_IMAGE: &str = "subdollar-sandbox";

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A `git` command for the **harness's own** repository (never a
/// candidate workspace), with the shell's own config isolated.
pub fn command_in(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir);
    // The harness repo is trusted, but an operator's global config must
    // not decide what the environment probe reads.
    cmd.env("GIT_CONFIG_NOSYSTEM", "1");
    cmd.env("GIT_CONFIG_GLOBAL", "/dev/null");
    cmd.args(["--attr-source", empty_tree(dir)]);
    for (key, value) in [
        ("core.hooksPath", "/dev/null"),
        ("core.fsmonitor", "false"),
        ("commit.gpgSign", "false"),
        ("core.pager", "cat"),
    ] {
        cmd.args(["-c", &format!("{key}={value}")]);
    }
    cmd
}

/// One workspace git call's captured result. A non-zero `status` is a
/// normal git failure (a missing object, a rejected patch); only a docker
/// or time-out failure is an `Err`.
#[derive(Debug, Clone)]
pub struct GitOutput {
    pub success: bool,
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

/// R102-12: not every non-zero exit is git's answer. Docker's own 125
/// (daemon/image), 126/127 (command cannot run) and a signal (no exit
/// code) mean the command never ran; a time-out (124/137) is undecided.
/// Only git's 1/128/129 (and 0) are answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    /// Docker could not run the command (after one retry).
    Docker(String),
    /// The command hit the time-out: undecided, not an answer.
    Timeout(String),
    /// Git itself refused the command (an answer).
    Git(String),
    /// A harness-side setup failure around the command (copy, extract).
    Io(String),
}

impl GitError {
    pub fn is_infra(&self) -> bool {
        matches!(self, Self::Docker(_) | Self::Io(_))
    }

    pub fn is_undecided(&self) -> bool {
        matches!(self, Self::Timeout(_))
    }
}

impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Docker(m) => write!(f, "docker fault: {m}"),
            Self::Timeout(m) => write!(f, "undecided (timeout): {m}"),
            Self::Git(m) => write!(f, "git: {m}"),
            Self::Io(m) => write!(f, "workspace: {m}"),
        }
    }
}

impl std::error::Error for GitError {}

/// Run git in `dir` **inside the sandbox image** and return stdout, with
/// the pipeline's historical error shape. `dir` is the only host path
/// mounted; `extra` (the patch) is mounted read-only at `/sdb-extra`.
pub fn run_in(dir: &Path, args: &[&str]) -> Result<String, GitError> {
    let out = run_status_in(dir, args, None)?;
    if !out.success {
        return Err(GitError::Git(format!(
            "git {args:?} failed: {}",
            out.stderr.trim()
        )));
    }
    Ok(out.stdout)
}

/// Run git in `dir` in the sandbox and return the raw outcome (status
/// included). `extra`, when given, is mounted read-only at `/sdb-extra`
/// and the caller's args may name it.
pub fn run_status_in(
    dir: &Path,
    args: &[&str],
    extra: Option<&Path>,
) -> Result<GitOutput, GitError> {
    run_status_in_with_docker("docker", dir, args, extra)
}

/// R102-12: the same call with an explicit docker binary, so a test can
/// fake docker's own exit without changing the process PATH.
pub fn run_status_in_with_docker(
    docker: &str,
    dir: &Path,
    args: &[&str],
    extra: Option<&Path>,
) -> Result<GitOutput, GitError> {
    let canonical = if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        dir.canonicalize().unwrap_or_else(|_| {
            std::env::current_dir()
                .map(|c| c.join(dir))
                .unwrap_or_else(|_| dir.to_path_buf())
        })
    };
    let extra =
        match extra {
            Some(extra) if extra.is_absolute() => Some(extra.to_path_buf()),
            Some(extra) => Some(extra.canonicalize().map_err(|e| {
                GitError::Docker(format!("cannot resolve {}: {e}", extra.display()))
            })?),
            None => None,
        };
    let name = format!(
        "subdollar-git-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let mut last = String::new();
    for attempt in 0..2 {
        let _ = Command::new(docker).args(["rm", "-f", &name]).output();
        let mount = format!("{}:/workspace", canonical.display());
        let cap = (GIT_TIMEOUT_SECS + 10).to_string();
        let mut cmd = Command::new("timeout");
        cmd.args([
            "-k",
            "5",
            &cap,
            docker,
            "run",
            "--rm",
            "--name",
            &name,
            "--network",
            "none",
            "--memory=2g",
            "--cpus=2.0",
            "--pids-limit=256",
            "--cap-drop",
            "ALL",
            "--security-opt",
            "no-new-privileges",
            "-v",
            &mount,
            "-w",
            "/workspace",
        ]);
        if let Some(extra) = &extra {
            cmd.args(["-v", &format!("{}:/sdb-extra:ro", extra.display())]);
        }
        // R102-11: the candidate's hooks, fsmonitor and signing programs
        // must not decide the harness's own stage commit, even inside the
        // container. (They may still run filters/merge drivers there; they
        // have the container's filesystem, not the host's.)
        cmd.args([
            SANDBOX_IMAGE,
            "git",
            "-C",
            "/workspace",
            "-c",
            "safe.directory=/workspace",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "commit.gpgSign=false",
        ]);
        cmd.args(args);
        let output = cmd
            .output()
            .map_err(|e| GitError::Docker(format!("cannot run docker: {e}")))?;
        let _ = Command::new(docker).args(["rm", "-f", &name]).output();
        let status = output.status.code();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        // 125/126/127 and a signal mean docker/the image failed, not git.
        if status.is_none() || matches!(status, Some(125..=127)) {
            last = stderr;
            if attempt == 0 {
                continue;
            }
            return Err(GitError::Docker(last));
        }
        // 124 (timeout) and 137 (container killed) are undecided.
        if matches!(status, Some(124 | 137)) {
            return Err(GitError::Timeout(format!(
                "git {args:?} did not finish in {GIT_TIMEOUT_SECS}s"
            )));
        }
        let code = status.unwrap_or(-1);
        return Ok(GitOutput {
            success: output.status.success(),
            status: code,
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr,
            timed_out: false,
        });
    }
    Err(GitError::Docker(last))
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

/// The object format decides the empty tree's hash for the harness's own
/// repository (a fresh repo is SHA-1).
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

#[cfg(test)]
mod tests;
