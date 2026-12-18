//! R74 F1: one health counter for a phase's `live.log`.
//!
//! The same numbers feed the grid's live check (F2), `scripts/run-audit.sh`
//! (F3), the console (F5) and the phase's `campaign.json`. The parser is
//! deliberately line-oriented: the campaign logger writes the agent's
//! `[BENCH-POLICY]` telemetry, its tool calls (`$ ...` / `> ...`) and the
//! provider's errors to `live.log` exactly as they happened.
//!
//! Rules (calibrated on the real 2026-11-08 minimax and luna-pro logs):
//! - `turns`: one per `[BENCH-POLICY] turn=` line.
//! - `tool_errors`: one per `provider stream ended with an error` /
//!   `Upstream error from` line from the provider/harness (never candidate
//!   prose); a local egress-proxy error counts as `infra_errors`, not a
//!   provider tool error (R126 P5 / R102-8).
//! - `ref_queries`: one per tool call whose command names `ref-sql`.
//!   `ref_refused`: one per such call whose output contains
//!   `Connection refused`. A candidate's own `127.0.0.1` check is not a
//!   `ref-sql` query, so it is not counted.
//! - `turn_secs_p50`/`max`: the deltas between the session start
//!   (`[BENCH-POLICY] active maxTurns=`) and each turn marker, reset at
//!   each session start (a new ticket).
//! - `empty_responses`: a turn interval with no `[RESPONSE]` text and no
//!   `[ACTION]`/`$` tool call.
//! - `billed_ratio`: billed / list; set by the rollup writer, not the log.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PhaseHealth {
    pub turns: u64,
    pub tool_errors: u64,
    /// R126 P5 (R102-8): local egress-proxy failures are infrastructure,
    /// never provider tool errors.
    #[serde(default)]
    pub infra_errors: u64,
    pub ref_queries: u64,
    pub ref_refused: u64,
    pub turn_secs_p50: f64,
    pub turn_secs_max: f64,
    pub empty_responses: u64,
    /// R77 F2: the transient 429s omp retried (`Retrying (n/m)`, n < m).
    #[serde(default)]
    pub rate_limited: u64,
    /// billed / list. `None` while the phase is live or when either side is
    /// zero/unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub billed_ratio: Option<f64>,
}

impl PhaseHealth {
    pub fn ref_refused_ratio(&self) -> f64 {
        if self.ref_queries == 0 {
            0.0
        } else {
            self.ref_refused as f64 / self.ref_queries as f64
        }
    }

    pub fn tool_error_ratio(&self) -> f64 {
        if self.turns == 0 {
            0.0
        } else {
            self.tool_errors as f64 / self.turns as f64
        }
    }

    pub fn empty_ratio(&self) -> f64 {
        if self.turns == 0 {
            0.0
        } else {
            self.empty_responses as f64 / self.turns as f64
        }
    }

    /// R74 F5: the console's health colour against F2's thresholds. Red
    /// is a provider fault (the live check stops it); amber is a warning
    /// (a slow median turn or too many ref-sql refusals); green otherwise.
    pub fn severity(&self) -> &'static str {
        let tool = self.tool_errors >= 5 && self.tool_error_ratio() > 0.02;
        let empty = self.empty_responses >= 5 && self.empty_ratio() > 0.05;
        let billed = self.billed_ratio.map(|r| r > 1.25).unwrap_or(false);
        if tool || empty || billed {
            "red"
        } else if self.turn_secs_p50 > 180.0 || self.ref_refused_ratio() > 0.10 {
            "amber"
        } else {
            "green"
        }
    }

    /// The compact health cell's title: every number F1 records.
    pub fn title(&self) -> String {
        let billed = match self.billed_ratio {
            Some(r) => format!("{r:.3}"),
            None => "—".to_string(),
        };
        format!(
            "{} turns · {} tool errors · {} infra errors · ref {}/{} · turn p50 {:.0}s max {:.0}s · {} empty · {} rate limited · billed/list {}",
            self.turns,
            self.tool_errors,
            self.infra_errors,
            self.ref_refused,
            self.ref_queries,
            self.turn_secs_p50,
            self.turn_secs_max,
            self.empty_responses,
            self.rate_limited,
            billed
        )
    }
}

/// R87 F2: a turn's duration from two `HH:MM:SS` clocks. A wrap to the
/// next day is real only when the end is more than 12 hours "before" the
/// start (a midnight crossing); any other backwards step -- a resume's
/// lines -- is 0 s, not 86,394 s.
fn turn_secs(start: u64, end: u64) -> u64 {
    if end >= start {
        end - start
    } else if start - end > 12 * 3600 {
        end + 86_400 - start
    } else {
        0
    }
}

fn clock(line: &str) -> Option<u64> {
    // `[HH:MM:SS] ...`
    let rest = line.strip_prefix('[')?;
    let (hms, _) = rest.split_once(']')?;
    let mut it = hms.split(':');
    let h: u64 = it.next()?.parse().ok()?;
    let m: u64 = it.next()?.parse().ok()?;
    let s: u64 = it.next()?.parse().ok()?;
    Some(h * 3600 + m * 60 + s)
}

fn body(line: &str) -> &str {
    match line.strip_prefix('[') {
        Some(rest) => rest
            .split_once(']')
            .map(|(_, b)| b.trim_start())
            .unwrap_or(line),
        None => line,
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// R79-10: judge a turn left open by a new session or a new turn, with
/// the last response/tool as its end. The turn is counted once, with its
/// time, and an empty one is still empty.
fn judge_open_turn(
    h: &mut PhaseHealth,
    start: Option<u64>,
    now: Option<u64>,
    has_response: bool,
    has_tool: bool,
    deltas: &mut Vec<f64>,
) {
    let Some(start) = start else { return };
    let end = now.unwrap_or(start);
    deltas.push(turn_secs(start, end) as f64);
    if !has_response && !has_tool {
        h.empty_responses += 1;
    }
}

/// Parse one phase's `live.log` text.
pub fn health_from_live_log(text: &str) -> PhaseHealth {
    let mut h = PhaseHealth::default();
    let mut session_start: Option<u64> = None;
    let mut last_turn: Option<u64> = None;
    // R79-1: the opencode turn start (the [LIVE] marker) and the last
    // response/tool clock; a turn is judged at its end ([TELEMETRY] or
    // the log end), never at its start.
    let mut turn_start: Option<u64> = None;
    let mut last_event: Option<u64> = None;
    let mut deltas: Vec<f64> = Vec::new();
    let mut ref_block = false;
    let mut ref_refused_in_block = false;
    let mut has_response = false;
    let mut has_tool = false;
    // R79-2: opencode's extra step_starts are retried requests. They are
    // counted as rate-limited retries only when the run also ends in a
    // 429; a stream-error retry is a tool error, not a rate limit.
    // R79-17: both are per session, so one session's 429 never marks
    // another session's retries.
    let mut session_retries: u64 = 0;
    let mut session_saw_429 = false;

    for line in text.lines() {
        if line.contains("[BENCH-POLICY] active maxTurns=") {
            // A new ticket/session: the turn clock restarts and the first
            // turn's duration is measured from here. R79-10/R79-17: judge
            // the open turn and flush the finished session's 429s.
            judge_open_turn(
                &mut h,
                turn_start.take(),
                clock(line).or(last_event),
                has_response,
                has_tool,
                &mut deltas,
            );
            if session_saw_429 {
                h.rate_limited += session_retries;
            }
            session_retries = 0;
            session_saw_429 = false;
            session_start = clock(line);
            last_turn = None;
            ref_block = false;
            ref_refused_in_block = false;
            has_response = false;
            has_tool = false;
            continue;
        }
        // R79 F2: the opencode runner's session markers. A new session
        // starts at `[LIVE] Agent initialized`; each `[LIVE] Turn N
        // started` is one turn (the omp `[BENCH-POLICY] turn=` shape).
        if line.contains("[LIVE] Agent initialized") {
            judge_open_turn(
                &mut h,
                turn_start.take(),
                clock(line).or(last_event),
                has_response,
                has_tool,
                &mut deltas,
            );
            if session_saw_429 {
                h.rate_limited += session_retries;
            }
            session_retries = 0;
            session_saw_429 = false;
            session_start = clock(line);
            last_turn = None;
            turn_start = None;
            last_event = None;
            ref_block = false;
            ref_refused_in_block = false;
            has_response = false;
            has_tool = false;
            continue;
        }
        if line.contains("[LIVE] Turn ") && line.contains(" started") {
            if turn_start.is_some() {
                // R79-2/R79-10: opencode's extra step_start is a retried
                // request; judge the open turn (its time, empty or not)
                // and count the retry.
                judge_open_turn(
                    &mut h,
                    turn_start.take(),
                    clock(line).or(last_event),
                    has_response,
                    has_tool,
                    &mut deltas,
                );
                session_retries += 1;
            }
            h.turns += 1;
            turn_start = clock(line);
            has_response = false;
            has_tool = false;
            ref_block = false;
            ref_refused_in_block = false;
            continue;
        }
        // R102 D5: grading is not a turn. A turn left open when the agent
        // stopped (no [TELEMETRY]) ends at the grading start, not at the
        // next session's clock or the log's end, so a long verification is
        // never counted as a slow turn.
        if line.contains("[GRADING] start") {
            judge_open_turn(
                &mut h,
                turn_start.take(),
                clock(line).or(last_event),
                has_response,
                has_tool,
                &mut deltas,
            );
            continue;
        }
        // R79-1: the opencode step's end judges the turn and its time.
        if line.contains("[TELEMETRY] turn=") {
            if let Some(start) = turn_start.take() {
                let now = clock(line).or(last_event).unwrap_or(start);
                deltas.push(turn_secs(start, now) as f64);
                if !has_response && !has_tool {
                    h.empty_responses += 1;
                }
            }
            continue;
        }
        if line.contains("[BENCH-POLICY] turn=") {
            h.turns += 1;
            let now = clock(line).or(last_turn).or(session_start);
            if let (Some(prev), Some(now)) = (last_turn.or(session_start), now) {
                deltas.push(turn_secs(prev, now) as f64);
            }
            last_turn = now;
            if !has_response && !has_tool {
                h.empty_responses += 1;
            }
            has_response = false;
            has_tool = false;
            ref_block = false;
            ref_refused_in_block = false;
            continue;
        }
        let lower_line = line.to_ascii_lowercase();
        let b = body(line);
        // R126 P5 (R102-8): candidate prose is never scanned for provider
        // error words; the old omp harness's tool-error line ("> Tool call
        // was not executed...") is a harness line and stays counted.
        let candidate_prose = b.starts_with("[RESPONSE]")
            || b.starts_with("[THOUGHT]")
            || b.starts_with("[ACTION]")
            || b.starts_with("[OMP]")
            || b.starts_with("$ ")
            || (b.starts_with("> ") && !b.starts_with("> Tool call was not executed"));
        let json_error =
            line.contains("\"type\":\"error\"") || line.contains("\"type\": \"error\"");
        if !candidate_prose
            && (line.contains("provider stream ended with an error")
                || line.contains("Upstream error from")
                // R100 B1: a transport failure is a provider tool error too.
                || lower_line.contains("transport:")
                || lower_line.contains("socket connection was closed")
                // R102 D5: a structured error event names its class even when
                // the message has no "transport:" text (getaddrinfo, a dead
                // egress proxy). One line is one error, whatever else it says.
                || (json_error
                    && (line.contains("provider.stream")
                        || line.contains("stream broke")
                        || line.contains("stream ended")
                        || line.contains("\"provider.transport\"")
                        || line.contains("\"provider.internal\""))))
        {
            // R102-8: our own egress allowlist proxy failing is infra, not
            // a provider tool error.
            if lower_line.contains("egress-proxy")
                || lower_line.contains("egress_proxy")
                || lower_line.contains("subdollar-egress")
                || lower_line.contains("local egress proxy")
            {
                h.infra_errors += 1;
            } else {
                h.tool_errors += 1;
            }
        }
        if !candidate_prose
            && (line.contains("\"status\":429") || line.contains("provider.rate-limit"))
        {
            session_saw_429 = true;
        }
        // R77 F2: a transient 429 (omp's retry line with n < m) is
        // counted; the classifier is the one rule F1 uses. Only lines
        // with a retry marker can be transient, so the JSON parse in the
        // classifier is not paid for every log line.
        if b.starts_with("[STDERR]")
            && b.contains("Retrying (")
            && matches!(
                crate::sandbox::agent::classify_billing_error(b),
                Some(crate::sandbox::agent::BillingSignal::RateLimited)
            )
        {
            h.rate_limited += 1;
        }
        if b.starts_with("$ ") {
            ref_block = b.contains("ref-sql");
            ref_refused_in_block = false;
            has_tool = true;
            if ref_block {
                h.ref_queries += 1;
            }
        } else if b.starts_with("> ") {
            if ref_block && !ref_refused_in_block && b.contains("Connection refused") {
                h.ref_refused += 1;
                ref_refused_in_block = true;
            }
        } else if b.starts_with("[RESPONSE]")
            || b.starts_with("[OMP]")
            || b.starts_with("[BENCH-EVENT]")
        {
            has_response = true;
            last_event = clock(line).or(last_event);
        } else if b.starts_with("[ACTION]") {
            last_event = clock(line).or(last_event);
            has_tool = true;
            // R79 F2: the opencode `[ACTION] {tool} {json}` line carries the
            // tool command and its result. The omp `[ACTION]` line has no
            // JSON; the parse simply does nothing there.
            if let Some(idx) = b.find('{') {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&b[idx..]) {
                    let command = v
                        .pointer("/part/state/input/command")
                        .and_then(|c| c.as_str())
                        .unwrap_or("");
                    let output = v
                        .pointer("/part/state/output")
                        .and_then(|c| c.as_str())
                        .unwrap_or("");
                    let mut content = String::new();
                    if let Some(items) = v.pointer("/part/state/content").and_then(|c| c.as_array())
                    {
                        for item in items {
                            if let Some(t) = item.get("text").and_then(|t| t.as_str()) {
                                content.push_str(t);
                            }
                        }
                    }
                    if command.contains("ref-sql") {
                        h.ref_queries += 1;
                        if output.contains("Connection refused")
                            || content.contains("Connection refused")
                        {
                            h.ref_refused += 1;
                        }
                    }
                }
            }
        }
    }

    // R79-1: a last turn with no [TELEMETRY] is judged at the log end,
    // with the last response/tool as its end.
    judge_open_turn(
        &mut h,
        turn_start,
        last_event,
        has_response,
        has_tool,
        &mut deltas,
    );
    if session_saw_429 {
        h.rate_limited += session_retries;
    }
    h.turn_secs_max = deltas.iter().copied().fold(0.0, f64::max);
    h.turn_secs_p50 = median(deltas);
    h
}

/// Read a finished (or live) phase directory. The billed ratio is known
/// only once the rollup has both sides.
pub fn health_for_run_dir(dir: &Path, list_usd: f64, billed_usd: f64) -> PhaseHealth {
    let text = std::fs::read_to_string(dir.join("live.log")).unwrap_or_default();
    let mut h = health_from_live_log(&text);
    if list_usd > 0.0 && billed_usd > 0.0 {
        h.billed_ratio = Some(billed_usd / list_usd);
    }
    h
}
