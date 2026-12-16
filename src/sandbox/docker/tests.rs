/// R108 S1: every grading container is confined (all capabilities
/// dropped, no new privileges) and the candidate starts on the run's own
/// network. The built lists cover the reference and HA; the source scan
/// covers the inline candidate/build/test/git/proxy runs and the image.
#[test]
fn r108_s1_grading_containers_are_confined() {
    use super::{reference_sql_args, SandboxManager, CONFINEMENT_ARGS};
    let root = crate::config::get_repo_root();
    let read = |rel: &str| std::fs::read_to_string(root.join(rel)).expect(rel);
    let docker = read("src/sandbox/docker.rs");
    let hostgit = read("src/hostgit.rs");
    let dockerfile = read("Dockerfile.sandbox");
    let model_check = read("scripts/model-check.sh");

    let confined = |args: &[String]| {
        args.windows(2).any(|w| w == ["--cap-drop", "ALL"])
            && args
                .windows(2)
                .any(|w| w == ["--security-opt", "no-new-privileges"])
    };
    let ref_args = reference_sql_args("id", "ref", "run-net", "/tmp/ws", 5480);
    assert!(confined(&ref_args), "ref-sql args: {ref_args:?}");
    assert!(
        ref_args.windows(2).any(|w| w == ["--network", "run-net"]),
        "ref-sql args: {ref_args:?}"
    );
    let (ha, _) = SandboxManager::ha_node_args(
        "id",
        "ha1",
        "run-net",
        std::path::Path::new("/tmp/ws"),
        1,
        7001,
        None,
        None,
        &[],
        None,
    );
    assert!(confined(&ha), "HA args: {ha:?}");
    assert!(
        ha.windows(2).any(|w| w == ["--network", "run-net"]),
        "HA args: {ha:?}"
    );
    assert_eq!(
        CONFINEMENT_ARGS,
        ["--cap-drop", "ALL", "--security-opt", "no-new-privileges"]
    );

    // The inline builders: candidate, build/test, egress, and git.
    for needle in [
        "confinement_args()",
        "cmd.args(CONFINEMENT_ARGS)",
        "\"--cap-drop\"",
        "\"--security-opt\"",
        "\"no-new-privileges\"",
    ] {
        assert!(docker.contains(needle), "docker.rs has no {needle}");
    }
    assert!(
        docker.matches("confinement_args()").count() >= 3,
        "ref-sql, HA and the candidate each extend the list"
    );
    assert!(
        docker.contains("--network-alias") && docker.contains("\"candidate\""),
        "the candidate has no run-network alias"
    );
    assert!(
        docker.contains("self.ensure_network()?;"),
        "the candidate never creates the run network"
    );
    assert!(
        hostgit.contains("\"--cap-drop\"") && hostgit.contains("\"no-new-privileges\""),
        "the git container is not confined"
    );
    // The flags are docker run options, so they must precede the image;
    // after it, Docker reads them as the container's command.
    let cap_at = hostgit.find("--cap-drop").expect("git cap-drop");
    let image_at = hostgit.rfind("SANDBOX_IMAGE").expect("git image");
    assert!(
        cap_at < image_at,
        "the git confinement flags must come before SANDBOX_IMAGE"
    );
    assert!(
        !docker.contains("--network=host"),
        "host networking in docker.rs"
    );
    assert!(
        !dockerfile.contains("NOPASSWD"),
        "the runtime image still has passwordless sudo"
    );
    assert!(
        !dockerfile.lines().any(|l| l.trim() == "sudo \\"),
        "the runtime image still installs sudo"
    );
    assert!(
        !model_check.contains("--network=host"),
        "model-check still uses host networking"
    );
    assert!(
        model_check.contains("--add-host=host.docker.internal:host-gateway"),
        "model-check does not reach the proxy over the bridge gateway"
    );
}

/// Free loopback port for tests: fixed 5998x/5999x literals let
/// concurrent test processes (and this process's own parallel tests)
/// steal each other's binds. Stays above the live port map (<10000) and
/// below the legacy fixed-test range (59980).
fn free_port() -> u16 {
    loop {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        drop(l);
        if p > 20000 && p < 59980 {
            return p;
        }
    }
}

/// Dashboard plumbing: extra ports must publish 1:1 on loopback, and
/// the ENOSPC extras must stay single-purpose.
#[test]
fn test_candidate_extras_args() {
    use super::{CandidateRunExtras, SandboxManager};
    let extras = CandidateRunExtras {
        tmpfs: vec!["/data:size=8m".to_string()],
        env: vec![("SDB_DATA_DIR".to_string(), "/data".to_string())],
        ports: vec![8090],
        memory: Some("64m".to_string()),
        cpuset: None,
        binds: vec![("/tmp/host-data".to_string(), "/data".to_string())],
        launch_args: Vec::new(),
        pids_limit: None,
    };
    let args = SandboxManager::candidate_extras_args(&extras);
    assert!(args.windows(2).any(|w| w == ["--tmpfs", "/data:size=8m"]));
    assert!(args.windows(2).any(|w| w == ["-e", "SDB_DATA_DIR=/data"]));
    assert!(args.windows(2).any(|w| w == ["-p", "127.0.0.1:8090:8090"]));
    // Disk-residency/compaction stages bind a host dir for footprint reads.
    assert!(args.windows(2).any(|w| w == ["-v", "/tmp/host-data:/data"]));
    let mut pinned = extras.clone();
    pinned.cpuset = Some("0-3".to_string());
    let args = SandboxManager::candidate_extras_args(&pinned);
    assert!(args.windows(2).any(|w| w == ["--cpuset-cpus", "0-3"]));
    let none = CandidateRunExtras::default();
    assert!(SandboxManager::candidate_extras_args(&none).is_empty());
}

/// Ticket 10 launch contract: node args publish 1:1 on loopback, node 1
/// is the initial master and carries the dashboard port, nodes 2/3
/// point at ha1, and the rejoin form points wherever asked.
#[test]
fn test_ha_node_args_launch_contract() {
    use super::SandboxManager;
    let dir = std::path::Path::new("/tmp/ws");
    let (args1, launch1) = SandboxManager::ha_node_args(
        "id",
        "ha1-id",
        "net",
        dir,
        1,
        7001,
        None,
        Some(8090),
        &[],
        None,
    );
    assert!(launch1.contains("--port 7001 --data /data1"), "{launch1}");
    assert!(!launch1.contains("--replicaof"), "{launch1}");
    assert!(args1.windows(2).any(|w| w == ["-p", "127.0.0.1:7001:7001"]));
    assert!(args1.windows(2).any(|w| w == ["-p", "127.0.0.1:8090:8090"]));
    assert!(args1.windows(2).any(|w| w == ["--network-alias", "ha1"]));

    let (args2, launch2) = SandboxManager::ha_node_args(
        "id",
        "ha2-id",
        "net",
        dir,
        2,
        7002,
        Some(("ha1", 7001)),
        None,
        &[],
        None,
    );
    assert!(launch2.contains("--replicaof ha1:7001"), "{launch2}");
    assert!(args2.windows(2).any(|w| w == ["-p", "127.0.0.1:7002:7002"]));
    assert!(!args2.windows(2).any(|w| w == ["-p", "127.0.0.1:8090:8090"]));

    // Rejoin form: node 1 pointed at the new leader alias/port.
    let (_args, launch_rejoin) = SandboxManager::ha_node_args(
        "id",
        "ha1-id",
        "net",
        dir,
        1,
        7001,
        Some(("ha3", 7003)),
        None,
        &[],
        None,
    );
    assert!(
        launch_rejoin.contains("--replicaof ha3:7003"),
        "{launch_rejoin}"
    );
}

#[test]
fn test_egress_proxy_allowlist_blocks_exfil() {
    use super::egress_allowed;
    for h in ["openrouter.ai", "api.openrouter.ai", "a.api.openrouter.ai"] {
        assert!(egress_allowed(h), "{}", h);
    }
    for h in [
        "evil.com",
        "1.2.3.4",
        "openrouter.ai.evil.com",
        "notopenrouter.ai",
        "crates.io",
        "pypi.org",
        "github.com",
        "",
    ] {
        assert!(!egress_allowed(h), "{}", h);
    }
}

/// R81 F2: the allowlist is exactly the two model-API hosts.
#[test]
fn r81_f2_allowlist_is_api_only() {
    assert_eq!(
        super::EGRESS_ALLOWLIST,
        &["openrouter.ai", "api.openrouter.ai"]
    );
    for h in ["openrouter.ai", "api.openrouter.ai"] {
        assert!(super::egress_allowed(h), "{h}");
    }
    for h in [
        "crates.io",
        "static.crates.io",
        "index.crates.io",
        "registry.npmjs.org",
        "proxy.golang.org",
        "pypi.org",
        "files.pythonhosted.org",
        "github.com",
        "objects.githubusercontent.com",
        "codeload.github.com",
    ] {
        assert!(!super::egress_allowed(h), "{h} must be blocked");
    }
}

/// R108 S3: the egress proxy reads a chunked request body, bills a gzip
/// response's real cost, keeps a query string, survives a 90 s idle
/// CONNECT tunnel and refuses a non-443 or metadata target. The Python
/// fixture runs the real proxy on loopback; no external network.
#[test]
fn r108_s3_egress_proxy() {
    let root = crate::config::get_repo_root();
    let script = root.join("extensions/egress_proxy_test.py");
    let out = std::process::Command::new("python3")
        .arg(&script)
        .output()
        .expect("run the egress proxy test");
    assert!(
        out.status.success(),
        "egress proxy test failed:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// R81 F2: through the per-run proxy, the registries and GitHub answer
/// 403 while the model API connects. This runs the real proxy sidecar on
/// the real run network, so it proves the env the agent gets, not just
/// the host matcher.
#[test]
fn r81_f2_registries_blocked() {
    use std::process::Command;

    let sm = SandboxManager::with_id(&format!("r81-f2-{}", std::process::id()));
    let _guard = RunGuard::new(SandboxManager::with_id(&format!(
        "r81-f2-{}",
        std::process::id()
    )));
    sm.cleanup();
    let proxy = sm
        .start_egress_proxy()
        .expect("the egress proxy must start");
    assert!(proxy.contains("egress-proxy:3128"), "{proxy}");
    let net = sm.network_name();

    let curl = |url: &str| -> (bool, String) {
        let out = Command::new("docker")
            .args([
                "run",
                "--rm",
                "--network",
                &net,
                "-e",
                "https_proxy=http://egress-proxy:3128",
                "-e",
                "HTTPS_PROXY=http://egress-proxy:3128",
                "--entrypoint",
                "curl",
                "subdollar-sandbox",
                "-sS",
                "--max-time",
                "30",
                "-o",
                "/dev/null",
                "-w",
                "%{http_code}",
                url,
            ])
            .output()
            .expect("docker run curl");
        let mut text = String::from_utf8_lossy(&out.stdout).to_string();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        (out.status.success(), text)
    };

    for blocked in [
        "https://crates.io/",
        "https://pypi.org/",
        "https://github.com/",
    ] {
        let (ok, out) = curl(blocked);
        assert!(!ok, "{blocked} must be refused by the proxy: {out}");
        assert!(
            out.contains("403") || out.contains("Forbidden"),
            "{blocked} must show the proxy's 403: {out}"
        );
    }
    let (ok, out) = curl("https://openrouter.ai/");
    assert!(ok, "openrouter.ai must connect through the proxy: {out}");

    sm.cleanup();
}

use super::*;
use tokio::net::TcpListener;

#[test]
fn test_ensure_runnable_candidate_scenarios() {
    let temp_dir = std::env::temp_dir().join(format!("test_docker_sb_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir).unwrap();

    let sm = SandboxManager::new();

    // R81 F3: only the root ./start.sh is a runnable candidate.
    assert!(!sm.ensure_runnable_candidate(&temp_dir).unwrap());

    fs::write(temp_dir.join("Dockerfile"), "FROM alpine").unwrap();
    assert!(!sm.ensure_runnable_candidate(&temp_dir).unwrap());
    let _ = fs::remove_file(temp_dir.join("Dockerfile"));

    let nested = temp_dir.join("subdir/nested");
    fs::create_dir_all(&nested).unwrap();
    fs::write(nested.join("Dockerfile"), "FROM alpine").unwrap();
    fs::write(
        nested.join("start.sh"),
        "#!/bin/sh\nexec ./target/release/s\n",
    )
    .unwrap();
    assert!(!sm.ensure_runnable_candidate(&temp_dir).unwrap());
    assert!(!temp_dir.join("Dockerfile").exists());
    let _ = fs::remove_dir_all(&nested);

    fs::write(
        temp_dir.join("start.sh"),
        "#!/bin/bash\nexec ./target/release/s\n",
    )
    .unwrap();
    assert!(sm.ensure_runnable_candidate(&temp_dir).unwrap());

    let _ = fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_wait_for_port() {
    let sm = SandboxManager::new();

    // 1. Unbound port should return false
    let ok = sm.wait_for_port(free_port(), 1).await;
    assert!(!ok);

    // 2. Active port should return true
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let ok2 = sm.wait_for_port(port, 2).await;
    assert!(ok2);

    // 3. Port that accepts and immediately closes (simulating dead backend across proxy)
    let listener_rst = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port_rst = listener_rst.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener_rst.accept().await {
            drop(stream); // Immediate close / EOF
        }
    });
    let ok3 = sm.wait_for_port(port_rst, 1).await;
    assert!(
        !ok3,
        "Port that drops connections immediately should not be considered ready"
    );
}

#[test]
fn test_docker_cleanup_and_logs() {
    let sm = SandboxManager::with_id("test-cleanup");
    let _guard = RunGuard::new(SandboxManager::with_id("test-cleanup"));
    sm.cleanup();
    let logs = sm.get_candidate_logs();
    assert!(!logs.is_empty());
}

/// The sdb-sql reference must answer the text protocol through its
/// `ref-sql` alias on the run network (that is how the agent uses it).
#[test]
fn test_run_network_sql_reference_alias_reachable() {
    let sm = SandboxManager::with_id("net-sql-alias-test");
    let _guard = RunGuard::new(SandboxManager::with_id("net-sql-alias-test"));
    sm.cleanup();
    assert!(sm.ensure_network().is_ok());
    assert!(sm.start_reference_sql(free_port()).is_ok());
    // Give the reference a moment to accept connections.
    std::thread::sleep(std::time::Duration::from_millis(2500));

    let net = sm.network_name();
    let probe = "import socket; s = socket.create_connection(('ref-sql', 5480), 5); \
                     s.sendall(b'SELECT 1\\n'); print(s.recv(200).decode())";
    let out = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network",
            &net,
            EGRESS_PROXY_IMAGE,
            "python3",
            "-c",
            probe,
        ])
        .output();
    sm.cleanup();

    let stdout = out
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    assert!(
        stdout.contains("ROWS 1") && stdout.contains("END 1"),
        "expected a ROWS frame via ref-sql, got: {stdout:?}"
    );
}

/// The sdb-sql launch contract: `--port`/`--data` reach the candidate's
/// argv and the harness-owned bind mount is writable from the container
/// (proved by reading the file back on the host).
#[test]
fn test_candidate_launch_args_and_data_bind() {
    use super::CandidateRunExtras;
    let sm = SandboxManager::with_id("launch-args-test");
    let _guard = RunGuard::new(SandboxManager::with_id("launch-args-test"));
    sm.cleanup();
    let work = std::env::temp_dir().join(format!("test_launch_args_{}", std::process::id()));
    let data = std::env::temp_dir().join(format!("test_launch_data_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(
        work.join("start.sh"),
        "#!/bin/bash\nprintf '%s\\n' \"$@\" > /workspace/args.txt\n\
             echo hi > /sdb-data/marker\nexec sleep 300\n",
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(
            work.join("start.sh"),
            std::fs::Permissions::from_mode(0o755),
        );
    }
    let extras = CandidateRunExtras {
        binds: vec![(data.display().to_string(), "/sdb-data".to_string())],
        launch_args: vec![
            "--port".to_string(),
            "5480".to_string(),
            "--data".to_string(),
            "/sdb-data".to_string(),
        ],
        ..Default::default()
    };
    assert!(sm
        .start_candidate_in_docker_with(&work, free_port(), &extras)
        .is_ok());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline
        && !(work.join("args.txt").exists() && data.join("marker").exists())
    {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let args = std::fs::read_to_string(work.join("args.txt")).unwrap_or_default();
    assert_eq!(
        args.lines().collect::<Vec<_>>(),
        vec!["--port", "5480", "--data", "/sdb-data"],
        "the candidate must receive the launch contract args"
    );
    assert!(
        data.join("marker").exists(),
        "the harness-owned data dir must be writable from the container"
    );
    sm.cleanup();
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_dir_all(&data);
}

/// The recommended `exec` form: the server *is* PID 1, so `kill(-1)`
/// never reaches it (`docker stop -t 1` gave it a single second after
/// a wasted 5 s wait). The graceful stop must signal PID 1 directly,
/// then give it the whole timeout to flush.
#[test]
fn test_graceful_stop_reaches_an_exec_pid1_server() {
    use super::CandidateRunExtras;
    let sm = SandboxManager::with_id("exec-stop-test");
    let _guard = RunGuard::new(SandboxManager::with_id("exec-stop-test"));
    sm.cleanup();
    let work = std::env::temp_dir().join(format!("test_exec_{}", std::process::id()));
    let data = std::env::temp_dir().join(format!("test_exec_data_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(
        work.join("trap_server.py"),
        r#"import signal, sys, time

def bye(signum, frame):
    time.sleep(2)  # a slow flush, well over `docker stop -t 1`
    open('/sdb-data/flushed.txt', 'w').write('bye')
    sys.exit(0)

signal.signal(signal.SIGTERM, bye)
while True:
    time.sleep(0.2)
"#,
    )
    .unwrap();
    // The recommended form: `exec`, so python is PID 1.
    std::fs::write(
        work.join("start.sh"),
        "#!/bin/bash\nexec python3 /workspace/trap_server.py\n",
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(
            work.join("start.sh"),
            std::fs::Permissions::from_mode(0o755),
        );
    }
    let extras = CandidateRunExtras {
        binds: vec![(data.display().to_string(), "/sdb-data".to_string())],
        ..Default::default()
    };
    assert!(sm
        .start_candidate_in_docker_with(&work, free_port(), &extras)
        .is_ok());
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let started = std::time::Instant::now();
    assert!(sm.stop_candidate_gracefully(10).is_ok());
    let took = started.elapsed();
    assert!(
        data.join("flushed.txt").exists(),
        "PID 1 must receive SIGTERM and get its time to flush"
    );
    assert!(
        took < std::time::Duration::from_secs(6),
        "the stop waited the deadline ({took:?}) instead of the signal"
    );
    sm.cleanup();
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_dir_all(&data);
}

/// A `start.sh` *without* `exec` leaves the server as a child of a
/// shell that is PID 1; `docker stop` would signal only that shell, and
/// PID 1 ignores an unhandled SIGTERM. The graceful stop must reach the
/// server anyway (the flush marker is written).
#[test]
fn test_graceful_stop_reaches_a_non_exec_start_sh() {
    use super::CandidateRunExtras;
    let sm = SandboxManager::with_id("noexec-stop-test");
    let _guard = RunGuard::new(SandboxManager::with_id("noexec-stop-test"));
    sm.cleanup();
    let work = std::env::temp_dir().join(format!("test_noexec_{}", std::process::id()));
    let data = std::env::temp_dir().join(format!("test_noexec_data_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(
        work.join("trap_server.py"),
        r#"import signal, sys, time

def bye(signum, frame):
    open('/sdb-data/flushed.txt', 'w').write('bye')
    sys.exit(0)

signal.signal(signal.SIGTERM, bye)
while True:
    time.sleep(0.2)
"#,
    )
    .unwrap();
    // No `exec`: bash stays PID 1 and waits for python.
    std::fs::write(
        work.join("start.sh"),
        "#!/bin/bash\npython3 /workspace/trap_server.py\n",
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(
            work.join("start.sh"),
            std::fs::Permissions::from_mode(0o755),
        );
    }
    let extras = CandidateRunExtras {
        binds: vec![(data.display().to_string(), "/sdb-data".to_string())],
        ..Default::default()
    };
    assert!(sm
        .start_candidate_in_docker_with(&work, free_port(), &extras)
        .is_ok());
    std::thread::sleep(std::time::Duration::from_millis(1500));
    // The fixture must really be serving before the stop.
    let ps = Command::new("docker")
        .args(["exec", &sm.candidate_container_name(), "ps", "-ef"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    assert!(
        ps.contains("trap_server.py"),
        "the fixture is not running: {ps}"
    );
    assert!(sm.stop_candidate_gracefully(5).is_ok());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline && !data.join("flushed.txt").exists() {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert!(
        data.join("flushed.txt").exists(),
        "SIGTERM must reach the server behind a non-exec start.sh"
    );
    sm.cleanup();
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_dir_all(&data);
}

/// SIGTERM reaches the candidate on a graceful stop (ticket 4's
/// "a few seconds to flush" contract); `stop_candidate` is `rm -f`, so
/// only the graceful stop may produce the flush marker.
#[test]
fn test_graceful_stop_lets_the_candidate_flush() {
    use super::CandidateRunExtras;
    let sm = SandboxManager::with_id("graceful-stop-test");
    let _guard = RunGuard::new(SandboxManager::with_id("graceful-stop-test"));
    sm.cleanup();
    let work = std::env::temp_dir().join(format!("test_graceful_{}", std::process::id()));
    let data = std::env::temp_dir().join(format!("test_graceful_data_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(
        work.join("start.sh"),
        "#!/bin/bash\ntrap 'echo bye > /sdb-data/flushed.txt; exit 0' TERM\n\
             while true; do sleep 0.2; done\n",
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(
            work.join("start.sh"),
            std::fs::Permissions::from_mode(0o755),
        );
    }
    let extras = CandidateRunExtras {
        binds: vec![(data.display().to_string(), "/sdb-data".to_string())],
        ..Default::default()
    };
    assert!(sm
        .start_candidate_in_docker_with(&work, free_port(), &extras)
        .is_ok());
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(sm.stop_candidate_gracefully(5).is_ok());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline && !data.join("flushed.txt").exists() {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert!(
        data.join("flushed.txt").exists(),
        "SIGTERM must reach the candidate before it is removed"
    );
    sm.cleanup();
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn test_relax_workspace_perms_opens_any_uid_write() {
    use std::os::unix::fs::PermissionsExt;
    let base = std::env::temp_dir().join(format!("test_relax_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let sub = base.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("aof.log"), b"x").unwrap();
    std::fs::set_permissions(sub.join("aof.log"), std::fs::Permissions::from_mode(0o644)).unwrap();
    std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o755)).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/hostname", sub.join("link")).ok();
    std::fs::write(sub.join("exec.sh"), b"x").ok();
    std::fs::set_permissions(sub.join("exec.sh"), std::fs::Permissions::from_mode(0o755)).ok();
    SandboxManager::relax_workspace_perms(&base);
    let fmode = std::fs::metadata(sub.join("aof.log"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        fmode, 0o666,
        "data files must be world-writable (any candidate UID)"
    );
    let xmode = std::fs::metadata(sub.join("exec.sh"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        xmode, 0o777,
        "executables must keep +x while gaining rw (forced 0666 broke exec)"
    );
    let dmode = std::fs::metadata(&sub).unwrap().permissions().mode() & 0o777;
    assert_eq!(
        dmode, 0o777,
        "dirs must be world-rwx (runtime file creation)"
    );
    // Symlink itself must survive untouched (never followed into).
    assert!(std::fs::symlink_metadata(sub.join("link"))
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(true));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn test_start_candidate_in_docker_start_sh_only() {
    let temp_dir = std::env::temp_dir().join(format!("test_docker_run_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir).unwrap();

    let sm = SandboxManager::with_id("test-cand");
    let _guard = RunGuard::new(SandboxManager::with_id("test-cand"));

    // R81 F3: ./start.sh is the only entrypoint.
    fs::write(temp_dir.join("start.sh"), "#!/bin/bash\nexec sleep 300\n").unwrap();
    let res_sh = sm.start_candidate_in_docker(&temp_dir, free_port());
    assert!(res_sh.is_ok());
    sm.cleanup();

    // A Dockerfile is no longer a runnable candidate: the container still
    // starts (the harness only starts what ensure_runnable_candidate
    // accepted), but the entrypoint check is false.
    let _ = fs::remove_file(temp_dir.join("start.sh"));
    fs::write(
        temp_dir.join("Dockerfile"),
        "FROM alpine\nCMD [\"echo\", \"done\"]\n",
    )
    .unwrap();
    assert!(!sm.ensure_runnable_candidate(&temp_dir).unwrap());

    let _ = fs::remove_dir_all(&temp_dir);
}
#[test]
fn test_prune_skips_attached_networks_by_container_count() {
    // Old gate retired by network_is_stale (count + age); coverage moved
    // to test_prune_age_gate below. Kept as documentation of intent.
}

#[test]
fn test_prune_age_gate() {
    // 0 containers + old timestamp = stale.
    assert!(SandboxManager::network_is_stale(
        "0\t2020-01-01 00:00:00.000 +0000 UTC"
    ));
    // Attached containers never stale, however old.
    assert!(!SandboxManager::network_is_stale(
        "2\t2020-01-01 00:00:00.000 +0000 UTC"
    ));
    // Young empty network = not yet attached (parallel workers), keep.
    // Far-future timestamp is always young.
    assert!(!SandboxManager::network_is_stale(
        "0\t2999-01-01 00:00:00.000 +0000 UTC"
    ));
    // Unparseable fails closed.
    assert!(!SandboxManager::network_is_stale(""));
    assert!(!SandboxManager::network_is_stale("<no value>"));
    assert!(!SandboxManager::network_is_stale("0"));
}

#[test]
fn test_pool_exhaustion_wordings() {
    // Stock dockerd + distro/LXD rewordings all match; unknown fails open.
    assert!(SandboxManager::is_pool_exhausted(
            "Error response from daemon: could not find an available, non-overlapping IPv4 address pool among the defaults to assign to the network"
        ));
    assert!(SandboxManager::is_pool_exhausted(
        "Error response from daemon: all predefined address pools have been fully subnetted"
    ));
    assert!(SandboxManager::is_pool_exhausted("no available network"));
    // Subnet collision is a different retry path (wheel bump), not exhaustion.
    assert!(!SandboxManager::is_pool_exhausted(
        "Pool overlaps with other one on this address space"
    ));
    assert!(!SandboxManager::is_pool_exhausted(
        "Error response from daemon: network not found"
    ));
    assert!(!SandboxManager::is_pool_exhausted(""));
}

#[test]
fn test_run_subnet_deterministic_and_spread() {
    // Distinct nets spread (no mass collision onto one /24).
    let mut set = std::collections::HashSet::new();
    for i in 0..50 {
        set.insert(SandboxManager::run_subnet_attempt(
            &format!("subdollar-net-run{i}"),
            0,
        ));
    }
    assert!(set.len() > 25, "subnets collapse: {}", set.len());
    // Attempt salt moves the subnet (collision retry is real).
    assert_ne!(
        SandboxManager::run_subnet_attempt("subdollar-net-abc", 0),
        SandboxManager::run_subnet_attempt("subdollar-net-abc", 1)
    );
    // All inside our own wheel.
    for sn in &set {
        assert!(sn.starts_with("10.201."), "foreign subnet: {sn}");
        assert!(sn.ends_with("/24"), "bad mask: {sn}");
    }
}

#[test]
fn test_prune_parses_network_id_list() {
    assert!(SandboxManager::parse_network_ids("").is_empty());
    assert!(SandboxManager::parse_network_ids("   \n").is_empty());
    let ids = SandboxManager::parse_network_ids("abc123\ndef456\n");
    assert_eq!(ids, vec!["abc123", "def456"]);
}

#[test]
fn test_owned_names_cover_sql_egress_and_agent() {
    let sm = SandboxManager::with_id("parent_20261002_120000_trial2");
    let names = sm.owned_container_names();
    // Round 43 retired the pdf ref and the upstream pool; the SQL
    // reference, the egress sidecar and the agent must still be named
    // so trial cleanup reaps them.
    for want in [
        "subdollar-ref-sql-parent_20261002_120000_trial2",
        "subdollar-egress-parent_20261002_120000_trial2",
        "subdollar-candidate-parent_20261002_120000_trial2",
        "subdollar-anchor-parent_20261002_120000_trial2",
        "subdollar-agent-nonexistent-should-not-matter",
    ] {
        if want.contains("nonexistent") {
            assert!(!names.iter().any(|n| n == want));
            continue;
        }
        assert!(names.iter().any(|n| n == want), "missing {want}");
    }
    // Trial cleanup must NEVER name the batchref share: the bracket
    // outlives every trial, and trial N's exit murdered it (gate cells:
    // post-batch "network ..._batchref not found" on both cells).
    assert!(
        names.iter().all(|n| !n.ends_with("_batchref")),
        "trial owns batchref share!"
    );
}

#[test]
fn test_owned_names_do_not_truncate_non_trial_ids() {
    // An id that merely contains "_trial" without the trailing
    // `<parent>_trial<N>` shape must not sprout batchref names.
    let sm = SandboxManager::with_id("my_trial_run");
    assert!(sm
        .owned_container_names()
        .iter()
        .all(|n| !n.ends_with("_batchref")));
    let plain = SandboxManager::with_id("parent_20261002_120000");
    assert!(plain
        .owned_container_names()
        .iter()
        .all(|n| !n.ends_with("_batchref")));
}

#[test]
fn test_label_filter_is_exact_instance_value() {
    // Labels replace the name-grep: the filter value is the full
    // instance id, so `<parent>` never matches `<parent>_trialN` or
    // `<parent>_batchref`. Pin the exact-match construction.
    let sm = SandboxManager::with_id("parent_20261002_120000_trial2");
    assert_eq!(
        sm.label_filter(false),
        vec!["label=sdb.run=parent_20261002_120000_trial2"]
    );
    let b = SandboxManager::with_id("parent_20261002_120000_batchref");
    assert_eq!(
        b.label_filter(true),
        vec!["label=sdb.run=parent_20261002_120000_batchref"]
    );
}

/// Live-docker: a guard drop reaps its labeled container; the sibling
/// trial's container (different label value) survives. Ignored so the
/// default suite stays hermetic.
#[test]
#[ignore = "requires docker; guard-drop reaping proof"]
fn guard_drop_reaps_own_label_only() {
    let a = "guardproof-a-456";
    let b = "guardproof-b-789";
    for id in [a, b] {
        // Pre-clean: a previous failed run leaves name + net behind, and
        // `docker run --name` fails with nonzero status (not Err), which
        // .output().unwrap() swallows — the probe then "never starts".
        // NOTE: do NOT use SandboxManager here: ensure_network arms
        // needs_cleanup, so the temp manager's Drop at loop-end calls
        // cleanup() and reaps the probe just created (this faked
        // "never started" for three runs). Bare docker calls instead.
        let net = format!("subdollar-net-{}", id);
        let _ = std::process::Command::new("docker")
            .args(["rm", "-f", &format!("guardprobe-{}", id)])
            .output();
        let _ = std::process::Command::new("docker")
            .args(["network", "rm", &net])
            .output();
        let co = std::process::Command::new("docker")
            .args([
                "network",
                "create",
                "--label",
                &format!("sdb.run={}", id),
                &net,
            ])
            .output()
            .unwrap();
        assert!(
            co.status.success(),
            "net {id}: {}",
            String::from_utf8_lossy(&co.stderr)
        );
        let out = std::process::Command::new("docker")
            .args([
                "run",
                "-d",
                "--rm",
                "--label",
                &format!("sdb.run={}", id),
                "--label",
                "sdb.role=probe",
                "--name",
                &format!("guardprobe-{}", id),
                "--network",
                &net,
                "alpine:3",
                "sleep",
                "300",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "probe {id} failed to start: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    // Drop a guard for A: only A's container may die.
    // Precondition: both probes actually running (alpine pull / start
    // race would otherwise fake a pass or a confusing fail).
    for id in [a, b] {
        let running = std::process::Command::new("docker")
            .args(["ps", "--format", "{{.Names}}"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        assert!(
            running.contains(&format!("guardprobe-{}", id)),
            "probe {id} never started; cannot prove isolation"
        );
    }
    {
        let _g = RunGuard::new(SandboxManager::with_id(a));
    }
    let left = std::process::Command::new("docker")
        .args(["ps", "-a", "--format", "{{.Names}}"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    assert!(
        !left.contains(&format!("guardprobe-{}", a)),
        "own container must be reaped"
    );
    assert!(
        left.contains(&format!("guardprobe-{}", b)),
        "sibling container must survive"
    );
    // Full teardown through the guard path (nets carry the label now):
    // B's guard reaps container + zero-container net; A's net likewise.
    {
        let _gb = RunGuard::new(SandboxManager::with_id(b));
    }
    for id in [a, b] {
        let _ = std::process::Command::new("docker")
            .args(["network", "rm", &format!("subdollar-net-{}", id)])
            .output();
    }
}

#[test]
fn test_sweep_pattern_is_exact_instance_match() {
    // The retired `^subdollar-.*-{id}$` pattern matched a parent id
    // against `<parent>_trial<N>` containers: trial 1's cleanup reaped
    // trial 2's live candidate. The narrowed alternation fires on the
    // exact id only — never the `_batchref` sibling (BatchRef::finish
    // owns that share; trial N's exit murdered the bracket through it).
    let pat = |id: &str| format!("^subdollar-(candidate|ref-sql|omp-agent|egress)-{}($)", id);
    let re = ::regex::Regex::new(&pat("parent_20261002_120000_trial2")).unwrap();
    assert!(re.is_match("subdollar-candidate-parent_20261002_120000_trial2"));
    assert!(!re.is_match("subdollar-ref-sql-parent_20261002_120000_batchref"));
    assert!(!re.is_match("subdollar-candidate-parent_20261002_120000_trial22"));
}

/// R81 F1: the sandbox is Rust-only and the image matches the Dockerfile
/// pins. The Dockerfile half is what `scripts/seen-failing.sh` removes
/// (the image is built by CI / the round, not by the test); the image
/// half proves the built layer: the pinned toolchain, no other language
/// toolchain, and a no-dependency crate building offline while any
/// dependency fails.
#[test]
fn r81_f1_sandbox_is_rust_only() {
    use std::process::Command;

    let root = crate::config::get_repo_root();
    let dockerfile = std::fs::read_to_string(root.join("Dockerfile.sandbox"))
        .expect("Dockerfile.sandbox must be readable");
    for needle in [
        "ARG RUST_VERSION=1.100.0",
        "ARG RUSTUP_VERSION=1.29.3",
        "ARG RUSTUP_INIT_SHA256=b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55",
        "--component llvm-tools-preview",
        "ENV CARGO_NET_OFFLINE=true",
        "replace-with = \"sdb-offline\"",
        "directory = \"/home/ubuntu/.cargo/offline-registry\"",
    ] {
        assert!(
            dockerfile.contains(needle),
            "Dockerfile.sandbox lacks {needle:?}"
        );
    }
    for gone in ["golang-go", "clang", "cmake", "python3-pip", "python3-dev"] {
        assert!(
            !dockerfile.contains(gone),
            "Dockerfile.sandbox still installs {gone}"
        );
    }
    // R124 O2: omp and its Bun runtime are gone from the image.
    assert!(
        !dockerfile.contains("oh-my-pi"),
        "omp package still installed"
    );
    assert!(
        !dockerfile.contains("omp-runtime"),
        "omp's Bun runtime still installed"
    );
    assert!(
        !dockerfile.contains("BUN_VERSION"),
        "Bun download still configured"
    );

    let run = |cmd: &str| -> (bool, String) {
        let out = Command::new("docker")
            .args([
                "run",
                "--rm",
                "--network",
                "none",
                "--entrypoint",
                "bash",
                "subdollar-sandbox",
                "-lc",
                cmd,
            ])
            .output()
            .expect("docker run");
        let mut text = String::from_utf8_lossy(&out.stdout).to_string();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        (out.status.success(), text)
    };

    let (ok, out) = run("rustc --version && cargo --version");
    assert!(ok, "rustc/cargo must run: {out}");
    assert!(out.contains("rustc 1.100.0"), "pinned rustc: {out}");
    assert!(out.contains("cargo 1.100.0"), "pinned cargo: {out}");

    for gone in ["go", "bun", "omp", "clang", "cmake", "pip3"] {
        let (ok, out) = run(&format!("command -v {gone}"));
        assert!(!ok, "{gone} must be absent, found: {out}");
    }
    for present in ["python3 --version", "node --version", "opencode --version"] {
        let (ok, out) = run(present);
        assert!(ok, "{present} must run: {out}");
    }
    let (ok, out) = run(
        "TOOLS=\"$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin\"; \
         \"$TOOLS/llvm-profdata\" --version && \"$TOOLS/llvm-cov\" --version",
    );
    assert!(ok, "llvm-tools-preview must be installed: {out}");

    let base = std::env::temp_dir().join(format!("r81-f1-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let nodep = base.join("nodep");
    let dep = base.join("dep");
    std::fs::create_dir_all(nodep.join("src")).unwrap();
    std::fs::create_dir_all(dep.join("src")).unwrap();
    std::fs::write(
        nodep.join("Cargo.toml"),
        "[package]\nname = \"sdb-nodep\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(nodep.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(
        nodep.join("Cargo.lock"),
        "# This file is automatically @generated by Cargo.\n\
         # It is not intended for manual editing.\n\
         version = 4\n\n\
         [[package]]\nname = \"sdb-nodep\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        dep.join("Cargo.toml"),
        "[package]\nname = \"sdb-dep\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
         [dependencies]\nserde = \"1\"\n",
    )
    .unwrap();
    std::fs::write(dep.join("src/main.rs"), "fn main() {}\n").unwrap();

    let in_workspace = |dir: &std::path::Path, cmd: &str| -> (bool, String) {
        let out = Command::new("docker")
            .args([
                "run",
                "--rm",
                "--network",
                "none",
                "-v",
                &format!("{}:/workspace", dir.display()),
                "-w",
                "/workspace",
                "--entrypoint",
                "bash",
                "subdollar-sandbox",
                "-lc",
                cmd,
            ])
            .output()
            .expect("docker run");
        let mut text = String::from_utf8_lossy(&out.stdout).to_string();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        (out.status.success(), text)
    };

    let (ok, out) = in_workspace(
        &nodep,
        "cargo build --release --offline --locked && test -x target/release/sdb-nodep",
    );
    assert!(ok, "a dependency-free crate must build offline: {out}");
    let (ok, out) = in_workspace(&dep, "cargo build --release --offline 2>&1");
    assert!(!ok, "a crate with a dependency must fail offline: {out}");
    assert!(
        out.contains("no matching package")
            || out.contains("failed to select a version")
            || out.contains("not found in the offline"),
        "the dependency failure must name the offline registry: {out}"
    );

    let _ = std::fs::remove_dir_all(&base);
}

/// R81 F3: the build step without the SQL lock, so CI (which skips the
/// live proofs) covers it. A dependency-free crate builds; a crate with
/// a compiler error gets the first-error line.
#[test]
fn r81_f3_build_step_unit() {
    let sm = SandboxManager::with_id(&format!("r81-f3-build-{}", std::process::id()));
    let _guard = RunGuard::new(SandboxManager::with_id(&format!(
        "r81-f3-build-{}",
        std::process::id()
    )));
    sm.cleanup();
    let base = std::env::temp_dir().join(format!("r81-f3-build-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);

    let write = |dir: &std::path::Path, name: &str, main_rs: &str| {
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
        )
        .unwrap();
        std::fs::write(
            dir.join("Cargo.lock"),
            format!(
                "# This file is automatically @generated by Cargo.\n\
                 # It is not intended for manual editing.\n\
                 version = 4\n\n\
                 [[package]]\nname = \"{name}\"\nversion = \"0.1.0\"\n"
            ),
        )
        .unwrap();
        std::fs::write(dir.join("src/main.rs"), main_rs).unwrap();
    };

    let good = base.join("good");
    write(&good, "sdb-build", "fn main() {}\n");
    sm.build_rust_candidate(&good, 120)
        .expect("a dependency-free crate builds offline");

    let bad = base.join("bad");
    write(
        &bad,
        "sdb-build-bad",
        "fn main() { let _: i32 = \"not an int\"; }\n",
    );
    let err = sm
        .build_rust_candidate(&bad, 120)
        .expect_err("a compiler error must fail the build");
    assert!(
        err.message().contains("[BUILD]") && err.message().contains("error"),
        "the line names the compiler error: {err}"
    );

    sm.cleanup();
    let _ = std::fs::remove_dir_all(&base);
}

/// R81 F3: the running-server check without the SQL lock, so CI covers
/// it. A rustc-built listener passes; a Node process beside it is
/// excluded by its harness root and fails without it.
#[test]
fn r81_f3_process_check_unit() {
    use std::process::Command;

    let sm = SandboxManager::with_id(&format!("r81-f3-proc-{}", std::process::id()));
    let _guard = RunGuard::new(SandboxManager::with_id(&format!(
        "r81-f3-proc-{}",
        std::process::id()
    )));
    sm.cleanup();
    let base = std::env::temp_dir().join(format!("r81-f3-proc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let work = base.join("server");
    std::fs::create_dir_all(work.join("src")).unwrap();
    std::fs::write(
        work.join("Cargo.toml"),
        "[package]\nname = \"sdb-proc\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        work.join("Cargo.lock"),
        "# This file is automatically @generated by Cargo.\n\
         # It is not intended for manual editing.\n\
         version = 4\n\n\
         [[package]]\nname = \"sdb-proc\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        work.join("src/main.rs"),
        "use std::net::TcpListener;\n\
         fn main() {\n\
             let mut port = 5480u16;\n\
             let args: Vec<String> = std::env::args().collect();\n\
             let mut i = 1;\n\
             while i < args.len() {\n\
                 if args[i] == \"--port\" && i + 1 < args.len() {\n\
                     port = args[i + 1].parse().unwrap_or(5480);\n\
                 }\n\
                 i += 1;\n\
             }\n\
             let listener = TcpListener::bind((\"0.0.0.0\", port)).expect(\"bind\");\n\
             for stream in listener.incoming() {\n\
                 if let Ok(s) = stream {\n\
                     std::thread::spawn(move || {\n\
                         let _held = s;\n\
                         std::thread::sleep(std::time::Duration::from_secs(60));\n\
                     });\n\
                 }\n\
             }\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        work.join("start.sh"),
        "#!/bin/sh\nexec ./target/release/sdb-proc \"$@\"\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(
            work.join("start.sh"),
            std::fs::Permissions::from_mode(0o755),
        );
    }
    let port = free_port();
    sm.build_rust_candidate(&work, 120).expect("the build");
    sm.start_candidate_in_docker_with(
        &work,
        port,
        &CandidateRunExtras {
            launch_args: vec!["--port".to_string(), port.to_string()],
            ..Default::default()
        },
    )
    .expect("the start");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    sm.check_rust_server_processes(port, &[])
        .expect("the rustc-built listener passes");

    let name = sm.candidate_container_name();
    let out = Command::new("docker")
        .args([
            "exec",
            "-d",
            "-w",
            "/workspace",
            &name,
            "node",
            "-e",
            "setInterval(()=>{},1000)",
            "sdb-r81-unit-harness",
        ])
        .output()
        .expect("docker exec node");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut harness = 0u32;
    for _ in 0..50 {
        let out = Command::new("docker")
            .args(["exec", &name, "pgrep", "-f", "sdb-r81-unit-harness"])
            .output()
            .expect("pgrep");
        if let Ok(pid) = String::from_utf8_lossy(&out.stdout).trim().parse::<u32>() {
            harness = pid;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(harness > 0, "the harness node must appear");
    sm.check_rust_server_processes(port, &[harness])
        .expect("the harness tree is excluded");
    let escaped = sm.check_rust_server_processes(port, &[]);
    assert!(escaped.is_err(), "a node beside the server must fail");

    sm.cleanup();
    let _ = std::fs::remove_dir_all(&base);
}

// ---------------------------------------------------------------------------
// R87 F1: the billing proxy streams.
// ---------------------------------------------------------------------------

/// The proxy child; the tests kill it on drop.
struct R87Proxy(std::process::Child);

impl Drop for R87Proxy {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Start `extensions/egress_proxy.py` with the billing path on, forwarding
/// to `upstream`, and wait for it to listen.
fn r87_start_proxy(upstream: &str, log: &std::path::Path) -> (R87Proxy, u16) {
    let port = free_port();
    let script = crate::config::get_repo_root().join("extensions/egress_proxy.py");
    let child = std::process::Command::new("python3")
        .arg(&script)
        .arg(port.to_string())
        .env("BILL_LOG", log)
        .env("BILL_UPSTREAM", upstream)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("start the egress proxy");
    let proxy = R87Proxy(child);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return (proxy, port);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("the egress proxy did not start on {port}");
}

fn r87_request(client: &mut std::net::TcpStream, port: u16, body: &str) {
    use std::io::Write;
    let req = format!(
        "POST /api/v1/chat/completions HTTP/1.1\r\nHost: egress-proxy:{port}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    client.write_all(req.as_bytes()).unwrap();
}

/// Read until `needle` appears (or 5 s), returning the text and the wait.
fn r87_read_first(client: &mut std::net::TcpStream, needle: &str) -> (String, std::time::Duration) {
    use std::io::Read;
    let started = std::time::Instant::now();
    let mut text = String::new();
    let mut buf = [0u8; 8192];
    while started.elapsed() < std::time::Duration::from_secs(5) {
        let n = client.read(&mut buf).unwrap();
        if n == 0 {
            break;
        }
        text.push_str(&String::from_utf8_lossy(&buf[..n]));
        if text.contains(needle) {
            break;
        }
    }
    (text, started.elapsed())
}

/// A stub upstream: the headers and the first SSE chunk at once, the final
/// `usage` chunk after `final_delay_ms`.
fn r87_stub_streaming(final_delay_ms: u64) -> (u16, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let mut buf = [0u8; 65536];
        let _ = sock.read(&mut buf);
        sock.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
              Connection: close\r\n\r\n",
        )
        .unwrap();
        sock.write_all(
            b"data: {\"id\":\"gen-1\",\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
        )
        .unwrap();
        sock.flush().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(final_delay_ms));
        sock.write_all(
            b"data: {\"id\":\"gen-1\",\"usage\":{\"prompt_tokens\":10,\
              \"completion_tokens\":1,\"cost\":0.001}}\n\n",
        )
        .unwrap();
        sock.write_all(b"data: [DONE]\n\n").unwrap();
        sock.flush().unwrap();
    });
    (port, handle)
}

/// A stub upstream: one plain JSON answer with `Content-Length`.
fn r87_stub_json() -> (u16, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let mut buf = [0u8; 65536];
        let _ = sock.read(&mut buf);
        let body = b"{\"id\":\"gen-json\",\"model\":\"openai/gpt-6-luna\",\
                      \"usage\":{\"prompt_tokens\":10,\"completion_tokens\":1,\
                      \"cost\":0.002}}";
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        sock.write_all(head.as_bytes()).unwrap();
        sock.write_all(body).unwrap();
        sock.flush().unwrap();
    });
    (port, handle)
}

fn r87_log_record(log: &std::path::Path) -> serde_json::Value {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let line = text.lines().next().unwrap_or("");
    serde_json::from_str(line).unwrap_or_else(|e| panic!("no billing record ({e}): {text:?}"))
}

fn r87_temp(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("r87-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn r87_f1_billing_proxy_streams() {
    use std::io::Read;
    let dir = r87_temp("stream");
    let log = dir.join("billed.jsonl");
    let (stub_port, stub) = r87_stub_streaming(3000);
    let (_proxy, port) = r87_start_proxy(&format!("http://127.0.0.1:{stub_port}"), &log);
    let mut client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    client
        .set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    r87_request(
        &mut client,
        port,
        "{\"model\":\"openai/gpt-6-luna\",\"stream\":true}",
    );
    let (first, elapsed) = r87_read_first(&mut client, "gen-1");
    assert!(first.contains("HTTP/1.1 200"), "the headers: {first}");
    assert!(first.contains("gen-1"), "the first SSE chunk: {first}");
    assert!(
        elapsed < std::time::Duration::from_secs(2),
        "the first chunk waited {elapsed:?} for the whole answer"
    );
    let mut rest = Vec::new();
    client.read_to_end(&mut rest).unwrap();
    stub.join().unwrap();
    let rec = r87_log_record(&log);
    assert_eq!(rec["id"], "gen-1");
    assert!((rec["cost"].as_f64().unwrap() - 0.001).abs() < 1e-12);
    assert_eq!(rec["model"], "openai/gpt-6-luna");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn r87_f1_billing_proxy_plain_json() {
    use std::io::Read;
    let dir = r87_temp("json");
    let log = dir.join("billed.jsonl");
    let (stub_port, stub) = r87_stub_json();
    let (_proxy, port) = r87_start_proxy(&format!("http://127.0.0.1:{stub_port}"), &log);
    let mut client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    client
        .set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    r87_request(&mut client, port, "{\"model\":\"openai/gpt-6-luna\"}");
    let mut text = String::new();
    client.read_to_string(&mut text).unwrap();
    stub.join().unwrap();
    assert!(text.contains("HTTP/1.1 200"), "{text}");
    assert!(text.contains("gen-json"), "the JSON body: {text}");
    let rec = r87_log_record(&log);
    assert_eq!(rec["id"], "gen-json");
    assert!((rec["cost"].as_f64().unwrap() - 0.002).abs() < 1e-12);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn r87_f1_client_hangup_still_billed() {
    use std::io::Read;
    let dir = r87_temp("hangup");
    let log = dir.join("billed.jsonl");
    // The upstream's last chunk is 3 s away: the client must be gone
    // while the stream is still open, which a buffering proxy cannot do.
    let (stub_port, stub) = r87_stub_streaming(3000);
    let (_proxy, port) = r87_start_proxy(&format!("http://127.0.0.1:{stub_port}"), &log);
    {
        let mut client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        client
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        r87_request(
            &mut client,
            port,
            "{\"model\":\"openai/gpt-6-luna\",\"stream\":true}",
        );
        let (first, elapsed) = r87_read_first(&mut client, "gen-1");
        assert!(first.contains("gen-1"), "the first chunk: {first}");
        assert!(
            elapsed < std::time::Duration::from_secs(2),
            "the client was not mid-stream: {elapsed:?}"
        );
        // Dropping the socket is the hangup; the proxy must finish the
        // upstream read and bill it.
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut record = None;
    while std::time::Instant::now() < deadline {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        if let Some(line) = text.lines().next() {
            record = Some(serde_json::from_str::<serde_json::Value>(line).unwrap());
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let rec = record.expect("no billing record after the hangup");
    assert_eq!(rec["id"], "gen-1");
    assert!((rec["cost"].as_f64().unwrap() - 0.001).abs() < 1e-12);
    stub.join().unwrap();
    // The proxy still serves the next request (the stub is gone: a 502 is
    // a response, not a crash).
    let mut next = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    next.set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    r87_request(&mut next, port, "{\"model\":\"openai/gpt-6-luna\"}");
    let mut text = String::new();
    next.read_to_string(&mut text).unwrap();
    assert!(
        text.contains("HTTP/1.1"),
        "the proxy did not answer the next request: {text}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// R93 G4: a handler thread that fails to start must not kill the
/// sidecar; the next connection is still served. The wrapper makes the
/// first `Thread.start` raise, exactly the per-connection failure G4
/// names.
#[test]
fn r93_g4_sidecar_thread_failure_survives() {
    use std::io::{Read, Write};
    let dir = std::env::temp_dir().join(format!("r93-g4-sidecar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let wrapper = dir.join("wrapper.py");
    std::fs::write(
        &wrapper,
        r#"import sys, threading
script, port = sys.argv[1], sys.argv[2]
class OneShotFailure(threading.Thread):
    failed = False
    def start(self):
        if not OneShotFailure.failed:
            OneShotFailure.failed = True
            raise RuntimeError("simulated thread start failure")
        return super().start()
threading.Thread = OneShotFailure
sys.argv = [script, port]
exec(compile(open(script).read(), script, "exec"), {"__name__": "__main__"})
"#,
    )
    .unwrap();
    let script = crate::config::get_repo_root().join("extensions/egress_proxy.py");
    let port = free_port();
    let child = std::process::Command::new("python3")
        .arg(&wrapper)
        .arg(&script)
        .arg(port.to_string())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("start the wrapped egress proxy");
    let _proxy = R87Proxy(child);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let mut first = std::net::TcpStream::connect(("127.0.0.1", port)).expect("proxy listening");
    first
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .unwrap();
    let _ = first.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    let mut buf = [0u8; 256];
    let _ = first.read(&mut buf);
    let mut second = std::net::TcpStream::connect(("127.0.0.1", port))
        .expect("the sidecar survived the failed thread start");
    second
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    second
        .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .unwrap();
    let mut text = String::new();
    let mut buf = [0u8; 4096];
    while !text.contains("403") {
        let n = second.read(&mut buf).expect("read the proxy's answer");
        if n == 0 {
            break;
        }
        text.push_str(&String::from_utf8_lossy(&buf[..n]));
    }
    assert!(
        text.contains("403"),
        "the sidecar died on a thread-start failure: {text:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// R96 Z2: the chaos stub through the real billing proxy.
// ---------------------------------------------------------------------------

struct R96ChaosStub(std::process::Child);
impl Drop for R96ChaosStub {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn r96_start_chaos(log: &std::path::Path) -> (R96ChaosStub, u16) {
    let port = free_port();
    let script = crate::config::get_repo_root().join("scripts/opencode-stub.py");
    let child = std::process::Command::new("python3")
        .arg(&script)
        .arg(port.to_string())
        .arg(log)
        .arg("chaos")
        .env("SDB_CHAOS_SLOW_SECS", "0.4")
        .env("SDB_CHAOS_HANG_SECS", "0.05")
        .env("SDB_CHAOS_OPEN_SECS", "0.05")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("start the chaos stub");
    let stub = R96ChaosStub(child);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return (stub, port);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("the chaos stub did not start on port {port}");
}

/// R96 Z2: every call of the chaos schedule is billed exactly once, and
/// the phase bill is the sum of the stub's recorded charges. The 429 and
/// the dropped timeout are billed at $0; the six answered calls at $0.001.
#[test]
fn r96_z2_chaos_bill_equals_charges() {
    use std::io::Read;
    let dir = r87_temp("chaos-bill");
    let stub_log = dir.join("stub.jsonl");
    let bill_log = dir.join("billed.jsonl");
    let (_stub, stub_port) = r96_start_chaos(&stub_log);
    let (_proxy, port) = r87_start_proxy(&format!("http://127.0.0.1:{stub_port}"), &bill_log);
    for i in 0..8 {
        let mut client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        client
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        r87_request(
            &mut client,
            port,
            "{\"model\":\"openai/gpt-6-luna\",\"stream\":true}",
        );
        if i == 0 {
            // R87 F1: a buffering proxy hides the slow stream's first
            // chunk until the whole answer lands 0.4 s later.
            let started = std::time::Instant::now();
            let mut first = String::new();
            let mut head = [0u8; 8192];
            while started.elapsed() < std::time::Duration::from_millis(200)
                && !first.contains("data:")
            {
                let n = client.read(&mut head).unwrap_or(0);
                if n == 0 {
                    break;
                }
                first.push_str(&String::from_utf8_lossy(&head[..n]));
            }
            assert!(
                first.contains("HTTP/1.1 200") && first.contains("data:"),
                "the slow stream's first chunk was hidden: {first}"
            );
            assert!(
                started.elapsed() < std::time::Duration::from_millis(200),
                "the first chunk waited {:?} for the whole answer",
                started.elapsed()
            );
        }
        let mut text = String::new();
        let _ = client.read_to_string(&mut text);
    }
    let bill: Vec<serde_json::Value> = std::fs::read_to_string(&bill_log)
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    assert_eq!(
        bill.len(),
        8,
        "every chaos call must be billed once: {bill:?}"
    );
    let charges: Vec<f64> = std::fs::read_to_string(&stub_log)
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v["case"].as_str() == Some("chaos"))
        .filter_map(|v| v["charge"].as_f64())
        .collect();
    assert_eq!(charges.len(), 8, "the stub must record eight charges");
    let billed: f64 = bill.iter().map(|v| v["cost"].as_f64().unwrap_or(0.0)).sum();
    let charged: f64 = charges.iter().sum();
    assert!(
        (billed - charged).abs() < 1e-9,
        "phase bill ${billed} != stub charges ${charged}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// R96 Z2: the chaos stub's trigger words are prose, not an error
/// envelope; a 429 and an empty answer keep their own health kinds.
#[test]
fn r96_z2_chaos_classified_right() {
    // The round-89 fix classifies only structured errors and raw stderr,
    // so feed the trigger words through the real text-event path, not the
    // stderr classifier directly.
    for prose in [
        "the provider said rate limit, try again later",
        "the provider returned too many requests",
        "unauthorized token: check your auth",
    ] {
        let event = format!(
            r#"{{"type":"text","part":{{"text":{}}}}}"#,
            serde_json::to_string(prose).unwrap()
        );
        let v: serde_json::Value = serde_json::from_str(&event).unwrap();
        let raw = v.to_string();
        let (_, effects) = crate::sandbox::opencode::OpenCodeRunner::opencode_event_lines(
            &v,
            &raw,
            1,
            200,
            0.0,
            0,
            "openai/gpt-6-luna",
            0.99,
        );
        assert!(
            effects.billing.is_none(),
            "model prose tripped a billing fault: {prose}: {effects:?}"
        );
    }
    let log = "\
[00:00:00] [LIVE] Agent initialized\n\
[00:00:01] [LIVE] Turn 1 started\n\
[00:00:02] [STDERR] Retrying (1/2) provider rate limit, status 429\n\
[00:00:03] [TELEMETRY] turn=1\n\
[00:00:04] [LIVE] Turn 2 started\n\
[00:00:05] [RESPONSE] the provider said rate limit, try again later\n\
[00:00:06] [TELEMETRY] turn=2\n\
[00:00:07] [LIVE] Turn 3 started\n\
[00:00:08] [RESPONSE] unauthorized token: check your auth\n\
[00:00:09] [TELEMETRY] turn=3\n";
    let h = crate::campaign::health::health_from_live_log(log);
    assert_eq!(h.turns, 3, "{h:?}");
    assert_eq!(h.rate_limited, 1, "the 429 kept its kind: {h:?}");
    assert_eq!(
        h.empty_responses, 1,
        "the empty answer kept its kind: {h:?}"
    );
}

/// R100-11: a container that never started is the harness's fault; a
/// command that ran and exited 125-127 is the command's own failure.
#[test]
fn r100_b2_docker_errors_are_infra() {
    let dir = std::env::temp_dir().join(format!("sdb-r100-b2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // A mount source docker can't parse: `docker run` itself fails.
    let bad_mount = dir.join("a:b:c");
    std::fs::create_dir_all(&bad_mount).unwrap();
    let sm = SandboxManager::with_id(&format!("r100-b2-{}", std::process::id()));
    let err = sm
        .run_workspace_command_capped(&bad_mount, "true", 30)
        .expect_err("docker refuses the mount");
    assert!(err.0.contains("never started"), "{err}");
    assert!(matches!(
        sm.build_rust_candidate(&bad_mount, 30),
        Err(crate::sandbox::docker::BuildError::Infra(_))
    ));

    // The same codes from a command that ran are its own.
    for code in [125, 126, 127] {
        let (ok, timed_out, text) = sm
            .run_workspace_command_capped(&dir, &format!("echo ran; exit {code}"), 30)
            .unwrap_or_else(|e| panic!("exit {code} is the command's: {e}"));
        assert!(!ok && !timed_out, "exit {code}");
        assert_eq!(text, "ran\n", "the marker line is not the command's output");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// R100-11: the reading of one run, without docker.
#[test]
fn r100_b2_command_outcome_needs_the_start_marker() {
    let read = |code, out: &str| workspace_command_outcome(code, out, "boom", "M");
    assert!(read(Some(125), "").is_err());
    assert!(read(Some(137), "").is_err(), "docker hung before the start");
    assert!(read(Some(0), "x\nM\n").is_err(), "not the first line");
    assert!(read(Some(127), "M\n").is_ok_and(|(ok, t, _)| !ok && !t));
    assert!(read(Some(137), "M\n").is_ok_and(|(ok, t, _)| !ok && t));
    assert!(read(Some(0), "M\nout").is_ok_and(|(ok, _, x)| ok && x.starts_with("out")));
}
