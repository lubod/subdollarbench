//! R151: comments on each model, a shorter results page, clearer squares.
use super::tests::*;
use super::*;

/// Three careers of one model at `high`, each phase worth a quarter.
fn three(runs: &Path, model: &str, points: [f64; 3]) {
    for (k, p) in points.iter().enumerate() {
        let prefix = format!("a{k}");
        career(runs, &prefix, model, [p / 4.0; 4], [0.05; 4]);
        for phase in 1..=4 {
            set_effort(runs, &prefix, phase, Some("high"));
        }
    }
}

/// R151 F2: the results page is the chart, the tickets, the bill and the
/// setup; the tables that repeated the board are gone.
#[test]
fn r151_f2_results_sections() {
    let (base, runs, out) = fixture("r151f2");
    three(&runs, "openrouter/x/one", [40.0, 44.0, 48.0]);
    for k in 0..3 {
        career(
            &runs,
            &format!("b{k}"),
            "openrouter/x/two",
            [5.0; 4],
            [0.02; 4],
        );
    }
    export(runs.to_str().unwrap(), out.to_str().unwrap()).unwrap();
    let html = read(&out.join("results.html"));
    let ids: Vec<&str> = html
        .split("<section id=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .collect();
    assert_eq!(ids, ["points", "tickets", "cost", "measured"]);
    for gone in [
        "Every career",
        "Model against model",
        "Do the models differ more",
        "For experts",
        "$ per ticket",
        "<details class=\"fold\"",
    ] {
        assert!(!html.contains(gone), "{gone} is still there: {html}");
    }
    let before_setup = &html[..pos(&html, "<section id=\"measured\"")];
    assert_eq!(before_setup.matches("<table").count(), 1, "the tickets");
    // The spread within and between models is our check before publishing.
    let report = variance_report(runs.to_str().unwrap()).unwrap();
    assert!(
        report.contains("points: within a model 4.0 · between models 24.0 · between / within 6.0×"),
        "{report}"
    );
    let _ = fs::remove_dir_all(&base);
}

/// R151 F3: a ticket passed in a later phase earns 40%, so its square has
/// the smaller version's colour, and the legend says both.
#[test]
fn r151_f3_late_pass() {
    let entry = |id: u32, status: &str, points: f64| LadderEntry {
        id,
        title: String::new(),
        status: status.to_string(),
        variant: "full".to_string(),
        points,
        stop_reason: None,
        cause: None,
    };
    let strip = strip_html(&[
        entry(15, "pass", 5.0),
        entry(16, "pass", 2.4),
        entry(17, "pass", 6.0),
        entry(18, "lite", 2.4),
        entry(19, "fail", 0.0),
    ]);
    assert_eq!(
        strip,
        "<div class=\"strip\"><span class=\"sq p\">15</span><span class=\"sq l\">16</span><span class=\"sq p\">17</span><span class=\"sq l\">18</span><span class=\"sq f\">19</span></div>"
    );
    let (base, runs, _out) = fixture("r151f3");
    career(&runs, "a", "m", [10.0; 4], [0.05; 4]);
    let mut cell = careers(runs.to_str().unwrap()).remove(0);
    cell.ladder = vec![entry(16, "pass", 2.4)];
    let legend = visible_text(&legend_html(&[&cell]));
    assert!(
        legend.contains("passed late or in its smaller version: 40% of the points"),
        "{legend}"
    );
    let _ = fs::remove_dir_all(&base);
}

/// R151 F4: no path of our server, no career of 0 points hiding what the
/// others miss, and no "candidate" or "combinations" in a reader's text.
#[test]
fn r151_f4_texts() {
    for (note, says) in [
        ("the candidate answered wrong (query 0)", "a wrong answer"),
        (
            "too slow: the workload deadline passed after 12 queries",
            "too slow to finish",
        ),
        (
            "candidate: no answer within 30s to statement \"SELECT 1\"",
            "no answer in 30 s",
        ),
        (
            "the candidate insert check failed: insert client saw a non-OK answer",
            "the server answered with an error",
        ),
        ("perf run did not start", "the test did not start"),
        ("lost /srv/x", "the test failed"),
        ("not durable: 3 flushes", "not durable: 3 flushes"),
    ] {
        assert_eq!(front::speed_note(note), says, "{note}");
    }

    let mut passed = [2usize; 21];
    passed[16] = 0;
    let text = visible_text(&front::misses_text(&passed, 2, 1));
    assert!(text.contains("1 career scored 0"), "{text}");
    assert!(!text.contains("(0)"), "ticket 0 isn't a miss: {text}");

    let perf = serde_json::from_value(serde_json::json!({
        "workloads": [], "score": null, "error": "workspace /home/someone/runs/x is gone"
    }))
    .unwrap();
    assert_eq!(perf_tooltip(&perf), "the speed test could not run");

    let (base, runs, out) = fixture("r151f4");
    three(&runs, "openrouter/x/one", [40.0, 44.0, 48.0]);
    export(runs.to_str().unwrap(), out.to_str().unwrap()).unwrap();
    let html = read(&out.join("index.html"));
    assert!(!html.contains("combinations of careers"), "{html}");
    let _ = fs::remove_dir_all(&base);
}
