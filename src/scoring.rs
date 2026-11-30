//! Graded scoring and money rules for the campaign ladder.
//!
//! This file is hashed by `report::rules::fingerprint()`. Keep the numbers,
//! point weights and pool maths here; GUI, logging and orchestration edits
//! belong in `campaign.rs` and must not churn the rules stamp.

use std::collections::HashMap;

use crate::campaign::{LadderOutcome, StageSpec};

/// Feedback repair rounds inside one ticket attempt. Campaign work is
/// iterative by nature; one surgical repair round is the default, and a
/// ticket can override it.
pub fn default_feedback_rounds() -> u32 {
    1
}

pub const DEFAULT_TIER: u32 = 1;

pub fn default_tier() -> u32 {
    DEFAULT_TIER
}

pub const DEFAULT_LITE_WEIGHT: f64 = 0.4;

pub fn default_lite_weight() -> f64 {
    DEFAULT_LITE_WEIGHT
}

/// Q1: the phase start may retry this many earlier tickets. The P2 spec
/// said two; the round-19 review found that the common 4 -> 5 -> 6 chain
/// (4 fails, 5/6 skipped) needs three to rescue a career.
pub const CATCH_UP_SLOTS: usize = 3;

/// A catch-up scores 0.4 x tier; it unblocks but never outranks a first pass.
pub const CATCH_UP_WEIGHT: f64 = 0.4;

/// The budget floor (round-10 D3): a stage is not entered when the cap's
/// remaining headroom is below this — the ladder stops as "budget cap"
/// rather than overshooting the cap by one attempt's cost.
pub const BUDGET_FLOOR_USD: f64 = 0.02;

/// The campaign cap keeps the largest single call seen so far in reserve, so
/// a ticket never starts with less than one call's worth of headroom
/// (round-17 P0). The floor covers a cheap attempt when no call has been
/// observed yet.
pub const CAP_RESERVE_USD: f64 = 0.02;

/// Reserve for the next ticket: the largest call so far, or the floor.
pub fn cap_reserve(max_call_usd: f64) -> f64 {
    max_call_usd.max(CAP_RESERVE_USD)
}

/// API headroom after the reserve. `None` when the cell is uncapped.
pub fn cap_headroom(cap_usd: f64, spent_usd: f64, max_call_usd: f64) -> Option<f64> {
    (cap_usd > 0.0).then(|| (cap_usd - spent_usd - cap_reserve(max_call_usd)).max(0.0))
}

/// A ticket starts only when the cap can fund the reserve plus the floor.
pub fn cap_allows(cap_usd: f64, spent_usd: f64, max_call_usd: f64) -> bool {
    cap_usd <= 0.0 || (cap_usd - spent_usd) >= cap_reserve(max_call_usd) + BUDGET_FLOOR_USD
}

/// R23 D2: split the remaining API dollars by weight across the phase's
/// still-undecided tickets. This replaces the old fixed stage budget; the
/// field stays in the schema for archived specs but is not an allocation.
pub fn pool_budget(remaining_usd: f64, weight: f64, weight_sum: f64) -> f64 {
    if remaining_usd <= 0.0 || weight <= 0.0 || weight_sum <= 0.0 {
        0.0
    } else {
        remaining_usd * weight / weight_sum
    }
}

/// R23-1: a ticket whose lite has not run yet weighs the full share plus
/// the lite share, so the full attempt cannot consume the lite's part.
pub fn stage_weight(stage: &StageSpec) -> f64 {
    stage.tier as f64 * (1.0 + stage.lite.as_ref().map(|l| l.weight).unwrap_or(0.0))
}

/// R23-1: the remaining lite share of a ticket after its full attempt.
pub fn stage_lite_weight(stage: &StageSpec) -> f64 {
    stage.tier as f64 * stage.lite.as_ref().map(|l| l.weight).unwrap_or(0.0)
}

/// R23 D2: the weight of the phase's tickets that have no outcome yet and
/// whose needs are not already failed/skipped. R23-1 also excludes a
/// blocked ticket here, so a failed need does not dilute the runnable ones.
pub fn runnable_weight_sum(
    stage_list: &[&StageSpec],
    outcomes: &HashMap<u32, LadderOutcome>,
) -> f64 {
    stage_list
        .iter()
        .filter(|s| !outcomes.contains_key(&s.id))
        .filter(|s| {
            !s.needs.iter().any(|n| {
                matches!(
                    outcomes.get(n),
                    Some(LadderOutcome::Failed) | Some(LadderOutcome::Skipped)
                )
            })
        })
        .map(|s| stage_weight(s))
        .sum()
}

/// Budget and API headroom for a repair round. The round gets only the
/// attempt's remaining API budget and never starts below the floor of
/// either the budget or the cap (round-17 P0; R23 D3 counts API only).
pub fn repair_round_spend(
    budget: f64,
    api_spent: f64,
    cap_left: Option<f64>,
) -> Result<(Option<f64>, Option<f64>), String> {
    if budget.is_finite() {
        let left = budget - api_spent;
        if left < BUDGET_FLOOR_USD {
            return Err(format!(
                "budget floor: ${left:.4} left of ${budget:.4} (floor ${BUDGET_FLOOR_USD:.2})"
            ));
        }
    }
    if let Some(cap) = cap_left {
        if cap < BUDGET_FLOOR_USD {
            return Err(format!(
                "cap floor: ${cap:.4} left (floor ${BUDGET_FLOOR_USD:.2})"
            ));
        }
    }
    let budget_left = if budget.is_finite() {
        Some(budget - api_spent)
    } else {
        None
    };
    Ok((budget_left, cap_left))
}

/// The official sdb-sql cell cap (M5, decided 2026-10-20): the highest
/// budget that keeps every cell under $1.
pub const CELL_BUDGET_USD: f64 = 0.99;
/// R23 D1: turns are only a runaway guard; dollars are the session limit.
pub const TURN_GUARD: u32 = 200;

/// R26 R23-7: the first session gets the whole guard. The old 50-turn
/// checkpoint is gone: a cheap model's dollars buy the work, not turns.
pub fn initial_turn_limit(max_turns: u32) -> Option<u32> {
    (max_turns > 0).then_some(max_turns)
}

/// R86 F1: a ticket's turn rate: 300 turns per
/// `TICKET_BUDGET_REF_USD` ($0.20) of its own budget. The stage's own
/// limit is the floor, so an ordinary ticket keeps it and a catch-up with
/// most of the phase's money gets the scaled turns.
pub const TICKET_TURNS_PER_REF: u32 = 300;

pub fn ticket_turns(stage_max_turns: u32, budget_usd: f64) -> u32 {
    let budget = if budget_usd.is_finite() && budget_usd > 0.0 {
        budget_usd
    } else {
        0.0
    };
    let scaled =
        (TICKET_TURNS_PER_REF as f64 * budget / crate::config::TICKET_BUDGET_REF_USD).ceil();
    let scaled = if scaled.is_finite() && scaled > 0.0 {
        scaled.min(u32::MAX as f64) as u32
    } else {
        0
    };
    stage_max_turns.max(scaled)
}

/// R86 F2: a ticket's wall time-out: 120 minutes per
/// `TICKET_BUDGET_REF_USD` ($0.20) of its budget, never below the base,
/// never more than the phase's remaining wall (None = no wall).
pub fn ticket_timeout_min(base_min: u64, budget_usd: f64, remaining_wall_min: Option<u64>) -> u64 {
    let budget = if budget_usd.is_finite() && budget_usd > 0.0 {
        budget_usd
    } else {
        0.0
    };
    let scaled = (base_min as f64 * budget / crate::config::TICKET_BUDGET_REF_USD).ceil();
    let scaled = if scaled.is_finite() && scaled > 0.0 {
        scaled.min(u64::MAX as f64) as u64
    } else {
        0
    };
    let scaled = scaled.max(base_min);
    match remaining_wall_min {
        Some(left) => scaled.min(left.max(1)),
        None => scaled,
    }
}

/// R93 G2: a session with no more than a minute left does not start.
pub const MIN_SESSION_SECS: u64 = 60;

/// R93 G2: one absolute deadline for a ticket's sessions (the first and
/// every repair), instead of handing each the full ticket timeout.
pub fn ticket_deadline(now: std::time::Instant, timeout_min: u64) -> Option<std::time::Instant> {
    (timeout_min > 0).then(|| now + std::time::Duration::from_secs(timeout_min * 60))
}

/// R100 B6: a ticket's clock. The deadline bounds the agent's sessions
/// together (R93 G2); each verification moves it by its whole length, the
/// lock wait included, so grading never costs the model its repair or its
/// lite. The lock wait alone is what the phase wall excludes (R48 D2 a).
#[derive(Debug, Clone, Copy)]
pub struct TicketClock {
    pub deadline: Option<std::time::Instant>,
    pub lock_wait_s: f64,
    pub grading_s: f64,
}

impl TicketClock {
    pub fn start(deadline: Option<std::time::Instant>) -> Self {
        Self {
            deadline,
            lock_wait_s: 0.0,
            grading_s: 0.0,
        }
    }

    /// One verification ended: `grading_s` long, `lock_wait_s` of it waiting.
    pub fn graded(&mut self, lock_wait_s: f64, grading_s: f64) {
        let grading_s = grading_s.max(0.0);
        self.lock_wait_s += lock_wait_s.max(0.0);
        self.grading_s += grading_s;
        self.deadline = self
            .deadline
            .map(|d| d + std::time::Duration::from_secs_f64(grading_s));
    }

    /// The seconds a session may still run; None when the wall has passed.
    pub fn session_left(&self, now: std::time::Instant) -> Option<u64> {
        self.deadline
            .and_then(|d| remaining_session_seconds(d, now))
    }
}

/// R93 G2: the seconds a session may still run under the ticket deadline;
/// None when the wall has passed or a minute or less is left.
pub fn remaining_session_seconds(
    deadline: std::time::Instant,
    now: std::time::Instant,
) -> Option<u64> {
    deadline
        .checked_duration_since(now)
        .map(|d| d.as_secs())
        .filter(|s| *s > MIN_SESSION_SECS)
}

/// R26 R23-7: a repair session gets whatever remains of the guard. The old
/// per-repair 25-turn cap is gone; the guard is shared by the sessions.
#[derive(Debug, PartialEq, Eq)]
pub enum TurnAllowance {
    /// The guard is spent: no repair session can run.
    Exhausted,
    /// `max_turns == 0` means unlimited (the pre-guard behavior).
    Uncapped,
    Capped(u32),
}

pub fn repair_turn_allowance(guard: u32, steps_taken: u32) -> TurnAllowance {
    if guard == 0 {
        return TurnAllowance::Uncapped;
    }
    let left = guard.saturating_sub(steps_taken);
    if left == 0 {
        TurnAllowance::Exhausted
    } else {
        TurnAllowance::Capped(left)
    }
}
/// R23 D4: wall time is a guard; the expected stop is dollars.
pub const CELL_WALL_MIN: u64 = 480;
/// R23 D4: one ticket's per-attempt wall guard.
pub const TICKET_WALL_GUARD_MIN: u64 = 120;

/// Points for one stage: tier x (1.0 full | lite.weight lite | 0 else).
pub fn stage_points(stage: &StageSpec, outcome: LadderOutcome) -> f64 {
    let tier = stage.tier as f64;
    match outcome {
        LadderOutcome::Full => tier,
        LadderOutcome::Lite => {
            tier * stage
                .lite
                .as_ref()
                .map(|l| l.weight)
                .unwrap_or(DEFAULT_LITE_WEIGHT)
        }
        LadderOutcome::Failed | LadderOutcome::Skipped | LadderOutcome::NotReached => 0.0,
    }
}

/// Maximum achievable points for a spec (every stage full).
pub fn max_points(stages: &[StageSpec]) -> f64 {
    stages.iter().map(|s| s.tier as f64).sum()
}

/// A scored ladder: points, ceiling, and the per-stage rows a rollup
/// reports (profile, tier, points).
pub struct LadderScore {
    pub points: f64,
    pub max_points: f64,
    pub rows: Vec<(u32, u32, LadderOutcome, f64)>,
}

/// Score a ladder from per-stage outcomes (missing ids count as Skipped).
pub fn score_ladder(stages: &[StageSpec], outcomes: &[(u32, LadderOutcome)]) -> LadderScore {
    let by_id: HashMap<u32, LadderOutcome> = outcomes.iter().copied().collect();
    let rows: Vec<(u32, u32, LadderOutcome, f64)> = stages
        .iter()
        .map(|s| {
            let outcome = by_id.get(&s.id).copied().unwrap_or(LadderOutcome::Skipped);
            (s.id, s.tier, outcome, stage_points(s, outcome))
        })
        .collect();
    LadderScore {
        points: rows.iter().map(|r| r.3).sum(),
        max_points: max_points(stages),
        rows,
    }
}

#[cfg(test)]
mod tests;
