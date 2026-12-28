use super::*;
use crate::campaign::{load_campaign, CampaignRollup};
use serde_json::{json, Value};

fn record(id: u32, variant: &str, passed: bool, points: f64) -> Value {
    json!({
        "id": id, "title": format!("t{id}"), "type": "feature", "passed": passed,
        "pass_rate": 0.0, "passed_stages": 0, "total_stages": 1, "regressed": [7],
        "regression_severity": 1, "api_cost_usd": 0.1, "effective_cost_usd": 0.1,
        "turns": 3, "duration_seconds": 1.0, "variant": variant, "tier": 5,
        "status": if passed { "passed" } else { "failed" }, "points": points,
        "run_id": format!("s{id}_{variant}"), "git_commit": null, "git_stat": null
    })
}

/// A phase-3 cell: ticket 14 passed, ticket 15 failed and passed as a lite.
fn rollup(id: &str, cells: &[&str]) -> CampaignRollup {
    let mut v = serde_json::to_value(crate::campaign::live_rollup_stub(id, &json!({}))).unwrap();
    v["campaign_id"] = json!(id);
    v["stages"] = json!([
        record(14, "full", true, 5.0),
        record(15, "full", false, 0.0),
        record(15, "lite", true, 2.0),
    ]);
    v["points"] = json!(7.0);
    v["reached"] = json!(15);
    v["career"] = json!({"points": 40.0, "total_cost_usd": 1.0, "cells": cells});
    serde_json::from_value(v).unwrap()
}

fn fix() -> Vec<Correction> {
    parse("# a comment\n\nc3\t15\t2\t5\t2026-12-27\tthe grader was wrong\n")
}

/// C1: the six lines, each worth the ticket's full points.
#[test]
fn r149_c1_the_list() {
    let spec = load_campaign("sdb-sql").unwrap().spec;
    let list = all();
    assert_eq!(list.len(), 6);
    for c in list {
        let stage = spec.stages.iter().find(|s| s.id == c.ticket).unwrap();
        assert_eq!(c.corrected, stage.tier as f64, "{}", c.cell);
        let lite = stage.tier as f64 * 0.4;
        assert!(
            c.recorded == 0.0 || (c.recorded - lite).abs() < 1e-9,
            "{}: {}",
            c.cell,
            c.recorded
        );
        assert!(c.cell.starts_with("campaign_sdb-sql_openrouter_"));
    }
    let gains: f64 = list.iter().map(Correction::gain).sum();
    assert!((gains - 20.4).abs() < 1e-9, "{gains}");
}

/// C2: on the cell itself the ticket is a full pass, and the points follow.
#[test]
fn r149_c2_the_cell_counts_it() {
    let mut r = rollup("c3", &["c1", "c2", "c3"]);
    assert_eq!(apply(&mut r, &fix()), fix());
    assert_eq!((r.points, r.career.as_ref().unwrap().points), (10.0, 43.0));
    let of15: Vec<_> = r.stages.iter().filter(|s| s.id == 15).collect();
    assert!(of15[0].passed && of15[0].regressed.is_empty());
    assert_eq!((of15[0].points, of15[1].points), (5.0, 0.0));
    let sum: f64 = r.stages.iter().map(|s| s.points).sum();
    assert_eq!(sum, r.points);
}

/// C2: a later phase of the same career keeps the correction, a rerun phase
/// included; another career has nothing.
#[test]
fn r149_c2_the_career_keeps_it() {
    let mut r = rollup("c4-again", &["c1", "c2", "c3", "c4-again"]);
    assert_eq!(apply(&mut r, &fix()).len(), 1);
    assert_eq!((r.points, r.career.as_ref().unwrap().points), (7.0, 43.0));
    let mut other = rollup("d4", &["d1", "d2", "d3", "d4"]);
    assert!(apply(&mut other, &fix()).is_empty());
    assert_eq!(other.career.as_ref().unwrap().points, 40.0);
}

/// C1: a line whose recorded points are not the cell's does nothing.
#[test]
fn r149_c1_a_mismatch_does_nothing() {
    let mut r = rollup("c3", &["c1", "c2", "c3"]);
    r.stages[2].points = 0.0;
    assert!(apply(&mut r, &fix()).is_empty());
    assert_eq!((r.points, r.career.as_ref().unwrap().points), (7.0, 40.0));
    assert!(!r.stages[1].passed);
}
