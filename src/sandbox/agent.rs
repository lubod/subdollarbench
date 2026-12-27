//! Shared agent-harness pieces moved out of the retired omp runner
//! (round 124 O1): the runner inputs and stats, the READY signal, the
//! provider billing tripwire, the per-run errors and the task guidance
//! snippet. No runner lives here.
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
pub struct AgentExecutionLimits {
    pub max_turns: Option<u32>,
    pub max_budget_usd: Option<f64>,
    /// Effective-cost ceiling for this round (API + compute floor). The
    /// campaign cap's reserve-adjusted headroom, minus what this attempt has
    /// already spent (round-17 P0).
    pub max_effective_usd: Option<f64>,
    pub timeout_seconds: Option<u64>,
}

impl Default for AgentExecutionLimits {
    fn default() -> Self {
        Self {
            max_turns: Some(100),
            max_budget_usd: Some(0.50),
            max_effective_usd: None,
            timeout_seconds: Some(900), // 15 minutes default
        }
    }
}

/// Effective spend = metered API + the compute floor of elapsed time and
/// tokens. The campaign cap's headroom is checked against this, while the
/// per-round API budget is checked separately (round-17 P0).
pub fn cap_headroom_reason(
    cap_effective_usd: f64,
    api_spent_usd: f64,
    elapsed_seconds: f64,
    total_tokens: u64,
    cached_tokens: u64,
) -> Option<String> {
    let floor = crate::cost::calculator::ModelPricing::compute_cost(
        elapsed_seconds,
        total_tokens,
        cached_tokens,
    );
    let spend = api_spent_usd + floor;
    (spend >= cap_effective_usd).then(|| {
        format!(
            "[LIMIT] Reached the campaign cap's headroom (${spend:.4} / ${cap_effective_usd:.4} effective)"
        )
    })
}

/// R56 F1: one tool call that never returned. Recorded on the ticket's
/// manifest and in the live line.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolStall {
    pub tool: String,
    pub command: String,
    pub started_at: String,
    pub ended_at: String,
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct OmpSessionStats {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub cached_tokens: u64,
    /// R24 R3: new context written into the prompt cache; billed at
    /// cache_write_per_million, never at $0.
    pub cache_write_tokens: u64,
    pub total_tokens: u64,
    pub steps_taken: u32,
    /// Live-metered provider spend for this attempt (sum of every call).
    /// The campaign cap is enforced against this plus the compute floor.
    pub cost_usd: f64,
    /// R67 F2: the provider-billed total from each session message's
    /// `usage.cost.total`, kept beside the list-price `cost_usd`.
    pub billed_usd: f64,
    /// The largest single provider call in this attempt (the campaign cap's
    /// reserve).
    pub max_call_usd: f64,
    /// Effective effort as negotiated, harness-interpreted: OMP records the
    /// session's `thinking_level_change` value (CLI downgrades included);
    /// OpenCode records `#<variant>` or `prose-only`. Requested effort
    /// lives on the manifest/row `effort` field; this one says what ran.
    /// None = unknown (no session file, pre-field row).
    pub effort_effective: Option<String>,
    /// R23 D1/D5: why the session ended: dollars | turns | wall | ready |
    /// crash. None when the runner could not classify the end.
    pub stop_reason: Option<String>,
    /// R56 F1: the tool call that hung, when the stall guard ended the
    /// session.
    pub stall: Option<ToolStall>,
}

/// Consume a model-signaled early-completion flag: true once when
/// `<workdir>/READY` exists, removing it so a stale flag can never fire
/// twice (or fire for a later trial reusing the dir). Both runners poll
/// this; the pipeline also clears it at setup and around each verify.
/// Missing dir or missing file reads as absent, never an error.
///
/// A directory named READY is deliberately not a signal (touch creates
/// files; a dir is pathological, and the old exists()-check would have
/// killed the agent loop over it).
pub(crate) fn take_ready_signal(workdir: &std::path::Path) -> bool {
    let p = workdir.join("READY");
    if !p.is_file() {
        return false;
    }
    std::fs::remove_file(&p).is_ok()
}

/// R77 F1: the verdict for a provider error line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BillingSignal {
    /// 402/401, or a 429 that ends the session: pause the wave.
    Fault(&'static str),
    /// A 429 omp is still retrying (`Retrying (n/m)`, n < m): count it,
    /// never trip.
    RateLimited,
}

impl BillingSignal {
    pub fn reason(&self) -> &'static str {
        match self {
            BillingSignal::Fault(reason) => reason,
            BillingSignal::RateLimited => "provider rate-limited (HTTP 429), retrying",
        }
    }
}

/// Billing tripwire: classify provider session errors that must pause the
/// wave instead of scoring a 0% model failure. Matches HTTP billing/auth/
/// throttle statuses in session JSON or stderr text (402/401/429 + phrases).
/// Returns the fault or the transient rate limit, else None.
/// Structured provider-error match. Bare `401`/`402`/`429` digit tokens
/// appear routinely in free-form agent output (toolCallIds
/// `...c3d429b`, line numbers `401:`, token counts `"output":429`), so
/// they NEVER match here. A trip requires one of:
/// - a JSON error envelope with a numeric `code`/`status` field 401/402/429,
/// - an HTTP status line (`HTTP/1.1 402 ...`),
/// - a provider phrase (payment required / insufficient credit / rate limit /
///   unauthorized + key/token/auth), including OpenRouter's
///   `requires more credits` / `can only afford` / `more credits` +
///   `max_tokens`, and a `402 `-prefixed line holding one of them;
/// - OpenRouter's session envelope `errorStatus`/`errorId` 402/401/429 with
///   an `errorMessage`.
///
/// A blank line ends the list; the caller note below is ordinary prose, not a
/// continuation item.
///
/// Callers: session-jsonl lines are parsed as JSON first (structured arm);
/// raw stderr lines use the text arm (status-line + phrases only).
pub fn classify_billing_error(text: &str) -> Option<BillingSignal> {
    let low = text.to_lowercase();
    // Structured arm: JSON envelope with numeric error code.
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(text.trim()) {
        let code = v
            .pointer("/error/code")
            .or_else(|| v.pointer("/error/status"))
            // R65 F1: OpenRouter's session envelope puts the status on the
            // message (`errorStatus`/`errorId`), not under `error.code`.
            // Only 402 is new here; a session-level 401/429 keeps its
            // existing handling and must not become a billing trip.
            .or_else(|| {
                v.pointer("/message/errorStatus")
                    .or_else(|| v.pointer("/message/errorId"))
                    .filter(|c| c.as_u64() == Some(402))
            })
            .or_else(|| v.get("statusCode"))
            .or_else(|| v.get("code"))
            .and_then(|c| {
                c.as_u64()
                    .or_else(|| c.as_str().and_then(|s| s.parse::<u64>().ok()))
            });
        if let Some(c) = code {
            if c == 402 {
                return Some(BillingSignal::Fault(
                    "provider billing exhausted (HTTP 402)",
                ));
            }
            if c == 401 {
                return Some(BillingSignal::Fault("provider auth rejected (HTTP 401)"));
            }
            if c == 429 {
                return Some(rate_limit_signal(&low));
            }
        }
        // Bare error slugs: {"error":"rate_limit_exceeded"} style.
        if v.get("error")
            .and_then(|e| e.as_str())
            .map(|e| {
                let l = e.to_lowercase();
                l.contains("rate_limit")
                    || l.contains("rate limit")
                    || l.contains("payment_required")
                    || l.contains("insufficient_credit")
            })
            .unwrap_or(false)
        {
            let l = v
                .get("error")
                .and_then(|e| e.as_str())
                .unwrap()
                .to_lowercase();
            if l.contains("rate_limit") || l.contains("rate limit") {
                return Some(rate_limit_signal(&low));
            }
            return Some(BillingSignal::Fault(
                "provider billing exhausted (HTTP 402)",
            ));
        }
        // Phrase match inside error message fields only (not free text).
        let msg = v
            .pointer("/error/message")
            .or_else(|| v.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("")
            .to_lowercase();
        if !msg.is_empty() {
            if msg.contains("payment required")
                || msg.contains("insufficient credit")
                || msg.contains("credit exhausted")
                || msg.contains("out of credit")
            {
                return Some(BillingSignal::Fault(
                    "provider billing exhausted (HTTP 402)",
                ));
            }
            if msg.contains("rate limit")
                || msg.contains("rate_limit")
                || msg.contains("rate-limit")
                || msg.contains("rate-limited")
                || msg.contains("too many requests")
            {
                return Some(rate_limit_signal(&low));
            }
            if msg.contains("unauthorized")
                && (msg.contains("key") || msg.contains("token") || msg.contains("auth"))
            {
                return Some(BillingSignal::Fault("provider auth rejected (HTTP 401)"));
            }
        }
        // R65 F1: OpenRouter's session line carries the outage in
        // `message.errorMessage`. Only billing phrases count here, so a
        // rate-limit or auth message keeps its old handling.
        let provider_msg = v
            .pointer("/message/errorMessage")
            .and_then(|m| m.as_str())
            .unwrap_or("")
            .to_lowercase();
        if provider_msg.contains("payment required")
            || provider_msg.contains("insufficient credit")
            || provider_msg.contains("credit exhausted")
            || provider_msg.contains("out of credit")
            || provider_msg.contains("requires more credits")
            || provider_msg.contains("can only afford")
            || (provider_msg.contains("more credits") && provider_msg.contains("max_tokens"))
        {
            return Some(BillingSignal::Fault(
                "provider billing exhausted (HTTP 402)",
            ));
        }
        return None;
    }
    // Text arm (stderr): HTTP status line or provider phrase. Never digits.
    let status_line = low.contains("http/1.1 402")
        || low.contains("http/1.0 402")
        || low.contains("http/2 402")
        || low.contains("status 402")
        || low.contains("status: 402");
    // R65 F1: OpenRouter's 402 text. `requires more credits` and
    // `can only afford` are specific; a bare `more credits` only counts
    // with `max_tokens` (so a `credits` table or game-loop prose never
    // trips), and a `402 `-prefixed line still needs a billing phrase.
    let phrase = low.contains("payment required")
        || low.contains("insufficient credit")
        || low.contains("credit exhausted")
        || low.contains("out of credit");
    let openrouter = low.contains("requires more credits")
        || low.contains("can only afford")
        || (low.contains("more credits") && low.contains("max_tokens"));
    let prefixed_402 = low.trim_start().starts_with("402 ") && (openrouter || phrase);
    if status_line || phrase || openrouter || prefixed_402 {
        return Some(BillingSignal::Fault(
            "provider billing exhausted (HTTP 402)",
        ));
    }
    let auth_line = low.contains("http/1.1 401")
        || low.contains("http/1.0 401")
        || low.contains("http/2 401")
        || low.contains("status 401")
        || low.contains("status: 401");
    if auth_line
        || (low.contains("unauthorized")
            && (low.contains("key") || low.contains("token") || low.contains("auth")))
    {
        return Some(BillingSignal::Fault("provider auth rejected (HTTP 401)"));
    }
    let limit_line = low.contains("http/1.1 429")
        || low.contains("http/1.0 429")
        || low.contains("http/2 429")
        || low.contains("status 429")
        || low.contains("status: 429");
    if limit_line
        || low.contains("rate limit")
        || low.contains("rate_limit")
        || low.contains("rate-limit")
        || low.contains("rate-limited")
        || low.contains("too many requests")
    {
        return Some(rate_limit_signal(&low));
    }
    None
}

/// R77 F1: a 429 is transient while omp is still retrying it. The
/// `Retrying (n/m)` marker tells the two apart; without it, or with the
/// retries exhausted (n = m), the 429 ended the session and trips.
fn rate_limit_signal(low: &str) -> BillingSignal {
    match retry_counts(low) {
        Some((n, m)) if n > 0 && n < m => BillingSignal::RateLimited,
        _ => BillingSignal::Fault("provider rate-limited (HTTP 429)"),
    }
}

/// The `Retrying (n/m)` marker omp prints around a provider retry.
fn retry_counts(low: &str) -> Option<(u32, u32)> {
    let start = low.find("retrying (")? + "retrying (".len();
    let rest = &low[start..];
    let end = rest.find(')')?;
    let (n, m) = rest[..end].split_once('/')?;
    Some((n.trim().parse().ok()?, m.trim().parse().ok()?))
}

/// All launch parameters for one agent session. Bundled in a struct so the
/// runner API does not grow a positional argument per new knob.
#[derive(Clone)]
pub struct AgentRunSpec<'a> {
    pub model: &'a str,
    pub prompt: &'a str,
    pub workdir: &'a Path,
    pub api_key: Option<&'a str>,
    pub limits: AgentExecutionLimits,
    pub effort: Option<&'a str>,
    pub network: Option<&'a str>,
    pub task: Option<crate::config::TaskType>,
    pub run_id: Option<&'a str>,
    pub cancel_flag: Option<Arc<AtomicBool>>,
    /// Parallel worker index (0 = no templating). Carried so runners can
    /// render worker-specific ports (AGENTS.md) identically to the prompt.
    pub worker: u8,
}

#[derive(Debug, Clone)]
pub struct OmpExecutionError {
    pub message: String,
    pub partial_stats: OmpSessionStats,
    /// The agent produced any sign of life (a session file, stdout, a turn,
    /// tokens). `false` means it died before its first turn — a harness
    /// fault, never a model verdict (round-14 N3: `steps_taken == 0` alone
    /// also matched a real run whose session file was lost).
    pub started: bool,
}

/// Provider billing/auth/throttle failure: pause the wave, never score.
/// Carries the human reason from classify_billing_error.
#[derive(Debug, Clone)]
pub struct OmpBillingError {
    pub reason: String,
    #[allow(dead_code)]
    pub partial_stats: OmpSessionStats,
}

/// R100 B1: the provider's transport died and the resumes did not help.
/// A provider fault, never a graded model failure.
#[derive(Debug, Clone)]
pub struct OmpProviderFaultError {
    pub reason: String,
    pub partial_stats: OmpSessionStats,
    pub started: bool,
    /// R102 D3d: the dead connection was to our own egress allowlist proxy
    /// (`egress-proxy`), not the provider. That is an infrastructure fault.
    pub local_egress: bool,
}

impl std::fmt::Display for OmpProviderFaultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "provider fault: {}", self.reason)
    }
}

impl std::error::Error for OmpProviderFaultError {}

impl std::fmt::Display for OmpBillingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "billing: {}", self.reason)
    }
}

impl std::error::Error for OmpBillingError {}

impl std::fmt::Display for OmpExecutionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for OmpExecutionError {}

/// Per-task port, smoke-test command, and anti-cheat guidance snippet.
/// Shared by the OMP and OpenCode runners so both harnesses grade the
/// same task text and entrypoint contract.
/// AGENTS.md body (pure composer: byte-identical content, templated
/// by the caller per worker). Split for unit tests.
#[cfg(test)]
pub(crate) fn compose_omp_agents_md(snippet: &str, port: u16, test: &str) -> String {
    include_str!("../prompts/omp_agents.md")
        .replace("{{GUIDANCE}}", snippet)
        .replace("{{PORT}}", &port.to_string())
        .replace("{{TEST}}", test)
}

pub fn task_guidance(
    task: Option<crate::config::TaskType>,
    _prompt: &str,
) -> (u16, &'static str, &'static str) {
    // R142 C3: sdb-os has its own instructions and no port.
    if task == Some(crate::config::TaskType::Os) {
        return (5480, crate::os::TEST_COMMAND, crate::os::GUIDANCE);
    }
    (
        5480,
        "printf 'SELECT 1\n' | nc 127.0.0.1 5480",
        r#"ANTI-CHEAT REQUIREMENT (STRICT):
        - Embedded database engines and SQL parser libraries are STRICTLY FORBIDDEN: no SQLite (Python `sqlite3`, `node:sqlite`, `bun:sqlite`, Go/Rust drivers), no duckdb, no `sqlite3`/`psql` binaries, no vendored engine sources. This includes test and helper files: the scanner checks every file.
        - Build the SQL server from raw TCP sockets on port 5480: one statement per line, `OK <n>` / `ROWS <ncols>` frames / `ERR <class> <text>` answers, tables strictly typed.
        - Launch: `./start.sh --port <p> --data <dir>` must work (defaults: 5480, ./data). `./start.sh` must `exec` the binary the harness built under `target/release/`; there is no Dockerfile entrypoint.
        - Ground truth: a reference server speaking the same protocol runs at host `ref-sql`, port 5480 (`printf 'SELECT 1\n' | nc ref-sql 5480`). Compare against it while developing; it is not reachable while you are graded.
        - `SPEC.md` in the workspace holds the full contract so far (harness-owned, rewritten every ticket)."#,
    )
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod billing_tripwire_tests {
    use super::{classify_billing_error, BillingSignal};

    #[test]
    fn tripwire_fires_on_billing_signals() {
        // HTTP status lines (stderr shape).
        assert!(classify_billing_error("HTTP/1.1 402 Payment Required").is_some());
        assert!(classify_billing_error("HTTP/1.1 401 Unauthorized: invalid api key").is_some());
        assert!(classify_billing_error("HTTP/1.1 429 Too Many Requests").is_some());
        // Provider phrases (either arm).
        assert!(classify_billing_error("insufficient credit balance").is_some());
        assert!(classify_billing_error("credit exhausted, top up").is_some());
        assert!(classify_billing_error("too many requests, slow down").is_some());
        // JSON error envelopes (session-jsonl shape).
        assert!(classify_billing_error(
            "{\"error\":{\"code\":402,\"message\":\"payment required\"}}"
        )
        .is_some());
        assert!(
            classify_billing_error("{\"error\":{\"code\":401,\"message\":\"unauthorized\"}}")
                .is_some()
        );
        assert!(classify_billing_error("{\"error\":\"rate_limit_exceeded\"}").is_some());
    }

    #[test]
    fn tripwire_ignores_model_failures() {
        assert!(classify_billing_error("test failed: assertion left == right").is_none());
        assert!(classify_billing_error("Read timed out").is_none());
        assert!(classify_billing_error("exit code 1").is_none());
        // Bare digit tokens in free text never match: toolCallIds, line
        // numbers, token counts (the wave-v2 false-positive class).
        assert!(classify_billing_error("port 14029 in use").is_none());
        assert!(
            classify_billing_error("call_01a06b63cd207e008dc36f8fb57da56b|fc_tmp_wvrvxb058tr")
                .is_none()
        );
        assert!(classify_billing_error("401: if err != nil {").is_none());
        assert!(classify_billing_error("{\"usage\":{\"input\":5280,\"output\":429}}").is_none());
        assert!(
            classify_billing_error("[SUBRUN ERROR] Subrun 1/3 failed: OMP agent exited").is_none()
        );
        // Bare "Provider returned 429" without status-line/phrase shape.
        assert!(classify_billing_error("Provider returned 429").is_none());
        // R65 F1: `more credits` alone is not billing (a credits table or
        // game-loop prose is ordinary text), and `max_tokens = 402` is not
        // a 402 status line.
        assert!(classify_billing_error("we need more credits in the game loop").is_none());
        assert!(classify_billing_error("max_tokens = 402").is_none());
        assert!(classify_billing_error("CREATE TABLE credits (id int); -- more credits").is_none());
        assert!(classify_billing_error("402 rows affected").is_none());
    }

    /// R65 F1: a bare `more credits`, `max_tokens = 402` or a `402 ` line
    /// without a billing phrase is ordinary text, never a trip.
    #[test]
    fn r65_f1_no_false_trip() {
        for text in [
            "we need more credits in the game loop",
            "max_tokens = 402",
            "CREATE TABLE credits (id int); -- more credits",
            "402 rows affected",
            // A session-level rate limit is not the OpenRouter outage.
            r#"{"type":"message","message":{"role":"assistant","stopReason":"error","errorStatus":429,"errorMessage":"rate limit exceeded"}}"#,
        ] {
            assert!(
                classify_billing_error(text).is_none(),
                "{text} must not trip"
            );
        }
    }

    /// R65 F1 (R63-3): the exact OpenRouter outage line, its max_tokens
    /// variant, and the session envelope that carries errorStatus 402.
    #[test]
    fn r65_f1_openrouter_402_trips() {
        let line = "402 This request requires more credits, or fewer max_tokens. You requested up to 65536 tokens, but can only afford 44804. To increase, visit https://openrouter.ai/workspaces/default/keys/REDACTED and adjust the key's total limit";
        assert_eq!(
            classify_billing_error(line),
            Some(BillingSignal::Fault(
                "provider billing exhausted (HTTP 402)"
            ))
        );
        let variant = "402 This request requires more credits, or fewer max_tokens. You requested up to 131072 tokens, but can only afford 47664. To increase, visit https://openrouter.ai/workspaces/default/keys/REDACTED and adjust the key's total limit";
        assert_eq!(
            classify_billing_error(variant),
            Some(BillingSignal::Fault(
                "provider billing exhausted (HTTP 402)"
            ))
        );
        // The real session jsonl shape: the status and message live on the
        // message, not under error.code/error.message.
        let session = r#"{"type":"message","message":{"role":"assistant","content":[],"usage":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"totalTokens":0},"stopReason":"error","errorStatus":402,"errorId":402,"errorMessage":"402 This request requires more credits, or fewer max_tokens. You requested up to 65536 tokens, but can only afford 44804. To increase, visit https://openrouter.ai/workspaces/default/keys/REDACTED and adjust the key's total limit"}}"#;
        assert_eq!(
            classify_billing_error(session),
            Some(BillingSignal::Fault(
                "provider billing exhausted (HTTP 402)"
            ))
        );
    }

    /// R77 F1: the real ling stderr line is a transient retry, not a
    /// fault, in both the raw and the live.log shape.
    #[test]
    fn r77_f1_retried_429_is_transient() {
        let line = "Retrying (1/10): 429 Provider returned error retry-after-ms=5000 inclusionai/ling-3.1-flash is temporarily rate-limited upstream. Please retry shortly, or add your own provider key to use your own limits: https://openrouter.ai/workspaces/default/byok";
        assert_eq!(
            classify_billing_error(line),
            Some(BillingSignal::RateLimited)
        );
        assert_eq!(
            classify_billing_error(&format!("[STDERR] {line}")),
            Some(BillingSignal::RateLimited)
        );
    }

    /// R77 F1: exhausted retries and a final 429 still trip; 402/401 do.
    #[test]
    fn r77_f1_exhausted_429_trips() {
        let exhausted = "Retrying (10/10): 429 Provider returned error retry-after-ms=5000 inclusionai/ling-3.1-flash is temporarily rate-limited upstream.";
        assert_eq!(
            classify_billing_error(exhausted),
            Some(BillingSignal::Fault("provider rate-limited (HTTP 429)"))
        );
        assert_eq!(
            classify_billing_error("HTTP/1.1 429 Too Many Requests"),
            Some(BillingSignal::Fault("provider rate-limited (HTTP 429)"))
        );
        assert_eq!(
            classify_billing_error(r#"{"error":{"code":429,"message":"rate limit exceeded"}}"#),
            Some(BillingSignal::Fault("provider rate-limited (HTTP 429)"))
        );
        assert!(matches!(
            classify_billing_error("HTTP/1.1 402 Payment Required"),
            Some(BillingSignal::Fault(_))
        ));
        assert!(matches!(
            classify_billing_error("HTTP/1.1 401 Unauthorized: invalid api key"),
            Some(BillingSignal::Fault(_))
        ));
        // A retry marker never masks a 401 or 402 fault.
        assert!(matches!(
            classify_billing_error("Retrying (1/10): 402 Payment Required"),
            Some(BillingSignal::Fault(_))
        ));
        assert!(matches!(
            classify_billing_error("Retrying (1/10): 401 Unauthorized: invalid api key"),
            Some(BillingSignal::Fault(_))
        ));
    }
}
