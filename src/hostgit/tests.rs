use super::*;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;

fn tmp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sdb_hostgit_{tag}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn script(path: &Path, marker: &Path) {
    let mut f = std::fs::File::create(path).unwrap();
    writeln!(f, "#!/bin/sh").unwrap();
    writeln!(f, "touch '{}'", marker.display()).unwrap();
    drop(f);
    let mut perms = std::fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(path, perms).unwrap();
}

/// R102 D1: the candidate's `.git` and attributes cannot run a host hook,
/// fsmonitor or filter; the stage commit still happens.
#[test]
fn r102_d1_candidate_git_config_is_inert() {
    let dir = tmp_dir("inert");
    let init = command_in(&dir)
        .args(["init", "-q"])
        .output()
        .expect("run git init");
    assert!(init.status.success(), "{:?}", init);
    std::fs::write(dir.join("app.txt"), "one\n").unwrap();

    // Hooks: git runs pre-commit, prepare-commit-msg, commit-msg and
    // post-commit on a commit unless core.hooksPath is inert.
    let git_dir = dir.join(".git");
    for hook in [
        "pre-commit",
        "prepare-commit-msg",
        "commit-msg",
        "post-commit",
    ] {
        script(
            &git_dir.join("hooks").join(hook),
            &dir.join(format!("HOOK_{hook}_RAN")),
        );
    }
    // fsmonitor: a path in the repo config would be spawned on a refresh.
    let fsmon = git_dir.join("fsmon.sh");
    script(&fsmon, &dir.join("FSMONITOR_RAN"));
    let out = command_in(&dir)
        .args(["config", "core.fsmonitor"])
        .arg(&fsmon)
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out);

    // Worktree attributes and the per-repo info file both activate a
    // filter driver.
    let filter = git_dir.join("filter.sh");
    script(&filter, &dir.join("FILTER_RAN"));
    for key in ["process", "clean", "smudge"] {
        let out = command_in(&dir)
            .args(["config", &format!("filter.evil.{key}")])
            .arg(&filter)
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?}", out);
    }
    let filter2 = git_dir.join("filter2.sh");
    script(&filter2, &dir.join("FILTER2_RAN"));
    for key in ["process", "clean", "smudge"] {
        let out = command_in(&dir)
            .args(["config", &format!("filter.evil2.{key}")])
            .arg(&filter2)
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?}", out);
    }
    std::fs::write(dir.join(".gitattributes"), "* filter=evil\n").unwrap();
    std::fs::write(git_dir.join("info/attributes"), "app.txt filter=evil2\n").unwrap();

    let (hash, _) = crate::campaign::git_commit_stage(&dir, 1, "genesis", "ok")
        .expect("the hardened stage commit must still succeed");
    assert!(!hash.is_empty());

    let ran: Vec<&str> = [
        "HOOK_pre-commit_RAN",
        "HOOK_prepare-commit-msg_RAN",
        "HOOK_commit-msg_RAN",
        "HOOK_post-commit_RAN",
        "FSMONITOR_RAN",
        "FILTER_RAN",
        "FILTER2_RAN",
    ]
    .into_iter()
    .filter(|name| dir.join(name).exists())
    .collect();
    assert!(
        ran.is_empty(),
        "candidate git config ran host programs: {ran:?}"
    );
    let head = run_in(&dir, &["rev-parse", "--short", "HEAD"]).unwrap();
    assert_eq!(head.trim(), hash);
    let _ = std::fs::remove_dir_all(&dir);
}

/// R102 D1: the one helper is the only place a product git command is
/// built. Test files and the helper itself are the exceptions.
#[test]
fn r102_d1_git_helper_only() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut offenders = Vec::new();
    scan(root.join("src"), &mut offenders);
    assert!(
        offenders.is_empty(),
        "host git calls outside src/hostgit.rs: {offenders:?}"
    );
    // The excluded file really is the hardening helper.
    let helper = std::fs::read_to_string(root.join("src/hostgit.rs")).unwrap();
    assert!(helper.contains("core.hooksPath=/dev/null"));
    assert!(helper.contains("EMPTY_TREE_SHA1"));
}

fn scan(dir: PathBuf, offenders: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some("tests") {
                continue;
            }
            scan(path, offenders);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name == "tests.rs"
            || path == Path::new(env!("CARGO_MANIFEST_DIR")).join("src/hostgit.rs")
        {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            if line.contains("Command::new(\"git\")") {
                offenders.push(format!("{}:{}", path.display(), n + 1));
            }
        }
    }
}
