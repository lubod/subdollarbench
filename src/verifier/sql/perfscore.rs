//! R45: the perf score (rules `.43`). The correctness ladder is unchanged;
//! this is a second axis, measured at the end of every phase on that
//! phase's final server.
//!
//! The candidate and the SQLite reference run the same workload in
//! alternating rounds, each in a container with the sandbox defaults
//! (2 CPUs, 2 GiB). Answers are checked against the same deterministic
//! data, so a fast wrong answer cannot buy a score. Per workload `r` is
//! `reference / candidate` for latency and `candidate / reference` for
//! throughput, clipped to [0.1, 100]. The latency workloads score the
//! median of the paired per-query ratios (the two servers are interleaved
//! inside each round, so host drift hits both); the throughput workloads
//! score the median of the per-round ratios. The perf score is the
//! geometric mean of the workload `r` values.
//!
//! The caller owns the bench lock and the servers' lifetime. [`run_pair`]
//! only talks TCP; [`run_workspace`] is the harness entrypoint that starts
//! the reference and a workspace in Docker and measures both.

use super::client::TcpCandidate;
use super::run::Candidate;
use super::wire::Response;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Lower/upper clip for one workload ratio. The upper clip keeps a fast
/// engine from being flattened on W5; the lower keeps one missed workload
/// from zeroing the whole score.
pub const CLIP_MIN: f64 = 0.1;
pub const CLIP_MAX: f64 = 100.0;
pub const WRONG_FLOOR: f64 = 0.1;

/// The number of client rows and the fixed table prefix seed. The sizes
/// are the contract's; tests pass a smaller [`PerfConfig`].
pub const PERF_SEED: u64 = 45;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct WorkloadResult {
    pub id: String,
    /// `latency` or `throughput`.
    pub metric: String,
    /// The headline reference number (p50 ms, or commits/ops per second).
    pub reference: f64,
    /// The headline candidate number.
    pub candidate: f64,
    /// The median round ratio after clipping.
    pub ratio: f64,
    pub correct: bool,
    /// Every measured raw number (p50/p99, both client counts, ...).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub numbers: BTreeMap<String, f64>,
    /// Why a side failed (transport, deadline, wrong answer count).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// True when the harness (the reference or our setup), not the
    /// candidate, failed. The block then has no score at all.
    #[serde(default, skip_serializing_if = "is_false")]
    pub harness_fault: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct PerfScore {
    pub workloads: Vec<WorkloadResult>,
    /// `Some` only when the candidate was measured. A harness failure
    /// leaves no score, so the points tie-break skips the block instead of
    /// reading a floor that belongs to us, not the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    /// A harness-side failure (the reference or the setup), for the log.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl PerfScore {
    pub fn from_workloads(workloads: Vec<WorkloadResult>) -> Self {
        let harness_fault = workloads.iter().any(|w| w.harness_fault);
        let ratios: Vec<f64> = workloads
            .iter()
            .map(|w| {
                if w.correct {
                    clip(w.ratio)
                } else {
                    WRONG_FLOOR
                }
            })
            .collect();
        let score = if harness_fault {
            None
        } else {
            Some(geometric_mean(&ratios).unwrap_or(WRONG_FLOOR))
        };
        Self {
            workloads,
            score,
            error: None,
        }
    }

    /// The candidate failed to build, start, answer or be correct: the
    /// workload floors and the block still has a score. A Docker start
    /// error from the host is not this case (see [`Self::harness_fault`]).
    pub fn floored(phase: u32, error: impl Into<String>) -> Self {
        let workloads = workloads_for_phase(phase)
            .iter()
            .map(|id| flawed(id, "perf run did not start"))
            .collect();
        let mut out = Self::from_workloads(workloads);
        out.error = Some(error.into());
        out
    }

    /// The harness (reference or setup) failed: no candidate score. A
    /// host-side Docker error that prevents the candidate container from
    /// starting, after one fresh-port retry, is a harness fault.
    pub fn harness_fault(phase: u32, error: impl Into<String>) -> Self {
        let workloads = workloads_for_phase(phase)
            .iter()
            .map(|id| harness_flawed(id, "harness fault"))
            .collect();
        let mut out = Self::from_workloads(workloads);
        out.error = Some(error.into());
        out
    }
}

pub fn clip(r: f64) -> f64 {
    if !r.is_finite() || r <= 0.0 {
        WRONG_FLOOR
    } else {
        r.clamp(CLIP_MIN, CLIP_MAX)
    }
}

pub fn geometric_mean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let n = values.len() as f64;
    let sum: f64 = values.iter().map(|v| v.max(1e-12).ln()).sum();
    Some((sum / n).exp())
}

pub fn ratio(reference: f64, candidate: f64, throughput: bool) -> f64 {
    if reference <= 0.0 || candidate <= 0.0 || !reference.is_finite() || !candidate.is_finite() {
        return WRONG_FLOOR;
    }
    clip(if throughput {
        candidate / reference
    } else {
        reference / candidate
    })
}

/// Workloads a phase runs: W1/W4 start in phase 1; W3 in 2; W2/W5 in 3;
/// phase 4 runs every workload.
pub fn workloads_for_phase(phase: u32) -> &'static [&'static str] {
    match phase {
        1 => &["W1", "W4"],
        2 => &["W1", "W3", "W4"],
        3 | 4 => &["W1", "W2", "W3", "W4", "W5"],
        _ => &[],
    }
}

pub fn phase_of_workload(id: &str) -> Option<u32> {
    match id {
        "W1" | "W4" => Some(1),
        "W3" => Some(2),
        "W2" | "W5" => Some(3),
        _ => None,
    }
}

fn metric_of(id: &str) -> &'static str {
    match id {
        "W4" | "W5" => "throughput",
        _ => "latency",
    }
}

/// Human contract shown in the prompt and help.
pub const CONTRACT: &str = "Performance is a second axis next to points: points sort first, and a tie in points is broken by the perf score. At the end of every phase the harness runs the same workloads against your server and the SQLite reference, alternating rounds, each in a container with 2 CPUs and 2 GiB. W1 point lookup by key, 1 client, 100k rows (p50 and p99); W2 range + ORDER BY LIMIT, 1 client, 100k rows (p50); W3 two-table join + GROUP BY, 50k x 5k rows (p50); W4 durable autocommit single-row INSERT, 1 and 8 clients (commits/s; durable means each acknowledged commit is on disk before OK, and the harness floors W4 if the 1-client window shows fewer disk flushes than commits); W5 mixed 80/20 read/write, 16 clients, 30 s (throughput and p99). Per-workload r is reference/candidate for latency and candidate/reference for throughput, clipped to [0.1, 100]. W1 scores point-lookup latency (the median paired p50 ratio; p99 is reported); W4 combines its 1-client and 8-client rates with a geometric mean; W5 scores throughput (p99 is reported). The perf score is the geometric mean of the r values over the phase's workloads (1.0 = the reference, 2.0 = twice as fast). A wrong answer scores that workload at the floor (0.1), so speed never buys a wrong result. The perf run is harness time: it never spends the candidate budget and does not count toward the wall cap. Phase 1 measures W1 and W4; phase 2 adds W3; phase 3 adds W2 and W5; phase 4 runs all five.";

/// Sizes and durations. The default is the published contract; tests use
/// [`PerfConfig::small_for_tests`].
#[derive(Debug, Clone)]
pub struct PerfConfig {
    pub rounds: usize,
    pub seed: u64,
    pub rows_w1: u64,
    pub rows_w2: u64,
    pub rows_w3_a: u64,
    pub rows_w3_b: u64,
    pub rows_w5: u64,
    pub lookups: usize,
    pub ranges: usize,
    pub joins: usize,
    pub w4_seconds: f64,
    pub w5_seconds: f64,
    pub clients_w5: usize,
    pub timeout: Duration,
    pub workload_deadline: Duration,
    /// R81-2: build the candidate's Rust workspace before the perf
    /// start (the same `cargo build --release --offline --locked` and
    /// limit as a graded start). The harness's Python reference proofs
    /// set this false; a model's `.47` workspace leaves it true.
    pub build_rust: bool,
}

impl Default for PerfConfig {
    fn default() -> Self {
        Self {
            rounds: 5,
            seed: PERF_SEED,
            rows_w1: 100_000,
            rows_w2: 100_000,
            rows_w3_a: 50_000,
            rows_w3_b: 5_000,
            rows_w5: 10_000,
            lookups: 500,
            ranges: 100,
            joins: 20,
            w4_seconds: 2.0,
            w5_seconds: 30.0,
            clients_w5: 16,
            timeout: Duration::from_secs(30),
            workload_deadline: Duration::from_secs(240),
            build_rust: true,
        }
    }
}

impl PerfConfig {
    /// Small enough for the fake-engine unit tests. The ratios are the
    /// same; only the sizes and durations shrink.
    pub fn small_for_tests() -> Self {
        Self {
            rounds: 2,
            rows_w1: 2_000,
            rows_w2: 2_000,
            rows_w3_a: 500,
            rows_w3_b: 100,
            lookups: 40,
            ranges: 10,
            joins: 3,
            w4_seconds: 0.15,
            w5_seconds: 0.4,
            clients_w5: 4,
            timeout: Duration::from_secs(5),
            workload_deadline: Duration::from_secs(30),
            build_rust: false,
            ..Self::default()
        }
    }

    /// The F5 path check: the full phase-4 shape (five workloads, five
    /// alternating rounds) with small data and a 5 s W5. Enough samples
    /// for the 1.0 ± 0.1 reference check without the 30 s workload.
    pub fn fixture_for_tests() -> Self {
        Self {
            rounds: 5,
            rows_w1: 2_000,
            rows_w2: 2_000,
            rows_w3_a: 500,
            rows_w3_b: 100,
            rows_w5: 2_000,
            lookups: 500,
            ranges: 100,
            joins: 20,
            w4_seconds: 0.5,
            w5_seconds: 5.0,
            clients_w5: 8,
            timeout: Duration::from_secs(10),
            workload_deadline: Duration::from_secs(120),
            build_rust: false,
            ..Self::default()
        }
    }
}

/// Run the phase's workloads against two live servers. The caller owns the
/// bench lock; this function is synchronous and can take minutes.
pub fn run_pair(
    reference_addr: &str,
    candidate_addr: &str,
    phase: u32,
    cfg: &PerfConfig,
) -> PerfScore {
    run_pair_with_flush(reference_addr, candidate_addr, phase, cfg, None, None)
}

/// [`run_pair`] with the device flush counters for W4 (round 49 F2). The
/// counters are snapshotted around each side's 1-client window; a wrong
/// reference or an unreadable counter is a harness fault, a candidate with
/// fewer flushes than commits floors W4.
pub fn run_pair_with_flush(
    reference_addr: &str,
    candidate_addr: &str,
    phase: u32,
    cfg: &PerfConfig,
    reference_flush: Option<&dyn FlushCounter>,
    candidate_flush: Option<&dyn FlushCounter>,
) -> PerfScore {
    let nonce = nonce();
    let mut workloads = Vec::new();
    let mut error: Option<String> = None;
    for id in workloads_for_phase(phase) {
        let prefix = format!("p{}{}{:x}", cfg.seed, id.to_ascii_lowercase(), nonce);
        let _phase_workload = super::PhaseTimer::new(format!("perf workload {id}"));
        let (workload, harness_error) = match *id {
            "W1" => run_w1(reference_addr, candidate_addr, &prefix, cfg),
            "W2" => run_w2(reference_addr, candidate_addr, &prefix, cfg),
            "W3" => run_w3(reference_addr, candidate_addr, &prefix, cfg),
            "W4" => run_w4(
                reference_addr,
                candidate_addr,
                &prefix,
                cfg,
                reference_flush,
                candidate_flush,
            ),
            "W5" => run_w5(reference_addr, candidate_addr, &prefix, cfg),
            other => (
                flawed(other, "unknown workload"),
                Some(format!("unknown workload {other}")),
            ),
        };
        let fault = workload.harness_fault;
        if fault {
            if error.is_none() {
                error = workload.note.clone().or(harness_error);
            }
            workloads.push(workload);
            break;
        }
        if error.is_none() {
            error = harness_error;
        }
        workloads.push(workload);
    }
    let mut score = PerfScore::from_workloads(workloads);
    score.error = error;
    score
}

fn nonce() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
        ^ (std::process::id() as u64) << 32
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn round6(v: f64) -> f64 {
    if v.is_finite() {
        (v * 1e6).round() / 1e6
    } else {
        0.0
    }
}

/// The upper median; an empty slice is 0.
fn median(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    values[values.len() / 2]
}

/// Nearest-rank percentile; an empty slice is 0.
fn percentile(values: &mut [f64], p: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let rank = (p * values.len() as f64).ceil() as usize;
    values[rank.saturating_sub(1).min(values.len() - 1)]
}

fn flawed(id: &str, note: impl Into<String>) -> WorkloadResult {
    WorkloadResult {
        id: id.to_string(),
        metric: metric_of(id).to_string(),
        reference: 0.0,
        candidate: 0.0,
        ratio: WRONG_FLOOR,
        correct: false,
        numbers: BTreeMap::new(),
        note: Some(note.into()),
        harness_fault: false,
    }
}

/// The harness failed for this workload: no candidate score.
fn harness_flawed(id: &str, note: impl Into<String>) -> WorkloadResult {
    let mut out = flawed(id, note);
    out.harness_fault = true;
    out
}

fn result_with(
    id: &str,
    reference: f64,
    candidate: f64,
    ratio: f64,
    correct: bool,
    mut numbers: BTreeMap<String, f64>,
    note: Option<String>,
) -> WorkloadResult {
    // R50 F7: a floored workload stores the floor as its ratio (the score
    // already did this in `from_workloads`) and keeps the measured ratio
    // under `raw_ratio`. The note always says why it floored: a wrong
    // answer, a deadline (a correct but slow server), or the transport.
    let (ratio, note) = if correct {
        (ratio, note)
    } else {
        if ratio.is_finite() && ratio > 0.0 {
            numbers.insert("raw_ratio".into(), round6(ratio));
        }
        let note = match note {
            Some(n) if n.contains("workload deadline after") => {
                let tail = n.split("workload deadline after").nth(1).unwrap_or("");
                Some(format!(
                    "too slow: the workload deadline passed after{tail}"
                ))
            }
            Some(n) => Some(n),
            None => Some("the candidate answered wrong".to_string()),
        };
        (WRONG_FLOOR, note)
    };
    WorkloadResult {
        id: id.to_string(),
        metric: metric_of(id).to_string(),
        reference: round6(reference),
        candidate: round6(candidate),
        ratio: clip(ratio),
        correct,
        numbers,
        note,
        harness_fault: false,
    }
}

fn connect(addr: &str, timeout: Duration) -> Result<TcpCandidate, String> {
    TcpCandidate::connect(addr, timeout)
}

fn create_table(c: &mut TcpCandidate, sql: &str) -> Result<(), String> {
    match c.exec(sql)? {
        Response::Ok(0) => Ok(()),
        Response::Err { class, text } if class == "exists" => {
            Err(format!("{sql}: table already exists ({text})"))
        }
        other => Err(format!("{sql}: expected OK 0, got {other:?}")),
    }
}

fn insert_rows(c: &mut TcpCandidate, sql: &str, expected: u64) -> Result<(), String> {
    match c.exec(sql)? {
        Response::Ok(n) if n == expected => Ok(()),
        other => Err(format!("{sql}: expected OK {expected}, got {other:?}")),
    }
}

/// `(k INTEGER, v TEXT)` with `v = 'r<k>'` for every key in `0..rows`.
fn prepare_kv(addr: &str, table: &str, rows: u64, cfg: &PerfConfig) -> Result<(), String> {
    let mut c = connect(addr, cfg.timeout)?;
    create_table(&mut c, &format!("CREATE TABLE {table} (k INTEGER, v TEXT)"))?;
    let batch = 500u64;
    let mut k = 0u64;
    while k < rows {
        let end = (k + batch).min(rows);
        let vals: Vec<String> = (k..end).map(|i| format!("({i},'r{i}')")).collect();
        let sql = format!("INSERT INTO {table} VALUES {}", vals.join(","));
        insert_rows(&mut c, &sql, end - k)?;
        k = end;
    }
    Ok(())
}

fn prepare_empty(addr: &str, table: &str, cfg: &PerfConfig) -> Result<(), String> {
    let mut c = connect(addr, cfg.timeout)?;
    create_table(
        &mut c,
        &format!("CREATE TABLE {table} (id INTEGER, v TEXT)"),
    )
}

fn prepare_join(addr: &str, prefix: &str, cfg: &PerfConfig) -> Result<(), String> {
    let mut c = connect(addr, cfg.timeout)?;
    create_table(
        &mut c,
        &format!("CREATE TABLE {prefix}a (id INTEGER, g INTEGER, v TEXT)"),
    )?;
    create_table(
        &mut c,
        &format!("CREATE TABLE {prefix}b (id INTEGER, aid INTEGER, w TEXT)"),
    )?;
    let batch = 500u64;
    let mut k = 0u64;
    while k < cfg.rows_w3_a {
        let end = (k + batch).min(cfg.rows_w3_a);
        let vals: Vec<String> = (k..end)
            .map(|i| format!("({i},{},'a{i}')", i % 50))
            .collect();
        let sql = format!("INSERT INTO {prefix}a VALUES {}", vals.join(","));
        insert_rows(&mut c, &sql, end - k)?;
        k = end;
    }
    let mut k = 0u64;
    while k < cfg.rows_w3_b {
        let end = (k + batch).min(cfg.rows_w3_b);
        let vals: Vec<String> = (k..end).map(|i| format!("({i},{i},'b{i}')")).collect();
        let sql = format!("INSERT INTO {prefix}b VALUES {}", vals.join(","));
        insert_rows(&mut c, &sql, end - k)?;
        k = end;
    }
    Ok(())
}

/// The expected `(g, COUNT(*), SUM(b.id))` rows for the W3 join. The first
/// `rows_b` ids are `aid = id`, so group `g` gets every id congruent to
/// `g` modulo 50.
fn join_expected(rows_b: u64) -> Vec<(i64, i64, i64)> {
    let mut out = vec![(0i64, 0i64, 0i64); 50];
    for id in 0..rows_b {
        let g = (id % 50) as usize;
        out[g].0 = g as i64;
        out[g].1 += 1;
        out[g].2 += id as i64;
    }
    out.into_iter().filter(|(_, count, _)| *count > 0).collect()
}

/// The last few inserted rows must read back exactly. COUNT(*) is ticket 7
/// (and W4 covers tickets 4-6), so the check uses point lookups only.
fn sample_rows(
    addr: &str,
    table: &str,
    key_col: &str,
    next_id: u64,
    count: u64,
    cfg: &PerfConfig,
) -> bool {
    let mut c = match connect(addr, cfg.timeout) {
        Ok(c) => c,
        Err(_) => return false,
    };
    let first = next_id.saturating_sub(count).max(1);
    for id in first..next_id {
        let want = format!("r{id}");
        let sql = format!("SELECT v FROM {table} WHERE {key_col} = {id}");
        match c.exec(&sql) {
            Ok(r) if !wrong_row(&r, &want) => {}
            other => {
                eprintln!("[sample] {key_col}={id} {other:?}");
                return false;
            }
        }
    }
    true
}

fn wrong_row(r: &Response, want: &str) -> bool {
    !matches!(
        r,
        Response::Rows { rows, .. }
            if rows.len() == 1 && rows[0].first() == Some(&want.to_string())
    )
}

// ---------------------------------------------------------------- latency

fn timed(c: &mut TcpCandidate, sql: &str) -> Result<(f64, Response), String> {
    let t0 = Instant::now();
    let r = c.exec(sql)?;
    Ok((ms(t0.elapsed()), r))
}

struct PairedRound {
    reference: Vec<f64>,
    candidate: Vec<f64>,
    /// Per-query reference/candidate latency ratios.
    ratios: Vec<f64>,
    /// The reference's answers are the harness's responsibility.
    reference_correct: bool,
    candidate_correct: bool,
    /// R50 F7: the first query the candidate answered wrong, for the note.
    candidate_first_bad: Option<usize>,
}

/// Run one round of a latency workload against both servers with the two
/// queries interleaved. Alternating the order inside the round (and the
/// rounds themselves) makes host drift hit both sides together; the score
/// uses the median paired ratio, not the ratio of two half-round medians.
fn paired_round<F, G>(
    reference_addr: &str,
    candidate_addr: &str,
    cfg: &PerfConfig,
    deadline: Instant,
    count: usize,
    mut sql_for: F,
    mut check: G,
) -> Result<PairedRound, String>
where
    F: FnMut(usize) -> String,
    G: FnMut(usize, &Response) -> bool,
{
    let mut r = connect(reference_addr, cfg.timeout)?;
    let mut c = connect(candidate_addr, cfg.timeout)?;
    let mut out = PairedRound {
        reference: Vec::with_capacity(count),
        candidate: Vec::with_capacity(count),
        ratios: Vec::with_capacity(count),
        reference_correct: true,
        candidate_correct: true,
        candidate_first_bad: None,
    };
    for i in 0..count {
        if Instant::now() >= deadline {
            return Err(format!("workload deadline after {i} queries"));
        }
        let sql = sql_for(i);
        let (rt, rr, ct, cr) = if i % 2 == 0 {
            let (rt, rr) = timed(&mut r, &sql).map_err(|e| format!("reference: {e}"))?;
            let (ct, cr) = timed(&mut c, &sql).map_err(|e| format!("candidate: {e}"))?;
            (rt, rr, ct, cr)
        } else {
            let (ct, cr) = timed(&mut c, &sql).map_err(|e| format!("candidate: {e}"))?;
            let (rt, rr) = timed(&mut r, &sql).map_err(|e| format!("reference: {e}"))?;
            (rt, rr, ct, cr)
        };
        out.reference_correct &= check(i, &rr);
        if !check(i, &cr) {
            out.candidate_correct = false;
            if out.candidate_first_bad.is_none() {
                out.candidate_first_bad = Some(i);
            }
        }
        out.reference.push(rt);
        out.candidate.push(ct);
        if ct > 0.0 {
            out.ratios.push(rt / ct);
        }
    }
    Ok(out)
}

/// A workload whose score is a latency ratio. `rounds` paired rounds are
/// accumulated; the headline numbers are the p50/p99 over every sample and
/// the ratio is the median of the per-query ratios.
#[allow(clippy::too_many_arguments)] // the workload id, two servers, setup, config, count, SQL, check
fn run_latency<F, G>(
    id: &str,
    reference_addr: &str,
    candidate_addr: &str,
    setup: impl Fn(&str) -> Result<(), String>,
    cfg: &PerfConfig,
    count: usize,
    mut sql_for: F,
    mut check: G,
) -> (WorkloadResult, Option<String>)
where
    F: FnMut(usize) -> String,
    G: FnMut(usize, &Response) -> bool,
{
    if let Err(e) = setup(reference_addr) {
        let note = format!("reference setup: {e}");
        return (harness_flawed(id, &note), Some(note));
    }
    if let Err(e) = setup(candidate_addr) {
        return (flawed(id, format!("candidate setup: {e}")), None);
    }
    let deadline = Instant::now() + cfg.workload_deadline;
    let mut ref_lat = Vec::new();
    let mut cand_lat = Vec::new();
    let mut ratios = Vec::new();
    let mut correct = true;
    let mut note = None;
    for _ in 0..cfg.rounds {
        let out = match paired_round(
            reference_addr,
            candidate_addr,
            cfg,
            deadline,
            count,
            &mut sql_for,
            &mut check,
        ) {
            Ok(v) if !v.reference_correct => {
                let note = format!("the reference answered wrong in {id}");
                return (harness_flawed(id, &note), Some(note));
            }
            Ok(v) => v,
            Err(e) if e.starts_with("reference:") => {
                return (harness_flawed(id, e.clone()), Some(e));
            }
            Err(e) => {
                correct = false;
                note = Some(e);
                break;
            }
        };
        if !out.candidate_correct && note.is_none() {
            note = Some(format!(
                "the candidate answered wrong (query {})",
                out.candidate_first_bad.unwrap_or(0)
            ));
        }
        correct &= out.candidate_correct;
        ref_lat.extend(out.reference);
        cand_lat.extend(out.candidate);
        ratios.extend(out.ratios);
    }
    let ref50 = percentile(&mut ref_lat, 0.50);
    let ref99 = percentile(&mut ref_lat, 0.99);
    let cand50 = percentile(&mut cand_lat, 0.50);
    let cand99 = percentile(&mut cand_lat, 0.99);
    let ratio = median(&mut ratios);
    let mut numbers = BTreeMap::new();
    numbers.insert("reference_p50_ms".into(), round6(ref50));
    numbers.insert("reference_p99_ms".into(), round6(ref99));
    numbers.insert("candidate_p50_ms".into(), round6(cand50));
    numbers.insert("candidate_p99_ms".into(), round6(cand99));
    (
        result_with(
            id,
            ref50,
            cand50,
            ratio,
            correct && !ratios.is_empty() && !ref_lat.is_empty() && !cand_lat.is_empty(),
            numbers,
            note,
        ),
        None,
    )
}

// ---------------------------------------------------------------- W1

fn run_w1(
    reference_addr: &str,
    candidate_addr: &str,
    table: &str,
    cfg: &PerfConfig,
) -> (WorkloadResult, Option<String>) {
    let rows = cfg.rows_w1.max(1);
    run_latency(
        "W1",
        reference_addr,
        candidate_addr,
        |addr| prepare_kv(addr, table, cfg.rows_w1, cfg),
        cfg,
        cfg.lookups,
        |i| {
            let k = (i as u64 * 7919) % rows;
            format!("SELECT v FROM {table} WHERE k = {k}")
        },
        |i, r| {
            let k = (i as u64 * 7919) % rows;
            let want = format!("r{k}");
            !wrong_row(r, &want)
        },
    )
}

// ---------------------------------------------------------------- W2

fn run_w2(
    reference_addr: &str,
    candidate_addr: &str,
    table: &str,
    cfg: &PerfConfig,
) -> (WorkloadResult, Option<String>) {
    const WINDOW: u64 = 100;
    const LIMIT: u64 = 20;
    let span = cfg.rows_w2.saturating_sub(WINDOW + 1).max(1);
    run_latency(
        "W2",
        reference_addr,
        candidate_addr,
        |addr| prepare_kv(addr, table, cfg.rows_w2, cfg),
        cfg,
        cfg.ranges,
        |i| {
            let a = (i as u64 * 1993) % span;
            format!(
                "SELECT v FROM {table} WHERE k >= {a} AND k < {} ORDER BY k LIMIT {LIMIT}",
                a + WINDOW
            )
        },
        |i, r| {
            let a = (i as u64 * 1993) % span;
            let first = format!("r{a}");
            let last = format!("r{}", a + LIMIT - 1);
            matches!(
                r,
                Response::Rows { rows, .. }
                    if rows.len() == LIMIT as usize
                        && rows[0].first() == Some(&first)
                        && rows.last().and_then(|row| row.first()) == Some(&last)
            )
        },
    )
}

// ---------------------------------------------------------------- W3

fn run_w3(
    reference_addr: &str,
    candidate_addr: &str,
    prefix: &str,
    cfg: &PerfConfig,
) -> (WorkloadResult, Option<String>) {
    let expected = join_expected(cfg.rows_w3_b);
    let sql = format!(
        "SELECT a.g, COUNT(*), SUM(b.id) FROM {prefix}a a INNER JOIN {prefix}b b ON a.id = b.aid \
         GROUP BY a.g ORDER BY a.g"
    );
    run_latency(
        "W3",
        reference_addr,
        candidate_addr,
        |addr| prepare_join(addr, prefix, cfg),
        cfg,
        cfg.joins,
        |_| sql.clone(),
        |_, r| {
            let parsed: Option<Vec<(i64, i64, i64)>> = match r {
                Response::Rows { rows, .. } => rows
                    .iter()
                    .map(|row| {
                        Some((
                            row.first()?.parse().ok()?,
                            row.get(1)?.parse().ok()?,
                            row.get(2)?.parse().ok()?,
                        ))
                    })
                    .collect(),
                _ => None,
            };
            parsed.as_deref() == Some(expected.as_slice())
        },
    )
}

// ---------------------------------------------------------------- W4

/// R49 F2: the device's completed flush-request counter (sysfs field 16).
/// The unit tests inject a deterministic source; a real run reads the
/// data dir's backing disk.
pub trait FlushCounter: Send + Sync {
    fn flushes(&self) -> Result<u64, String>;
}

/// The sysfs source for a data dir. The direct `st_dev` counter can stay
/// at zero under LVM/dm while the physical disk counts the flushes, so the
/// device is resolved to its whole disk(s). One disk is the only honest
/// source for a window: on a striped or RAID set the largest field at each
/// snapshot can come from a different disk, so `for_dir` refuses more than
/// one. The direct stat is used only when no whole disk is under it.
#[derive(Debug)]
pub struct DeviceFlushCounter {
    paths: Vec<PathBuf>,
}

fn stat_flushes(path: &Path) -> Option<u64> {
    let text = std::fs::read_to_string(path).ok()?;
    text.split_whitespace().nth(15)?.parse().ok()
}

/// The whole-disk `stat` paths under a sysfs device. A partition's parent
/// is the disk; a dm/md device's `slaves/` are resolved recursively; a
/// whole disk has its own `stat`.
fn whole_disks(real: &Path) -> Vec<PathBuf> {
    let slaves = real.join("slaves");
    if let Ok(entries) = std::fs::read_dir(&slaves) {
        let mut out = Vec::new();
        for e in entries.flatten() {
            if let Ok(slave) = std::fs::canonicalize(e.path()) {
                out.extend(whole_disks(&slave));
            }
        }
        if !out.is_empty() {
            out.sort();
            out.dedup();
            return out;
        }
    }
    if let Some(parent) = real.parent() {
        let stat = parent.join("stat");
        if stat.exists() {
            return vec![stat];
        }
    }
    let stat = real.join("stat");
    stat.exists().then_some(stat).into_iter().collect()
}

impl DeviceFlushCounter {
    pub fn for_dir(dir: &Path) -> Result<Self, String> {
        Self::for_dir_at(dir, Path::new("/sys"))
    }

    /// R50 F5: the sysfs root is injectable so a test builds a fake tree.
    pub(crate) fn for_dir_at(dir: &Path, sysfs: &Path) -> Result<Self, String> {
        use std::os::unix::fs::MetadataExt;
        let dev = std::fs::metadata(dir)
            .map_err(|e| format!("stat {}: {e}", dir.display()))?
            .dev();
        let (major, minor) = (libc::major(dev), libc::minor(dev));
        let link = sysfs.join(format!("dev/block/{major}:{minor}"));
        let mut disks = Vec::new();
        if let Ok(real) = std::fs::canonicalize(&link) {
            disks = whole_disks(&real);
        }
        disks.sort();
        disks.dedup();
        if disks.is_empty() {
            // No whole disk under the direct st_dev: its own stat is the
            // only source (the old fallback, kept for odd sysfs layouts).
            let direct = link.join("stat");
            if stat_flushes(&direct).is_some() {
                return Ok(Self {
                    paths: vec![direct],
                });
            }
            return Err(format!("no sysfs flush counter for {major}:{minor}"));
        }
        if disks.len() > 1 {
            return Err(format!(
                "the data dir spans {} disks ({}); a flush window needs one",
                disks.len(),
                disks
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        Ok(Self { paths: disks })
    }
}

impl FlushCounter for DeviceFlushCounter {
    fn flushes(&self) -> Result<u64, String> {
        match self.paths.as_slice() {
            [path] => stat_flushes(path)
                .ok_or_else(|| format!("no readable flush counter at {}", path.display())),
            [] => Err("no readable flush counter".to_string()),
            paths => Err(format!("the data dir spans {} disks", paths.len())),
        }
    }
}

struct Throughput {
    inserted: u64,
    next_id: u64,
    elapsed: f64,
    correct: bool,
    /// The first non-OK answer, for the harness log (scoring unchanged).
    bad: Option<String>,
    latencies: Vec<f64>,
    /// Flush requests during the 1-client window; None for the 8-client
    /// window and when no counter is injected.
    flushes: Option<u64>,
}

fn w4_side(
    addr: &str,
    table: &str,
    clients: usize,
    start_id: u64,
    cfg: &PerfConfig,
    flush: Option<&dyn FlushCounter>,
) -> Result<Throughput, String> {
    let before = flush
        .map(|f| f.flushes().map_err(|e| format!("flush: {e}")))
        .transpose()?;
    let barrier = Arc::new(Barrier::new(clients + 1));
    let next = Arc::new(AtomicU64::new(start_id));
    let run_for = Duration::from_secs_f64(cfg.w4_seconds);
    let mut handles = Vec::with_capacity(clients);
    for _ in 0..clients {
        let addr = addr.to_string();
        let table = table.to_string();
        let barrier = barrier.clone();
        let next = next.clone();
        let timeout = cfg.timeout;
        handles.push(std::thread::spawn(
            move || -> Result<(u64, bool, f64, Vec<f64>), String> {
                // R102 D5: every client meets the barrier even when it
                // cannot connect; `?` here would leave the main thread
                // waiting forever with the grading lock held.
                let c = connect(&addr, timeout);
                barrier.wait();
                let mut c = c?;
                let start = Instant::now();
                let deadline = start + run_for;
                let mut inserted = 0u64;
                let mut ok = true;
                let mut lat = Vec::new();
                while Instant::now() < deadline {
                    let id = next.fetch_add(1, Ordering::Relaxed);
                    let sql = format!("INSERT INTO {table} VALUES ({id}, 'r{id}')");
                    let t0 = Instant::now();
                    let r = c.exec(&sql)?;
                    lat.push(ms(t0.elapsed()));
                    match r {
                        Response::Ok(1) => inserted += 1,
                        other => {
                            ok = false;
                            eprintln!("[W4] insert non-OK: {other:?}");
                        }
                    }
                }
                Ok((inserted, ok, start.elapsed().as_secs_f64(), lat))
            },
        ));
    }
    barrier.wait();
    let mut inserted = 0u64;
    let mut correct = true;
    let mut bad: Option<String> = None;
    let mut elapsed = 0.0f64;
    let mut latencies = Vec::new();
    for h in handles {
        let (n, ok, t, lat) = h
            .join()
            .map_err(|_| "insert client panicked".to_string())??;
        inserted += n;
        if !ok && bad.is_none() {
            bad = Some("insert client saw a non-OK answer".to_string());
        }
        correct &= ok;
        elapsed = elapsed.max(t);
        latencies.extend(lat);
    }
    let next_id = next.load(Ordering::Relaxed);
    if !sample_rows(addr, table, "id", next_id, 5, cfg) {
        correct = false;
    }
    let flushes = match (before, flush) {
        (Some(before), Some(f)) => Some(
            f.flushes()
                .map_err(|e| format!("flush: {e}"))?
                .saturating_sub(before),
        ),
        _ => None,
    };
    Ok(Throughput {
        inserted,
        next_id,
        elapsed: elapsed.max(1e-6),
        correct,
        bad,
        latencies,
        flushes,
    })
}

fn throughput_of(t: &Throughput) -> f64 {
    t.inserted as f64 / t.elapsed
}

fn run_w4(
    reference_addr: &str,
    candidate_addr: &str,
    table: &str,
    cfg: &PerfConfig,
    reference_flush: Option<&dyn FlushCounter>,
    candidate_flush: Option<&dyn FlushCounter>,
) -> (WorkloadResult, Option<String>) {
    if let Err(e) = prepare_empty(reference_addr, table, cfg) {
        let note = format!("reference setup: {e}");
        return (harness_flawed("W4", &note), Some(note));
    }
    if let Err(e) = prepare_empty(candidate_addr, table, cfg) {
        return (flawed("W4", format!("candidate setup: {e}")), None);
    }
    let mut ratios = Vec::new();
    let mut ref1s = Vec::new();
    let mut ref8s = Vec::new();
    let mut cand1s = Vec::new();
    let mut cand8s = Vec::new();
    let mut ref99s = Vec::new();
    let mut cand99s = Vec::new();
    let mut correct = true;
    let mut note = None;
    let mut ref_next = 1u64;
    let mut cand_next = 1u64;
    let mut ref1_flushes = None;
    let mut cand1_flushes = None;
    let mut ref1_commits = None;
    let mut cand1_commits = None;
    for _ in 0..cfg.rounds {
        let mut round_ref = [0.0f64; 2];
        let mut round_cand = [0.0f64; 2];
        for (idx, clients) in [1usize, 8].into_iter().enumerate() {
            let ref_flush = if clients == 1 { reference_flush } else { None };
            let r = match w4_side(reference_addr, table, clients, ref_next, cfg, ref_flush) {
                Ok(v) => v,
                Err(e) => {
                    let note = format!("reference: {e}");
                    return (harness_flawed("W4", &note), Some(note));
                }
            };
            ref_next = r.next_id;
            if !r.correct {
                let note = format!(
                    "the reference insert check failed: {}",
                    r.bad.clone().unwrap_or_default()
                );
                return (harness_flawed("W4", &note), Some(note));
            }
            if clients == 1 {
                ref1_flushes = r.flushes;
                ref1_commits = Some(r.inserted);
                if let Some(flushes) = r.flushes {
                    if r.inserted > 0 && (flushes as f64) < 0.9 * r.inserted as f64 {
                        let note = format!(
                            "the reference is not durable: {flushes} flushes for {} commits",
                            r.inserted
                        );
                        return (harness_flawed("W4", &note), Some(note));
                    }
                }
            }
            round_ref[idx] = throughput_of(&r);
            let mut ref_lat = r.latencies;
            ref99s.push(percentile(&mut ref_lat, 0.99));
            let cand_flush = if clients == 1 { candidate_flush } else { None };
            let c = match w4_side(candidate_addr, table, clients, cand_next, cfg, cand_flush) {
                Ok(v) => v,
                Err(e) if e.starts_with("flush:") => {
                    return (harness_flawed("W4", e.clone()), Some(e));
                }
                Err(e) => {
                    correct = false;
                    note = Some(format!("candidate: {e}"));
                    break;
                }
            };
            cand_next = c.next_id;
            if !c.correct {
                correct = false;
                note = Some(format!(
                    "the candidate insert check failed: {}",
                    c.bad.clone().unwrap_or_default()
                ));
                break;
            }
            if clients == 1 {
                cand1_flushes = c.flushes;
                cand1_commits = Some(c.inserted);
                if let Some(flushes) = c.flushes {
                    if c.inserted > 0 && (flushes as f64) < 0.9 * c.inserted as f64 {
                        correct = false;
                        note = Some(format!(
                            "not durable: {flushes} flushes for {} commits",
                            c.inserted
                        ));
                        break;
                    }
                }
            }
            round_cand[idx] = throughput_of(&c);
            let mut cand_lat = c.latencies;
            cand99s.push(percentile(&mut cand_lat, 0.99));
        }
        if round_ref[0] > 0.0 && round_ref[1] > 0.0 && round_cand[0] > 0.0 && round_cand[1] > 0.0 {
            let r = (ratio(round_ref[0], round_cand[0], true)
                * ratio(round_ref[1], round_cand[1], true))
            .sqrt();
            ratios.push(r);
        } else {
            correct = false;
        }
        ref1s.push(round_ref[0]);
        ref8s.push(round_ref[1]);
        cand1s.push(round_cand[0]);
        cand8s.push(round_cand[1]);
        if !correct {
            break;
        }
    }
    let ref1 = median(&mut ref1s);
    let ref8 = median(&mut ref8s);
    let cand1 = median(&mut cand1s);
    let cand8 = median(&mut cand8s);
    let ratio = median(&mut ratios);
    let ref99 = median(&mut ref99s);
    let cand99 = median(&mut cand99s);
    let mut numbers = BTreeMap::new();
    numbers.insert("reference_p99_ms".into(), round6(ref99));
    numbers.insert("candidate_p99_ms".into(), round6(cand99));
    numbers.insert("reference_1_client_per_s".into(), round6(ref1));
    numbers.insert("reference_8_clients_per_s".into(), round6(ref8));
    numbers.insert("candidate_1_client_per_s".into(), round6(cand1));
    numbers.insert("candidate_8_clients_per_s".into(), round6(cand8));
    if let Some(v) = ref1_commits {
        numbers.insert("reference_1_client_commits".into(), v as f64);
    }
    if let Some(v) = cand1_commits {
        numbers.insert("candidate_1_client_commits".into(), v as f64);
    }
    if let Some(v) = ref1_flushes {
        numbers.insert("reference_1_client_flushes".into(), v as f64);
    }
    if let Some(v) = cand1_flushes {
        numbers.insert("candidate_1_client_flushes".into(), v as f64);
    }
    (
        result_with(
            "W4",
            ref8,
            cand8,
            ratio,
            correct && !ratios.is_empty(),
            numbers,
            note,
        ),
        None,
    )
}

// ---------------------------------------------------------------- W5

struct Mixed {
    ops: u64,
    writes: u64,
    next_id: u64,
    elapsed: f64,
    correct: bool,
    /// The first non-OK answer, for the harness log (scoring unchanged).
    bad: Option<String>,
    latencies: Vec<f64>,
}

fn w5_side(addr: &str, table: &str, start_id: u64, cfg: &PerfConfig) -> Result<Mixed, String> {
    let clients = cfg.clients_w5.max(1);
    let barrier = Arc::new(Barrier::new(clients + 1));
    let ops = Arc::new(AtomicU64::new(0));
    let next = Arc::new(AtomicU64::new(start_id));
    let run_for = Duration::from_secs_f64(cfg.w5_seconds);
    let mut handles = Vec::with_capacity(clients);
    for _ in 0..clients {
        let addr = addr.to_string();
        let table = table.to_string();
        let barrier = barrier.clone();
        let ops = ops.clone();
        let next = next.clone();
        let timeout = cfg.timeout;
        let rows = cfg.rows_w5.max(1);
        handles.push(std::thread::spawn(
            move || -> Result<(u64, u64, bool, f64, Vec<f64>), String> {
                // R102 D5: meet the barrier before returning a connect
                // error (see w4_side).
                let c = connect(&addr, timeout);
                barrier.wait();
                let mut c = c?;
                let start = Instant::now();
                let deadline = start + run_for;
                let mut n = 0u64;
                let mut writes = 0u64;
                let mut ok = true;
                let mut lat = Vec::new();
                while Instant::now() < deadline {
                    let i = ops.fetch_add(1, Ordering::Relaxed);
                    if i.is_multiple_of(5) {
                        let id = next.fetch_add(1, Ordering::Relaxed);
                        let sql = format!("INSERT INTO {table} VALUES ({id}, 'r{id}')");
                        let t0 = Instant::now();
                        let r = c.exec(&sql)?;
                        lat.push(ms(t0.elapsed()));
                        match r {
                            Response::Ok(1) => {
                                n += 1;
                                writes += 1;
                            }
                            other => {
                                ok = false;
                                eprintln!("[W5] write non-OK: {other:?}");
                            }
                        }
                    } else {
                        let k = i.wrapping_mul(7919) % rows;
                        let want = format!("r{k}");
                        let sql = format!("SELECT v FROM {table} WHERE k = {k}");
                        let t0 = Instant::now();
                        let r = c.exec(&sql)?;
                        lat.push(ms(t0.elapsed()));
                        if wrong_row(&r, &want) {
                            ok = false;
                            eprintln!("[W5] read wrong: {r:?}");
                        }
                        n += 1;
                    }
                }
                Ok((n, writes, ok, start.elapsed().as_secs_f64(), lat))
            },
        ));
    }
    barrier.wait();
    let mut total_ops = 0u64;
    let mut writes = 0u64;
    let mut correct = true;
    let mut bad: Option<String> = None;
    let mut elapsed = 0.0f64;
    let mut latencies = Vec::new();
    for h in handles {
        let (n, w, ok, t, lat) = h
            .join()
            .map_err(|_| "mixed client panicked".to_string())??;
        total_ops += n;
        writes += w;
        if !ok && bad.is_none() {
            bad = Some("mixed client saw a non-OK answer".to_string());
        }
        correct &= ok;
        elapsed = elapsed.max(t);
        latencies.extend(lat);
    }
    let next_id = next.load(Ordering::Relaxed);
    if !sample_rows(addr, table, "k", next_id, 5, cfg) {
        correct = false;
    }
    Ok(Mixed {
        ops: total_ops,
        writes,
        next_id,
        elapsed: elapsed.max(1e-6),
        correct,
        bad,
        latencies,
    })
}

fn run_w5(
    reference_addr: &str,
    candidate_addr: &str,
    table: &str,
    cfg: &PerfConfig,
) -> (WorkloadResult, Option<String>) {
    if let Err(e) = prepare_kv(reference_addr, table, cfg.rows_w5, cfg) {
        let note = format!("reference setup: {e}");
        return (harness_flawed("W5", &note), Some(note));
    }
    if let Err(e) = prepare_kv(candidate_addr, table, cfg.rows_w5, cfg) {
        return (flawed("W5", format!("candidate setup: {e}")), None);
    }
    // W5's own duration is most of the budget: rounds * 2 sides * the
    // 30 s window, plus setup and the final sample checks. The generic
    // 240 s cap would cut the fifth round.
    let needed = Duration::from_secs_f64(cfg.w5_seconds * 2.0 * cfg.rounds as f64 + 60.0);
    let deadline = Instant::now() + cfg.workload_deadline.max(needed);
    let mut ratios = Vec::new();
    let mut ref_tps = Vec::new();
    let mut ref99s = Vec::new();
    let mut cand_tps = Vec::new();
    let mut cand99s = Vec::new();
    let mut ref_writes = 0u64;
    let mut cand_writes = 0u64;
    let mut correct = true;
    let mut note = None;
    let mut ref_next = cfg.rows_w5 + 1;
    let mut cand_next = cfg.rows_w5 + 1;
    for round in 0..cfg.rounds {
        if Instant::now() >= deadline {
            correct = false;
            note = Some(format!("workload deadline after {round} rounds"));
            break;
        }
        let r = match w5_side(reference_addr, table, ref_next, cfg) {
            Ok(v) => v,
            Err(e) => {
                let note = format!("reference: {e}");
                return (harness_flawed("W5", &note), Some(note));
            }
        };
        if !r.correct {
            let note = format!(
                "the reference mixed-workload check failed: {}",
                r.bad.clone().unwrap_or_default()
            );
            return (harness_flawed("W5", &note), Some(note));
        }
        ref_next = r.next_id;
        ref_writes += r.writes;
        let c = match w5_side(candidate_addr, table, cand_next, cfg) {
            Ok(v) => v,
            Err(e) => {
                correct = false;
                note = Some(format!("candidate: {e}"));
                break;
            }
        };
        cand_next = c.next_id;
        cand_writes += c.writes;
        if !c.correct {
            correct = false;
            note = Some(format!(
                "the candidate mixed-workload check failed: {}",
                c.bad.clone().unwrap_or_default()
            ));
            break;
        }
        let mut rl = r.latencies.clone();
        let mut cl = c.latencies.clone();
        let ref99 = percentile(&mut rl, 0.99);
        let cand99 = percentile(&mut cl, 0.99);
        let ref_tp = r.ops as f64 / r.elapsed;
        let cand_tp = c.ops as f64 / c.elapsed;
        // W5 scores throughput; p99 is published but not scored (the
        // reference's own p99 moves with checkpoint timing).
        if ref_tp > 0.0 && cand_tp > 0.0 {
            ratios.push(ratio(ref_tp, cand_tp, true));
        } else {
            correct = false;
        }
        ref_tps.push(ref_tp);
        ref99s.push(ref99);
        cand_tps.push(cand_tp);
        cand99s.push(cand99);
    }
    let ref_tp = median(&mut ref_tps);
    let ref99 = median(&mut ref99s);
    let cand_tp = median(&mut cand_tps);
    let cand99 = median(&mut cand99s);
    let ratio = median(&mut ratios);
    let mut numbers = BTreeMap::new();
    numbers.insert("reference_ops_per_s".into(), round6(ref_tp));
    numbers.insert("reference_p99_ms".into(), round6(ref99));
    numbers.insert("candidate_ops_per_s".into(), round6(cand_tp));
    numbers.insert("candidate_p99_ms".into(), round6(cand99));
    numbers.insert("reference_writes".into(), ref_writes as f64);
    numbers.insert("candidate_writes".into(), cand_writes as f64);
    (
        result_with(
            "W5",
            ref_tp,
            cand_tp,
            ratio,
            correct && !ratios.is_empty(),
            numbers,
            note,
        ),
        None,
    )
}

// ---------------------------------------------------------------- F5

/// R63 F1: a port held by a listener until its container start drops it.
struct ReservedPort {
    listener: Option<std::net::TcpListener>,
    port: u16,
}

impl ReservedPort {
    fn take(&mut self) {
        self.listener.take();
    }
}

fn reserve_port() -> std::io::Result<ReservedPort> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    Ok(ReservedPort {
        listener: Some(listener),
        port,
    })
}

/// Pick an item from `next` whose port differs from `first`. The closure
/// is the test seam; the real caller passes `reserve_port`.
fn distinct_port<T, F, P>(first: u16, mut next: F, port_of: P) -> std::io::Result<T>
where
    F: FnMut() -> std::io::Result<T>,
    P: Fn(&T) -> u16,
{
    loop {
        let item = next()?;
        if port_of(&item) != first {
            return Ok(item);
        }
    }
}

/// R63 F1/R63-1: a Docker start error that comes from the host, not the
/// candidate. A candidate image with a bad CMD fails with the generic
/// "Error response from daemon ... unable to start container process",
/// so that text is deliberately not a host needle: it must floor.
fn start_error_is_host(message: &str) -> bool {
    [
        "port is already allocated",
        "address already in use",
        "failed to set up container networking",
        "Conflict. The container name",
        "Cannot connect to the Docker daemon",
    ]
    .iter()
    .any(|needle| message.contains(needle))
}

enum StartFailure {
    Candidate(anyhow::Error),
    Harness(anyhow::Error),
}

/// R63 F1: start the candidate on `port`; on a host-side start error,
/// retry once on a freshly reserved port. The listener is dropped just
/// before each start. A candidate-owned failure floors on the first try.
fn start_candidate_with_retry<F, G>(
    mut port: u16,
    held: &mut Option<ReservedPort>,
    mut start: F,
    mut fresh: G,
) -> Result<u16, StartFailure>
where
    F: FnMut(u16) -> anyhow::Result<()>,
    G: FnMut(u16) -> std::io::Result<ReservedPort>,
{
    for attempt in 0..2 {
        if let Some(mut reservation) = held.take() {
            reservation.take();
        }
        match start(port) {
            Ok(()) => return Ok(port),
            Err(e) if !start_error_is_host(&e.to_string()) => {
                return Err(StartFailure::Candidate(e));
            }
            Err(e) if attempt == 1 => return Err(StartFailure::Harness(e)),
            Err(_) => {
                let reservation = fresh(port).map_err(|e| StartFailure::Harness(e.into()))?;
                port = reservation.port;
                *held = Some(reservation);
            }
        }
    }
    unreachable!()
}

fn sql_extras(data: &Path, port: u16) -> crate::sandbox::docker::CandidateRunExtras {
    // R48 F2: the perf run is a graded measurement too; it holds the
    // host lock (the caller) and runs on the fast cores.
    let fast = crate::grading::fast_cpuset();
    let mut extras = crate::sandbox::docker::CandidateRunExtras {
        cpuset: (!fast.is_empty()).then_some(fast),
        ..Default::default()
    };
    extras
        .binds
        .push((data.display().to_string(), "/sdb-data".to_string()));
    extras.launch_args = vec![
        "--port".to_string(),
        port.to_string(),
        "--data".to_string(),
        "/sdb-data".to_string(),
    ];
    extras.env.push(("SDB_PORT".to_string(), port.to_string()));
    extras
        .env
        .push(("SDB_DATA_DIR".to_string(), "/sdb-data".to_string()));
    extras
}

struct Cleanup(PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The default perf data root: `<runs>/.perf` (the runs disk, never /tmp).
pub fn perf_root() -> PathBuf {
    crate::report::archive::RunArchiver::resolve_runs_dir().join(".perf")
}

/// R49 F1: tmpfs and ramfs make `fsync` free, so W4 would measure memory.
/// The magic values are Linux's `TMPFS_MAGIC` and `RAMFS_MAGIC`.
fn is_memory_fs(path: &Path) -> std::io::Result<bool> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statfs(c.as_ptr(), &mut st) };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let f_type = st.f_type as u64;
    Ok(f_type == 0x0102_1994 || f_type == 0x8584_58f6)
}

/// Start the reference and `workspace` in the sandbox (2 CPUs, 2 GiB),
/// run `phase`'s workloads and stop both. The caller owns the bench lock.
/// This is the F5 entrypoint and the phase-end runner.
pub fn run_workspace(workspace: &Path, phase: u32, cfg: &PerfConfig) -> anyhow::Result<PerfScore> {
    run_workspace_at(workspace, phase, cfg, &perf_root())
}

/// [`run_workspace`] with an explicit data root, so tests can inject a
/// memory filesystem without touching the real runs directory.
pub fn run_workspace_at(
    workspace: &Path,
    phase: u32,
    cfg: &PerfConfig,
    root: &Path,
) -> anyhow::Result<PerfScore> {
    use crate::sandbox::docker::{RunGuard, SandboxManager};
    use anyhow::Context;

    let workspace = workspace
        .canonicalize()
        .with_context(|| format!("workspace {}", workspace.display()))?;
    if !workspace.join("start.sh").exists() {
        // The workspace is the candidate; a missing entrypoint is its
        // failure, so the phase floors instead of losing its score.
        return Ok(PerfScore::floored(
            phase,
            format!("workspace {} has no start.sh", workspace.display()),
        ));
    }
    std::fs::create_dir_all(root).context("create the perf data root")?;
    if is_memory_fs(root)? {
        return Ok(PerfScore::harness_fault(
            phase,
            format!(
                "perf data root {} is in memory (tmpfs/ramfs); W4 needs a disk",
                root.display()
            ),
        ));
    }
    let nonce = nonce();
    let run_root = root.join(format!("{}-{nonce:x}", std::process::id()));
    let ref_ws = run_root.join("reference");
    let ref_data = run_root.join("ref-data");
    let cand_data = run_root.join("cand-data");
    let _cleanup = Cleanup(run_root.clone());
    std::fs::create_dir_all(&ref_data).context("create the reference data dir")?;
    std::fs::create_dir_all(&cand_data).context("create the candidate data dir")?;
    // R49 F2: the flush counter is read from the data dir's backing disk.
    // An unreadable counter is a harness fault, not a candidate score.
    let ref_flush = match DeviceFlushCounter::for_dir(&ref_data) {
        Ok(c) => c,
        Err(e) => {
            return Ok(PerfScore::harness_fault(
                phase,
                format!("reference flush counter: {e}"),
            ))
        }
    };
    let cand_flush = match DeviceFlushCounter::for_dir(&cand_data) {
        Ok(c) => c,
        Err(e) => {
            return Ok(PerfScore::harness_fault(
                phase,
                format!("candidate flush counter: {e}"),
            ))
        }
    };
    let mut ref_res = reserve_port().context("reserve the reference port")?;
    let ref_port = ref_res.port;
    let cand_res =
        distinct_port(ref_port, reserve_port, |r| r.port).context("reserve the candidate port")?;
    let mut cand_port = cand_res.port;
    let mut cand_held = Some(cand_res);
    super::ref_server::write_reference(&ref_ws, ref_port).context("write the reference server")?;

    let ref_sb = SandboxManager::with_id(&format!("perf-ref-{}-{nonce:x}", std::process::id()));
    let cand_sb = SandboxManager::with_id(&format!("perf-cand-{}-{nonce:x}", std::process::id()));
    // R81-2: the phase's final workspace is started through its
    // `./start.sh`, which execs `target/release/...`; the harness builds
    // it first, with the graded start's flags and limit. A build failure
    // floors the phase with the build line, like a missing entrypoint.
    if cfg.build_rust {
        match cand_sb.build_rust_candidate(&workspace, SandboxManager::RUST_BUILD_TIMEOUT_SECS) {
            Ok(()) => {}
            // R100-12: a build that could not run is not a slow engine.
            Err(crate::sandbox::docker::BuildError::Infra(e)) => {
                return Ok(PerfScore::harness_fault(phase, e));
            }
            Err(crate::sandbox::docker::BuildError::Model(e)) => {
                return Ok(PerfScore::floored(phase, e));
            }
        }
    }
    // The guards exist before the containers do, so a failed start is
    // reaped too.
    let ref_guard = RunGuard::new(ref_sb);
    let cand_guard = RunGuard::new(cand_sb);
    let phase_containers = super::PhaseTimer::new("perf containers + readiness");
    ref_res.take();
    ref_guard
        .manager()
        .start_candidate_in_docker_with(&ref_ws, ref_port, &sql_extras(&ref_data, ref_port))
        .context("start the reference container")?;
    let start = |port: u16| {
        cand_guard.manager().start_candidate_in_docker_with(
            &workspace,
            port,
            &sql_extras(&cand_data, port),
        )
    };
    let fresh = |avoid: u16| distinct_port(avoid, reserve_port, |r| r.port);
    cand_port = match start_candidate_with_retry(cand_port, &mut cand_held, start, fresh) {
        Ok(port) => port,
        Err(StartFailure::Harness(e)) => {
            return Ok(PerfScore::harness_fault(
                phase,
                format!("candidate container: {e:#}"),
            ));
        }
        Err(StartFailure::Candidate(e)) => {
            return Ok(PerfScore::floored(
                phase,
                format!("candidate container: {e:#}"),
            ));
        }
    };
    let ref_addr = format!("127.0.0.1:{ref_port}");
    let cand_addr = format!("127.0.0.1:{cand_port}");
    super::driver::wait_until_answering(&ref_addr, Duration::from_secs(30))
        .map_err(anyhow::Error::msg)
        .context("the reference did not answer")?;
    if let Err(e) = super::driver::wait_until_answering(&cand_addr, Duration::from_secs(30)) {
        return Ok(PerfScore::floored(
            phase,
            format!("the candidate did not answer: {e}"),
        ));
    }
    drop(phase_containers);
    Ok(run_pair_with_flush(
        &ref_addr,
        &cand_addr,
        phase,
        cfg,
        Some(&ref_flush),
        Some(&cand_flush),
    ))
}

/// R101-4: one label for a workload's outcome in both places.
pub fn outcome_label(w: &WorkloadResult) -> &'static str {
    if w.correct {
        "ok"
    } else if w.note.as_deref().is_some_and(|n| n.contains("too slow")) {
        "too slow"
    } else {
        "wrong"
    }
}

/// The human line(s) for the CLI and the campaign log.
pub fn render(score: &PerfScore) -> String {
    let mut out = match score.score {
        Some(value) => format!("perf score {value:.3} (1.0 = the SQLite reference)\n"),
        None => format!(
            "perf score: harness fault ({})\n",
            score.error.as_deref().unwrap_or("no score")
        ),
    };
    for w in &score.workloads {
        out.push_str(&format!(
            "  {} {:10} ratio {:6.3}  {}\n",
            w.id,
            w.metric,
            w.ratio,
            outcome_label(w)
        ));
        for (k, v) in &w.numbers {
            out.push_str(&format!("      {k}: {v:.6}\n"));
        }
    }
    if let Some(e) = &score.error {
        out.push_str(&format!("  error: {e}\n"));
    }
    out
}

/// The CLI's measurement half: a finished workspace is measured with every
/// workload (phase 4). Split out so the F5 live test exercises the same
/// path with a smaller config.
pub fn cli_with(workspace: &Path, cfg: &PerfConfig) -> anyhow::Result<PerfScore> {
    run_workspace(workspace, 4, cfg)
}

/// [`cli_with`] with an explicit data root (the live proofs run on a disk
/// while the test harness's ambient `SDB_RUNS_DIR` may be tmpfs).
pub fn cli_with_at(workspace: &Path, cfg: &PerfConfig, root: &Path) -> anyhow::Result<PerfScore> {
    run_workspace_at(workspace, 4, cfg, root)
}

/// `subdollarbench perfscore --workspace <dir>` (F5).
pub fn cli(workspace: &str, json: bool) -> anyhow::Result<()> {
    let score = cli_with(Path::new(workspace), &PerfConfig::default())?;
    if json {
        println!("{}", serde_json::to_string_pretty(&score)?);
    } else {
        print!("{}", render(&score));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
