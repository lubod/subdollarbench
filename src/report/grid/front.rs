//! Round 150: the words on the public pages. What is tested, what the
//! careers showed, the tickets by name, a model's speed in plain units and
//! how the ranking works.

use super::*;
use crate::verifier::sql::perfscore::{PerfScore, WRONG_FLOOR};
use std::sync::OnceLock;

/// The one-page method; every page links to it.
pub(super) const METHOD_URL: &str =
    "https://github.com/lubod/subdollarbench/blob/master/docs/METHOD.md";

pub(super) struct Ticket {
    pub id: u32,
    pub title: String,
    pub phase: u32,
    /// The points of a full pass in the ticket's own phase.
    points: f64,
}

pub(super) struct Phase {
    pub id: u32,
    pub title: String,
    pub points: f64,
}

pub(super) struct Ladder {
    pub phases: Vec<Phase>,
    pub tickets: Vec<Ticket>,
}

/// The ladder from the campaign spec this binary was built with, so a page
/// needs no file beside the runs.
pub(super) fn ladder() -> &'static Ladder {
    static LADDER: OnceLock<Ladder> = OnceLock::new();
    LADDER.get_or_init(|| {
        let spec: CampaignSpec =
            serde_json::from_str(include_str!("../../../campaigns/sdb-sql/campaign.json"))
                .expect("the sdb-sql spec parses");
        Ladder {
            phases: spec
                .phases
                .iter()
                .map(|p| Phase {
                    id: p.id,
                    title: p.title.clone(),
                    points: campaign::phase_max_points(p, &spec.stages),
                })
                .collect(),
            tickets: spec
                .stages
                .iter()
                .map(|s| Ticket {
                    id: s.id,
                    title: s.title.clone(),
                    phase: campaign::phase_of(&spec, s.id).map_or(0, |p| p.id),
                    points: f64::from(s.tier),
                })
                .collect(),
        }
    })
}

/// A ticket's name; its number when the spec has none.
pub(super) fn ticket_title(id: u32) -> String {
    ladder()
        .tickets
        .iter()
        .find(|t| t.id == id)
        .map(|t| t.title.clone())
        .unwrap_or_else(|| format!("ticket {id}"))
}

/// How many of these careers passed each ticket.
pub(super) fn passed_by(careers: &[&CareerCell]) -> [usize; 21] {
    let mut passed = [0usize; 21];
    for c in careers {
        for rec in unique_stage_records(&c.stage_records) {
            if rec.passed && rec.id <= 20 {
                passed[rec.id as usize] += 1;
            }
        }
    }
    passed
}

/// A rounded percentage: 2 of 3 is 67.
pub(super) fn share_pct(part: usize, whole: usize) -> usize {
    if whole == 0 {
        0
    } else {
        (part * 100 + whole / 2) / whole
    }
}

/// The colour class of a pass share, the same on both pages.
pub(super) fn share_class(p: usize, n: usize) -> &'static str {
    if p == 0 {
        "agree-none"
    } else if p == n {
        "agree-full"
    } else if p * 2 > n {
        "agree-most"
    } else {
        "agree-some"
    }
}

pub(super) fn about_html() -> String {
    let l = ladder();
    format!(
        "<section class=\"about\"><p>Each model gets one job: build a SQL database server in Rust, using only the standard library. The work comes as <b>{} tickets</b> in <b>{} phases</b>. Every ticket adds to the same code, and what worked before must keep working. A phase may cost at most <b>$0.99</b>. One run through all phases is a <b>career</b>, worth up to {} points. A model needs at least {CAREERS_PER_MODEL} careers to be listed, and its row shows the middle one.</p></section>",
        l.tickets.len(),
        l.phases.len(),
        CAREER_MAX_POINTS as u32,
    )
}

/// What the published careers showed, computed from them.
pub(super) fn findings_html(cells: &[CareerCell], groups: &[&ModelGroup]) -> String {
    let careers: Vec<&CareerCell> = groups
        .iter()
        .flat_map(|g| g.careers.iter().map(|i| &cells[*i]))
        .collect();
    let n = careers.len();
    if n == 0 {
        return String::new();
    }
    let mut items: Vec<String> = Vec::new();

    let perfect: Vec<&&CareerCell> = careers
        .iter()
        .filter(|c| c.points >= CAREER_MAX_POINTS - 0.05)
        .collect();
    if perfect.is_empty() {
        items.push(format!(
            "<b>No career got all {} points.</b> The best got {}.",
            CAREER_MAX_POINTS as u32,
            fmt_pts(careers.iter().map(|c| c.points).fold(0.0, f64::max))
        ));
    } else {
        let mut names: Vec<&str> = Vec::new();
        for g in groups {
            if !names.contains(&g.model.as_str()) && perfect.iter().any(|c| c.model == g.model) {
                names.push(&g.model);
            }
        }
        let names: Vec<String> = names.iter().map(|m| model_name_html(m)).collect();
        items.push(format!(
            "<b>{} of {n} careers got all {} points</b>, from {}.",
            perfect.len(),
            CAREER_MAX_POINTS as u32,
            join_and(&names)
        ));
    }

    let passed = passed_by(&careers);
    let mut order: Vec<usize> = (0..=20).collect();
    order.sort_by_key(|id| (passed[*id], *id));
    let mut hard: Vec<usize> = order
        .iter()
        .copied()
        .filter(|id| passed[*id] * 2 < n)
        .take(3)
        .collect();
    if hard.is_empty() && passed[order[0]] < n {
        hard.push(order[0]);
    }
    if hard.is_empty() {
        items.push("<b>Every career passed every ticket.</b>".to_string());
    } else {
        let named: Vec<String> = hard
            .iter()
            .map(|id| {
                format!(
                    "<b>{}</b> (ticket {id}), passed in {} of {n} careers",
                    esc(&ticket_title(*id as u32)),
                    passed[*id]
                )
            })
            .collect();
        let rest = order
            .iter()
            .filter(|id| !hard.contains(id))
            .map(|id| passed[*id])
            .min()
            .unwrap_or(0);
        items.push(format!(
            "The hardest {}: {}. Every other ticket was passed in at least {rest}.",
            if hard.len() == 1 {
                "ticket is"
            } else {
                "tickets are"
            },
            join_and(&named)
        ));
    }

    // Max against high, for the models with both: who gained and who lost.
    let (mut gained, mut lost): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    for g in groups.iter().filter(|g| g.effort == "max") {
        let Some(h) = groups
            .iter()
            .find(|h| h.effort == "high" && h.model == g.model && h.harness == g.harness)
        else {
            continue;
        };
        let (max, high) = (cells[g.median].points, cells[h.median].points);
        let line = format!(
            "{} ({} to {})",
            model_name_html(&g.model),
            fmt_pts(high),
            fmt_pts(max)
        );
        if max > high {
            gained.push(line);
        } else if max < high {
            lost.push(line);
        }
    }
    let mut effort: Vec<String> = Vec::new();
    if !gained.is_empty() {
        effort.push(format!("scored higher for {}", join_and(&gained)));
    }
    if !lost.is_empty() {
        effort.push(format!(
            "{}lower for {}",
            if gained.is_empty() { "scored " } else { "" },
            join_and(&lost)
        ));
    }
    if !effort.is_empty() {
        items.push(format!(
            "{}Compared with effort high, effort max {}.",
            if lost.is_empty() {
                ""
            } else {
                "<b>More thinking doesn't always help.</b> "
            },
            effort.join(", and ")
        ));
    }
    let items: String = items.iter().map(|i| format!("<li>{i}</li>")).collect();
    format!("<section id=\"findings\" class=\"methodology\"><h2>What we found</h2><ul>{items}</ul></section>")
}

/// The style sheet as the pages carry it: without its comments and indents,
/// which are for whoever edits the file.
pub(super) fn page_css() -> &'static str {
    static CSS: OnceLock<String> = OnceLock::new();
    CSS.get_or_init(|| {
        let mut rest = include_str!("../portal_board.css");
        let mut out = String::with_capacity(rest.len());
        while let Some(start) = rest.find("/*") {
            out.push_str(&rest[..start]);
            rest = rest[start..]
                .find("*/")
                .map(|end| &rest[start + end + 2..])
                .unwrap_or("");
        }
        out.push_str(rest);
        out.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    })
}

/// R150 F6: the model's own name, without the provider and its maker.
pub(super) fn own_name(model: &str) -> &str {
    let short = short_model(model);
    short.split_once('/').map(|(_, name)| name).unwrap_or(short)
}

/// R150 F6: the maker as it writes its name; an unknown one as in the id,
/// and nothing for an id without a maker.
pub(super) fn maker(model: &str) -> &str {
    let Some((maker, _)) = short_model(model).split_once('/') else {
        return "";
    };
    match maker {
        "anthropic" => "Anthropic",
        "baidu" => "Baidu",
        "deepseek" => "DeepSeek",
        "google" => "Google",
        "meta" => "Meta",
        "mistralai" => "Mistral AI",
        "moonshotai" => "Moonshot AI",
        "nvidia" => "NVIDIA",
        "openai" => "OpenAI",
        "particle-ai" => "Particle AI",
        "qwen" => "Qwen",
        "tencent" => "Tencent",
        "thinkingmachines" => "Thinking Machines",
        "xiaomi" => "Xiaomi",
        "z-ai" => "Z.ai",
        other => other,
    }
}

fn join_and(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [head @ .., last] => format!(
            "{}{} and {last}",
            head.join(", "),
            if parts.iter().any(|p| p.contains(',')) {
                ","
            } else {
                ""
            }
        ),
    }
}

/// The tickets by name and phase, each with how many careers passed it.
pub(super) fn tickets_html(cells: &[CareerCell], groups: &[&ModelGroup]) -> String {
    let careers: Vec<&CareerCell> = groups
        .iter()
        .flat_map(|g| g.careers.iter().map(|i| &cells[*i]))
        .collect();
    let n = careers.len();
    let passed = passed_by(&careers);
    let l = ladder();
    let phases: String = l
        .phases
        .iter()
        .map(|p| {
            let rows: String = l
                .tickets
                .iter()
                .filter(|t| t.phase == p.id)
                .map(|t| {
                    let k = passed.get(t.id as usize).copied().unwrap_or(0);
                    let count = if n == 0 {
                        String::new()
                    } else {
                        format!("<span class=\"tcount {}\">{k}</span>", share_class(k, n))
                    };
                    format!(
                        "<li data-ticket=\"{}\"><span class=\"tno\">{}</span><span class=\"tname\">{}</span>{count}</li>",
                        t.id,
                        t.id,
                        esc(&t.title)
                    )
                })
                .collect();
            format!(
                "<div class=\"phase\"><h3>Phase {}: {} <span class=\"mut\">{} points</span></h3><ul>{rows}</ul></div>",
                p.id,
                esc(&p.title),
                fmt_pts(p.points)
            )
        })
        .collect();
    let note = if n == 0 {
        String::new()
    } else {
        format!("<div class=\"mut\">The number on the right is how many of the {n} careers passed the ticket.</div>")
    };
    format!("<section id=\"tickets\" class=\"methodology\"><h2>The {} tickets</h2>{note}<div class=\"phases\">{phases}</div></section>", l.tickets.len())
}

/// The tickets a model never passed and those it failed in some careers, by
/// name: two of each, then a count. `n` careers scored; `zero` got 0 points.
pub(super) fn misses_text(passed: &[usize; 21], n: usize, zero: usize) -> String {
    let pick = |f: &dyn Fn(usize) -> bool| -> Vec<u32> {
        (0..=20u32).filter(|id| f(passed[*id as usize])).collect()
    };
    let never = pick(&|p| p == 0);
    let sometimes = pick(&|p| p > 0 && p < n);
    let names = |ids: &[u32]| -> String {
        let mut s: Vec<String> = ids
            .iter()
            .take(2)
            .map(|id| esc(&ticket_title(*id)))
            .collect();
        if ids.len() > 2 {
            s.push(format!("{} more", ids.len() - 2));
        }
        join_and(&s)
    };
    let mut parts: Vec<String> = Vec::new();
    if !never.is_empty() {
        parts.push(format!(
            "<span class=\"miss\"><span class=\"never\">{}:</span> {}</span>",
            if n == 1 { "Failed" } else { "Never passed" },
            names(&never)
        ));
    }
    if !sometimes.is_empty() {
        parts.push(format!(
            "<span class=\"miss\"><span class=\"some\">Failed in some:</span> {}</span>",
            names(&sometimes)
        ));
    }
    if zero > 0 {
        parts.push(format!(
            "<span class=\"miss\"><span class=\"never\">{zero} career{} scored 0</span></span>",
            if zero == 1 { "" } else { "s" }
        ));
    }
    if parts.is_empty() {
        "<span class=\"every\">Passed every ticket</span>".to_string()
    } else {
        parts.join(" ")
    }
}

/// R151 F4: why a speed test failed, in a reader's words. The recorded note
/// speaks of "the candidate" and can quote a statement.
pub(super) fn speed_note(note: &str) -> &str {
    if note.contains("too slow") {
        "too slow to finish"
    } else if note.contains("no answer within") {
        "no answer in 30 s"
    } else if note.contains("did not start") {
        "the test did not start"
    } else if note.contains("non-OK") || note.contains("check failed") {
        "the server answered with an error"
    } else if note.contains("answered wrong") {
        "a wrong answer"
    } else if note.contains("candidate") || note.contains('/') {
        "the test failed"
    } else {
        note
    }
}

/// R151 F3: true when a pass earned less than its ticket's points: the
/// smaller version, or a pass in a later phase. Both earn 40%.
pub(super) fn is_reduced(ticket: u32, points: f64) -> bool {
    ladder()
        .tickets
        .iter()
        .any(|t| t.id == ticket && (points - 0.4 * t.points).abs() < 0.01)
}

/// R151 F1: one hand-written comment on a model.
struct Note {
    model: &'static str,
    effort: &'static str,
    /// The points of the careers it was written for, lowest first.
    points: &'static str,
    text: &'static str,
}

fn notes() -> &'static [Note] {
    static NOTES: OnceLock<Vec<Note>> = OnceLock::new();
    NOTES.get_or_init(|| {
        include_str!("../model-notes.tsv")
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                assert_eq!(f.len(), 4, "model-notes.tsv: {l}");
                Note {
                    model: f[0],
                    effort: f[1],
                    points: f[2],
                    text: f[3],
                }
            })
            .collect()
    })
}

/// The commented rows of this page whose comments were written for other
/// careers: `model effort (written for 70 76 76, now 70 73 76)`. The export
/// names them, so that a changed row isn't left without its comments unseen.
pub(super) fn stale_notes(rows: &[(String, String, String)]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (model, effort, points) in rows {
        let written = notes()
            .iter()
            .filter(|n| n.model == short_model(model) && n.effort == effort);
        let points_of: Vec<&str> = written.map(|n| n.points).collect();
        if let Some(old) = points_of.first() {
            if !points_of.contains(&points.as_str()) {
                out.push(format!(
                    "{} {effort} (written for {old}, now {points})",
                    short_model(model)
                ));
            }
        }
    }
    out
}

/// The comments under a model's row. A set written for other careers is not
/// shown: its numbers would be wrong.
pub(super) fn notes_html(model: &str, effort: &str, points: &str) -> String {
    let items: String = notes()
        .iter()
        .filter(|n| n.model == short_model(model) && n.effort == effort && n.points == points)
        .map(|n| format!("<li>{}</li>", esc(n.text)))
        .collect();
    if items.is_empty() {
        String::new()
    } else {
        format!("<ul class=\"notes\">{items}</ul>")
    }
}

fn workload_name(id: &str) -> &str {
    match id {
        "W1" => "Find one row",
        "W2" => "Sorted range of rows",
        "W3" => "Join and group two tables",
        "W4" => "Safe inserts, mean of 1 and 8 clients",
        "W5" => "Reads and writes, 16 clients",
        other => other,
    }
}

fn speed_value(v: f64, metric: &str) -> String {
    if v <= 0.0 {
        "—".to_string()
    } else if metric == "latency" {
        if v < 0.1 {
            format!("{v:.3} ms")
        } else {
            format!("{v:.1} ms")
        }
    } else {
        format!("{} per s", fmt_count(v.round() as u64))
    }
}

/// The speed test in plain units, as text, so a phone shows it too. W4's
/// ratio is a mean over two loads, so its figures are the same mean.
pub(super) fn speed_html(perf: Option<&PerfScore>) -> String {
    let Some(perf) = perf.filter(|p| !p.workloads.is_empty()) else {
        return String::new();
    };
    let rows: String = perf
        .workloads
        .iter()
        .map(|w| {
            let both = |a: &str, b: &str, or: f64| match (w.numbers.get(a), w.numbers.get(b)) {
                (Some(x), Some(y)) if *x > 0.0 && *y > 0.0 => (x * y).sqrt(),
                _ => or,
            };
            let (reference, candidate) = if w.id == "W4" {
                (
                    both(
                        "reference_1_client_per_s",
                        "reference_8_clients_per_s",
                        w.reference,
                    ),
                    both(
                        "candidate_1_client_per_s",
                        "candidate_8_clients_per_s",
                        w.candidate,
                    ),
                )
            } else {
                (w.reference, w.candidate)
            };
            let (ratio, note) = if w.correct {
                (w.ratio, String::new())
            } else {
                (
                    WRONG_FLOOR,
                    format!(
                        "<div class=\"mut\">counts as {WRONG_FLOOR}×: {}</div>",
                        esc(speed_note(w.note.as_deref().unwrap_or("a wrong answer")))
                    ),
                )
            };
            format!(
                "<tr><td>{}{note}</td><td class=\"num\">{}</td><td class=\"num\">{}</td><td class=\"num\">{ratio:.2}×</td></tr>",
                esc(workload_name(&w.id)),
                speed_value(reference, &w.metric),
                speed_value(candidate, &w.metric),
            )
        })
        .collect();
    format!("<div class=\"speed\"><div class=\"mut\">Speed of the middle career's server, tested against SQLite</div><table class=\"speed-table\"><thead><tr><th>Test</th><th class=\"num\">SQLite</th><th class=\"num\">This server</th><th class=\"num\">Ratio</th></tr></thead><tbody>{rows}</tbody></table></div>")
}

/// How the ranking works, short; the method page has the rest.
pub(super) fn ranking_html(corrected: bool) -> String {
    let corrected = if corrected {
        "<li><b>Corrected</b>: our grader had failed a ticket wrongly, so we graded the same code again. The old score is on the career's line; the <a href=\"results.html#corrections\">results page</a> says why.</li>"
    } else {
        ""
    };
    format!("<section class=\"methodology\"><h2>How the ranking works</h2><ul><li><b>Points</b>: harder tickets are worth more. A ticket passed only in its smaller version, or late in a later phase, earns 40%. Answers are compared with SQLite's. A model is ranked by its middle career; models with equal points share a rank (<code>#1=</code>).</li><li><b>likely #1–#4</b>: careers of one model differ. This is where the model lands in 80% of all ways to pick one career per model.</li><li><b>Speed</b>: 1.00× is as fast as SQLite, and higher is faster. It only orders models with equal points. The test tables have no index, so SQLite reads every row; a server that builds its own index can be many times faster.</li><li><b>Cost</b>: the middle career at the model's list price, which the $0.99 limit and points per dollar use too. If the provider charged clearly more or less, the row says so.</li><li><b>Only finished results</b>: at least {CAREERS_PER_MODEL} careers under the same rules, and every failed ticket checked for a fault of ours.</li>{corrected}</ul><div class=\"mut\"><a href=\"{METHOD_URL}\">The full method</a></div></section>")
}
