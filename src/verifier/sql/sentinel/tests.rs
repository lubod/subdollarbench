use super::super::oracle::Oracle;
use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

/// One oracle-backed server with a shared database, like a real
/// candidate: the data survives connections and (in the restart tests)
/// only if the server keeps it.
fn oracle_server() -> (
    std::net::SocketAddr,
    std::sync::Arc<std::sync::Mutex<Oracle>>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let oracle = std::sync::Arc::new(std::sync::Mutex::new(Oracle::new().unwrap()));
    let shared = oracle.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(sock) = stream else { break };
            let oracle = oracle.clone();
            std::thread::spawn(move || {
                let mut sock = sock;
                sock.set_nodelay(true).unwrap();
                let mut reader = BufReader::new(sock.try_clone().unwrap());
                let mut line = String::new();
                while matches!(reader.read_line(&mut line), Ok(n) if n > 0) {
                    let out = oracle.lock().unwrap().exec(line.trim_end());
                    let text = if out.is_discard() {
                        "ERR syntax".to_string()
                    } else {
                        render_expected(&out)
                    };
                    if sock.write_all(format!("{text}\n").as_bytes()).is_err() {
                        return;
                    }
                    line.clear();
                }
            });
        }
    });
    (addr, shared)
}

#[test]
fn sentinel_round_trips_against_a_fresh_store() {
    let sent = build(11, 4, &Profile::through(4)).expect("sentinel builds");
    assert!(!sent.writes.is_empty() && !sent.queries.is_empty());
    let (addr, _db) = oracle_server();
    let addr = addr.to_string();
    write(&addr, Duration::from_secs(5), &sent).expect("write");
    check(&addr, Duration::from_secs(5), &sent).expect("check after write");
}

#[test]
fn sentinel_check_catches_a_lost_store() {
    let sent = build(12, 4, &Profile::through(4)).expect("sentinel builds");
    // A fresh server never saw the writes: the reads must fail.
    let (addr, _db) = oracle_server();
    let err = check(&addr.to_string(), Duration::from_secs(5), &sent).unwrap_err();
    assert!(err.starts_with("drift:"), "{err}");
}

/// A store that answers the first read and then breaks is *drifting*,
/// not "not checkable": swallowing it as unreachable used to hide the
/// regression behind the new tables' suite.
#[test]
fn check_after_an_answer_is_drift_not_unreachable() {
    let sent = build(16, 4, &Profile::through(4)).unwrap();
    assert!(
        sent.queries.len() >= 2,
        "the fixture needs two reads to answer one and break on the next"
    );
    let expected = sent.queries[0].expected.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(sock) = stream else { break };
            let expected = expected.clone();
            std::thread::spawn(move || {
                let mut sock = sock;
                let mut reader = BufReader::new(sock.try_clone().unwrap());
                let mut line = String::new();
                if matches!(reader.read_line(&mut line), Ok(n) if n > 0) {
                    // The first read answers exactly as recorded...
                    let _ = sock.write_all(format!("{expected}\n").as_bytes());
                }
                // ...then the connection vanishes: the next read is
                // unanswered on a store that demonstrably answered.
            });
        }
    });
    let err = check(&addr, Duration::from_secs(5), &sent).unwrap_err();
    assert!(err.starts_with("drift:"), "{err}");
    assert!(err.contains("after 1 answered read"), "{err}");
}

#[test]
fn sentinel_is_deterministic_and_seed_namespaced() {
    let a = build(13, 4, &Profile::through(4)).unwrap();
    let b = build(13, 4, &Profile::through(4)).unwrap();
    let c = build(14, 4, &Profile::through(4)).unwrap();
    assert_eq!(a, b);
    assert_ne!(a.writes, c.writes);
    // Reads are ordered: the recorded frame compares byte for byte.
    assert!(a
        .queries
        .iter()
        .all(|q| q.sql.to_lowercase().contains("order by")));
}

/// Review round 14, G1: a ladder that failed tickets 1-3 is graded on
/// tickets 0 and 4 only, so ticket 4's dataset must not need a column
/// list, `WHERE`, `ORDER BY` or `LIMIT` — and its reads still prove the
/// data is there, as a multiset of rows.
#[test]
fn sentinel_without_tickets_1_to_3_uses_only_their_grammar() {
    let p = Profile::for_passed(&[0, 4]);
    for seed in 0..20u64 {
        let sent = build(seed, 4, &p).expect("sentinel builds without ORDER BY");
        assert!(!sent.writes.is_empty() && !sent.queries.is_empty());
        for w in &sent.writes {
            let w = w.to_lowercase();
            if let (Some(into), Some(values)) = (w.find("into"), w.find("values")) {
                assert!(!w[into..values].contains('('), "column list: {w}");
            }
        }
        for q in &sent.queries {
            assert!(!q.ordered, "{}", q.sql);
            let sql = q.sql.to_lowercase();
            for kw in ["order", "limit", "where", "distinct"] {
                assert!(!sql.contains(kw), "{kw} in {sql}");
            }
        }
    }
    // And it round-trips against a correct server.
    let sent = build(3, 4, &p).unwrap();
    let (addr, _db) = oracle_server();
    let addr = addr.to_string();
    write(&addr, Duration::from_secs(5), &sent).expect("write");
    check(&addr, Duration::from_secs(5), &sent).expect("check after write");
    // A fresh store still drifts.
    let (fresh, _db) = oracle_server();
    let err = check(&fresh.to_string(), Duration::from_secs(5), &sent).unwrap_err();
    assert!(
        err.starts_with("drift:") && err.contains("rows in any order"),
        "{err}"
    );
}

/// With ticket 2 passed the sentinel is exactly what it always was: only
/// totally ordered reads, compared byte for byte.
#[test]
fn sentinel_with_order_by_keeps_only_ordered_reads() {
    let sent = build(13, 4, &Profile::through(4)).unwrap();
    assert!(sent.queries.iter().all(|q| q.ordered));
    // A sentinel saved before `ordered` existed loads as ordered.
    let mut json = serde_json::to_value(&sent).unwrap();
    for q in json["queries"].as_array_mut().unwrap() {
        q.as_object_mut().unwrap().remove("ordered");
    }
    let old: Sentinel = serde_json::from_value(json).unwrap();
    assert_eq!(old, sent);
}

#[test]
fn unordered_reads_compare_rows_as_a_multiset() {
    let want = "ROWS 2\na\tb\n1\tx\n2\t\\N\n1\tx\nEND 3";
    let shuffled = "ROWS 2\na\tb\n2\t\\N\n1\tx\n1\tx\nEND 3";
    assert!(same_answer(shuffled, want, false));
    assert!(
        !same_answer(shuffled, want, true),
        "ordered reads stay byte for byte"
    );
    // A lost duplicate, a changed value, header or count is drift.
    for bad in [
        "ROWS 2\na\tb\n2\t\\N\n1\tx\nEND 2",
        "ROWS 2\na\tb\n2\t\\N\n1\tx\n1\ty\nEND 3",
        "ROWS 2\na\tc\n2\t\\N\n1\tx\n1\tx\nEND 3",
        "ROWS 2\na\tb\n2\t\\N\n1\tx\n1\tx\nEND 4",
        "ERR syntax",
    ] {
        assert!(!same_answer(bad, want, false), "{bad:?}");
    }
    assert!(same_answer("ROWS 1\na\nEND 0", "ROWS 1\na\nEND 0", false));
    assert!(same_answer("ERR syntax", "ERR syntax", false));
}

/// R36 F3: the four known empty seeds fall through to a later seed.
#[test]
fn r36_f3_empty_seed_moves_on() {
    let profile = Profile::through(4);
    for seed in [
        9231256963851754504u64,
        5445690653175984392,
        12529112926788068867,
        15487456800110868460,
    ] {
        let sent = build(seed, 4, &profile).expect("a later seed must build");
        assert!(
            sent.seed > seed,
            "bad seed {seed} did not move on (used {})",
            sent.seed
        );
        assert!(!sent.writes.is_empty() && !sent.queries.is_empty());
    }
}

/// R36 F3: good seeds keep exactly the same dataset; these hashes were
/// recorded before the retry wrapper was added.
#[test]
fn r36_f3_good_seed_unchanged() {
    use sha2::{Digest, Sha256};
    let profile = Profile::through(4);
    let expected = [
        (
            1u64,
            "fdb5cc4ed37a127c3f0f3a511c3fb9068cddf88be65fa7eafa65600953165cc8",
        ),
        (
            2u64,
            "8b4c319d8571f10490fd3ed218c4af2005694593de20cbb739daaccfa88da786",
        ),
        (
            3u64,
            "c14e9eeb7307ccc94d4ee62824fb6b188204d02b9197aceb871e482e785eab21",
        ),
    ];
    for (seed, want) in expected {
        let sent = build(seed, 4, &profile).expect("good seed");
        assert_eq!(sent.seed, seed, "a good seed must not move");
        let txt = serde_json::to_string(&sent).unwrap();
        let mut h = Sha256::new();
        h.update(txt.as_bytes());
        assert_eq!(format!("{:x}", h.finalize()), want, "seed {seed} changed");
    }
}

/// R36 F3: the full scan is intentionally ignored (20k builds). The
/// known bad seeds and good-seed fixtures above are the gate evidence.
#[test]
#[ignore = "20k sentinel builds; run manually for the scan evidence"]
fn r36_f3_scan_20k_no_fault() {
    let profile = Profile::through(4);
    for seed in 0u64..20_000 {
        build(seed, 4, &profile).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
    }
}

#[test]
fn load_all_skips_junk_and_sorts() {
    let dir = std::env::temp_dir().join(format!("sdb-sentinel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    save(
        &dir.join("sentinel-4.json"),
        &build(15, 4, &Profile::through(4)).unwrap(),
    )
    .unwrap();
    std::fs::write(dir.join("sentinel-x.json"), "{not json").unwrap();
    std::fs::write(dir.join("other.json"), "{}").unwrap();
    let all = load_all(&dir);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].stage, 4);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The reads of `sent` the checked engine answers unlike SQLite, as
/// (index, its answer). `ERR limit` is an integer overflow.
fn disagreeing_reads(sent: &Sentinel) -> Vec<(usize, String)> {
    let mut toy = Toy::new(None);
    for (sql, want) in sent.writes.iter().zip(&sent.write_expected) {
        let got = frame(&toy.exec(sql)).unwrap();
        assert!(same_answer(&got, want, true), "write {sql:?}: {got:?}");
    }
    let mut out = Vec::new();
    for (i, q) in sent.queries.iter().enumerate() {
        let got = frame(&toy.exec(&q.sql)).unwrap();
        if !same_answer(&got, &q.expected, q.ordered) {
            out.push((i, got));
        }
    }
    out
}

/// R147 Z1: every failed persistence read recorded on rules `.56`. The
/// grader's own are gone from the dataset; the model's are still asked, and
/// nothing else changes.
#[test]
fn r147_z1_recorded_reads() {
    let text = include_str!("../../../../scripts/fixtures/persistence-reads.tsv");
    let (mut grader, mut model) = (0, 0);
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let [verdict, cell, _, _, seed, stages, read] = f[..] else {
            panic!("bad fixture line {line:?}");
        };
        let seed = u64::from_str_radix(seed, 16).unwrap();
        let stages: Vec<u32> = stages.split(',').map(|s| s.parse().unwrap()).collect();
        let profile = Profile::for_passed(&stages);
        let before = build_unfiltered(seed, 4, &profile).unwrap();
        let after = build_one(seed, 4, &profile).unwrap();
        let asks = |s: &Sentinel| s.queries.iter().any(|q| format!("{:?}", q.sql) == read);
        assert!(asks(&before), "{cell}: the recorded read is not rebuilt");
        assert_eq!(before.writes, after.writes, "{cell}: the writes changed");
        let bad: Vec<usize> = disagreeing_reads(&before).iter().map(|b| b.0).collect();
        let kept: Vec<&SentQuery> = (0..before.queries.len())
            .filter(|i| !bad.contains(i))
            .map(|i| &before.queries[i])
            .collect();
        assert_eq!(kept, after.queries.iter().collect::<Vec<_>>(), "{cell}");
        match verdict {
            "grader" => {
                assert!(!asks(&after), "{cell}: the unfair read is still asked");
                grader += 1;
            }
            _ => {
                assert!(asks(&after), "{cell}: a fair read is gone");
                model += 1;
            }
        }
    }
    assert_eq!((grader, model), (28, 39));
}

/// The last ticket of every grammar a dataset can have.
const GRAMMARS: [u32; 11] = [1, 2, 3, 4, 6, 7, 8, 9, 10, 11, 13];

/// R147 Z1: scan `n` seeds per grammar. Returns, per last ticket, the
/// datasets with an unfair read before the filter; panics on one after it.
fn unfair_datasets(n: u64, grammars: &[u32]) -> Vec<(u32, usize, usize, usize)> {
    let mut out = Vec::new();
    for &last in grammars {
        let p = Profile::through(last);
        let parts: Vec<(usize, usize, usize)> = std::thread::scope(|sc| {
            let hs: Vec<_> = (0..8u64)
                .map(|t| {
                    let p = &p;
                    sc.spawn(move || {
                        let (mut bad, mut reads, mut kept) = (0, 0, 0);
                        for k in 0..n / 8 {
                            let seed = (t * 1_000_003 + k).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                            let raw = build_unfiltered(seed, 4, p).unwrap();
                            reads += raw.queries.len();
                            if disagreeing_reads(&raw).is_empty() {
                                kept += raw.queries.len();
                                continue;
                            }
                            bad += 1;
                            let sent = build(seed, 4, p).expect("a dataset");
                            assert!(disagreeing_reads(&sent).is_empty(), "seed {seed}");
                            if sent.seed == seed {
                                kept += sent.queries.len();
                            }
                        }
                        (bad, reads, kept)
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let sum = |f: fn(&(usize, usize, usize)) -> usize| parts.iter().map(f).sum::<usize>();
        out.push((last, sum(|p| p.0), sum(|p| p.1), sum(|p| p.2)));
    }
    out
}

/// R147 Z1: a sample for the fast set. Without the filter some datasets have
/// an unfair read, so the scan can see one; with it none has.
#[test]
fn r147_z1_no_unfair_read_is_asked() {
    let scan = unfair_datasets(160, &GRAMMARS);
    let bad: usize = scan.iter().map(|s| s.1).sum();
    assert!(bad > 0, "the sample holds no unfair read: {scan:?}");
}

/// R147 Z1: the full scan, on demand (`--ignored --nocapture`).
/// `SDB_SCAN_LAST=<ticket>` scans one grammar, so eleven processes can share
/// the work.
#[test]
#[ignore = "66k datasets; run manually for the scan evidence"]
fn r147_z1_scan_6000_seeds() {
    let one = std::env::var("SDB_SCAN_LAST").ok();
    let grammars: Vec<u32> = match &one {
        Some(l) => vec![l.parse().unwrap()],
        None => GRAMMARS.to_vec(),
    };
    for (last, bad, reads, kept) in unfair_datasets(6000, &grammars) {
        println!(
            "through {last}: {bad} of 6000 datasets had an unfair read; {reads} reads, {kept} kept"
        );
    }
}

/// R147 Z2: a dataset saved before the filter loses its unfair read when it
/// is loaded, and keeps every other one.
#[test]
fn r147_z2_a_saved_dataset_is_filtered() {
    // Kimi K3.2 Flash, 2026-12-26, ticket 15.
    let raw = build_unfiltered(0xf7f2_d5e8_fdd4_fe7d, 4, &Profile::through(4)).unwrap();
    let bad = disagreeing_reads(&raw);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert_eq!(bad[0].1, "ERR limit");
    let dir = std::env::temp_dir().join(format!("sdb-sentinel-r147-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    save(&dir.join("sentinel-4.json"), &raw).unwrap();
    let all = load_all(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    let mut want = raw.clone();
    want.queries.remove(bad[0].0);
    assert_eq!(all, vec![want]);
}
