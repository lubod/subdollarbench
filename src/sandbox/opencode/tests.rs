use super::*;

fn ev(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap()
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

fn r79_temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "r79-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn r79_walk(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p);
            }
        }
    }
    out
}

/// R79 F1: the container mounts the per-run opencode dirs, never the
/// host's `~/.config/opencode` or `~/.local/share/opencode`.
#[test]
fn r79_f1_no_host_opencode_mount() {
    let base = r79_temp_dir("mount");
    let workdir = base.join("workspace");
    std::fs::create_dir_all(&workdir).unwrap();
    let args = OpenCodeRunner::opencode_mount_args(&workdir);
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/ubuntu".to_string());
    let host_cfg = PathBuf::from(&home).join(".config/opencode");
    let host_data = PathBuf::from(&home).join(".local/share/opencode");
    let mut mounts = 0;
    for a in &args {
        if a.starts_with('-') {
            continue;
        }
        let host = PathBuf::from(a.split(':').next().unwrap_or(""));
        assert!(
            !host.starts_with(&host_cfg),
            "the host config dir is mounted: {a}"
        );
        assert!(
            !host.starts_with(&host_data),
            "the host data dir is mounted: {a}"
        );
        assert!(
            host.starts_with(&base),
            "an opencode mount is outside the run dir: {a}"
        );
        mounts += 1;
    }
    assert_eq!(mounts, 2, "the config and data mounts: {args:?}");
    let _ = std::fs::remove_dir_all(&base);
}

/// R79 F1: the per-run dirs are inside the run dir, hold no key, and are
/// removed when the run ends.
#[test]
fn r79_f1_run_dir_holds_no_key() {
    let base = r79_temp_dir("nokey");
    let workdir = base.join("workspace");
    std::fs::create_dir_all(&workdir).unwrap();
    let key = "sk-r79-sentinel-key";
    // R79-11: the runner's real key argument is the only place the key
    // appears; the mount args never carry it.
    let env = OpenCodeRunner::key_env_args(key);
    assert_eq!(
        env,
        vec!["-e".to_string(), format!("OPENROUTER_API_KEY={key}")],
        "the key's only docker-run argument"
    );
    let args = OpenCodeRunner::opencode_mount_args(&workdir);
    assert!(
        !args.iter().any(|a| a.contains(key)),
        "a mount arg carries the key: {args:?}"
    );
    {
        let dirs = RunDirs::new(&workdir);
        assert!(dirs.config.starts_with(&base), "config outside the run dir");
        assert!(dirs.data.starts_with(&base), "data outside the run dir");
        std::fs::write(workdir.join("main.go"), "package main\n").unwrap();
        for path in r79_walk(&base) {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            assert!(
                !text.contains(key),
                "the key reached a run-dir file: {}",
                path.display()
            );
        }
    }
    assert!(
        !base.join("opencode-config").exists() && !base.join("opencode-data").exists(),
        "the per-run opencode dirs survived the run"
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// R79 F1 (live, Docker): a sentinel in the host's opencode data dir is
/// not readable from the candidate's container through the per-run mount.
#[test]
fn r79_f1_host_sessions_invisible() {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/ubuntu".to_string());
    let host_data = PathBuf::from(&home).join(".local/share/opencode");
    std::fs::create_dir_all(&host_data).unwrap();
    let sentinel = host_data.join("sdb-r79-sentinel");
    std::fs::write(&sentinel, "host-session\n").unwrap();
    let base = r79_temp_dir("live");
    let workdir = base.join("workspace");
    std::fs::create_dir_all(&workdir).unwrap();
    let _dirs = OpenCodeRunner::prepare_run_dirs(&workdir);
    // The production mount args: on the old code these are the host dirs,
    // and the sentinel below is readable.
    let mut args: Vec<String> = vec![
        "run".to_string(),
        "--rm".to_string(),
        "--entrypoint".to_string(),
        "/bin/bash".to_string(),
    ];
    args.extend(OpenCodeRunner::opencode_mount_args(&workdir));
    args.push("subdollar-sandbox".to_string());
    args.push("-c".to_string());
    args.push("test ! -r /home/ubuntu/.local/share/opencode/sdb-r79-sentinel".to_string());
    let status = std::process::Command::new("docker").args(&args).status();
    let _ = std::fs::remove_file(&sentinel);
    let _ = std::fs::remove_dir_all(&base);
    assert!(
        status.map(|s| s.success()).unwrap_or(false),
        "the host's opencode session sentinel was readable from the container"
    );
}

/// R79 F3: the harness's opencode cost for the real 2026-11-11 probe
/// session (ling-3.1-flash, the ref-sql tool run) matches the snapshot
/// formula the bill is based on within 1.25x.
#[test]
fn r79_f3_opencode_cost_matches_bill() {
    // The probe's second step: input 125, cache read 5312, output 3,
    // reasoning 41; the opencode session recorded $5.9373e-05.
    let tokens = serde_json::json!({
        "input": 125,
        "output": 3,
        "reasoning": 41,
        "cache": {"read": 5312, "write": 0}
    });
    let mut stats = OmpSessionStats::default();
    let cost = OpenCodeRunner::add_step(&mut stats, &tokens, "inclusionai/ling-3.1-flash");
    let expected = crate::cost::ModelPricing::for_model("inclusionai/ling-3.1-flash")
        .compute_cost_with_cache_and_write(125, 5312, 44, 0)
        .total_cost_usd;
    assert!(
        (cost - expected).abs() < 1e-12,
        "harness {cost} vs snapshot {expected}"
    );
    let bill = 5.9373e-05;
    let ratio = bill / expected;
    assert!(
        (0.8..=1.25).contains(&ratio),
        "bill {bill} vs snapshot {expected}: {ratio}"
    );
    assert_eq!(stats.prompt_tokens, 125);
    assert_eq!(stats.cached_tokens, 5312);
    assert_eq!(stats.completion_tokens, 44);
}

/// R79 F2: the opencode harness's billing signals, read from the lines
/// the local stub made opencode print: the 402 trips at once, the
/// exhausted 429 is a fault (not a count), and the broken stream is not a
/// billing fault at all.
#[test]
fn r79_f2_opencode_billing_signals() {
    fn log_json(fixture: &str) -> String {
        fixture
            .lines()
            .find_map(|line| line.split_once("[LOG] ").map(|(_, json)| json.to_string()))
            .expect("the fixture has a [LOG] line")
    }
    for (name, fixture) in [
        (
            "402",
            include_str!("../../campaign/fixtures/health/opencode-402.txt"),
        ),
        (
            "exhausted 429",
            include_str!("../../campaign/fixtures/health/opencode-exhausted.txt"),
        ),
    ] {
        assert!(
            OpenCodeRunner::error_event_billing_reason(&log_json(fixture)).is_some(),
            "{name} must be a billing fault"
        );
    }
    assert_eq!(
        OpenCodeRunner::error_event_billing_reason(&log_json(include_str!(
            "../../campaign/fixtures/health/opencode-stream_error.txt"
        ))),
        None,
        "a broken stream is a tool error, not a billing fault"
    );
    let event = ev(r#"{"error":{"type":"provider.billing","message":"insufficient credits"}}"#);
    assert!(OpenCodeRunner::provider_auth_billing_reason(&event).is_some());
    let rate = ev(r#"{"error":{"type":"provider.rate-limit","status":429}}"#);
    assert!(OpenCodeRunner::is_rate_limit_event(&rate, ""));
}

/// R79-4: the per-trial config carries the snapshot provider pin (the
/// same endpoint the omp check sends), and none for an unpinned model.
#[test]
fn r79_f4_opencode_config_pins_the_provider() {
    let cfg: serde_json::Value = serde_json::from_str(&OpenCodeRunner::variant_config_json(
        "inclusionai/ling-3.1-flash",
    ))
    .unwrap();
    assert_eq!(
        cfg["providers"]["openrouter"]["models"]["inclusionai/ling-3.1-flash"]["body"]["provider"]
            ["only"][0],
        "novita"
    );
    assert_eq!(
        cfg["providers"]["openrouter"]["models"]["inclusionai/ling-3.1-flash"]["body"]["provider"]
            ["order"][0],
        "novita"
    );
    assert!(
        cfg["providers"]["openrouter"]["body"].is_null(),
        "the pin must not be provider-wide (it would pin the title model): {cfg}"
    );
    let none: serde_json::Value = serde_json::from_str(&OpenCodeRunner::variant_config_json(
        "google/gemini-2.5-flash",
    ))
    .unwrap();
    assert!(
        none["providers"]["openrouter"]["models"]["google/gemini-2.5-flash"]["body"].is_null(),
        "an unpinned model must carry no provider body: {none}"
    );
}

fn all_live_tasks() -> Vec<crate::config::TaskType> {
    use crate::config::TaskType;
    vec![TaskType::Sql]
}

#[test]
fn r105_g5_agents_md_port_matches_the_brief() {
    // End-to-end through the real writer (tempdir, never the candidate
    // tree): every task, every worker. Catches the live incident where
    // AGENTS.md said 8091 while the brief said the worker port.
    for task in all_live_tasks() {
        let base = task.default_port();
        for worker in 1u8..=7 {
            let dir = std::env::temp_dir().join(format!(
                "agents_md_{}_{}_{}",
                std::process::id(),
                task,
                worker
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            // R105 G5: the real caller's inputs, templated once.
            let (port, test_cmd, snippet) =
                OpenCodeRunner::agents_md_inputs(Some(task), "", worker);
            let off = crate::web::server::worker_port(base, worker);
            assert_eq!(port, off, "task {task}, worker {worker}");
            OpenCodeRunner::write_agents_md(task, &dir, &snippet, port, &test_cmd, "high");
            let content = std::fs::read_to_string(dir.join("AGENTS.md")).unwrap();
            let off = off.to_string();
            assert!(
                content.contains(&off),
                "worker port {off} missing (task {task}, worker {worker})"
            );
            // The brief carries the same worker port.
            let brief = include_str!("../../prompts/opencode_effective.md")
                .replace("{{PROMPT}}", "")
                .replace("{{GUIDANCE}}", &snippet)
                .replace("{{PORT}}", &off)
                .replace("{{TEST}}", &test_cmd)
                .replace("{{EFFORT_NOTE}}", "");
            assert!(
                brief.contains(&off),
                "brief port {off} missing (task {task}, worker {worker})"
            );
            assert_agents_ports_clean(&content, base, &task.to_string(), worker);
            for banned in ["150 words", "sdb-redis", "redis-server"] {
                assert!(
                    !content.contains(banned),
                    "prompt still contains {banned:?} (task {task})"
                );
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

#[test]
fn test_cap_line_never_splits_utf8() {
    // CJK + emoji straddling the cut point must not panic the thread.
    let s = "a".repeat(1498) + "你好🌍";
    let out = OpenCodeRunner::cap_line(&s);
    assert!(out.ends_with("…[truncated]"));
    assert!(out.len() <= 1500 + "…[truncated]".len());
    // Short strings pass through untouched.
    assert_eq!(OpenCodeRunner::cap_line("hi"), "hi");
}

#[test]
fn test_openrouter_only_guard() {
    assert_eq!(
        OpenCodeRunner::resolve_model_id("openrouter/inclusionai/ling-3.1-flash").unwrap(),
        "openrouter/inclusionai/ling-3.1-flash"
    );
    for bad in [
        "opencode/ling-3.1-flash-free",
        "anthropic/claude-x",
        "",
        "  ",
    ] {
        let err = OpenCodeRunner::resolve_model_id(bad)
            .unwrap_err()
            .to_string();
        assert!(err.contains("OpenRouter-only"), "unexpected: {err}");
    }
}

#[test]
fn test_snapshot_stats_carries_turns_to_steps_taken() {
    // Regression: 171/171 OpenCode manifests recorded turns: 0 because
    // the step_start counter never reached the returned stats (OMP sets
    // the field, so the defect was harness-correlated, not data).
    let stats = std::sync::Mutex::new(OmpSessionStats::default());
    let turns = std::sync::atomic::AtomicU32::new(0);
    assert_eq!(
        OpenCodeRunner::snapshot_stats(&stats, &turns, None).steps_taken,
        0
    );
    turns.fetch_add(1, Ordering::SeqCst);
    turns.fetch_add(1, Ordering::SeqCst);
    let st = OpenCodeRunner::snapshot_stats(&stats, &turns, Some("#max".to_string()));
    assert_eq!(
        st.steps_taken, 2,
        "reader-thread turns must reach the manifest"
    );
    assert_eq!(
        st.effort_effective.as_deref(),
        Some("#max"),
        "effective effort must ride the same snapshot"
    );
}

#[test]
fn test_resolve_effort_effective_labels_what_ran() {
    use OpenCodeRunner as R;
    assert_eq!(
        R::resolve_effort_effective(&Some("max".to_string()), false),
        "#max"
    );
    assert_eq!(
        R::resolve_effort_effective(&Some("high".to_string()), false),
        "#high"
    );
    // Fallback or unmapped levels: prose-only, honestly labeled.
    assert_eq!(
        R::resolve_effort_effective(&Some("max".to_string()), true),
        "prose-only"
    );
    assert_eq!(R::resolve_effort_effective(&None, true), "prose-only");
    assert_eq!(R::resolve_effort_effective(&None, false), "prose-only");
}

#[test]
fn test_variant_for_effort_maps_wave_vocabulary() {
    // low/high/max (+ the high aliases) and, since R119 E1, medium and
    // xhigh get machine variants; anything else stays prose-only rather
    // than risking unknown-variant failures on untested levels.
    for (eff, want) in [
        ("low", Some("low")),
        ("medium", Some("medium")),
        ("high", Some("high")),
        ("xhigh", Some("xhigh")),
        ("max", Some("max")),
        ("HIGH", Some("high")),
        ("  max  ", Some("max")),
        ("", Some("high")),
        ("default", Some("high")),
        ("auto", Some("high")),
    ] {
        assert_eq!(
            OpenCodeRunner::variant_for_effort(eff).as_deref(),
            want,
            "effort {eff:?}"
        );
    }
    for eff in ["minimal", "off", "ultra"] {
        assert_eq!(
            OpenCodeRunner::variant_for_effort(eff),
            None,
            "effort {eff:?} must stay prose-only"
        );
    }
}

#[test]
fn test_variant_config_defines_machine_effort() {
    let cfg: serde_json::Value = serde_json::from_str(&OpenCodeRunner::variant_config_json(
        "inclusionai/ling-3.1-flash",
    ))
    .unwrap();
    // Slashes in model ids defeat naive JSON pointers; index directly.
    let arr = cfg["providers"]["openrouter"]["models"]["inclusionai/ling-3.1-flash"]["variants"]
        .as_array()
        .expect("five effort variants");
    assert_eq!(arr.len(), 5);
    for (id, effort) in [
        ("low", "low"),
        ("medium", "medium"),
        ("high", "high"),
        ("xhigh", "xhigh"),
        ("max", "max"),
    ] {
        let v = arr.iter().find(|v| v["id"] == id).expect("variant {id}");
        assert_eq!(
            v["settings"]["reasoning"]["effort"], effort,
            "variant {id} must set native reasoning effort"
        );
    }
}

/// R119 E1: medium and xhigh are variants; the three older variants keep
/// their place (first three) and their settings byte for byte, so a
/// low/high/max cell sends what it sent before.
#[test]
fn r119_e1_medium_xhigh_variants() {
    let cfg: serde_json::Value =
        serde_json::from_str(&OpenCodeRunner::variant_config_json("qwen/qwen4-35b-a3b")).unwrap();
    let arr = cfg["providers"]["openrouter"]["models"]["qwen/qwen4-35b-a3b"]["variants"]
        .as_array()
        .expect("variants");
    let ids: Vec<&str> = arr.iter().map(|v| v["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["low", "high", "max", "medium", "xhigh"]);
    for (i, id) in ["low", "high", "max"].iter().enumerate() {
        assert_eq!(
            arr[i].to_string(),
            format!(r#"{{"id":"{id}","settings":{{"reasoning":{{"effort":"{id}"}}}}}}"#),
            "variant {id} changed"
        );
    }
    for id in ["medium", "xhigh"] {
        assert_eq!(OpenCodeRunner::variant_for_effort(id).as_deref(), Some(id));
        let v = arr.iter().find(|v| v["id"] == id).unwrap();
        assert_eq!(v["settings"]["reasoning"]["effort"], id);
    }
    assert_eq!(OpenCodeRunner::variant_for_effort("minimal"), None);
}

#[test]
fn test_variant_unavailable_event_matches_only_that_shape() {
    // Exact shape captured from a live probe: instant, zero-spend,
    // retryable prose-only.
    let e = ev(
        r#"{"type":"error","timestamp":1791556519670,"sessionID":"ses_x","error":{"type":"provider.no-route","message":"Variant unavailable for openrouter/inclusionai/ling-3.1-flash: max"}}"#,
    );
    assert!(OpenCodeRunner::is_variant_unavailable_event(&e));
    // Rate-limit, billing, and ordinary events must keep their paths.
    let r = ev(r#"{"type":"error","error":{"type":"provider.rate-limit","status":429}}"#);
    assert!(!OpenCodeRunner::is_variant_unavailable_event(&r));
    let b = ev(r#"{"error":{"code":402,"message":"Payment Required"}}"#);
    assert!(!OpenCodeRunner::is_variant_unavailable_event(&b));
    let t = ev(r#"{"type":"text","part":{"type":"text","text":"hi"}}"#);
    assert!(!OpenCodeRunner::is_variant_unavailable_event(&t));
    assert!(!OpenCodeRunner::is_variant_unavailable_event(
        &serde_json::Value::Null
    ));
}

/// Round-13 ops: a provider auth/billing event names itself — a stale
/// key surfaced as "exited with no further detail" and burned a cell.
#[test]
fn test_provider_auth_billing_event_names_itself() {
    let auth = ev(
        r#"{"type":"error","timestamp":1792326227450,"sessionID":"ses_x","error":{"type":"provider.auth","message":"User not found.","status":401,"response":{"body":"{\"error\":{\"message\":\"User not found.\",\"code\":401}}"}}}"#,
    );
    let reason = OpenCodeRunner::provider_auth_billing_reason(&auth).expect("auth reason");
    assert!(reason.contains("User not found."), "{reason}");
    assert!(reason.contains("API key"), "{reason}");
    // Other event classes keep their own paths.
    let r = ev(r#"{"type":"error","error":{"type":"provider.rate-limit","status":429}}"#);
    assert!(OpenCodeRunner::provider_auth_billing_reason(&r).is_none());
    let t = ev(r#"{"type":"text","part":{"type":"text","text":"hi"}}"#);
    assert!(OpenCodeRunner::provider_auth_billing_reason(&t).is_none());
}

#[test]
fn test_should_recover_cutoff_needs_all_three_signals() {
    use OpenCodeRunner as R;
    // The measured shape: clean exit, 0 tools, empty workspace.
    assert!(R::should_recover_cutoff(true, false, 0, 0, true));
    // Second recovery allowed (cap is 2)...
    assert!(R::should_recover_cutoff(true, false, 0, 1, true));
    // ...third strike accepted as genuine failure.
    assert!(!R::should_recover_cutoff(true, false, 0, 2, true));
    // Acted or produced files: never recover, however it exited.
    assert!(!R::should_recover_cutoff(true, false, 1, 0, true));
    assert!(!R::should_recover_cutoff(true, false, 0, 0, false));
    // Non-clean exits keep their own paths (timeout/rate-limit arms).
    assert!(!R::should_recover_cutoff(false, false, 0, 0, true));
    assert!(!R::should_recover_cutoff(true, true, 0, 0, true));
}

#[test]
fn test_workspace_has_content_ignores_our_agents_md() {
    let dir = std::env::temp_dir().join(format!("ws_content_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert!(!OpenCodeRunner::workspace_has_content(&dir));
    std::fs::write(dir.join("AGENTS.md"), "ours").unwrap();
    assert!(
        !OpenCodeRunner::workspace_has_content(&dir),
        "our pre-launch file must not count"
    );
    std::fs::write(dir.join("notes.txt"), "agent wrote this").unwrap();
    assert!(OpenCodeRunner::workspace_has_content(&dir));
    let _ = std::fs::remove_dir_all(&dir);

    let dir2 = std::env::temp_dir().join(format!("ws_entry_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir2);
    std::fs::create_dir_all(&dir2).unwrap();
    std::fs::write(dir2.join("start.sh"), "#!/bin/sh").unwrap();
    assert!(OpenCodeRunner::workspace_has_content(&dir2));
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn test_cutoff_nudge_is_tool_first_and_names_port() {
    let n = OpenCodeRunner::cutoff_nudge(crate::config::TaskType::Sql, 8090);
    assert!(n.contains("8090"), "must restate the action contract");
    assert!(n.contains("`write`"), "must name tools, not plans");
    assert!(
        n.len() < 600,
        "nudge must be short — it rides every recovery attempt"
    );
}

#[test]
fn test_rate_limit_detector() {
    // Real 429 shape from the Novita shared pool.
    let e = ev(r#"{"type":"error","error":{"type":"provider.rate-limit","status":429}}"#);
    assert!(OpenCodeRunner::is_rate_limit_event(&e, ""));
    // Bare digits never match: token counts, toolCallIds, line numbers.
    let t = ev(r#"{"tokens":{"input":5390,"output":429}}"#);
    assert!(!OpenCodeRunner::is_rate_limit_event(&t, ""));
    // Billing/auth never match here (separate wave-pause path).
    let b = ev(r#"{"error":{"code":402,"message":"Payment Required"}}"#);
    assert!(!OpenCodeRunner::is_rate_limit_event(&b, ""));
    let a = ev(r#"{"error":{"code":401,"message":"unauthorized key"}}"#);
    assert!(!OpenCodeRunner::is_rate_limit_event(&a, ""));
    // Raw-text phrases match; bare digits do not.
    assert!(OpenCodeRunner::is_rate_limit_event(
        &serde_json::Value::Null,
        "provider rate-limited, retry shortly"
    ));
    assert!(!OpenCodeRunner::is_rate_limit_event(
        &serde_json::Value::Null,
        "output 429 tokens used"
    ));
}

/// A throttled no-op is a provider fault, never a model verdict. The
/// condition must stay narrow: any real model output (tokens or tool
/// calls) disqualifies it, and a clean session without a rate-limit
/// stays a normal (model-failure) shape — the cutoff-recovery path
/// owns that case.
#[test]
fn test_throttled_noop_classification() {
    // The live nemotron shape: 429 wall, 0 tokens, 0 tools.
    assert!(OpenCodeRunner::is_throttled_noop(true, 0, 0));
    // Any model interaction is real work — never reclassified.
    assert!(!OpenCodeRunner::is_throttled_noop(true, 1, 0));
    assert!(!OpenCodeRunner::is_throttled_noop(true, 0, 1));
    assert!(!OpenCodeRunner::is_throttled_noop(true, 5000, 3));
    // No rate-limit signal: a genuinely empty session is the
    // cutoff-recovery arm's case, not billing.
    assert!(!OpenCodeRunner::is_throttled_noop(false, 0, 0));
}

/// R24-3: an event with only cache-write tokens is priced, not free.
#[test]
fn r24_r3_a_cache_write_only_event_costs_more_than_zero() {
    let mut st = OmpSessionStats::default();
    let tokens = ev(r#"{"cache":{"write":1000}}"#);
    let cost = OpenCodeRunner::add_step(&mut st, &tokens, "anthropic/claude-haiku-5.5");
    assert!(cost > 0.0, "cache-write-only event cost {cost}");
    assert_eq!(st.cache_write_tokens, 1000);
}

#[test]
fn test_add_step_maps_usage_losslessly() {
    let mut st = OmpSessionStats::default();
    let tokens = ev(r#"{"input":100,"output":20,"reasoning":5,"cache":{"read":7}}"#);
    OpenCodeRunner::add_step(&mut st, &tokens, "test-model");
    assert_eq!(st.prompt_tokens, 100);
    assert_eq!(
        st.completion_tokens, 25,
        "output+reasoning bills as completion"
    );
    assert_eq!(st.cached_tokens, 7);
    assert_eq!(st.total_tokens, 125);
    // Missing/odd fields degrade to zero, never panic.
    OpenCodeRunner::add_step(&mut st, &serde_json::Value::Null, "test-model");
    OpenCodeRunner::add_step(
        &mut st,
        &ev(r#"{"input":"nope","output":-3}"#),
        "test-model",
    );
    assert_eq!(st.prompt_tokens, 100);
    assert_eq!(st.completion_tokens, 25);
    assert_eq!(st.cached_tokens, 7);
    assert_eq!(st.total_tokens, 125);
    // cache as a scalar / missing object is tolerated.
    let mut st2 = OmpSessionStats::default();
    OpenCodeRunner::add_step(&mut st2, &ev(r#"{"input":4,"cache":3}"#), "test-model");
    assert_eq!(st2.prompt_tokens, 4);
    assert_eq!(st2.cached_tokens, 0);
}

/// R84 F1: a canned opencode `session_v2` row with the given buckets.
fn r84_make_db(
    path: &std::path::Path,
    input: i64,
    output: i64,
    reasoning: i64,
    cached: i64,
    write: i64,
) {
    let con = rusqlite::Connection::open(path).unwrap();
    con.execute(
        "create table session_v2(id text primary key, model text, cost real, \
         tokens_input integer, tokens_output integer, tokens_reasoning integer, \
         tokens_cache_read integer, tokens_cache_write integer, idle_outcome text, \
         time_created integer)",
        [],
    )
    .unwrap();
    con.execute(
        "insert into session_v2 values (?,?,?,?,?,?,?,?,?,?)",
        rusqlite::params![
            "ses_r84",
            "openai/gpt-6-luna",
            0.0,
            input,
            output,
            reasoning,
            cached,
            write,
            "succeeded",
            1
        ],
    )
    .unwrap();
}

/// R84 F1: the db holds the step events' tokens plus the end-of-run
/// summary call's. The reconcile prices the difference from the same
/// snapshot, so the run's cost is the snapshot price of every call, and
/// the `[COST] reconciled` line names it.
#[test]
fn r84_f1_cost_counts_the_summary_call() {
    let dir = r79_temp_dir("r84-f1");
    let db = dir.join("opencode.db");
    r84_make_db(&db, 150, 30, 7, 10, 0);
    // The canned step event: 100 fresh, 20 output, 5 reasoning, 7 cached.
    let tokens = ev(r#"{"input":100,"output":20,"reasoning":5,"cache":{"read":7}}"#);
    let mut stats = OmpSessionStats::default();
    OpenCodeRunner::add_step(&mut stats, &tokens, "openai/gpt-6-luna");
    let before = stats.cost_usd;
    let mut logs = Vec::new();
    OpenCodeRunner::reconcile_db_usage(&db, &mut stats, "openai/gpt-6-luna", &mut |l| logs.push(l));
    let expected = crate::cost::ModelPricing::for_model("openai/gpt-6-luna")
        .compute_cost_with_cache_and_write(150, 10, 37, 0)
        .total_cost_usd;
    assert!(
        (stats.cost_usd - expected).abs() < 1e-12,
        "run cost {} vs all calls {expected}",
        stats.cost_usd
    );
    assert!(stats.cost_usd > before, "the summary call must add cost");
    assert_eq!(stats.prompt_tokens, 150);
    assert_eq!(stats.completion_tokens, 37);
    assert_eq!(stats.cached_tokens, 10);
    assert_eq!(stats.total_tokens, 187);
    assert!(
        logs.iter()
            .any(|l| l
                == "[COST] reconciled: +62 tokens, +$0.00001103 (calls the events didn't report)"),
        "{logs:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// R160 M1: the live spend adds up every session of the run; a db that is
/// missing, locked by a writer or not a database gives none, at once.
#[test]
fn r160_m1_the_live_spend_counts_every_session() {
    let dir = r79_temp_dir("r160-m1");
    let (db, model) = (dir.join("opencode.db"), "openai/gpt-6-luna");
    let cost = |db: &std::path::Path| OpenCodeRunner::db_cost(db, model);
    assert_eq!(cost(&db), None);
    r84_make_db(&db, 150, 30, 7, 10, 0);
    let con = rusqlite::Connection::open(&db).unwrap();
    con.pragma_update(None, "journal_mode", "wal").unwrap();
    let price = |fresh, cached, completion| {
        crate::cost::ModelPricing::for_model(model)
            .compute_cost_with_cache_and_write(fresh, cached, completion, 0)
            .total_cost_usd
    };
    assert_eq!(cost(&db), Some(price(150, 10, 37)));
    // The helper's row, while opencode has the db open.
    con.execute(
        "insert into session_v2 values ('ses_helper', 'm', 0, 5000, 400, 100, 900, 0, null, 2)",
        [],
    )
    .unwrap();
    assert_eq!(cost(&db), Some(price(5150, 910, 537)));
    con.pragma_update(None, "journal_mode", "delete").unwrap();
    con.execute_batch("begin exclusive").unwrap();
    let t = std::time::Instant::now();
    assert_eq!(cost(&db), None);
    assert!(t.elapsed() < std::time::Duration::from_secs(2));
    let odd = dir.join("odd.db");
    std::fs::write(&odd, "not a database").unwrap();
    assert_eq!(cost(&odd), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// R84 F1: equal totals add nothing; a missing db leaves the events and
/// says why; a db with fewer tokens never lowers the events' count.
#[test]
fn r84_f1_reconcile_edges() {
    let dir = r79_temp_dir("r84-f1-edges");
    let tokens = ev(r#"{"input":100,"output":20,"reasoning":5,"cache":{"read":7}}"#);
    let mut stats = OmpSessionStats::default();
    OpenCodeRunner::add_step(&mut stats, &tokens, "openai/gpt-6-luna");
    let before = stats.cost_usd;
    let equal = dir.join("equal.db");
    r84_make_db(&equal, 100, 20, 5, 7, 0);
    let mut logs = Vec::new();
    OpenCodeRunner::reconcile_db_usage(&equal, &mut stats, "openai/gpt-6-luna", &mut |l| {
        logs.push(l)
    });
    assert_eq!(stats.cost_usd, before, "equal totals must add nothing");
    assert!(logs.is_empty(), "{logs:?}");
    let mut logs = Vec::new();
    OpenCodeRunner::reconcile_db_usage(
        &dir.join("missing.db"),
        &mut stats,
        "openai/gpt-6-luna",
        &mut |l| logs.push(l),
    );
    assert_eq!(stats.cost_usd, before, "a missing db must leave the events");
    assert!(
        logs.iter().any(|l| l.contains("reconcile skipped")),
        "{logs:?}"
    );
    let lower = dir.join("lower.db");
    r84_make_db(&lower, 10, 2, 1, 1, 0);
    let mut logs = Vec::new();
    OpenCodeRunner::reconcile_db_usage(&lower, &mut stats, "openai/gpt-6-luna", &mut |l| {
        logs.push(l)
    });
    assert_eq!(stats.cost_usd, before, "the db must never lower the events");
    assert_eq!(stats.prompt_tokens, 100);
    assert!(
        logs.iter()
            .any(|l| l.contains("the step events show more tokens")),
        "{logs:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// R84 F2: the key for the paid probe: the environment, or the
/// `OPENROUTER_API_KEY=` line of `SDB_ENV_FILE` (never printed).
fn r84_api_key() -> Option<String> {
    // The .env file wins: a stale shell key can be inference-only (the
    // same reason the model check prefers it).
    let path = std::env::var("SDB_ENV_FILE")
        .unwrap_or_else(|_| "/home/ubuntu/subdollarbench/.env".to_string());
    if let Ok(text) = std::fs::read_to_string(path) {
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("OPENROUTER_API_KEY=") {
                let v = v.trim().trim_matches('"').trim_matches('\'');
                if !v.is_empty() {
                    return Some(v.to_string());
                }
            }
        }
    }
    std::env::var("OPENROUTER_API_KEY")
        .ok()
        .filter(|k| !k.is_empty())
}

/// R84 F2: one short opencode run through the runner itself (not the
/// model check), with the logging proxy in front of OpenRouter. The
/// runner's reconciled `cost_usd` must equal the proxy's calls' cost to
/// the eighth decimal. Paid: `#[ignore]`, run manually with
/// `SDB_ENV_FILE=... cargo test r84_f2 -- --ignored --nocapture`.
#[test]
#[ignore = "paid probe: real OpenRouter calls; set SDB_ENV_FILE or OPENROUTER_API_KEY"]
fn r84_f2_probe_openrouter_once() {
    let Some(key) = r84_api_key() else {
        eprintln!("[r84-f2] no OPENROUTER_API_KEY / SDB_ENV_FILE; skipped");
        return;
    };
    let base = r79_temp_dir("r84-f2");
    let ws = base.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let log = base.join("proxy.jsonl");
    let port = r82_free_port();
    let proxy = std::process::Command::new("python3")
        .arg(crate::config::get_repo_root().join("scripts/opencode-proxy.py"))
        .arg(port.to_string())
        .arg(&log)
        .spawn()
        .expect("start the logging proxy");
    let _proxy = R82Stub(proxy);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    std::env::set_var(
        "SDB_OPENCODE_BASE_URL",
        format!("http://127.0.0.1:{port}/api/v1"),
    );
    let logs = Arc::new(std::sync::Mutex::new(Vec::new()));
    let logs_c = logs.clone();
    let res = <OpenCodeRunner as crate::sandbox::AgentRunner>::run_agent_with_logger(
        AgentRunSpec {
            model: "openrouter/openai/gpt-6-luna",
            prompt:
                "Use the shell tool once: run `echo probe-forty-two`. Then reply with the output.",
            workdir: &ws,
            api_key: Some(&key),
            limits: crate::sandbox::agent::AgentExecutionLimits {
                max_turns: Some(3),
                max_budget_usd: Some(0.05),
                max_effective_usd: None,
                timeout_seconds: Some(180),
            },
            effort: Some("high"),
            network: Some("host"),
            task: None,
            run_id: Some("r84-f2-probe"),
            cancel_flag: None,
            worker: 0,
        },
        move |line| logs_c.lock().unwrap().push(line),
    );
    std::env::remove_var("SDB_OPENCODE_BASE_URL");
    let st = match res {
        Ok(st) => st,
        Err(e) => {
            for l in logs.lock().unwrap().iter() {
                eprintln!("[r84-f2] log {l}");
            }
            panic!("the paid probe run: {e}");
        }
    };
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    let mut calls = Vec::new();
    let mut proxy_cost = 0.0f64;
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if let Some(c) = v.get("cost").and_then(|c| c.as_f64()) {
            proxy_cost += c;
        }
        calls.push(v);
    }
    let logs = logs.lock().unwrap().clone();
    for c in &calls {
        println!("[r84-f2] call {}", serde_json::to_string(c).unwrap());
    }
    for l in logs
        .iter()
        .filter(|l| l.contains("[COST]") || l.contains("[TELEMETRY]"))
    {
        println!("[r84-f2] log {l}");
    }
    println!("[r84-f2] proxy cost sum = {proxy_cost:.10}");
    println!("[r84-f2] runner cost_usd = {:.10}", st.cost_usd);
    assert!(!calls.is_empty(), "the proxy saw no call");
    assert!(
        (st.cost_usd - proxy_cost).abs() < 1e-8,
        "runner {} vs proxy {proxy_cost}",
        st.cost_usd
    );
    assert!(
        logs.iter().any(|l| l.contains("[COST] reconciled")),
        "no [COST] reconciled line: {logs:?}"
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// R85 F1: the stub, isolation and paid tests set process-global env
/// vars and a real run network; they run one at a time. The fake-docker
/// driver takes the same lock so its child never inherits a test's env.
static R85_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// R100-8: one test's panic must not poison every later env test.
fn r85_env_lock() -> std::sync::MutexGuard<'static, ()> {
    R85_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// R85 F1: the host bridge address the sidecar reaches the stub on; the
/// agent's `--internal` run network never can.
fn r85_bridge_ip() -> String {
    let out = std::process::Command::new("docker")
        .args([
            "network",
            "inspect",
            "bridge",
            "-f",
            "{{(index .IPAM.Config 0).Gateway}}",
        ])
        .output()
        .expect("docker network inspect bridge");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// R85 F1: a real cell-shaped run: the run network (`--internal`, as a
/// cell's is with the egress filter on), the egress/billing sidecar, the
/// stub on the host bridge, and the runner pointed at the run network.
fn r85_run_with_stub(
    base: &std::path::Path,
    case: &str,
    prompt: &str,
) -> (
    Result<OmpSessionStats>,
    Vec<String>,
    std::path::PathBuf,
    crate::sandbox::docker::SandboxManager,
) {
    r85_run_with_stub_limits(
        base,
        case,
        prompt,
        crate::sandbox::agent::AgentExecutionLimits {
            max_turns: Some(3),
            max_budget_usd: Some(0.05),
            max_effective_usd: None,
            timeout_seconds: Some(120),
        },
        None,
    )
}

/// R90 M4: the same real-cell run with the caller's limits (the in-flight
/// billing test ends the session while the stub's call is still open).
fn r85_run_with_stub_limits(
    base: &std::path::Path,
    case: &str,
    prompt: &str,
    limits: crate::sandbox::agent::AgentExecutionLimits,
    cancel: Option<Arc<AtomicBool>>,
) -> (
    Result<OmpSessionStats>,
    Vec<String>,
    std::path::PathBuf,
    crate::sandbox::docker::SandboxManager,
) {
    let id = format!(
        "r85-f1-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let mgr = crate::sandbox::docker::SandboxManager::with_id(&id);
    std::env::set_var("SDB_EGRESS_FILTER", "1");
    mgr.ensure_network().expect("the run network");
    let log = base.join("requests.jsonl");
    let (_stub, port) = r82_start_stub(case, &log);
    let bridge = r85_bridge_ip();
    std::env::set_var("SDB_OPENCODE_UPSTREAM", format!("http://{bridge}:{port}"));
    std::env::remove_var("SDB_OPENCODE_BASE_URL");
    let ws = base.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let run_id = id.clone();
    let net = mgr.network_name();
    let logs = Arc::new(std::sync::Mutex::new(Vec::new()));
    let logs_c = logs.clone();
    let res = <OpenCodeRunner as crate::sandbox::AgentRunner>::run_agent_with_logger(
        AgentRunSpec {
            model: "openrouter/openai/gpt-6-luna",
            prompt,
            workdir: &ws,
            api_key: Some("sk-covtest"),
            limits,
            effort: Some("high"),
            network: Some(&net),
            task: None,
            run_id: Some(&run_id),
            cancel_flag: cancel,
            worker: 0,
        },
        move |line| logs_c.lock().unwrap().push(line),
    );
    std::env::remove_var("SDB_OPENCODE_UPSTREAM");
    std::env::remove_var("SDB_EGRESS_FILTER");
    let logs = logs.lock().unwrap().clone();
    (res, logs, log, mgr)
}

/// R85 F1: the run's billed_usd is the sum of the stub's usage.cost over
/// every call, through the real run-network sidecar; billed.jsonl holds
/// the id, model and cost but never the key or the prompt.
#[test]
fn r85_f1_billed_from_the_calls() {
    let _env = r85_env_lock();
    let base = r79_temp_dir("r85-f1");
    let (res, logs, _stub_log, mgr) = r85_run_with_stub(
        &base,
        "tool",
        "Use the shell tool once: run `echo probe-forty-two`. Then reply with the output.",
    );
    let st = res.expect("the stub run must succeed");
    let billed_log = std::fs::read_to_string(base.join("billed.jsonl")).unwrap_or_default();
    let mut calls = 0u64;
    let mut sum = 0.0f64;
    for line in billed_log.lines() {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        calls += 1;
        sum += v.get("cost").and_then(|c| c.as_f64()).unwrap_or(0.0);
        assert!(
            v.get("id").and_then(|i| i.as_str()).is_some(),
            "a billed line has no id: {v}"
        );
        assert_eq!(
            v.get("model").and_then(|m| m.as_str()),
            Some("openai/gpt-6-luna"),
            "a billed line has the wrong model: {v}"
        );
    }
    assert!(calls >= 2, "the stub saw {calls} calls");
    assert!(
        (sum - calls as f64 * 0.001).abs() < 1e-12,
        "the billed lines sum to {sum}, want {}",
        calls as f64 * 0.001
    );
    assert!(
        (st.billed_usd - sum).abs() < 1e-12,
        "runner billed {} vs the stub's {sum}",
        st.billed_usd
    );
    assert!(
        !billed_log.contains("sk-covtest"),
        "billed.jsonl holds the key"
    );
    assert!(
        !billed_log.contains("probe-forty-two"),
        "billed.jsonl holds the prompt"
    );
    assert!(
        logs.iter()
            .any(|l| l.contains("[BILLED]") && l.contains("OpenRouter's charge")),
        "{logs:?}"
    );
    mgr.cleanup();
    let _ = std::fs::remove_dir_all(&base);
}

/// R90 M4: a session ended (its timeout) while the stub's slow call is
/// still open still bills that call: the runner waits for the sidecar's
/// in-flight record before it reads the bill.
#[test]
fn r90_m4_in_flight_call_is_billed() {
    let _env = r85_env_lock();
    let base = r79_temp_dir("r90-m4-inflight");
    let limits = crate::sandbox::agent::AgentExecutionLimits {
        max_turns: Some(3),
        max_budget_usd: Some(0.05),
        max_effective_usd: None,
        // The session ends long before the stub's slow call answers.
        timeout_seconds: Some(1),
    };
    std::env::set_var("SDB_STUB_SLOW_SECS", "12");
    // End the session once the sidecar has the call open: the marker
    // directory is the proxy's own account of an in-flight request.
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_run = cancel.clone();
    let base_run = base.clone();
    let handle = std::thread::spawn(move || {
        r85_run_with_stub_limits(&base_run, "slow", "the slow call", limits, Some(cancel_run))
    });
    let open = base.join("billed.jsonl.open");
    for _ in 0..150 {
        if std::fs::read_dir(&open)
            .map(|rd| rd.flatten().next().is_some())
            .unwrap_or(false)
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    let (res, logs, _stub_log, mgr) = handle.join().expect("the run thread");
    std::env::remove_var("SDB_STUB_SLOW_SECS");
    // A timed-out session is an error envelope, but its partial stats
    // carry the bill the wait recovered.
    let err = res.expect_err("a timed-out session is not a clean result");
    let exec = err
        .downcast_ref::<OmpExecutionError>()
        .expect("OmpExecutionError");
    let st = &exec.partial_stats;
    let billed_log = std::fs::read_to_string(base.join("billed.jsonl")).unwrap_or_default();
    assert_eq!(
        billed_log.lines().count(),
        1,
        "the in-flight call's record is missing: {billed_log:?}\n{logs:?}"
    );
    assert!(
        (st.billed_usd - 0.001).abs() < 1e-12,
        "the runner billed {} for the in-flight call, want 0.001: {logs:?}",
        st.billed_usd
    );
    // The helper itself: a record that lands while the marker is open is
    // billed only because wait_idle waited for it. (The real session above
    // shows the wiring; this part makes the wait itself discriminating.)
    let sim = base.join("sim");
    std::fs::create_dir_all(&sim).unwrap();
    let sim_log = sim.join("billed.jsonl");
    std::fs::write(&sim_log, "").unwrap();
    let sim_open = sim.join("billed.jsonl.open");
    std::fs::create_dir_all(&sim_open).unwrap();
    std::fs::write(sim_open.join("request-1"), "POST /api/v1/chat\n").unwrap();
    let proxy = BillingProxy {
        name: String::new(),
        log: sim_log.clone(),
        start_offset: 0,
        url: String::new(),
        stale: Vec::new(),
        _alive: None,
    };
    let writer = {
        let log = sim_log.clone();
        let open = sim_open.clone();
        std::thread::spawn(move || {
            use std::io::Write as _;
            std::thread::sleep(std::time::Duration::from_millis(400));
            std::fs::OpenOptions::new()
                .append(true)
                .open(&log)
                .unwrap()
                .write_all(b"{\"id\":\"sim\",\"cost\":0.001,\"status\":200}\n")
                .unwrap();
            std::fs::remove_file(open.join("request-1")).unwrap();
        })
    };
    let still = proxy.wait_idle(std::time::Duration::from_secs(5));
    // Read before joining the writer: only the wait makes the record
    // visible at this point.
    let sim_bill = proxy.read();
    writer.join().unwrap();
    assert!(
        still.is_empty(),
        "wait_idle gave up on an open call: {still:?}"
    );
    assert_eq!(sim_bill.calls, 1, "the waited-for record was not read");
    assert!(
        (sim_bill.cost - 0.001).abs() < 1e-12,
        "the waited-for record's cost is {}",
        sim_bill.cost
    );
    // The log line is best effort (the forwarder may drain after the
    // error envelope); the record and the billed total are the evidence.
    mgr.cleanup();
    let _ = std::fs::remove_dir_all(&base);
}

/// R88 F2: a failing Rust candidate for the two-round and two-stage
/// billing tests. It builds offline (no dependencies), passes the
/// `[LANG]`/start contract, and answers `OK 0` to every SQL line, so
/// stage 0 fails with stage results (the repair loop runs).
fn write_r88_failing_sql(dir: &std::path::Path) {
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"r88-server\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
         [[bin]]\nname = \"r88-server\"\npath = \"src/main.rs\"\n\n[dependencies]\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Cargo.lock"),
        "# This file is automatically @generated by Cargo.\n\
         # It is not intended for manual editing.\nversion = 4\n\n\
         [[package]]\nname = \"r88-server\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        r#"use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

fn main() {
    let mut port = 0u16;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--port" => {
                port = args.next().unwrap_or_default().parse().unwrap_or(0);
            }
            "--data" => {
                let _ = args.next();
            }
            _ => {}
        }
    }
    let listener = TcpListener::bind(("0.0.0.0", port)).expect("bind");
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        std::thread::spawn(move || {
            let Ok(reader) = stream.try_clone() else { return };
            let mut reader = BufReader::new(reader);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                let _ = stream.write_all(b"OK 0\n");
                line.clear();
            }
        });
    }
}
"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("start.sh"),
        "#!/bin/bash\nexec ./target/release/r88-server \"$@\"\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.join("start.sh"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
    }
}

/// R88 F2: a pipeline config for the billing tests. The workspace is
/// preserved (`continuity`), so a pre-seeded candidate survives the
/// stage; the stub is the upstream.
fn r88_pipeline_config(
    base: &std::path::Path,
    run_id: &str,
    stage: u32,
    feedback_rounds: u32,
) -> crate::pipeline::BenchmarkConfig {
    let prompt = base.join("prompt.md");
    if !prompt.exists() {
        std::fs::write(&prompt, "Fix the SQL server.\n").unwrap();
    }
    crate::pipeline::BenchmarkConfig {
        model: "openrouter/openai/gpt-6-luna".to_string(),
        task: crate::config::TaskType::Sql,
        effort: "low".to_string(),
        harness: crate::config::Harness::Opencode,
        max_turns: 3,
        budget_usd: 0.20,
        timeout_min: 5,
        api_key: Some("sk-covtest".to_string()),
        workdir: base.join("workspace"),
        eval_only: false,
        run_id: Some(run_id.to_string()),
        seed_run_id: None,
        save_results: false,
        review_model: None,
        // Tests use workers 8 and above (0-7 are the live cells' slots).
        worker: 8,
        feedback_rounds,
        campaign_stage: Some(crate::campaign::CampaignStageConfig {
            campaign: "r88-covtest".to_string(),
            cap_headroom_usd: None,
            stage,
            prompt_path: prompt,
            continuity: true,
            accepted_stages: vec![stage],
            lite_profile: Vec::new(),
            passed_lite: Vec::new(),
            passed_stages: Vec::new(),
            spec_md: Some("# SPEC.md\n".to_string()),
            preamble: None,
        }),
        baseline_rps: None,
        reference_fixture: false,
    }
}

/// R88 F2: the pipeline's outcome as the campaign's exec sees it.
fn r88_stage_outcome(out: crate::pipeline::PipelineOutput) -> crate::campaign::StageOutcome {
    let br = &out.benchmark_result;
    crate::campaign::StageOutcome {
        run_id: out.manifest.run_id.clone(),
        seed_run_id: None,
        passed: br.pass_rate >= 100.0 && !out.disqualified,
        pass_rate: br.pass_rate,
        passed_stages: br.passed_stages,
        total_stages: br.total_stages,
        stage_results: out.manifest.stages.clone(),
        effective_cost_usd: br.effective_cost_usd.unwrap_or(br.total_cost_usd),
        api_cost_usd: br.total_cost_usd,
        billed_usd: out.manifest.billed_usd.unwrap_or(0.0),
        turns: out.manifest.turns,
        duration_seconds: Some(out.manifest.duration_seconds),
        max_call_usd: out.max_call_usd,
        stop_reason: out.stop_reason.clone(),
        sandbox_image: out.manifest.sandbox_image.clone(),
        agent_failed: out.agent_failed,
        infra_error: out.infra_error,
        disqualified: out.disqualified,
        git_commit: None,
        git_stat: None,
        rounds: Vec::new(),
        failure: None,
        harness_fault: out.harness_fault.clone(),
        grading_wait_s: out.grading_wait_s,
        grading_total_s: out.grading_total_s,
    }
}

#[derive(Default)]
struct R88Logger(std::sync::Mutex<Vec<String>>);

impl crate::pipeline::PipelineLogger for R88Logger {
    fn log(&self, msg: &str) {
        self.0.lock().unwrap().push(msg.to_string());
    }
}

/// R88 F2: the bill's sum over the proxy's `billed.jsonl` lines.
fn r88_bill_sum(log: &std::path::Path) -> (u64, f64) {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let mut calls = 0u64;
    let mut sum = 0.0f64;
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        calls += 1;
        sum += v.get("cost").and_then(|c| c.as_f64()).unwrap_or(0.0);
    }
    (calls, sum)
}

/// R88 F2: the runner's `[BILLED] N call(s), $X` lines, one per session.
fn r88_billed_lines(logger: &R88Logger) -> Vec<(u64, f64)> {
    let lines = logger.0.lock().unwrap();
    let mut out = Vec::new();
    for line in lines.iter() {
        let Some(rest) = line.strip_prefix("[BILLED] ") else {
            continue;
        };
        let Some((calls, rest)) = rest.split_once(" call(s), $") else {
            continue;
        };
        let Ok(calls) = calls.trim().parse::<u64>() else {
            continue;
        };
        let cost: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        if let Ok(cost) = cost.parse::<f64>() {
            out.push((calls, cost));
        }
    }
    out
}

/// R88 F2: a stage's two rounds (initial + repair) each make stub calls
/// at a known cost; `billed_usd` is the sum of both rounds, and the log
/// keeps both sessions' records.
// The R85 env lock serializes the global SDB_* vars; this test runs
// on the current-thread runtime, so the guard never crosses a thread.
#[allow(clippy::await_holding_lock)]
#[tokio::test]
async fn r88_f2_billed_counts_every_round() {
    let _env = r85_env_lock();
    let base = r79_temp_dir("r88-f2-rounds");
    write_r88_failing_sql(&base.join("workspace"));
    let stub_log = base.join("requests.jsonl");
    let (_stub, port) = r82_start_stub("tool", &stub_log);
    let bridge = r85_bridge_ip();
    std::env::set_var("SDB_OPENCODE_UPSTREAM", format!("http://{bridge}:{port}"));
    std::env::set_var("SDB_EGRESS_FILTER", "1");
    let run_id = format!("r88-f2-rounds-{}", std::process::id());
    let config = r88_pipeline_config(&base, &run_id, 0, 1);
    let logger = Arc::new(R88Logger::default());
    let out = crate::pipeline::BenchmarkPipeline::execute(config, logger.clone(), None)
        .await
        .expect("the two-round pipeline run");
    std::env::remove_var("SDB_OPENCODE_UPSTREAM");
    std::env::remove_var("SDB_EGRESS_FILTER");
    let billed_lines = r88_billed_lines(&logger);
    assert_eq!(
        billed_lines.len(),
        2,
        "two rounds, two bills: {billed_lines:?}; the log:\n{}",
        logger.0.lock().unwrap().join("\n")
    );
    let lines_calls: u64 = billed_lines.iter().map(|(c, _)| *c).sum();
    let lines_sum: f64 = billed_lines.iter().map(|(_, s)| *s).sum();
    let billed = out.manifest.billed_usd.unwrap_or(0.0);
    assert!(
        (billed - lines_sum).abs() < 1e-9,
        "the stage billed {billed}, its two sessions billed {lines_sum}"
    );
    let (calls, sum) = r88_bill_sum(&base.join("billed.jsonl"));
    assert!(
        (sum - lines_sum).abs() < 1e-9,
        "the proxy log sums to {sum}, the two sessions billed {lines_sum}"
    );
    assert!(
        calls >= lines_calls,
        "the log keeps {calls} record(s) for {lines_calls} billed call(s)"
    );
    crate::sandbox::docker::SandboxManager::with_id(&run_id).cleanup();
    let _ = std::fs::remove_dir_all(&base);
}

/// R88 F2: a phase's `billed_usd` equals the sum of every record the
/// proxy wrote during the phase. Two stages, each one session through the
/// stub; the second stage's start must not delete the first's records.
// The R85 env lock serializes the global SDB_* vars; this test runs
// on the current-thread runtime, so the guard never crosses a thread.
#[allow(clippy::await_holding_lock)]
#[tokio::test]
async fn r88_f2_phase_bill_equals_the_proxy_log() {
    use crate::campaign::{run_campaign_phase, CampaignRunOptions, PhaseSpec, StageVariant};

    let _env = r85_env_lock();
    let base = r79_temp_dir("r88-f2-phase");
    write_r88_failing_sql(&base.join("workspace"));
    let stub_log = base.join("requests.jsonl");
    let (_stub, port) = r82_start_stub("tool", &stub_log);
    let bridge = r85_bridge_ip();
    std::env::set_var("SDB_OPENCODE_UPSTREAM", format!("http://{bridge}:{port}"));
    std::env::set_var("SDB_EGRESS_FILTER", "1");

    let stage = |id: u32| crate::campaign::StageSpec {
        id,
        kind: "feature".to_string(),
        title: format!("Ticket {id}"),
        prompt: format!("stages/{id}.md"),
        acceptance: crate::campaign::Acceptance {
            sql_stages: vec![id],
            ..Default::default()
        },
        budget_usd: 0.2,
        max_turns: 3,
        feedback_rounds: 0,
        tier: 1,
        needs: Vec::new(),
        lite: None,
    };
    let spec = crate::campaign::CampaignSpec {
        name: "r88-covtest".to_string(),
        version: 1,
        task: "sql".to_string(),
        ladder: crate::campaign::LadderMode::Continue,
        title: "r88".to_string(),
        description: String::new(),
        stages: vec![stage(0), stage(1)],
        phases: vec![PhaseSpec {
            id: 0,
            title: "phase".to_string(),
            stages: vec![0, 1],
        }],
        leftover_retry: false,
        bill_cap_usd: None,
        continues: Vec::new(),
    };
    std::fs::create_dir_all(base.join("stages")).unwrap();
    for id in 0..2 {
        std::fs::write(base.join(format!("stages/{id}.md")), "# ticket\n").unwrap();
    }
    let lc = crate::campaign::LoadedCampaign {
        spec,
        root: base.clone(),
    };
    let opts = CampaignRunOptions {
        campaign_id: "r88-phase".to_string(),
        model: "openrouter/openai/gpt-6-luna".to_string(),
        harness: "opencode".to_string(),
        effort: "low".to_string(),
        budget_usd: 10.0,
        wall_min: None,
        replay_catch_ups: Vec::new(),
        seed_id: None,
        catch_up_state: None,
    };
    let phase = lc.spec.phases.first().unwrap();
    let run_id = format!("r88-f2-phase-{}", std::process::id());
    let seen = Arc::new(std::sync::Mutex::new(Vec::<(u32, StageVariant)>::new()));
    let seen_c = seen.clone();
    let base_c = base.clone();
    let run_id_c = run_id.clone();
    let rollup = run_campaign_phase(
        &lc,
        &opts,
        Some(phase),
        None,
        None,
        None,
        |attempt| {
            let stage = attempt.stage.id;
            let variant = attempt.variant;
            seen_c.lock().unwrap().push((stage, variant));
            let config = r88_pipeline_config(&base_c, &format!("{run_id_c}-s{stage}"), stage, 0);
            async move {
                let logger = Arc::new(R88Logger::default());
                let out = crate::pipeline::BenchmarkPipeline::execute(config, logger, None).await?;
                Ok(r88_stage_outcome(out))
            }
        },
        None,
    )
    .await
    .expect("the two-stage phase");
    std::env::remove_var("SDB_OPENCODE_UPSTREAM");
    std::env::remove_var("SDB_EGRESS_FILTER");

    let (calls, sum) = r88_bill_sum(&base.join("billed.jsonl"));
    let ran = seen.lock().unwrap().len();
    assert_eq!(ran, 2, "both stages ran: {:?}", seen.lock().unwrap());
    assert!(
        calls >= 2,
        "the log keeps {calls} record(s): both stages must be there"
    );
    assert!(
        (rollup.billed_usd - sum).abs() < 1e-9,
        "the phase billed {}, the proxy log sums to {sum}",
        rollup.billed_usd
    );
    for stage in &rollup.stages {
        crate::sandbox::docker::SandboxManager::with_id(&format!("{run_id}-s{}", stage.id))
            .cleanup();
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// R85 F1: a sidecar killed mid-run is a harness fault with its own line,
/// never a graded result. The stub holds the request open; the test kills
/// the sidecar container.
#[test]
fn r85_f1_proxy_gone_fault() {
    let _env = r85_env_lock();
    let base = r79_temp_dir("r85-f1-gone");
    let log = base.join("requests.jsonl");
    let id = format!(
        "r85-f1-gone-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let mgr = crate::sandbox::docker::SandboxManager::with_id(&id);
    std::env::set_var("SDB_EGRESS_FILTER", "1");
    mgr.ensure_network().expect("the run network");
    let (_stub, port) = r82_start_stub("slow", &log);
    let bridge = r85_bridge_ip();
    std::env::set_var("SDB_OPENCODE_UPSTREAM", format!("http://{bridge}:{port}"));
    std::env::remove_var("SDB_OPENCODE_BASE_URL");
    let ws = base.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let run_id = id.clone();
    let net = mgr.network_name();
    let sidecar = mgr.egress_proxy_name();
    let logs = Arc::new(std::sync::Mutex::new(Vec::new()));
    let logs_c = logs.clone();
    let result = std::thread::scope(|s| {
        let handle = s.spawn(|| {
            <OpenCodeRunner as crate::sandbox::AgentRunner>::run_agent_with_logger(
                AgentRunSpec {
                    model: "openrouter/openai/gpt-6-luna",
                    prompt: "Use the shell tool once: run `echo probe-forty-two`. Then reply with the output.",
                    workdir: &ws,
                    api_key: Some("sk-covtest"),
                    limits: crate::sandbox::agent::AgentExecutionLimits {
                        max_turns: Some(3),
                        max_budget_usd: Some(0.05),
                        max_effective_usd: None,
                        timeout_seconds: Some(60),
                    },
                    effort: Some("high"),
                    network: Some(&net),
                    task: None,
                    run_id: Some(&run_id),
                    cancel_flag: None,
                    worker: 0,
                },
                move |line| logs_c.lock().unwrap().push(line),
            )
        });
        // The stub logs the request before its sleep: the sidecar is in
        // flight, so killing it is a mid-run death.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            if log.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(log.exists(), "the stub saw no request");
        std::process::Command::new("docker")
            .args(["rm", "-f", &sidecar])
            .status()
            .expect("remove the billing sidecar");
        handle.join().unwrap()
    });
    std::env::remove_var("SDB_OPENCODE_UPSTREAM");
    std::env::remove_var("SDB_EGRESS_FILTER");
    let err = result.expect_err("a dead sidecar must fail the run");
    let exec = err
        .downcast_ref::<OmpExecutionError>()
        .expect("a harness fault (OmpExecutionError)");
    assert!(exec.message.contains("billing proxy"), "{}", exec.message);
    assert!(exec.message.contains("bill is unknown"), "{}", exec.message);
    mgr.cleanup();
    let _ = std::fs::remove_dir_all(&base);
}

/// R141 M1: an upstream on the bridge. Each call waits 300 ms, then gets a
/// stream whose last line is its bill, under the id the request named. A
/// request that says `big` gets 64 MB of stream first.
fn r141_upstream(bridge: &str) -> u16 {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind((bridge, 0)).expect("the upstream");
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for sock in listener.incoming() {
            let Ok(mut sock) = sock else { return };
            std::thread::spawn(move || {
                let mut text = Vec::new();
                let mut buf = [0u8; 4096];
                while !text.ends_with(b"}") {
                    match sock.read(&mut buf) {
                        Ok(n) if n > 0 => text.extend_from_slice(&buf[..n]),
                        _ => return,
                    }
                }
                let text = String::from_utf8_lossy(&text).to_string();
                let id = text.rsplit("\"call\":\"").next().unwrap_or("");
                let id = id.split('"').next().unwrap_or("").to_string();
                std::thread::sleep(std::time::Duration::from_millis(300));
                let _ = sock.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                      Connection: close\r\n\r\n",
                );
                if id == "big" {
                    let line = format!(
                        "data: {{\"id\":\"big\",\"model\":\"a/b\",\"choices\":[\"{}\"]}}\n\n",
                        "w".repeat(200)
                    );
                    let block = line.repeat(256 * 1024 / line.len());
                    for _ in 0..(64 * 1024 * 1024 / block.len() + 1) {
                        if sock.write_all(block.as_bytes()).is_err() {
                            return;
                        }
                    }
                }
                let _ = sock.write_all(
                    format!(
                        "data: {{\"id\":\"{id}\",\"model\":\"a/b\",\"usage\":{{\"cost\":0.001}}}}\n\n"
                    )
                    .as_bytes(),
                );
            });
        }
    });
    port
}

/// R141 M1: one call through the sidecar; the bytes its client received.
fn r141_call(ip: &str, id: &str) -> usize {
    use std::io::{Read, Write};
    let Ok(mut c) = std::net::TcpStream::connect((ip, 3128)) else {
        return 0;
    };
    let body = format!("{{\"model\":\"a/b\",\"call\":\"{id}\"}}");
    let _ = write!(
        c,
        "POST /api/v1/chat/completions HTTP/1.1\r\nHost: egress-proxy:3128\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let mut buf = vec![0u8; 65536];
    let mut got = 0;
    while let Ok(n) = c.read(&mut buf) {
        if n == 0 {
            break;
        }
        got += n;
    }
    got
}

/// R141 M1: the sidecar as a cell starts it, and its address on the bridge.
fn r141_sidecar(
    tag: &str,
) -> (
    crate::sandbox::docker::SandboxManager,
    BillingProxy,
    PathBuf,
    String,
) {
    let run_dir = r79_temp_dir(tag);
    let id = run_dir.file_name().unwrap().to_string_lossy().to_string();
    let mgr = crate::sandbox::docker::SandboxManager::with_id(&id);
    mgr.ensure_network().expect("the run network");
    let bridge = r85_bridge_ip();
    let port = r141_upstream(&bridge);
    let proxy = BillingProxy::start(
        Some(&mgr.network_name()),
        &run_dir,
        &format!("http://{bridge}:{port}"),
    )
    .expect("the billing sidecar");
    let out = std::process::Command::new("docker")
        .args([
            "inspect",
            "-f",
            "{{(index .NetworkSettings.Networks \"bridge\").IPAddress}}",
            &proxy.name,
        ])
        .output()
        .expect("inspect the sidecar");
    let ip = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (mgr, proxy, run_dir, ip)
}

/// R141 M1: 200 connections at once and a 64 MB answer, inside the sidecar's
/// own 64 processes and 128 MB. It stays up and every call is billed once.
/// Before, a connection past the 64th was dropped, and a large answer was
/// held whole four times over.
#[test]
fn r141_m1_sidecar_survives_load() {
    let _env = r85_env_lock();
    let (mgr, proxy, run_dir, ip) = r141_sidecar("r141-m1-load");
    let started = std::time::Instant::now();
    std::thread::scope(|s| {
        for i in 0..200 {
            let ip = &ip;
            s.spawn(move || r141_call(ip, &format!("c{i}")));
        }
    });
    let many = started.elapsed();
    let big = r141_call(&ip, "big");
    let open = proxy.wait_idle(std::time::Duration::from_secs(30));
    let bill = proxy.read();
    let dead = proxy.exited();
    println!("[r141-m1] 200 calls in {many:?}; then {big} bytes in one answer");
    let ids: std::collections::BTreeSet<String> =
        std::fs::read_to_string(run_dir.join("billed.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter_map(|v| v["id"].as_str().map(str::to_string))
            .collect();
    let why = std::fs::read_to_string(run_dir.join("billing-proxy-exit.log")).unwrap_or_default();
    drop(proxy);
    mgr.cleanup();
    let _ = std::fs::remove_dir_all(&run_dir);
    assert!(!dead, "the sidecar died: {why}");
    assert!(
        big > 64 * 1024 * 1024,
        "the big answer was cut: {big} bytes"
    );
    assert_eq!(
        (bill.calls, ids.len(), bill.missing.len(), open.len()),
        (201, 201, 0, 0),
        "calls billed, distinct ids, without a cost, left open"
    );
    assert!((bill.cost - 0.201).abs() < 1e-9, "{}", bill.cost);
}

/// R141 M1: a sidecar that dies leaves its exit state and last lines in the
/// run folder, and its container is still removed with the session.
#[test]
fn r141_m1_exit_log_is_kept() {
    let _env = r85_env_lock();
    let (mgr, proxy, run_dir, ip) = r141_sidecar("r141-m1-exit");
    assert!(r141_call(&ip, "one") > 0);
    assert!(!proxy.exited(), "the sidecar is up");
    let name = proxy.name.clone();
    let killed = std::process::Command::new("docker")
        .args(["kill", &name])
        .output()
        .expect("kill the sidecar");
    assert!(killed.status.success());
    let dead = proxy.exited();
    let log = std::fs::read_to_string(run_dir.join("billing-proxy-exit.log")).unwrap_or_default();
    drop(proxy);
    let left = std::process::Command::new("docker")
        .args(["ps", "-aq", "--filter", &format!("name={name}")])
        .output()
        .expect("list the sidecar");
    mgr.cleanup();
    let _ = std::fs::remove_dir_all(&run_dir);
    assert!(dead, "a killed sidecar is a dead one");
    assert!(log.contains("exit code 137"), "{log:?}");
    assert!(log.contains("listening on 3128"), "{log:?}");
    assert!(left.stdout.is_empty(), "the dead sidecar was left behind");
}

/// R85 F1/R85-2: the real cell network is still isolated. The agent
/// reaches the billing sidecar and OpenRouter through it, and cannot
/// reach a host port or any other destination.
#[test]
fn r85_f1_cell_isolation() {
    let _env = r85_env_lock();
    let base = r79_temp_dir("r85-f1-iso");
    let id = format!(
        "r85-f1-iso-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let mgr = crate::sandbox::docker::SandboxManager::with_id(&id);
    std::env::set_var("SDB_EGRESS_FILTER", "1");
    mgr.ensure_network().expect("the run network");
    let log = base.join("requests.jsonl");
    let (_stub, port) = r82_start_stub("ok", &log);
    let bridge = r85_bridge_ip();
    let run_dir = base.join("run");
    std::fs::create_dir_all(&run_dir).unwrap();
    let url = mgr
        .start_billing_proxy(&run_dir, &format!("http://{bridge}:{port}"))
        .expect("the billing sidecar");
    assert!(url.contains("egress-proxy"), "{url}");

    // A host port on the bridge address: the agent must not reach it.
    let listener = std::net::TcpListener::bind((bridge.as_str(), 0)).expect("the host listener");
    let host_port = listener.local_addr().unwrap().port();
    let net = mgr.network_name();
    let probe = |script: &str| {
        let out = std::process::Command::new("docker")
            .args([
                "run",
                "--rm",
                "--network",
                &net,
                "subdollar-sandbox",
                "bash",
                "-c",
                script,
            ])
            .output()
            .expect("the probe container");
        out.status.success()
    };
    assert!(
        probe("timeout 2 bash -c 'echo > /dev/tcp/egress-proxy/3128'"),
        "the agent cannot reach the billing sidecar"
    );
    assert!(
        !probe(&format!(
            "timeout 2 bash -c 'echo > /dev/tcp/{bridge}/{host_port}'"
        )),
        "the agent reached a host port on {bridge}:{host_port}"
    );
    assert!(
        !probe("timeout 2 bash -c 'echo > /dev/tcp/1.1.1.1/443'"),
        "the agent reached an external destination"
    );
    let out = std::process::Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network",
            &net,
            "subdollar-sandbox",
            "curl",
            "-s",
            "-o",
            "/dev/null",
            "-w",
            "%{http_code}",
            "-X",
            "POST",
            "http://egress-proxy:3128/api/v1/chat/completions",
            "-H",
            "Content-Type: application/json",
            "-d",
            "{\"model\":\"x\"}",
        ])
        .output()
        .expect("the through-the-sidecar probe");
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).contains("200"),
        "the agent could not reach OpenRouter through the sidecar: {:?}",
        out
    );
    assert!(
        std::fs::read_to_string(run_dir.join("billed.jsonl"))
            .unwrap_or_default()
            .contains("\"cost\""),
        "the sidecar wrote no billed line"
    );
    drop(listener);
    std::env::remove_var("SDB_EGRESS_FILTER");
    mgr.cleanup();
    let _ = std::fs::remove_dir_all(&base);
}

/// R85 F1: one real short session through the runner's sidecar on a real
/// `--internal` run network; the runner's billed_usd must equal the
/// billed.jsonl costs to 1e-8. Paid: `#[ignore]`, run with SDB_ENV_FILE
/// and --ignored in a gap.
#[test]
#[ignore = "paid probe: real OpenRouter calls; set SDB_ENV_FILE or OPENROUTER_API_KEY"]
fn r85_f1_real_billed_probe() {
    let _env = r85_env_lock();
    let Some(key) = r84_api_key() else {
        eprintln!("[r85-f1] no OPENROUTER_API_KEY / SDB_ENV_FILE; skipped");
        return;
    };
    let base = r79_temp_dir("r85-f1-real");
    let id = format!(
        "r85-f1-real-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let mgr = crate::sandbox::docker::SandboxManager::with_id(&id);
    std::env::set_var("SDB_EGRESS_FILTER", "1");
    mgr.ensure_network().expect("the run network");
    std::env::remove_var("SDB_OPENCODE_UPSTREAM");
    std::env::remove_var("SDB_OPENCODE_BASE_URL");
    let ws = base.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let run_id = id.clone();
    let net = mgr.network_name();
    let logs = Arc::new(std::sync::Mutex::new(Vec::new()));
    let logs_c = logs.clone();
    let res = <OpenCodeRunner as crate::sandbox::AgentRunner>::run_agent_with_logger(
        AgentRunSpec {
            model: "openrouter/openai/gpt-6-luna",
            prompt:
                "Use the shell tool once: run `echo probe-forty-two`. Then reply with the output.",
            workdir: &ws,
            api_key: Some(&key),
            limits: crate::sandbox::agent::AgentExecutionLimits {
                max_turns: Some(3),
                max_budget_usd: Some(0.05),
                max_effective_usd: None,
                timeout_seconds: Some(180),
            },
            effort: Some("high"),
            network: Some(&net),
            task: None,
            run_id: Some(&run_id),
            cancel_flag: None,
            worker: 0,
        },
        move |line| logs_c.lock().unwrap().push(line),
    );
    std::env::remove_var("SDB_EGRESS_FILTER");
    let st = res.expect("the paid probe run");
    let billed_log = std::fs::read_to_string(base.join("billed.jsonl")).unwrap_or_default();
    let mut calls = 0u64;
    let mut sum = 0.0f64;
    for line in billed_log.lines() {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        calls += 1;
        if let Some(c) = v.get("cost").and_then(|c| c.as_f64()) {
            sum += c;
        }
        println!("[r85-f1] call {}", serde_json::to_string(&v).unwrap());
    }
    let logs = logs.lock().unwrap().clone();
    for l in logs.iter().filter(|l| l.contains("[BILLED]")) {
        println!("[r85-f1] log {l}");
    }
    println!("[r85-f1] billed.jsonl calls = {calls}, sum = {sum:.10}");
    println!("[r85-f1] runner billed_usd = {:.10}", st.billed_usd);
    assert!(calls >= 2, "the sidecar saw {calls} calls");
    assert!(
        (st.billed_usd - sum).abs() < 1e-8,
        "runner billed {} vs the sidecar's {sum}",
        st.billed_usd
    );
    mgr.cleanup();
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn test_backoff_sleep_exits_immediately_on_deadline_or_cancel() {
    // Past deadline: no sleep, false.
    assert!(!OpenCodeRunner::backoff_sleep(
        0,
        SystemTime::now() - Duration::from_secs(1),
        &None
    ));
    // Pre-set cancel flag: no sleep, false.
    let cancel = Some(Arc::new(AtomicBool::new(true)));
    assert!(!OpenCodeRunner::backoff_sleep(
        3,
        SystemTime::now() + Duration::from_secs(3600),
        &cancel
    ));
    // Inactive cancel flag + far deadline would sleep; verified by the
    // dedicated fake-docker scenario instead of blocking this test.
}

#[test]
fn test_backoff_sleep_sleeps_then_deadline_returns_false() {
    // A 400ms horizon walks one 500ms slice (the sleep line) before the
    // deadline check flips to false.
    let started = std::time::Instant::now();
    let ok =
        OpenCodeRunner::backoff_sleep(0, SystemTime::now() + Duration::from_millis(400), &None);
    assert!(!ok, "deadline must stop the backoff");
    assert!(
        started.elapsed() >= Duration::from_millis(400),
        "at least one sleep slice must have run"
    );
}

#[test]
fn test_is_rate_limit_event_structural_shapes() {
    // type slug containing rate-limit.
    assert!(OpenCodeRunner::is_rate_limit_event(
        &ev(r#"{"error":{"type":"provider.rate-limit"}}"#),
        ""
    ));
    // statusCode spelled without the underscore.
    assert!(OpenCodeRunner::is_rate_limit_event(
        &ev(r#"{"error":{"statusCode":429}}"#),
        ""
    ));
    // Nested arrays are walked.
    assert!(OpenCodeRunner::is_rate_limit_event(
        &ev(r#"{"errors":["not this",{"code":429}]}"#),
        ""
    ));
    // Object keys that merely contain 429 digits never match.
    assert!(!OpenCodeRunner::is_rate_limit_event(
        &ev(r#"{"toolCallId":"call_429abc","tokens":{"output":429}}"#),
        ""
    ));
    // Raw phrases from either case.
    assert!(OpenCodeRunner::is_rate_limit_event(
        &serde_json::Value::Null,
        "Too Many Requests"
    ));
    assert!(OpenCodeRunner::is_rate_limit_event(
        &serde_json::Value::Null,
        "rate_limit_exceeded"
    ));
}

#[test]
fn test_workspace_has_content_walks_subdirectories() {
    let dir = std::env::temp_dir().join(format!("ws_nested_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src/deep")).unwrap();
    assert!(!OpenCodeRunner::workspace_has_content(&dir));
    std::fs::write(dir.join("src/deep/lib.rs"), "fn main() {}").unwrap();
    assert!(
        OpenCodeRunner::workspace_has_content(&dir),
        "nested candidate files must count"
    );
    let _ = std::fs::remove_dir_all(&dir);
    // A missing directory is empty, not a panic.
    assert!(!OpenCodeRunner::workspace_has_content(&dir));
}

#[test]
fn test_resolve_model_id_trims_whitespace() {
    assert_eq!(
        OpenCodeRunner::resolve_model_id("  openrouter/inclusionai/ling-3.1-flash  ").unwrap(),
        "openrouter/inclusionai/ling-3.1-flash"
    );
}

#[test]
fn test_run_agent_rejects_non_openrouter_model_before_docker() {
    // Fail-fast guard: no container, no session, no spend.
    let dir = std::env::temp_dir().join(format!("oc_bad_model_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cancel: Option<Arc<AtomicBool>> = None;
    let res = <OpenCodeRunner as crate::sandbox::AgentRunner>::run_agent_with_logger(
        AgentRunSpec {
            model: "opencode/ling-3.1-flash-free",
            prompt: "covtest",
            workdir: &dir,
            api_key: None,
            limits: covtest_limits(10, 1.0, 10),
            effort: None,
            network: None,
            task: None,
            run_id: Some("covtest-oc-bad-model"),
            cancel_flag: cancel,
            worker: 0,
        },
        |_line| {},
    );
    let err = res.unwrap_err().to_string();
    assert!(err.contains("OpenRouter-only"), "unexpected: {err}");
    let _ = std::fs::remove_dir_all(&dir);
}

// -----------------------------------------------------------------
// Fake-docker subprocess harness
// -----------------------------------------------------------------
//
// `run_agent_with_logger` resolves `docker` through PATH and spawns it,
// so a temp-dir script named `docker` is a complete stand-in for the
// container runtime. PATH is process-global, so the scenarios run in a
// re-exec'd child of this test binary: the parent only writes the fake
// binary and asserts the child's exit status, while the child owns every
// env mutation (PATH/HOME/scenario) and the parallel suite never sees
// them. The child also isolates ~/.config/opencode lookups behind a temp
// HOME.
const DRIVER_ENV: &str = "SDB_COVTEST_OC_DRIVER";
const BIN_ENV: &str = "SDB_COVTEST_OC_BIN";
const WORK_ENV: &str = "SDB_COVTEST_OC_WORK";
const R86_DRIVER_ENV: &str = "SDB_COVTEST_R86_DRIVER";

fn covtest_limits(
    max_turns: u32,
    max_budget: f64,
    timeout: u64,
) -> crate::sandbox::agent::AgentExecutionLimits {
    crate::sandbox::agent::AgentExecutionLimits {
        max_turns: Some(max_turns),
        max_budget_usd: Some(max_budget),
        max_effective_usd: None,
        timeout_seconds: Some(timeout),
    }
}

/// Deterministic fake `docker`. `rm`/`kill` touch a kill file while a
/// scenario script is up (so polling scenarios die the instant the
/// runner reaps them); `run` emits the scenario's NDJSON.
const FAKE_DOCKER: &str = r#"#!/bin/sh
# covtest fake `docker`: no engine, no containers, deterministic output.
scenario="${SDB_COVTEST_SCENARIO:-}"
state="${SDB_COVTEST_STATE:-}"
started="${state}.started"
kill="${state}.kill"

wait_for_kill() {
  i=0
  while [ "$i" -lt 100 ]; do
    if [ -f "$kill" ]; then exit 0; fi
    sleep 0.1
    i=$((i + 1))
  done
  exit 0
}

case "$1" in
  inspect)
    n=0
    if [ -n "$state" ] && [ -f "${state}.inspect" ]; then n=$(cat "${state}.inspect"); fi
    n=$((n + 1))
    if [ -n "$state" ]; then printf '%s' "$n" > "${state}.inspect"; fi
    case "$scenario" in
      inspect_blip)
        if [ "$n" -le 1 ]; then exit 1; fi
        printf 'true\n'
        exit 0
        ;;
      inspect_dead)
        printf 'false\n'
        exit 0
        ;;
      inspect_removed)
        printf 'Error: No such object: covtest-egress\n' >&2
        exit 1
        ;;
      *)
        printf 'true\n'
        exit 0
        ;;
    esac
    ;;
  rm|kill)
    if [ -n "$state" ] && [ -f "$started" ]; then : > "$kill"; fi
    exit 0
    ;;
  run)
    : > "$started"
    case "$scenario" in
      success|network|rel)
        printf '%s\n' \
          '{"type":"step_start","sessionID":"ses_covtest"}' \
          '{"type":"tool_use","part":{"tool":"write"}}' \
          '{"type":"text","part":{"text":"working on it"}}' \
          '{"type":"step_finish","part":{"tokens":{"input":100,"output":20,"reasoning":5,"cache":{"read":7}},"cost":0.01}}' \
          ''
        printf '%s\n' '' 'note: incidental stderr' '{"type":"weird","note":"rate_limit"}' >&2
        i=0
        while [ "$i" -lt 25 ]; do
          printf 'stderr noise line %s\n' "$i" >&2
          i=$((i + 1))
        done
        exit 0
        ;;
      rel_missing)
        printf '%s\n' '{"type":"tool_use","part":{"tool":"write"}}'
        exit 0
        ;;
      text_rate)
        printf '%s\n' \
          '{"type":"step_start"}' \
          '{"type":"tool_use","part":{"tool":"write"}}' \
          '{"type":"step_finish","tokens":{"input":5,"output":5}}' \
          '{"type":"text","part":{"text":"all good","status":429}}'
        exit 0
        ;;
      malformed)
        printf '%s\n' \
          '{"type":"step_start"}' \
          'not json at all' \
          '{"type":"weird","x":1}' \
          '{"type":"tool_use","part":{"tool":"write"}}' \
          '{"type":"step_finish","tokens":{"input":9,"output":1}}'
        exit 0
        ;;
      cutoff)
        exit 0
        ;;
      nonzero)
        printf '%s\n' 'fatal: kaboom' >&2
        exit 3
        ;;
      nonzero_empty)
        exit 7
        ;;
      billing)
        printf '%s\n' '{"type":"error","error":{"type":"provider.quota","message":"insufficient credits"}}'
        exit 0
        ;;
      billing_stderr)
        printf '%s\n' 'HTTP/1.1 402 Payment Required' >&2
        exit 0
        ;;
      rate)
        printf '%s\n' '{"type":"error","error":{"type":"provider.rate-limit","status":429}}'
        exit 0
        ;;
      variant)
        n=0
        if [ -n "$state" ] && [ -f "${state}.count" ]; then n=$(cat "${state}.count"); fi
        n=$((n + 1))
        if [ -n "$state" ]; then printf '%s' "$n" > "${state}.count"; fi
        if [ "$n" -eq 1 ]; then
          printf '%s\n' '{"type":"error","error":{"type":"provider.no-route","message":"Variant unavailable for openrouter/x: max"}}'
          exit 1
        fi
        printf '%s\n' '{"type":"step_start"}' '{"type":"tool_use","part":{"tool":"write"}}'
        exit 0
        ;;
      turn_limit)
        printf '%s\n' '{"type":"step_start"}' '{"type":"step_start"}'
        exit 0
        ;;
      budget_limit)
        printf '%s\n' '{"type":"step_start"}' '{"type":"step_finish","part":{"tokens":{"input":10000,"output":10}}}'
        exit 0
        ;;
      cap)
        printf '%s\n' \
          '{"type":"step_start"}' \
          '{"type":"step_finish","part":{"tokens":{"input":50000,"output":0}}}' \
          '{"type":"step_start"}' \
          '{"type":"step_finish","part":{"tokens":{"input":150000,"output":0}}}'
        wait_for_kill
        ;;
      ready)
        if [ -n "$SDB_COVTEST_WORKDIR" ]; then : > "$SDB_COVTEST_WORKDIR/READY"; fi
        wait_for_kill
        ;;
      timeout|cancel)
        wait_for_kill
        ;;
      transport_*)
        n=0
        if [ -f "${state}.count" ]; then n=$(cat "${state}.count"); fi
        n=$((n + 1))
        printf '%s' "$n" > "${state}.count"
        dead='{"type":"error","error":{"type":"unknown","message":"Transport: The socket connection was closed unexpectedly"}}'
        dns='{"type":"error","error":{"type":"provider.transport","message":"getaddrinfo ETIMEOUT egress-proxy"}}'
        step='{"type":"step_start"}'
        tool='{"type":"tool_use","part":{"tool":"write"}}'
        case "$scenario:$n" in
          transport_once:1) printf '%s\n' "$step" "$tool" "$step" "$dead"; exit 130 ;;
          transport_once:*) printf '%s\n' "$step" "$tool"; exit 0 ;;
          transport_dead:*) printf '%s\n' "$step" "$tool" "$step" "$dns"; exit 130 ;;
          transport_exit0:*) printf '%s\n' "$step" "$tool" "$step" "$dead"; exit 0 ;;
          transport_recovered:*) printf '%s\n' "$step" "$dead" "$tool"; exit 3 ;;
          transport_ready:*)
            printf '%s\n' "$step" "$tool" "$step" "$dead"
            : > "$SDB_COVTEST_WORKDIR/READY"
            wait_for_kill
            ;;
        esac
        ;;
      reconcile|helper|helper_odd)
        data=""
        prev=""
        for arg in "$@"; do
          if [ "$prev" = "-v" ]; then
            case "$arg" in
              *:/home/ubuntu/.local/share/opencode)
                data="${arg%%:/home/ubuntu/.local/share/opencode}" ;;
            esac
          fi
          prev="$arg"
        done
        if [ "$scenario" = helper_odd ]; then
          echo "not a database" > "$data/opencode.db"
          printf '%s\n' '{"type":"step_start"}' '{"type":"tool_use","part":{"tool":"subagent"}}'
          sleep 1
          exit 0
        fi
        if [ -n "$data" ]; then
          python3 - "$data/opencode.db" <<'PY'
import sqlite3, sys
con = sqlite3.connect(sys.argv[1])
con.execute("create table session_v2(id text primary key, model text, cost real, "
            "tokens_input integer, tokens_output integer, tokens_reasoning integer, "
            "tokens_cache_read integer, tokens_cache_write integer, idle_outcome text, "
            "time_created integer)")
con.execute("insert into session_v2 values (?,?,?,?,?,?,?,?,?,?)",
            ("ses_covtest", "covtest/model", 0.0, 150, 30, 7, 10, 0, "succeeded", 1))
con.commit()
con.close()
PY
        fi
        if [ "$scenario" = helper ]; then
          printf '%s\n' \
            '{"type":"step_start"}' \
            '{"type":"step_finish","part":{"tokens":{"input":100,"output":20,"reasoning":5,"cache":{"read":7,"write":0}}}}' \
            '{"type":"step_start"}' '{"type":"tool_use","part":{"tool":"read"}}'
          python3 - "$data/opencode.db" <<'PY'
import sqlite3, sys
con = sqlite3.connect(sys.argv[1])
con.execute("insert into session_v2 values (?,?,?,?,?,?,?,?,?,?)",
            ("ses_helper", "covtest/model", 0.0, 20000, 500, 0, 0, 0, None, 2))
con.commit()
con.close()
PY
          wait_for_kill
        fi
        printf '%s\n' \
          '{"type":"step_start","sessionID":"ses_covtest"}' \
          '{"type":"tool_use","part":{"tool":"write"}}' \
          '{"type":"step_finish","part":{"tokens":{"input":100,"output":20,"reasoning":5,"cache":{"read":7,"write":0}}}}'
        exit 0
        ;;
    esac
    exit 1
    ;;
esac
exit 1
"#;

fn run_oc_scenario(
    name: &str,
    root: &std::path::Path,
    limits: crate::sandbox::agent::AgentExecutionLimits,
    cancel: Option<Arc<AtomicBool>>,
) -> (Result<OmpSessionStats>, Vec<String>) {
    run_oc_scenario_opts(name, root, limits, cancel, None, false, true)
}

fn run_oc_scenario_opts(
    name: &str,
    root: &std::path::Path,
    limits: crate::sandbox::agent::AgentExecutionLimits,
    cancel: Option<Arc<AtomicBool>>,
    network: Option<&str>,
    relative_workdir: bool,
    create_workdir: bool,
) -> (Result<OmpSessionStats>, Vec<String>) {
    let workdir = if relative_workdir {
        PathBuf::from(format!("ws-{name}"))
    } else {
        root.join(format!("ws-{name}"))
    };
    if create_workdir {
        std::fs::create_dir_all(&workdir).unwrap();
    }
    for suffix in ["started", "kill", "count"] {
        let _ = std::fs::remove_file(root.join(format!("state-{name}.{suffix}")));
    }
    std::env::set_var("SDB_COVTEST_SCENARIO", name);
    std::env::set_var("SDB_COVTEST_STATE", root.join(format!("state-{name}")));
    std::env::set_var("SDB_COVTEST_WORKDIR", &workdir);
    let run_id = format!("covtest-oc-{}-{name}", std::process::id());
    let logs = Arc::new(std::sync::Mutex::new(Vec::new()));
    let logs_c = logs.clone();
    let res = <OpenCodeRunner as crate::sandbox::AgentRunner>::run_agent_with_logger(
        AgentRunSpec {
            model: "openrouter/covtest/model",
            prompt: "covtest prompt",
            workdir: &workdir,
            api_key: Some("sk-covtest"),
            limits,
            effort: Some("high"),
            network,
            // R142 C3: a child can play an sdb-os session.
            task: std::env::var("SDB_COVTEST_TASK")
                .ok()
                .and_then(|t| crate::config::TaskType::from_name(&t)),
            run_id: Some(&run_id),
            cancel_flag: cancel,
            worker: 0,
        },
        move |line| logs_c.lock().unwrap().push(line),
    );
    let logs = logs.lock().unwrap().clone();
    (res, logs)
}

// Everything below relies on the fake `docker` being first on PATH.
fn oc_driver() {
    let bin = std::env::var(BIN_ENV).expect("SDB_COVTEST_OC_BIN");
    let work = PathBuf::from(std::env::var(WORK_ENV).expect("SDB_COVTEST_OC_WORK"));
    let old_path = std::env::var("PATH").unwrap_or_default();
    std::env::set_var("PATH", format!("{}:{}", bin, old_path));
    let home = work.join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::env::set_var("HOME", &home);

    let root = work.join("scenarios");
    std::fs::create_dir_all(&root).unwrap();
    let mut passed = 0usize;

    // 1. Clean exit 0 with a tool call and token stats.
    {
        let (res, logs) = run_oc_scenario("success", &root, covtest_limits(10, 1.0, 10), None);
        let st = res.expect("clean exit 0 must be Ok");
        assert_eq!(st.steps_taken, 1, "step_start events count turns");
        assert_eq!(st.prompt_tokens, 100);
        assert_eq!(st.completion_tokens, 25, "output+reasoning join completion");
        assert_eq!(st.cached_tokens, 7);
        assert_eq!(st.total_tokens, 125);
        assert_eq!(st.effort_effective.as_deref(), Some("#high"));
        assert!(logs.iter().any(|l| l.contains("[ACTION] write")));
        assert!(logs.iter().any(|l| l.contains("[RESPONSE] working on it")));
        assert!(logs.iter().any(|l| l.contains("[TELEMETRY] turn=1")));
        passed += 1;
    }

    // 2. Malformed and unknown NDJSON lines are logged, not fatal.
    {
        let (res, logs) = run_oc_scenario("malformed", &root, covtest_limits(10, 1.0, 10), None);
        let st = res.expect("unknown lines must not fail the run");
        assert_eq!(st.steps_taken, 1);
        assert_eq!(st.prompt_tokens, 9);
        assert_eq!(st.total_tokens, 10);
        assert!(logs.iter().any(|l| l == "[LOG] not json at all"));
        assert!(logs.iter().any(|l| l.contains("[LOG] {\"type\":\"weird\"")));
        passed += 1;
    }

    // 3. Clean exit 0 that never acted: two capped cutoff recoveries,
    //    then the clean exit is accepted.
    {
        let (res, logs) = run_oc_scenario("cutoff", &root, covtest_limits(10, 1.0, 10), None);
        let st = res.expect("post-recovery clean exit must conclude Ok");
        assert_eq!(st.steps_taken, 0);
        let recovered = logs
            .iter()
            .filter(|l| l.contains("[CUTOFF-RECOVER]"))
            .count();
        assert_eq!(recovered, 2, "cap is MAX_CUTOFF_RECOVERIES");
        passed += 1;
    }

    // 4. Non-zero exit: the stderr tail joins the message.
    {
        let (res, _) = run_oc_scenario("nonzero", &root, covtest_limits(10, 1.0, 10), None);
        let err = res.expect_err("exit 3 must be an error");
        let exec = err
            .downcast_ref::<OmpExecutionError>()
            .expect("OmpExecutionError");
        assert!(exec.message.contains("code 3"), "{}", exec.message);
        assert!(exec.message.contains("fatal: kaboom"), "{}", exec.message);
        passed += 1;
    }

    // 4b. Empty stderr tail: the message degrades to the code only.
    {
        let (res, _) = run_oc_scenario("nonzero_empty", &root, covtest_limits(10, 1.0, 10), None);
        let err = res.expect_err("exit 7 must be an error");
        let exec = err
            .downcast_ref::<OmpExecutionError>()
            .expect("OmpExecutionError");
        assert!(
            exec.message.contains("no further detail"),
            "{}",
            exec.message
        );
        passed += 1;
    }

    // 5. The provider's 402 error event (the real shape: a structured
    //    error, not model prose) pauses in the billing envelope.
    {
        let (res, logs) = run_oc_scenario("billing", &root, covtest_limits(10, 1.0, 10), None);
        let err = res.expect_err("billing phrase must trip");
        assert!(err.downcast_ref::<OmpBillingError>().is_some());
        assert!(logs.iter().any(|l| l.contains("[BILLING]")));
        passed += 1;
    }

    // 6. Billing phrase on stderr takes the same envelope.
    {
        let (res, _) = run_oc_scenario("billing_stderr", &root, covtest_limits(10, 1.0, 10), None);
        let err = res.expect_err("stderr 402 must trip");
        assert!(err.downcast_ref::<OmpBillingError>().is_some());
        passed += 1;
    }

    // 6b. Rate-limit phrase inside a text event with real token usage:
    //     still a normal Ok (the resume arm only takes non-zero exits).
    {
        let (res, _) = run_oc_scenario("text_rate", &root, covtest_limits(10, 1.0, 10), None);
        let st = res.expect("clean exit with a phrase in text is still a verdict");
        assert_eq!(st.total_tokens, 10);
        passed += 1;
    }

    // 7. Provider 429 with zero model output: backoff starts and the
    //    short deadline cuts it (never a ranked 0%).
    {
        let (res, logs) = run_oc_scenario("rate", &root, covtest_limits(10, 1.0, 1), None);
        let err = res.expect_err("backoff interrupted by the deadline");
        let exec = err
            .downcast_ref::<OmpExecutionError>()
            .expect("OmpExecutionError");
        assert!(
            exec.message.contains("backoff interrupted"),
            "{}",
            exec.message
        );
        assert!(logs
            .iter()
            .any(|l| l.contains("[RETRY] provider rate-limited with zero model output")));
        passed += 1;
    }

    // 8. Variant resolution failure: one prose-only retry, then Ok.
    {
        let (res, logs) = run_oc_scenario("variant", &root, covtest_limits(10, 1.0, 10), None);
        let st = res.expect("prose-only retry must succeed");
        assert_eq!(st.steps_taken, 1);
        assert_eq!(st.effort_effective.as_deref(), Some("prose-only"));
        assert!(logs
            .iter()
            .any(|l| l.contains("[VARIANT] model variant unavailable")));
        assert!(logs.iter().any(|l| l.contains("resuming prose-only")));
        passed += 1;
    }

    // 9. Wall-clock timeout: reaped and reported.
    {
        let (res, _) = run_oc_scenario("timeout", &root, covtest_limits(10, 1.0, 1), None);
        let err = res.expect_err("timeout must fail the attempt");
        let exec = err
            .downcast_ref::<OmpExecutionError>()
            .expect("OmpExecutionError");
        assert!(exec.message.contains("timeout reached"), "{}", exec.message);
        assert_eq!(exec.partial_stats.stop_reason.as_deref(), Some("wall"));
        passed += 1;
    }

    // 10. Cancel flag: reported as user cancellation.
    {
        let cancel = Arc::new(AtomicBool::new(true));
        let (res, _) = run_oc_scenario("cancel", &root, covtest_limits(10, 1.0, 10), Some(cancel));
        let err = res.expect_err("cancel must fail the attempt");
        let exec = err
            .downcast_ref::<OmpExecutionError>()
            .expect("OmpExecutionError");
        assert!(
            exec.message.contains("cancelled by user"),
            "{}",
            exec.message
        );
        passed += 1;
    }

    // 11. Max-turns limit: partial stats, no error.
    {
        let (res, _) = run_oc_scenario("turn_limit", &root, covtest_limits(1, 1.0, 10), None);
        let st = res.expect("limit stop is a normal conclusion");
        // Round-14 N4: the turn killed at the cap is not counted, so an
        // agent stopped at its cap records exactly the cap.
        assert_eq!(st.steps_taken, 1);
        assert_eq!(st.stop_reason.as_deref(), Some("turns"));
        passed += 1;
    }

    // 12. Budget cap: partial stats, no error.
    {
        let (res, _) = run_oc_scenario("budget_limit", &root, covtest_limits(10, 0.001, 10), None);
        let st = res.expect("budget stop is a normal conclusion");
        assert_eq!(st.total_tokens, 10010);
        assert_eq!(st.stop_reason.as_deref(), Some("dollars"));
        passed += 1;
    }

    // 13. Campaign cap headroom: two calls ($0.01, $0.03) with a $0.02
    // effective ceiling trip the cap line, never the $1.00 API budget,
    // and the attempt reports the metered sum and largest call.
    {
        let mut limits = covtest_limits(10, 1.0, 10);
        limits.max_effective_usd = Some(0.02);
        let (res, logs) = run_oc_scenario("cap", &root, limits, None);
        let st = res.expect("cap trip is a normal conclusion");
        assert!(logs
            .iter()
            .any(|l| l.contains("Reached the campaign cap's headroom")));
        assert!(!logs.iter().any(|l| l.contains("budget $1.00 exceeded")));
        assert!((st.cost_usd - 0.04).abs() < 1e-9, "cost {}", st.cost_usd);
        assert!(
            (st.max_call_usd - 0.03).abs() < 1e-9,
            "max {}",
            st.max_call_usd
        );
        passed += 1;
    }

    // 14. READY signal scores exactly like a normal exit.
    {
        let (res, logs) = run_oc_scenario("ready", &root, covtest_limits(10, 1.0, 10), None);
        res.expect("READY conclusion must be Ok");
        assert!(logs
            .iter()
            .any(|l| l.contains("signaled completion via /workspace/READY")));
        passed += 1;
    }

    // 14. Egress filter on with no run network: fail closed pre-spawn.
    {
        std::env::set_var("SDB_EGRESS_FILTER", "1");
        let (res, _) = run_oc_scenario("egress", &root, covtest_limits(10, 1.0, 10), None);
        std::env::remove_var("SDB_EGRESS_FILTER");
        let err = res.expect_err("filtered run without a proxy sidecar must bail");
        assert!(
            err.to_string()
                .contains("refusing to run the agent unfiltered"),
            "{}",
            err
        );
        passed += 1;
    }

    // 15. Explicit run network (egress filter off): forwarded to docker.
    {
        let (res, _) = run_oc_scenario_opts(
            "network",
            &root,
            covtest_limits(10, 1.0, 10),
            None,
            Some("covtest-net"),
            false,
            true,
        );
        res.expect("explicit network must not change the run outcome");
        passed += 1;
    }

    // 16. Relative workdir resolution: canonicalized, run still Ok.
    {
        let rel_root = root.clone();
        std::env::set_current_dir(&rel_root).unwrap();
        let (res, _) = run_oc_scenario_opts(
            "rel",
            &rel_root,
            covtest_limits(10, 1.0, 10),
            None,
            None,
            true,
            true,
        );
        res.expect("relative workdir must resolve and run");
        passed += 1;
    }

    // 16b. Missing relative workdir: fallback resolution, run still Ok.
    {
        let (res, _) = run_oc_scenario_opts(
            "rel_missing",
            &root,
            covtest_limits(10, 1.0, 10),
            None,
            None,
            true,
            false,
        );
        res.expect("missing relative workdir must fall back and run");
        passed += 1;
    }

    // 17. Egress filter on with a run network: the sidecar start is
    //     attempted, fails against the fake engine, and fails closed.
    {
        std::env::set_var("SDB_EGRESS_FILTER", "1");
        let (res, _) = run_oc_scenario_opts(
            "egress_net",
            &root,
            covtest_limits(10, 1.0, 10),
            None,
            Some("subdollar-net-covtest"),
            false,
            true,
        );
        std::env::remove_var("SDB_EGRESS_FILTER");
        let err = res.expect_err("sidecar failure must fail closed");
        assert!(
            err.to_string()
                .contains("refusing to run the agent unfiltered"),
            "{}",
            err
        );
        passed += 1;
    }

    // 18. R84 F1: the session db's extra summary call is priced into the
    //     run's cost and named in the log.
    {
        let (res, logs) = run_oc_scenario("reconcile", &root, covtest_limits(10, 1.0, 10), None);
        let st = res.expect("clean exit 0 with a db must be Ok");
        assert_eq!(st.prompt_tokens, 150);
        assert_eq!(st.completion_tokens, 37);
        assert_eq!(st.cached_tokens, 10);
        assert_eq!(st.total_tokens, 187);
        let expected = crate::cost::ModelPricing::for_model("covtest/model")
            .compute_cost_with_cache_and_write(150, 10, 37, 0)
            .total_cost_usd;
        assert!(
            (st.cost_usd - expected).abs() < 1e-12,
            "cost {} vs {expected}",
            st.cost_usd
        );
        assert!(
            logs.iter()
                .any(|l| l.contains("[COST] reconciled: +62 tokens")),
            "{logs:?}"
        );
        passed += 1;
    }

    // 19. R160 M1: a helper agent's calls pass the budget while the main
    //     session waits for it. No event says so; the agent is stopped, and
    //     the record counts each call once.
    {
        let price = |fresh, cached, completion| {
            crate::cost::ModelPricing::for_model("covtest/model")
                .compute_cost_with_cache_and_write(fresh, cached, completion, 0)
                .total_cost_usd
        };
        let (main, all) = (price(150, 10, 37), price(20150, 10, 537));
        let budget = (main + all) / 2.0;
        let t = std::time::Instant::now();
        let (res, logs) = run_oc_scenario("helper", &root, covtest_limits(10, budget, 30), None);
        let st = res.expect("a budget stop is a normal conclusion");
        assert_eq!(st.stop_reason.as_deref(), Some("dollars"), "{logs:?}");
        assert!(t.elapsed() < std::time::Duration::from_secs(8), "{logs:?}");
        assert!(logs.iter().any(|l| l.contains("with helper agents")));
        assert!((st.cost_usd - all).abs() < 1e-12, "{} {all}", st.cost_usd);
        assert_eq!((st.prompt_tokens, st.completion_tokens), (20150, 537));
        passed += 1;
    }

    // 20. R160 M1: a db that can't be read is no fault and stops nothing.
    {
        let (res, logs) = run_oc_scenario("helper_odd", &root, covtest_limits(10, 0.001, 10), None);
        let st = res.expect("a clean exit with an odd db must be Ok");
        assert_eq!(st.stop_reason.as_deref(), Some("ready"), "{logs:?}");
        assert!(logs.iter().any(|l| l.contains("reconcile skipped: cannot")));
        passed += 1;
    }

    println!("fake-docker opencode scenarios passed ({passed})");
}

/// R90 M4: one failed `docker inspect` is not a sidecar death; only a
/// removed container or a successful `State.Running == false` is. The
/// fake `docker` lives in a child so PATH stays out of the parallel suite.
#[test]
fn r90_m4_inspect_blip_is_not_a_death() {
    let _env = r85_env_lock();
    let root = std::env::temp_dir().join(format!("r90-inspect-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("bin")).unwrap();
    let docker = root.join("bin/docker");
    std::fs::write(&docker, FAKE_DOCKER).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "sandbox::opencode::tests::r90_m4_inspect_driver",
            "--nocapture",
        ])
        .env("SDB_R90_INSPECT_DRIVER", "1")
        .env(BIN_ENV, root.join("bin"))
        .env(WORK_ENV, &root)
        .output()
        .expect("spawn the inspect driver");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "the inspect driver failed:\n{stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("inspect blip scenarios passed"),
        "the driver must report its scenarios; got:\n{stdout}\n{stderr}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// R161 E3: a harness that is killed takes its agent's way to the provider
/// with it; while it lives, a busy one too, the way stays open. The harness is
/// a process of its own here (the driver below), killed with SIGKILL.
#[test]
fn r161_e3_an_agent_ends_with_its_harness() {
    let _env = r85_env_lock();
    let base = r79_temp_dir("r161-e3");
    let id = format!("r161-e3-{}", std::process::id());
    let mgr = crate::sandbox::docker::SandboxManager::with_id(&id);
    std::env::set_var("SDB_EGRESS_FILTER", "1");
    mgr.ensure_network().expect("the run network");
    let mut harness = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "sandbox::opencode::tests::r161_e3_driver"])
        .env("SDB_R161_NET", mgr.network_name())
        .env(WORK_ENV, &base)
        .stdout(std::process::Stdio::null())
        .spawn()
        .expect("start the harness");
    let running = || {
        let out = std::process::Command::new("docker")
            .args([
                "inspect",
                "-f",
                "{{.State.Running}}",
                &mgr.egress_proxy_name(),
            ])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim() == "true"
    };
    let up = Instant::now();
    while !base.join("up").exists() && up.elapsed() < Duration::from_secs(40) {
        std::thread::sleep(Duration::from_millis(100));
    }
    let started = base.join("up").exists() && running();
    // Longer than a dead one is given (3 s old, seen three times).
    std::thread::sleep(Duration::from_secs(10));
    let kept = running();
    harness.kill().unwrap();
    harness.wait().unwrap();
    let dead = Instant::now();
    while running() && dead.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(200));
    }
    let gone = !running();
    let logs = std::process::Command::new("docker")
        .args(["logs", &mgr.egress_proxy_name()])
        .output()
        .unwrap();
    std::env::remove_var("SDB_EGRESS_FILTER");
    mgr.cleanup();
    let _ = std::fs::remove_dir_all(&base);
    assert!(started, "the sidecar did not start");
    assert!(kept, "the sidecar ended while its harness was alive");
    assert!(
        gone,
        "an agent could still spend 30 s after its harness was killed"
    );
    let logs = String::from_utf8_lossy(&logs.stderr).to_string();
    assert!(
        logs.contains("the harness is gone: no more calls"),
        "{logs}"
    );
}

/// The harness of `r161_e3_an_agent_ends_with_its_harness`.
#[test]
fn r161_e3_driver() {
    let Ok(net) = std::env::var("SDB_R161_NET") else {
        return;
    };
    let work = PathBuf::from(std::env::var(WORK_ENV).expect("work"));
    let _proxy = BillingProxy::start(Some(&net), &work, "http://127.0.0.1:9").expect("the sidecar");
    std::fs::write(work.join("up"), "").unwrap();
    std::thread::sleep(Duration::from_secs(120));
}

/// The child entry of `r90_m4_inspect_blip_is_not_a_death`.
#[test]
fn r90_m4_inspect_driver() {
    if std::env::var("SDB_R90_INSPECT_DRIVER").ok().as_deref() != Some("1") {
        return;
    }
    let bin = std::env::var(BIN_ENV).expect("bin");
    let work = PathBuf::from(std::env::var(WORK_ENV).expect("work"));
    let old_path = std::env::var("PATH").unwrap_or_default();
    std::env::set_var("PATH", format!("{bin}:{old_path}"));
    std::env::set_var("SDB_COVTEST_STATE", work.join("state-inspect"));
    let log = work.join("billed.jsonl");
    std::env::set_var("SDB_COVTEST_SCENARIO", "inspect_blip");
    let proxy = BillingProxy {
        name: "covtest-egress".to_string(),
        log: log.clone(),
        start_offset: 0,
        url: String::new(),
        stale: Vec::new(),
        _alive: None,
    };
    assert!(
        !proxy.exited(),
        "one inspect failure must not read as the sidecar's death"
    );
    std::env::set_var("SDB_COVTEST_SCENARIO", "inspect_dead");
    let dead = BillingProxy {
        name: "covtest-egress".to_string(),
        log,
        start_offset: 0,
        url: String::new(),
        stale: Vec::new(),
        _alive: None,
    };
    assert!(dead.exited(), "a running=false inspect is a death");
    std::env::set_var("SDB_COVTEST_SCENARIO", "inspect_removed");
    let removed = BillingProxy {
        name: "covtest-egress".to_string(),
        log: work.join("billed.jsonl"),
        start_offset: 0,
        url: String::new(),
        stale: Vec::new(),
        _alive: None,
    };
    assert!(removed.exited(), "a removed sidecar is a death");
    println!("inspect blip scenarios passed");
}

/// Re-exec'd child entry point: the parent sets DRIVER_ENV, so a normal
/// suite run is a no-op.
#[test]
fn fake_docker_driver() {
    if std::env::var(DRIVER_ENV).ok().as_deref() != Some("1") {
        return;
    }
    oc_driver();
}

/// Parent-side scenario launcher: writes the fake `docker` and runs the
/// driver in a child process so PATH/HOME mutations never leak into the
/// parallel test suite.
#[test]
fn test_opencode_runner_fake_docker_scenarios() {
    let _env = r85_env_lock();
    let root = std::env::temp_dir().join(format!("covtest-oc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("bin")).unwrap();
    let docker = root.join("bin/docker");
    std::fs::write(&docker, FAKE_DOCKER).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "sandbox::opencode::tests::fake_docker_driver",
            "--nocapture",
        ])
        .env(DRIVER_ENV, "1")
        .env(BIN_ENV, root.join("bin"))
        .env(WORK_ENV, &root)
        .output()
        .expect("spawn fake-docker driver child");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "fake-docker opencode driver failed:\n{stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("fake-docker opencode scenarios passed"),
        "driver must report its scenarios; got:\n{stdout}\n{stderr}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// R86 F3: a $0.97 ticket's session states the scaled turn limit
/// (`Max turns: 1455`) in the runner's log. The fake-docker child keeps
/// PATH/HOME out of the parallel suite.
#[test]
fn r86_f3_the_session_states_the_scaled_limit() {
    // The child must not inherit another test's SDB_EGRESS_FILTER; the
    // R85 tests set it under this lock.
    let _env = r85_env_lock();
    if std::env::var(R86_DRIVER_ENV).ok().as_deref() == Some("1") {
        let bin = std::env::var(BIN_ENV).expect("SDB_COVTEST_OC_BIN");
        let work = PathBuf::from(std::env::var(WORK_ENV).expect("SDB_COVTEST_OC_WORK"));
        let old_path = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", format!("{bin}:{old_path}"));
        let home = work.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::env::set_var("HOME", &home);
        let root = work.join("r86-f3");
        std::fs::create_dir_all(&root).unwrap();
        let turns = crate::scoring::ticket_turns(200, 0.97);
        assert_eq!(turns, 1455, "a $0.97 ticket's scaled turns");
        let (res, logs) = run_oc_scenario("success", &root, covtest_limits(turns, 1.0, 10), None);
        res.expect("the fake session must succeed");
        assert!(
            logs.iter().any(|l| l.contains("Max turns: 1455")),
            "the session does not state the scaled limit: {logs:?}"
        );
        assert!(
            logs.iter().any(|l| l.contains("max_turns=1455")),
            "the telemetry does not state the scaled limit: {logs:?}"
        );
        println!("r86-f3 session limit passed");
        return;
    }
    let root = std::env::temp_dir().join(format!("covtest-oc-r86f3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("bin")).unwrap();
    let docker = root.join("bin/docker");
    std::fs::write(&docker, FAKE_DOCKER).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "sandbox::opencode::tests::r86_f3_the_session_states_the_scaled_limit",
            "--nocapture",
        ])
        .env(R86_DRIVER_ENV, "1")
        .env(BIN_ENV, root.join("bin"))
        .env(WORK_ENV, &root)
        .output()
        .expect("spawn the r86 f3 child");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "the r86 f3 child failed:\n{stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("r86-f3 session limit passed"),
        "{stdout}\n{stderr}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// R142 C3: the model of an sdb-os cell works in the sdb-os image and gets
/// its instructions; an sdb-sql cell keeps its own. The fake `docker` notes
/// its arguments.
#[test]
fn r142_c3_each_campaign_starts_its_own_image() {
    let _env = r85_env_lock();
    const DRIVER: &str = "SDB_COVTEST_R142_DRIVER";
    if std::env::var(DRIVER).ok().as_deref() == Some("1") {
        let bin = std::env::var(BIN_ENV).unwrap();
        let work = PathBuf::from(std::env::var(WORK_ENV).unwrap());
        let old_path = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", format!("{bin}:{old_path}"));
        std::env::set_var("HOME", work.join("home"));
        std::fs::create_dir_all(work.join("home")).unwrap();
        let (res, _) = run_oc_scenario("success", &work, covtest_limits(10, 1.0, 10), None);
        res.expect("the fake session must succeed");
        println!("r142-c3 session passed");
        return;
    }
    for (task, image, other, says, never) in [
        (
            "sql",
            "subdollar-sandbox",
            "subdollar-sandbox-os",
            "ref-sql",
            "qemu",
        ),
        (
            "os",
            "subdollar-sandbox-os",
            "subdollar-sandbox",
            "qemu",
            "5480",
        ),
    ] {
        let root =
            std::env::temp_dir().join(format!("covtest-oc-r142c3-{task}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let noted = FAKE_DOCKER.replacen(
            "#!/bin/sh\n",
            "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\" >> \"$SDB_COVTEST_OC_WORK/args\"; done\n",
            1,
        );
        let docker = root.join("bin/docker");
        std::fs::write(&docker, noted).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "sandbox::opencode::tests::r142_c3_each_campaign_starts_its_own_image",
                "--nocapture",
            ])
            .env(DRIVER, "1")
            .env("SDB_COVTEST_TASK", task)
            .env(BIN_ENV, root.join("bin"))
            .env(WORK_ENV, &root)
            .output()
            .expect("spawn the r142 child");
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() && stdout.contains("r142-c3 session passed"),
            "{task}: the child failed:\n{stdout}\n{stderr}"
        );
        let args = std::fs::read_to_string(root.join("args")).unwrap();
        assert!(
            args.lines().any(|l| l == image),
            "{task}: not {image}: {args}"
        );
        assert!(!args.lines().any(|l| l == other), "{task}: ran {other}");
        // The session removes its AGENTS.md; write one from the same inputs.
        let kind = crate::config::TaskType::from_name(task).unwrap();
        let (port, cmd, snippet) = OpenCodeRunner::agents_md_inputs(Some(kind), "", 0);
        OpenCodeRunner::write_agents_md(kind, &root, &snippet, port, &cmd, "high");
        let md = std::fs::read_to_string(root.join("AGENTS.md")).unwrap();
        for text in [&args, &md] {
            assert!(text.contains(says), "{task} never says {says}: {text}");
            assert!(!text.contains(never), "{task} says {never}: {text}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// R82 F2/F3: the stub-backed session helpers. The stub is the local
/// OpenRouter chat-completions server (`scripts/opencode-stub.py`); the
/// container uses `--network=host`, so `127.0.0.1:<port>` is the host's
/// stub. Nothing is billed and no network is touched.
fn r82_free_port() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let p = l.local_addr().unwrap().port();
    drop(l);
    p
}

struct R82Stub(std::process::Child);
impl Drop for R82Stub {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn r82_start_stub(case: &str, log: &std::path::Path) -> (R82Stub, u16) {
    let port = r82_free_port();
    let stub = crate::config::get_repo_root().join("scripts/opencode-stub.py");
    let child = std::process::Command::new("python3")
        .arg(&stub)
        .arg(port.to_string())
        .arg(log)
        .arg(case)
        .spawn()
        .expect("start the stub");
    let stub = R82Stub(child);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return (stub, port);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("the stub did not start on port {port}");
}

fn r82_config(port: u16, bare: &str) -> String {
    // R82-1: the test runs the config the runner actually sends. The
    // stub's baseURL goes in the production plural `providers` schema's
    // `settings` (round 79's path), so the per-model pin and the effort
    // variants are the ones under test.
    let mut cfg: serde_json::Value =
        serde_json::from_str(&OpenCodeRunner::variant_config_json(bare))
            .expect("the runner config");
    cfg["providers"]["openrouter"]["settings"] = serde_json::json!({
        "baseURL": format!("http://127.0.0.1:{port}")
    });
    cfg.to_string()
}

fn r82_run_opencode(
    base: &std::path::Path,
    cfg: &str,
    model_arg: &str,
    session: &str,
    title: bool,
) {
    let ws = base.join("ws");
    let cfg_dir = base.join("cfg");
    let data = base.join("data");
    for d in [&ws, &cfg_dir, &data] {
        std::fs::create_dir_all(d).unwrap();
    }
    let mut args: Vec<String> = vec![
        "run".into(),
        "--rm".into(),
        "--network=host".into(),
        "-v".into(),
        format!("{}:/workspace", ws.display()),
        "-v".into(),
        format!("{}:/home/ubuntu/.config/opencode", cfg_dir.display()),
        "-v".into(),
        format!("{}:/home/ubuntu/.local/share/opencode", data.display()),
        "-w".into(),
        "/workspace".into(),
        "-e".into(),
        "HOME=/home/ubuntu".into(),
        "-e".into(),
        "OPENROUTER_API_KEY=dummy".into(),
        "-e".into(),
        format!("OPENCODE_CONFIG_CONTENT={cfg}"),
        "subdollar-sandbox".into(),
        "opencode".into(),
        "run".into(),
        "--standalone".into(),
        "--format".into(),
        "json".into(),
        "--session".into(),
        session.into(),
        "-m".into(),
        model_arg.into(),
        "--auto".into(),
    ];
    if title {
        args.push("--title".into());
        args.push("sdb-r82-test".into());
    }
    args.push("--".into());
    args.push(
        "Use the shell tool once: run `echo probe-forty-two`, then reply with its output.".into(),
    );
    let out = std::process::Command::new("docker")
        .args(&args)
        .output()
        .expect("docker run opencode");
    assert!(
        out.status.success(),
        "opencode failed: {}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn r82_bodies(log: &std::path::Path) -> Vec<serde_json::Value> {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let mut out = Vec::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let Some(body) = v.get("body").and_then(|b| b.as_str()) else {
            continue;
        };
        if let Ok(b) = serde_json::from_str::<serde_json::Value>(body) {
            out.push(b);
        }
    }
    out
}

/// R82 F2: every request of a two-turn session (with and without
/// `--title`) carries the career model and its provider pin. The stub's
/// request log is the evidence; no network is used.
#[test]
fn r82_f2_one_model_per_session() {
    let base = r79_temp_dir("r82-f2");
    let model = "openrouter/inclusionai/ling-3.1-flash";
    let bare = "inclusionai/ling-3.1-flash";
    let pin = crate::cost::calculator::provider_for_model(bare).expect("the model's pin");
    for title in [false, true] {
        let tag = if title { "title" } else { "no-title" };
        let log = base.join(format!("requests-{tag}.jsonl"));
        let (_stub, port) = r82_start_stub("tool", &log);
        let cfg = r82_config(port, bare);
        r82_run_opencode(
            &base,
            &cfg,
            &format!("{model}#low"),
            &format!("ses_r82_f2_{tag}"),
            title,
        );
        let bodies = r82_bodies(&log);
        assert!(!bodies.is_empty(), "{tag}: the stub saw no request");
        for body in &bodies {
            assert_eq!(
                body.get("model").and_then(|m| m.as_str()),
                Some(bare),
                "{tag}: a request used another model: {body}"
            );
            assert_eq!(
                body.pointer("/provider/only")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>()),
                Some(vec![pin.as_str()]),
                "{tag}: a request lacks the {pin} pin: {body}"
            );
            assert_eq!(
                body.pointer("/provider/order")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>()),
                Some(vec![pin.as_str()]),
                "{tag}: a request lacks the {pin} order: {body}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// R82 F3: `#low` and `#high` reach the request body as
/// `reasoning.effort`; the stub's log is the evidence.
#[test]
fn r82_f3_effort_reaches_the_request() {
    let base = r79_temp_dir("r82-f3");
    let model = "openrouter/inclusionai/ling-3.1-flash";
    let bare = "inclusionai/ling-3.1-flash";
    for effort in ["low", "high"] {
        let log = base.join(format!("requests-{effort}.jsonl"));
        let (_stub, port) = r82_start_stub("tool", &log);
        let cfg = r82_config(port, bare);
        r82_run_opencode(
            &base,
            &cfg,
            &format!("{model}#{effort}"),
            &format!("ses_r82_f3_{effort}"),
            false,
        );
        let bodies = r82_bodies(&log);
        assert!(!bodies.is_empty(), "{effort}: the stub saw no request");
        assert!(
            bodies
                .iter()
                .any(|b| b.pointer("/reasoning/effort").and_then(|v| v.as_str()) == Some(effort)),
            "{effort}: no request body carries reasoning.effort: {bodies:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&base);
}

// ---------------------------------------------------------------------------
// R89 F3: the model's own words never trip the billing fault.
// ---------------------------------------------------------------------------

/// The effects of one event line (as the runner maps it).
fn r89_effects(event: &str) -> OpenCodeEventEffects {
    let v = ev(event);
    let raw = serde_json::to_string(&v).unwrap();
    let (_, effects) =
        OpenCodeRunner::opencode_event_lines(&v, &raw, 1, 200, 0.0, 0, "openai/gpt-6-luna", 0.99);
    effects
}

/// R89 F3: ticket 18's prose (auth, limits) is never a provider fault.
#[test]
fn r89_f3_prose_never_trips_billing() {
    for prose in [
        "reject unauthorized connections with ERR auth",
        "add a connection rate limit",
        "too many requests from one client",
    ] {
        let e = r89_effects(&format!(r#"{{"type":"text","part":{{"text":"{prose}"}}}}"#));
        assert!(
            e.billing.is_none(),
            "the prose {prose:?} tripped the billing fault: {:?}",
            e.billing
        );
        assert!(
            !e.rate_limited,
            "the prose {prose:?} set the rate-limit flag"
        );
    }
}

/// R89 F3: real provider errors still trip; an exhausted 429 is a provider
/// fault (a rate-limited no-op session), a retrying one is transient.
#[test]
fn r89_f3_real_provider_errors_still_trip() {
    for (event, kind) in [
        (
            r#"{"type":"error","error":{"type":"provider.billing","message":"402 Payment Required"}}"#,
            "402",
        ),
        (
            r#"{"type":"error","error":{"type":"provider.auth","message":"401 Unauthorized"}}"#,
            "401",
        ),
        (
            r#"{"type":"error","error":{"message":"Insufficient credits: this request requires more credits"}}"#,
            "billing",
        ),
    ] {
        let e = r89_effects(event);
        let reason = e.billing.unwrap_or_default();
        assert!(
            reason.to_lowercase().contains(kind),
            "the {kind} event did not trip: {reason:?}"
        );
    }
    // A 429 the session ends on is a provider fault; a retrying one is not.
    assert!(matches!(
        crate::sandbox::agent::classify_billing_error("Retrying (10/10): 429 Too Many Requests"),
        Some(crate::sandbox::agent::BillingSignal::Fault(_))
    ));
    assert!(matches!(
        crate::sandbox::agent::classify_billing_error("Retrying (1/10): 429 Too Many Requests"),
        Some(crate::sandbox::agent::BillingSignal::RateLimited)
    ));
    assert!(
        OpenCodeRunner::is_throttled_noop(true, 0, 0),
        "a rate-limited no-op session is a provider fault"
    );
    assert!(
        !OpenCodeRunner::is_throttled_noop(true, 100, 0),
        "a session that did work is not a throttle no-op"
    );
}

/// R90-1: a marker an earlier session left open is moved aside at the
/// next session's start, so it can never make that session wait the full
/// 90 s; this session's own timed-out marker is moved aside at the deadline.
#[test]
fn r90_m4_stale_marker_does_not_delay_the_next_session() {
    let _env = r85_env_lock();
    let dir = std::env::temp_dir().join(format!("r90-m4-stale-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("billed.jsonl");
    std::fs::write(&log, "").unwrap();
    let open = dir.join("billed.jsonl.open");
    std::fs::create_dir_all(&open).unwrap();
    std::fs::write(open.join("old-call"), "POST /api/v1/chat\n").unwrap();
    let old_filter = std::env::var_os("SDB_EGRESS_FILTER");
    std::env::remove_var("SDB_EGRESS_FILTER");
    std::env::remove_var("SDB_OPENCODE_BASE_URL");
    let proxy = BillingProxy::start(None, &dir, "http://unused").expect("standalone start");
    if let Some(v) = old_filter {
        std::env::set_var("SDB_EGRESS_FILTER", v);
    }
    assert_eq!(proxy.stale, vec!["old-call".to_string()]);
    assert!(
        !open.join("old-call").exists(),
        "the earlier session's marker is still live"
    );
    assert!(
        dir.join("billed.jsonl.lost/old-call").exists(),
        "the stale marker is not kept as evidence"
    );
    let t0 = std::time::Instant::now();
    let still = proxy.wait_idle(std::time::Duration::from_secs(2));
    assert!(
        still.is_empty(),
        "the stale marker was waited for: {still:?}"
    );
    assert!(
        t0.elapsed() < std::time::Duration::from_secs(1),
        "the next session waited {:?} on a stale marker",
        t0.elapsed()
    );
    // This session's own call that outlives the deadline is moved aside
    // at the deadline, named, and kept.
    std::fs::write(open.join("this-call"), "POST /api/v1/chat\n").unwrap();
    let t0 = std::time::Instant::now();
    let still = proxy.wait_idle(std::time::Duration::from_millis(50));
    assert_eq!(still, vec!["this-call".to_string()]);
    assert!(t0.elapsed() < std::time::Duration::from_secs(1));
    assert!(!open.join("this-call").exists());
    assert!(dir.join("billed.jsonl.lost/this-call").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// R93 G4: the reconcile and bill lines are logged after READY too (the
/// pump used to stop at READY and drop them).
#[test]
fn r93_g4_audit_lines_after_ready() {
    let _env = R85_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let root = std::env::temp_dir().join(format!("r93-g4-ready-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("bin")).unwrap();
    let docker = root.join("bin/docker");
    std::fs::write(&docker, FAKE_DOCKER).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let old_path = std::env::var("PATH").unwrap_or_default();
    std::env::set_var(
        "PATH",
        format!("{}:{}", root.join("bin").display(), old_path),
    );
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let old_home = std::env::var("HOME").ok();
    std::env::set_var("HOME", &home);
    let (res, logs) = run_oc_scenario_opts(
        "ready",
        &root,
        covtest_limits(10, 1.0, 10),
        None,
        None,
        false,
        true,
    );
    std::env::set_var("PATH", old_path);
    match old_home {
        Some(h) => std::env::set_var("HOME", h),
        None => std::env::remove_var("HOME"),
    }
    if let Err(e) = &res {
        eprintln!("READY failed: {e}; logs: {logs:?}");
    }
    res.expect("READY conclusion must be Ok");
    assert!(
        logs.iter().any(|l| l.contains("[BILLED]")),
        "no [BILLED] after READY: {logs:?}"
    );
    assert!(
        logs.iter().any(|l| l.contains("[COST]")),
        "no [COST] after READY: {logs:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// R100 B1 child: fake sessions that end on a dead connection.
#[test]
fn r100_b1_transport_driver() {
    if std::env::var(DRIVER_ENV).ok().as_deref() != Some("r100") {
        return;
    }
    let work = PathBuf::from(std::env::var(WORK_ENV).unwrap());
    let old = std::env::var("PATH").unwrap_or_default();
    std::env::set_var("PATH", format!("{}:{old}", std::env::var(BIN_ENV).unwrap()));
    let home = work.join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::env::set_var("HOME", &home);
    let root = work.join("scenarios");
    std::fs::create_dir_all(&root).unwrap();
    let run = |name: &str| {
        let (res, logs) = run_oc_scenario(name, &root, covtest_limits(50, 1.0, 10), None);
        let retries = logs
            .iter()
            .filter(|l| l.contains("[RETRY] provider transport error"))
            .count();
        let runs = std::fs::read_to_string(root.join(format!("state-{name}.count"))).unwrap();
        (res, retries, runs)
    };

    let (res, retries, runs) = run("transport_once");
    let st = res.expect("a resumed session concludes");
    assert_eq!((retries, runs.as_str()), (1, "2"));
    assert_eq!(st.steps_taken, 3, "the stats cover both attempts");

    for name in ["transport_dead", "transport_exit0"] {
        let (res, retries, runs) = run(name);
        let err = res.expect_err("a dead transport is a fault");
        let fault = err
            .downcast_ref::<OmpProviderFaultError>()
            .unwrap_or_else(|| panic!("{name}: not a provider fault: {err}"));
        assert!(fault.started, "{name}");
        // R102 D3d: only the DNS failure names our own egress proxy.
        assert_eq!(fault.local_egress, name == "transport_dead", "{name}");
        assert_eq!((retries, runs.as_str()), (2, "3"), "{name}");
    }

    let (res, retries, runs) = run("transport_recovered");
    let err = res.expect_err("exit 3 after progress is an ordinary crash");
    assert!(err.downcast_ref::<OmpExecutionError>().is_some(), "{err}");
    assert_eq!((retries, runs.as_str()), (0, "1"));

    let (res, retries, runs) = run("transport_ready");
    res.expect("READY concludes the session");
    assert_eq!((retries, runs.as_str()), (0, "1"));
    println!("r100 transport scenarios passed");
}

/// R100 B1: a session that ends on a dead connection is resumed, twice at
/// most, then a provider fault; a recovered or finished one is neither.
#[test]
fn r100_b1_transport_error_resumes() {
    let _env = r85_env_lock();
    let root = std::env::temp_dir().join(format!("covtest-r100-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("bin")).unwrap();
    let docker = root.join("bin/docker");
    std::fs::write(&docker, FAKE_DOCKER).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "sandbox::opencode::tests::r100_b1_transport_driver",
            "--nocapture",
        ])
        .env(DRIVER_ENV, "r100")
        .env(BIN_ENV, root.join("bin"))
        .env(WORK_ENV, &root)
        .output()
        .expect("spawn the driver child");
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{text}");
    assert!(text.contains("r100 transport scenarios passed"), "{text}");
    let _ = std::fs::remove_dir_all(&root);
}

/// R100 B1: the pipeline reads a dead session as a provider fault, with
/// the marker the grid retries on.
#[test]
fn r100_b1_dead_session_is_fault() {
    let err = anyhow::Error::new(OmpProviderFaultError {
        reason: "provider transport failed after 2 resumes".to_string(),
        partial_stats: Default::default(),
        started: true,
        local_egress: false,
    });
    let (billing, provider_fault, _) = crate::pipeline::agent_error_end_for_test(&err);
    assert!(billing.is_none());
    assert!(
        crate::pipeline::provider_fault_line(&provider_fault.unwrap())
            .starts_with("provider transport: ")
    );
}

/// R100-8: a poisoned env lock is recovered by the next test.
#[test]
fn r100_b6_poisoned_lock_only_its_test() {
    let _ = std::panic::catch_unwind(|| {
        let _guard = r85_env_lock();
        panic!("poison the lock");
    });
    let _guard = r85_env_lock();
    assert!(R85_ENV_LOCK.is_poisoned());
}

/// R108 S2: the host reads of a candidate's files never follow a link and
/// never block on a FIFO; the profile/judge/archive/docker/opencode paths
/// and the stale-dir sweep are all covered.
#[test]
fn r108_s2_host_reads_refuse_links_and_fifos() {
    use crate::report::archive::RunArchiver;
    use crate::report::judge::RunJudge;
    use std::time::Duration;

    fn mkfifo(path: &std::path::Path) {
        let c = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    }

    let base = std::env::temp_dir().join(format!("r108-s2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let ws = base.join("workspace");
    std::fs::create_dir_all(&ws).unwrap();
    let secret = base.join("secret.txt");
    std::fs::write(&secret, "HOST-ONLY\n").unwrap();
    std::os::unix::fs::symlink(&secret, ws.join("link.rs")).unwrap();
    mkfifo(&ws.join("fifo.rs"));
    std::fs::write(ws.join("ok.rs"), "fn ok() {}\n").unwrap();

    // The judge: the link's host text and the FIFO never reach the prompt.
    let files = RunJudge::collect_workspace(&ws);
    let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    assert!(!names.contains(&"link.rs"), "a link was read: {names:?}");
    assert!(!names.contains(&"fifo.rs"), "a fifo was read: {names:?}");
    assert!(
        files
            .iter()
            .any(|(n, c)| n == "ok.rs" && c.contains("fn ok")),
        "the regular file was not read: {files:?}"
    );
    assert!(
        files.iter().all(|(_, c)| !c.contains("HOST-ONLY")),
        "a host file leaked through a link"
    );

    // The archive copy: a link and a FIFO are skipped, the regular file is
    // copied.
    let dst = base.join("copy");
    RunArchiver::copy_dir_recursive(&ws, &dst).unwrap();
    assert!(!dst.join("link.rs").exists());
    assert!(!dst.join("fifo.rs").exists());
    assert_eq!(
        std::fs::read_to_string(dst.join("ok.rs")).unwrap(),
        "fn ok() {}\n"
    );

    // The GUI read: link and FIFO are refused; the regular file is read.
    let runs = base.join("runs");
    let run_ws = runs.join("run").join("workspace");
    std::fs::create_dir_all(&run_ws).unwrap();
    std::os::unix::fs::symlink(&secret, run_ws.join("link.rs")).unwrap();
    mkfifo(&run_ws.join("fifo.rs"));
    std::fs::write(run_ws.join("ok.rs"), "fn ok() {}\n").unwrap();
    assert!(RunArchiver::get_workspace_file(&runs, "run", "link.rs").is_none());
    assert!(RunArchiver::get_workspace_file(&runs, "run", "fifo.rs").is_none());
    assert_eq!(
        RunArchiver::get_workspace_file(&runs, "run", "ok.rs").as_deref(),
        Some("fn ok() {}\n")
    );

    // The stale sweep: `.perf` is not a staging dir; `x.tmp` is.
    let stale = base.join("stale");
    std::fs::create_dir_all(stale.join(".perf")).unwrap();
    std::fs::create_dir_all(stale.join("x.tmp")).unwrap();
    RunArchiver::cleanup_stale_tmp_dirs_older_than(&stale, Duration::ZERO);
    assert!(
        stale.join(".perf").is_dir(),
        "a dot directory was deleted as staging"
    );
    assert!(
        !stale.join("x.tmp").exists(),
        "the .tmp staging dir survived"
    );

    // Docker's Cargo/start read: a link or FIFO is a clear violation, not a
    // block and not a host read.
    let proj = base.join("proj");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(
        proj.join("Cargo.toml"),
        "[package]\nname = \"x\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::os::unix::fs::symlink(&secret, proj.join("start.sh")).unwrap();
    let why = crate::sandbox::docker::SandboxManager::rust_workspace_violation(&proj)
        .expect("a start.sh link is a violation");
    assert!(why.contains("start.sh"), "{why}");
    assert!(!why.contains("HOST-ONLY"), "{why}");
    std::fs::remove_file(proj.join("start.sh")).unwrap();
    mkfifo(&proj.join("start.sh"));
    let why = crate::sandbox::docker::SandboxManager::rust_workspace_violation(&proj)
        .expect("a start.sh fifo is a violation");
    assert!(why.contains("start.sh"), "{why}");

    // opencode.db: a link and a FIFO are refused without blocking.
    let mut stats = OmpSessionStats::default();
    let mut logs = Vec::new();
    let link_db = base.join("opencode-link.db");
    std::os::unix::fs::symlink(&secret, &link_db).unwrap();
    OpenCodeRunner::reconcile_db_usage(&link_db, &mut stats, "m", &mut |l| logs.push(l));
    assert!(
        logs.iter().any(|l| l.contains("not a regular file")),
        "a db link was not refused: {logs:?}"
    );
    let fifo_db = base.join("opencode-fifo.db");
    mkfifo(&fifo_db);
    logs.clear();
    OpenCodeRunner::reconcile_db_usage(&fifo_db, &mut stats, "m", &mut |l| logs.push(l));
    assert!(
        logs.iter().any(|l| l.contains("not a regular file")),
        "a db fifo was not refused: {logs:?}"
    );

    let _ = std::fs::remove_dir_all(&base);
}
