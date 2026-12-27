//! R149: scores corrected after a grader fault.
//!
//! A ticket that the grader failed wrongly is regraded on its own commit, for
//! free. The saved run keeps what was recorded; `score-corrections.tsv` holds
//! the points the regrade earned, and every page that shows a score goes
//! through [`apply`], so the site, the ranking and the Board agree.

use crate::campaign::CampaignRollup;
use std::sync::OnceLock;

/// One corrected ticket of one phase cell.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Correction {
    pub cell: String,
    pub ticket: u32,
    pub recorded: f64,
    pub corrected: f64,
    pub date: String,
    pub reason: String,
}

impl Correction {
    pub fn gain(&self) -> f64 {
        self.corrected - self.recorded
    }
}

fn parse(text: &str) -> Vec<Correction> {
    text.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            assert_eq!(f.len(), 6, "score-corrections.tsv: {l}");
            let num = |s: &str| s.parse::<f64>().expect("score-corrections.tsv: points");
            Correction {
                cell: f[0].to_string(),
                ticket: f[1].parse().expect("score-corrections.tsv: ticket"),
                recorded: num(f[2]),
                corrected: num(f[3]),
                date: f[4].to_string(),
                reason: f[5].to_string(),
            }
        })
        .collect()
}

/// The corrections in force.
pub fn all() -> &'static [Correction] {
    static ALL: OnceLock<Vec<Correction>> = OnceLock::new();
    ALL.get_or_init(|| parse(include_str!("score-corrections.tsv")))
}

/// Count the corrections of `list` that belong to this cell or to an earlier
/// phase of its career, and return them. The cell's own ticket becomes a full
/// pass; its career's points follow in every later phase. A line whose
/// recorded points are not the cell's is about another record: it does
/// nothing. Apply once to a freshly loaded rollup.
pub fn apply(rollup: &mut CampaignRollup, list: &[Correction]) -> Vec<Correction> {
    let mut done = Vec::new();
    for c in list {
        let own = rollup.campaign_id == c.cell;
        if own && !correct_ticket(rollup, c) {
            continue;
        }
        let mut counted = own;
        if let Some(career) = rollup.career.as_mut() {
            if career.cells.contains(&c.cell) {
                career.points += c.gain();
                counted = true;
            }
        }
        if counted {
            done.push(c.clone());
        }
    }
    done
}

fn correct_ticket(rollup: &mut CampaignRollup, c: &Correction) -> bool {
    let of_ticket = |id: u32| id == c.ticket;
    let recorded: f64 = rollup
        .stages
        .iter()
        .filter(|r| of_ticket(r.id))
        .map(|r| r.points)
        .sum();
    let full = rollup
        .stages
        .iter()
        .position(|r| of_ticket(r.id) && r.variant != "lite" && !r.passed);
    let (Some(full), true) = (full, (recorded - c.recorded).abs() < 1e-6) else {
        eprintln!(
            "[corrections] {} ticket {}: the saved points are not {}; not corrected",
            c.cell, c.ticket, c.recorded
        );
        return false;
    };
    for r in rollup.stages.iter_mut().filter(|r| of_ticket(r.id)) {
        r.points = 0.0;
    }
    let r = &mut rollup.stages[full];
    r.passed = true;
    r.pass_rate = 100.0;
    r.status = "passed".to_string();
    r.points = c.corrected;
    r.failure = None;
    r.regressed.clear();
    r.regression_severity = 0;
    rollup.points += c.gain();
    rollup.regression_free_tickets += 1;
    rollup.reached = Some(rollup.reached.map_or(c.ticket, |r| r.max(c.ticket)));
    true
}

#[cfg(test)]
mod tests;
