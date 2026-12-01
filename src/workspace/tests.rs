use super::*;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

const NAMES: [&str; 4] = [".gitignore", "FEEDBACK_REPORT.md", "SPEC.md", "AGENTS.md"];

fn tmp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sdb_workspace_{tag}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// R102-10: a link the candidate left at a harness-owned name is replaced,
/// never written through; a linked parent is refused; a linked file reads
/// as absent.
#[test]
fn r102_d10_workspace_writes_do_not_follow_links() {
    for name in NAMES {
        let dir = tmp_dir("link");
        let victim = tmp_dir("victim").join("precious.txt");
        std::fs::write(&victim, "safe\n").unwrap();
        symlink(&victim, dir.join(name)).unwrap();
        write_owned(&dir, name, "planted\n", Some(0o644)).unwrap();
        assert_eq!(
            std::fs::read_to_string(&victim).unwrap(),
            "safe\n",
            "{name}: the host file was overwritten through a link"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join(name)).unwrap(),
            "planted\n"
        );
        assert!(
            !std::fs::symlink_metadata(dir.join(name))
                .unwrap()
                .file_type()
                .is_symlink(),
            "{name}: the link survived the write"
        );
        // Reading a linked name never returns the host file's text.
        std::fs::remove_file(dir.join(name)).unwrap();
        symlink(&victim, dir.join(name)).unwrap();
        assert!(
            read_owned(&dir, name).is_none(),
            "{name}: a link was read as a harness file"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(victim.parent().unwrap());
    }
    // The workspace root itself as a link: refuse, leave the victim alone.
    let victim_dir = tmp_dir("parent-victim");
    let link = tmp_dir("parent-link").join("ws");
    symlink(&victim_dir, &link).unwrap();
    assert!(write_owned(&link, "AGENTS.md", "x\n", None).is_err());
    assert!(!victim_dir.join("AGENTS.md").exists());
    assert!(!link.join("AGENTS.md").exists());
    let _ = std::fs::remove_dir_all(&victim_dir);
    let _ = std::fs::remove_dir_all(link.parent().unwrap());
}

/// R102-14: the code blocks of a session without `start.sh` are written
/// with the model's paths and text. No link is followed, as a file or as a
/// directory, and `.git` is refused; an ordinary nested file still works.
#[test]
fn r102_d14_session_extraction_stays_inside() {
    let base = tmp_dir("extract");
    let (wd, host) = (base.join("wd"), base.join("host"));
    std::fs::create_dir_all(wd.join("real")).unwrap();
    std::fs::create_dir_all(&host).unwrap();
    std::fs::write(host.join("old.sh"), "safe\n").unwrap();
    symlink(&host, wd.join("d")).unwrap();
    symlink(&host, wd.join("real/deep")).unwrap();
    symlink(host.join("new.sh"), wd.join("dangling.sh")).unwrap();
    symlink(host.join("old.sh"), wd.join("link.sh")).unwrap();
    let blocks: String = [
        "d/a.sh",
        "d/sub/b.sh",
        "real/deep/c.sh",
        "dangling.sh",
        "link.sh",
        ".git/config.sh",
        "src/ok.sh",
    ]
    .iter()
    .map(|p| format!("```bash\n# {p}\necho planted\n```\n\n"))
    .collect();
    let line = serde_json::json!({"message": {"role": "assistant",
        "content": [{"type": "text", "text": blocks}]}});
    let session = base.join("s.jsonl");
    std::fs::write(&session, format!("{line}\n")).unwrap();
    crate::sandbox::omp::OmpRunner::fallback_extract_files_from_session(&session, &wd);
    let names: Vec<_> = std::fs::read_dir(&host)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["old.sh"], "the harness wrote through a link");
    assert_eq!(
        std::fs::read_to_string(host.join("old.sh")).unwrap(),
        "safe\n"
    );
    assert!(!wd.join(".git").exists(), "the harness wrote into .git");
    assert!(std::fs::read_to_string(wd.join("src/ok.sh"))
        .unwrap()
        .contains("planted"));
    for bad in ["../x", "/tmp/x", "a/../../x", "", ".", ".GIT/x", "a/.git/x"] {
        assert!(write_inside(&wd, bad, "x").is_err(), "{bad:?}");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// R102-14: a FIFO at a harness-owned name or a chosen path is refused; it
/// must not block the harness. A longer old file is truncated.
#[test]
fn r102_d14_fifo_does_not_block() {
    let dir = tmp_dir("fifo");
    let ok = std::process::Command::new("mkfifo")
        .args([dir.join("SPEC.md"), dir.join("x.sh")])
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let (tx, rx) = std::sync::mpsc::channel();
    let d = dir.clone();
    std::thread::spawn(move || {
        let _ = tx.send((
            write_owned(&d, "SPEC.md", "x", None).is_err(),
            write_inside(&d, "x.sh", "x").is_err(),
        ));
    });
    assert_eq!(
        rx.recv_timeout(std::time::Duration::from_secs(5)),
        Ok((true, true)),
        "a FIFO blocked the harness or was written"
    );
    write_owned(&dir, "AGENTS.md", "a longer text\n", None).unwrap();
    write_owned(&dir, "AGENTS.md", "b\n", None).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("AGENTS.md")).unwrap(),
        "b\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// R102-10: every harness write of these names goes through the helper.
#[test]
fn r102_d10_workspace_writes_use_the_helper() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut users = Vec::new();
    scan_users(root.join("src"), "workspace::write_owned(", &mut users);
    for f in [
        "src/campaign.rs",
        "src/pipeline.rs",
        "src/sandbox/omp.rs",
        "src/sandbox/opencode.rs",
    ] {
        assert!(
            users.iter().any(|u| u == f),
            "{f} does not use the helper: {users:?}"
        );
    }
    let mut direct = Vec::new();
    scan_direct(root.join("src"), &mut direct);
    assert!(
        direct.is_empty(),
        "a harness-owned workspace file is written directly: {direct:?}"
    );
}

fn scan_users(dir: PathBuf, needle: &str, users: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some("tests") {
                continue;
            }
            scan_users(path, needle, users);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str());
        if name == Some("workspace.rs") || name == Some("tests.rs") {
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

fn scan_direct(dir: PathBuf, direct: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some("tests") {
                continue;
            }
            scan_direct(path, direct);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str());
        if name == Some("workspace.rs") || name == Some("tests.rs") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            let l = line.trim_start();
            if l.starts_with("//") {
                continue;
            }
            let owned_name = NAMES.iter().any(|name| line.contains(name));
            let direct_write = line.contains("fs::write(") || line.contains("File::create(");
            let ignore_write =
                path.ends_with("src/campaign.rs") && line.contains("fs::write(&ignore");
            if (owned_name && direct_write) || ignore_write {
                direct.push(format!("{}:{}", path.display(), n + 1));
            }
        }
    }
}
