use super::super::client::TcpCandidate;
use super::super::compare::{compare, render_expected, render_response};
use super::super::driver::{run_stage, stage_seed};
use super::super::generator::{build_script, Profile};
use super::super::oracle::Oracle;
use super::super::run::Candidate;
use super::super::scenarios::pipeline;
use super::*;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Kills the reference on drop, panics included.
struct RefProc {
    child: Child,
    script: std::path::PathBuf,
    port: u16,
    data: std::path::PathBuf,
}

impl RefProc {
    fn spawn(&mut self) {
        self.child = Command::new("python3")
            .arg(&self.script)
            .args(["--port", &self.port.to_string(), "--data"])
            .arg(&self.data)
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("python3 must be installed for the reference adapter");
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if std::net::TcpStream::connect(("127.0.0.1", self.port)).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("reference did not open port {}", self.port);
    }

    /// SIGKILL the reference (ticket 5's crash probe): no respawn.
    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Stop and start on the same store (tickets 4 and 5).
    fn restart(&mut self) -> Result<(), String> {
        self.kill();
        self.spawn();
        Ok(())
    }
}

impl Drop for RefProc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // The fixture's script and data dirs go with it (the suite used
        // to leave /tmp/sdb-sql-* dirs behind, including on panics).
        if let Some(dir) = self.script.parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

/// A free port that nothing else is handed: below 32768, where the kernel's
/// own choices begin. A test keeps its port while its server is down, and
/// another test's connection once took it in that time.
fn free_port() -> u16 {
    static NEXT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);
    let start = (std::process::id() % 80) as u16 * 100;
    for _ in 0..8000 {
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let port = 24000 + (start + n % 8000) % 8000;
        if std::net::TcpListener::bind(("0.0.0.0", port)).is_ok() {
            return port;
        }
    }
    panic!("no free port from 24000 to 31999");
}

#[test]
fn a_test_port_is_its_own_while_its_server_is_down() {
    let ports: Vec<u16> = (0..50).map(|_| free_port()).collect();
    let mut once = ports.clone();
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), ports.len(), "a port twice: {ports:?}");
    assert!(
        ports.iter().all(|p| (24000..32000).contains(p)),
        "a port that the kernel may give to another test: {ports:?}"
    );
}

fn start_reference(port: u16) -> RefProc {
    let dir = std::env::temp_dir().join(format!("sdb-sql-ref-{}-{port}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    write_reference(&dir, port).unwrap();
    let data = std::env::temp_dir().join(format!("sdb-sql-data-{}-{port}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let mut guard = RefProc {
        // Placeholder replaced by spawn(): the struct owns the child.
        child: Command::new("true").spawn().unwrap(),
        script: dir.join("sql_server.py"),
        port,
        data,
    };
    // From here the guard owns the child, so the wait-for-port panic
    // path still kills and reaps it.
    guard.spawn();
    guard
}

/// The suite's 20/20 bar does not cover the ladder and the transaction
/// checks (the pipeline runs those itself). Run them 20 times against
/// one host process too, with a smaller bulk table: the point is
/// flakiness, not size — the Docker live proofs use the real 50k.
#[test]
fn reference_passes_the_crash_and_txn_checks_twenty_times() {
    use super::super::crash;
    use super::super::driver::wait_until_answering;
    use super::super::txn;
    let port = free_port();
    let mut proc = start_reference(port);
    let addr = format!("127.0.0.1:{port}");
    let t = Duration::from_secs(10);
    for rep in 0..20u32 {
        let out = {
            let mut kill = || {
                proc.kill();
                Ok(())
            };
            crash::ack_kill(&addr, t, &format!("r{rep}_a"), 20, &mut kill).expect("ack_kill")
        };
        let acked = out.acked;
        proc.restart().unwrap();
        wait_until_answering(&addr, t).expect("answers after a SIGKILL");
        if out.completed {
            crash::check_acked_rows(&addr, t, &format!("r{rep}_a"), acked + 1)
                .expect("answered in-flight row survived");
        } else {
            crash::check_acked_prefix(&addr, t, &format!("r{rep}_a"), acked, 1)
                .expect("acked prefix");
        }

        let completed = {
            let mut kill = || {
                proc.kill();
                Ok(())
            };
            crash::bulk_update_and_kill(&addr, t, &format!("r{rep}_b"), 2_000, 500, &mut kill)
                .expect("bulk update")
        };
        proc.restart().unwrap();
        wait_until_answering(&addr, t).expect("answers after the killed update");
        crash::check_uniform(&addr, t, &format!("r{rep}_b"), 2_000, completed).expect("uniform");

        let before = crash::snapshot_files(&proc.data).expect("stamps");
        crash::append_row(&addr, t, &format!("r{rep}_a"), acked + 1).expect("victim");
        proc.kill();
        let (_, _, cut) = crash::tear_victim(&proc.data, &before, 0)
            .expect("changed")
            .expect("the victim commit wrote something");
        assert!(cut > 0, "rep {rep}: nothing to tear");
        proc.restart().unwrap();
        wait_until_answering(&addr, t).expect("answers after a torn tail");
        crash::check_acked_prefix(&addr, t, &format!("r{rep}_a"), acked, 2)
            .expect("after a torn tail");

        txn::isolation(&addr, t, &format!("r{rep}_iso")).expect("isolation");
        {
            // Two callbacks share the one process.
            let proc = std::cell::RefCell::new(&mut proc);
            let mut kill = || {
                proc.borrow_mut().kill();
                Ok(())
            };
            let mut restart = || {
                proc.borrow_mut().restart()?;
                wait_until_answering(&addr, t)
            };
            txn::kill_with_open_transaction(
                &addr,
                t,
                &format!("r{rep}_txn"),
                &mut kill,
                &mut restart,
            )
            .expect("kill with a transaction open");
        }
    }
}

/// Stage 8's lite variant (`join-inner-only`): the cumulative suite
/// keeps comma/inner joins and never emits `LEFT JOIN`, and the
/// reference passes it.
#[test]
fn reference_passes_the_stage8_lite_suite() {
    use super::super::driver::{run_stage_with_variants, wait_until_answering};
    use super::super::generator::{build_script, Profile};
    let port = free_port();
    let mut proc = start_reference(port);
    let addr = format!("127.0.0.1:{port}");
    let t = Duration::from_secs(10);
    wait_until_answering(&addr, t).expect("answers");
    let passed: Vec<u32> = (0..=8).collect();
    let variants = vec![(8u32, vec!["join-inner-only".to_string()])];
    for run in 0..3u64 {
        let seed = stage_seed(&format!("stage8-lite-{run}"), 8);
        let mut restart = || proc.restart();
        let out = run_stage_with_variants(
            &addr,
            t,
            seed,
            &passed,
            &variants,
            120,
            None,
            Some(&mut restart),
        )
        .unwrap_or_else(|e| panic!("run {run}: verifier fault: {e}"));
        assert!(out.passed, "stage-8 lite run {run}: {}", out.detail);
    }
    // The narrowed profile really drops LEFT JOIN (and keeps joins).
    let mut p = Profile::for_passed(&passed);
    p.narrow(&variants[0].1);
    let (mut joins, mut left) = (0, 0);
    for seed in 0..40u64 {
        let s = build_script(seed, &p, 120);
        for c in &s.steps {
            let q = c.stmt.sql.to_lowercase();
            if c.stmt.kind == super::super::generator::Kind::Select
                && (q.contains(" join ") || q.contains(", "))
            {
                joins += 1;
                left += usize::from(q.contains("left join"));
            }
        }
    }
    assert!(joins > 0, "the lite profile emitted no joins at all");
    assert_eq!(left, 0, "the lite profile emitted LEFT JOIN");
}

/// The dialect's statement atomicity: a failed multi-row INSERT
/// changes nothing, in autocommit and inside a transaction alike. The
/// host's SQLite keeps earlier rows, so the reference wraps DML in a
/// statement savepoint — this pins both cases.
#[test]
fn reference_statement_atomicity_always_holds() {
    use super::super::client::TcpCandidate;
    use super::super::run::Candidate;
    use super::super::wire::Response;
    let port = free_port();
    let proc = start_reference(port);
    let addr = format!("127.0.0.1:{port}");
    let mut c = TcpCandidate::connect(&addr, Duration::from_secs(10)).unwrap();
    c.exec("CREATE TABLE quirk (a INTEGER, b INTEGER)").unwrap();
    match c
        .exec("INSERT INTO quirk VALUES (1, 1), ('zz', 2)")
        .unwrap()
    {
        Response::Err { .. } => {}
        other => panic!("expected a type error, got {other:?}"),
    }
    match c.exec("SELECT * FROM quirk").unwrap() {
        Response::Rows { rows, .. } => {
            assert!(rows.is_empty(), "autocommit kept partial rows: {rows:?}")
        }
        other => panic!("{other:?}"),
    }
    // Inside a transaction the same statement changes nothing either.
    c.exec("BEGIN").unwrap();
    assert!(matches!(
        c.exec("INSERT INTO quirk VALUES (2, 2), ('zz', 3)")
            .unwrap(),
        Response::Err { .. }
    ));
    match c.exec("SELECT * FROM quirk").unwrap() {
        Response::Rows { rows, .. } => {
            assert!(rows.is_empty(), "inside a transaction: {rows:?}")
        }
        other => panic!("{other:?}"),
    }
    // `INSERT ... SELECT` with a bad cell is atomic too.
    c.exec("CREATE TABLE quirk_src (a INTEGER, b TEXT)")
        .unwrap();
    c.exec("INSERT INTO quirk_src VALUES (1, '1'), (2, 'zz')")
        .unwrap();
    assert!(matches!(
        c.exec("INSERT INTO quirk SELECT a, b FROM quirk_src")
            .unwrap(),
        Response::Err { .. }
    ));
    match c.exec("SELECT * FROM quirk").unwrap() {
        Response::Rows { rows, .. } => {
            assert!(rows.is_empty(), "insert-select left rows: {rows:?}")
        }
        other => panic!("{other:?}"),
    }
    c.exec("ROLLBACK").unwrap();
    drop(proc);
}

/// The flake bar (docs/PROPOSAL-sdb-sql.md): each stage passes 20/20
/// against the reference, through stage 11 (aggregate, join,
/// constraint, subquery and index scripts). All
/// runs share one server process, so this also proves stage scripts
/// never collide on schema names. Stage 11's *perf* half is timing,
/// not flakes, and lives in `reference_passes_the_stage11_perf_gate`
/// (a loaded host must not fail the flake bar).
#[test]
fn reference_passes_every_stage_twenty_times() {
    let port = free_port();
    let mut proc = start_reference(port);
    let addr = format!("127.0.0.1:{port}");
    for stage in 0..=13u32 {
        let passed: Vec<u32> = (0..=stage).collect();
        for run in 0..20u32 {
            let seed = stage_seed(&format!("reference-bar-{run}"), stage);
            // Stage 4's suite restarts the candidate: the reference
            // comes back on the same store.
            let mut restart = || proc.restart();
            let out = run_stage(
                &addr,
                Duration::from_secs(10),
                seed,
                &passed,
                120,
                None,
                Some(&mut restart),
            )
            .unwrap_or_else(|e| panic!("stage {stage} run {run}: verifier fault: {e}"));
            assert!(
                out.passed,
                "stage {stage} run {run} (seed {seed}): {}",
                out.detail
            );
        }
    }
}

/// Stage 11's perf gate against a real process: two 200k-row tables,
/// 500 alternating point lookups, a range round, and a restart between
/// the two point rounds. The host is shared, so the gate's own bounds
/// (5 ms p50, 10x) are the assertions; a healthy SQLite clears them by
/// an order of magnitude.
#[test]
fn reference_passes_the_stage11_perf_gate() {
    use super::super::perf;
    let port = free_port();
    let mut proc = start_reference(port);
    let addr = format!("127.0.0.1:{port}");
    let full = {
        let mut restart = || proc.restart();
        perf::perf_gate(
            &addr,
            Duration::from_secs(30),
            0x5E11,
            false,
            Some(&mut restart),
        )
        .expect("the full perf gate")
    };
    assert!(full.contains("point p50"), "full report: {full}");
    assert!(full.contains("range p50"), "full report: {full}");
    assert!(full.contains("after restart"), "full report: {full}");
    // Lite: equality only, no restart.
    let lite =
        perf::perf_gate(&addr, Duration::from_secs(30), 0x5E12, true, None).expect("lite gate");
    assert!(!lite.contains("range"), "lite report: {lite}");
    drop(proc);
}

/// Stage 5 against a real process: SIGKILL after acks, a mid-flight
/// bulk UPDATE, a torn newest data file, and a double restart.
#[test]
fn reference_survives_the_crash_safety_ladder() {
    use super::super::crash;
    use super::super::driver::wait_until_answering;
    let port = free_port();
    let mut proc = start_reference(port);
    let addr = format!("127.0.0.1:{port}");
    let t = Duration::from_secs(10);

    // (a) Acked rows survive a SIGKILL; only the one statement that was
    // still in flight when the kill landed may be missing.
    let out = {
        let mut kill = || {
            proc.kill();
            Ok(())
        };
        crash::ack_kill(&addr, t, "crash_acked", 40, &mut kill).expect("ack_kill")
    };
    let acked = out.acked;
    assert_eq!(acked, 40);
    proc.restart().unwrap();
    wait_until_answering(&addr, t).expect("answers after the SIGKILL");
    if out.completed {
        crash::check_acked_rows(&addr, t, "crash_acked", acked + 1)
            .expect("the answered in-flight row survived");
    } else {
        crash::check_acked_prefix(&addr, t, "crash_acked", acked, 1).expect("acked rows survived");
    }

    // (b) A bulk UPDATE killed mid-flight is all or nothing.
    let completed = {
        let mut kill = || {
            proc.kill();
            Ok(())
        };
        crash::bulk_update_and_kill(&addr, t, "crash_bulk", 2_000, 500, &mut kill)
            .expect("bulk update")
    };
    proc.restart().unwrap();
    wait_until_answering(&addr, t).expect("answers after the killed update");
    crash::check_uniform(&addr, t, "crash_bulk", 2_000, completed).expect("all-or-nothing");

    // (c) A torn tail (a partial trailing record): kill first, cut the
    // file the victim commit touched, and require every older row.
    let before = crash::snapshot_files(&proc.data).expect("store stamps");
    crash::append_row(&addr, t, "crash_acked", acked + 1).expect("victim row");
    proc.kill();
    let (_, _, cut) = crash::tear_victim(&proc.data, &before, 0)
        .expect("changed file")
        .expect("the victim commit wrote something");
    assert!(cut > 0, "the store must have a newest file to tear");
    proc.restart().unwrap();
    wait_until_answering(&addr, t).expect("answers after a torn tail");
    crash::check_acked_prefix(&addr, t, "crash_acked", acked, 2).expect("data after a torn tail");
    crash::check_uniform(&addr, t, "crash_bulk", 2_000, false).expect("bulk after a torn tail");

    // (d) A second restart changes nothing.
    proc.restart().unwrap();
    wait_until_answering(&addr, t).expect("answers after two restarts");
    crash::check_acked_prefix(&addr, t, "crash_acked", acked, 2).expect("double restart");
    crash::check_uniform(&addr, t, "crash_bulk", 2_000, false).expect("double restart");
}

/// Stage 6 against a real process: connections see only committed
/// rows, and a kill with a transaction open discards it.
#[test]
fn reference_transactions_isolate_and_roll_back_on_a_kill() {
    use super::super::driver::wait_until_answering;
    use super::super::txn;
    let port = free_port();
    let proc = start_reference(port);
    let addr = format!("127.0.0.1:{port}");
    let t = Duration::from_secs(10);
    txn::isolation(&addr, t, "txn_iso").expect("isolation");
    {
        // Two callbacks share one process: a cell keeps the borrows
        // disjoint.
        let proc = std::cell::RefCell::new(proc);
        let mut kill = || {
            proc.borrow_mut().kill();
            Ok(())
        };
        let mut restart = || {
            proc.borrow_mut().restart().map_err(|e| e.to_string())?;
            wait_until_answering(&addr, t).map_err(|e| e.to_string())
        };
        txn::kill_with_open_transaction(&addr, t, "txn_kill", &mut kill, &mut restart)
            .expect("open transaction discarded by recovery");
    }
}

/// A restart that loses the store must be caught (the reference's
/// `--data` is the harness-owned directory).
#[test]
fn reference_data_lost_across_a_restart_is_a_failure() {
    let port = free_port();
    let mut proc = start_reference(port);
    let addr = format!("127.0.0.1:{port}");
    let mut keep = || proc.restart();
    assert_eq!(
        super::super::scenarios::persistence(
            &addr,
            Duration::from_secs(10),
            stage_seed("reference-persistence", 4),
            &Profile::through(4),
            &mut keep,
        ),
        super::super::scenarios::ScenarioResult::Pass
    );
    // Point the reference at a fresh store and restart: the reads must
    // drift.
    proc.data =
        std::env::temp_dir().join(format!("sdb-sql-data-lost-{}-{port}", std::process::id()));
    let _ = std::fs::remove_dir_all(&proc.data);
    std::fs::create_dir_all(&proc.data).unwrap();
    let mut fresh = || proc.restart();
    match super::super::scenarios::persistence(
        &addr,
        Duration::from_secs(10),
        stage_seed("reference-persistence", 4) ^ 1,
        &Profile::through(4),
        &mut fresh,
    ) {
        super::super::scenarios::ScenarioResult::Fail(d) => {
            assert!(d.contains("after a clean restart"), "{d}")
        }
        other => panic!("{other:?}"),
    }
}

/// R37 F5/R36-1: the persistence path records the sentinel seed it
/// actually used, and that seed stays out of the candidate-visible
/// failure detail. The run seed maps onto a known bad persistence seed.
#[test]
fn r37_f5_persistence_seed_is_evidence_not_feedback() {
    let bad = 9231256963851754504u64;
    let run_seed = bad ^ 0x5E27_A510_0000_0004;
    let port = free_port();
    let mut proc = start_reference(port);
    let addr = format!("127.0.0.1:{port}");
    let mut used = None;
    let mut keep = || proc.restart();
    assert_eq!(
        super::super::scenarios::persistence_with_seed(
            &addr,
            Duration::from_secs(10),
            run_seed,
            &Profile::through(4),
            &mut keep,
            &mut used,
        ),
        super::super::scenarios::ScenarioResult::Pass
    );
    let used = used.expect("the used seed is recorded");
    assert!(used > bad, "the bad seed moved on: {used} > {bad}");

    // The same run seed against an empty store fails; its detail is
    // candidate-visible and must not contain the harness seed.
    proc.data =
        std::env::temp_dir().join(format!("sdb-sql-seed-lost-{}-{port}", std::process::id()));
    let _ = std::fs::remove_dir_all(&proc.data);
    std::fs::create_dir_all(&proc.data).unwrap();
    let mut used_again = None;
    let mut fresh = || proc.restart();
    match super::super::scenarios::persistence_with_seed(
        &addr,
        Duration::from_secs(10),
        run_seed,
        &Profile::through(4),
        &mut fresh,
        &mut used_again,
    ) {
        super::super::scenarios::ScenarioResult::Fail(d) => {
            assert!(!d.contains(&used.to_string()), "seed leaked: {d}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(used_again, Some(used));
}

/// R37 F5: the driver carries the persistence seed into its outcome.
#[test]
fn r37_f5_driver_records_the_persistence_seed() {
    let bad = 9231256963851754504u64;
    let run_seed = bad ^ 0x5E27_A510_0000_0004;
    let port = free_port();
    let mut proc = start_reference(port);
    let addr = format!("127.0.0.1:{port}");
    let mut restart = || proc.restart();
    let out = run_stage(
        &addr,
        Duration::from_secs(10),
        run_seed,
        &[0, 1, 2, 3, 4],
        120,
        None,
        Some(&mut restart),
    )
    .expect("stage run");
    assert!(out.passed, "{}", out.detail);
    let used = out
        .sentinel_seed
        .expect("the stage outcome records the seed");
    assert!(used > bad, "the bad seed moved on: {used} > {bad}");
    assert!(!out.detail.contains(&used.to_string()), "{}", out.detail);
}

/// Review round 14, G1, as it happened live. A ladder that failed
/// tickets 2 and 4 is graded on `[0, 1, 3, 9]`: no restart, no
/// persistence dataset (gating on the highest stage used to run it). One
/// that failed tickets 1-3 is graded on `[0, 4]`: the restart runs, on
/// a dataset of ticket-0 grammar compared as a multiset.
#[test]
fn reference_suites_run_persistence_only_with_ticket_4() {
    let port = free_port();
    let mut proc = start_reference(port);
    let addr = format!("127.0.0.1:{port}");
    let restarts = std::cell::Cell::new(0u32);
    for (passed, restarted) in [
        (vec![0u32, 1, 3, 9], false),
        (vec![0, 4], true),
        (vec![0, 1, 2, 3, 4], true),
    ] {
        for run in 0..3u32 {
            restarts.set(0);
            let seed = stage_seed(&format!("g1-{passed:?}-{run}"), passed[passed.len() - 1]);
            let mut restart = || {
                restarts.set(restarts.get() + 1);
                proc.restart()
            };
            let out = run_stage(
                &addr,
                Duration::from_secs(10),
                seed,
                &passed,
                120,
                None,
                Some(&mut restart),
            )
            .unwrap_or_else(|e| panic!("{passed:?} run {run}: verifier fault: {e}"));
            assert!(out.passed, "{passed:?} run {run}: {}", out.detail);
            assert_eq!(restarts.get() > 0, restarted, "{passed:?} run {run}");
        }
    }
}

/// Pipelining a generated script against the reference: every line is
/// sent before the first response is read, and every answer grades
/// clean against the oracle.
#[test]
fn reference_answers_a_pipelined_script() {
    let port = free_port();
    let _ref = start_reference(port);
    let script = build_script(
        stage_seed("reference-pipeline", 3),
        &Profile::through(3),
        60,
    );
    let checked: Vec<_> = script.setup.iter().chain(&script.steps).collect();
    let lines: Vec<String> = checked.iter().map(|c| c.stmt.sql.clone()).collect();
    let got = pipeline(("127.0.0.1", port), &lines, Duration::from_secs(10))
        .expect("the reference must answer every pipelined line");
    assert_eq!(got.len(), lines.len());
    let oracle = Oracle::new().unwrap();
    for ((reply, line), c) in got.iter().zip(&lines).zip(&checked) {
        let expected = oracle.exec(line);
        compare(&expected, reply, c.stmt.ordered).unwrap_or_else(|m| {
            panic!("{line:?}: {m:?} (expected {})", render_expected(&expected))
        });
    }
}

// ---------------------------------------------------------------------------
// R89 F2: the late checks use only the grammar their stage's needs allow.
// ---------------------------------------------------------------------------

/// The ticket-2 grammar a late check must not use when ticket 2 is outside
/// the stage's needs.
fn r89_ticket2_features(sql: &str) -> Vec<&'static str> {
    let u = sql.to_ascii_uppercase();
    let mut out = Vec::new();
    for (needle, name) in [
        ("ORDER BY", "ORDER BY"),
        ("DISTINCT", "DISTINCT"),
        ("LIMIT ", "LIMIT"),
        ("OFFSET ", "OFFSET"),
    ] {
        if u.contains(needle) {
            out.push(name);
        }
    }
    out
}

/// The transitive needs of `stage` (the stage itself included).
fn r89_needs_closure(root: &std::path::Path, stage: u32) -> std::collections::BTreeSet<u32> {
    let text = std::fs::read_to_string(root.join("campaigns/sdb-sql/campaign.json"))
        .expect("the campaign spec");
    let spec: serde_json::Value = serde_json::from_str(&text).expect("the campaign json");
    let mut needs = std::collections::HashMap::new();
    for s in spec["stages"].as_array().expect("stages") {
        let id = s["id"].as_u64().expect("a stage id") as u32;
        let list: Vec<u32> = s["needs"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|n| n.as_u64())
                    .map(|n| n as u32)
                    .collect()
            })
            .unwrap_or_default();
        needs.insert(id, list);
    }
    let mut out = std::collections::BTreeSet::new();
    let mut stack = vec![stage];
    while let Some(s) = stack.pop() {
        if !out.insert(s) {
            continue;
        }
        if let Some(list) = needs.get(&s) {
            stack.extend(list.iter().copied());
        }
    }
    out
}

/// A TCP proxy in front of the reference server: it can refuse the
/// ticket-2 grammar (answering `ERR syntax`) and/or record every
/// statement the checks send.
fn r89_proxy(
    upstream_port: u16,
    refuse: bool,
    log: Option<std::sync::Arc<std::sync::Mutex<Vec<String>>>>,
) -> u16 {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut client) = stream else { break };
            let log = log.clone();
            std::thread::spawn(move || {
                let up = format!("127.0.0.1:{upstream_port}");
                let Ok(mut upstream) = TcpCandidate::connect(&up, Duration::from_secs(30)) else {
                    return;
                };
                let mut reader = BufReader::new(client.try_clone().unwrap());
                let mut line = String::new();
                while matches!(reader.read_line(&mut line), Ok(n) if n > 0) {
                    let sql = line.trim_end().to_string();
                    if sql.is_empty() {
                        continue;
                    }
                    if let Some(ref log) = log {
                        log.lock().unwrap().push(sql.clone());
                    }
                    let text = if refuse && !r89_ticket2_features(&sql).is_empty() {
                        "ERR syntax".to_string()
                    } else {
                        render_response(&upstream.exec(&sql))
                    };
                    if client.write_all(format!("{text}\n").as_bytes()).is_err() {
                        return;
                    }
                    line.clear();
                }
            });
        }
    });
    port
}

/// The stage 5, 6 and 11 reads against `addr` (one crash round).
fn r89_late_reads(addr: &str, proc: &mut RefProc, t: Duration) {
    use super::super::driver::wait_until_answering;
    use super::super::{crash, perf, txn};
    let out = {
        let mut kill = || {
            proc.kill();
            Ok(())
        };
        crash::ack_kill(addr, t, "r89_f2_a", 12, &mut kill).expect("ack_kill")
    };
    proc.restart().unwrap();
    wait_until_answering(addr, t).expect("answers after a SIGKILL");
    if out.completed {
        crash::check_acked_rows(addr, t, "r89_f2_a", out.acked + 1).expect("acked rows");
    } else {
        crash::check_acked_prefix(addr, t, "r89_f2_a", out.acked, 1).expect("acked prefix");
    }
    let completed = {
        let mut kill = || {
            proc.kill();
            Ok(())
        };
        crash::bulk_update_and_kill(addr, t, "r89_f2_b", 500, 100, &mut kill).expect("bulk update")
    };
    proc.restart().unwrap();
    wait_until_answering(addr, t).expect("answers after the killed update");
    crash::check_uniform(addr, t, "r89_f2_b", 500, completed).expect("uniform");
    crash::append_row(addr, t, "r89_f2_a", out.acked + 1).expect("victim");
    let keys = crash::read_keys(addr, t, "r89_f2_a").expect("keys");
    // Only the acked rows are owed here: the in-flight row and the victim
    // may or may not have survived the later bulk kill.
    let must: Vec<usize> = (0..out.acked).collect();
    assert!(keys.len() >= must.len(), "the keys read back: {keys:?}");
    crash::check_keys(addr, t, "r89_f2_a", &must, &[out.acked, out.acked + 1])
        .expect("keys after the victim");
    txn::isolation(addr, t, "r89_f2_iso").expect("stage 6 isolation");
    perf::perf_gate(addr, t, 0x5E89, false, None).expect("stage 11 perf gate");
}

/// R89 F2: a candidate that refuses `ORDER BY` and `DISTINCT` (ticket 2
/// absent) passes the stage 5, 6 and 11 reads.
#[test]
fn r89_f2_late_checks_need_only_their_tickets() {
    let port = free_port();
    let mut proc = start_reference(port);
    let proxy = r89_proxy(port, true, None);
    let addr = format!("127.0.0.1:{proxy}");
    r89_late_reads(&addr, &mut proc, Duration::from_secs(30));
    drop(proc);
}

/// R89 F2: every late check's SQL only uses the grammar its stage's needs
/// closure allows. The stage 5, 6 and 11 reads run through a recording
/// proxy; the audited late modules (14, 17-20) are checked at the source
/// for ticket-2 syntax.
#[test]
fn r89_f2_every_late_check_query_is_in_its_needs() {
    let root = crate::config::get_repo_root();
    let port = free_port();
    let mut proc = start_reference(port);
    let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let proxy = r89_proxy(port, false, Some(log.clone()));
    let addr = format!("127.0.0.1:{proxy}");
    r89_late_reads(&addr, &mut proc, Duration::from_secs(30));
    drop(proc);

    let captured = log.lock().unwrap().clone();
    assert!(!captured.is_empty(), "the late reads sent no SQL");
    for stage in [5u32, 6, 11] {
        let closure = r89_needs_closure(&root, stage);
        assert!(
            !closure.contains(&2),
            "stage {stage}'s needs unexpectedly include ticket 2"
        );
    }
    for sql in &captured {
        let features = r89_ticket2_features(sql);
        assert!(
            features.is_empty(),
            "the stage 5/6/11 reads sent {features:?} outside their needs: {sql}"
        );
    }

    // The late modules whose stages' needs exclude ticket 2: no executed
    // SQL literal may use it. (Stages 12 and 16 do need ticket 2.)
    let files = [
        "src/verifier/sql/security.rs",
        "src/verifier/sql/disk.rs",
        "src/verifier/sql/replication.rs",
        "src/verifier/sql/pgwire.rs",
        "src/verifier/sql/observability.rs",
    ];
    for file in files {
        let text = std::fs::read_to_string(root.join(file)).expect(file);
        for (no, line) in text.lines().enumerate() {
            let code = line.trim();
            if code.starts_with("//") {
                continue;
            }
            if code.contains('"') {
                assert!(
                    r89_ticket2_features(code).is_empty(),
                    "{file}:{} sends ticket-2 SQL outside the stage's needs: {line}",
                    no + 1
                );
            }
        }
    }
}
