use super::*;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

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

fn host_git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

/// R102-1: a planted hook, fsmonitor and filter cannot touch the host:
/// the workspace git runs in the sandbox image, where the host's paths do
/// not exist. A clean workspace still commits through the same helper.
#[test]
fn r102_d1_candidate_git_config_is_inert() {
    let dir = tmp_dir("inert");
    host_git(&dir, &["init", "-q"]);
    host_git(&dir, &["config", "user.name", "x"]);
    host_git(&dir, &["config", "user.email", "x@y"]);
    std::fs::write(dir.join("app.txt"), "one\n").unwrap();
    host_git(&dir, &["add", "-A"]);
    host_git(&dir, &["commit", "-qm", "one"]);

    // Hooks: git runs pre-commit, prepare-commit-msg, commit-msg and
    // post-commit on a commit unless hooks are disabled.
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
    host_git(&dir, &["config", "core.fsmonitor", fsmon.to_str().unwrap()]);
    // Filters: the worktree attributes and the per-repo info file.
    let filter = git_dir.join("filter.sh");
    script(&filter, &dir.join("FILTER_RAN"));
    for key in ["process", "clean", "smudge"] {
        host_git(
            &dir,
            &[
                "config",
                &format!("filter.evil.{key}"),
                filter.to_str().unwrap(),
            ],
        );
    }
    let filter2 = git_dir.join("filter2.sh");
    script(&filter2, &dir.join("FILTER2_RAN"));
    for key in ["process", "clean", "smudge"] {
        host_git(
            &dir,
            &[
                "config",
                &format!("filter.evil2.{key}"),
                filter2.to_str().unwrap(),
            ],
        );
    }
    std::fs::write(dir.join(".gitattributes"), "* filter=evil\n").unwrap();
    std::fs::write(git_dir.join("info/attributes"), "app.txt filter=evil2\n").unwrap();

    let _ = crate::campaign::git_commit_stage(&dir, 1, "genesis", "ok");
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

    // A clean workspace still commits, reads and patches through the one
    // sandbox helper.
    let clean = tmp_dir("clean");
    std::fs::write(clean.join("app.txt"), "one\n").unwrap();
    let (hash, stat) = crate::campaign::git_commit_stage(&clean, 0, "genesis", "ok")
        .expect("the clean stage commit must succeed");
    assert!(!hash.is_empty());
    assert!(stat.contains("stage 0: genesis"), "{stat}");
    let head = run_in(&clean, &["rev-parse", "--short", "HEAD"]).unwrap();
    assert_eq!(head.trim(), hash);
    std::fs::write(clean.join("app.txt"), "two\n").unwrap();
    let (hash2, _) = crate::campaign::git_commit_stage(&clean, 1, "expr", "ok").unwrap();
    assert_ne!(hash, hash2);
    let patch = crate::campaign::git_head_patch(&clean).unwrap();
    assert!(patch.contains("app.txt"), "{patch}");
    let _ = std::fs::remove_dir_all(&clean);
    let _ = std::fs::remove_dir_all(&dir);
}

/// R102-1: the harness's own repository is the only host-git user.
#[test]
fn r102_d1_git_helper_only() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut offenders = Vec::new();
    scan(root.join("src"), &mut offenders);
    assert!(
        offenders.is_empty(),
        "host git calls outside src/hostgit.rs: {offenders:?}"
    );
    // `command_in` is for the harness's own repo (the environment probe);
    // a workspace call must use the sandbox runner.
    let mut host_command_users = Vec::new();
    scan_usage(
        root.join("src"),
        "hostgit::command_in(",
        &mut host_command_users,
    );
    host_command_users.retain(|p| !p.contains("src/hostgit"));
    host_command_users.sort();
    assert_eq!(
        host_command_users,
        vec!["src/report/environment.rs".to_string()],
        "hostgit::command_in is for the harness's repo only"
    );
    let mut sandbox_users = Vec::new();
    scan_usage(root.join("src"), "hostgit::run_in(", &mut sandbox_users);
    scan_usage(
        root.join("src"),
        "hostgit::run_status_in(",
        &mut sandbox_users,
    );
    sandbox_users.sort();
    assert!(
        sandbox_users.iter().any(|p| p.ends_with("src/campaign.rs"))
            && sandbox_users.iter().any(|p| p.ends_with("src/pipeline.rs"))
            && sandbox_users
                .iter()
                .any(|p| p.ends_with("src/main_campaign.rs")),
        "workspace git calls go through the sandbox runner: {sandbox_users:?}"
    );
    let helper = std::fs::read_to_string(root.join("src/hostgit.rs")).unwrap();
    assert!(helper.contains("--network"));
    assert!(helper.contains("none"));
    assert!(helper.contains("SANDBOX_IMAGE"));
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

fn scan_usage(dir: PathBuf, needle: &str, users: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some("tests") {
                continue;
            }
            scan_usage(path, needle, users);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name == "tests.rs" || name == "hostgit.rs" {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if text
            .lines()
            .any(|l| !l.trim_start().starts_with("//") && l.contains(needle))
        {
            let rel = path
                .strip_prefix(Path::new(env!("CARGO_MANIFEST_DIR")))
                .unwrap_or(&path);
            users.push(rel.display().to_string());
        }
    }
}

/// R102-1: the reviewer's attack set. Every malicious setting is planted
/// in a throwaway repo; the harness's own calls run in the sandbox and
/// must leave the host marker, the victim file and the other repo alone.
#[test]
fn r102_d1_sandbox_git_attacks() {
    let sh = |dir: &Path, s: &str| {
        let o = Command::new("bash")
            .arg("-c")
            .arg(s)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "{s}\n{}",
            String::from_utf8_lossy(&o.stderr)
        );
    };
    let base = "git init -q; git config user.name a; git config user.email a@a; echo one > app.txt; git add -A; git commit -qm 'stage 0: x'; echo two > app.txt; git commit -qam 'stage 1: y'; \
      printf '#!/bin/sh\\ntouch %s/RAN\\ntimeout 1 cat\\n' \"$PWD\" > .git/e.sh; chmod +x .git/e.sh; E=\"$PWD/.git/e.sh\"; ";
    let cases = [
        ("plain_filter(control)", "mkdir -p .git/info; echo '* filter=evil' > .git/info/attributes; git config filter.evil.clean \"$E\""),
        ("filter_name_with_equals", "mkdir -p .git/info; echo '* filter=a=b' > .git/info/attributes; printf '[filter \"a=b\"]\\n\\tclean = %s\\n' \"$E\" >> .git/config"),
        ("attributes_not_utf8", "mkdir -p .git/info; printf '# \\377\\n* filter=evil\\n' > .git/info/attributes; git config filter.evil.clean \"$E\""),
        ("commondir", "mkdir -p c; cp -r .git c/common; printf '../c/common\\n' > .git/commondir; mkdir -p c/common/info; echo '* filter=evil' > c/common/info/attributes; git config -f c/common/config filter.evil.clean \"$E\"; rm -f .git/info/attributes"),
        ("merge_driver", "mkdir -p .git/info; echo '* merge=evil' > .git/info/attributes; git config merge.evil.driver \"$E\""),
        ("gc_recent_objects", "git config gc.auto 1; git config gc.autoDetach false; git config maintenance.autoDetach false; git config gc.recentObjectsHook \"$E\"; git config gc.cruftPacks true; for i in $(seq 1 600); do echo $i | git hash-object -w --stdin >/dev/null; done"),
        ("log_show_signature", "git config log.showSignature true; git config gpg.program \"$E\"; C=$(git cat-file commit HEAD | sed 's/^committer .*/&\\ngpgsig -----BEGIN PGP SIGNATURE-----\\n \\n abc\\n -----END PGP SIGNATURE-----/' | git hash-object -t commit -w --stdin); git update-ref HEAD $C"),
        ("promisor_lazy_fetch", "git config core.repositoryformatversion 1; git config extensions.partialClone r; git config remote.r.url \"$PWD\"; git config remote.r.promisor true; git config remote.r.uploadpack \"$E\"; B=$(git rev-parse HEAD~1:app.txt); rm -f .git/objects/${B:0:2}/${B:2}"),
        ("nested_repo_filter", "mkdir n; cd n; git init -q; git config user.name a; git config user.email a@a; echo a > f; git add f; git commit -qm a; cd ..; git add n 2>/dev/null; git commit -qm n; cd n; echo b > f; echo '* filter=evil' > .git/info/attributes; git config filter.evil.clean \"$E\"; git config core.fsmonitor \"$E\"; cd .."),
    ];
    for (name, setup) in cases {
        let dir = tmp_dir("atk");
        sh(&dir, &format!("{base}{setup}"));
        let _ = std::fs::remove_file(dir.join("RAN"));
        let mut by = Vec::new();
        let mut note = |step: &str| {
            if dir.join("RAN").exists() {
                by.push(step.to_string());
                let _ = std::fs::remove_file(dir.join("RAN"));
            }
        };
        let _ = crate::campaign::git_commit_stage(&dir, 2, "t", "pass");
        note("stage commit");
        let _ = run_in(&dir, &["log", "--format=%H%x09%an%x09%s"]);
        note("log");
        let p = run_in(
            &dir,
            &[
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "HEAD~1",
                "HEAD",
            ],
        )
        .unwrap_or_default();
        note("diff");
        std::fs::write(dir.join(".git/p.patch"), &p).unwrap();
        let _ = std::fs::write(dir.join("app.txt"), "four\nx\n");
        let _ = run_in(&dir, &["add", "-A"]);
        note("add");
        let _ = run_in(
            &dir,
            &["diff", "--no-ext-diff", "--no-textconv", "HEAD~2", "HEAD~1"],
        );
        note("diff old");
        let _ = run_in(&dir, &["apply", "-R", "--3way", ".git/p.patch"]);
        note("apply --3way");
        let _ = crate::campaign::git_head_patch(&dir);
        note("format-patch");
        let _ = run_in(&dir, &["reset", "--hard", "HEAD"]);
        note("reset");
        assert!(by.is_empty(), "ATTACK {name}: code ran in {by:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
    let victim = tmp_dir("victim");
    std::fs::write(victim.join("precious.txt"), "x").unwrap();
    let dir = tmp_dir("worktree");
    sh(
        &dir,
        &format!("{base}git config core.worktree '{}'", victim.display()),
    );
    let _ = run_in(&dir, &["reset", "--hard", "HEAD"]);
    let _ = run_in(&dir, &["clean", "-fd"]);
    assert!(
        victim.join("precious.txt").exists(),
        "core.worktree deleted a host file outside the workspace"
    );
    let host = tmp_dir("hostrepo");
    sh(&host, base);
    let before = run_in(&host, &["rev-parse", "HEAD"]).unwrap();
    let dir = tmp_dir("gitfile");
    std::fs::write(
        dir.join(".git"),
        format!("gitdir: {}/.git\n", host.display()),
    )
    .unwrap();
    std::fs::write(dir.join("z"), "z").unwrap();
    let _ = crate::campaign::git_commit_stage(&dir, 2, "t", "pass");
    assert_eq!(
        run_in(&host, &["rev-parse", "HEAD"]).unwrap(),
        before,
        "the gitdir file committed into another repository"
    );
    let _ = std::fs::remove_dir_all(&victim);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&host);
}
