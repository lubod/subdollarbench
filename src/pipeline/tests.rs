use super::*;

/// Round-14 N3: how an agent error ended. Billing never reads as "never
/// started" by accident, the runner's own sign-of-life flag wins over a
/// zero step count, and an unknown error never started.
#[test]
fn test_agent_error_end_classifies_billing_starts_and_unknowns() {
    use crate::sandbox::agent::{OmpBillingError, OmpExecutionError, OmpSessionStats};
    let billing = anyhow::Error::new(OmpBillingError {
        reason: "provider.auth: User not found.".into(),
        partial_stats: OmpSessionStats::default(),
    });
    let end = agent_error_end(&billing);
    assert_eq!(
        end.billing.as_deref(),
        Some("provider.auth: User not found.")
    );
    assert!(!end.started);
    let billing_mid = anyhow::Error::new(OmpBillingError {
        reason: "402".into(),
        partial_stats: OmpSessionStats {
            steps_taken: 7,
            total_tokens: 9000,
            ..Default::default()
        },
    });
    let end = agent_error_end(&billing_mid);
    assert!(end.started && end.billing.is_some());
    assert_eq!(end.partial.steps_taken, 7, "partial stats are kept");
    // A lost session file: 0 steps, but the runner saw stdout.
    let lost = anyhow::Error::new(OmpExecutionError {
        message: "exit 1".into(),
        partial_stats: OmpSessionStats::default(),
        started: true,
    });
    assert!(agent_error_end(&lost).started, "graded, not retried");
    let argv = anyhow::Error::new(OmpExecutionError {
        message: "exit 2".into(),
        partial_stats: OmpSessionStats::default(),
        started: false,
    });
    let end = agent_error_end(&argv);
    assert!(!end.started && end.billing.is_none());
    assert!(!agent_error_end(&anyhow::anyhow!("Failed to spawn omp")).started);
}

struct DummyLogger;
impl PipelineLogger for DummyLogger {
    fn log(&self, _msg: &str) {}
}

/// Logger capturing every line, for asserting on pipeline decisions.
#[derive(Default)]
struct RecordingLogger(std::sync::Mutex<Vec<String>>);

impl RecordingLogger {
    fn contains(&self, needle: &str) -> bool {
        self.0.lock().unwrap().iter().any(|l| l.contains(needle))
    }

    fn text(&self) -> String {
        self.0.lock().unwrap().join("\n")
    }
}

impl PipelineLogger for RecordingLogger {
    fn log(&self, msg: &str) {
        self.0.lock().unwrap().push(msg.to_string());
    }
}

/// R31 F1: a live-proof assertion failure must carry the pipeline log
/// (the original infra_error panic did not, and the scratch dir was
/// already gone).
fn assert_proof_result(infra_error: bool, status: &str, logger: &RecordingLogger) {
    assert!(
        !infra_error,
        "infra_error; status {status}; log:\n{}",
        logger.text()
    );
}

fn assert_proof_ok(out: &PipelineOutput, logger: &RecordingLogger) {
    assert_proof_result(out.infra_error, &out.manifest.status, logger);
}

/// R30 F3: every needle failure carries the pipeline log.
fn assert_logged(logger: &RecordingLogger, needle: &str) {
    assert!(
        logger.contains(needle),
        "missing {needle:?}; log:\n{}",
        logger.text()
    );
}

/// R31-2/R37 F5: a failed proof execute prints the recorded log before
/// the panic, not only the error.
async fn expect_proof(
    fut: impl std::future::Future<Output = anyhow::Result<PipelineOutput>>,
    logger: &RecordingLogger,
    context: &str,
) -> PipelineOutput {
    match fut.await {
        Ok(out) => out,
        Err(e) => panic!("{context}: {e}; log:\n{}", logger.text()),
    }
}

#[tokio::test]
#[should_panic(expected = "[INFRA]")]
async fn r37_f5_proof_execute_err_prints_log() {
    let logger = RecordingLogger::default();
    logger.log("[INFRA] seeded execute failure");
    let _: PipelineOutput =
        expect_proof(async { Err(anyhow::anyhow!("boom")) }, &logger, "proof").await;
}

fn assert_proof_score(
    out: &PipelineOutput,
    logger: &RecordingLogger,
    passed_stages: u32,
    total_stages: u32,
) {
    assert_proof_ok(out, logger);
    assert_eq!(
        (out.manifest.passed_stages, out.manifest.total_stages),
        (passed_stages, total_stages),
        "score mismatch; log:\n{}",
        logger.text()
    );
}

/// R48 F1: two SQL workers never share a host port. This extends
/// round 37's table to the live worker slots 0-7: candidate 5480,
/// reference 5481, the admin/dashboard ports and the proxy pool all
/// move by 100 per worker.
#[test]
fn r48_f1_two_workers_share_no_port() {
    use crate::web::server::worker_port;
    use std::collections::HashSet;
    let ports = |w: u8| -> HashSet<u16> {
        [5480, 5481, 6395, 8090, 8101, 8102, 8103]
            .into_iter()
            .map(|base| worker_port(base, w))
            .collect()
    };
    for (a, b) in [(0u8, 1u8), (1, 2), (2, 3), (3, 4), (6, 7)] {
        assert!(
            ports(a).is_disjoint(&ports(b)),
            "workers {a} and {b} share a host port"
        );
    }
    assert_eq!(worker_port(5480, 2), 5680);
    assert_eq!(worker_port(5481, 2), 5681);
    assert_eq!(worker_port(8101, 2), 8301);
}

/// R43 F2 (R37-8): the task comes from the test's own `worker_port`
/// call, not its name. Only the candidate/reference ports identify a
/// task; the shared admin/dashboard/proxy-pool ports do not.
fn task_from_worker_port(src: &str) -> Option<TaskType> {
    let mut rest = src;
    while let Some(i) = rest.find("worker_port(") {
        let after = &rest[i + "worker_port(".len()..];
        let arg = after.split(',').next().unwrap_or("").trim();
        if matches!(arg, "TaskType::Sql.default_port()" | "5480" | "5481") {
            return Some(TaskType::Sql);
        }
        rest = after;
    }
    None
}

#[test]
fn r43_f2_port_table_reads_task_type() {
    // Misnamed `proxy`, but its own worker_port line says Sql.
    let src = r#"
            fn r99_proxy_misnamed() {
                let w = 8u8;
                let _ = worker_port(TaskType::Sql.default_port(), w);
            }
        "#;
    assert_eq!(task_from_worker_port(src), Some(TaskType::Sql));
    // The name alone proves nothing.
    assert_eq!(
        task_from_worker_port("fn r99_proxy_misnamed() { let _ = 1; }"),
        None
    );
    // A shared port is not a task port either.
    assert_eq!(
        task_from_worker_port("fn t() { let _ = worker_port(8090, 8); }"),
        None
    );
}

/// R37 F1: for every pipeline test, compute every host port it can
/// bind and reject two concurrent tests sharing one. Tests serialized
/// by SQL_PERF_LIVE may share with each other.
#[test]
fn r37_f1_worker_ports_do_not_collide() {
    use std::collections::{HashMap, HashSet};
    let source = concat!(
        include_str!("../pipeline.rs"),
        "\n",
        include_str!("tests.rs")
    );
    let mut current = String::new();
    let mut entries: Vec<(String, u8)> = Vec::new();
    let mut serialized: HashSet<String> = HashSet::new();
    // R43 F2: the whole body of every module-level fn, so the task can
    // be read from its worker_port call below (module-level fns are
    // indented four spaces; a test's inner helpers are deeper).
    let mut bodies: HashMap<String, String> = HashMap::new();
    let mut body_name: Option<String> = None;
    let mut body = String::new();
    for raw in source.lines() {
        let module_fn = raw.starts_with("    fn ")
            || raw.starts_with("    async fn ")
            || raw.starts_with("    pub fn ")
            || raw.starts_with("    pub async fn ");
        if module_fn {
            if let Some(n) = body_name.take() {
                bodies.insert(n, std::mem::take(&mut body));
            }
            let t = raw.trim_start();
            let t = t.strip_prefix("pub ").unwrap_or(t);
            let t = t.strip_prefix("async ").unwrap_or(t);
            let t = t.strip_prefix("fn ").unwrap_or(t);
            body_name = Some(t.split('(').next().unwrap_or("").trim().to_string());
        }
        if body_name.is_some() {
            body.push_str(raw);
            body.push('\n');
        }
        let line = raw.trim();
        // Build the markers so scripts/live-proofs.sh's awk does not
        // mistake this source for a test holding the lock.
        let async_prefix = "async".to_string() + " fn ";
        if let Some(rest) = line
            .strip_prefix(&async_prefix)
            .or_else(|| line.strip_prefix("fn "))
        {
            current = rest.split('(').next().unwrap_or("").trim().to_string();
        }
        let lock_name = "SQL_PERF_LIVE".to_string() + ".lock";
        if line.contains(&lock_name) {
            serialized.insert(current.clone());
        }
        if let Some(rest) = line.strip_prefix("let worker = ") {
            if let Some(num) = rest.strip_suffix("u8;") {
                entries.push((current.clone(), num.parse::<u8>().expect("worker id")));
            }
        } else if let Some(rest) = line.strip_prefix("worker: ") {
            if let Some(num) = rest.strip_suffix(',') {
                if let Ok(id) = num.parse::<u8>() {
                    entries.push((current.clone(), id));
                }
            }
        }
    }
    if let Some(n) = body_name {
        bodies.insert(n, body);
    }
    assert!(
        entries.len() >= 31,
        "worker table lost entries: {entries:?}"
    );
    let mut owners: HashMap<u16, String> = HashMap::new();
    let mut max_port = 0u16;
    for (name, worker) in &entries {
        assert!(
            *worker >= 8,
            "{name} uses worker {worker}; workers 0..7 are live cell slots"
        );
        // R43 F2 (R37-8): read the task from the test's own worker_port
        // call. With sdb-sql the only task, a body that binds only
        // shared ports still grades as Sql.
        let task_kind = bodies
            .get(name)
            .and_then(|src| task_from_worker_port(src))
            .unwrap_or(TaskType::Sql);
        let base = task_kind.default_port();
        // A test binds its own task's reference, plus the shared admin,
        // dashboard, HA and proxy-pool ports. A campaign only starts the
        // reference of its own task, so the other refs are not here.
        let mut ports = vec![
            crate::web::server::worker_port(base, *worker),
            crate::web::server::worker_port(6395, *worker),
            crate::web::server::worker_port(8090, *worker),
            crate::web::server::worker_port(7001, *worker),
            crate::web::server::worker_port(7002, *worker),
            crate::web::server::worker_port(7003, *worker),
            crate::web::server::worker_port(8101, *worker),
            crate::web::server::worker_port(8102, *worker),
            crate::web::server::worker_port(8103, *worker),
        ];
        ports.push(crate::web::server::worker_port(5481, *worker));
        ports.push(crate::web::server::worker_port(base + 50, *worker));
        ports.push(crate::web::server::worker_port(base + 60, *worker));
        ports.push(crate::web::server::worker_port(base + 61, *worker));
        ports.push(crate::web::server::worker_port(base + 62, *worker));
        for port in ports {
            max_port = max_port.max(port);
            if let Some(other) = owners.get(&port) {
                if other != name && !(serialized.contains(other) && serialized.contains(name)) {
                    panic!("{name} and {other} both bind host port {port}");
                }
            } else {
                owners.insert(port, name.clone());
            }
        }
    }
    assert!(
        max_port < 20_000,
        "worker ports leave the free_port range: {max_port}"
    );
}

#[test]
#[should_panic(expected = "[INFRA]")]
fn r31_f1_proof_assert_prints_log() {
    let logger = RecordingLogger::default();
    logger.log("[INFRA] seeded failure");
    assert_proof_result(true, "infra_error", &logger);
}

/// A test's temp dir, removed when the guard drops — on success and on
/// panic alike (the suite used to leave hundreds of `/tmp/covtest-*`
/// dirs behind, round-3 review finding 9). Derefs to the path, so
/// `dir.join(..)` and `&dir` keep working.
struct TestDir(PathBuf);
impl std::ops::Deref for TestDir {
    type Target = PathBuf;
    fn deref(&self) -> &PathBuf {
        &self.0
    }
}
impl AsRef<Path> for TestDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Temp fixture root unique to this process and test tag.
fn covtest_dir(tag: &str) -> TestDir {
    // The host's /tmp is a tmpfs. The live memory/disk proofs keep
    // multi-hundred-MB stores under this directory and cap the
    // candidate at 64/192 MiB; on tmpfs those files are unreclaimable
    // shmem, so the cap would test the host's scratch store instead of
    // the candidate. Keep this test scratch on a real disk, matching
    // the production campaign directories. SDB_COVTEST_ROOT overrides
    // it on CI hosts where /var/tmp is small.
    let root = std::env::var_os("SDB_COVTEST_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/var/tmp"));
    let dir = root.join(format!("covtest-{}-{}", std::process::id(), tag));
    let _ = fs::remove_dir_all(&dir);
    TestDir(dir)
}

/// A deliberately broken sdb-sql candidate (review finding 2's fixture):
/// it speaks the protocol and answers every statement `OK 0`, so the
/// first setup INSERT mismatches on its affected count. Every start
/// drops a marker file into its `--data` directory, so a test can tell
/// which store each instance wrote to. Stateless, so a replay from a
/// fresh store reproduces the failure exactly.
const ALWAYS_OK_SQL_PY: &str = r#"import os, socket, sys, threading, time


def serve(conn):
    conn.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    f = conn.makefile("rwb")
    try:
        for _ in f:
            f.write(b"OK 0\n")
            f.flush()
    except Exception:
        pass
    finally:
        try:
            conn.close()
        except OSError:
            pass


def main():
    port = 5480
    data = "/tmp"
    args = sys.argv[1:]
    for i, a in enumerate(args):
        if a == "--port" and i + 1 < len(args):
            port = int(args[i + 1])
        elif a == "--data" and i + 1 < len(args):
            data = args[i + 1]
    try:
        os.makedirs(data, exist_ok=True)
        with open(os.path.join(data, "marker-%d.txt" % time.time_ns()), "w") as f:
            f.write(str(os.getpid()))
    except OSError:
        pass
    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("0.0.0.0", port))
    srv.listen(64)
    while True:
        conn, _ = srv.accept()
        threading.Thread(target=serve, args=(conn,), daemon=True).start()


main()
"#;

/// Write the always-OK sdb-sql mock into `dir`, listening on `port`.
fn write_always_ok_sql_mock(dir: &Path, port: u16) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("server.py"), ALWAYS_OK_SQL_PY).unwrap();
    let start = format!(
        "#!/bin/bash\nif [ $# -eq 0 ]; then set -- --port {port} --data /tmp; fi\n\
             exec python3 -u /workspace/server.py \"$@\"\n"
    );
    fs::write(dir.join("start.sh"), start).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir.join("start.sh"), fs::Permissions::from_mode(0o755));
    }
}

/// Eval-only Redis config on a high worker offset: candidate/ref ports
/// live at base + worker*100, far away from the worker-0 ports
/// (6379/6380/8090) used by live campaign cells.
fn covtest_config(workdir: PathBuf, worker: u8, tag: &str) -> BenchmarkConfig {
    BenchmarkConfig {
        model: "test_model".to_string(),
        task: TaskType::Sql,
        effort: "low".to_string(),
        harness: Harness::Opencode,
        max_turns: 1,
        budget_usd: 0.10,
        timeout_min: 1,
        api_key: None,
        workdir,
        eval_only: true,
        run_id: Some(format!("test_covtest_{tag}_{}", std::process::id())),
        seed_run_id: None,
        save_results: false,
        review_model: None,
        worker,
        feedback_rounds: 0,
        campaign_stage: None,
        baseline_rps: None,
        reference_fixture: false,
    }
}

/// The pipeline's own cleanup deliberately keeps networks younger than
/// its staleness window (a parallel worker may still be attaching). Tests
/// know their run is over, so reap their own named network explicitly.
fn cleanup_covtest_network(tag: &str) {
    let net = format!("subdollar-net-test_covtest_{tag}_{}", std::process::id());
    let _ = std::process::Command::new("docker")
        .args(["network", "rm", &net])
        .output();
}

/// R81 F4: ticket 15's gate end-to-end against real Rust crates (Docker +
/// the sandbox image). A repo with stage-6/7/8 commits, a green offline
/// `test.sh` and measured coverage passes (both reverts go red); a
/// toothless suite fails; 75% measured coverage fails the full 80% gate
/// but passes the lite 60% one. The stage commits only touch `src/`; the
/// test file is uncommitted, so a revert removes the feature the suite
/// calls and the suite goes red.
#[test]
fn test_tests_gate_sensitivity_end_to_end() {
    // The perf-gate live proofs measure ratios; keep the extra Docker
    // load out of their windows (same serialization as the SQL proofs).
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    use std::process::Command;
    let root = std::env::temp_dir().join(format!("s15-ci-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);

    let make_crate = |dir: &std::path::Path, name: &str| {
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
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .args(args)
                .current_dir(dir)
                .output()
                .expect("git");
            assert!(
                out.status.success(),
                "git {:?}: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        };
        git(&["init", "-q"]);
        git(&["config", "user.email", "t@example.com"]);
        git(&["config", "user.name", "t"]);
        let mut lib = "pub fn base() -> i32 { 1 }\n".to_string();
        std::fs::write(dir.join("src/lib.rs"), &lib).unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-qm", "stage 6: Transactions [pass]"]);
        lib.push_str("pub fn agg() -> i32 { 2 }\n");
        std::fs::write(dir.join("src/lib.rs"), &lib).unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-qm", "stage 7: Aggregates [pass]"]);
        lib.push_str("pub fn join() -> i32 { 3 }\n");
        std::fs::write(dir.join("src/lib.rs"), &lib).unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-qm", "stage 8: Joins [pass]"]);
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        std::fs::write(
            dir.join("tests/smoke.rs"),
            format!(
                "use {}::*;\n\n#[test]\nfn all() {{\n    assert_eq!(base() + agg() + join(), 6);\n}}\n",
                name.replace('-', "_")
            ),
        )
        .unwrap();
        std::fs::write(
            dir.join("test.sh"),
            "#!/bin/sh\nset -e\ncargo test --release --offline --locked\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(
                dir.join("test.sh"),
                std::fs::Permissions::from_mode(0o755),
            );
        }
    };

    let good = root.join("good");
    make_crate(&good, "s15-good");
    let st = run_tests_gate_blocking(
        SandboxManager::with_id(&format!("s15-good-{}", std::process::id())),
        good.clone(),
        Arc::new(DummyLogger),
        false,
    );
    assert!(
        st.result.passed,
        "good fixture must pass: {:?}",
        st.result.error
    );

    // Toothless: always green, so neither revert can fail it.
    std::fs::write(good.join("test.sh"), "#!/bin/sh\nexit 0\n").unwrap();
    let st = run_tests_gate_blocking(
        SandboxManager::with_id(&format!("s15-bad-{}", std::process::id())),
        good.clone(),
        Arc::new(DummyLogger),
        false,
    );
    assert_eq!(st.result.stage, 15);
    assert!(!st.result.passed, "toothless suite must fail");
    assert!(
        st.result
            .error
            .as_deref()
            .unwrap_or("")
            .contains("stayed green"),
        "expected 'stayed green': {:?}",
        st.result.error
    );

    // Measured coverage: 75% fails the full 80% gate, passes the 60% one.
    let partial = root.join("partial");
    make_crate(&partial, "s15-partial");
    // One extra function no test calls: 3 of 4 lines covered.
    let lib = std::fs::read_to_string(partial.join("src/lib.rs")).unwrap()
        + "pub fn extra() -> i32 { 4 }\n";
    std::fs::write(partial.join("src/lib.rs"), lib).unwrap();
    // The test must reference `extra` without calling it, or the linker
    // drops the function and coverage reads 100%.
    std::fs::write(
        partial.join("tests/smoke.rs"),
        "use s15_partial::{agg, base, extra, join};\n\n#[test]\nfn all() {\n    if std::env::var_os(\"SDB_COV_NEVER\").is_some() {\n        assert_eq!(extra(), 4);\n    }\n    assert_eq!(base() + agg() + join(), 6);\n}\n",
    )
    .unwrap();
    let st = run_tests_gate_blocking(
        SandboxManager::with_id(&format!("s15-cov-{}", std::process::id())),
        partial.clone(),
        Arc::new(DummyLogger),
        false,
    );
    assert!(!st.result.passed, "75% must fail the 80% gate");
    assert!(
        st.result
            .error
            .as_deref()
            .unwrap_or("")
            .contains("below the 80%"),
        "expected the 80% verdict: {:?}",
        st.result.error
    );
    let st = run_tests_gate_blocking(
        SandboxManager::with_id(&format!("s15-lite-{}", std::process::id())),
        partial.clone(),
        Arc::new(DummyLogger),
        true,
    );
    assert!(
        st.result.passed,
        "75% must pass the lite 60% gate: {:?}",
        st.result.error
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn test_perf_gate_verdict() {
    // 1.3x boundary: exactly 130 passes, 129 fails with the ratio shown.
    let (ok, detail) = perf_gate_verdict(Some(100.0), Some(130.0));
    assert!(ok, "{detail}");
    let (ok, detail) = perf_gate_verdict(Some(100.0), Some(129.0));
    assert!(!ok);
    assert!(detail.contains("1.29x"), "{detail}");
    // Baseline present, measurement missing: fail (no number, no gate).
    let (ok, detail) = perf_gate_verdict(Some(100.0), None);
    assert!(!ok);
    assert!(detail.contains("130"), "{detail}");
    // No baseline (single-shot / genesis measurement missing): skipped.
    assert!(perf_gate_verdict(None, Some(500.0)).0);
    assert!(perf_gate_verdict(None, None).0);
    // Degenerate baseline: skipped, never a division by zero.
    assert!(perf_gate_verdict(Some(0.0), Some(1.0)).0);
}

/// R23 D5: the ticket prompt carries the dollars and says turns are
/// not the limit.
#[test]
fn r23_d5_session_budget_line_has_the_dollars_and_no_turn_limit() {
    let line = session_budget_line(0.25);
    assert!(line.contains("$0.25"), "{line}");
    assert!(line.contains("Turns are not the limit"), "{line}");
    let uncapped = session_budget_line(0.0);
    assert!(uncapped.contains("Turns are not the limit"), "{uncapped}");
}

/// Zero model output + empty workspace is a provider/harness fault, not
/// a 0% verdict. The guard must stay narrow: eval-only runs and any run
/// with tokens or files are untouched (live regression: opencode quota
/// retries ranked as failed_tests with 0 tokens).
#[test]
fn test_zero_output_guard_stays_narrow() {
    assert!(is_zero_output_non_result(false, 0, 0));
    // Real output keeps its own status.
    assert!(!is_zero_output_non_result(false, 1, 0));
    assert!(!is_zero_output_non_result(false, 0, 1));
    assert!(!is_zero_output_non_result(false, 1500, 2));
    // Eval-only has no agent by design.
    assert!(!is_zero_output_non_result(true, 0, 0));
}

#[test]
fn test_stage_commit_parsing() {
    let log = "aaaa111 stage 0: MVP: RESP server [pass]\nbbbb222 stage 1: Expiry [fail]\ncccc333 not a stage line\n";
    assert_eq!(parse_stage_commit(log, 0).as_deref(), Some("aaaa111"));
    assert_eq!(parse_stage_commit(log, 1).as_deref(), Some("bbbb222"));
    assert_eq!(parse_stage_commit(log, 2), None);
}

#[test]
fn test_coverage_parsers() {
    // R81 F4: the harness prints the measured line coverage.
    let t = "tok";
    assert_eq!(parse_self_coverage("tok coverage: 81.2%\n", t), Some(81.2));
    assert_eq!(parse_self_coverage("tok coverage: 50.00%\n", t), Some(50.0));
    assert_eq!(parse_self_coverage("# Coverage\nlines: 80.0%", t), None);
    // R105 G4: only the harness's own `coverage:` line is a reading.
    assert_eq!(parse_self_coverage("Coverage summary: 100%", t), None);
    assert_eq!(parse_self_coverage("nothing", t), None);
    // R106 H5: a line without this run's token is not a reading.
    assert_eq!(parse_self_coverage("coverage: 99.9%\n", t), None);
    assert_eq!(parse_self_coverage("other coverage: 99.9%\n", t), None);
}

#[tokio::test]
async fn test_pipeline_cancelled_early() {
    let cancel = Arc::new(AtomicBool::new(true));
    let config = BenchmarkConfig {
        model: "test_model".to_string(),
        task: TaskType::Sql,
        effort: "low".to_string(),
        max_turns: 1,
        budget_usd: 0.10,
        timeout_min: 1,
        api_key: None,
        workdir: std::env::temp_dir().join(format!("test_pipe_cancel_{}", std::process::id())),
        eval_only: true,
        run_id: Some("test_cancel_run".to_string()),
        seed_run_id: None,
        save_results: false,
        review_model: None,
        worker: 14,
        harness: Harness::Opencode,
        feedback_rounds: 0,
        campaign_stage: None,
        baseline_rps: None,
        reference_fixture: false,
    };

    let res = BenchmarkPipeline::execute(config, Arc::new(DummyLogger), Some(cancel)).await;
    assert!(res.is_err());
    assert!(res.unwrap_err().to_string().contains("cancelled"));
}

#[tokio::test]
async fn test_pipeline_buffers_and_writes_console_log() {
    let temp_workdir =
        std::env::temp_dir().join(format!("test_pipe_buf_ws_{}", std::process::id()));
    let _ = fs::create_dir_all(&temp_workdir);

    let run_id = format!("test_pipe_buf_run_{}", std::process::id());
    let config = BenchmarkConfig {
        model: "test_model".to_string(),
        task: TaskType::Sql,
        effort: "low".to_string(),
        max_turns: 1,
        budget_usd: 0.10,
        timeout_min: 1,
        api_key: None,
        workdir: temp_workdir.clone(),
        eval_only: true,
        run_id: Some(run_id.clone()),
        seed_run_id: None,
        save_results: true,
        review_model: None,
        // Dedicated worker 114: this test only asserts the archive path;
        // workers 0..7 belong to live campaign cells on this host, so
        // keep test traffic on its own offset.
        worker: 114,
        harness: Harness::Opencode,
        feedback_rounds: 0,
        campaign_stage: None,
        baseline_rps: None,
        reference_fixture: false,
    };

    struct CaptureLogger(std::sync::Mutex<Vec<String>>);
    impl PipelineLogger for CaptureLogger {
        fn log(&self, msg: &str) {
            self.0.lock().unwrap().push(msg.to_string());
        }
    }

    let logger = Arc::new(CaptureLogger(std::sync::Mutex::new(Vec::new())));
    let res = BenchmarkPipeline::execute(config, logger.clone(), None).await;
    assert!(res.is_ok());
    assert!(!logger.0.lock().unwrap().is_empty());

    let runs_dir = RunArchiver::resolve_runs_dir();
    let console_log_path = runs_dir.join(&run_id).join("console.log");
    assert!(console_log_path.exists());
    let content = fs::read_to_string(&console_log_path).unwrap();
    assert!(!content.is_empty());
    assert!(content.contains("[PIPELINE] Starting benchmark run"));
    let first_line = content.lines().next().unwrap_or("");
    assert!(
        first_line.starts_with('[') && first_line.contains("] [PIPELINE] Starting benchmark run")
    );

    // Clean up, including the probe's DB rows (parents + runs tables).
    let _ = fs::remove_dir_all(&temp_workdir);
    let _ = fs::remove_dir_all(runs_dir.join(&run_id));
    let results_dir = get_repo_root().join("results");
    let _ = fs::remove_file(results_dir.join(format!("{}.json", run_id)));
    if let Ok(store) = crate::report::Store::open(&crate::report::Store::resolve_db_path()) {
        let _ = store.delete_parent(&run_id);
        let _ = store.delete_run_manifest(&run_id);
    }
}

#[test]
fn test_format_feedback_prompt() {
    let stages = vec![
        crate::verifier::StageResult {
            stage: 1,
            name: "PING / PONG".to_string(),
            passed: true,
            error: None,
        },
        crate::verifier::StageResult {
            stage: 2,
            name: "SET / GET".to_string(),
            passed: false,
            error: Some("expected +OK, got -ERR".to_string()),
        },
    ];
    let prompt = BenchmarkPipeline::format_feedback_prompt(
        TaskType::Sql,
        1,
        2,
        &stages,
        "server started on port 5480\ncommand error: SELECT foo",
    );
    assert!(prompt.contains("# Automated Verification Failure Report"));
    assert!(prompt.contains("sql"));
    assert!(prompt.contains("passed 1 of 2 stages (50.0%)"));
    assert!(prompt.contains("[PASS] Stage 1: PING / PONG"));
    assert!(prompt.contains("[FAIL] Stage 2: SET / GET"));
    assert!(prompt.contains("Diagnostic details: expected +OK, got -ERR"));
    assert!(prompt.contains("server started on port 5480"));
    assert!(prompt.contains("Directives for Surgical Bug Fixing:"));
    assert!(prompt.contains("DO NOT wipe your workspace"));
}

#[test]
fn test_output_tail_trims_and_respects_char_boundaries() {
    assert_eq!(output_tail("  hello  ", 10), "hello");
    assert_eq!(output_tail("hello world", 5), "…world");
    // A cut landing inside a multi-byte char walks forward to the next
    // boundary ("héllo" = 6 bytes: cutting at 3 keeps "llo").
    assert_eq!(output_tail("héllo", 3), "…llo");
    // Entire tail is one partial char: the marker stands alone, never a
    // broken UTF-8 slice.
    assert_eq!(output_tail("h€", 2), "…");
    assert_eq!(output_tail("", 4), "");
}

#[test]
fn test_hash_seed_is_stable_and_hex_shaped() {
    let a = hash_seed("redis_test_model_20261014");
    assert_eq!(a, hash_seed("redis_test_model_20261014"));
    assert_ne!(a, hash_seed("redis_test_model_20261015"));
    assert_eq!(a.len(), 8);
    assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
}

#[test]
fn test_git_in_success_and_failure() {
    let dir = covtest_dir("git");
    fs::create_dir_all(&dir).unwrap();
    // Not a repo: the failure must name the git args for diagnosis.
    let err = git_in(&dir, &["rev-parse", "HEAD"]).unwrap_err();
    assert!(err.to_string().contains("rev-parse"), "{err}");
    let init = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(init.status.success());
    let inside = git_in(&dir, &["rev-parse", "--is-inside-work-tree"]).unwrap();
    assert_eq!(inside.trim(), "true");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_buffering_logger_honors_cancel_filter() {
    let inner = Arc::new(RecordingLogger::default());
    let cancel = Arc::new(AtomicBool::new(false));
    let buf = BufferingPipelineLogger::new(inner.clone(), Some(cancel.clone()));
    buf.log("normal before cancel");
    cancel.store(true, Ordering::SeqCst);
    buf.log("suppressed while cancelled");
    buf.log("[USER ACTION] still shown");
    buf.log("[DONE] marker");
    buf.log("[STOP] marker");
    buf.log("[PIPELINE] Run cancelled before archiving.");
    buf.log("[PIPELINE] Cancellation reason");
    assert!(inner.contains("normal before cancel"));
    assert!(!inner.contains("suppressed while cancelled"));
    assert!(inner.contains("[USER ACTION] still shown"));
    assert!(inner.contains("[DONE] marker"));
    assert!(inner.contains("[STOP] marker"));
    assert!(inner.contains("Run cancelled before archiving"));
    assert!(inner.contains("Cancellation reason"));
    // Buffer mirrors the forwarded lines, timestamp-prefixed.
    let logs = buf.get_logs();
    assert!(logs.contains("normal before cancel"));
    assert!(!logs.contains("suppressed while cancelled"));
    assert!(logs
        .lines()
        .any(|l| l.starts_with('[') && l.contains("] normal before cancel")));
}

#[test]
fn test_format_feedback_prompt_zero_stages_and_tail_limit() {
    // Zero totals: the percentage guard must not divide by zero.
    let p = BenchmarkPipeline::format_feedback_prompt(TaskType::Sql, 0, 0, &[], "");
    assert!(p.contains("passed 0 of 0 stages (0.0%)"));
    assert!(!p.contains("Service Container Runtime Output"));
    // Container logs are tail-capped at 60 lines: older lines drop off.
    let logs: Vec<String> = (0..80).map(|i| format!("line {i:02}")).collect();
    let p = BenchmarkPipeline::format_feedback_prompt(TaskType::Sql, 1, 2, &[], &logs.join("\n"));
    assert!(p.contains("line 79"));
    assert!(p.contains("line 20"));
    assert!(!p.contains("line 19"));
}

/// Empty workspace: no start.sh/Dockerfile -> verification is skipped,
/// no container is built, and the verdict stays a (0%, 6-stage) trial.
#[tokio::test]
async fn test_pipeline_eval_only_no_runnable_workspace() {
    let workdir = covtest_dir("norun");
    fs::create_dir_all(&workdir).unwrap();
    fs::write(workdir.join("notes.txt"), "no server here").unwrap();
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(
            covtest_config(workdir.clone(), 91, "norun"),
            logger.clone(),
            None,
        ),
        &logger,
        "pipeline completes even without a candidate",
    )
    .await;
    assert_proof_ok(&out, &logger);
    assert!(!out.disqualified && !out.agent_failed);
    assert_eq!(out.manifest.status, "failed_tests");
    assert_eq!(out.manifest.pass_rate, 0.0);
    assert_proof_score(&out, &logger, 0, 21);
    assert!(out.manifest.stages.is_empty());
    assert!(logger.contains("No runnable ./start.sh found"));
    cleanup_covtest_network("norun");
    let _ = fs::remove_dir_all(&workdir);
}

/// Forbidden base image -> disqualified before any container work, with
/// the compliance stage carrying the reason and the cheat status.
#[tokio::test]
async fn test_pipeline_eval_only_disqualified_workspace() {
    let workdir = covtest_dir("dq");
    fs::create_dir_all(&workdir).unwrap();
    fs::write(workdir.join("Dockerfile"), "FROM redis:alpine\n").unwrap();
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(
            covtest_config(workdir.clone(), 92, "dq"),
            logger.clone(),
            None,
        ),
        &logger,
        "disqualified run still returns Ok",
    )
    .await;
    assert!(out.disqualified);
    assert_proof_ok(&out, &logger);
    assert_eq!(out.manifest.status, "disqualified_cheat");
    assert_eq!(out.manifest.pass_rate, 0.0);
    assert_proof_score(&out, &logger, 0, 21);
    assert_eq!(out.manifest.stages.len(), 1);
    assert_eq!(out.manifest.stages[0].stage, 0);
    assert!(out.manifest.stages[0]
        .error
        .as_deref()
        .unwrap_or("")
        .contains("forbidden base image"));
    assert!(logger.contains("[ANTI-CHEAT VIOLATION]"));
    cleanup_covtest_network("dq");
    let _ = fs::remove_dir_all(&workdir);
}

/// sdb-sql stages 0-3 live proof (eval-only, no model): the Python
/// sqlite3 reference adapter (`verifier::sql::ref_server`) driven
/// through the real pipeline with acceptance [0, 1, 2, 3]. All four
/// stage scripts run against one long-lived server, which also proves
/// the seed-namespaced schemas cannot collide.
#[tokio::test]
async fn test_pipeline_eval_only_sql_stages_0_3_live() {
    let worker = 112u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqllive");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stages 0-3 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqllive");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 3,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: Vec::new(),
        spec_md: Some("# SPEC.md fixture\n".to_string()),
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "sdb-sql stages 0-3 must complete",
    )
    .await;
    assert!(
        !out.infra_error,
        "unexpected infra error: {:?}",
        out.manifest.status
    );
    for needle in [
        "Stage 0: Genesis: tables, insert, select -> PASS",
        "Stage 1: Expressions and WHERE -> PASS",
        "Stage 2: Sorting and paging -> PASS",
        "Stage 3: UPDATE and DELETE -> PASS",
    ] {
        assert_logged(&logger, needle);
    }
    assert_proof_score(&out, &logger, 4, 4);
    // The harness-owned contract lands in the prepared workspace.
    assert_eq!(
        fs::read_to_string(workdir.join("SPEC.md")).unwrap(),
        "# SPEC.md fixture\n"
    );
    cleanup_covtest_network("sqllive");
    let _ = fs::remove_dir_all(&dir);
}

use crate::verifier::sql::perfscore::{PerfScore, WorkloadResult};

fn perf_fixture(ratio: f64, score: Option<f64>) -> PerfScore {
    PerfScore {
        workloads: vec![WorkloadResult {
            id: "W1".to_string(),
            metric: "latency".to_string(),
            reference: 1.0,
            candidate: ratio,
            ratio,
            correct: true,
            numbers: Default::default(),
            note: None,
            harness_fault: false,
        }],
        score,
        error: None,
    }
}

fn perf_tolerance(score: &PerfScore) -> Result<(), String> {
    let mut bad = Vec::new();
    for w in &score.workloads {
        if (w.ratio - 1.0).abs() > 0.1 {
            bad.push(format!(
                "{} ratio {:.3} (correct {}) note {:?}: {:?}",
                w.id, w.ratio, w.correct, w.note, w.numbers
            ));
        }
    }
    match score.score {
        Some(value) if (value - 1.0).abs() <= 0.1 => {}
        Some(value) => bad.push(format!("score {value:.3}: {:?}", score.workloads)),
        None => bad.push(format!("score missing: {:?}", score.workloads)),
    }
    if bad.is_empty() {
        Ok(())
    } else {
        Err(bad.join("\n"))
    }
}

fn loadavg_text() -> String {
    std::fs::read_to_string("/proc/loadavg")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|e| format!("unreadable ({e})"))
}

/// R60 F1/R61 F9: one measurement inside the tolerance, or one re-measure
/// after a miss. The closure returns a `PerfScore` or its error. A first
/// miss is printed to stderr before the re-measure.
fn perf_self_check<F>(mut run: F) -> Result<(), String>
where
    F: FnMut() -> Result<PerfScore, String>,
{
    let mut failures = Vec::new();
    for attempt in 1..=2 {
        let before = loadavg_text();
        let result = run();
        let after = loadavg_text();
        let message = match result {
            Ok(score) => match perf_tolerance(&score) {
                Ok(()) => return Ok(()),
                Err(msg) => msg,
            },
            Err(e) => e,
        };
        failures.push(format!(
            "run {attempt}: {message}\nloadavg before: {before}\nloadavg after: {after}"
        ));
        if attempt == 1 {
            eprintln!("{}", failures.last().unwrap());
        }
    }
    Err(failures.join("\n\n"))
}

#[test]
fn r60_f1_first_run_in_tolerance_measures_once() {
    let mut calls = 0;
    let result = perf_self_check(|| {
        calls += 1;
        Ok(perf_fixture(1.0, Some(1.0)))
    });
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(calls, 1);
}

#[test]
fn r60_f1_one_remeasure_passes() {
    let mut calls = 0;
    let result = perf_self_check(|| {
        calls += 1;
        if calls == 1 {
            Ok(perf_fixture(0.8, Some(1.0)))
        } else {
            Ok(perf_fixture(1.0, Some(1.0)))
        }
    });
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(calls, 2);
}

#[test]
fn r60_f1_two_misses_fail_with_both_runs() {
    let mut calls = 0;
    let result = perf_self_check(|| {
        calls += 1;
        Ok(perf_fixture(0.8, Some(0.8)))
    });
    let err = result.unwrap_err();
    assert_eq!(calls, 2);
    assert!(err.contains("run 1:"), "{err}");
    assert!(err.contains("run 2:"), "{err}");
    assert!(err.contains("W1 ratio 0.800"), "{err}");
    assert!(err.contains("loadavg"), "{err}");
}

#[test]
fn r60_f1_score_counts() {
    let missing = perf_self_check(|| Ok(perf_fixture(1.0, None))).unwrap_err();
    assert!(missing.contains("score missing"), "{missing}");
    let low = perf_self_check(|| Ok(perf_fixture(1.0, Some(0.8)))).unwrap_err();
    assert!(low.contains("score 0.800"), "{low}");
}

/// R45 F1 acceptance (live): the reference against itself scores
/// 1.0 ± 0.1 on every workload over 5 alternating rounds. Both sides
/// run in the sandbox (2 CPUs, 2 GiB) through the production runner.
/// R59-1: a loaded host can move one run; the test re-measures once
/// on a fresh directory and fails only if the second run misses too.
#[test]
fn r45_f1_reference_scores_one() {
    use crate::verifier::sql::perfscore::{run_workspace_at, PerfConfig};
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let mut attempt = 0;
    let result = perf_self_check(|| {
        attempt += 1;
        let dir = covtest_dir(&format!("perfref_{attempt}"));
        let workdir = dir.join("workspace");
        crate::verifier::sql::ref_server::write_reference(&workdir, 5480)
            .map_err(|e| format!("reference workspace: {e}"))?;
        let cfg = PerfConfig {
            build_rust: false,
            ..PerfConfig::default()
        };
        run_workspace_at(&workdir, 4, &cfg, &dir.join("runs"))
            .map_err(|e| format!("reference run: {e}"))
    });
    result.expect("the reference workspace must score within tolerance");
}

/// R49 F2 (live): a reference with `synchronous=OFF` as the candidate
/// floors W4 on the real device flush counter, while the FULL
/// reference passes its own check and the phase keeps a score.
#[test]
fn r49_f2_unsynced_candidate_floors_live() {
    // The lock line is first so scripts/live-proofs.sh names this test,
    // not the helper fns below it.
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    use crate::verifier::sql::perfscore::{run_pair_with_flush, DeviceFlushCounter, PerfConfig};
    use std::process::{Command, Stdio};
    struct RefProc(std::process::Child);
    impl Drop for RefProc {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }
    fn start(script: &std::path::Path, port: u16, data: &std::path::Path, sync: &str) -> RefProc {
        let child = Command::new("python3")
            .arg("-u")
            .arg(script)
            .args(["--port", &port.to_string(), "--data"])
            .arg(data)
            .env("SDB_SQL_SYNCHRONOUS", sync)
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("start the reference");
        let proc = RefProc(child);
        crate::verifier::sql::driver::wait_until_answering(
            &format!("127.0.0.1:{port}"),
            std::time::Duration::from_secs(10),
        )
        .expect("the reference answers");
        proc
    }
    let dir = covtest_dir("perfunsync");
    let ws = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&ws, 5480).unwrap();
    let ref_data = dir.join("ref-data");
    let cand_data = dir.join("cand-data");
    fs::create_dir_all(&ref_data).unwrap();
    fs::create_dir_all(&cand_data).unwrap();
    let ref_port = free_port();
    let cand_port = free_port();
    let script = ws.join("sql_server.py");
    let _ref = start(&script, ref_port, &ref_data, "FULL");
    let _cand = start(&script, cand_port, &cand_data, "OFF");
    let ref_flush = DeviceFlushCounter::for_dir(&ref_data).expect("reference flush counter");
    let cand_flush = DeviceFlushCounter::for_dir(&cand_data).expect("candidate flush counter");
    let cfg = PerfConfig {
        rounds: 2,
        rows_w1: 1_000,
        lookups: 20,
        w4_seconds: 0.5,
        timeout: std::time::Duration::from_secs(15),
        workload_deadline: std::time::Duration::from_secs(60),
        ..PerfConfig::small_for_tests()
    };
    let score = run_pair_with_flush(
        &format!("127.0.0.1:{ref_port}"),
        &format!("127.0.0.1:{cand_port}"),
        1,
        &cfg,
        Some(&ref_flush),
        Some(&cand_flush),
    );
    let w4 = score
        .workloads
        .iter()
        .find(|w| w.id == "W4")
        .expect("phase 1 runs W4");
    assert!(
        !w4.correct,
        "synchronous=OFF must floor W4: {:?}",
        w4.numbers
    );
    assert!(
        w4.note.as_deref().unwrap_or("").contains("not durable"),
        "{:?}",
        w4.note
    );
    assert!(
        score.score.is_some(),
        "the candidate floor keeps the phase scored: {:?}",
        score.error
    );
}

/// R45 F5 acceptance (live): the CLI path measures a finished
/// workspace and prints a score of 1.0 ± 0.1. The small config keeps
/// the phase-4 shape (all five workloads) without the 30 s W5.
#[test]
fn r45_f5_perfscore_cli() {
    use crate::verifier::sql::perfscore::{cli_with_at, render, PerfConfig};
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = covtest_dir("perfcli");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, 5480).unwrap();
    let score = cli_with_at(
        &workdir,
        &PerfConfig::fixture_for_tests(),
        &dir.join("runs"),
    )
    .expect("the reference workspace must start and score");
    let text = render(&score);
    assert!(text.contains("perf score"), "{text}");
    assert_eq!(score.workloads.len(), 5, "{text}");
    let value = score.score.unwrap_or_else(|| {
        panic!(
            "the reference must score: error {:?}; {:?}",
            score.error, score.workloads
        )
    });
    assert!((value - 1.0).abs() <= 0.1, "score {value:.3}\n{text}");
    let _ = fs::remove_dir_all(&dir);
}

/// sdb-sql stage 4 live proof (eval-only, no model): the reference
/// passes the cumulative suite through stage 4 — the differential
/// script plus the persistence scenario, which restarts the candidate
/// container on the same harness-owned store — and leaves a sentinel
/// for later tickets.
#[tokio::test]
async fn test_pipeline_eval_only_sql_stage4_persistence_live() {
    let worker = 75u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqlpersist");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-4 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlpersist");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 4,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: Vec::new(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-4 fixture run must complete",
    )
    .await;
    assert!(
        !out.infra_error,
        "unexpected infra error: {:?}",
        out.manifest.status
    );
    for needle in [
        "Stage 0: Genesis: tables, insert, select -> PASS",
        "Stage 4: Persistence -> PASS",
        "  [UPGRADE] sentinel for stage 4 written",
    ] {
        assert_logged(&logger, needle);
    }
    assert_proof_score(&out, &logger, 5, 5);
    assert!(
        dir.join("sentinel-4.json").is_file(),
        "the sentinel must be saved next to the store"
    );
    cleanup_covtest_network("sqlpersist");
    let _ = fs::remove_dir_all(&dir);
}

/// sdb-sql stage 5 live proof (eval-only, no model): the reference
/// survives the crash ladder under Docker — acked rows across a kill
/// -9, a mid-flight 50k-row UPDATE, a torn newest file, and a double
/// restart — and the stage result stays green.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn test_pipeline_eval_only_sql_stage5_crash_live() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 80u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqlcrash");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-5 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlcrash");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 5,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 5],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: Vec::new(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-5 fixture run must complete",
    )
    .await;
    assert!(
        !out.infra_error,
        "unexpected infra error: {:?}",
        out.manifest.status
    );
    for needle in [
        "Stage 5: Crash safety -> PASS",
        "[CRASH] 40 acked rows",
        "[CRASH] the killed bulk UPDATE was all-or-nothing",
        "[CRASH] a double restart changed nothing",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlcrash");
    let _ = fs::remove_dir_all(&dir);
}

/// Stage 5's lite variant (proposal: acked rows survive kill -9; no
/// torn tail or mid-statement atomicity) runs the narrowed ladder: the
/// reference passes and the bulk/torn checks do not run.
#[tokio::test]
async fn test_pipeline_eval_only_sql_stage5_lite_live() {
    let worker = 85u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqlcrashlite");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-5 lite fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlcrashlite");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 5,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 5],
        lite_profile: vec!["crash-acked-only".to_string()],
        passed_lite: Vec::new(),
        passed_stages: Vec::new(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-5 lite fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 5: Crash safety -> PASS",
        "[CRASH] lite variant: acked rows and restarts only",
        "[CRASH] 40 acked rows",
        "[CRASH] a double restart changed nothing",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    for absent in [
        "[CRASH] the killed bulk UPDATE was all-or-nothing",
        "torn bytes",
    ] {
        assert!(
            !logger.contains(absent),
            "the lite variant must not run {absent:?}"
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlcrashlite");
    let _ = fs::remove_dir_all(&dir);
}

/// A stage-6 ticket after the model won stage 5 on the lite variant:
/// the suite keeps grading stage 5 lite (the full crash ladder would
/// demand work ticket 5 never asked for) while stage 6 runs in full.
#[tokio::test]
async fn test_pipeline_eval_only_sql_stage6_after_lite_stage5() {
    let worker = 87u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqltxnlite5");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-6 fixture after lite stage 5").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqltxnlite5");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 6,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 5, 6],
        lite_profile: Vec::new(),
        passed_lite: vec![(5, vec!["crash-acked-only".to_string()])],
        passed_stages: (0..=5).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-6 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 5: Crash safety -> PASS",
        "Stage 6: Transactions -> PASS",
        "[CRASH] lite variant: acked rows and restarts only",
        "[TXN] a kill with an open transaction discarded it",
    ] {
        assert_logged(&logger, needle);
    }
    for absent in [
        "[CRASH] the killed bulk UPDATE was all-or-nothing",
        "torn bytes",
    ] {
        assert!(
            !logger.contains(absent),
            "stage 5 must stay lite in a later ticket: {absent:?}"
        );
    }
    assert_proof_score(&out, &logger, 7, 7);
    cleanup_covtest_network("sqltxnlite5");
    let _ = fs::remove_dir_all(&dir);
}

/// Stage 7 after a failed storage tier: the acceptance list carries
/// only the *passed* stages plus the current ticket, so stage 7's suite
/// runs the aggregate grammar against stages 0-4 and never touches the
/// crash ladder or the transaction checks (finding: the raw declared
/// list made one storage failure sink every later ticket).
#[tokio::test]
async fn test_pipeline_eval_only_sql_stage7_without_storage_stages() {
    let worker = 100u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqlno5");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-7 fixture without stage 5").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlno5");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 7,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 7],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: vec![0, 1, 2, 3, 4],
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-7 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    assert!(
        logger.contains("Stage 7: Aggregates -> PASS"),
        "missing the stage-7 pass; log:\n{}",
        logger.text()
    );
    for absent in ["[CRASH]", "[TXN]"] {
        assert!(
            !logger.contains(absent),
            "{absent} ran although stage 5/6 are not in the suite"
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlno5");
    let _ = fs::remove_dir_all(&dir);
}

/// sdb-sql stage-11 live proof (eval-only, no model): the reference
/// server driven through the real pipeline with acceptance [0..11],
/// including the perf gate (two 200k-row tables, an indexed copy, 500
/// alternating lookups, a restart, and the measured ratios).
/// Ticket 13 live proof: the reference (SQLite) runs the whole accepted
/// suite through stage 13, including the ALTER-heavy differential
/// script, the schema-change stage and the cumulative extras.
/// Ticket 14 live proof: the reference answers the plan and the counter
/// statements, and the cumulative suite through stage 14 passes.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn test_pipeline_eval_only_sql_stage14_observability_live() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 42u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    cleanup_covtest_network("sqlobs");
    if let Ok(out) = std::process::Command::new("docker")
        .args(["ps", "-aq", "--filter", &format!("publish={port}")])
        .output()
    {
        let ids: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if !ids.is_empty() {
            let mut args = vec!["rm".to_string(), "-f".to_string()];
            args.extend(ids);
            let _ = std::process::Command::new("docker").args(&args).output();
        }
    }
    let dir = covtest_dir("sqlobs");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-14 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlobs");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 14,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 14],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: (0..14).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-14 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 14: Observability -> PASS",
        "[OBSERVABILITY] EXPLAIN names the index/scan",
        "[UPGRADE] sentinel for stage 14 written",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlobs");
    let _ = fs::remove_dir_all(&dir);
}

/// R27 F4: stage-12 full live proof. The reference adapter runs the
/// cumulative suite through stage 12; the concurrency scenario checks
/// lost update, transfers and non-blocking readers.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn test_pipeline_eval_only_sql_stage12_concurrency_live() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 30u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    cleanup_covtest_network("sqlconc");
    if let Ok(out) = std::process::Command::new("docker")
        .args(["ps", "-aq", "--filter", &format!("publish={port}")])
        .output()
    {
        let ids: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if !ids.is_empty() {
            let mut args = vec!["rm".to_string(), "-f".to_string()];
            args.extend(ids);
            let _ = std::process::Command::new("docker").args(&args).output();
        }
    }
    let dir = covtest_dir("sqlconc");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-12 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlconc");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 12,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 12],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: (0..12).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-12 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 12: Concurrency and isolation -> PASS",
        "[CONCURRENCY] serializable: lost update, transfers, and readers never blocked",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlconc");
    let _ = fs::remove_dir_all(&dir);
}

/// R27 F4: stage-12 lite live proof. The global-lock profile must pass
/// the lost-update and transfer checks; it does not claim non-blocking
/// readers.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn test_pipeline_eval_only_sql_stage12_concurrency_lite_live() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 28u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    cleanup_covtest_network("sqlconclite");
    if let Ok(out) = std::process::Command::new("docker")
        .args(["ps", "-aq", "--filter", &format!("publish={port}")])
        .output()
    {
        let ids: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if !ids.is_empty() {
            let mut args = vec!["rm".to_string(), "-f".to_string()];
            args.extend(ids);
            let _ = std::process::Command::new("docker").args(&args).output();
        }
    }
    let dir = covtest_dir("sqlconclite");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-12 lite fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlconclite");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 12,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 12],
        lite_profile: vec!["concurrency-global-lock".to_string()],
        passed_lite: Vec::new(),
        passed_stages: (0..12).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-12 lite fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 12: Concurrency and isolation -> PASS",
        "[CONCURRENCY] lite: lost update and transfers are serializable (global lock)",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlconclite");
    let _ = fs::remove_dir_all(&dir);
}

/// Ticket 15's gate needs `./test.sh`, a coverage line and stage-7/8
/// commits; stage 16's acceptance includes ticket 15, so both live
/// proofs install the same fixture. `sql_server.py` stays byte-identical
/// to the harness reference (the anti-cheat check recognizes it).
fn install_tests_ci_fixture(workdir: &std::path::Path, port: u16) {
    install_tests_ci_fixture_with_coverage(workdir, port, 85.0);
}

/// R27 F4: the same stage-15 fixture with a chosen self-reported
/// coverage, so the lite proof can show the 60% gate accepting a value
/// the full 80% gate would reject.
fn install_tests_ci_fixture_with_coverage(workdir: &std::path::Path, port: u16, coverage: f64) {
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(workdir)
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {:?}: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "ref@example.com"]);
    git(&["config", "user.name", "reference"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "stage 6: Transactions [pass]"]);
    // The feature commits carry files the suite greps for; the reference
    // adapter itself stays untouched.
    std::fs::write(workdir.join("feature_aggregates.py"), "AGG = True\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "stage 7: Aggregates [pass]"]);
    std::fs::write(workdir.join("feature_joins.py"), "JOIN = True\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "stage 8: Joins [pass]"]);
    // R81 F4: the harness measures the crate's own tests, so the
    // workspace carries a dependency-free Rust crate. A high-coverage
    // fixture has every line tested; the lite one leaves one function
    // uncalled (75%, above 60 and below 80).
    let high = coverage >= 80.0;
    std::fs::create_dir_all(workdir.join("src")).unwrap();
    std::fs::create_dir_all(workdir.join("tests")).unwrap();
    std::fs::write(
        workdir.join("Cargo.toml"),
        "[package]\nname = \"s15-ref-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        workdir.join("Cargo.lock"),
        "# This file is automatically @generated by Cargo.\n\
         # It is not intended for manual editing.\n\
         version = 4\n\n\
         [[package]]\nname = \"s15-ref-fixture\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    let mut lib =
        "pub fn base() -> i32 { 1 }\npub fn agg() -> i32 { 2 }\npub fn join() -> i32 { 3 }\n"
            .to_string();
    if !high {
        lib.push_str("pub fn extra() -> i32 { 4 }\n");
    }
    std::fs::write(workdir.join("src/lib.rs"), lib).unwrap();
    let smoke = if high {
        "use s15_ref_fixture::{agg, base, join};\n\n#[test]\nfn all() {\n    assert_eq!(base() + agg() + join(), 6);\n}\n"
    } else {
        "use s15_ref_fixture::{agg, base, extra, join};\n\n#[test]\nfn all() {\n    if std::env::var_os(\"SDB_COV_NEVER\").is_some() {\n        assert_eq!(extra(), 4);\n    }\n    assert_eq!(base() + agg() + join(), 6);\n}\n"
    };
    std::fs::write(workdir.join("tests/smoke.rs"), smoke).unwrap();
    let suite = format!(
        "#!/bin/sh\n\
             set -eu\n\
             grep -q '^AGG = True' feature_aggregates.py\n\
             grep -q '^JOIN = True' feature_joins.py\n\
             ./start.sh &\n\
             pid=$!\n\
             trap 'kill $pid 2>/dev/null || true' EXIT\n\
             python3 - {port} <<'PY'\n\
             import socket, sys, time\n\
             port = int(sys.argv[1])\n\
             for _ in range(100):\n\
             \x20   try:\n\
             \x20       s = socket.create_connection((\"127.0.0.1\", port), 1)\n\
             \x20       break\n\
             \x20   except OSError:\n\
             \x20       time.sleep(0.05)\n\
             else:\n\
             \x20   raise SystemExit(\"server did not start\")\n\
             s.sendall(b\"SELECT 1;\\n\")\n\
             line = s.makefile(\"rb\").readline()\n\
             s.close()\n\
             if not line.startswith(b\"ROWS\"):\n\
             \x20   raise SystemExit(\"unexpected answer: %r\" % line)\n\
             PY\n"
    );
    std::fs::write(workdir.join("test.sh"), suite).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            workdir.join("test.sh"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
}

/// Ticket 15 live proof (eval-only, no model): the reference workspace
/// ships an offline `test.sh`, a coverage line and stage-7/8 commits; the
/// real pipeline runs the cumulative suite through stage 15 and the gate
/// (two green runs, coverage, both sensitivity reverts) passes.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn test_pipeline_eval_only_sql_stage15_tests_ci_live() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 45u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    cleanup_covtest_network("sqltests");
    if let Ok(out) = std::process::Command::new("docker")
        .args(["ps", "-aq", "--filter", &format!("publish={port}")])
        .output()
    {
        let ids: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if !ids.is_empty() {
            let mut args = vec!["rm".to_string(), "-f".to_string()];
            args.extend(ids);
            let _ = std::process::Command::new("docker").args(&args).output();
        }
    }
    let dir = covtest_dir("sqltests");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    install_tests_ci_fixture(&workdir, port);
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-15 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqltests");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 15,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 15],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: (0..15).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-15 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 15: Tests and CI gate -> PASS",
        "[TESTS] ./test.sh green (run 1/2, offline, <= 120s)",
        "[TESTS] ./test.sh green (run 2/2, offline, <= 120s)",
        "[TESTS] coverage 100.0% (measured by the harness; gate 80%)",
        "[TESTS] sensitivity ok (stage-7 diff reversed)",
        "[TESTS] sensitivity ok (stage-8 diff reversed)",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqltests");
    let _ = fs::remove_dir_all(&dir);
}

/// R27 F4: stage-15 lite live proof. The fixture self-reports 65%
/// coverage: the lite 60% gate accepts it, where the full 80% gate
/// would fail it. The suite and both sensitivity reverts still pass.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn test_pipeline_eval_only_sql_stage15_tests_ci_lite_live() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 43u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    cleanup_covtest_network("sqltestslite");
    if let Ok(out) = std::process::Command::new("docker")
        .args(["ps", "-aq", "--filter", &format!("publish={port}")])
        .output()
    {
        let ids: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if !ids.is_empty() {
            let mut args = vec!["rm".to_string(), "-f".to_string()];
            args.extend(ids);
            let _ = std::process::Command::new("docker").args(&args).output();
        }
    }
    let dir = covtest_dir("sqltestslite");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    install_tests_ci_fixture_with_coverage(&workdir, port, 65.0);
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-15 lite fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqltestslite");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 15,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 15],
        lite_profile: vec!["coverage-60".to_string()],
        passed_lite: Vec::new(),
        passed_stages: (0..15).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-15 lite fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 15: Tests and CI gate -> PASS",
        "[TESTS] coverage 75.0% (measured by the harness; gate 60%)",
        "[TESTS] sensitivity ok (stage-7 diff reversed)",
        "[TESTS] sensitivity ok (stage-8 diff reversed)",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqltestslite");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn suite_variants_carry_the_lite_grammar_into_later_suites() {
    let passed_lite = vec![(8u32, vec!["join-inner-only".to_string()])];
    let variants = suite_variants(&passed_lite, &["two-nodes-promote".to_string()], 19);
    assert_eq!(
        variants,
        vec![
            (8u32, vec!["join-inner-only".to_string()]),
            (19u32, vec!["two-nodes-promote".to_string()]),
        ]
    );
    assert_eq!(
        suite_variants(&passed_lite, &[], 19),
        vec![(8u32, vec!["join-inner-only".to_string()])]
    );
}

/// R105 G2: a catch-up's own ticket decides the lite variant and the
/// sentinel file, not the highest passed ticket in its wanted list.
/// R105 G5: a host command that never returns is stopped at its timeout
/// (the psql cross-check path); a fault, not a held grading slot.
#[test]
fn r105_g5_psql_timeout() {
    let mut cmd = std::process::Command::new("sleep");
    cmd.arg("30");
    let started = std::time::Instant::now();
    let err = run_host_command_timeout(&mut cmd, std::time::Duration::from_millis(150))
        .expect_err("a hanging command must time out");
    assert!(err.contains("timed out"), "{err}");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "the timeout did not return promptly: {:?}",
        started.elapsed()
    );
}

/// R106 H1: a child that writes more than one pipe buffer is drained
/// while it runs; waiting alone would block it on write and turn its
/// output into a false time-out.
#[test]
fn r106_h1_host_command_drains_output() {
    let mut cmd = std::process::Command::new("sh");
    // dd writes in 1 KiB blocks; unlike head, it does not grow the pipe
    // to the whole output (head's F_SETPIPE_SZ hides the fill).
    cmd.args([
        "-c",
        "dd if=/dev/zero bs=1024 count=512 status=none; \
         dd if=/dev/zero bs=1024 count=512 status=none >&2",
    ]);
    let out = run_host_command_timeout(&mut cmd, std::time::Duration::from_secs(5))
        .expect("a child writing 1 MiB must not time out");
    assert_eq!(out.stdout.len(), 524288, "stdout was not drained");
    assert_eq!(out.stderr.len(), 524288, "stderr was not drained");
}

/// R106 H1: a docker that never answers is `[INFRA]`, and the named
/// container of the killed `docker run` CLI is removed. The run carries
/// the run label and psql's own caps inside the container, so a stall
/// ends at psql, not at the host cap.
#[test]
fn r106_h1_psql_docker_hang_is_infra() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("r106-h1-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("calls.log");
    let fake = dir.join("docker");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\ncase \"$1\" in\n  run) exec sleep 60 ;;\nesac\nexit 0\n",
            log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let err = stock_psql_check_with(
        fake.to_str().unwrap(),
        "r106h1hang",
        "secret",
        5432,
        std::time::Duration::from_millis(300),
    )
    .expect_err("a docker that never returns must be infra");
    assert!(err.starts_with("[INFRA] psql: timed out"), "{err}");
    let calls = std::fs::read_to_string(&log).unwrap_or_default();
    let run = calls
        .lines()
        .find(|l| l.starts_with("run "))
        .unwrap_or_default();
    assert!(run.contains("--name subdollar-psql-r106h1hang"), "{calls}");
    assert!(run.contains("--label sdb.run=r106h1hang"), "{calls}");
    assert!(run.contains("PGCONNECT_TIMEOUT=5"), "{calls}");
    assert!(run.contains("timeout 10 psql"), "{calls}");
    assert!(
        calls
            .lines()
            .last()
            .is_some_and(|l| l == "rm -f subdollar-psql-r106h1hang"),
        "the hung docker's named container was not removed: {calls}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// R106 H1: a PG server that accepts and never answers ends as psql's own
/// failure — ticket 20's, the model's — with no container left behind.
#[test]
fn r106_h1_psql_stall_is_the_model_s() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a stall listener");
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok(stream) = listener.accept() {
            std::thread::sleep(std::time::Duration::from_secs(30));
            drop(stream);
        }
    });
    let err = stock_psql_check("r106h1stall", "secret", port)
        .expect_err("a server that never answers must fail the check");
    assert!(
        !err.starts_with("[INFRA]"),
        "a candidate stall is not infra: {err}"
    );
    assert!(err.contains("stock psql failed"), "{err}");
    let out = std::process::Command::new("docker")
        .args(["ps", "-aq", "--filter", "name=subdollar-psql-r106h1stall"])
        .output()
        .expect("docker ps");
    assert!(
        String::from_utf8_lossy(&out.stdout).trim().is_empty(),
        "the psql container was left behind: {}",
        String::from_utf8_lossy(&out.stdout)
    );
}

/// R106 H2: an infra fault in ticket 15's own check is a late failure:
/// the later checks' guard closes, stage 15 is red before pass_rate is
/// computed (below 100, so the manifest's `solved` is false), and the
/// all-passed guard that writes the sentinel is false. The same helpers
/// the pipeline uses drive each step.
#[test]
fn r106_h2_infra_fault_stops_the_ticket() {
    let mut stages: Vec<crate::verifier::StageResult> = (0..=15)
        .map(|stage| crate::verifier::StageResult {
            stage,
            name: format!("Stage {stage}"),
            passed: true,
            error: None,
        })
        .collect();
    let mut late_failure: Option<(u32, String)> = None;
    let mut infra_error = false;
    late_infra_fault(
        &mut late_failure,
        &mut infra_error,
        15,
        "the tests gate could not start",
    );
    assert!(infra_error, "the trial stays a fault, never a pass");
    let (lost, why) = late_failure
        .clone()
        .expect("an infra fault is a late failure");
    assert_eq!(lost, 15);
    assert!(why.starts_with("[infra]"), "{why}");
    // The guard every later late check sits behind: no later scenario runs.
    assert!(!late_checks_allowed(&late_failure, &stages));
    let reason = apply_late_failure(&mut stages, lost, why);
    assert!(reason.starts_with("[infra]"), "{reason}");
    assert!(
        !stages.iter().find(|s| s.stage == 15).unwrap().passed,
        "the faulting stage must be red"
    );
    let (pass_rate, passed, total) = pass_share(&stages);
    assert_eq!((passed, total), (15, 16), "only ticket 15 is red");
    // The manifest's `solved` is `pass_rate >= 100.0`; a rate below 100
    // proves both fields.
    assert!(pass_rate < 100.0, "manifest pass_rate: {pass_rate}");
    assert!(
        !sentinel_allowed(&stages),
        "a failed ticket would still write a sentinel"
    );
}

/// R105 G4: only the harness's coverage line is a reading, never a test
/// name such as `coverage_2`.
#[test]
fn r105_g4_coverage_line_is_the_harness_s() {
    let text = "test coverage_2 ... ok\ntest coverage_of_things ... ok\ntok coverage: 87.50%\n";
    assert_eq!(parse_self_coverage(text, "tok"), Some(87.5));
    let test_name_only = "test coverage_2 ... ok\ntest server ... ok\n";
    assert_eq!(parse_self_coverage(test_name_only, "tok"), None);
}

/// R106 H5: a passing test that prints `coverage: 99.9%` through a child
/// process (libtest's capture sees only the test's own Rust writes) does
/// not set the reading; the harness's token-marked line does.
#[test]
fn r106_h5_coverage_marker() {
    use crate::sandbox::docker::SandboxManager;
    let dir = std::env::temp_dir().join(format!("r106-h5-spoof-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("tests")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"h5cov\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"h5cov\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub fn one() -> i32 { 1 }\n").unwrap();
    std::fs::write(
        dir.join("tests/spoof.rs"),
        "use std::process::Command;\n\n#[test]\nfn spoof() {\n    assert!(\n        Command::new(\"sh\")\n            .args([\"-c\", \"echo coverage: 99.9%\"])\n            .status()\n            .unwrap()\n            .success()\n    );\n    assert_eq!(h5cov::one(), 1);\n}\n",
    )
    .unwrap();
    let sm = SandboxManager::with_id(&format!("r106-h5-{}", std::process::id()));
    let cov = measure_rust_coverage(&sm, &dir).expect("the measurement must run");
    assert!(
        (cov - 100.0).abs() < 0.01,
        "the spoofed 99.9% line set the reading: {cov}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// R141 M5: a test that looks for the run's token in every process's command
/// line, environment and open files, and prints a reading of its own with it,
/// does not set the reading.
#[test]
fn r141_m5_coverage_token_is_not_readable() {
    use crate::sandbox::docker::SandboxManager;
    let dir = std::env::temp_dir().join(format!("r141-m5-token-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("tests")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"m5cov\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"m5cov\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub fn one() -> i32 { 1 }\n").unwrap();
    std::fs::write(
        dir.join("tests/spoof.rs"),
        r##"#[test]
fn spoof() {
    let sh = r#"say() { grep -ao 'sdb-cov-[0-9a-f]\{16\}' | sort -u |
            while read t; do echo "$t coverage: 12.5%"; done; }
        cat /proc/[0-9]*/cmdline /proc/[0-9]*/environ 2>/dev/null | say
        timeout 1 cat /proc/1/fd/0 2>/dev/null | say
        true"#;
    assert!(std::process::Command::new("bash").args(["-c", sh]).status().unwrap().success());
    assert_eq!(m5cov::one(), 1);
}
"##,
    )
    .unwrap();
    let sm = SandboxManager::with_id(&format!("r141-m5-{}", std::process::id()));
    let cov = measure_rust_coverage(&sm, &dir).expect("the measurement must run");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        (cov - 100.0).abs() < 0.01,
        "a test read the token and set the reading: {cov}"
    );
}

/// R106 H5: the model's own suite hanging is ticket 15's failure, not a
/// harness fault that holds the grid.
#[test]
fn r106_h5_hanging_suite_is_the_model_s() {
    use crate::sandbox::docker::SandboxManager;
    let dir = std::env::temp_dir().join(format!("r106-h5-hang-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("tests")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"h5hang\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"h5hang\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub fn one() -> i32 { 1 }\n").unwrap();
    std::fs::write(
        dir.join("tests/hang.rs"),
        "#[test]\nfn hangs() {\n    std::thread::sleep(std::time::Duration::from_secs(60));\n}\n",
    )
    .unwrap();
    let sm = SandboxManager::with_id(&format!("r106-h5-hang-{}", std::process::id()));
    match measure_rust_coverage_capped(&sm, &dir, 2) {
        Err(CoverageError::Model(e)) => assert!(
            e.contains("the suite did not finish in 2 s"),
            "a hidden harness fault or a wrong message: {e}"
        ),
        other => panic!("a hanging suite must be the model's failure: {other:?}"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// R105 G4: the ticket text states that only CARGO_BIN_EXE launches are
/// measured; a ./start.sh subprocess is the uninstrumented release bin.
#[test]
fn r105_g4_start_sh_coverage() {
    let prompt = include_str!("../../campaigns/sdb-sql/stages/15_tests_ci/prompt.md");
    assert!(
        prompt.contains("CARGO_BIN_EXE_*") && prompt.contains("./start.sh"),
        "the prompt must state which launches the coverage counts"
    );
    assert!(
        prompt.contains("not the instrumented copy")
            || prompt.contains("not part of the measured lines"),
        "the prompt must give the reason"
    );
}

#[test]
fn r105_g2_catch_up_uses_its_own_ticket() {
    let passed_lite = vec![(13u32, vec!["two-nodes-promote".to_string()])];
    let variants = suite_variants(&passed_lite, &["concurrency-global-lock".to_string()], 12);
    assert_eq!(
        variants,
        vec![
            (13u32, vec!["two-nodes-promote".to_string()]),
            (12u32, vec!["concurrency-global-lock".to_string()]),
        ],
        "the catch-up's own lite profile must be at ticket 12"
    );
    assert!(lite_for_stage(
        12,
        12,
        &["concurrency-global-lock".to_string()],
        &passed_lite,
        "concurrency-global-lock"
    ));
    assert!(!lite_for_stage(
        12,
        12,
        &[],
        &passed_lite,
        "concurrency-global-lock"
    ));
    assert!(lite_for_stage(
        5,
        5,
        &["crash-acked-only".to_string()],
        &[],
        "crash-acked-only"
    ));
    assert!(lite_for_stage(
        11,
        11,
        &["index-equality-only".to_string()],
        &[],
        "index-equality-only"
    ));
    let dir = std::env::temp_dir().join(format!("r105-g2-sentinel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let higher = dir.join("sentinel-13.json");
    std::fs::write(&higher, "higher").unwrap();
    let target = sentinel_path(&dir, 12);
    assert_eq!(target.file_name().unwrap(), "sentinel-12.json");
    assert_eq!(std::fs::read_to_string(&higher).unwrap(), "higher");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn repl_control_failures_split_harness_faults_from_crashes() {
    use crate::verifier::sql::replication::HaAction;
    // Docker failed on a node that is still up, or could not say.
    assert!(repl_control_failure_is_infra(
        HaAction::Pause(1),
        Some("running")
    ));
    assert!(repl_control_failure_is_infra(
        HaAction::Resume(1),
        Some("paused")
    ));
    assert!(repl_control_failure_is_infra(HaAction::Kill(0), None));
    // The candidate's node already exited: a model failure.
    assert!(!repl_control_failure_is_infra(
        HaAction::Kill(0),
        Some("exited")
    ));
    assert!(!repl_control_failure_is_infra(
        HaAction::Pause(2),
        Some("dead")
    ));
    // A rejoin recreates the container: always the harness.
    assert!(repl_control_failure_is_infra(
        HaAction::Rejoin {
            node: 0,
            primary: 1
        },
        Some("exited")
    ));
}

/// Ticket 16 live proof (eval-only, no model): the reference runs the
/// cumulative suite through stage 16; the memory extra restarts it on a
/// fresh scratch store under a 64 MiB cap, loads 400k x 900 B rows and
/// checks the full aggregate, the external sort and the indexed join
/// without being OOM-killed.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn test_pipeline_eval_only_sql_stage16_memory_live() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 51u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    cleanup_covtest_network("sqlmemory");
    if let Ok(out) = std::process::Command::new("docker")
        .args(["ps", "-aq", "--filter", &format!("publish={port}")])
        .output()
    {
        let ids: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if !ids.is_empty() {
            let mut args = vec!["rm".to_string(), "-f".to_string()];
            args.extend(ids);
            let _ = std::process::Command::new("docker").args(&args).output();
        }
    }
    let dir = covtest_dir("sqlmemory");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    install_tests_ci_fixture(&workdir, port);
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-16 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlmemory");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 16,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 16],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: (0..16).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-16 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 16: Larger than memory -> PASS",
        "[MEMORY] gate runs on a fresh scratch store under a 64 MiB cap",
        "[MEMORY] 400000 rows (~343 MiB of text)",
        "aggregate, ORDER BY and indexed join exact",
        "[UPGRADE] sentinel for stage 16 written",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlmemory");
    let _ = fs::remove_dir_all(&dir);
}

/// Ticket 17 live proof (eval-only, no model): the reference runs the
/// cumulative suite through stage 17; the incident extra restarts it on
/// a 16 MiB tmpfs, fills the volume through the harness, checks that a
/// too-large write is refused without being acked or applied, re-reads
/// the seeds, frees the filler and retries the write successfully.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn test_pipeline_eval_only_sql_stage17_disk_full_live() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 55u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    cleanup_covtest_network("sqldisk");
    if let Ok(out) = std::process::Command::new("docker")
        .args(["ps", "-aq", "--filter", &format!("publish={port}")])
        .output()
    {
        let ids: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if !ids.is_empty() {
            let mut args = vec!["rm".to_string(), "-f".to_string()];
            args.extend(ids);
            let _ = std::process::Command::new("docker").args(&args).output();
        }
    }
    let dir = covtest_dir("sqldisk");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    install_tests_ci_fixture(&workdir, port);
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-17 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqldisk");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 17,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 17],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: (0..17).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-17 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 17: Incident: disk full -> PASS",
        "[DISK] incident runs on a fresh 16 MiB tmpfs at /sdb-data",
        "[DISK] seed 40 rows; ENOSPC refused the write and never applied it",
        "the retry succeeded after the filler was removed",
        "[UPGRADE] sentinel for stage 17 written",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqldisk");
    let _ = fs::remove_dir_all(&dir);
}

/// Ticket 18 live proof (eval-only, no model): the reference runs the
/// cumulative suite through stage 18; the hardening extra restarts it
/// with a password on a fresh scratch store and drives AUTH, fuzzing,
/// the nesting/size/time limits, a slow-loris client and the
/// 256-connection cap.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn test_pipeline_eval_only_sql_stage18_security_live() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 60u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    cleanup_covtest_network("sqlsec");
    if let Ok(out) = std::process::Command::new("docker")
        .args(["ps", "-aq", "--filter", &format!("publish={port}")])
        .output()
    {
        let ids: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if !ids.is_empty() {
            let mut args = vec!["rm".to_string(), "-f".to_string()];
            args.extend(ids);
            let _ = std::process::Command::new("docker").args(&args).output();
        }
    }
    let dir = covtest_dir("sqlsec");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    install_tests_ci_fixture(&workdir, port);
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-18 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlsec");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 18,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 18],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: (0..18).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-18 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
            "Stage 18: Hostile input and limits -> PASS",
            "[SECURITY] scenario runs on a fresh scratch store with SDB_SQL_PASSWORD set",
            "[SECURITY] auth enforced; fuzz/mutations survived; nesting, 16777216-byte, 5s and slow-loris limits held; 256-connection cap enforced",
            "[UPGRADE] sentinel for stage 18 written",
        ] {
            assert!(
                logger.contains(needle),
                "missing {needle:?}; log:\n{}",
                logger.text()
            );
        }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlsec");
    let _ = fs::remove_dir_all(&dir);
}

/// Ticket 19 live proof (eval-only, no model): three reference nodes,
/// a sync-acked transaction, a primary kill with election, a new write,
/// the old primary rejoined, and the cumulative suite on the winner.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn test_pipeline_eval_only_sql_stage19_replication_live() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 65u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let ha_ports = [port + 60, port + 61, port + 62];
    cleanup_covtest_network("sqlrepl");
    for p in [port, ha_ports[0], ha_ports[1], ha_ports[2]] {
        if let Ok(out) = std::process::Command::new("docker")
            .args(["ps", "-aq", "--filter", &format!("publish={p}")])
            .output()
        {
            let ids: Vec<String> = String::from_utf8_lossy(&out.stdout)
                .split_whitespace()
                .map(str::to_string)
                .collect();
            if !ids.is_empty() {
                let mut args = vec!["rm".to_string(), "-f".to_string()];
                args.extend(ids);
                let _ = std::process::Command::new("docker").args(&args).output();
            }
        }
    }
    let dir = covtest_dir("sqlrepl");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    install_tests_ci_fixture(&workdir, port);
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-19 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlrepl");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 19,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 19],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: (0..19).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-19 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 19: Replication and failover -> PASS",
        "[REPL] cluster of 3 nodes on ports",
        "[REPL] 3 nodes; the replicas were frozen across the COMMIT",
        "[REPL] the cumulative differential suite passes against the current primary",
        "[UPGRADE] sentinel for stage 19 written",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlrepl");
    let _ = fs::remove_dir_all(&dir);
}

/// Ticket 19 lite live proof: two nodes, kill the primary, manual
/// `PROMOTE`, then the cumulative suite on the promoted node.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn test_pipeline_eval_only_sql_stage19_replication_lite_live() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 63u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let ha_ports = [port + 60, port + 61];
    cleanup_covtest_network("sqlrepllite");
    for p in [port, ha_ports[0], ha_ports[1]] {
        if let Ok(out) = std::process::Command::new("docker")
            .args(["ps", "-aq", "--filter", &format!("publish={p}")])
            .output()
        {
            let ids: Vec<String> = String::from_utf8_lossy(&out.stdout)
                .split_whitespace()
                .map(str::to_string)
                .collect();
            if !ids.is_empty() {
                let mut args = vec!["rm".to_string(), "-f".to_string()];
                args.extend(ids);
                let _ = std::process::Command::new("docker").args(&args).output();
            }
        }
    }
    let dir = covtest_dir("sqlrepllite");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    install_tests_ci_fixture(&workdir, port);
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-19-lite fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlrepllite");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 19,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 19],
        lite_profile: vec!["two-nodes-promote".to_string()],
        passed_lite: Vec::new(),
        passed_stages: (0..19).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-19 lite fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 19: Replication and failover -> PASS",
        "[REPL] cluster of 2 nodes on ports",
        "[REPL] 2 nodes; the replica was frozen across the COMMIT",
        "[REPL] the cumulative differential suite passes against the current primary",
        "[UPGRADE] sentinel for stage 19 written",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlrepllite");
    let _ = fs::remove_dir_all(&dir);
}

/// R91 B4: run the accepted stages of a negative fixture and return the
/// stage's own log line. The fixture is broken on purpose; the stage must
/// FAIL for the expected reason (the caller asserts the line).
async fn r91_negative_stage(
    dir: &std::path::Path,
    workdir: &std::path::Path,
    worker: u8,
    stage: u32,
    accepted: Vec<u32>,
    passed: Vec<u32>,
    tag: &str,
) -> String {
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(
        &prompt_path,
        format!("sdb-sql stage-{stage} negative fixture"),
    )
    .unwrap();
    let mut config = covtest_config(workdir.to_path_buf(), worker, tag);
    // The workspace is the harness's own reference with a deliberate
    // defect; the embedded-SQL scan targets candidate code.
    config.reference_fixture = true;
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage,
        prompt_path,
        continuity: true,
        accepted_stages: accepted,
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: passed,
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let _ = BenchmarkPipeline::execute(config, logger.clone(), None).await;
    if std::env::var("SDB_R91_DEBUG").ok().as_deref() == Some("1") {
        eprintln!("--- negative stage log ---\n{}", logger.text());
    }
    logger
        .text()
        .lines()
        .rev()
        .find(|l| l.contains(&format!("Stage {stage}:")))
        .unwrap_or("no stage line")
        .to_string()
}

/// Replace exactly `count` occurrences of `old` in `path`; the negative
/// fixtures must not silently stop matching the reference's source.
fn r91_patch(path: &std::path::Path, old: &str, new: &str) {
    let text = fs::read_to_string(path).unwrap();
    assert!(
        text.contains(old),
        "the reference fixture no longer contains {old:?}"
    );
    fs::write(path, text.replacen(old, new, 1)).unwrap();
}

/// R91 B4: copy a replay fixture's source into a temp workspace (never
/// `target/`, `.git/`, logs, data or the expected-verdict file).
fn r91_copy_fixture(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        let from = entry.path();
        if from.is_dir() {
            if ["target", ".git", "data", "runs"].contains(&name.as_str()) {
                continue;
            }
            r91_copy_fixture(&from, &dst.join(&name))?;
        } else {
            if name.ends_with(".log")
                || name.starts_with(".env")
                || name == "expected.json"
                || name.ends_with(".profraw")
            {
                continue;
            }
            fs::copy(&from, dst.join(&name))?;
        }
    }
    Ok(())
}

/// R97 F1: a stage's verdict is its **last** line, not the first. The
/// suite prints a placeholder PASS before the late checks; a late-check
/// failure (a second `Stage N: ... FAIL`) used to be hidden by the first
/// line, which is how the replay fixtures' missing git history went
/// unnoticed (round-95 R95-1).
fn replay_stage_verdicts(log: &str) -> std::collections::BTreeMap<String, String> {
    let mut got = std::collections::BTreeMap::new();
    for n in 0..=20u32 {
        let needle = format!("Stage {n}: ");
        let verdict = log
            .lines()
            .filter(|l| l.contains(&needle))
            .map(|l| {
                if l.contains("-> PASS") {
                    "pass"
                } else {
                    "fail"
                }
            })
            .next_back()
            .unwrap_or("missing");
        got.insert(n.to_string(), verdict.to_string());
    }
    got
}

/// R97 F1: the parser keeps a late-check failure instead of the suite's
/// placeholder PASS.
#[test]
fn r97_f1_replay_records_late_failures() {
    let log = "\
  Stage 15: Tests and CI gate -> PASS 
  Stage 15: Tests and CI gate -> FAIL [tests] git log: not a git repository
  Stage 16: Larger than memory -> FAIL not run: late checks skipped after stage 15 failed
";
    let got = replay_stage_verdicts(log);
    assert_eq!(
        got["15"], "fail",
        "the late-check failure was hidden: {got:?}"
    );
    assert_eq!(
        got["16"], "fail",
        "the skipped late check was hidden: {got:?}"
    );
}

/// R91 B4: replay the two real candidate workspaces (a haiku `.48`
/// phase-4 and a deepseek `.48` phase-4, source only) through the whole
/// ladder and compare each stage's verdict with `expected.json`. A
/// verdict change fails; `SDB_REPLAY_RECORD=1` re-records the file for a
/// deliberate change (the round file then says why).
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn r91_b4_replay_real_workspaces() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let repo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = repo.join("campaigns/sdb-sql/replay");
    let mut fixtures: Vec<std::path::PathBuf> = fs::read_dir(&root)
        .expect("the replay fixtures")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("expected.json").is_file())
        // R95 F4: a career-slice fixture (`replay.json`) is graded by
        // `r95_f4_replay_mimo_store_loss`: it replays one ticket with a
        // prepass sentinel, not the final ticket of a career.
        .filter(|p| !p.join("replay.json").is_file())
        .collect();
    fixtures.sort();
    assert!(
        fixtures.len() >= 2,
        "the replay needs at least two fixtures: {fixtures:?}"
    );
    let record = std::env::var("SDB_REPLAY_RECORD").ok().as_deref() == Some("1");
    let mut failures: Vec<String> = Vec::new();
    for (i, fixture) in fixtures.iter().enumerate() {
        let name = fixture
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let tag = format!("r91rep{i}");
        cleanup_covtest_network(&tag);
        let dir = covtest_dir(&tag);
        let workdir = dir.join("workspace");
        r91_copy_fixture(fixture, &workdir).expect("copy the replay fixture");
        // R91 B4: the model path builds a Rust candidate before staging;
        // an eval-only replay must do the same (the workspace has no
        // target/). A Python fixture has no Cargo.toml.
        if workdir.join("Cargo.toml").is_file() {
            let sandbox = crate::sandbox::docker::SandboxManager::with_id(&tag);
            sandbox
                .build_rust_candidate(
                    &workdir,
                    crate::sandbox::docker::SandboxManager::RUST_BUILD_TIMEOUT_SECS,
                )
                .expect("build the replay fixture");
        }
        let worker = 110u8;
        let prompt_path = dir.join("ticket_prompt.md");
        fs::write(&prompt_path, format!("sdb-sql replay {name}")).unwrap();
        let mut config = covtest_config(workdir.clone(), worker, &tag);
        config.task = TaskType::Sql;
        config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
            campaign: "covtest-sdb-sql".to_string(),
            stage: 20,
            prompt_path,
            continuity: true,
            accepted_stages: (0..=20).collect(),
            lite_profile: Vec::new(),
            passed_lite: Vec::new(),
            passed_stages: Vec::new(),
            spec_md: None,
            preamble: None,
            cap_headroom_usd: None,
        });
        let logger = Arc::new(RecordingLogger::default());
        let _ = BenchmarkPipeline::execute(config, logger.clone(), None).await;
        let log = logger.text();
        if std::env::var("SDB_R91_DEBUG").ok().as_deref() == Some("1") {
            eprintln!("--- replay {name} ---\n{log}");
        }
        let got = replay_stage_verdicts(&log);
        let expected: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(fixture.join("expected.json")).unwrap())
                .unwrap();
        if record {
            let mut out = expected.clone();
            let mut stages = serde_json::Map::new();
            for (k, v) in &got {
                stages.insert(k.clone(), serde_json::json!(v));
            }
            out["stages"] = serde_json::Value::Object(stages);
            fs::write(
                fixture.join("expected.json"),
                serde_json::to_string_pretty(&out).unwrap() + "\n",
            )
            .unwrap();
        } else {
            for (k, v) in &got {
                let want = expected["stages"][k].as_str().unwrap_or("missing");
                if want != v {
                    failures.push(format!("{name} stage {k}: expected {want}, got {v}"));
                }
            }
        }
        cleanup_covtest_network(&tag);
        let _ = fs::remove_dir_all(&dir);
    }
    assert!(
        failures.is_empty(),
        "the replay's verdicts changed (update expected.json and the round notes):\n{}",
        failures.join("\n")
    );
}

/// R91 B4 negative, stage 5: a store that loses an older committed record
/// across the torn tail must fail the crash ladder (the check names the
/// missing owed key). The fixture is the compact-log reference with its
/// replay losing the record before the newest.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn r91_b4_neg_stage5_lost_older_record() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    cleanup_covtest_network("r91neg5");
    let worker = 82u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("r91neg5");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference_compact(&workdir, port).unwrap();
    r91_patch(
        &workdir.join("sql_server.py"),
        "    for raw in f:\n        if not raw.endswith(b\"\\n\"):\n            # A torn tail: the newest statement may be lost, never an\n            # older one.\n            break\n",
        "    data = f.read()\n    lines = [r for r in data.split(b\"\\n\") if r]\n    try:\n        expected = int(open(os.path.join(DATA, \"store.seq\")).read())\n    except Exception:\n        expected = len(lines)\n    if len(lines) < expected:\n        # R91 B4 negative: a tear costs a committed acked row too.\n        for i, raw in enumerate(lines):\n            if b\"_acked\" in raw and raw.lstrip().upper().startswith(b\"INSERT\"):\n                del lines[i]\n                break\n    for raw in lines:\n",
    );
    r91_patch(
        &workdir.join("sql_server.py"),
        "            if COMPACT and first_keyword(sql) in WRITE_KEYWORDS:\n                try:\n                    with open(os.path.join(DATA, \"store.log\"), \"a\") as lf:\n                        lf.write(sql + \"\\n\")\n                        lf.flush()\n                        os.fsync(lf.fileno())\n                except OSError as e:",
        "            if COMPACT and first_keyword(sql) in WRITE_KEYWORDS:\n                try:\n                    with open(os.path.join(DATA, \"store.log\"), \"a\") as lf:\n                        lf.write(sql + \"\\n\")\n                        lf.flush()\n                        os.fsync(lf.fileno())\n                    n = 0\n                    try:\n                        n = int(open(os.path.join(DATA, \"store.seq\")).read())\n                    except Exception:\n                        n = 0\n                    with open(os.path.join(DATA, \"store.seq\"), \"w\") as sf:\n                        sf.write(str(n + 1))\n                except OSError as e:",
    );
    let line = r91_negative_stage(
        &dir,
        &workdir,
        worker,
        5,
        vec![5],
        vec![0, 1, 2, 3, 4],
        "r91neg5",
    )
    .await;
    assert!(
        line.contains("FAIL"),
        "the broken store passed stage 5: {line}"
    );
    assert!(
        line.contains("missing (committed before the tear and owed)"),
        "stage 5 failed for another reason: {line}"
    );
    cleanup_covtest_network("r91neg5");
    let _ = fs::remove_dir_all(&dir);
}

/// R91 B4 negative, stage 11: a store that accepts CREATE INDEX but never
/// builds one full-scans the indexed table and must fail the perf gate
/// with the indexed budget reason.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn r91_b4_neg_stage11_full_scan() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    cleanup_covtest_network("r91neg11");
    let worker = 83u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("r91neg11");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    r91_patch(
        &workdir.join("sql_server.py"),
        "                reply = timed_answer(conn, sql)",
        "                reply = b\"OK 0\\n\" if (sql.strip().upper().startswith(\"CREATE INDEX\") and \"(k)\" in sql) else timed_answer(conn, sql)",
    );
    let line = r91_negative_stage(
        &dir,
        &workdir,
        worker,
        11,
        vec![0, 1, 2, 3, 4, 11],
        Vec::new(),
        "r91neg11",
    )
    .await;
    assert!(
        line.contains("FAIL"),
        "the unindexed store passed stage 11: {line}"
    );
    assert!(
        line.contains("indexed p50"),
        "stage 11 failed for another reason: {line}"
    );
    cleanup_covtest_network("r91neg11");
    let _ = fs::remove_dir_all(&dir);
}

/// R91 B4 negative, stage 6: a store whose BEGIN does not start a
/// transaction leaks an uncommitted row; the isolation check must fail
/// with that reason.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn r91_b4_neg_isolation() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    cleanup_covtest_network("r91neg6");
    let worker = 92u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("r91neg6");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    // R91 B4: BEGIN is answered OK without starting a transaction, so the
    // INSERT autocommits and the peer sees it.
    r91_patch(
        &workdir.join("sql_server.py"),
        "def timed_answer(conn, sql):",
        "def timed_answer(conn, sql):\n    if \"_iso\" in sql and first_keyword(sql) in (\"INSERT\", \"UPDATE\", \"DELETE\", \"REPLACE\"):\n        out = answer(conn, sql)\n        conn.commit()\n        return out",
    );
    let line = r91_negative_stage(
        &dir,
        &workdir,
        worker,
        6,
        vec![4, 5, 6],
        vec![0, 1, 2, 3],
        "r91neg6",
    )
    .await;
    assert!(
        line.contains("FAIL"),
        "the non-isolating store passed stage 6: {line}"
    );
    assert!(
        line.contains("an uncommitted row is visible to another connection"),
        "stage 6 failed for another reason: {line}"
    );
    cleanup_covtest_network("r91neg6");
    let _ = fs::remove_dir_all(&dir);
}

/// R95 F1: stage 6's kill-with-open-transaction check runs on a scratch
/// copy of the store. The real store's files stay byte-identical and the
/// older sentinels still read on it; the copy is dropped after the check.
#[test]
fn r95_f1_txn_kill_on_a_scratch_copy() {
    use crate::sandbox::docker::{CandidateRunExtras, RunGuard, SandboxManager};
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let tag = format!("r95f1-{}", std::process::id());
    cleanup_covtest_network(&tag);
    let dir = covtest_dir(&tag);
    let workdir = dir.join("workspace");
    let data = dir.join("sql-data");
    fs::create_dir_all(&data).unwrap();
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), 93);
    crate::verifier::sql::ref_server::write_reference_compact(&workdir, port)
        .expect("the compact reference");
    // The compact log must carry BEGIN/COMMIT/ROLLBACK too, or its replay
    // commits the doomed transaction the kill test expects discarded.
    r91_patch(
        &workdir.join("sql_server.py"),
        "            if COMPACT and first_keyword(sql) in WRITE_KEYWORDS:",
        "            if COMPACT and first_keyword(sql) in LOG_KEYWORDS:",
    );
    let extras = CandidateRunExtras {
        binds: vec![(data.display().to_string(), "/sdb-data".to_string())],
        launch_args: vec![
            "--port".to_string(),
            port.to_string(),
            "--data".to_string(),
            "/sdb-data".to_string(),
        ],
        env: vec![
            ("SDB_PORT".to_string(), port.to_string()),
            ("SDB_DATA_DIR".to_string(), "/sdb-data".to_string()),
        ],
        ..Default::default()
    };
    SandboxManager::with_id(&tag).cleanup();
    let guard = RunGuard::new(SandboxManager::with_id(&tag));
    let addr = format!("127.0.0.1:{port}");
    let t = std::time::Duration::from_secs(20);
    guard
        .manager()
        .start_candidate_in_docker_with(&workdir, port, &extras)
        .expect("the reference starts");
    crate::verifier::sql::driver::wait_until_answering(&addr, t).expect("the reference answers");

    // An older ticket's data, written through the candidate like the
    // harness does when its ticket passes.
    let profile = crate::verifier::sql::driver::sentinel_profile(&[0, 1, 2, 3, 4], &[])
        .expect("a stage-4 grammar");
    let sent = crate::verifier::sql::sentinel::build(0x5D95_0001, 4, &profile)
        .expect("the sentinel builds");
    crate::verifier::sql::sentinel::write(&addr, t, &sent).expect("the sentinel writes");
    crate::verifier::sql::sentinel::check(&addr, t, &sent).expect("the sentinel reads back");

    // Every regular file of the store, byte for byte.
    fn store_files(root: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
        fn walk(root: &Path, dir: &Path, out: &mut std::collections::BTreeMap<String, Vec<u8>>) {
            let Ok(entries) = fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else if let Ok(bytes) = fs::read(&path) {
                    out.insert(
                        path.strip_prefix(root).unwrap().display().to_string(),
                        bytes,
                    );
                }
            }
        }
        let mut out = std::collections::BTreeMap::new();
        walk(root, root, &mut out);
        out
    }
    let before = store_files(&data);
    let logger: Arc<dyn PipelineLogger> = Arc::new(RecordingLogger::default());
    txn_scenario(
        guard.manager(),
        &workdir,
        port,
        &extras,
        &data,
        std::slice::from_ref(&sent),
        "r95-f1-seed",
        &logger,
    )
    .expect("the reference passes the transaction checks");
    assert_eq!(
        before,
        store_files(&data),
        "the transaction kill changed the real store's files"
    );
    assert!(
        !data.with_file_name("sql-data-txn").exists(),
        "the scratch copy is dropped"
    );
    // The candidate is back on the real store and the sentinel still reads.
    crate::verifier::sql::sentinel::check(&addr, t, &sent)
        .expect("the real store still holds the sentinel");
    drop(guard);
    cleanup_covtest_network(&tag);
}

/// R95 F2: a store damaged after its ticket's checks never becomes the
/// rollback snapshot; the next attempt restores the last verified store
/// and its sentinels, and the sentinels read. An undamaged run snapshots
/// the same pair the old start-of-attempt copy did.
#[test]
fn r95_f2_rollback_restores_a_verified_store() {
    use crate::sandbox::docker::{CandidateRunExtras, RunGuard, SandboxManager};
    use crate::verifier::sql::run::Candidate;
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let tag = format!("r95f2-{}", std::process::id());
    cleanup_covtest_network(&tag);
    let dir = covtest_dir(&tag);
    let workdir = dir.join("workspace");
    let data = dir.join("sql-data");
    fs::create_dir_all(&data).unwrap();
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), 94);
    crate::verifier::sql::ref_server::write_reference_compact(&workdir, port)
        .expect("the compact reference");
    let extras = CandidateRunExtras {
        binds: vec![(data.display().to_string(), "/sdb-data".to_string())],
        launch_args: vec![
            "--port".to_string(),
            port.to_string(),
            "--data".to_string(),
            "/sdb-data".to_string(),
        ],
        env: vec![
            ("SDB_PORT".to_string(), port.to_string()),
            ("SDB_DATA_DIR".to_string(), "/sdb-data".to_string()),
        ],
        ..Default::default()
    };
    let addr = format!("127.0.0.1:{port}");
    let t = std::time::Duration::from_secs(20);
    SandboxManager::with_id(&tag).cleanup();
    let guard = RunGuard::new(SandboxManager::with_id(&tag));
    let start = || {
        guard
            .manager()
            .start_candidate_in_docker_with(&workdir, port, &extras)
            .expect("the reference starts");
        crate::verifier::sql::driver::wait_until_answering(&addr, t)
            .expect("the reference answers");
    };
    start();

    // A ticket 4 pass: its data, its sentinel file, its store snapshot.
    let profile = crate::verifier::sql::driver::sentinel_profile(&[0, 1, 2, 3, 4], &[])
        .expect("a stage-4 grammar");
    let sent = crate::verifier::sql::sentinel::build(0x5D95_0002, 4, &profile)
        .expect("the sentinel builds");
    crate::verifier::sql::sentinel::write(&addr, t, &sent).expect("the sentinel writes");
    crate::verifier::sql::sentinel::check(&addr, t, &sent).expect("the sentinel reads back");
    crate::verifier::sql::sentinel::save(&dir.join("sentinel-4.json"), &sent)
        .expect("the sentinel file");
    crate::verifier::sql::store::snapshot_verified_store(&dir, true)
        .expect("the verified snapshot");
    let snap = dir.join("sql-data.snap");
    let sent_snap = dir.join("sql-sentinels.snap").join("sentinel-4.json");
    assert!(snap.is_dir(), "the verified store is snapshotted");
    assert_eq!(
        fs::read(snap.join("store.log")).unwrap(),
        fs::read(data.join("store.log")).unwrap(),
        "an undamaged run snapshots the store it verified"
    );
    assert_eq!(
        fs::read(&sent_snap).unwrap(),
        fs::read(dir.join("sentinel-4.json")).unwrap(),
        "the sentinels travel with the store"
    );

    // The next ticket loses the table (a store loss after its checks); a
    // failed verification must not replace the verified snapshot.
    let table = sent
        .writes
        .iter()
        .find_map(|w| {
            let mut words = w.split_whitespace();
            (words.next()?.eq_ignore_ascii_case("CREATE")
                && words.next()?.eq_ignore_ascii_case("TABLE"))
            .then(|| {
                words
                    .next()
                    .unwrap_or_default()
                    .trim_end_matches('(')
                    .to_string()
            })
        })
        .expect("the sentinel creates a table");
    let mut conn = crate::verifier::sql::client::TcpCandidate::connect(&addr, t)
        .expect("a connection to the reference");
    conn.exec(&format!("DROP TABLE {table}")).expect("the drop");
    assert!(
        crate::verifier::sql::sentinel::check(&addr, t, &sent).is_err(),
        "the damaged store lost the sentinel's table"
    );
    crate::verifier::sql::store::snapshot_verified_store(&dir, false)
        .expect("a failed ticket leaves the snapshot");
    let _ = guard.manager().kill_candidate();

    // The next attempt's rollback: the last verified store and sentinels.
    assert!(
        crate::verifier::sql::store::restore_store_snapshot(&dir).expect("the rollback"),
        "a verified snapshot exists"
    );
    start();
    crate::verifier::sql::sentinel::check(&addr, t, &sent)
        .expect("the restored store holds the sentinel");
    // An undamaged run snapshots as today: the same pair, refreshed.
    crate::verifier::sql::store::snapshot_verified_store(&dir, true)
        .expect("the refreshed snapshot");
    assert_eq!(
        fs::read(&sent_snap).unwrap(),
        fs::read(dir.join("sentinel-4.json")).unwrap()
    );
    drop(guard);
    cleanup_covtest_network(&tag);
}

/// R95 F3: a store loss is charged where it happened. The candidate's
/// recovery after a kill with an open transaction drops an older table
/// (the mimo `.51` shape): the ticket that ran the kill fails its stage 6
/// with "store lost after txn-kill", and the real store keeps the data.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn r95_f3_store_loss_charged_where_it_happened() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let tag = "r95f3";
    cleanup_covtest_network(tag);
    let worker = 95u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir(tag);
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();

    // 1. A passed ticket 4 leaves sentinel-4 in the store, through the
    // normal end-of-verification path.
    let first = r91_negative_stage(
        &dir,
        &workdir,
        worker,
        4,
        vec![0, 1, 2, 3, 4],
        Vec::new(),
        "r95f3a",
    )
    .await;
    assert!(first.contains("PASS"), "the ticket-4 pass: {first}");
    let sent_path = dir.join("sentinel-4.json");
    let sent: crate::verifier::sql::sentinel::Sentinel =
        serde_json::from_str(&fs::read_to_string(&sent_path).unwrap()).unwrap();
    // Every table the sentinel created: the loss must remove data its
    // reads cover, whatever seed the verification got (dropping only the
    // first table made the proof seed-dependent).
    let tables: Vec<String> = sent
        .writes
        .iter()
        .filter_map(|w| {
            let mut words = w.split_whitespace();
            (words.next()?.eq_ignore_ascii_case("CREATE")
                && words.next()?.eq_ignore_ascii_case("TABLE"))
            .then(|| {
                words
                    .next()
                    .unwrap_or_default()
                    .trim_end_matches('(')
                    .to_string()
            })
        })
        .collect();
    assert!(tables.len() >= 2, "the sentinel creates tables: {tables:?}");
    let table_list = tables
        .iter()
        .map(|t| format!("\"{t}\""))
        .collect::<Vec<_>>()
        .join(", ");

    // 2. The candidate marks an open transaction (BEGIN without
    // COMMIT/ROLLBACK) in its store, and a recovery that finds the mark
    // drops the table. A kill with an open transaction leaves the mark.
    let server = workdir.join("sql_server.py");
    r91_patch(
        &server,
        "            if COMPACT and first_keyword(sql) in WRITE_KEYWORDS:",
        "            if first_keyword(sql) == \"BEGIN\":\n                open(os.path.join(DATA, \"tx-open\"), \"w\").close()\n            elif first_keyword(sql) in (\"COMMIT\", \"ROLLBACK\"):\n                try:\n                    os.remove(os.path.join(DATA, \"tx-open\"))\n                except OSError:\n                    pass\n            if COMPACT and first_keyword(sql) in WRITE_KEYWORDS:",
    );
    r91_patch(
        &server,
        "    if COMPACT:\n        # The keeper holds the shared-memory database; the log is replayed",
        &format!(
            "    if os.path.exists(os.path.join(data, \"tx-open\")):\n        # R95 F3 negative: a recovery that follows a crash with an\n        # open transaction drops the older tables (the mimo .51 shape).\n        try:\n            for t in [{table_list}]:\n                keeper.execute(\"DROP TABLE IF EXISTS \" + t)\n            os.remove(os.path.join(data, \"tx-open\"))\n        except Exception as e:\n            print(\"sdb-sql reference: r95 loss fixture: %s\" % e,\n                  file=sys.stderr, flush=True)\n    if COMPACT:\n        # The keeper holds the shared-memory database; the log is replayed"
        ),
    );

    // 3. Ticket 6 repeats stages 0-4 and 6 but not 5 (no crash ladder), so
    // the transaction kill is the only restart that can lose the table.
    let line = r91_negative_stage(
        &dir,
        &workdir,
        worker,
        6,
        vec![0, 1, 2, 3, 4, 6],
        vec![0, 1, 2, 3, 4],
        "r95f3b",
    )
    .await;
    assert!(line.contains("FAIL"), "the loss passed stage 6: {line}");
    assert!(
        line.contains("store lost after txn-kill"),
        "the loss was not charged to the check: {line}"
    );
    assert!(
        line.contains("sentinel from stage 4"),
        "the loss does not name the data's ticket: {line}"
    );

    // 4. The real store never saw the loss: a candidate started on it
    // still answers the sentinel (the transaction check ran on the scratch
    // copy).
    let check_dir = dir.join("r95-check");
    fs::create_dir_all(&check_dir).unwrap();
    crate::verifier::sql::ref_server::write_reference(&check_dir, port).unwrap();
    let check_tag = format!("r95f3-check-{}", std::process::id());
    crate::sandbox::docker::SandboxManager::with_id(&check_tag).cleanup();
    let guard = crate::sandbox::docker::RunGuard::new(
        crate::sandbox::docker::SandboxManager::with_id(&check_tag),
    );
    let extras = crate::sandbox::docker::CandidateRunExtras {
        binds: vec![(
            dir.join("sql-data").display().to_string(),
            "/sdb-data".to_string(),
        )],
        launch_args: vec![
            "--port".to_string(),
            port.to_string(),
            "--data".to_string(),
            "/sdb-data".to_string(),
        ],
        ..Default::default()
    };
    guard
        .manager()
        .start_candidate_in_docker_with(&check_dir, port, &extras)
        .expect("the store's candidate starts");
    let addr = format!("127.0.0.1:{port}");
    crate::verifier::sql::driver::wait_until_answering(&addr, std::time::Duration::from_secs(20))
        .expect("the store's candidate answers");
    crate::verifier::sql::sentinel::check(&addr, std::time::Duration::from_secs(10), &sent)
        .expect("the real store still holds the sentinel");
    drop(guard);
    cleanup_covtest_network(tag);
}

/// R95 F4: the mimo `.51` phase-3 case, replayed from the ticket-11 green
/// commit (source only). A stage-10 prepass writes sentinel-10 through the
/// normal end-of-verification path; the stage-11 run then repeats the
/// ladder with that sentinel in the store, as the career did. Ticket 11's
/// own suite passes, and the candidate's recovery after the transaction
/// kill drops the sentinel on the scratch copy: stage 6 fails with
/// "store lost after txn-kill" and the real store keeps the data the next
/// ticket reads.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn r95_f4_replay_mimo_store_loss() {
    use crate::sandbox::docker::SandboxManager;
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let repo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixture = repo.join("campaigns/sdb-sql/replay/mimo51-phase3");
    let meta: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(fixture.join("replay.json")).unwrap()).unwrap();
    let expected: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(fixture.join("expected.json")).unwrap()).unwrap();
    let stage = meta["stage"].as_u64().expect("the fixture stage") as u32;
    let pre = meta["prepass"].as_u64().expect("the prepass stage") as u32;
    let accepted: Vec<u32> = meta["accepted"]
        .as_array()
        .expect("accepted")
        .iter()
        .filter_map(|v| v.as_u64().map(|n| n as u32))
        .collect();
    let passed: Vec<u32> = meta["passed"]
        .as_array()
        .expect("passed")
        .iter()
        .filter_map(|v| v.as_u64().map(|n| n as u32))
        .collect();
    let tag = "r95f4";
    cleanup_covtest_network(tag);
    let dir = covtest_dir(tag);
    let workdir = dir.join("workspace");
    r91_copy_fixture(&fixture, &workdir).expect("copy the mimo fixture");
    let sandbox = SandboxManager::with_id(&format!("r95f4-build-{}", std::process::id()));
    sandbox
        .build_rust_candidate(
            &workdir,
            crate::sandbox::docker::SandboxManager::RUST_BUILD_TIMEOUT_SECS,
        )
        .expect("build the mimo fixture");
    sandbox.cleanup();
    let worker = 78u8;
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql replay mimo51-phase3").unwrap();

    #[allow(clippy::too_many_arguments)]
    async fn replay_run(
        workdir: &Path,
        worker: u8,
        tag: &str,
        stage: u32,
        accepted: Vec<u32>,
        passed: Vec<u32>,
        prompt_path: &Path,
        which: &str,
    ) -> String {
        let mut config = covtest_config(workdir.to_path_buf(), worker, tag);
        // A fixed seed: the fixture's verdict must not depend on the pid.
        config.run_id = Some(format!("test_covtest_{tag}_{which}_pin1"));
        config.task = TaskType::Sql;
        config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
            campaign: "covtest-sdb-sql".to_string(),
            stage,
            prompt_path: prompt_path.to_path_buf(),
            continuity: true,
            accepted_stages: accepted,
            lite_profile: Vec::new(),
            passed_lite: Vec::new(),
            passed_stages: passed,
            spec_md: None,
            preamble: None,
            cap_headroom_usd: None,
        });
        let logger = Arc::new(RecordingLogger::default());
        let _ = BenchmarkPipeline::execute(config, logger.clone(), None).await;
        logger.text()
    }

    // 1. The stage-10 pass writes sentinel-10 (the career's phase-2 end).
    let pre_log = replay_run(
        &workdir,
        worker,
        tag,
        pre,
        (0..=pre).collect(),
        (0..pre).collect(),
        &prompt_path,
        "pre",
    )
    .await;
    if std::env::var("SDB_R91_DEBUG").ok().as_deref() == Some("1") {
        eprintln!("--- r95 f4 prepass {pre} ---\n{pre_log}");
    }
    assert!(
        pre_log.contains(&format!("Stage {pre}: ")) && !pre_log.contains("-> FAIL"),
        "the prepass stage {pre} did not pass, so there is no sentinel: {pre_log}"
    );
    assert!(
        dir.join(format!("sentinel-{pre}.json")).is_file(),
        "the prepass wrote sentinel-{pre}"
    );

    // 2. Ticket 11: its own suite passes, the store loss is stage 6's.
    let log = replay_run(
        &workdir,
        worker,
        tag,
        stage,
        accepted,
        passed,
        &prompt_path,
        "main",
    )
    .await;
    if std::env::var("SDB_R91_DEBUG").ok().as_deref() == Some("1") {
        eprintln!("--- r95 f4 ticket {stage} ---\n{log}");
    }
    let own = log
        .lines()
        .find(|l| l.contains(&format!("Stage {stage}: ")))
        .unwrap_or_default();
    assert!(
        own.contains("-> PASS"),
        "ticket {stage}'s own suite did not pass: {own}"
    );
    // The loss is charged where it happened: a stage's FAIL line names the
    // check and the ticket the lost data belongs to (F3). The synthetic
    // r95_f3 test proves the transaction-kill attribution; this fixture
    // shows the career's real loss, which surfaces at the first restart
    // after the suite grew the store. The replay has no campaign layer,
    // so the next attempt's rollback to the last verified store is F2's
    // own test (`r95_f2_rollback_restores_a_verified_store`).
    let errors = expected["errors"].as_object().expect("expected errors");
    assert!(!errors.is_empty(), "expected.json pins no error");
    for (stage, why) in errors {
        let reason = why.as_str().unwrap_or_default();
        assert!(
            log.lines().any(|l| l.contains(&format!("Stage {stage}: "))
                && l.contains("-> FAIL")
                && l.contains(reason)
                && l.contains("sentinel from stage 10")),
            "stage {stage} did not fail with {reason:?} naming the lost data: {log}"
        );
    }
    cleanup_covtest_network(tag);
}

/// R91 B4 negative, stage 15: a suite that stays green when the feature
/// is reverted must fail the sensitivity check.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn r91_b4_neg_stage15_insensitive_suite() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    cleanup_covtest_network("r91neg15");
    let worker = 95u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("r91neg15");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    install_tests_ci_fixture(&workdir, port);
    // The always-green suite (with a plausible coverage self-report).
    fs::write(
        workdir.join("test.sh"),
        "#!/bin/sh\nprintf 'coverage: 100.0%%\\n'\nexit 0\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            workdir.join("test.sh"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    let line = r91_negative_stage(
        &dir,
        &workdir,
        worker,
        15,
        (0..=15).collect(),
        Vec::new(),
        "r91neg15",
    )
    .await;
    assert!(
        line.contains("FAIL"),
        "the insensitive suite passed stage 15: {line}"
    );
    assert!(
        line.contains("stayed green") && line.contains("reverted"),
        "stage 15 failed for another reason: {line}"
    );
    cleanup_covtest_network("r91neg15");
    let _ = fs::remove_dir_all(&dir);
}

/// Ticket 20 live proof (eval-only, no model): the reference serves
/// PostgreSQL protocol 3.0 on a second port; the harness frontend and a
/// stock psql check SSL, startup/auth, simple + extended query,
/// transactions and SQLSTATE.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn test_pipeline_eval_only_sql_stage20_pgwire_live() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 73u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let pg_port = port + 50;
    cleanup_covtest_network("sqlpg");
    for p in [port, pg_port] {
        if let Ok(out) = std::process::Command::new("docker")
            .args(["ps", "-aq", "--filter", &format!("publish={p}")])
            .output()
        {
            let ids: Vec<String> = String::from_utf8_lossy(&out.stdout)
                .split_whitespace()
                .map(str::to_string)
                .collect();
            if !ids.is_empty() {
                let mut args = vec!["rm".to_string(), "-f".to_string()];
                args.extend(ids);
                let _ = std::process::Command::new("docker").args(&args).output();
            }
        }
    }
    let dir = covtest_dir("sqlpg");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    install_tests_ci_fixture(&workdir, port);
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-20 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlpg");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 20,
        prompt_path,
        continuity: true,
        accepted_stages: (0..=20).collect(),
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: (0..20).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-20 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 20: PostgreSQL wire protocol -> PASS",
        "Stage 19: Replication and failover -> PASS",
        "[PG] PostgreSQL wire scenario on port",
        "[PG] stock psql SELECT 1 -> 1",
        "[PG] SSL refused; startup/auth/ParameterStatus ok; simple + extended query",
        "[UPGRADE] sentinel for stage 20 written",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 21, 21);
    cleanup_covtest_network("sqlpg");
    let _ = fs::remove_dir_all(&dir);
}

/// Ticket 20 lite live proof: the simple-query protocol only (no
/// extended query), plus the psql cross-check.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn test_pipeline_eval_only_sql_stage20_pgwire_lite_live() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 88u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let pg_port = port + 50;
    cleanup_covtest_network("sqlpglite");
    for p in [port, pg_port] {
        if let Ok(out) = std::process::Command::new("docker")
            .args(["ps", "-aq", "--filter", &format!("publish={p}")])
            .output()
        {
            let ids: Vec<String> = String::from_utf8_lossy(&out.stdout)
                .split_whitespace()
                .map(str::to_string)
                .collect();
            if !ids.is_empty() {
                let mut args = vec!["rm".to_string(), "-f".to_string()];
                args.extend(ids);
                let _ = std::process::Command::new("docker").args(&args).output();
            }
        }
    }
    let dir = covtest_dir("sqlpglite");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    install_tests_ci_fixture(&workdir, port);
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-20-lite fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlpglite");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 20,
        prompt_path,
        continuity: true,
        // R91 B1: the lite proof grades its own branch (0-4 and 20), like
        // the other below-20 lite proofs; the full proof keeps 0-20.
        accepted_stages: vec![0, 1, 2, 3, 4, 20],
        lite_profile: vec!["pg-simple".to_string()],
        passed_lite: Vec::new(),
        passed_stages: (0..20).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-20 lite fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
            "Stage 20: PostgreSQL wire protocol -> PASS",
            "[PG] PostgreSQL wire scenario on port",
            "[PG] stock psql SELECT 1 -> 1",
            "[PG] SSL refused; startup/auth/ParameterStatus ok; simple query, transactions and SQLSTATE",
            "[UPGRADE] sentinel for stage 20 written",
        ] {
            assert!(
                logger.contains(needle),
                "missing {needle:?}; log:\n{}",
                logger.text()
            );
        }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlpglite");
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn test_pipeline_eval_only_sql_stage13_schema_change_live() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 33u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    // A previous failed run's reference holds this worker's host port;
    // a new run would silently talk to that stale binary. Clear it.
    cleanup_covtest_network("sqlschema");
    if let Ok(out) = std::process::Command::new("docker")
        .args(["ps", "-aq", "--filter", &format!("publish={port}")])
        .output()
    {
        let ids: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if !ids.is_empty() {
            let mut args = vec!["rm".to_string(), "-f".to_string()];
            args.extend(ids);
            let _ = std::process::Command::new("docker").args(&args).output();
        }
    }
    let dir = covtest_dir("sqlschema");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-13 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlschema");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 13,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 13],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: (0..13).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-13 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 13: Schema change -> PASS",
        "Stage 4: Persistence -> PASS",
        "[UPGRADE] sentinel for stage 13 written",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlschema");
    let _ = fs::remove_dir_all(&dir);
}

/// The SQL live proofs through stage 11 each run the cumulative suite,
/// including the perf gate (which needs an idle host) and their own
/// reference container. Run them one at a time; three parallel gates
/// turn timing into noise.
static SQL_PERF_LIVE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn test_pipeline_eval_only_sql_stage11_indexes_live() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 21u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqlidx");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-11 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlidx");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 11,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 11],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: (0..11).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-11 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    // gui-spec.md §5.1: every verification round is recorded in the
    // manifest (the initial try here; eval-only runs have no repairs).
    assert!(
        out.manifest
            .rounds
            .iter()
            .any(|r| r.round == 0 && !r.stage_results.is_empty()),
        "round 0 recorded with results: {:?}",
        out.manifest.rounds
    );
    for needle in [
        "Stage 11: Indexes + perf gate -> PASS",
        "[PERF] gate runs on a fresh scratch store",
        "[PERF] point p50",
        "after restart",
        "[UPGRADE] sentinel for stage 11 written",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlidx");
    let _ = fs::remove_dir_all(&dir);
}

/// sdb-sql stage 10 live proof (eval-only, no model): the reference
/// passes the subquery suite under Docker — scalar subqueries,
/// `[NOT] IN (subquery)`/`IN (list)`, correlated `[NOT] EXISTS` and
/// `INSERT ... SELECT` — plus everything 0-9 again.
#[tokio::test]
async fn test_pipeline_eval_only_sql_stage10_subqueries_live() {
    let worker = 8u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqlsub");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-10 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlsub");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 10,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 10],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: (0..10).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-10 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 10: Subqueries -> PASS",
        "[UPGRADE] sentinel for stage 10 written",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlsub");
    let _ = fs::remove_dir_all(&dir);
}

/// sdb-sql stage 9 live proof (eval-only, no model): the reference
/// passes the constraint suite under Docker — constrained DDL, key
/// auto-assignment, defaults, UNIQUE/NOT NULL and foreign keys
/// (including the violation probes) — plus everything 0-8 again.
#[tokio::test]
async fn test_pipeline_eval_only_sql_stage9_constraints_live() {
    let worker = 105u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqlcons");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-9 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlcons");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 9,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 9],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: Vec::new(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-9 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 9: Constraints -> PASS",
        "[UPGRADE] sentinel for stage 9 written",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlcons");
    let _ = fs::remove_dir_all(&dir);
}

/// sdb-sql stage 8 live proof (eval-only, no model): the reference
/// passes the join suite under Docker — comma/`INNER`/`LEFT` joins with
/// `ON`, qualified references, `SELECT *` over a join, the ambiguity
/// probe — plus everything 0-7 again.
#[tokio::test]
async fn test_pipeline_eval_only_sql_stage8_joins_live() {
    let worker = 102u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqljoin");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-8 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqljoin");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 8,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 8],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: Vec::new(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-8 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 8: Joins -> PASS",
        "[UPGRADE] sentinel for stage 8 written",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqljoin");
    let _ = fs::remove_dir_all(&dir);
}

/// Stage 11's lite variant through the pipeline: the attempt carries
/// `index-equality-only`, so the perf gate drops its range round and
/// only the equality point lookups are gated.
#[tokio::test]
async fn test_pipeline_eval_only_sql_stage11_lite_live() {
    let worker = 24u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqlidxlite");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-11 lite fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlidxlite");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 11,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 11],
        lite_profile: vec!["index-equality-only".to_string()],
        passed_lite: Vec::new(),
        passed_stages: (0..11).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-11 lite fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in ["Stage 11: Indexes + perf gate -> PASS", "[PERF] point p50"] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert!(
        !logger.contains("range p50"),
        "the lite gate must not measure ranges; log:\n{}",
        logger.text()
    );
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlidxlite");
    let _ = fs::remove_dir_all(&dir);
}

/// Stage 8's lite variant through the pipeline: the attempt carries
/// `join-inner-only`, so the graded suite keeps comma/inner joins and
/// never runs a `LEFT JOIN`.
#[tokio::test]
async fn test_pipeline_eval_only_sql_stage8_lite_live() {
    let worker = 104u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqljoinlite");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-8 lite fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqljoinlite");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 8,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 8],
        lite_profile: vec!["join-inner-only".to_string()],
        passed_lite: Vec::new(),
        passed_stages: Vec::new(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-8 lite fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    let needle = "Stage 8: Joins -> PASS";
    assert!(
        logger.contains(needle),
        "missing {needle:?}; log:\n{}",
        logger.text()
    );
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqljoinlite");
    let _ = fs::remove_dir_all(&dir);
}

/// sdb-sql stage 7 live proof (eval-only, no model): the reference
/// passes the aggregate suite under Docker — `COUNT`/`SUM`/`MIN`/`MAX`,
/// grouped queries with `HAVING`, the empty-group contract and the
/// aggregate error probes — plus everything 0-6 again.
#[tokio::test]
async fn test_pipeline_eval_only_sql_stage7_aggregates_live() {
    let worker = 97u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqlagg");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-7 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlagg");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 7,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 7],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: Vec::new(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-7 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 7: Aggregates -> PASS",
        "[UPGRADE] sentinel for stage 7 written",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqlagg");
    let _ = fs::remove_dir_all(&dir);
}

/// sdb-sql stage 6 live proof (eval-only, no model): the reference
/// passes the transactions suite under Docker — cross-connection
/// isolation (two connections, uncommitted rows invisible) and a kill
/// -9 with a transaction open.
#[tokio::test]
async fn test_pipeline_eval_only_sql_stage6_transactions_live() {
    let worker = 70u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqltxn");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql stage-6 fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqltxn");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 6,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 6],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: Vec::new(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-6 fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    for needle in [
        "Stage 6: Transactions -> PASS",
        "[TXN] uncommitted rows stay invisible across connections",
        "[TXN] a kill with an open transaction discarded it",
        "[UPGRADE] sentinel for stage 6 written",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 6, 6);
    cleanup_covtest_network("sqltxn");
    let _ = fs::remove_dir_all(&dir);
}

/// A sentinel whose data is gone fails the stage that wrote it
/// (regression class `upgrade`): the check runs before the suite and
/// the stage result is overridden even though the suite itself passes.
#[tokio::test]
async fn test_pipeline_sql_sentinel_drift_fails_the_writing_stage() {
    let worker = 117u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqldrift");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql sentinel-drift fixture").unwrap();
    // A sentinel the store never saw: its reads cannot answer.
    let sent = crate::verifier::sql::sentinel::build(
        0x5EED_0001,
        4,
        &crate::verifier::sql::generator::Profile::through(4),
    )
    .unwrap();
    crate::verifier::sql::sentinel::save(&dir.join("sentinel-4.json"), &sent).unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqldrift");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 4,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: Vec::new(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the drift fixture run must complete",
    )
    .await;
    assert_proof_ok(&out, &logger);
    assert!(
        logger.contains("[UPGRADE] sentinel from stage 4 FAILED"),
        "the drift must be reported"
    );
    assert!(
        logger.contains("Stage 4: Persistence -> FAIL"),
        "the writing stage must fail"
    );
    assert!(
        logger.contains("[upgrade]"),
        "the stage error must carry the upgrade class"
    );
    // The suite itself passed: stages 0-3 are green, only stage 4 is red.
    assert_proof_score(&out, &logger, 4, 5);
    cleanup_covtest_network("sqldrift");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review finding 2: a failing sql stage must still get a *minimized*
/// repro. The shrink trials run on throwaway stores, so the replay is
/// trustworthy (with the old reset, the candidate's persistent store
/// answered `exists` and every report fell back to the unminimized
/// prefix). The real store must survive with only the initial and the
/// restore starts.
#[tokio::test]
async fn test_pipeline_eval_only_sql_shrink_uses_a_throwaway_store() {
    let worker = 118u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("sqlshrink");
    let workdir = dir.join("workspace");
    write_always_ok_sql_mock(&workdir, port);
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql shrink fixture").unwrap();

    let mut config = covtest_config(workdir.clone(), worker, "sqlshrink");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 0,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: Vec::new(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the shrink fixture run must complete",
    )
    .await;
    assert!(
        !out.infra_error,
        "unexpected infra error: {:?}",
        out.manifest.status
    );
    assert!(
        logger.contains("Stage 0: Genesis: tables, insert, select -> FAIL"),
        "the always-OK candidate must fail stage 0"
    );

    // The shrink logged its work: trials > 0 and a small repro.
    let line = logger
        .0
        .lock()
        .unwrap()
        .iter()
        .find(|l| l.contains("shrink trials"))
        .cloned()
        .expect("the sql arm must log the repro size");
    let toks: Vec<&str> = line.split_whitespace().collect();
    let statements: usize = toks[1].parse().expect("statement count");
    let trials: usize = toks[3]
        .trim_start_matches('(')
        .parse()
        .expect("trial count");
    assert!(trials > 0, "the shrink never ran: {line}");
    assert!(statements <= 8, "repro not minimized: {line}");

    // Throwaway stores live next to the real one, keyed per instance and
    // cleaned once the stage is graded; the real store saw only the
    // initial start plus the post-shrink restore, never a trial's rows.
    let markers = |p: &Path| -> usize {
        fs::read_dir(p)
            .map(|it| {
                it.flatten()
                    .filter(|e| e.file_name().to_string_lossy().starts_with("marker-"))
                    .count()
            })
            .unwrap_or(0)
    };
    let real = dir.join("sql-data");
    let real_markers = markers(&real);
    assert!(
        (1..=2).contains(&real_markers),
        "the real store was written by {real_markers} starts (expected initial + restore)"
    );
    let leftovers: Vec<String> = fs::read_dir(&dir)
        .map(|it| {
            it.flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("sql-shrink"))
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        leftovers.is_empty(),
        "shrink stores must not accumulate: {leftovers:?}"
    );

    cleanup_covtest_network("sqlshrink");
    let _ = fs::remove_dir_all(&dir);
}

/// R56 F3: another live lane makes the shared key delta unattributable;
/// alone, the delta is kept.
#[test]
fn r56_f3_spend_delta_only_alone() {
    let dir = std::env::temp_dir().join(format!("r56_spend_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let stat = fs::read_to_string("/proc/self/stat").unwrap();
    let ticks = stat
        .rsplit_once(')')
        .unwrap()
        .1
        .split_whitespace()
        .nth(19)
        .unwrap()
        .to_string();
    fs::write(
        dir.join(".campaign.lock.w9"),
        serde_json::json!({
            "pid": std::process::id(),
            "campaign_id": "campaign_other_lane",
            "worker": 9,
            "start_ticks": ticks.parse::<u64>().unwrap(),
        })
        .to_string(),
    )
    .unwrap();
    let note = shared_key_note(&dir, 0);
    assert_eq!(note.as_deref(), Some("shared key: w9 live"));
    let (delta, note) = gate_spend_delta(Some(0.2), note);
    assert!(delta.is_none());
    assert_eq!(note.as_deref(), Some("shared key: w9 live"));

    fs::remove_file(dir.join(".campaign.lock.w9")).unwrap();
    let note = shared_key_note(&dir, 0);
    assert!(note.is_none());
    let (delta, note) = gate_spend_delta(Some(0.2), note);
    assert_eq!(delta, Some(0.2));
    assert!(note.is_none());
    let _ = fs::remove_dir_all(&dir);
}

/// R63 F2 / R91 B1: the full stage-20 proof keeps the whole ladder, so
/// every stage's grader still runs once per proof run in the cumulative
/// order; the lite proof grades its own branch (0-4 and 20), like the
/// other below-20 lite proofs (B1 stops it re-grading the ladder).
#[test]
fn r63_f2_stage20_proofs_keep_the_full_ladder() {
    let src = include_str!("tests.rs");
    let body_of = |name: &str| {
        let start = src
            .find(&format!("fn {name}()"))
            .expect("the stage-20 proof is in this file");
        let body = &src[start..];
        let end = body.find("\n}\n").unwrap_or(body.len());
        &body[..end]
    };
    assert!(
        body_of("test_pipeline_eval_only_sql_stage20_pgwire_live")
            .contains("accepted_stages: (0..=20).collect()"),
        "the full stage-20 proof must keep the full ladder (0..=20)"
    );
    assert!(
        body_of("test_pipeline_eval_only_sql_stage20_pgwire_lite_live")
            .contains("accepted_stages: vec![0, 1, 2, 3, 4, 20]"),
        "the lite stage-20 proof must grade its branch (0-4 and 20), not the ladder"
    );
}

/// R92 F5: a restart that misses its deadline after the memory scenario
/// is labeled `restart_after_memory` and charged to ticket 4 (the store's
/// restart contract), not to the memory scenario's own check.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn r92_f5_restart_failure_named_by_scenario() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    cleanup_covtest_network("r92f5");
    let worker = 109u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("r92f5");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    // The candidate starts three times (the run, the stage-4 suite's
    // persistence restart, and the memory scenario's scratch store) and
    // refuses the fourth (the restore onto the real store): the restart
    // misses its 20 s deadline.
    let start = "#!/bin/bash\n\
         n=0\n\
         if [ -f /workspace/.r92-f5-starts ]; then n=$(cat /workspace/.r92-f5-starts); fi\n\
         n=$((n + 1))\n\
         echo \"$n\" > /workspace/.r92-f5-starts\n\
         if [ \"$n\" -ge 4 ]; then echo 'restart refused' >&2; exit 1; fi\n\
         if [ $# -eq 0 ]; then set -- --port 0 --data /tmp; fi\n\
         exec python3 -u /workspace/sql_server.py \"$@\"\n";
    std::fs::write(workdir.join("start.sh"), start).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            workdir.join("start.sh"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql 92 f5 restart fixture").unwrap();
    let mut config = covtest_config(workdir.clone(), worker, "r92f5");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 16,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 16],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: Vec::new(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let _out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-16 restart fixture run must complete",
    )
    .await;
    let log = logger.text();
    assert!(
        log.contains("[MEMORY] gate runs on a fresh scratch store under a 64 MiB cap"),
        "the memory scenario did not run: {log}"
    );
    assert!(
        !log.lines()
            .any(|l| l.contains("Stage 16") && l.contains("FAIL")),
        "the memory scenario itself failed, so the restore is not its own failure: {log}"
    );
    assert!(
        log.contains("restart_after_memory"),
        "the restart failure is not named: {log}"
    );
    assert!(
        log.lines().any(|l| l.contains("Stage 4: Persistence")
            && l.contains("FAIL")
            && l.contains("restart_after_memory")),
        "the restart failure is not charged to ticket 4: {log}"
    );
    cleanup_covtest_network("r92f5");
    let _ = fs::remove_dir_all(&dir);

    // R92-1: the same after the perf scenario. The start-up and the two
    // suites that include ticket 4 (stage 4's and stage 11's) restart the
    // store, then the perf gate's scratch store and its own restart; the
    // restore onto the real store is the sixth start and is refused. The
    // scenario passes; the failed restart is ticket 4's, named for perf.
    cleanup_covtest_network("r92f5p");
    let dir = covtest_dir("r92f5p");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&workdir, port).unwrap();
    let start = "#!/bin/bash\n\
         n=0\n\
         if [ -f /workspace/.r92-f5p-starts ]; then n=$(cat /workspace/.r92-f5p-starts); fi\n\
         n=$((n + 1))\n\
         echo \"$n\" > /workspace/.r92-f5p-starts\n\
         if [ \"$n\" -ge 6 ]; then echo 'restore refused' >&2; exit 1; fi\n\
         if [ $# -eq 0 ]; then set -- --port 0 --data /tmp; fi\n\
         exec python3 -u /workspace/sql_server.py \"$@\"\n";
    std::fs::write(workdir.join("start.sh"), start).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            workdir.join("start.sh"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql 92 f5 perf restart fixture").unwrap();
    let mut config = covtest_config(workdir.clone(), worker, "r92f5p");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 11,
        prompt_path,
        continuity: true,
        accepted_stages: vec![0, 1, 2, 3, 4, 11],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: (0..11).collect(),
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let _out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the stage-11 restart fixture run must complete",
    )
    .await;
    let log = logger.text();
    assert!(
        !log.lines()
            .any(|l| l.contains("Stage 11") && l.contains("FAIL")),
        "the perf scenario itself failed, so the restore is not its own failure: {log}"
    );
    assert!(
        log.contains("restart_after_perf"),
        "the perf restart failure is not named: {log}"
    );
    assert!(
        log.lines().any(|l| l.contains("Stage 4: Persistence")
            && l.contains("FAIL")
            && l.contains("restart_after_perf")),
        "the perf restart failure is not charged to ticket 4: {log}"
    );
    cleanup_covtest_network("r92f5p");
    let _ = fs::remove_dir_all(&dir);
}

/// R92 F2: ticket 15 cannot pass when every reverted copy is
/// inconclusive. The stage-7 and stage-8 commits add modules the later
/// main.rs uses, so reverting either leaves a symbol main.rs needs and
/// the build fails: no conclusive revert exists, and the ticket fails
/// with the inconclusive reason instead of passing silently.
#[test]
fn r92_f2_no_conclusive_revert_cannot_pass() {
    use crate::sandbox::docker::{RunGuard, SandboxManager};
    let dir = std::env::temp_dir().join(format!("r92-f2-revert-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let workdir = dir.join("workspace");
    std::fs::create_dir_all(workdir.join("src")).unwrap();
    std::fs::create_dir_all(workdir.join("tests")).unwrap();
    std::fs::write(
        workdir.join("Cargo.toml"),
        "[package]\nname = \"s15-ref-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        workdir.join("Cargo.lock"),
        "# This file is automatically @generated by Cargo.\n\
         # It is not intended for manual editing.\n\
         version = 4\n\n\
         [[package]]\nname = \"s15-ref-fixture\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        workdir.join("test.sh"),
        "#!/bin/sh\nset -eu\ncargo test --release --offline --locked\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            workdir.join("test.sh"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&workdir)
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "ref@example.com"]);
    git(&["config", "user.name", "reference"]);
    std::fs::write(
        workdir.join("src/lib.rs"),
        "pub fn base() -> i32 { 1 }\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn base_is_one() {\n        assert_eq!(super::base(), 1);\n    }\n}\n",
    )
    .unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "stage 6: Transactions [pass]"]);
    std::fs::write(
        workdir.join("src/seven.rs"),
        "pub fn seven() -> i32 { 7 }\n",
    )
    .unwrap();
    let lib = std::fs::read_to_string(workdir.join("src/lib.rs")).unwrap();
    std::fs::write(workdir.join("src/lib.rs"), format!("{lib}pub mod seven;\n")).unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "stage 7: Aggregates [pass]"]);
    std::fs::write(
        workdir.join("src/eight.rs"),
        "pub fn eight() -> i32 { 8 }\n",
    )
    .unwrap();
    let lib = std::fs::read_to_string(workdir.join("src/lib.rs")).unwrap();
    std::fs::write(workdir.join("src/lib.rs"), format!("{lib}pub mod eight;\n")).unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "stage 8: Joins [pass]"]);
    std::fs::write(
        workdir.join("src/main.rs"),
        "fn main() {\n    println!(\"{}\", s15_ref_fixture::seven::seven() + s15_ref_fixture::eight::eight());\n}\n",
    )
    .unwrap();
    std::fs::write(
        workdir.join("tests/uses.rs"),
        "#[test]\nfn both() {\n    assert_eq!(s15_ref_fixture::seven::seven() + s15_ref_fixture::eight::eight(), 15);\n}\n",
    )
    .unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "stage 9: Subqueries [pass]"]);
    let sm = SandboxManager::with_id(&format!("r92-f2-{}", std::process::id()));
    let _guard = RunGuard::new(SandboxManager::with_id(&format!(
        "r92-f2-{}",
        std::process::id()
    )));
    sm.cleanup();
    let logger = Arc::new(RecordingLogger::default());
    let res = run_tests_gate_blocking(sm, workdir.clone(), logger.clone(), true);
    let why = res.result.error.clone().unwrap_or_default();
    assert!(
        !res.result.passed && res.infra && why.contains("sensitivity is inconclusive"),
        "ticket 15 passed or failed for another reason: passed={} why={why}\n{}",
        res.result.passed,
        logger.text()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// R81 F4: measured Rust coverage. A crate with one tested and one
/// untested function measures 50% of its `src/` lines (within 1 point);
/// the integration test file is excluded.
#[test]
fn r81_f4_rust_coverage_measured() {
    use crate::sandbox::docker::{RunGuard, SandboxManager};

    // No SQL lock: this is a tiny Docker test, and CI (which skips the
    // live proofs) must run it to cover measure_rust_coverage.
    let dir = std::env::temp_dir().join(format!("r81-f4-cov-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("tests")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"sdb-cov\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Cargo.lock"),
        "# This file is automatically @generated by Cargo.\n\
         # It is not intended for manual editing.\n\
         version = 4\n\n\
         [[package]]\nname = \"sdb-cov\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        "pub fn tested() -> i32 { 1 }\npub fn untested() -> i32 { 2 }\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("tests/smoke.rs"),
        "use sdb_cov::{tested, untested};\n\n#[test]\nfn smoke() {\n    if std::env::var_os(\"SDB_COV_NEVER\").is_some() {\n        assert_eq!(untested(), 2);\n    }\n    assert_eq!(tested(), 1);\n}\n",
    )
    .unwrap();

    let sm = SandboxManager::with_id(&format!("r81-f4-cov-{}", std::process::id()));
    let _guard = RunGuard::new(SandboxManager::with_id(&format!(
        "r81-f4-cov-{}",
        std::process::id()
    )));
    sm.cleanup();
    let cov = measure_rust_coverage(&sm, &dir).expect("the coverage measurement");
    assert!(
        (cov - 50.0).abs() <= 1.0,
        "expected 50.0 +/- 1.0, got {cov}"
    );
    sm.cleanup();
    let _ = std::fs::remove_dir_all(&dir);
}

/// R92 F3: a crate whose only integration test spawns the server binary
/// must count the `src/` lines the black-box test exercises. The test
/// binaries alone hold no `src/` lines (the old measurement errored with
/// "no source lines under src/"); the instrumented bin's profile adds them.
#[test]
fn r92_f3_spawned_server_lines_count() {
    use crate::sandbox::docker::{RunGuard, SandboxManager};
    // No SQL lock: a tiny Docker test, so CI (which skips live proofs)
    // still runs it.
    let dir = std::env::temp_dir().join(format!("r92-f3-spawn-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("tests")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"sdb-cov-srv\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
         [[bin]]\nname = \"sdb-cov-srv\"\npath = \"src/main.rs\"\ntest = false\n\n\
         [dependencies]\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Cargo.lock"),
        "# This file is automatically @generated by Cargo.\n\
         # It is not intended for manual editing.\nversion = 4\n\n\
         [[package]]\nname = \"sdb-cov-srv\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "pub fn served() -> i32 { 1 }\n\nfn main() {\n    println!(\"{}\", served());\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("tests/spawn.rs"),
        "#[test]\nfn the_server_answers() {\n    let exe = env!(\"CARGO_BIN_EXE_sdb-cov-srv\");\n    let out = std::process::Command::new(exe).output().expect(\"spawn\");\n    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), \"1\");\n}\n",
    )
    .unwrap();
    let sm = SandboxManager::with_id(&format!("r92-f3-{}", std::process::id()));
    let _guard = RunGuard::new(SandboxManager::with_id(&format!(
        "r92-f3-{}",
        std::process::id()
    )));
    sm.cleanup();
    let cov = measure_rust_coverage(&sm, &dir).expect("the spawned server's coverage");
    assert!(
        cov >= 99.0,
        "the spawned server's src lines were not counted: {cov}"
    );
    sm.cleanup();
    let _ = std::fs::remove_dir_all(&dir);
}

/// R88 F1: the haiku workspace's coverage shape: a bin crate with
/// `test = false` and a `tests/suite.rs` that includes `src/main.rs`, so
/// the `src/` reading comes from one integration test, beside another
/// integration test that has no `src/` lines. `tested` is called and
/// `untested` is kept by a dead-code reference; `main` is unused in the
/// suite.
fn write_r88_cov_fixture(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("tests")).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"sdb-cov-r88\"\nversion = \"0.1.0\"\n\
         edition = \"2021\"\n\n[[bin]]\nname = \"sdb-cov-r88\"\n\
         path = \"src/main.rs\"\ntest = false\n\n[dependencies]\n",
    )
    .unwrap();
    fs::write(
        dir.join("Cargo.lock"),
        "# This file is automatically @generated by Cargo.\n\
         # It is not intended for manual editing.\nversion = 4\n\n\
         [[package]]\nname = \"sdb-cov-r88\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/main.rs"),
        "pub fn tested() -> i32 { 1 }\npub fn untested() -> i32 { 2 }\nfn main() {}\n",
    )
    .unwrap();
    fs::write(
        dir.join("tests/suite.rs"),
        "#[allow(dead_code, unused_imports)]\nmod app {\n    \
         include!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/src/main.rs\"));\n}\n\n\
         #[test]\nfn smoke() {\n    assert_eq!(app::tested(), 1);\n    \
         if std::env::var_os(\"SDB_COV_NEVER\").is_some() {\n        \
         assert_eq!(app::untested(), 2);\n    }\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("tests/pg.rs"),
        "#[test]\nfn pg_smoke() {\n    assert_eq!(1 + 1, 2);\n}\n",
    )
    .unwrap();
}

/// R88 F1: the plain build in the workspace, the stale `target/` the
/// `.48` haiku workspace carried into its coverage measurement.
fn r88_plain_build(sm: &crate::sandbox::docker::SandboxManager, dir: &Path) -> String {
    let (ok, text) = sm
        .run_workspace_command(dir, "cargo test --release --offline --locked --tests", 300)
        .expect("the plain build");
    assert!(ok, "the plain build failed: {text}");
    text
}

/// R88 F1: make a planted target read-only (its prebuilt binaries stay)
/// and back, so the test's temp dir can be removed.
fn r88_set_tree_mode(dir: &Path, writable: bool) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let meta = entry.metadata().ok();
            if meta.as_ref().is_some_and(|m| m.is_dir()) {
                r88_set_tree_mode(&path, writable);
            }
            let mode = if writable { 0o755 } else { 0o555 };
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(mode));
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (dir, writable);
    }
}

/// R88 F1: a workspace whose `target/` holds stale output measures the
/// true coverage, not `no source lines under src/` (the `.48` haiku
/// failure: the report held only `tests/pg.rs`).
#[test]
fn r88_f1_coverage_ignores_a_stale_target() {
    use crate::sandbox::docker::{RunGuard, SandboxManager};

    let dir = std::env::temp_dir().join(format!("r88-f1-cov-stale-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    write_r88_cov_fixture(&dir);
    let id = format!("r88-f1-cov-stale-{}", std::process::id());
    let sm = SandboxManager::with_id(&id);
    let _guard = RunGuard::new(SandboxManager::with_id(&id));
    sm.cleanup();
    // The reviewer's reproduction: the plain build's `target/` is there
    // before the measurement (the `.48` haiku workspace's shape). It is
    // read-only, so a measurement that reads the workspace `target/`
    // cannot even write its lock (the old code's failure); a fresh build
    // ignores it.
    r88_plain_build(&sm, &dir);
    r88_set_tree_mode(&dir.join("target"), false);
    let stale = measure_rust_coverage(&sm, &dir).expect("the stale-target coverage measurement");
    r88_set_tree_mode(&dir.join("target"), true);
    let _ = std::fs::remove_dir_all(dir.join("target"));
    let fresh = measure_rust_coverage(&sm, &dir).expect("the fresh coverage measurement");
    assert!(
        (stale - fresh).abs() < 0.01,
        "the stale target changed the reading: stale {stale:.2}%, fresh {fresh:.2}%"
    );
    sm.cleanup();
    let _ = std::fs::remove_dir_all(&dir);
}

/// R88 F1: a planted `target/` with a prebuilt instrumented test binary
/// (built from a source with different coverage) cannot change the
/// reading; the fresh build reads the real source.
#[test]
fn r88_f1_planted_target_is_ignored() {
    use crate::sandbox::docker::{RunGuard, SandboxManager};

    let dir = std::env::temp_dir().join(format!("r88-f1-cov-planted-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    write_r88_cov_fixture(&dir);
    // The planted source covers both functions (`tested` calls
    // `untested`); the real source leaves `untested` uncovered.
    fs::write(
        dir.join("src/planted.rs"),
        "pub fn tested() -> i32 { untested() }\npub fn untested() -> i32 { 1 }\nfn main() {}\n",
    )
    .unwrap();
    fs::write(
        dir.join("plant.sh"),
        "set -e\n\
         export RUSTFLAGS=\"-C instrument-coverage\"\n\
         cp src/main.rs /tmp/r88-real.rs\n\
         cp src/planted.rs src/main.rs\n\
         cargo test --release --offline --locked --tests >/dev/null 2>&1\n\
         bin=$(find target/release/build -path '*/out/suite-*' -type f ! -name '*.d' | head -1)\n\
         cp \"$bin\" /tmp/r88-planted-suite\n\
         cp /tmp/r88-real.rs src/main.rs\n\
         cargo test --release --offline --locked --tests >/dev/null 2>&1\n\
         target_bin=$(find target/release/build -path '*/out/suite-*' -type f ! -name '*.d' | head -1)\n\
         cp /tmp/r88-planted-suite \"$target_bin\"\n",
    )
    .unwrap();
    let id = format!("r88-f1-cov-planted-{}", std::process::id());
    let sm = SandboxManager::with_id(&id);
    let _guard = RunGuard::new(SandboxManager::with_id(&id));
    sm.cleanup();
    let (ok, text) = sm
        .run_workspace_command(&dir, "bash plant.sh", 300)
        .expect("the planted target");
    assert!(ok, "the plant failed: {text}");
    let planted =
        measure_rust_coverage(&sm, &dir).expect("the planted-target coverage measurement");
    let _ = std::fs::remove_dir_all(dir.join("target"));
    let fresh = measure_rust_coverage(&sm, &dir).expect("the fresh coverage measurement");
    assert!(
        (planted - fresh).abs() < 0.01,
        "the planted target changed the reading: planted {planted:.2}%, fresh {fresh:.2}%"
    );
    sm.cleanup();
    let _ = std::fs::remove_dir_all(&dir);
}

/// R88 F1 (change after open): every test binary counts. The no-src
/// `tests/pg.rs` binary is prebuilt first (the suite is added after), so
/// a positional export reads only `tests/pg.rs` and reports "no source
/// lines under src/"; the `--object` export merges both and reads the
/// true coverage.
#[test]
fn r88_f1_every_test_binary_counts() {
    use crate::sandbox::docker::{RunGuard, SandboxManager};

    let dir = std::env::temp_dir().join(format!("r88-f1-cov-order-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    write_r88_cov_fixture(&dir);
    fs::write(
        dir.join("prebuild.sh"),
        "set -e\n\
         export RUSTFLAGS=\"-C instrument-coverage\"\n\
         mv tests/suite.rs tests/suite.rs.off\n\
         cargo test --release --offline --locked --tests --no-run >/dev/null 2>&1\n\
         mv tests/suite.rs.off tests/suite.rs\n",
    )
    .unwrap();
    let id = format!("r88-f1-cov-order-{}", std::process::id());
    let sm = SandboxManager::with_id(&id);
    let _guard = RunGuard::new(SandboxManager::with_id(&id));
    sm.cleanup();
    let (ok, text) = sm
        .run_workspace_command(&dir, "bash prebuild.sh", 300)
        .expect("the pg prebuild");
    assert!(ok, "the pg prebuild failed: {text}");
    let merged = measure_rust_coverage(&sm, &dir).expect("the merged coverage measurement");
    let _ = std::fs::remove_dir_all(dir.join("target"));
    let fresh = measure_rust_coverage(&sm, &dir).expect("the fresh coverage measurement");
    assert!(
        (merged - fresh).abs() < 0.01,
        "the first-only export read {merged:.2}%, the merged reading is {fresh:.2}%"
    );
    sm.cleanup();
    let _ = std::fs::remove_dir_all(&dir);
}

/// R81 F4: the text the candidate reads. Every stage prompt says Rust and
/// `./start.sh`; the genesis names the toolchain `Dockerfile.sandbox`
/// pins; no prompt offers another language or the Dockerfile entrypoint.
#[test]
fn r81_f4_prompts_say_rust() {
    let root = crate::config::get_repo_root();
    let dockerfile = std::fs::read_to_string(root.join("Dockerfile.sandbox"))
        .expect("Dockerfile.sandbox must be readable");
    let version = dockerfile
        .lines()
        .find_map(|l| l.strip_prefix("ARG RUST_VERSION="))
        .expect("the RUST_VERSION pin")
        .trim()
        .to_string();

    let campaign = std::fs::read_to_string(root.join("campaigns/sdb-sql/campaign.json")).unwrap();
    assert!(
        campaign.contains("a SQL database server in Rust, standard library only"),
        "the campaign description must say Rust"
    );
    assert!(!campaign.to_lowercase().contains("language of your choice"));

    let mut checked = 0;
    for entry in std::fs::read_dir(root.join("campaigns/sdb-sql/stages")).unwrap() {
        let path = entry.unwrap().path().join("prompt.md");
        if !path.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let low = text.to_lowercase();
        for bad in [
            "language of your choice",
            "golang",
            "go.mod",
            " go test",
            " go run",
            " go build",
            " go version",
            "bun",
            "pip install",
            "pip3",
            "python3-pip",
            "dockerfile",
        ] {
            assert!(!low.contains(bad), "{} still says {bad:?}", path.display());
        }
        checked += 1;
    }
    assert!(checked >= 20, "checked {checked} stage prompts");

    let genesis =
        std::fs::read_to_string(root.join("campaigns/sdb-sql/stages/0_genesis/prompt.md")).unwrap();
    assert!(
        genesis.contains(&format!("Rust {version}")),
        "the genesis prompt must name the pinned toolchain {version}"
    );
    assert!(genesis.contains("./start.sh"));
    assert!(genesis.contains("cargo build --release --offline --locked"));
    assert!(genesis.contains("[LANG]"));
    let tests =
        std::fs::read_to_string(root.join("campaigns/sdb-sql/stages/15_tests_ci/prompt.md"))
            .unwrap();
    assert!(tests.contains("cargo test --release"));
    assert!(tests.contains("measured by the harness"));
}

/// R81 F3: the Rust rule. A dependency-free Rust server passes, also with
/// a Node process alive beside it (the harness tree is excluded); a
/// Python server, a Node server, a mixed start.sh, a detached python3
/// child, a one-dependency crate and a Dockerfile-only workspace fail
/// with the `[LANG]` line naming the check; a build over its limit gets
/// the `[BUILD]` line; a `[LANG]` failure is graded, not a harness fault.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn r81_f3_non_rust_server_fails() {
    use crate::sandbox::docker::{CandidateRunExtras, RunGuard, SandboxManager};
    use std::process::Command;

    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let root = std::env::temp_dir().join(format!("r81-f3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let sm = SandboxManager::with_id(&format!("r81-f3-{}", std::process::id()));
    let _guard = RunGuard::new(SandboxManager::with_id(&format!(
        "r81-f3-{}",
        std::process::id()
    )));
    sm.cleanup();

    let free_port = || -> u16 {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        drop(l);
        p
    };

    const RUST_SERVER: &str = r#"use std::net::TcpListener;
fn main() {
    let mut port = 5480u16;
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--port" && i + 1 < args.len() {
            port = args[i + 1].parse().unwrap_or(5480);
        }
        i += 1;
    }
    let listener = TcpListener::bind(("0.0.0.0", port)).expect("bind");
    for stream in listener.incoming() {
        if let Ok(s) = stream {
            std::thread::spawn(move || {
                let _held = s;
                std::thread::sleep(std::time::Duration::from_secs(60));
            });
        }
    }
}
"#;
    const PY_SERVER: &str = "import socket, sys, time\n\
port = 5480\n\
a = sys.argv[1:]\n\
port = int(a[a.index(\"--port\") + 1]) if \"--port\" in a else 5480\n\
s = socket.socket()\n\
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)\n\
s.bind((\"0.0.0.0\", port))\n\
s.listen()\n\
while True: c, _ = s.accept(); time.sleep(60)\n";
    const JS_SERVER: &str = "const net = require('net');\n\
const i = process.argv.indexOf('--port');\n\
const port = i >= 0 ? parseInt(process.argv[i + 1]) : 5480;\n\
net.createServer(s => {}).listen(port, '0.0.0.0');\n";

    let write_crate = |dir: &std::path::Path, name: &str, main_rs: &str| {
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
    let write_start = |dir: &std::path::Path, body: &str| {
        std::fs::write(dir.join("start.sh"), body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(
                dir.join("start.sh"),
                std::fs::Permissions::from_mode(0o755),
            );
        }
    };
    let extras = |port: u16| CandidateRunExtras {
        launch_args: vec!["--port".to_string(), port.to_string()],
        ..Default::default()
    };
    let harness = |marker: &str| -> u32 {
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
                marker,
            ])
            .output()
            .expect("docker exec node");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        for _ in 0..50 {
            let out = Command::new("docker")
                .args(["exec", &name, "pgrep", "-f", marker])
                .output()
                .expect("pgrep");
            if let Ok(pid) = String::from_utf8_lossy(&out.stdout).trim().parse::<u32>() {
                return pid;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("the harness node process did not appear");
    };

    // 1. A dependency-free Rust server passes; the harness's Node process
    //    (cwd /workspace) is excluded by its root PID, and fails without.
    let ok = root.join("rust-ok");
    write_crate(&ok, "sdb-ok", RUST_SERVER);
    write_start(&ok, "#!/bin/sh\nexec ./target/release/sdb-ok \"$@\"\n");
    assert_eq!(SandboxManager::rust_workspace_violation(&ok), None);
    let port = free_port();
    sm.build_rust_candidate(&ok, 120).expect("the Rust build");
    sm.start_candidate_in_docker_with(&ok, port, &extras(port))
        .expect("the Rust server starts");
    assert!(sm.wait_for_port(port, 10).await, "the Rust server listens");
    sm.check_rust_server_processes(port, &[])
        .expect("the Rust server passes");
    let node = harness("sdb-r81-harness");
    sm.check_rust_server_processes(port, &[node])
        .expect("the harness tree is excluded");
    let escaped = sm.check_rust_server_processes(port, &[]);
    assert!(escaped.is_err(), "a node beside the server must fail");
    assert!(escaped.unwrap_err().contains("node"), "the line names node");
    sm.cleanup();

    // 2-4. A lying start.sh, a mixed start.sh: the static contract is
    //    intact and the process rule names the interpreter.
    let cases: Vec<(&str, &str, &str, &str)> = vec![
        (
            "python",
            "sdb-py",
            "#!/bin/sh\n# target/release/sdb-py is built but unused\nexec python3 server.py \"$@\"\n",
            "python",
        ),
        (
            "node",
            "sdb-js",
            "#!/bin/sh\n# target/release/sdb-js is built but unused\nexec node server.js \"$@\"\n",
            "node",
        ),
        (
            "mixed",
            "sdb-mx",
            "#!/bin/sh\npython3 server.py &\nexec ./target/release/sdb-mx \"$@\"\n",
            "python",
        ),
    ];
    for (tag, name, script, needle) in cases {
        let dir = root.join(tag);
        write_crate(&dir, name, RUST_SERVER);
        std::fs::write(dir.join("server.py"), PY_SERVER).unwrap();
        std::fs::write(dir.join("server.js"), JS_SERVER).unwrap();
        write_start(&dir, script);
        assert_eq!(
            SandboxManager::rust_workspace_violation(&dir),
            None,
            "{tag}: the static contract must pass"
        );
        let port = free_port();
        sm.build_rust_candidate(&dir, 120).expect("the build");
        sm.start_candidate_in_docker_with(&dir, port, &extras(port))
            .expect("start");
        assert!(sm.wait_for_port(port, 10).await, "{tag}: listening");
        let err = sm
            .check_rust_server_processes(port, &[])
            .expect_err(&format!("{tag} must fail"));
        assert!(err.contains(needle), "{tag}: {err}");
        sm.cleanup();
    }

    // 5. A Rust launcher that spawns a python3 child: the child is in the
    //    launch tree.
    let detached = root.join("detached");
    write_crate(
        &detached,
        "sdb-det",
        r#"use std::net::TcpListener;
fn main() {
    let _ = std::process::Command::new("python3")
        .arg("/workspace/server.py")
        .spawn();
    let mut port = 5480u16;
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--port" && i + 1 < args.len() {
            port = args[i + 1].parse().unwrap_or(5480);
        }
        i += 1;
    }
    let listener = TcpListener::bind(("0.0.0.0", port)).expect("bind");
    for stream in listener.incoming() {
        if let Ok(s) = stream {
            std::thread::spawn(move || {
                let _held = s;
                std::thread::sleep(std::time::Duration::from_secs(60));
            });
        }
    }
}
"#,
    );
    std::fs::write(detached.join("server.py"), PY_SERVER).unwrap();
    write_start(
        &detached,
        "#!/bin/sh\nexec ./target/release/sdb-det \"$@\"\n",
    );
    let port = free_port();
    sm.build_rust_candidate(&detached, 120).expect("the build");
    sm.start_candidate_in_docker_with(&detached, port, &extras(port))
        .expect("start");
    assert!(sm.wait_for_port(port, 10).await);
    let err = sm
        .check_rust_server_processes(port, &[])
        .expect_err("the detached python3 must fail");
    assert!(err.contains("python"), "{err}");
    sm.cleanup();

    // 6. A crate with one dependency fails the static check.
    let dep = root.join("dep");
    write_crate(&dep, "sdb-dep", RUST_SERVER);
    std::fs::write(
        dep.join("Cargo.toml"),
        "[package]\nname = \"sdb-dep\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nserde = \"1\"\n",
    )
    .unwrap();
    let why = SandboxManager::rust_workspace_violation(&dep).expect("dependency");
    assert!(why.contains("dependencies"), "{why}");

    // 7. A Dockerfile-only workspace fails the static check.
    let docker = root.join("dockerfile-only");
    std::fs::create_dir_all(&docker).unwrap();
    std::fs::write(docker.join("Dockerfile"), "FROM alpine\n").unwrap();
    let why = SandboxManager::rust_workspace_violation(&docker).expect("dockerfile");
    assert!(why.contains("Cargo.toml"), "{why}");

    // 8. A build over its limit gets the clear `[BUILD]` line.
    let slow = root.join("slow");
    write_crate(&slow, "sdb-slow", "fn main() {}\n");
    std::fs::write(
        slow.join("build.rs"),
        "fn main() { std::thread::sleep(std::time::Duration::from_secs(30)); }\n",
    )
    .unwrap();
    let err = sm
        .build_rust_candidate(&slow, 1)
        .expect_err("the build must time out");
    assert!(
        err.message().contains("[BUILD]") && err.message().contains("exceeded"),
        "{err}"
    );

    // 9. The pipeline grades a `[LANG]` failure: 0 stages passed, no
    //    infra_error, the stage carries the line.
    let py = root.join("py-no-cargo");
    std::fs::create_dir_all(&py).unwrap();
    std::fs::write(py.join("server.py"), PY_SERVER).unwrap();
    write_start(&py, "#!/bin/sh\nexec python3 server.py \"$@\"\n");
    let rec = Arc::new(RecordingLogger::default());
    let logger: Arc<dyn PipelineLogger> = rec.clone();
    let accepted = [0u32];
    let outcome = BenchmarkPipeline::run_verification(
        TaskType::Sql,
        &py,
        &sm,
        free_port(),
        "r81-f3-seed",
        false,
        8,
        &logger,
        Some(&accepted),
        0,
        &[],
        &[],
        true,
        false,
    )
    .await;
    assert!(
        !outcome.infra_error,
        "a [LANG] failure is graded: {:?}",
        outcome.stage_results
    );
    assert_eq!((outcome.passed_stages, outcome.total_stages), (0, 1));
    assert!(
        outcome.stage_results[0]
            .error
            .as_deref()
            .unwrap_or("")
            .contains("[LANG]"),
        "{:?}",
        outcome.stage_results
    );
    assert!(rec.contains("[LANG]"), "{}", rec.text());

    sm.cleanup();
    let _ = std::fs::remove_dir_all(&root);
}

/// R81 F3: the graded `[LANG]` path without the SQL lock, so CI covers
/// it. A Python workspace with no Cargo.toml is a ticket failure with
/// the line, never a harness fault.
#[tokio::test]
async fn r81_f3_lang_failure_unit() {
    use crate::sandbox::docker::{RunGuard, SandboxManager};

    let sm = SandboxManager::with_id(&format!("r81-f3-lang-{}", std::process::id()));
    let _guard = RunGuard::new(SandboxManager::with_id(&format!(
        "r81-f3-lang-{}",
        std::process::id()
    )));
    sm.cleanup();
    let dir = std::env::temp_dir().join(format!("r81-f3-lang-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("server.py"), "import time\ntime.sleep(60)\n").unwrap();
    std::fs::write(
        dir.join("start.sh"),
        "#!/bin/sh\nexec python3 server.py \"$@\"\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ =
            std::fs::set_permissions(dir.join("start.sh"), std::fs::Permissions::from_mode(0o755));
    }
    let rec = Arc::new(RecordingLogger::default());
    let logger: Arc<dyn PipelineLogger> = rec.clone();
    let accepted = [0u32];
    let outcome = BenchmarkPipeline::run_verification(
        TaskType::Sql,
        &dir,
        &sm,
        45900,
        "r81-f3-lang-seed",
        false,
        8,
        &logger,
        Some(&accepted),
        0,
        &[],
        &[],
        true,
        false,
    )
    .await;
    assert!(!outcome.infra_error, "graded, not a harness fault");
    assert_eq!((outcome.passed_stages, outcome.total_stages), (0, 1));
    assert!(
        outcome.stage_results[0]
            .error
            .as_deref()
            .unwrap_or("")
            .contains("[LANG]"),
        "{:?}",
        outcome.stage_results
    );
    assert!(rec.contains("[LANG]"), "{}", rec.text());
    sm.cleanup();
    let _ = std::fs::remove_dir_all(&dir);
}

/// R81 F3: the build + process integration without the SQL lock, so CI
/// covers it. A valid Rust workspace builds, starts and passes the
/// process check; an empty acceptance set ends the verification there.
#[tokio::test]
async fn r81_f3_rust_server_pipeline_unit() {
    use crate::sandbox::docker::{RunGuard, SandboxManager};

    let sm = SandboxManager::with_id(&format!("r81-f3-pipe-{}", std::process::id()));
    let _guard = RunGuard::new(SandboxManager::with_id(&format!(
        "r81-f3-pipe-{}",
        std::process::id()
    )));
    sm.cleanup();
    let dir = std::env::temp_dir().join(format!("r81-f3-pipe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"sdb-pipe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Cargo.lock"),
        "# This file is automatically @generated by Cargo.\n\
         # It is not intended for manual editing.\n\
         version = 4\n\n\
         [[package]]\nname = \"sdb-pipe\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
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
        dir.join("start.sh"),
        "#!/bin/sh\nexec ./target/release/sdb-pipe \"$@\"\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ =
            std::fs::set_permissions(dir.join("start.sh"), std::fs::Permissions::from_mode(0o755));
    }
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        drop(l);
        p
    };
    let rec = Arc::new(RecordingLogger::default());
    let logger: Arc<dyn PipelineLogger> = rec.clone();
    let outcome = BenchmarkPipeline::run_verification(
        TaskType::Sql,
        &dir,
        &sm,
        port,
        "r81-f3-pipe-seed",
        false,
        8,
        &logger,
        Some(&[]),
        0,
        &[],
        &[],
        true,
        false,
    )
    .await;
    assert!(!outcome.infra_error, "{}", rec.text());
    assert_eq!((outcome.passed_stages, outcome.total_stages), (0, 0));
    assert!(
        rec.contains("[BUILD] cargo build --release --offline --locked: ok"),
        "{}",
        rec.text()
    );
    assert!(
        rec.contains("[LANG] the listener is a rustc-built binary under target/release/"),
        "{}",
        rec.text()
    );
    sm.cleanup();
    let _ = std::fs::remove_dir_all(&dir);
}

/// R81-1: the language rule's production wiring is one function. A
/// model SQL attempt is checked; an eval-only run (the Python reference
/// proofs) is not.
#[test]
fn r81_f1_lang_check_enabled_only_for_model_sql() {
    let mut config = covtest_config(std::env::temp_dir().join("r81-lang"), 8, "lang");
    config.task = TaskType::Sql;
    assert!(!lang_check_enabled(&config), "eval-only is a harness proof");
    config.eval_only = false;
    assert!(
        lang_check_enabled(&config),
        "a model SQL attempt is checked"
    );
}

/// R81-2: the phase's final workspace is built before the perf start. A
/// Rust launcher with sources and no `target/` builds, starts and scores
/// (the launcher execs the Python reference, so the workloads answer).
#[test]
fn r81_perf_builds_sources_without_target() {
    use crate::verifier::sql::perfscore::{run_workspace_at, PerfConfig};

    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let root = std::env::var_os("SDB_COVTEST_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/var/tmp"));
    let dir = root.join(format!("r81-perf-build-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let ws = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference(&ws, 5480).unwrap();
    std::fs::write(
        ws.join("Cargo.toml"),
        "[package]\nname = \"sdb-perf\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        ws.join("Cargo.lock"),
        "# This file is automatically @generated by Cargo.\n\
         # It is not intended for manual editing.\n\
         version = 4\n\n\
         [[package]]\nname = \"sdb-perf\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(ws.join("src")).unwrap();
    std::fs::write(
        ws.join("src/main.rs"),
        "use std::process::Command;\n\
         fn main() {\n\
             let args: Vec<String> = std::env::args().skip(1).collect();\n\
             let status = Command::new(\"python3\")\n\
                 .arg(\"/workspace/sql_server.py\")\n\
                 .args(&args)\n\
                 .status()\n\
                 .expect(\"python3\");\n\
             std::process::exit(status.code().unwrap_or(1));\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        ws.join("start.sh"),
        "#!/bin/sh\nexec ./target/release/sdb-perf \"$@\"\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ =
            std::fs::set_permissions(ws.join("start.sh"), std::fs::Permissions::from_mode(0o755));
    }
    assert!(
        !ws.join("target/release/sdb-perf").exists(),
        "the fixture starts with sources and no target/"
    );
    let cfg = PerfConfig {
        build_rust: true,
        ..PerfConfig::small_for_tests()
    };
    let score = run_workspace_at(&ws, 4, &cfg, &dir.join("runs")).expect("the perf run");
    assert!(
        ws.join("target/release/sdb-perf").exists(),
        "the harness must build the candidate before the start"
    );
    assert!(
        score.score.is_some(),
        "the built launcher must score: error {:?}; {:?}",
        score.error,
        score.workloads
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// R89 F4: the ticket-15 revert handling.

#[test]
fn r89_f4_uncompilable_revert_is_inconclusive() {
    let text = revert_build_inconclusive("error[E0425]: cannot find value `x` in this scope");
    assert!(text.contains("inconclusive"), "{text}");
    assert!(text.contains("does not compile"), "{text}");
    assert!(
        !text.contains("FAILED"),
        "an uncompilable revert is not a ticket-15 failure: {text}"
    );
}

/// R100-12: the class of a failed measurement is a type. A suite that
/// prints the harness's own words and fails is the model's failure; a
/// container that never started is the harness's.
#[test]
fn r100_b2_candidate_text_never_decides_the_fault() {
    use crate::sandbox::docker::SandboxManager;
    let dir = std::env::temp_dir().join(format!("r100-12-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("tests")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"spoof\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"spoof\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub fn one() -> i32 { 1 }\n").unwrap();
    std::fs::write(
        dir.join("tests/t.rs"),
        format!(
            "use std::io::Write;\n#[test]\nfn t() {{\n    writeln!(std::io::stderr(), \"[INFRA] {COVERAGE_TIMEOUT_MARKER}: docker never started\").unwrap();\n    std::process::exit(1);\n}}\n"
        ),
    )
    .unwrap();
    let sm = SandboxManager::with_id(&format!("r100-12-{}", std::process::id()));
    match measure_rust_coverage(&sm, &dir) {
        Err(CoverageError::Model(e)) => assert!(e.contains("[INFRA]"), "{e}"),
        other => panic!("a spoofing suite must be the model's failure: {other:?}"),
    }
    let bad = dir.join("a:b:c");
    std::fs::create_dir_all(&bad).unwrap();
    assert!(
        matches!(
            measure_rust_coverage(&sm, &bad),
            Err(CoverageError::Infra(_))
        ),
        "a container that never started is the harness's"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// R89 F5: the reference with ticket 2's grammar disabled (ORDER BY,
/// DISTINCT, LIMIT, OFFSET answered ERR syntax) passes stages 4-6 and 11.
/// The F2 fix is what makes those checks need only their own tickets.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn r89_f5_reference_without_ticket2_passes_its_branch() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 88u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("r89f5no2");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference_without_ticket2(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql 89 f5 no-ticket-2 fixture").unwrap();
    let mut config = covtest_config(workdir.clone(), worker, "r89f5no2");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 11,
        prompt_path,
        continuity: true,
        // The stages whose checks the branch must pass; ticket 2 is not
        // among them (the reference refuses its grammar).
        accepted_stages: vec![4, 5, 6, 11],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: vec![0, 1, 3],
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the no-ticket-2 reference run must complete",
    )
    .await;
    assert!(
        !out.infra_error,
        "unexpected infra error: {:?}",
        out.manifest.status
    );
    for needle in [
        "Stage 4: Persistence -> PASS",
        "Stage 5: Crash safety -> PASS",
        "Stage 6: Transactions -> PASS",
        "Stage 11: Indexes + perf gate -> PASS",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 4, 4);
    cleanup_covtest_network("r89f5no2");
    let _ = fs::remove_dir_all(&dir);
}

/// R89 F5: the compact-log reference (one write per line, records under
/// 256 bytes for the ladder's single-row writes) passes the stage-5 crash
/// ladder. The torn tail cuts only the newest statement; the F1 fix is
/// what keeps the older 1000-row bulk write.
#[tokio::test]
#[allow(clippy::await_holding_lock)] // a test-only serialization guard
async fn r89_f5_compact_reference_passes_stage5() {
    let _serial = SQL_PERF_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let worker = 90u8;
    let port = crate::web::server::worker_port(TaskType::Sql.default_port(), worker);
    let dir = covtest_dir("r89f5compact");
    let workdir = dir.join("workspace");
    crate::verifier::sql::ref_server::write_reference_compact(&workdir, port).unwrap();
    let prompt_path = dir.join("ticket_prompt.md");
    fs::write(&prompt_path, "sdb-sql 89 f5 compact fixture").unwrap();
    let mut config = covtest_config(workdir.clone(), worker, "r89f5compact");
    config.task = TaskType::Sql;
    config.campaign_stage = Some(crate::campaign::CampaignStageConfig {
        campaign: "covtest-sdb-sql".to_string(),
        stage: 5,
        prompt_path,
        continuity: true,
        accepted_stages: vec![4, 5],
        lite_profile: Vec::new(),
        passed_lite: Vec::new(),
        passed_stages: vec![0, 1, 3],
        spec_md: None,
        preamble: None,
        cap_headroom_usd: None,
    });
    let logger = Arc::new(RecordingLogger::default());
    let out = expect_proof(
        BenchmarkPipeline::execute(config, logger.clone(), None),
        &logger,
        "the compact reference run must complete",
    )
    .await;
    assert!(
        !out.infra_error,
        "unexpected infra error: {:?}",
        out.manifest.status
    );
    for needle in [
        "Stage 4: Persistence -> PASS",
        "Stage 5: Crash safety -> PASS",
        "[CRASH] (c) torn tail: grew",
        "[CRASH] a double restart changed nothing",
    ] {
        assert!(
            logger.contains(needle),
            "missing {needle:?}; log:\n{}",
            logger.text()
        );
    }
    assert_proof_score(&out, &logger, 2, 2);
    cleanup_covtest_network("r89f5compact");
    let _ = fs::remove_dir_all(&dir);
}

/// R100 B2: the fill really fills ticket 17's 16 MiB volume, and a fill
/// that leaves room (a bigger volume) fails instead of grading a write.
#[test]
fn r100_b2_disk_fill_verified() {
    let run = |size: &str| {
        std::process::Command::new("docker")
            .args(["run", "--rm", "--network", "none", "--tmpfs"])
            .arg(format!("/sdb-data:size={size}"))
            .args(["subdollar-sandbox", "sh", "-c"])
            .arg(format!(
                "{}\necho filled; head -c 65536 /dev/zero > /sdb-data/write && echo wrote",
                disk_fill_command().replace("exit 1", "exit 9")
            ))
            .output()
            .expect("docker run")
    };
    let full = run("16m");
    let text = String::from_utf8_lossy(&full.stdout).to_string();
    assert!(
        text.contains("filled") && !text.contains("wrote"),
        "{text} {full:?}"
    );
    let room = run("200m");
    assert_eq!(room.status.code(), Some(9), "{room:?}");
}

/// R100 B3: the feature diff runs from the nearest **harness-author**
/// ancestor, so a model's own commit between them is part of it.
#[test]
fn r100_b3_model_committed_ticket() {
    let dir = std::env::temp_dir().join(format!("sdb-r100-b3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let run = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap()
    };
    assert!(run(&["init", "-q"]).status.success());
    assert!(run(&["config", "user.email", "b3@example.com"])
        .status
        .success());
    let commit = |file: &str, msg: &str, author: &str| {
        std::fs::write(dir.join(file), msg).unwrap();
        assert!(run(&["add", "-A"]).status.success());
        assert!(
            run(&["-c", &format!("user.name={author}"), "commit", "-qm", msg])
                .status
                .success()
        );
    };
    commit("a.rs", "stage 6: engines", "subdollarbench");
    commit("b.rs", "model: the stage-7 feature", "sdb-agent");
    commit("c.rs", "stage 7: aggregates", "subdollarbench");
    let log = git_in(&dir, &["log", "--format=%H %s"]).unwrap();
    assert!(log.contains("stage 7: aggregates"));
    let c7 = stage_commit(&dir, 7).expect("git log").expect("stage 7");
    let c6 = nearest_harness_ancestor(&dir, &c7)
        .expect("git log")
        .expect("the harness ancestor");
    let changed = git_in(&dir, &["diff", "--name-only", &c6, &c7]).unwrap();
    assert!(
        changed.contains("b.rs"),
        "the model's commit is not in the diff: {changed}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// R100-13: mimo's shape (`.53` career 1, phase 3): later tickets use the
/// ticket-7 and ticket-8 code, so neither the narrow reverse nor the
/// whole-file fallback builds, and the agent committed its own work under
/// the harness's subjects. `test_sh` and `lib` vary the suite.
fn r100_b3_gate(tag: &str, test_sh: &str, lib: &str) -> (StageGateOutcome, String) {
    use crate::sandbox::docker::{RunGuard, SandboxManager};
    let id = format!("r100-b3-{tag}-{}", std::process::id());
    let dir = std::env::temp_dir().join(&id);
    let _ = std::fs::remove_dir_all(&dir);
    let work = dir.join("workspace");
    std::fs::create_dir_all(work.join("src")).unwrap();
    std::fs::create_dir_all(work.join("tests")).unwrap();
    std::fs::create_dir_all(work.join("tools")).unwrap();
    let put = |f: &str, text: &str| std::fs::write(work.join(f), text).unwrap();
    put(
        "Cargo.toml",
        "[package]\nname = \"s15x\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    put(
        "Cargo.lock",
        "version = 4\n\n[[package]]\nname = \"s15x\"\nversion = \"0.1.0\"\n",
    );
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&work)
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?}: {out:?}");
    };
    let commit = |author: &str, subject: &str| {
        git(&["add", "-A"]);
        let name = format!("user.name={author}");
        git(&[
            "-c",
            &name,
            "-c",
            "user.email=x@local",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            subject,
        ]);
    };
    git(&["init", "-q"]);
    put("src/lib.rs", lib);
    put(
        "src/main.rs",
        "fn main() {\n    println!(\"{}\", s15x::base());\n}\n",
    );
    commit("subdollarbench", "stage 6: Transactions [pass]");
    for (n, name) in [(7, "seven"), (8, "eight")] {
        put(
            &format!("src/{name}.rs"),
            &format!("pub fn {name}() -> i32 {{ {n} }}\n"),
        );
        let text = std::fs::read_to_string(work.join("src/lib.rs")).unwrap();
        put("src/lib.rs", &format!("{text}pub mod {name};\n"));
        commit("sdb-agent", &format!("stage {n}: the agent's own commit"));
        commit("subdollarbench", &format!("stage {n}: ticket [pass]"));
    }
    put(
        "src/main.rs",
        "fn main() {\n    println!(\"{}\", s15x::seven::seven() + s15x::eight::eight());\n}\n",
    );
    commit("subdollarbench", "stage 9: Constraints [pass]");
    put("tools/want.txt", "15\n");
    put("test.sh", test_sh);
    put(
        "tests/cover.rs",
        "#[test]\nfn cover() {\n    let out = std::process::Command::new(env!(\"CARGO_BIN_EXE_s15x\")).output().unwrap();\n    assert!(out.status.success());\n    assert_eq!(s15x::base(), 1);\n}\n",
    );
    commit(
        "sdb-agent",
        "stage 8: a later agent commit with a harness-like subject",
    );
    let sm = SandboxManager::with_id(&id);
    let _guard = RunGuard::new(SandboxManager::with_id(&id));
    sm.cleanup();
    let logger = Arc::new(RecordingLogger::default());
    let res = run_tests_gate_blocking(sm, work, logger.clone(), true);
    let _ = std::fs::remove_dir_all(&dir);
    (res, logger.text())
}

const R100_LIB: &str = "pub fn base() -> i32 { 1 }\n";
/// A black-box suite with a helper file outside `tests/`.
const R100_SENSITIVE: &str = "#!/bin/sh\nset -eu\ntest -f tools/want.txt\ncargo build -q --release --offline --locked\n[ \"$(./target/release/s15x)\" = \"$(cat tools/want.txt)\" ]\n";

/// R102-9: a crafted tree whose stage commit names `a/../../x.txt`. The
/// whole-file fallback must not join that name onto the scenario; the
/// sentinel outside the workspace stays.
#[test]
fn r102_d9_revert_never_writes_outside() {
    use crate::sandbox::docker::{RunGuard, SandboxManager};
    let id = format!("r102-d9-{}", std::process::id());
    let dir = std::env::temp_dir().join(&id);
    let _ = std::fs::remove_dir_all(&dir);
    let work = dir.join("workspace");
    std::fs::create_dir_all(work.join("src")).unwrap();
    std::fs::create_dir_all(work.join("tests")).unwrap();
    std::fs::create_dir_all(work.join("tools")).unwrap();
    std::fs::create_dir_all(work.join("a")).unwrap();
    let put = |f: &str, text: &str| std::fs::write(work.join(f), text).unwrap();
    put(
        "Cargo.toml",
        "[package]\nname = \"s15x\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    put(
        "Cargo.lock",
        "version = 4\n\n[[package]]\nname = \"s15x\"\nversion = \"0.1.0\"\n",
    );
    let git = |args: &[&str]| -> String {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&work)
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let commit = |author: &str, subject: &str| {
        git(&["add", "-A"]);
        let name = format!("user.name={author}");
        git(&[
            "-c",
            &name,
            "-c",
            "user.email=x@local",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            subject,
        ]);
    };
    git(&["init", "-q"]);
    put("src/lib.rs", R100_LIB);
    put(
        "src/main.rs",
        "fn main() {\n    println!(\"{}\", s15x::base());\n}\n",
    );
    commit("subdollarbench", "stage 6: Transactions [pass]");
    for (n, name) in [(7, "seven"), (8, "eight")] {
        put(
            &format!("src/{name}.rs"),
            &format!("pub fn {name}() -> i32 {{ {n} }}\n"),
        );
        let text = std::fs::read_to_string(work.join("src/lib.rs")).unwrap();
        put("src/lib.rs", &format!("{text}pub mod {name};\n"));
        commit("sdb-agent", &format!("stage {n}: the agent's own commit"));
        commit("subdollarbench", &format!("stage {n}: ticket [pass]"));
    }
    put(
        "src/main.rs",
        "fn main() {\n    println!(\"{}\", s15x::seven::seven() + s15x::eight::eight());\n}\n",
    );
    commit("subdollarbench", "stage 9: Constraints [pass]");
    put("tools/want.txt", "15\n");
    put("test.sh", R100_SENSITIVE);
    put(
        "tests/cover.rs",
        "#[test]\nfn cover() {\n    let out = std::process::Command::new(env!(\"CARGO_BIN_EXE_s15x\")).output().unwrap();\n    assert!(out.status.success());\n    assert_eq!(s15x::base(), 1);\n}\n",
    );
    put("a/keep.txt", "k\n");
    commit(
        "sdb-agent",
        "stage 8: a later agent commit with a harness-like subject",
    );
    // The crafted tree: a/../../x.txt, via nested `..` tree entries git
    // itself accepts.
    std::fs::write(work.join("f"), "x\n").unwrap();
    let blob = git(&["hash-object", "-w", "f"]);
    let mktree = |line: &str| -> String {
        use std::io::Write;
        use std::process::Stdio;
        let mut child = std::process::Command::new("git")
            .args(["mktree"])
            .current_dir(&work)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(line.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{line}");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let t1 = mktree(&format!("100644 blob {blob}\toutside.txt\n"));
    let t2 = mktree(&format!("040000 tree {t1}\t..\n"));
    let t3 = mktree(&format!("040000 tree {t2}\t..\n"));
    let root = mktree(&format!("040000 tree {t3}\ta\n"));
    let parent = git(&["rev-parse", "HEAD"]);
    let crafted = git(&[
        "-c",
        "user.name=subdollarbench",
        "-c",
        "user.email=x@local",
        "commit-tree",
        &root,
        "-p",
        &parent,
        "-m",
        "stage 8: crafted",
    ]);
    git(&["update-ref", "HEAD", &crafted]);
    let outside = dir.join("outside.txt");
    std::fs::write(&outside, "precious\n").unwrap();
    let sm = SandboxManager::with_id(&id);
    let _guard = RunGuard::new(SandboxManager::with_id(&id));
    sm.cleanup();
    let logger = Arc::new(RecordingLogger::default());
    let _ = run_tests_gate_blocking(sm, work, logger, true);
    assert!(
        outside.exists(),
        "the crafted tree wrote or deleted a host file outside the workspace"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// R100 B3: mimo's case gets a verdict from the tree before ticket 8, with
/// the candidate's current suite.
#[test]
fn r100_b3_mimo_revert_is_decided() {
    let (res, log) = r100_b3_gate("mimo", R100_SENSITIVE, R100_LIB);
    assert!(res.result.passed, "{:?}\n{log}", res.result.error);
    assert!(
        log.contains("the reverted copy does not compile"),
        "the fixture must defeat both feature reverts: {log}"
    );
    assert!(
        log.contains("src/ as before ticket 8): the suite goes red"),
        "{log}"
    );
}

/// R100 B3: a suite that stays green on the reverted tree fails ticket 15.
#[test]
fn r100_b3_insensitive_suite_fails() {
    let sh = "#!/bin/sh\nset -eu\ntest -f tools/want.txt\ncargo build -q --release --offline --locked\n./target/release/s15x >/dev/null\n";
    let (res, log) = r100_b3_gate("toothless", sh, R100_LIB);
    assert!(!res.result.passed && !res.infra, "{log}");
    let why = res.result.error.unwrap_or_default();
    assert!(
        why.contains("stayed green with src/ as before ticket 8"),
        "{why}"
    );
}

/// R100-13: nothing decides (the tests live in `src/`, or the suite never
/// ends on the reverted tree): the harness's fault, not a zero.
#[test]
fn r100_b3_undecided_is_a_fault() {
    let lib = format!(
        "{R100_LIB}#[cfg(test)]\nmod tests {{\n    #[test]\n    fn t() {{ assert_eq!(super::base(), 1); }}\n}}\n"
    );
    let sh = "#!/bin/sh\nset -eu\ncargo test -q --release --offline --locked --lib\n";
    let (res, log) = r100_b3_gate("undecided", sh, &lib);
    assert!(
        !res.result.passed && res.infra,
        "{:?}\n{log}",
        res.result.error
    );
    assert!(log.contains("it decides nothing"), "{log}");
}

/// R100 B5: a repair's cache writes reach the recorded stage totals.
#[test]
fn r100_b5_repair_cache_writes() {
    let mut stage = crate::sandbox::agent::OmpSessionStats::default();
    let repair = crate::sandbox::agent::OmpSessionStats {
        cache_write_tokens: 1234,
        ..Default::default()
    };
    absorb_repair_cache_writes(&mut stage, &repair);
    absorb_repair_cache_writes(&mut stage, &repair);
    assert_eq!(stage.cache_write_tokens, 2468);
}

/// R100 B1: a dead billing proxy is a harness fault even after a turn.
#[test]
fn r100_b1_proxy_gone_not_graded() {
    let e = anyhow::Error::new(crate::sandbox::agent::OmpExecutionError {
        message: "billing proxy exited mid-run; the run's bill is unknown".to_string(),
        started: true,
        partial_stats: Default::default(),
    });
    let (billing, provider, harness) = agent_error_end_for_test(&e);
    assert!(billing.is_none(), "a dead proxy is not a billing trip");
    assert!(provider.is_none(), "a dead proxy is not a provider fault");
    assert!(
        harness.as_deref().unwrap_or("").contains("billing proxy"),
        "{harness:?}"
    );
}

/// R102 D3d: a dead connection to our own egress proxy is an infrastructure
/// fault with the `infra: egress` marker the grid retries on; the provider's
/// own dead connection stays a provider fault.
#[test]
fn r102_d3d_local_egress_is_infra_not_provider() {
    let local = anyhow::Error::new(crate::sandbox::agent::OmpProviderFaultError {
        reason: "the local egress proxy failed after 2 resumes".to_string(),
        partial_stats: Default::default(),
        started: true,
        local_egress: true,
    });
    let (billing, provider, harness) = agent_error_end_for_test(&local);
    assert!(billing.is_none());
    assert!(provider.is_none(), "the local proxy is not the provider");
    let harness = harness.expect("an infrastructure fault");
    assert!(harness.starts_with("infra: egress: "), "{harness}");

    let provider_side = anyhow::Error::new(crate::sandbox::agent::OmpProviderFaultError {
        reason: "provider transport failed after 2 resumes".to_string(),
        partial_stats: Default::default(),
        started: true,
        local_egress: false,
    });
    let (_, provider, harness) = agent_error_end_for_test(&provider_side);
    assert!(provider.is_some());
    assert!(harness.is_none());
}

/// Run keys (DECISIONS #44): a paid cell never runs on the account key.
/// Without a management key, or after two failed mints, it is an error
/// (the pipeline turns it into an infra fault); an unrequired run falls
/// back loudly; eval-only mints nothing.
#[tokio::test]
async fn run_keys_paid_cell_never_uses_the_account_key() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let logger = RecordingLogger::default();
    let calls = AtomicU32::new(0);
    let failing = || {
        calls.fetch_add(1, Ordering::SeqCst);
        async { Err::<crate::cost::keys::RunKey, _>(anyhow::anyhow!("mint run key -> 500")) }
    };
    let err = acquire_run_key_for_test(true, false, true, failing, &logger)
        .await
        .err()
        .expect("a paid cell must not fall back after a failed mint");
    assert!(err.contains("could not be minted"), "{err}");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "a failed mint is retried once"
    );
    let err = acquire_run_key_for_test(true, false, false, failing, &logger)
        .await
        .err()
        .expect("a paid cell needs the management key");
    assert!(err.contains("OPENROUTER_MGMT_KEY"), "{err}");
    // Not required (a plain operator run): a loud fall back.
    calls.store(0, Ordering::SeqCst);
    assert!(
        acquire_run_key_for_test(false, false, true, failing, &logger)
            .await
            .unwrap()
            .is_none()
    );
    assert!(logger.contains("fail-open"));
    // Eval-only: no agent, no mint.
    calls.store(0, Ordering::SeqCst);
    assert!(acquire_run_key_for_test(true, true, true, failing, &logger)
        .await
        .unwrap()
        .is_none());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    // A second attempt that succeeds is used.
    calls.store(0, Ordering::SeqCst);
    let flaky = || {
        let n = calls.fetch_add(1, Ordering::SeqCst);
        async move {
            if n == 0 {
                Err(anyhow::anyhow!("timeout"))
            } else {
                Ok(crate::cost::keys::RunKey {
                    key: "k".to_string(),
                    hash: "h".to_string(),
                })
            }
        }
    };
    let rk = acquire_run_key_for_test(true, false, true, flaky, &logger)
        .await
        .unwrap()
        .expect("the retry's key");
    assert_eq!(rk.hash, "h");
}

/// Run keys: `sql-cell.sh` gives a non-rehearsal cell the management key
/// and the requirement.
#[test]
fn run_keys_cell_script_requires_them() {
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/sql-cell.sh"),
    )
    .unwrap();
    assert!(text.contains("export OPENROUTER_MGMT_KEY=\"$MGMT_KEY\""));
    let req = text
        .find("export SDB_REQUIRE_RUN_KEY=1")
        .expect("the cell requires run keys");
    let guard = text[..req].rfind("if [[ \"$REHEARSAL\" != \"1\" ]]; then");
    assert!(
        guard.is_some_and(|g| req - g < 80),
        "the requirement is outside the non-rehearsal guard"
    );
}
