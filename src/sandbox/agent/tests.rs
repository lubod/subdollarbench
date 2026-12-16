use super::*;

#[test]
fn test_take_ready_signal_fires_once_then_consumed() {
    let dir = std::env::temp_dir().join(format!("ready_sig_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Absent (including wholly missing dir): silent no.
    assert!(!take_ready_signal(&dir));
    assert!(!take_ready_signal(&dir.join("nope")));
    std::fs::write(dir.join("READY"), "done").unwrap();
    assert!(take_ready_signal(&dir));
    // Consumed: file gone, second poll silent.
    assert!(!dir.join("READY").exists());
    assert!(!take_ready_signal(&dir));
    // A directory named READY is not a signal (touch creates files;
    // a dir is pathological, and the old exists()-check would have
    // killed the agent loop over it).
    std::fs::create_dir_all(dir.join("READY")).unwrap();
    assert!(!take_ready_signal(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

/// No stale canonical ports outside alias contexts (the proxy 8091-vs-worker
/// contradiction, measured live). Shared by both AGENTS.md render tests.
fn assert_agents_ports_clean(content: &str, base: u16, task: &str, worker: u8) {
    let base_pat =
        ::regex::Regex::new(&format!(r"\b{}\b", ::regex::escape(&base.to_string()))).unwrap();
    let alias_pat =
        ::regex::Regex::new(r"(?i)(ref-redis|ref-http|ref-sql|upstream1|upstream2|upstream3)")
            .unwrap();
    for line in content.lines() {
        if base_pat.is_match(line) && !alias_pat.is_match(line) {
            panic!(
                    "stale canonical port {base} on non-alias line (task {task}, worker {worker}): {line}"
                );
        }
    }
}

fn all_live_tasks() -> Vec<crate::config::TaskType> {
    use crate::config::TaskType;
    vec![TaskType::Sql]
}

#[test]
fn test_omp_agents_md_renders_worker_ports() {
    // Same audit on the OMP composer (pure fn, no disk): every task,
    // every worker. Both runners must agree with the brief.
    for task in all_live_tasks() {
        let base = task.default_port();
        let (port, test_cmd, snippet) = task_guidance(Some(task), "");
        assert_eq!(port, base);
        for worker in [1u8, 2, 3] {
            let content = compose_omp_agents_md(snippet, port, test_cmd);
            let content = crate::config::template_ports_for_worker(&content, port, worker);
            let off = crate::web::server::worker_port(base, worker).to_string();
            assert!(
                content.contains(&off),
                "worker port {off} missing (task {task}, worker {worker})"
            );
            assert_agents_ports_clean(&content, base, &task.to_string(), worker);
            for banned in ["150 words", "sdb-redis", "redis-server"] {
                assert!(
                    !content.contains(banned),
                    "prompt still contains {banned:?} (task {task})"
                );
            }
        }
    }
}

#[test]
fn test_agent_execution_limits_defaults() {
    let limits = AgentExecutionLimits {
        max_turns: Some(10),
        max_budget_usd: Some(0.20),
        timeout_seconds: Some(600),
        max_effective_usd: None,
    };
    assert_eq!(limits.max_turns, Some(10));
    assert_eq!(limits.max_budget_usd, Some(0.20));
    assert_eq!(limits.timeout_seconds, Some(600));
}

#[test]
fn test_agent_execution_limits_default_matches_documented_values() {
    let d = AgentExecutionLimits::default();
    assert_eq!(d.max_turns, Some(100));
    assert_eq!(d.max_budget_usd, Some(0.50));
    assert_eq!(d.timeout_seconds, Some(900));
}

#[test]
fn test_omp_billing_error_display_prefixes_billing() {
    let e = OmpBillingError {
        reason: "provider rate-limited (HTTP 429)".to_string(),
        partial_stats: OmpSessionStats::default(),
    };
    assert_eq!(e.to_string(), "billing: provider rate-limited (HTTP 429)");
    let boxed: Box<dyn std::error::Error> = Box::new(e);
    assert!(boxed.to_string().starts_with("billing:"));
}

#[test]
fn test_classify_billing_error_structured_variants() {
    use super::classify_billing_error as c;
    assert!(c(r#"{"error":{"code":429}}"#)
        .unwrap()
        .reason()
        .contains("429"));
    assert!(c(r#"{"error":"payment_required"}"#)
        .unwrap()
        .reason()
        .contains("402"));
    assert!(c(r#"{"error":"insufficient_credit"}"#)
        .unwrap()
        .reason()
        .contains("402"));
    assert!(c(r#"{"message":"payment required"}"#)
        .unwrap()
        .reason()
        .contains("402"));
    assert!(c(r#"{"message":"credit exhausted"}"#)
        .unwrap()
        .reason()
        .contains("402"));
    assert!(c(r#"{"message":"out of credit"}"#)
        .unwrap()
        .reason()
        .contains("402"));
    assert!(c(r#"{"message":"rate limit exceeded"}"#)
        .unwrap()
        .reason()
        .contains("429"));
    assert!(c(r#"{"message":"too many requests"}"#)
        .unwrap()
        .reason()
        .contains("429"));
    assert!(c(r#"{"message":"unauthorized api key"}"#)
        .unwrap()
        .reason()
        .contains("401"));
    assert!(c(r#"{"message":"unauthorized token"}"#)
        .unwrap()
        .reason()
        .contains("401"));
    assert!(c("status: 401 bad token").unwrap().reason().contains("401"));
    assert!(c("unauthorized token supplied")
        .unwrap()
        .reason()
        .contains("401"));
    assert!(c("status 402").unwrap().reason().contains("402"));
    assert!(c("HTTP/2 429").unwrap().reason().contains("429"));
    // Messages that merely mention numbers stay untouched.
    assert!(c(r#"{"message":"done, 401 tests passed"}"#).is_none());
    assert!(c(r#"{"message":""}"#).is_none());
}
