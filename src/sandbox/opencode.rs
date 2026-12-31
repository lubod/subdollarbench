use anyhow::{anyhow, Result};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use crate::sandbox::agent::{
    AgentRunSpec, OmpBillingError, OmpExecutionError, OmpProviderFaultError, OmpSessionStats,
};

/// Pinned OpenCode version. Must match `ARG OPENCODE_VERSION` in
/// `Dockerfile.sandbox`; bump together (same discipline as OMP_VERSION).
pub const OPENCODE_VERSION: &str = "2.0.24";

/// R82 F4: an event timestamp (ms) as the log clock.
fn map_clock(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|d| d.format("%H:%M:%S").to_string())
        .unwrap_or_else(|| "00:00:00".to_string())
}

/// Second harness adapter: runs the agent loop with the OpenCode CLI
/// (`opencode run`) inside the same `subdollar-sandbox` container family.
///
/// Verified spikes (2026-10-07, `opencode/ling-3.1-flash-free`):
/// - headless `run --format json --auto` exits 0 and writes files through
///   the host background service; stored Console auth works non-interactively.
///
/// Free-tier caveat (measured 2026-10-07): `opencode/*-free` models 403
/// (`FreeTierError: usable only from within OpenCode`) under `--standalone`,
/// which the sandbox requires. Prefer `openrouter/*` ids (env key) for
/// bench trials; free-tier models only work through the host background
/// service, unreachable from the sandbox.
/// - per-step `step_finish` events carry `{tokens:{input,output,reasoning,
///   cache:{read,write}}, cost}`, summed here into `OmpSessionStats`;
/// - sessions isolate by explicit `--session <run_id>` (+ per-run workdir);
/// - effort is machine-level first: benchmark effort maps to a model
///   `#variant` (`-m provider/model#variant`, defined per-trial via
///   `OPENCODE_CONFIG_CONTENT`) which the openrouter package forwards as
///   native `reasoning.effort`; prose effort line stays as fallback, and a
///   variant-resolution failure retries prose-only (today's behavior).
///
/// R82 F4: one step's usage, priced from the snapshot.
#[derive(Debug, Clone, Default)]
pub(crate) struct OpenCodeStepUsage {
    pub prompt: u64,
    pub completion: u64,
    pub cached: u64,
    pub cache_write: u64,
    pub total: u64,
    pub cost: f64,
}

/// R82 F4: what one event changes in the runner besides its lines.
#[derive(Debug, Default)]
pub(crate) struct OpenCodeEventEffects {
    pub usage: Option<OpenCodeStepUsage>,
    pub variant_failed: bool,
    pub rate_limited: bool,
    /// R100 B1: the provider connection died mid-session (a transport
    /// error), not the model's answer.
    pub transport_failed: bool,
    /// R102 D3d: that transport error was our own egress proxy.
    pub transport_egress: bool,
    pub billing: Option<String>,
    pub limit: Option<String>,
}

pub struct OpenCodeRunner;

impl OpenCodeRunner {
    /// Stats mapping (documented, lossless):
    /// prompt = Σ input, completion = Σ (output + reasoning),
    /// cached = Σ cache.read, total = Σ (input + output + reasoning).
    /// Reasoning bills provider-side as completion, so it joins completion.
    /// R82 F4: one step's usage, priced from the committed snapshot
    /// (never the provider's own `part.cost`). The mapping and the
    /// `add_step` accumulator share it.
    fn step_usage(tokens: &serde_json::Value, model: &str) -> OpenCodeStepUsage {
        let u64f = |v: Option<&serde_json::Value>| v.and_then(|x| x.as_u64()).unwrap_or(0);
        let input = u64f(tokens.get("input"));
        let output = u64f(tokens.get("output"));
        let reasoning = u64f(tokens.get("reasoning"));
        let cache_read = tokens
            .get("cache")
            .and_then(|c| c.get("read"))
            .and_then(|x| x.as_u64())
            .unwrap_or(0);
        let cache_write = tokens
            .get("cache")
            .and_then(|c| c.get("write"))
            .and_then(|x| x.as_u64())
            .unwrap_or(0);
        let cost = crate::cost::ModelPricing::for_model(model)
            .compute_cost_with_cache_and_write(input, cache_read, output + reasoning, cache_write)
            .total_cost_usd;
        OpenCodeStepUsage {
            prompt: input,
            completion: output + reasoning,
            cached: cache_read,
            cache_write,
            total: input + output + reasoning + cache_write,
            cost,
        }
    }

    fn apply_usage(stats: &mut OmpSessionStats, u: &OpenCodeStepUsage) {
        stats.prompt_tokens += u.prompt;
        stats.completion_tokens += u.completion;
        stats.cached_tokens += u.cached;
        stats.cache_write_tokens += u.cache_write;
        stats.total_tokens += u.total;
        stats.cost_usd += u.cost;
        stats.max_call_usd = stats.max_call_usd.max(u.cost);
    }

    #[cfg(test)]
    fn add_step(stats: &mut OmpSessionStats, tokens: &serde_json::Value, model: &str) -> f64 {
        let u = Self::step_usage(tokens, model);
        Self::apply_usage(stats, &u);
        u.cost
    }

    /// R84 F1: the run's opencode db also counts the calls opencode makes
    /// outside its `step_finish` events (the end-of-run summary call). Add
    /// only what the events missed, priced from the same snapshot; the db
    /// never lowers the events' count, and a missing or unreadable db
    /// leaves them and logs why (never a harness fault).
    ///
    /// The db's `tokens_input` is the fresh input, `tokens_output` +
    /// `tokens_reasoning` the completion, and the cache columns are the
    /// read and write counts — the same buckets `step_usage` maps. The
    /// logged `+<tokens>` is the step-event `total` shape (fresh +
    /// completion + cache write; cached reads are counted separately).
    fn reconcile_db_usage(
        db_path: &std::path::Path,
        stats: &mut OmpSessionStats,
        model: &str,
        log: &mut dyn FnMut(String),
    ) {
        let (db_fresh, db_completion, db_cached, db_write) =
            match Self::db_usage(db_path, Duration::from_secs(5)) {
                Ok(v) => v,
                Err(e) => {
                    log(format!("[COST] reconcile skipped: {e}"));
                    return;
                }
            };
        let fresh = db_fresh.saturating_sub(stats.prompt_tokens);
        let completion = db_completion.saturating_sub(stats.completion_tokens);
        let cached_delta = db_cached.saturating_sub(stats.cached_tokens);
        let write_delta = db_write.saturating_sub(stats.cache_write_tokens);
        let lowered = db_fresh < stats.prompt_tokens
            || db_completion < stats.completion_tokens
            || db_cached < stats.cached_tokens
            || db_write < stats.cache_write_tokens;
        if fresh == 0 && completion == 0 && cached_delta == 0 && write_delta == 0 {
            if lowered {
                log("[COST] reconcile: the step events show more tokens than the session db; keeping the events".to_string());
            }
            return;
        }
        let cost = crate::cost::ModelPricing::for_model(model)
            .compute_cost_with_cache_and_write(fresh, cached_delta, completion, write_delta)
            .total_cost_usd;
        stats.prompt_tokens += fresh;
        stats.completion_tokens += completion;
        stats.cached_tokens += cached_delta;
        stats.cache_write_tokens += write_delta;
        stats.total_tokens += fresh + completion + write_delta;
        stats.cost_usd += cost;
        log(format!(
            "[COST] reconciled: +{} tokens, +${:.8} (calls the events didn't report)",
            fresh + completion + write_delta,
            cost
        ));
        if lowered {
            log("[COST] reconcile: the step events show more tokens than the session db in some kinds; kept the events' counts".to_string());
        }
    }

    /// The tokens of every session in the session db: fresh input,
    /// completion, cache reads and cache writes.
    fn db_usage(
        db_path: &std::path::Path,
        busy: Duration,
    ) -> std::result::Result<(u64, u64, u64, u64), String> {
        // READ_ONLY: a missing file must not be created, and a live run's
        // db is never written by the runner. R108 S2: only a regular file
        // is opened; a link is refused by SQLITE_OPEN_NOFOLLOW, and the
        // metadata check keeps a FIFO from blocking the runner.
        let regular = std::fs::symlink_metadata(db_path)
            .map(|m| m.file_type().is_file())
            .unwrap_or(false);
        if !regular {
            return Err(format!("{} is not a regular file", db_path.display()));
        }
        let conn = rusqlite::Connection::open_with_flags(
            db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|e| format!("cannot open {}: {e}", db_path.display()))?;
        let _ = conn.busy_timeout(busy);
        let totals: rusqlite::Result<(i64, i64, i64, i64, i64)> = conn.query_row(
            "select coalesce(sum(tokens_input), 0), coalesce(sum(tokens_output), 0), \
             coalesce(sum(tokens_reasoning), 0), coalesce(sum(tokens_cache_read), 0), \
             coalesce(sum(tokens_cache_write), 0) from session_v2",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        );
        let (input, output, reasoning, cached, write) =
            totals.map_err(|e| format!("cannot read session_v2: {e}"))?;
        let count = |n: i64| n.max(0) as u64;
        Ok((
            count(input),
            count(output) + count(reasoning),
            count(cached),
            count(write),
        ))
    }

    /// R160 M1: the list price of every call so far. A helper agent
    /// (opencode's `subagent` tool) has a session of its own, which the
    /// event stream never shows; the db has it after each call. None when
    /// the db can't be read: the events alone count then.
    fn db_cost(db_path: &std::path::Path, model: &str) -> Option<f64> {
        let (fresh, completion, cached, write) =
            Self::db_usage(db_path, Duration::from_millis(200)).ok()?;
        let cost = crate::cost::ModelPricing::for_model(model)
            .compute_cost_with_cache_and_write(fresh, cached, completion, write);
        Some(cost.total_cost_usd)
    }

    /// R82 F4: the `--format json` event -> bench log line mapping, out
    /// of the run loop so the fixture capture and the runner use one
    /// implementation. The caller owns the turn counter and the
    /// accumulated stats; `spent`/`tokens` are the totals *before* this
    /// event (the step's usage is added here for the telemetry line and
    /// returned for the caller to apply).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn opencode_event_lines(
        v: &serde_json::Value,
        raw: &str,
        turn: u32,
        max_turns: u32,
        spent: f64,
        tokens: u64,
        cost_model: &str,
        max_budget: f64,
    ) -> (Vec<String>, OpenCodeEventEffects) {
        let mut lines = Vec::new();
        let mut effects = OpenCodeEventEffects::default();
        let etype = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        match etype {
            "step_start" => {
                if max_turns > 0 && turn > max_turns {
                    effects.limit = Some(format!("max turns {max_turns} reached"));
                } else {
                    lines.push(format!("[LIVE] Turn {turn} started"));
                }
            }
            "tool_use" => {
                let tool = v
                    .pointer("/part/tool")
                    .or_else(|| v.get("tool"))
                    .and_then(|t| t.as_str())
                    .unwrap_or("tool");
                lines.push(format!("[ACTION] {} {}", tool, Self::cap_line(raw)));
            }
            "text" => {
                let text = v
                    .pointer("/part/text")
                    .or_else(|| v.get("text"))
                    .and_then(|t| t.as_str())
                    .unwrap_or(raw);
                // R89 F3: the model's own words are never a provider fault
                // signal. Ticket 18 (auth, limits) invites prose like
                // "reject unauthorized connections" or "add a rate limit";
                // only structured error events and the raw provider error
                // payload are classified (below and on the stderr path).
                lines.push(format!("[RESPONSE] {}", Self::cap_line(text)));
            }
            "step_finish" => {
                let toks = v
                    .pointer("/part/tokens")
                    .or_else(|| v.get("tokens"))
                    .cloned()
                    .unwrap_or(serde_json::Value::Null);
                let usage = Self::step_usage(&toks, cost_model);
                lines.push(format!(
                    "[TELEMETRY] turn={} max_turns={} spent={:.6} tokens={}",
                    turn,
                    max_turns,
                    spent + usage.cost,
                    tokens + usage.prompt + usage.completion + usage.cached
                ));
                if spent + usage.cost > max_budget {
                    effects.limit = Some(format!("budget ${max_budget:.2} exceeded"));
                }
                effects.usage = Some(usage);
            }
            _ => {
                if Self::is_variant_unavailable_event(v) {
                    effects.variant_failed = true;
                    lines.push(
                        "[VARIANT] model variant unavailable; will retry prose-only".to_string(),
                    );
                }
                // R89 F3: only a structured error event (or the provider's
                // raw stderr) is classified. Another event's text is not.
                let provider_error = etype == "error" || etype == "stderr";
                let rate_event = provider_error && Self::is_rate_limit_event(v, raw);
                if rate_event {
                    effects.rate_limited = true;
                }
                if provider_error && !rate_event && Self::is_transport_error(raw) {
                    effects.transport_failed = true;
                    effects.transport_egress = Self::is_local_egress_error(raw);
                }
                if let Some(reason) = Self::provider_auth_billing_reason(v) {
                    lines.push(format!("[BILLING] {reason}"));
                    effects.billing = Some(reason);
                }
                if provider_error && !rate_event {
                    if let Some(reason) = Self::error_event_billing_reason(raw) {
                        lines.push(format!("[BILLING] {reason}"));
                        effects.billing = Some(reason.to_string());
                    }
                }
                if etype == "stderr" {
                    lines.push(format!(
                        "[STDERR] {}",
                        v.get("line").and_then(|l| l.as_str()).unwrap_or(raw)
                    ));
                } else if etype == "header" {
                    // The capture's session header; the runner emits its
                    // own from the launch parameters.
                } else {
                    lines.push(format!("[LOG] {}", Self::cap_line(raw)));
                }
            }
        }
        (lines, effects)
    }

    /// R82 F4: map a raw `--format json` events file to the fixture's
    /// lines (the header, the runner lines and the stderr lines). The
    /// capture script and the fixture test call this; the runner uses
    /// [`Self::opencode_event_lines`] directly.
    pub fn opencode_map_events(text: &str, model: &str) -> String {
        let mut turn = 0u32;
        let mut stats = OmpSessionStats::default();
        let mut spent = 0.0;
        let mut out: Vec<String> = Vec::new();
        let mut first_ts: Option<i64> = None;
        let mut last_clock = "00:00:00".to_string();
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) else {
                continue;
            };
            let ts = v.get("timestamp").and_then(|t| t.as_i64());
            if first_ts.is_none() {
                first_ts = ts;
            }
            if let Some(ts) = ts {
                last_clock = map_clock(ts);
            }
            let etype = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
            if etype == "step_start" {
                turn += 1;
            }
            let tokens = stats.prompt_tokens + stats.completion_tokens + stats.cached_tokens;
            let (lines, effects) =
                Self::opencode_event_lines(&v, trimmed, turn, 0, spent, tokens, model, f64::MAX);
            if let Some(u) = effects.usage {
                Self::apply_usage(&mut stats, &u);
                spent += u.cost;
            }
            for l in lines {
                out.push(format!("[{last_clock}] {l}"));
            }
        }
        let clock = first_ts
            .map(map_clock)
            .unwrap_or_else(|| "00:00:00".to_string());
        let mut text = format!(
            "[{clock}] [LIVE] Agent initialized (opencode {OPENCODE_VERSION}). Max turns: 0, Budget: $0.00\n"
        );
        for line in out {
            text.push_str(&line);
            text.push('\n');
        }
        text
    }

    /// Provider rate-limit signal on one `--format json` event or raw line.
    /// Structured-only for digits: a bare 429 (token counts, toolCallIds)
    /// must never match — only `status`/`code`-shaped 429s, `rate-limit`
    /// type slugs, and explicit rate-limit phrases. Billing/auth (402/401)
    /// never match here; those keep the immediate wave-pause path.
    fn is_rate_limit_event(v: &serde_json::Value, raw: &str) -> bool {
        fn walk(x: &serde_json::Value) -> bool {
            match x {
                serde_json::Value::String(s) => {
                    let l = s.to_lowercase();
                    l.contains("rate-limit")
                        || l.contains("rate_limit")
                        || l.contains("temporarily rate-limited")
                }
                serde_json::Value::Array(a) => a.iter().any(walk),
                serde_json::Value::Object(m) => m.iter().any(|(k, val)| {
                    let kl = k.to_lowercase();
                    if (kl == "status" || kl == "code" || kl == "statuscode")
                        && val.as_u64() == Some(429)
                    {
                        return true;
                    }
                    if kl == "type"
                        && val
                            .as_str()
                            .map(|s| s.to_lowercase().contains("rate-limit"))
                            .unwrap_or(false)
                    {
                        return true;
                    }
                    walk(val)
                }),
                _ => false,
            }
        }
        if walk(v) {
            return true;
        }
        let l = raw.to_lowercase();
        l.contains("rate limit")
            || l.contains("rate-limit")
            || l.contains("rate_limit")
            || l.contains("too many requests")
    }

    /// R100 B1: the provider's stream/connection died mid-session. This is
    /// a transport failure, not a model answer; the runner resumes the
    /// same session up to twice before the phase becomes a provider fault.
    fn is_transport_error(raw: &str) -> bool {
        let l = raw.to_ascii_lowercase();
        l.contains("transport:")
            || l.contains("provider.transport")
            || l.contains("provider.internal")
            || l.contains("getaddrinfo")
            || l.contains("network connection lost")
            || l.contains("socket connection was closed")
            || l.contains("connection reset by peer")
            || l.contains("unexpected eof")
            || l.contains("connection closed")
    }

    /// R102 D3d: a dead connection that names the run's own egress
    /// allowlist proxy (`egress-proxy`, alias of the sidecar) is our
    /// infrastructure, not the provider.
    fn is_local_egress_error(raw: &str) -> bool {
        let l = raw.to_ascii_lowercase();
        l.contains("egress-proxy") || l.contains("egress_proxy") || l.contains("subdollar-egress")
    }

    /// Backoff before resume attempt `attempt` (0-based): 60s doubling,
    /// capped at 15min. Sleeps in small slices so cancel/deadline break it.
    fn backoff_sleep(attempt: u32, deadline: SystemTime, cancel: &Option<Arc<AtomicBool>>) -> bool {
        Self::pause(
            (60u64.saturating_mul(1u64 << attempt.min(4))).min(900),
            deadline,
            cancel,
        )
    }

    /// Sleep in small slices so cancel/deadline break it.
    fn pause(secs: u64, deadline: SystemTime, cancel: &Option<Arc<AtomicBool>>) -> bool {
        for _ in 0..secs.saturating_mul(2) {
            if SystemTime::now() > deadline {
                return false;
            }
            if cancel
                .as_ref()
                .map(|f| f.load(Ordering::SeqCst))
                .unwrap_or(false)
            {
                return false;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        true
    }

    /// A "clean exit" that never ran the model: the provider answered the
    /// attempt with a rate-limit/quota signal (per-attempt flag) and the
    /// whole session produced zero model tokens and zero tool calls. The
    /// process exit code says nothing about the model on a 429 wall —
    /// opencode's internal retry ladder can exit 0 — so this must never
    /// conclude as a model verdict. Live defect this fixes: the free-tier
    /// `free-models-per-day-high-balance` quota, 4 trials x ~50 min of
    /// backoff, each recorded as `failed_tests` with 0 tokens and ranked
    /// P@1 0% — the exact provider-fault-as-model-failure this repo's
    /// non-result doctrine (RULES 2026-10-13) exists to exclude.
    fn is_throttled_noop(rate_limited: bool, total_tokens: u64, tools: u32) -> bool {
        rate_limited && total_tokens == 0 && tools == 0
    }

    fn cap_line(s: &str) -> String {
        const MAX: usize = 1500;
        if s.len() > MAX {
            // Byte slicing can split a multi-byte char (CJK/emoji) and
            // panic the reader thread; floor to a char boundary instead.
            let idx = s.floor_char_boundary(MAX);
            format!("{}…[truncated]", &s[..idx])
        } else {
            s.to_string()
        }
    }

    /// OpenRouter-only policy: the bench standardizes on `openrouter/*` ids
    /// so spend, rate limits, and capped run keys behave identically across
    /// harnesses. Console-routed ids (`opencode/*`, incl. `-free`) fail here
    /// before a trial burns (free tier 403s headless under `--standalone`).
    fn resolve_model_id(model: &str) -> Result<String> {
        let m = model.trim();
        if m.starts_with("openrouter/") {
            Ok(m.to_string())
        } else {
            Err(anyhow!(
                "opencode harness is OpenRouter-only: model '{}' rejected                  (use openrouter/<provider>/<model>; opencode/* ids route via                  Console, whose free tier 403s headless runs)",
                m
            ))
        }
    }

    /// Snapshot stats for return: the reader thread counts turns in `turns`
    /// (one per `step_start` event) while token/cost accumulate in `stats`.
    /// Both must merge here — every exit path below returns this snapshot.
    /// Without the merge, `steps_taken` stays at its default 0 and every
    /// OpenCode manifest records `turns: 0` (measured 171/171 rows; OMP
    /// sets the field, so the defect is harness-correlated, not data).
    fn snapshot_stats(
        stats: &std::sync::Mutex<OmpSessionStats>,
        turns: &std::sync::atomic::AtomicU32,
        effort_effective: Option<String>,
    ) -> OmpSessionStats {
        let mut st = stats.lock().unwrap().clone();
        st.steps_taken = turns.load(Ordering::SeqCst);
        st.effort_effective = effort_effective;
        st
    }

    /// Effective effort label for the manifest: the `#variant` that ran, or
    /// `prose-only` when no variant mapped (other levels) or resolution
    /// fell back. Mirrors OMP's session-negotiated level on the other
    /// harness: requested effort lives on the row, this says what ran.
    fn resolve_effort_effective(variant_id: &Option<String>, disabled: bool) -> String {
        match (variant_id, disabled) {
            (Some(v), false) => format!("#{v}"),
            _ => "prose-only".to_string(),
        }
    }

    /// Map benchmark effort to an OpenCode model `#variant` (machine-level
    /// reasoning control, mirroring OMP's `--thinking` flag). low/high/max
    /// (plus the empty/default/auto alias for high) and, since R119 E1,
    /// medium and xhigh get variants; other levels stay prose-only rather
    /// than risking unknown-variant failures on untested levels. A model
    /// that does not offer the level is refused before the cell spends
    /// (`scripts/sql-cell.sh`, R119 E2).
    fn variant_for_effort(effort: &str) -> Option<String> {
        match effort.trim().to_lowercase().as_str() {
            "low" | "medium" | "high" | "xhigh" | "max" => Some(effort.trim().to_lowercase()),
            "" | "default" | "auto" => Some("high".to_string()),
            _ => None,
        }
    }

    /// Inline `OPENCODE_CONFIG_CONTENT` defining low/high/max variants for
    /// one OpenRouter model. Default catalog variants do NOT cover our
    /// models (measured live: `#max` on ling-3.1-flash errors
    /// `provider.no-route: Variant unavailable`), so each trial carries its
    /// own definitions. Shape mirrors what the openrouter provider package
    /// generates internally for effort variants (`settings.reasoning.effort`
    /// = OpenRouter's native reasoning parameter). Env-passed so no config
    /// files pollute the candidate workspace.
    #[cfg(test)]
    fn variant_config_json(model_bare: &str) -> String {
        Self::variant_config_json_with_base(model_bare, None)
    }

    /// R85 F1: the cell path passes the run's billing proxy as the
    /// OpenRouter baseURL; the R84 F2 test hook (`SDB_OPENCODE_BASE_URL`)
    /// wins when set, so the paid probe keeps its own proxy.
    fn variant_config_json_with_base(model_bare: &str, base: Option<&str>) -> String {
        // R79-4: the snapshot pin, sent through the OpenRouter provider
        // options (`provider.only`/`order`), the same endpoint the omp
        // check pins. This one function builds the per-trial config the
        // unit test reads.
        let mut config = serde_json::json!({
            // R82 F2: the session's title/summary model is the career
            // model, not opencode's default small model; the per-model
            // body pin then covers both.
            "model": format!("openrouter/{model_bare}"),
            "small_model": format!("openrouter/{model_bare}"),
            "providers": {
                "openrouter": {
                    "models": {
                        model_bare: {
                            "variants": [
                                {"id": "low", "settings": {"reasoning": {"effort": "low"}}},
                                {"id": "high", "settings": {"reasoning": {"effort": "high"}}},
                                {"id": "max", "settings": {"reasoning": {"effort": "max"}}},
                                // R119 E1: appended, so the three above keep
                                // their place and settings.
                                {"id": "medium", "settings": {"reasoning": {"effort": "medium"}}},
                                {"id": "xhigh", "settings": {"reasoning": {"effort": "xhigh"}}}
                            ]
                        }
                    }
                }
            }
        });
        // R79-4: the pin goes in the model's request body. opencode
        // 2.0.24 ignores the model `options` shape and a provider-wide
        // `body` would pin the title model too; the per-model body is
        // the shape it forwards (proved at $0 on the free tier: a wrong
        // pin is refused by OpenRouter's routing, the right one runs).
        if let Some(pin) = crate::cost::calculator::provider_for_model(model_bare) {
            config["providers"]["openrouter"]["models"][model_bare]["body"] = serde_json::json!({
                "provider": {"only": [pin], "order": [pin]}
            });
        }
        let base = std::env::var("SDB_OPENCODE_BASE_URL")
            .ok()
            .filter(|s| !s.is_empty())
            .or_else(|| base.map(|s| s.to_string()));
        if let Some(base) = base {
            config["providers"]["openrouter"]["settings"] = serde_json::json!({"baseURL": base});
        }
        config.to_string()
    }

    /// R79-2: the billing signal of an opencode error event: the 402
    /// quota and the exhausted 429 are faults; a broken stream is not.
    fn error_event_billing_reason(line: &str) -> Option<String> {
        match crate::sandbox::agent::classify_billing_error(line) {
            Some(crate::sandbox::agent::BillingSignal::Fault(reason)) => Some(reason.to_string()),
            _ => None,
        }
    }

    /// Client-side variant-resolution failure: instant, zero-spend, retryable
    /// without the suffix (prose-only effort = today's behavior). Real shape
    /// captured from a live probe — distinct from rate-limit (429 shapes)
    /// and billing (401/402) events, which must keep their own paths.
    fn is_variant_unavailable_event(v: &serde_json::Value) -> bool {
        let t = v
            .pointer("/error/type")
            .and_then(|t| t.as_str())
            .unwrap_or("");
        let msg = v
            .pointer("/error/message")
            .and_then(|m| m.as_str())
            .unwrap_or("");
        t == "provider.no-route" && msg.contains("Variant unavailable")
    }

    /// The auth/billing reason of a provider error event, if any (round-13
    /// ops: opencode emits these on stdout as JSON and stderr stays empty, so
    /// the stderr classifier never sees them — a stale API key surfaced as
    /// "exited with no further detail" and burned a cell).
    fn provider_auth_billing_reason(v: &serde_json::Value) -> Option<String> {
        let t = v.pointer("/error/type").and_then(|t| t.as_str())?;
        if t != "provider.auth" && t != "provider.billing" {
            return None;
        }
        let msg = v
            .pointer("/error/message")
            .and_then(|m| m.as_str())
            .unwrap_or("the provider rejected the request");
        Some(format!(
            "opencode {t}: {msg} (check the API key: the repo .env is authoritative and scripts/sql-cell.sh exports it)"
        ))
    }

    /// Max cutoff recoveries per trial: cutoff → resume → cutoff again →
    /// accept the 0% as genuine model failure. Never loop on a model that
    /// won't act.
    const MAX_CUTOFF_RECOVERIES: u32 = 2;

    /// Decide cutoff recovery. Call ONLY on a clean exit-0 with limits
    /// unhit (the match arm guarantees both): zero tool calls this attempt
    /// plus an empty workspace means the turn died before acting (measured:
    /// 30k-token thought, `finish: length`, idle `succeeded`). A trial that
    /// acted (tools>0) or produced files never triggers, however it exited.
    /// Pure for unit tests; the loop feeds it live signals.
    fn should_recover_cutoff(
        exit_success: bool,
        limited: bool,
        tool_uses: u32,
        recoveries_used: u32,
        workspace_empty: bool,
    ) -> bool {
        exit_success
            && !limited
            && tool_uses == 0
            && workspace_empty
            && recoveries_used < Self::MAX_CUTOFF_RECOVERIES
    }

    /// Workspace holds candidate content: entrypoint files or anything else
    /// the agent wrote. AGENTS.md is ours (written pre-launch), never
    /// counts. Bounded walk so a pathological tree can't stall the check.
    pub(crate) fn workspace_has_content(dir: &std::path::Path) -> bool {
        if dir.join("start.sh").is_file() {
            return true;
        }
        let mut stack = vec![dir.to_path_buf()];
        let mut seen = 0usize;
        while let Some(d) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in entries.flatten() {
                seen += 1;
                // Pathological: treat as content, never stall.
                if seen > 5000 {
                    return true;
                }
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if e.file_name().to_str() == Some("AGENTS.md") {
                    continue;
                }
                return true;
            }
        }
        false
    }

    /// Recovery nudge: short, tool-first. The model saw the full brief on
    /// turn 1 (then got cut off), so restate only the action contract.
    fn cutoff_nudge(task: crate::config::TaskType, port: u16) -> String {
        if task == crate::config::TaskType::Os {
            return crate::os::CUTOFF_NUDGE.to_string();
        }
        format!(
            "Your previous response was cut off before creating any files (no tool calls reached /workspace). Do NOT write a long plan. Immediately call the `write` and `bash` tools: create the implementation with entrypoint `./start.sh` (it must exec the binary under `target/release/`) listening on port {port}, then test it. Brief thinking, then tools."
        )
    }

    /// R79 F1: the per-run config and data dirs, inside the run dir (the
    /// workspace's parent), never the host's home. The host's
    /// `~/.config/opencode` and `~/.local/share/opencode` hold the
    /// implementer's sessions and global config; a candidate must never
    /// see them.
    fn run_opencode_dirs(workdir: &std::path::Path) -> (PathBuf, PathBuf) {
        let run_dir = workdir.parent().unwrap_or(workdir);
        (
            run_dir.join("opencode-config"),
            run_dir.join("opencode-data"),
        )
    }

    fn prepare_run_dirs(workdir: &std::path::Path) -> (PathBuf, PathBuf) {
        let (config, data) = Self::run_opencode_dirs(workdir);
        let _ = std::fs::create_dir_all(&config);
        let _ = std::fs::create_dir_all(&data);
        (config, data)
    }

    /// R79-11: the key reaches the container only as this env argument;
    /// no mount or config file carries it.
    pub(crate) fn key_env_args(key: &str) -> Vec<String> {
        vec!["-e".to_string(), format!("OPENROUTER_API_KEY={key}")]
    }

    /// The two `-v` args: the per-run dirs at the container's opencode
    /// paths. No path under the host's home appears here.
    fn opencode_mount_args(workdir: &std::path::Path) -> Vec<String> {
        let (config, data) = Self::run_opencode_dirs(workdir);
        vec![
            "-v".to_string(),
            format!("{}:/home/ubuntu/.config/opencode", config.display()),
            "-v".to_string(),
            format!("{}:/home/ubuntu/.local/share/opencode", data.display()),
        ]
    }

    /// R105 G5: the caller and the test both build the worker-templated
    /// inputs here, so the port is templated exactly once.
    fn agents_md_inputs(
        task: Option<crate::config::TaskType>,
        prompt: &str,
        worker: u8,
    ) -> (u16, String, String) {
        let (base_port, base_cmd, raw_guidance) =
            crate::sandbox::agent::task_guidance(task, prompt);
        let target_port = crate::web::server::worker_port(base_port, worker);
        let test_cmd = crate::config::template_ports_for_worker(base_cmd, base_port, worker);
        let guidance = crate::config::template_ports_for_worker(raw_guidance, base_port, worker);
        (target_port, test_cmd, guidance)
    }

    /// R142 C3: sdb-sql's templates speak of sockets and a port.
    fn prompt_template(task: crate::config::TaskType) -> &'static str {
        match task {
            crate::config::TaskType::Sql => include_str!("../prompts/opencode_effective.md"),
            crate::config::TaskType::Os => crate::os::EFFECTIVE_PROMPT,
        }
    }

    fn write_agents_md(
        task: crate::config::TaskType,
        workdir: &std::path::Path,
        snippet: &str,
        port: u16,
        test: &str,
        effort: &str,
    ) {
        let template = match task {
            crate::config::TaskType::Sql => include_str!("../prompts/opencode_agents.md"),
            crate::config::TaskType::Os => crate::os::AGENTS_MD,
        };
        let content = template
            .replace("{{GUIDANCE}}", snippet)
            .replace("{{PORT}}", &port.to_string())
            .replace("{{TEST}}", test)
            .replace("{{EFFORT}}", effort);
        let _ = crate::workspace::write_owned(workdir, "AGENTS.md", &content, None);
    }
}

/// R79 F1: the per-run opencode dirs, removed when the run ends (every
/// return path, including errors and a cancelled trial).
struct RunDirs {
    config: PathBuf,
    data: PathBuf,
}

impl RunDirs {
    fn new(workdir: &std::path::Path) -> Self {
        let (config, data) = OpenCodeRunner::prepare_run_dirs(workdir);
        Self { config, data }
    }
}

impl Drop for RunDirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.config);
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

/// R85 F1/R85-1: the run's billing proxy lives in the egress sidecar on
/// the run's own network (alias `egress-proxy`), never on the host. The
/// sidecar forwards the agent's `/api/v1` requests to OpenRouter over
/// TLS and writes `{id, model, cost, status}` to the run dir's
/// `billed.jsonl`; nothing on the host listens, and the agent keeps no
/// route to the host (the run network is `--internal` when the egress
/// filter is on). The round 84 paid probe's `SDB_OPENCODE_BASE_URL` hook
/// bypasses the sidecar (it brings its own proxy); a cell never sets it.
struct BillingProxy {
    name: String,
    log: PathBuf,
    /// R88 F2: the log's length when this session started. The file is
    /// kept across sessions (a phase's `billed.jsonl` is every record it
    /// wrote), so this session's bill is the lines after this offset.
    start_offset: u64,
    url: String,
    /// R90-1: markers an earlier session left open (its sidecar is gone).
    /// They were moved aside at this session's start, so they never make
    /// this session wait; the names are kept for the log.
    stale: Vec<String>,
    /// R161 E3: tells the sidecar that this program is alive.
    _alive: Option<Alive>,
}

/// R161 E3: an agent's container outlives a harness that is killed, and would
/// spend on with nobody counting (2026-12-30). So the harness touches a file
/// beside the bill every few seconds, and a second process in the sidecar ends
/// the sidecar when the file has grown old. It is the agent's only way to the
/// provider; no call gets through after that.
struct Alive {
    stop: Arc<AtomicBool>,
}

impl Alive {
    const EVERY_SECS: u64 = if cfg!(test) { 1 } else { 5 };
    /// Looks at the file every so many seconds; so many looks in a row must
    /// find it older than `OLD_SECS`. A pause of the whole machine ends for
    /// both sides at once, and the harness touches the file before the next look.
    const LOOKS: u32 = 3;
    const OLD_SECS: u64 = if cfg!(test) { 3 } else { 15 };

    fn start(sidecar: &str, log: &std::path::Path) -> Self {
        let file = PathBuf::from(format!("{}.alive", log.display()));
        let stop = Arc::new(AtomicBool::new(false));
        let touch = |file: &std::path::Path| {
            let _ = std::fs::write(file, chrono::Utc::now().to_rfc3339());
        };
        touch(&file);
        let ended = stop.clone();
        std::thread::spawn(move || {
            let mut last = Instant::now();
            while !ended.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(200));
                if last.elapsed() >= Duration::from_secs(Self::EVERY_SECS) {
                    touch(&file);
                    last = Instant::now();
                }
            }
        });
        // SIGINT: the only signal that Python, as the container's first
        // process, answers.
        let watch = format!(
            "n=0; while sleep {}; do t=$(stat -c %Y /billed/billed.jsonl.alive 2>/dev/null || echo 0); \
             if [ $(($(date +%s) - t)) -gt {} ]; then n=$((n + 1)); else n=0; fi; \
             if [ $n -ge {} ]; then echo 'the harness is gone: no more calls' > /proc/1/fd/2; kill -INT 1; fi; done",
            Self::EVERY_SECS,
            Self::OLD_SECS,
            Self::LOOKS
        );
        let ok = Command::new("docker")
            .args(["exec", "-d", sidecar, "sh", "-c", &watch])
            .output()
            .is_ok_and(|o| o.status.success());
        if !ok {
            eprintln!("[BILLING] {sidecar}: no watch over this program; an agent could outlive it");
        }
        Self { stop }
    }
}

impl Drop for Alive {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

#[derive(Debug, Default, Clone)]
struct BilledSummary {
    cost: f64,
    calls: u64,
    missing: Vec<String>,
}

impl BillingProxy {
    /// R90-1: where markers left open by a session that ended are kept as
    /// evidence (they are moved out of the live directory so they cannot
    /// make the next session wait for a call whose sidecar is gone).
    fn lost_dir(log: &std::path::Path) -> PathBuf {
        PathBuf::from(format!("{}.lost", log.display()))
    }

    /// R90-1: move `names` out of `log.open` into `log.lost`; the names
    /// are returned whether or not the rename found the file.
    fn stash(log: &std::path::Path, names: &[String]) -> Vec<String> {
        let open = PathBuf::from(format!("{}.open", log.display()));
        let lost = Self::lost_dir(log);
        if !names.is_empty() {
            let _ = std::fs::create_dir_all(&lost);
        }
        for name in names {
            let from = open.join(name);
            let to = lost.join(name);
            if from.exists() && std::fs::rename(&from, &to).is_err() {
                // A name collision from an older session: suffix it.
                let alt = lost.join(format!("{name}.{}", std::process::id()));
                let _ = std::fs::rename(&from, &alt);
            }
        }
        names.to_vec()
    }

    /// R90-1: every marker in the live directory belongs to an earlier
    /// session (this one has not started a call yet); move them aside.
    fn stash_stale(log: &std::path::Path) -> Vec<String> {
        let open = PathBuf::from(format!("{}.open", log.display()));
        let names: Vec<String> = std::fs::read_dir(&open)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .collect()
            })
            .unwrap_or_default();
        Self::stash(log, &names)
    }

    fn start(network: Option<&str>, run_dir: &std::path::Path, upstream: &str) -> Result<Self> {
        let log = run_dir.join("billed.jsonl");
        // R88 F2: never delete the log at a session start. A phase's
        // `billed.jsonl` holds every record it wrote; a session's bill is
        // read from this offset, so earlier sessions are not double-counted.
        let start_offset = std::fs::metadata(&log).map(|m| m.len()).unwrap_or(0);
        // R90-1: an earlier session's open marker is not this session's
        // call; move it aside once, so only this session's calls wait.
        let stale = Self::stash_stale(&log);
        if std::env::var("SDB_OPENCODE_BASE_URL")
            .ok()
            .filter(|s| !s.is_empty())
            .is_some()
        {
            // R84 F2's paid probe brings its own proxy and points the
            // config at it; a cell never sets this.
            return Ok(Self {
                name: String::new(),
                log,
                start_offset,
                url: String::new(),
                stale,
                _alive: None,
            });
        }
        let Some(net) = network else {
            if crate::sandbox::docker::egress_filter_enabled() {
                return Err(anyhow!(
                    "refusing to run the agent unfiltered: billing proxy needs the run network"
                ));
            }
            // A standalone run (the fake-docker tests) has no run network;
            // a cell always does.
            return Ok(Self {
                name: String::new(),
                log,
                start_offset,
                url: String::new(),
                stale,
                _alive: None,
            });
        };
        let Some(id) = net.strip_prefix("subdollar-net-") else {
            // A caller-supplied test network (the fake-docker driver).
            return Ok(Self {
                name: String::new(),
                log,
                start_offset,
                url: String::new(),
                stale,
                _alive: None,
            });
        };
        let mgr = crate::sandbox::docker::SandboxManager::with_id(id);
        let url = mgr.start_billing_proxy(run_dir, upstream).ok_or_else(|| {
            if crate::sandbox::docker::egress_filter_enabled() {
                anyhow!(
                    "refusing to run the agent unfiltered: billing proxy sidecar did not start on {net}"
                )
            } else {
                anyhow!("billing proxy sidecar did not start on {net}; see its container log")
            }
        })?;
        let name = mgr.egress_proxy_name();
        let alive = Alive::start(&name, &log);
        Ok(Self {
            name,
            log,
            start_offset,
            url,
            stale,
            _alive: Some(alive),
        })
    }

    fn base_url(&self) -> String {
        if self.url.is_empty() {
            String::new()
        } else {
            format!("{}/api/v1", self.url)
        }
    }

    /// Read this session's part of the log (from `start_offset`); a call
    /// with no `usage.cost` is counted and named, never silently priced.
    fn read(&self) -> BilledSummary {
        use std::io::{Read, Seek, SeekFrom};
        let mut s = BilledSummary::default();
        let Ok(mut f) = std::fs::File::open(&self.log) else {
            return s;
        };
        if f.seek(SeekFrom::Start(self.start_offset)).is_err() {
            return s;
        }
        let mut text = String::new();
        if f.read_to_string(&mut text).is_err() {
            return s;
        }
        for line in text.lines() {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            s.calls += 1;
            match v.get("cost").and_then(|c| c.as_f64()) {
                Some(c) => s.cost += c,
                None => s.missing.push(
                    v.get("id")
                        .and_then(|i| i.as_str())
                        .unwrap_or("(no id)")
                        .to_string(),
                ),
            }
        }
        s
    }

    /// R90 M4: the directory of in-flight request markers the sidecar
    /// keeps beside the log.
    fn open_dir(&self) -> PathBuf {
        PathBuf::from(format!("{}.open", self.log.display()))
    }

    /// R90 M4: wait (bounded) until the sidecar has no request open, so a
    /// call the session's end interrupted has time to write its record.
    /// Returns the markers still open at the deadline (named, never lost
    /// without a word).
    fn wait_idle(&self, max: Duration) -> Vec<String> {
        let dir = self.open_dir();
        let deadline = Instant::now() + max;
        loop {
            let names: Vec<String> = std::fs::read_dir(&dir)
                .map(|rd| {
                    rd.flatten()
                        .map(|e| e.file_name().to_string_lossy().to_string())
                        .collect()
                })
                .unwrap_or_default();
            if names.is_empty() {
                return names;
            }
            if Instant::now() >= deadline {
                // R90-1: give up on these calls, but do not let their
                // markers make every later session wait too; keep them as
                // evidence.
                return Self::stash(&self.log, &names);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// True when the sidecar is gone (a mid-run death is a harness fault,
    /// never a graded result). R90 M4: a transient `docker inspect`
    /// failure is not a death: retry, and require a successful
    /// `State.Running == false` to say the sidecar died.
    fn exited(&self) -> bool {
        if self.name.is_empty() {
            return false;
        }
        for attempt in 0..3u64 {
            let out = Command::new("docker")
                .args(["inspect", "-f", "{{.State.Running}}", &self.name])
                .output();
            match out {
                Ok(o) if o.status.success() => {
                    let dead = String::from_utf8_lossy(&o.stdout).trim() == "false";
                    if dead {
                        self.save_exit_log();
                    }
                    return dead;
                }
                // A removed sidecar is gone; a transient daemon failure is
                // not. `docker inspect` says "No such object" for the
                // former and something else (or nothing) for the latter.
                Ok(o) => {
                    let err = String::from_utf8_lossy(&o.stderr).to_lowercase();
                    if err.contains("no such object") || err.contains("not found") {
                        return true;
                    }
                }
                Err(_) => {}
            }
            std::thread::sleep(Duration::from_millis(100 * (attempt + 1)));
        }
        // Unknown, not dead: the missing bill records (named by the
        // caller) are the evidence to act on.
        false
    }

    /// R141 M1: why the sidecar died, kept in the run folder as
    /// `billing-proxy-exit.log`: its exit state (a memory kill leaves no
    /// line of its own) and its last log lines. The proxy never logs a
    /// header, a body or an exception's text.
    fn save_exit_log(&self) {
        use std::io::Write;
        let run = |args: &[&str]| -> String {
            Command::new("docker")
                .args(args)
                .arg(&self.name)
                .output()
                .map(|o| {
                    format!(
                        "{}{}",
                        String::from_utf8_lossy(&o.stdout),
                        String::from_utf8_lossy(&o.stderr)
                    )
                })
                .unwrap_or_default()
        };
        let state = run(&[
            "inspect",
            "-f",
            "exit code {{.State.ExitCode}}, out of memory {{.State.OOMKilled}}, \
             started {{.State.StartedAt}}, ended {{.State.FinishedAt}}",
        ]);
        let tail = run(&["logs", "--tail", "50"]);
        let path = self.log.with_file_name("billing-proxy-exit.log");
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(f, "{}: {}\n{}", self.name, state.trim(), tail.trim_end());
        }
    }
}

impl Drop for BillingProxy {
    fn drop(&mut self) {
        if !self.name.is_empty() {
            let _ = Command::new("docker")
                .args(["rm", "-f", &self.name])
                .output();
        }
    }
}

impl crate::sandbox::AgentRunner for OpenCodeRunner {
    fn run_agent_with_logger<F>(spec: AgentRunSpec<'_>, mut log_fn: F) -> Result<OmpSessionStats>
    where
        F: FnMut(String) + Send + 'static,
    {
        let AgentRunSpec {
            model,
            prompt,
            workdir,
            api_key,
            limits,
            effort,
            network,
            task,
            run_id,
            cancel_flag,
            worker,
        } = spec;
        let task = task.unwrap_or(crate::config::TaskType::Sql);
        let image = task.sandbox_image();
        let effort_level = effort.unwrap_or("high").trim().to_string();
        // Machine-level effort: `#variant` is active unless resolution fails
        // (variant_failed, set by the reader on provider.no-route), in which
        // case the loop disables it once and retries prose-only. Declared
        // here because make_cmd (below) already needs the disabled flag.
        let variant_id = Self::variant_for_effort(&effort_level);
        let variant_failed = Arc::new(AtomicBool::new(false));
        let variant_disabled = Arc::new(AtomicBool::new(variant_id.is_none()));
        // Cutoff recoveries used (cap Self::MAX_CUTOFF_RECOVERIES). Doubles
        // as the prompt selector: recovery attempts get the tool-first
        // nudge instead of the full brief.
        let cutoff_recoveries = Arc::new(std::sync::atomic::AtomicU32::new(0));
        // Fail fast on non-OpenRouter ids: no container, no spend, no session.
        let effective_model = Self::resolve_model_id(model)?;

        let start_time = SystemTime::now();
        let container_id = run_id.unwrap_or("run").replace(
            |c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_',
            "",
        );
        let container_name = format!("subdollar-opencode-agent-{}", container_id);
        // opencode session IDs must start with "ses" (it validates the
        // `--session` value); prefix the sanitized run id so each trial
        // gets an explicit, traceable session. `--session` creates it when
        // absent, continues it when present.
        let session_id = format!("ses_{}", container_id);
        let _ = Command::new("docker")
            .args(["rm", "-f", &container_name])
            .output();

        let canonical_workdir = if workdir.is_absolute() {
            workdir.to_path_buf()
        } else {
            workdir.canonicalize().unwrap_or_else(|_| {
                std::env::current_dir()
                    .map(|c| c.join(workdir))
                    .unwrap_or_else(|_| crate::config::get_repo_root().join(workdir))
            })
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(
                &canonical_workdir,
                std::fs::Permissions::from_mode(0o755),
            );
        }
        // R79 F1: fresh per-run config/data dirs; the guard removes them
        // when the run ends, so no session or key survives in the run dir.
        // R84 F1: the data dir's db is read after each attempt, before the
        // guard removes it.
        let run_dirs = RunDirs::new(&canonical_workdir);
        // R85 F1: one logging proxy per run. The container reaches it on
        // the host (host.docker.internal on a run network; 127.0.0.1
        // when the caller asks for host networking, as the tests do).
        let run_dir = run_dirs
            .data
            .parent()
            .unwrap_or(&canonical_workdir)
            .to_path_buf();
        let upstream = std::env::var("SDB_OPENCODE_UPSTREAM")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "https://openrouter.ai".to_string());
        let billing = BillingProxy::start(network, &run_dir, &upstream)?;
        let proxy_base = billing.base_url();

        // Same task text + entrypoint contract as OMP (shared helper).
        // R105 G5: the ports are templated once, here.
        let (target_port, test_cmd, guidance_snippet) =
            Self::agents_md_inputs(spec.task, prompt, worker);
        let effort_note = format!("reasoning effort requested: {}", effort_level);
        let effective_prompt = Self::prompt_template(task)
            .replace("{{PROMPT}}", prompt)
            .replace("{{GUIDANCE}}", &guidance_snippet)
            .replace("{{PORT}}", &target_port.to_string())
            .replace("{{TEST}}", &test_cmd)
            .replace("{{EFFORT_NOTE}}", &effort_note);
        Self::write_agents_md(
            task,
            &canonical_workdir,
            &guidance_snippet,
            target_port,
            &test_cmd,
            &effort_level,
        );
        // Recovery prompt: attempts after a cutoff get the tool-first nudge
        // (the model already saw the full brief on turn 1). Selected in
        // make_cmd by cutoff_recoveries.
        let recovery_nudge = Self::cutoff_nudge(task, target_port);

        // Model id validated above (OpenRouter-only); passed through
        // untouched so provider/model/variant strings keep working.

        // Rebuilt per attempt: `Command` is consumed by spawn, and a
        // resume re-launches the same session (same `--session` id makes
        // opencode continue where the rate-limited attempt died).
        // Egress posture identical to OMP: proxy env when filtered,
        // fail closed when the sidecar cannot start. Resolved once here so
        // resume attempts reuse the same sidecar instead of starting one
        // per attempt.
        let no_proxy = "ref-redis,ref-http,egress-proxy,localhost,127.0.0.1";
        // R85-1: the billing sidecar is also the egress allowlist proxy;
        // when the filter is on, the agent's proxy env points at it.
        let egress_on = crate::sandbox::docker::egress_filter_enabled();
        let proxy_url: Option<String> =
            (egress_on && !billing.url.is_empty()).then(|| billing.url.clone());

        let make_cmd = || {
            let mut cmd = Command::new("docker");
            cmd.arg("run")
                .arg("--rm")
                .arg("--label")
                .arg(format!("sdb.run={}", container_id))
                .arg("--label")
                .arg("sdb.role=opencode-agent")
                .arg("--name")
                .arg(&container_name)
                .arg("--memory=3g")
                .arg("--cpus=3.0")
                .args(crate::grading::cpuset_args(
                    &crate::grading::session_cpuset(),
                ))
                .arg("--pids-limit=512")
                .arg("--cap-drop=ALL")
                .arg("--security-opt=no-new-privileges")
                .arg("-v")
                .arg(format!("{}:/workspace", canonical_workdir.display()))
                .arg("-w")
                .arg("/workspace")
                .arg("-e")
                .arg("HOME=/home/ubuntu");
            // R79 F1: per-run config/data dirs inside the run dir; the
            // host's opencode dirs (sessions, plugins) are never mounted.
            // The key reaches the session through the environment only.
            cmd.args(Self::opencode_mount_args(&canonical_workdir));

            if let Some(net) = network {
                cmd.arg("--network").arg(net);
            } else {
                cmd.arg("--network=bridge");
            }
            if let Some(url) = proxy_url.clone() {
                for var in ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"] {
                    cmd.arg("-e").arg(format!("{var}={url}"));
                }
            }
            for var in ["NO_PROXY", "no_proxy"] {
                cmd.arg("-e").arg(format!("{var}={no_proxy}"));
            }
            let effective_key = api_key
                .map(|s| s.to_string())
                .or_else(|| std::env::var("OPENROUTER_API_KEY").ok());
            if let Some(ref key) = effective_key {
                cmd.args(Self::key_env_args(key));
            }
            // Per-trial config: the career model (and the same small
            // model), plus the `#variant` definitions. Passed for every
            // effort, not only a machine variant, so a prose-only run
            // still sends its title/summary calls to the career model.
            // Env-passed: no config files in the candidate workspace.
            let bare = effective_model
                .strip_prefix("openrouter/")
                .unwrap_or(&effective_model);
            cmd.arg("-e").arg(format!(
                "OPENCODE_CONFIG_CONTENT={}",
                Self::variant_config_json_with_base(bare, Some(&proxy_base))
            ));
            if let Some(max_turns) = limits.max_turns {
                cmd.arg("-e")
                    .arg(format!("SDB_BENCH_MAX_TURNS={}", max_turns));
            }

            let model_arg = if variant_disabled.load(Ordering::SeqCst) {
                effective_model.clone()
            } else {
                match &variant_id {
                    Some(v) => format!("{effective_model}#{v}"),
                    None => effective_model.clone(),
                }
            };
            let prompt_arg: &str = if cutoff_recoveries.load(Ordering::SeqCst) > 0 {
                // Recovery attempt: same session, tool-first nudge.
                &recovery_nudge
            } else {
                &effective_prompt
            };
            let mut oc_args: Vec<String> = vec![
                image.to_string(),
                "opencode".to_string(),
                "run".to_string(),
                "--standalone".to_string(),
                "--format".to_string(),
                "json".to_string(),
                "--session".to_string(),
                session_id.clone(),
                "--title".to_string(),
                format!("sdb-{container_id}"),
                "-m".to_string(),
                model_arg,
                "--auto".to_string(),
            ];
            // Round-13 R1: the prompt is positional; `--` keeps a prompt
            // that starts with `-` from being parsed as an option.
            crate::sandbox::push_prompt_args(&mut oc_args, prompt_arg);
            for a in oc_args {
                cmd.arg(a);
            }
            cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
            cmd
        };

        // Resume loop: a provider rate-limit kills one `opencode run`
        // process but not the trial. Relaunching with the same `--session`
        // continues it; stats/turns/spend accumulate across attempts under
        // the global limits. Billing/auth trips and hard limits never resume.
        let (tx, rx) = mpsc::channel();
        let running = Arc::new(AtomicBool::new(true));
        let timeout = limits
            .timeout_seconds
            .map(Duration::from_secs)
            .unwrap_or(Duration::from_secs(1800));
        let deadline = start_time + timeout;
        if !billing.stale.is_empty() {
            let _ = tx.send(format!(
                "[BILLED] moved {} stale marker(s) from an earlier session aside",
                billing.stale.len()
            ));
        }
        let _ = tx.send(format!(
            "[TELEMETRY] turn=0 max_turns={} spent=0.000000 tokens=0",
            limits.max_turns.unwrap_or(0)
        ));
        let _ = tx.send(format!(
            "[LIVE] Agent initialized (opencode {}). Max turns: {}, Budget: ${:.2}",
            OPENCODE_VERSION,
            limits.max_turns.unwrap_or(0),
            limits.max_budget_usd.unwrap_or(0.0)
        ));
        let _ = tx.send(format!(
            "[OPENCODE-PROMPT] model={} effort={} ({}) cwd=/workspace session={}",
            effective_model,
            effort_level,
            variant_id
                .as_ref()
                .map(|v| format!("machine variant #{v}"))
                .unwrap_or_else(|| "prose-only".to_string()),
            container_id
        ));

        // Stats accumulate across resume attempts under the global limits.
        let stats = Arc::new(std::sync::Mutex::new(OmpSessionStats::default()));
        let turns = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let spent = Arc::new(std::sync::Mutex::new(0.0f64));
        let limit_hit = Arc::new(AtomicBool::new(false));
        let limit_msg = Arc::new(std::sync::Mutex::new(None::<String>));
        let billing_tripped = Arc::new(AtomicBool::new(false));

        // Logger pump + timeout/cancel supervision (mirrors OMP structure).
        // One pump for all attempts; per-attempt readers hold tx clones.
        // The main `tx` stays alive for per-attempt clones and is dropped
        // at the very end: dropping it earlier deadlocks the final join
        // (rx never closes while a sender lives).
        let retry_tx = tx.clone();
        // R93 G4: the pump keeps draining after READY or a limit; the
        // reconcile and the bill are sent after the session ends, and the
        // old `running`/deadline break dropped those [COST]/[BILLED] lines.
        let pump_handle = std::thread::spawn(move || {
            for line in rx {
                log_fn(line);
            }
        });

        // Resume loop: a provider rate-limit kills one `opencode run`
        // process but not the trial. Relaunching with the same `--session`
        // continues it; stats/turns/spend accumulate across attempts under
        // the global limits. Billing/auth trips and hard limits never resume.
        const MAX_RESUMES: u32 = 5;
        const MAX_TRANSPORT_RESUMES: u32 = 2;
        // R100-14: a dead connection gets a moment before each resume.
        const TRANSPORT_PAUSE_SECS: u64 = if cfg!(test) { 0 } else { 30 };
        let mut attempt: u32 = 0;
        let mut transport_attempt: u32 = 0;
        // R160 M1: the live spend of all sessions, helper agents included.
        const LIVE_SPEND_EVERY: Duration =
            Duration::from_millis(if cfg!(test) { 200 } else { 5000 });
        let session_db = run_dirs.data.join("opencode.db");
        let mut all_sessions = 0.0f64;
        let mut last_look = Instant::now();
        let outcome: Result<OmpSessionStats> = loop {
            let rate_limited = Arc::new(AtomicBool::new(false));
            let transport_failed = Arc::new(AtomicBool::new(false));
            let transport_o = transport_failed.clone();
            let transport_egress = Arc::new(AtomicBool::new(false));
            let transport_egress_o = transport_egress.clone();
            let mut ready_fired = false;
            let attempt_tail = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
            // Tool calls THIS attempt (fresh per iteration: no reset races
            // with the previous reader). Feeds the cutoff-recovery trigger.
            let attempt_tools = Arc::new(std::sync::atomic::AtomicU32::new(0));
            let mut child = match make_cmd().spawn() {
                Ok(child) => child,
                Err(e) => {
                    // R93 G4: a failed resume spawn must keep the earlier
                    // attempts' stats (the error carries them to the
                    // caller's OmpExecutionError handling).
                    let st = stats.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    break Err(anyhow!(OmpExecutionError {
                        message: format!("Failed to spawn opencode in docker: {e}"),
                        started: st.steps_taken > 0 || st.total_tokens > 0,
                        partial_stats: st,
                    }));
                }
            };

            // Reader: NDJSON `--format json` stream -> bench log protocol.
            // step_start = turn, tool_use = [ACTION], text = [RESPONSE],
            // step_finish = token/cost accumulation + [TELEMETRY].
            // A `type:"error"` event with a rate-limit shape sets the
            // resume flag (handled in the `_` arm below).
            let reader_handle = if let Some(stdout) = child.stdout.take() {
                let cost_model = effective_model.clone();
                let tx_o = tx.clone();
                let stats_o = stats.clone();
                let turns_o = turns.clone();
                let tools_o = attempt_tools.clone();
                let variant_failed_o = variant_failed.clone();
                let spent_o = spent.clone();
                let limit_hit_o = limit_hit.clone();
                let limit_msg_o = limit_msg.clone();
                let billing_o = billing_tripped.clone();
                let rate_o = rate_limited.clone();
                let running_o = running.clone();
                let max_turns = limits.max_turns.unwrap_or(0);
                let max_budget = limits.max_budget_usd.unwrap_or(f64::MAX);
                let cname = container_name.clone();
                Some(std::thread::spawn(move || {
                    let reader = BufReader::new(stdout);
                    for line in reader.lines().map_while(Result::ok) {
                        if !running_o.load(Ordering::SeqCst) {
                            break;
                        }
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let v: serde_json::Value = match serde_json::from_str(trimmed) {
                            Ok(v) => v,
                            Err(_) => {
                                let _ = tx_o.send(format!("[LOG] {}", Self::cap_line(trimmed)));
                                continue;
                            }
                        };
                        let etype = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
                        let turn = if etype == "step_start" {
                            turns_o.fetch_add(1, Ordering::SeqCst) + 1
                        } else {
                            turns_o.load(Ordering::SeqCst)
                        };
                        if etype == "tool_use" {
                            tools_o.fetch_add(1, Ordering::SeqCst);
                        }
                        let (spent, tokens) = {
                            let st = stats_o.lock().unwrap();
                            (
                                *spent_o.lock().unwrap(),
                                st.prompt_tokens + st.completion_tokens + st.cached_tokens,
                            )
                        };
                        let (lines, effects) = Self::opencode_event_lines(
                            &v,
                            trimmed,
                            turn,
                            max_turns,
                            spent,
                            tokens,
                            &cost_model,
                            max_budget,
                        );
                        if let Some(u) = effects.usage {
                            Self::apply_usage(&mut stats_o.lock().unwrap(), &u);
                            *spent_o.lock().unwrap() += u.cost;
                        }
                        if effects.variant_failed {
                            variant_failed_o.store(true, Ordering::SeqCst);
                        }
                        if effects.rate_limited {
                            rate_o.store(true, Ordering::SeqCst);
                        }
                        if effects.transport_failed {
                            transport_o.store(true, Ordering::SeqCst);
                        }
                        if effects.transport_egress {
                            transport_egress_o.store(true, Ordering::SeqCst);
                        }
                        // R100-5: only a session that *ended* on the error
                        // counts; a later response/tool proves progress.
                        if lines.iter().any(|l| {
                            l.starts_with("[RESPONSE]")
                                || l.starts_with("[ACTION]")
                                || l.starts_with("[TELEMETRY]")
                        }) {
                            transport_o.store(false, Ordering::SeqCst);
                            transport_egress_o.store(false, Ordering::SeqCst);
                        }
                        if effects.billing.is_some() {
                            billing_o.store(true, Ordering::SeqCst);
                        }
                        for line in lines {
                            let _ = tx_o.send(line);
                        }
                        if let Some(msg) = effects.limit {
                            // Round-14 N4: the turn past the cap never ran;
                            // it is not counted. A budget trip keeps the
                            // step's usage (the old add_step order).
                            if etype == "step_start" {
                                turns_o.fetch_sub(1, Ordering::SeqCst);
                            }
                            *limit_msg_o.lock().unwrap() = Some(msg);
                            limit_hit_o.store(true, Ordering::SeqCst);
                            running_o.store(false, Ordering::SeqCst);
                            let _ = Command::new("docker").args(["rm", "-f", &cname]).output();
                            break;
                        }
                    }
                }))
            } else {
                None
            };
            // Drain stderr for billing phrases (provider errors surface
            // there). The tail joins the failure message when the agent
            // exits non-zero, so a dead trial names its cause (auth, 429, …)
            // instead of a generic message.
            let stderr_handle = if let Some(stderr) = child.stderr.take() {
                let tx_e = tx.clone();
                let billing_e = billing_tripped.clone();
                let rate_e = rate_limited.clone();
                let tail_e = attempt_tail.clone();
                Some(std::thread::spawn(move || {
                    let reader = BufReader::new(stderr);
                    for line in reader.lines().map_while(Result::ok) {
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        // R79 F2: the health counter reads the opencode
                        // stderr too (a retried 429 is counted, not a fault).
                        let _ = tx_e.send(format!("[STDERR] {}", trimmed));
                        {
                            let mut tail = tail_e.lock().unwrap();
                            tail.push(trimmed.to_string());
                            if tail.len() > 20 {
                                tail.remove(0);
                            }
                        }
                        // R77 F1: a retried 429 is transient; only a
                        // fault trips the billing stop.
                        if let Some(crate::sandbox::agent::BillingSignal::Fault(reason)) =
                            crate::sandbox::agent::classify_billing_error(trimmed)
                        {
                            let _ = tx_e.send(format!("[BILLING] {}", reason));
                            billing_e.store(true, Ordering::SeqCst);
                        }
                        if Self::is_rate_limit_event(&serde_json::Value::Null, trimmed) {
                            rate_e.store(true, Ordering::SeqCst);
                        }
                    }
                }))
            } else {
                None
            };

            // Wait with timeout; kill the container on breach.
            let waited = loop {
                match child.try_wait() {
                    Ok(Some(status)) => break Some(status),
                    Ok(None) => {
                        let timed_out = SystemTime::now() > deadline;
                        let cancelled = cancel_flag
                            .as_ref()
                            .map(|f| f.load(Ordering::SeqCst))
                            .unwrap_or(false);
                        if crate::sandbox::agent::take_ready_signal(&canonical_workdir) {
                            let _ = tx.send("[LIVE] Model signaled completion via /workspace/READY! Triggering verification...".to_string());
                            running.store(false, Ordering::SeqCst);
                            ready_fired = true;
                            let _ = Command::new("docker")
                                .args(["rm", "-f", &container_name])
                                .output();
                            break None;
                        }
                        if timed_out || cancelled || !running.load(Ordering::SeqCst) {
                            let _ = Command::new("docker")
                                .args(["rm", "-f", &container_name])
                                .output();
                            break None;
                        }
                        if last_look.elapsed() >= LIVE_SPEND_EVERY {
                            last_look = Instant::now();
                            let seen = Self::db_cost(&session_db, &effective_model);
                            all_sessions = all_sessions.max(seen.unwrap_or(0.0));
                            let max_budget = limits.max_budget_usd.unwrap_or(f64::MAX);
                            if all_sessions > max_budget {
                                let msg = format!(
                                    "budget ${max_budget:.2} exceeded: ${all_sessions:.4} with helper agents"
                                );
                                let _ = tx.send(format!("[COST] {msg}"));
                                *limit_msg.lock().unwrap() = Some(msg);
                                limit_hit.store(true, Ordering::SeqCst);
                                running.store(false, Ordering::SeqCst);
                                let _ = Command::new("docker")
                                    .args(["rm", "-f", &container_name])
                                    .output();
                                break None;
                            }
                        }
                        // Campaign cap headroom: the compute floor grows
                        // between calls, so check it in the wait loop rather
                        // than only on a step event (round-17 P0).
                        if let Some(max_eff) = limits.max_effective_usd {
                            let st = Self::snapshot_stats(
                                &stats,
                                &turns,
                                Some(Self::resolve_effort_effective(
                                    &variant_id,
                                    variant_disabled.load(Ordering::SeqCst),
                                )),
                            );
                            let elapsed = SystemTime::now()
                                .duration_since(start_time)
                                .map(|d| d.as_secs_f64())
                                .unwrap_or(0.0);
                            let total = st.prompt_tokens + st.completion_tokens + st.cached_tokens;
                            if let Some(msg) = crate::sandbox::agent::cap_headroom_reason(
                                max_eff,
                                spent.lock().unwrap().max(all_sessions),
                                elapsed,
                                total,
                                st.cached_tokens,
                            ) {
                                let _ = tx.send(msg.clone());
                                *limit_msg.lock().unwrap() = Some(msg);
                                limit_hit.store(true, Ordering::SeqCst);
                                running.store(false, Ordering::SeqCst);
                                let _ = Command::new("docker")
                                    .args(["rm", "-f", &container_name])
                                    .output();
                                break None;
                            }
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    Err(_) => break None,
                }
            };
            let _ = child.wait();
            if let Some(h) = reader_handle {
                let _ = h.join();
            }
            if let Some(h) = stderr_handle {
                let _ = h.join();
            }
            // Name is freed for the relaunch (`--rm` auto-removes exited
            // containers, but a killed one can linger briefly).
            let _ = Command::new("docker")
                .args(["rm", "-f", &container_name])
                .output();
            // R84 F1: after every attempt and resume, add the calls the
            // step events missed (the end-of-run summary call, and the
            // helper agents' calls, which the budget above has counted
            // since round 160); the reconciled stats are what the phase
            // records and scores.
            {
                let mut reconcile_log = |line: String| {
                    let _ = retry_tx.send(line);
                };
                let mut stats_guard = stats.lock().unwrap();
                Self::reconcile_db_usage(
                    &session_db,
                    &mut stats_guard,
                    &effective_model,
                    &mut reconcile_log,
                );
            }
            // R90 M4: the session ended while the sidecar may still be
            // in its next call; wait for its record (bounded) before
            // reading the bill, and name any call that never landed.
            let wait_start = Instant::now();
            let still_open = billing.wait_idle(Duration::from_secs(90));
            if wait_start.elapsed() >= Duration::from_millis(500) {
                let _ = retry_tx.send(format!(
                    "[BILLED] waited {:.1}s for the open call's record",
                    wait_start.elapsed().as_secs_f64()
                ));
            }
            for name in &still_open {
                let _ = retry_tx.send(format!(
                    "[BILLED] no record for the request open when the session ended (moved aside): {name}"
                ));
            }
            // R85 F1: the proxy's billed.jsonl is the run's real bill
            // (cumulative across attempts); a call with no usage.cost is
            // counted and named, never silently priced.
            let billed = billing.read();
            {
                let mut stats_guard = stats.lock().unwrap();
                stats_guard.billed_usd = billed.cost;
            }
            let _ = retry_tx.send(format!(
                "[BILLED] {} call(s), ${:.8} (OpenRouter's charge)",
                billed.calls, billed.cost
            ));
            for id in &billed.missing {
                let _ = retry_tx.send(format!(
                    "[BILLED] call {id} has no usage.cost; counted, not priced"
                ));
            }
            // A proxy that died mid-run leaves the bill unknown: a harness
            // fault with its own line, never a graded result.
            if billing.exited() {
                let st = Self::snapshot_stats(
                    &stats,
                    &turns,
                    Some(Self::resolve_effort_effective(
                        &variant_id,
                        variant_disabled.load(Ordering::SeqCst),
                    )),
                );
                break Err(anyhow!(OmpExecutionError {
                    message: "billing proxy exited mid-run; the run's bill is unknown".to_string(),
                    started: st.steps_taken > 0 || st.total_tokens > 0,
                    partial_stats: st,
                }));
            }
            if billing_tripped.load(Ordering::SeqCst) {
                let st = Self::snapshot_stats(
                    &stats,
                    &turns,
                    Some(Self::resolve_effort_effective(
                        &variant_id,
                        variant_disabled.load(Ordering::SeqCst),
                    )),
                );
                // Same envelope as OMP: queue.rs pauses the wave on "billing:".
                break Err(anyhow::Error::new(OmpBillingError {
                    reason:
                        "opencode provider auth/billing tripped mid-session (see [BILLING] log)"
                            .to_string(),
                    partial_stats: st,
                }));
            }
            let limited = limit_hit.load(Ordering::SeqCst);
            let timed_out = SystemTime::now() > deadline;
            let cancelled = cancel_flag
                .as_ref()
                .map(|f| f.load(Ordering::SeqCst))
                .unwrap_or(false);
            let msg = limit_msg.lock().unwrap().clone().unwrap_or_default();
            let mut st = Self::snapshot_stats(
                &stats,
                &turns,
                Some(Self::resolve_effort_effective(
                    &variant_id,
                    variant_disabled.load(Ordering::SeqCst),
                )),
            );
            let tail = attempt_tail.lock().unwrap().join(" | ");
            // Snapshot the throttle-wall signal once: fixed for this
            // iteration (per-attempt flag + whole-session token/tool counts).
            let throttled_noop = Self::is_throttled_noop(
                rate_limited.load(Ordering::SeqCst),
                st.prompt_tokens + st.completion_tokens + st.cached_tokens,
                attempt_tools.load(Ordering::SeqCst),
            );
            // A throttled session keeps its own, longer resume ladder.
            let transport_dead = transport_failed.load(Ordering::SeqCst)
                && !rate_limited.load(Ordering::SeqCst)
                && !ready_fired
                && !limited;
            match waited {
                // Deadline/cancel first: when the wall clock ran out, that is
                // the operative fact — a simultaneously-set throttle flag
                // must not drive a resume whose backoff would be cut short.
                _ if timed_out || cancelled => {
                    st.stop_reason = Some(if cancelled { "crash" } else { "wall" }.to_string());
                    break Err(anyhow!(OmpExecutionError {
                        message: if cancelled {
                            "opencode run cancelled by user".to_string()
                        } else {
                            "opencode timeout reached".to_string()
                        },
                        started: st.steps_taken > 0 || st.total_tokens > 0,
                        partial_stats: st,
                    }))
                }
                // Provider throttle with zero model output is not a model
                // verdict, whatever the exit code: resume while attempts
                // remain, then fail loudly in the OMP billing envelope so
                // the trial is a non-result (neutral fault, excluded from
                // aggregates), never a ranked 0% that reads as a capability
                // result. Must be matched before the success arm: opencode's
                // retry ladder exits 0 on a quota wall.
                _ if throttled_noop && attempt < MAX_RESUMES => {
                    let wait_s = (60u64.saturating_mul(1u64 << attempt.min(4))).min(900);
                    let _ = retry_tx.send(format!(
                        "[RETRY] provider rate-limited with zero model output (attempt {}/{}); backing off {}s then resuming session {}",
                        attempt + 1,
                        MAX_RESUMES + 1,
                        wait_s,
                        session_id
                    ));
                    if !Self::backoff_sleep(attempt, deadline, &cancel_flag) {
                        break Err(anyhow!(OmpExecutionError {
                            message: "opencode backoff interrupted (timeout/cancel)".to_string(),
                            started: st.steps_taken > 0 || st.total_tokens > 0,
                            partial_stats: st,
                        }));
                    }
                    attempt += 1;
                    continue;
                }
                _ if throttled_noop => {
                    break Err(anyhow::Error::new(OmpBillingError {
                        reason: format!(
                            "opencode provider rate-limited for all {} attempts with zero model output (quota/throttle); trial recorded as a non-result",
                            MAX_RESUMES + 1
                        ),
                        partial_stats: st,
                    }))
                }
                // R100 B1/R100-14: the session ended on a dead connection
                // (no progress after it, no READY, no limit), whatever the
                // exit code. Resume it, then a provider fault; never graded.
                _ if transport_dead && transport_attempt < MAX_TRANSPORT_RESUMES => {
                    transport_attempt += 1;
                    let _ = retry_tx.send(format!(
                        "[RETRY] provider transport error; resuming session {session_id} in {TRANSPORT_PAUSE_SECS}s ({transport_attempt}/{MAX_TRANSPORT_RESUMES})"
                    ));
                    if !Self::pause(TRANSPORT_PAUSE_SECS, deadline, &cancel_flag) {
                        break Err(anyhow!(OmpExecutionError {
                            message: "opencode backoff interrupted (timeout/cancel)".to_string(),
                            started: st.steps_taken > 0 || st.total_tokens > 0,
                            partial_stats: st,
                        }));
                    }
                    continue;
                }
                _ if transport_dead => {
                    // R102 D3d: the same dead connection to our own egress
                    // proxy is an infrastructure fault, not the provider's.
                    let local_egress = transport_egress.load(Ordering::SeqCst);
                    let reason = if local_egress {
                        format!("the local egress proxy failed after {MAX_TRANSPORT_RESUMES} resumes")
                    } else {
                        format!("provider transport failed after {MAX_TRANSPORT_RESUMES} resumes")
                    };
                    break Err(anyhow::Error::new(OmpProviderFaultError {
                        reason,
                        started: st.steps_taken > 0 || st.total_tokens > 0,
                        partial_stats: st,
                        local_egress,
                    }));
                }
                Some(status) if status.success() && !limited => {
                    // Cutoff recovery: a clean exit that never acted (0
                    // tools, empty workspace) is a truncated turn, not a
                    // verdict — resume the same session with the tool-first
                    // nudge. Capped (MAX_CUTOFF_RECOVERIES); past the cap the
                    // 0% stands as genuine model failure. No new status, no
                    // rescoring path: recovered trials score normally.
                    if Self::should_recover_cutoff(
                        true,
                        false,
                        attempt_tools.load(Ordering::SeqCst),
                        cutoff_recoveries.load(Ordering::SeqCst),
                        !Self::workspace_has_content(&canonical_workdir),
                    ) {
                        let n = cutoff_recoveries.fetch_add(1, Ordering::SeqCst) + 1;
                        let _ = retry_tx.send(format!(
                            "[CUTOFF-RECOVER] exit 0 with 0 tool calls and empty workspace; resuming same session with tool-first nudge ({n}/{})",
                            Self::MAX_CUTOFF_RECOVERIES
                        ));
                        continue;
                    }
                    break Ok(st);
                }
                _ if limited => {
                    // Parity with OMP (stopped_by_limit returns Ok): hitting
                    // max turns/budget ends the run normally with partial
                    // stats. A 100% verified candidate then scores completed
                    // (see pipeline status chain); cost still prices the run.
                    let _ = msg;
                    break Ok(st);
                }
                _ if variant_failed.load(Ordering::SeqCst)
                    && !variant_disabled.load(Ordering::SeqCst) =>
                {
                    // Client-side variant-resolution failure: instant and
                    // zero-spend. Retry once without the `#suffix`
                    // (prose-only effort = today's behavior). The disabled
                    // flag bounds this to a single extra attempt; the retry
                    // is deterministic to proceed (plain `-m` resolves).
                    variant_disabled.store(true, Ordering::SeqCst);
                    let _ = retry_tx.send(
                        "[VARIANT] variant unavailable; resuming prose-only (no #suffix)"
                            .to_string(),
                    );
                    continue;
                }
                _ if rate_limited.load(Ordering::SeqCst) && attempt < MAX_RESUMES => {
                    let wait_s = (60u64.saturating_mul(1u64 << attempt.min(4))).min(900);
                    let _ = retry_tx.send(format!(
                        "[RETRY] provider rate-limited (attempt {}/{}); backing off {}s then resuming session {}",
                        attempt + 1,
                        MAX_RESUMES + 1,
                        wait_s,
                        session_id
                    ));
                    if !Self::backoff_sleep(attempt, deadline, &cancel_flag) {
                        break Err(anyhow!(OmpExecutionError {
                            message: "opencode backoff interrupted (timeout/cancel)".to_string(),
                            started: st.steps_taken > 0 || st.total_tokens > 0,
                            partial_stats: st,
                        }));
                    }
                    attempt += 1;
                    continue;
                }
                _ if ready_fired => {
                    // Model-signaled completion scores exactly like a normal
                    // exit (omp parity): verify as-is, so an empty workspace
                    // records failed_tests, not a harness fault. Placed after
                    // the rate-limit arm so a simultaneous throttle still
                    // resumes instead of concluding on possibly-cut output.
                    break Ok(st);
                }
                _ => {
                    break Err(anyhow!(OmpExecutionError {
                        message: {
                            let code = waited
                                .map(|s| {
                                    s.code()
                                        .map(|c| c.to_string())
                                        .unwrap_or_else(|| "signal".to_string())
                                })
                                .unwrap_or_else(|| "no-exit".to_string());
                            match tail.is_empty() {
                                true => format!(
                                    "opencode agent exited (code {}) with no further detail",
                                    code
                                ),
                                false => format!(
                                    "opencode agent exited (code {}): {}",
                                    code,
                                    Self::cap_line(&tail)
                                ),
                            }
                        },
                        started: st.steps_taken > 0 || st.total_tokens > 0,
                        partial_stats: st,
                    }))
                }
            }
        };
        running.store(false, Ordering::SeqCst);
        drop(tx);
        drop(retry_tx);
        let _ = pump_handle.join();
        let _ = Command::new("docker")
            .args(["rm", "-f", &container_name])
            .output();

        // AGENTS.md is runner-owned scaffolding, never candidate code.
        let _ = std::fs::remove_file(canonical_workdir.join("AGENTS.md"));

        // R23 D1/D5: classify the normal end; the error paths above set
        // wall/crash where they build their partial stats.
        outcome.map(|mut st| {
            if st.stop_reason.is_none() {
                st.stop_reason = Some(
                    if limit_hit.load(Ordering::SeqCst) {
                        let msg = limit_msg
                            .lock()
                            .ok()
                            .and_then(|m| m.clone())
                            .unwrap_or_default();
                        if msg.contains("max turns") {
                            "turns"
                        } else if msg.contains("budget") {
                            "dollars"
                        } else {
                            "crash"
                        }
                    } else {
                        "ready"
                    }
                    .to_string(),
                );
            }
            st
        })
    }
}

#[cfg(test)]
mod tests;
