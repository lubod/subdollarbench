//! R150: what the public pages say, and that each number means one thing.
use super::tests::*;
use super::*;

/// The board's row of one model, up to the next one.
fn row<'a>(html: &'a str, model: &str) -> &'a str {
    model_row_html(html, model)
}

/// The visible text with single spaces, and none before punctuation.
fn words(html: &str) -> String {
    let text: Vec<String> = visible_text(html)
        .split_whitespace()
        .map(str::to_string)
        .collect();
    text.join(" ").replace(" ,", ",").replace(" :", ":")
}

/// R150 F1: a row's cost is its median career's at list price, and points
/// divided by it are the row's pts/$; the bill only adds a note.
#[test]
fn r150_f1_cost_is_one_career() {
    let (base, runs, out) = fixture("r150f1cost");
    for (k, p) in [10.0, 15.0, 18.0].iter().enumerate() {
        career(
            &runs,
            &format!("a{k}"),
            "A",
            [*p; 4],
            [0.05, 0.05, 0.05, 0.10],
        );
        for phase in 1..=4 {
            set_billed(&runs, &format!("a{k}"), phase, 0.20);
        }
    }
    export(runs.to_str().unwrap(), out.to_str().unwrap()).unwrap();
    let html = read(&out.join("index.html"));
    let row = row(&html, "A");
    let cell = &row[pos(row, "<td class=\"num col-spend\">")..];
    let cell = &cell[..pos(cell, "</td>")];
    assert!(cell.contains(">$0.25</span>"), "one career: {cell}");
    assert!(
        cell.contains("<span class=\"ratio\">billed 3.20×</span>"),
        "the bill is a note: {cell}"
    );
    // 60 points for $0.25.
    assert!(row.contains("class=\"hero\">60.0 / 76"), "{row}");
    assert!(row.contains(">240.0 pts/$<"), "points by that cost: {row}");
    let _ = fs::remove_dir_all(&base);
}

/// R150 F1: the Careers card gives the money the provider charged.
#[test]
fn r150_f1_card_is_billed() {
    let (base, runs, out) = fixture("r150f1card");
    for k in 0..3 {
        career(&runs, &format!("a{k}"), "A", [15.0; 4], [0.05; 4]);
        for phase in 1..=4 {
            set_billed(&runs, &format!("a{k}"), phase, 0.10);
        }
    }
    export(runs.to_str().unwrap(), out.to_str().unwrap()).unwrap();
    let html = read(&out.join("index.html"));
    let card = &html[pos(&html, "data-card=\"careers\"")..];
    let card = &card[..pos(card, "</div></div>")];
    assert!(card.contains("$1.20 billed in total"), "3 × $0.40: {card}");
    let _ = fs::remove_dir_all(&base);
}

/// R150 F1: a share is rounded, not cut: 2 of 3 is 67 %.
#[test]
fn r150_f1_share_is_rounded() {
    let (base, runs, out) = fixture("r150f1share");
    for k in 0..3 {
        career(&runs, &format!("a{k}"), "A", [15.0; 4], [0.05; 4]);
    }
    fail_ticket(&runs, "a1", 9);
    export(runs.to_str().unwrap(), out.to_str().unwrap()).unwrap();
    let html = read(&out.join("results.html"));
    assert!(
        html.contains("title=\"ticket 9 · passed by 2/3\">67%</td>"),
        "{html}"
    );
    let _ = fs::remove_dir_all(&base);
}

/// R150 F2: the findings name the hardest tickets with their counts, from
/// the careers on the page.
#[test]
fn r150_f2_findings() {
    let (base, runs, out) = fixture("r150f2find");
    for model in ["A", "B"] {
        for k in 0..3 {
            let prefix = format!("{model}{k}");
            career(&runs, &prefix, model, [10.0, 12.0, 22.0, 22.0], [0.05; 4]);
            fail_ticket(&runs, &prefix, 16);
        }
    }
    for prefix in ["A0", "A1", "B0", "B1"] {
        fail_ticket(&runs, prefix, 18);
    }
    fail_ticket(&runs, "A0", 9);
    export(runs.to_str().unwrap(), out.to_str().unwrap()).unwrap();
    let html = read(&out.join("index.html"));
    let found = &html[pos(&html, "<section id=\"findings\"")..];
    let text = words(&found[..pos(found, "</section>")]);
    for part in [
        "No career got all 76 points. The best got 66.",
        "The hardest tickets are: Larger than memory (ticket 16), passed in 0 of 6 careers, and Hostile input and limits (ticket 18), passed in 2 of 6 careers.",
        "Every other ticket was passed in at least 5.",
    ] {
        assert!(text.contains(part), "{part:?} is missing: {text}");
    }
    let _ = fs::remove_dir_all(&base);
}

/// R150 F2: all 21 tickets by name, as the campaign spec has them.
#[test]
fn r150_f2_ticket_names() {
    let (base, runs, out) = fixture("r150f2names");
    for k in 0..3 {
        career(&runs, &format!("a{k}"), "A", [15.0; 4], [0.05; 4]);
    }
    fail_ticket(&runs, "a0", 8);
    export(runs.to_str().unwrap(), out.to_str().unwrap()).unwrap();
    let html = read(&out.join("index.html"));
    let list = &html[pos(&html, "<section id=\"tickets\"")..];
    let list = &list[..pos(list, "</section>")];
    let spec: Value =
        serde_json::from_str(include_str!("../../../campaigns/sdb-sql/campaign.json")).unwrap();
    let tickets: Vec<&Value> = spec["stages"].as_array().unwrap().iter().collect();
    assert_eq!(list.matches("data-ticket=\"").count(), 21, "{list}");
    for t in tickets.iter().filter(|t| t["id"].as_u64() <= Some(20)) {
        let at = pos(list, &format!("data-ticket=\"{}\"", t["id"]));
        let item = &list[at..at + pos(&list[at..], "</li>")];
        let title = esc(t["title"].as_str().unwrap());
        assert!(item.contains(&title), "{title} is missing: {item}");
        let n = if t["id"] == 8 {
            ">2</span>"
        } else {
            ">3</span>"
        };
        assert!(item.contains(n), "the careers that passed it: {item}");
    }
    let _ = fs::remove_dir_all(&base);
}

/// R150 F3: a finished career has no badge, and the legend explains only
/// what is on the page.
#[test]
fn r150_f3_no_dead_labels() {
    let (base, runs, out) = fixture("r150f3dead");
    for k in 0..3 {
        career(&runs, &format!("a{k}"), "A", [15.0; 4], [0.05; 4]);
    }
    fail_ticket(&runs, "a0", 16);
    export(runs.to_str().unwrap(), out.to_str().unwrap()).unwrap();
    let html = read(&out.join("index.html"));
    let row = row(&html, "A");
    assert!(!row.contains(">done<"), "no done badge: {row}");
    let legend = &html[pos(&html, "<div class=\"legend\">")..];
    let legend = visible_text(&legend[..pos(legend, "</div>")]);
    assert!(
        legend.contains("passed") && legend.contains("failed"),
        "the two states on the page: {legend}"
    );
    for gone in ["running", "not reached", "smaller", "our fault", "skipped"] {
        assert!(
            !legend.contains(gone),
            "{gone} is not on the page: {legend}"
        );
    }
    let _ = fs::remove_dir_all(&base);
}

/// R150 F3: the speed of each workload is text in the open row, not a
/// tooltip a phone can't show; W4 is the mean of its two loads.
#[test]
fn r150_f3_speed_is_text() {
    let (base, runs, out) = fixture("r150f3speed");
    career(&runs, "a", "A", [15.0; 4], [0.05; 4]);
    set_career_perf(
        &runs,
        "a",
        0.45,
        serde_json::json!([
            {"id": "W1", "metric": "latency", "reference": 1.0, "candidate": 4.0, "ratio": 0.25, "correct": true},
            {"id": "W4", "metric": "throughput", "reference": 100.0, "candidate": 90.0, "ratio": 0.9, "correct": false, "note": "not durable"}
        ]),
    );
    export_all(runs.to_str().unwrap(), out.to_str().unwrap()).unwrap();
    let html = read(&out.join("index.html"));
    let more = &html[pos(&html, "<tr class=\"more-row\">")..];
    let speed = &more[pos(more, "<div class=\"speed\">")..];
    let text = visible_text(&speed[..pos(speed, "</table>")]);
    for part in [
        "Find one row",
        "1.0 ms",
        "4.0 ms",
        "0.25×",
        "Safe inserts, mean of 1 and 8 clients",
        "counts as 0.1×: not durable",
    ] {
        assert!(text.contains(part), "{part:?} is missing: {text}");
    }
    let _ = fs::remove_dir_all(&base);
}

fn results_page(name: &str) -> (PathBuf, String) {
    let (base, runs, out) = fixture(name);
    for model in ["A", "B"] {
        for k in 0..3 {
            career(&runs, &format!("{model}{k}"), model, [15.0; 4], [0.05; 4]);
        }
    }
    export(runs.to_str().unwrap(), out.to_str().unwrap()).unwrap();
    let html = read(&out.join("results.html"));
    (base, html)
}

/// R150 F4: the reader's questions first; every nav link has a target.
#[test]
fn r150_f4_sections() {
    let (base, html) = results_page("r150f4sections");
    let ids: Vec<&str> = html
        .split("<section id=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .collect();
    assert_eq!(ids, ["points", "tickets", "cost", "measured", "experts"]);
    let nav = &html[pos(&html, "<nav class=\"section-nav\"")..];
    let nav = &nav[..pos(nav, "</nav>")];
    let links: Vec<&str> = nav
        .split("href=\"#")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .collect();
    assert_eq!(links, ids, "the nav follows the page");
    let _ = fs::remove_dir_all(&base);
}

/// R150 F4: tables for experts are folded, and closed.
#[test]
fn r150_f4_folded() {
    let (base, html) = results_page("r150f4folded");
    for id in ["careers", "head-to-head", "variance"] {
        let at = pos(&html, &format!("<details class=\"fold\" id=\"{id}\">"));
        let fold = &html[at..at + pos(&html[at..], "</details>")];
        assert!(fold.contains("<table>"), "{id} holds its table: {fold}");
    }
    assert!(!html.contains(" open>"), "nothing starts open: {html}");
    let _ = fs::remove_dir_all(&base);
}

/// R150 F5: both pages link to the method, not to the first spec, and the
/// file is there.
#[test]
fn r150_f5_method_link() {
    let (base, runs, out) = fixture("r150f5");
    career(&runs, "a", "A", [15.0; 4], [0.05; 4]);
    export(runs.to_str().unwrap(), out.to_str().unwrap()).unwrap();
    for page in ["index.html", "results.html"] {
        let html = read(&out.join(page));
        assert!(html.contains("/blob/master/docs/METHOD.md\""), "{page}");
        assert!(!html.contains("PROPOSAL"), "{page} links the old spec");
    }
    let method = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/METHOD.md");
    assert!(method.is_file(), "docs/METHOD.md is missing");
    let _ = fs::remove_dir_all(&base);
}
