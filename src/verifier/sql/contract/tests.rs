use crate::verifier::sql::generator::{build_script, Kind, Profile};
use serde_json::{json, Value};
use std::path::PathBuf;

fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "sdb-contract-{tag}-{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    p
}

fn run_checker(passed: &[u32], statements: &[(String, String)]) -> Vec<Value> {
    let input = json!({
        "passed": passed,
        "statements": statements.iter().map(|(sql, kind)| {
            json!({"sql": sql, "kind": kind})
        }).collect::<Vec<_>>(),
    });
    let path = tmp("in");
    let out = path.with_extension("out");
    std::fs::write(&path, serde_json::to_vec(&input).unwrap()).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let script = root.join("scripts/contract-check.py");
    let status = std::process::Command::new("python3")
        .arg(&script)
        .arg("--json-in")
        .arg(&path)
        .output()
        .expect("run the contract checker");
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&out);
    assert!(
        status.status.success(),
        "contract-check.py failed: {}",
        String::from_utf8_lossy(&status.stderr)
    );
    let doc: Value = serde_json::from_slice(&status.stdout).expect("checker JSON");
    doc["violations"].as_array().cloned().unwrap_or_default()
}

fn kind_name(k: Kind) -> String {
    format!("{k:?}").to_lowercase()
}

/// The scenarios' SQL, as a fixture (their tables are created in the list).
fn scenario_statements() -> Vec<(String, String)> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scripts/fixtures/contract-scenarios.json");
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    doc["statements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["sql"].as_str().unwrap().to_string(),
                s["kind"].as_str().unwrap_or("scenario").to_string(),
            )
        })
        .collect()
}

/// R103 E1: 100k generated statements and the scenarios' SQL pass the
/// contract checker with every ticket passed.
#[test]
fn r103_e1_contract_check_clean() {
    let seeds: u64 = std::env::var("SDB_CONTRACT_SEEDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(200);
    let mut statements = Vec::new();
    for seed in 0..seeds {
        let script = build_script(seed, &Profile::through(20), 500);
        for st in script.setup.iter().chain(script.steps.iter()) {
            statements.push((st.stmt.sql.clone(), kind_name(st.stmt.kind)));
        }
    }
    statements.extend(scenario_statements());
    let passed: Vec<u32> = (0..=20).collect();
    let violations = run_checker(&passed, &statements);
    assert!(
        violations.is_empty(),
        "{} statements, {} violations:\n{}",
        statements.len(),
        violations.len(),
        violations
            .iter()
            .take(10)
            .map(|v| format!("{}: {}", v["rule"], v["detail"]))
            .collect::<Vec<_>>()
            .join("\n")
    );
    // Each stage's cumulative profile passes with exactly its passed set:
    // the syntax gate never asks a stage for a later ticket.
    for stage in 0..=20u32 {
        let mut stmts = Vec::new();
        for seed in 0..5u64 {
            let script = build_script(seed, &Profile::through(stage), 100);
            for st in script.setup.iter().chain(script.steps.iter()) {
                stmts.push((st.stmt.sql.clone(), kind_name(st.stmt.kind)));
            }
        }
        let violations = run_checker(&(0..=stage).collect::<Vec<_>>(), &stmts);
        assert!(
            violations.is_empty(),
            "stage {stage}: {:?}",
            &violations[..violations.len().min(5)]
        );
    }
}

/// R103 E1: the code before rounds 99 A1, A2 and A3 fails the checker,
/// each violation named.
#[test]
#[allow(clippy::type_complexity)]
fn r103_e1_contract_check_catches_round_99() {
    let schema = "CREATE TABLE t (id INTEGER, s TEXT)".to_string();
    let cases: Vec<(Vec<u32>, (String, String), &str, &str)> = vec![
        (
            (0..=8).collect(),
            (
                "SELECT a.id AS x0, b.s AS y0 FROM t a WHERE a.id = b.id".to_string(),
                "select".to_string(),
            ),
            "alias",
            "b",
        ),
        (
            (0..=7).collect(),
            (
                "SELECT MIN(s) AS m FROM t HAVING MIN(s) > 5".to_string(),
                "select".to_string(),
            ),
            "type",
            "MIN",
        ),
        (
            (0..=7).collect(),
            (
                "SELECT length(id) AS l FROM t".to_string(),
                "select".to_string(),
            ),
            "type",
            "length",
        ),
        (
            (0..=18).collect(),
            (
                "CREATE TABLE evil (only INTEGER)".to_string(),
                "create".to_string(),
            ),
            "columns",
            "2-6",
        ),
        (
            (0..=7).collect(),
            (
                "SELECT * FROM t a INNER JOIN t b ON a.id = b.id".to_string(),
                "select".to_string(),
            ),
            "syntax",
            "join",
        ),
        (
            (0..=1).collect(),
            (
                "SELECT DISTINCT id FROM t".to_string(),
                "select".to_string(),
            ),
            "syntax",
            "distinct",
        ),
    ];
    for (passed, statement, rule, named) in cases {
        let stmts = vec![(schema.clone(), "create".to_string()), statement.clone()];
        let violations = run_checker(&passed, &stmts);
        let hit = violations.iter().any(|v| {
            v["rule"].as_str() == Some(rule) && v["detail"].as_str().unwrap_or("").contains(named)
        });
        assert!(
            hit,
            "the checker did not name {named} in {rule}: {:?}",
            violations
        );
    }
}
