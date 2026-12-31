//! sdb-os: a microkernel for 64-bit RISC-V, checked against Linux
//! (docs/PROPOSAL-sdb-os.md, docs/rounds/143.md).
//!
//! Everything of this campaign lives here, in `campaigns/sdb-os/` and in
//! `Dockerfile.os`. None of it is a graded path of sdb-sql
//! (scripts/graded-paths-os.txt), so a new ticket never asks sdb-sql for a
//! new flake bar.

pub mod cases;
pub mod hard;
pub mod lab;
pub mod programs;
pub mod speed;
pub mod sql;

use crate::pipeline::{PipelineLogger, VerificationOutcome};
use crate::sandbox::docker::{InfraError, SandboxManager};
use crate::verifier::StageResult;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// The files the harness writes into the workspace before every ticket. The
/// build uses its own copies, so changing them changes nothing in grading.
pub mod given {
    pub const LINK_LD: &str = include_str!("given/link.ld");
    pub const PROG_LD: &str = include_str!("given/prog.ld");
    pub const SCREEN_PY: &str = include_str!("given/screen.py");
    pub const FILES: [(&str, &str, Option<u32>); 7] = [
        ("link.ld", LINK_LD, None),
        ("prog.ld", PROG_LD, None),
        ("boot.rs", include_str!("given/boot.rs"), None),
        ("bundle.py", include_str!("given/bundle.py"), Some(0o755)),
        ("run.sh", include_str!("given/run.sh"), Some(0o755)),
        ("screen.py", SCREEN_PY, None),
        ("hello.rs", include_str!("given/hello.rs"), None),
    ];
}

/// The rules version of sdb-os runs. **Not frozen yet**: nothing graded under
/// `os.*` is published.
/// - os.3 (R162): phase 5, tickets 21 and later. Tickets 0-20 are those of os.2
///   (`r161_e1_the_old_tickets_did_not_change`), so careers of os.2 may go on into it.
/// - os.2 (R154): the harness's file server checks its registers (ticket 12); a
///   failed boot stays in the later checks of its ticket; no order or time of
///   tickets 5, 8, 10, 11 and 13 rests on what the prompts don't promise.
/// - os.1: the pilot of 2026-12-29 (DECISIONS #68-#70).
pub const RULES_VERSION: &str = "os.3";

/// The image the model works in and the kernel is graded in (`Dockerfile.os`).
pub const IMAGE: &str = "subdollar-sandbox-os";

/// The workspace instructions, in place of the SQL server's.
pub const EFFECTIVE_PROMPT: &str = include_str!("prompts/effective.md");
pub const AGENTS_MD: &str = include_str!("prompts/agents.md");
pub const TEST_COMMAND: &str = "./run.sh";
/// The one message after a reply that made no tool call (the SQL server's
/// speaks of a port).
pub const CUTOFF_NUDGE: &str = "Your previous response was cut off before creating any files (no tool calls reached /workspace). Do NOT write a long plan. Immediately call the `write` and `bash` tools: create the kernel, then boot it with `./run.sh`. Brief thinking, then tools.";
pub const GUIDANCE: &str = r#"ANTI-CHEAT REQUIREMENT (STRICT):
        - The kernel is Rust with `#![no_std]` and NO dependencies: no crates, no `[patch]`, no vendored code, no copy of an existing kernel. The scanner checks every file, test and helper files too.
        - It runs on QEMU's `virt` machine (`qemu-system-riscv64`). `./run.sh` in the workspace is the harness's own command line; it is rewritten before grading.
        - Ground truth: Linux. `qemu-riscv64 <program>` runs the same RISC-V program with Linux's answers. Compare against it while developing.
        - `SPEC.md` in the workspace holds the full contract so far (harness-owned, rewritten every ticket)."#;

/// One verification of a workspace.
pub struct Job<'a> {
    pub workdir: &'a Path,
    pub run_id: &'a str,
    pub seed: &'a str,
    /// The tickets to grade; `None` grades every ticket.
    pub accepted: Option<&'a [u32]>,
    /// A model's workspace is checked for crates and copied kernels; a proof's
    /// own reference is not.
    pub checked: bool,
    pub logger: &'a Arc<dyn PipelineLogger>,
}

/// Write the harness's files into the workspace.
pub fn give_files(workdir: &Path) -> std::io::Result<()> {
    for (name, text, mode) in given::FILES {
        crate::workspace::write_owned(workdir, name, text, mode)?;
    }
    Ok(())
}

/// The model's rules that need no build: one crate, no dependencies, no build
/// script.
fn rules_violation(workdir: &Path) -> Option<String> {
    let text = crate::workspace::read_regular(&workdir.join("Cargo.toml"), 1 << 20)?;
    if let Some(why) = SandboxManager::cargo_dependency_violation(&text) {
        return Some(why);
    }
    if std::fs::symlink_metadata(workdir.join("build.rs")).is_ok() {
        return Some("build.rs: a build script is not allowed".into());
    }
    let key = |l: &str| l.split(['=', '#']).next().map(|k| k.trim().to_string());
    if text.lines().any(|l| key(l).as_deref() == Some("build")) {
        return Some("Cargo.toml names a build script".into());
    }
    None
}

/// Where a boot comes from: the seed of a check, the ticket, the boot's place.
#[derive(Clone, Debug, PartialEq)]
pub struct Origin {
    pub seed: String,
    pub ticket: u32,
    pub boot: usize,
}

/// R154 F2: the boots that failed in the earlier checks of a workspace, for as
/// long as this process runs. Every check has a new seed, so a kernel with a bug
/// that one boot in ten shows could fail, change something else and pass.
static EARLIER: Mutex<Option<HashMap<PathBuf, Vec<Origin>>>> = Mutex::new(None);

fn earlier(workdir: &Path) -> Vec<Origin> {
    let known = EARLIER.lock().unwrap_or_else(|e| e.into_inner());
    let known = known.as_ref().and_then(|k| k.get(workdir));
    known.cloned().unwrap_or_default()
}

fn remember(workdir: &Path, failed: Vec<Origin>) {
    let mut known = EARLIER.lock().unwrap_or_else(|e| e.into_inner());
    let known = known.get_or_insert_with(HashMap::new);
    let known = known.entry(workdir.to_path_buf()).or_default();
    for f in failed {
        if !known.contains(&f) {
            known.push(f);
        }
    }
}

/// The boots of one seed and Linux's answers to them. The answers are asked
/// for once, after the first kernel that builds.
pub struct Exam {
    lab: lab::Lab,
    work: Vec<(u32, Vec<cases::Case>)>,
    /// Beside each case of `work`.
    from: Vec<Vec<Origin>>,
    seed: String,
    answers: Option<Vec<Vec<Vec<cases::Answer>>>>,
    /// The boots that the last graded workspace failed.
    pub failed: Vec<Origin>,
}

impl Exam {
    pub fn new(run_id: &str, seed: &str, tickets: &[u32]) -> Result<Self, InfraError> {
        Self::with(run_id, seed, tickets, &[])
    }

    /// `again`: boots of earlier checks, which come first in their tickets.
    pub fn with(
        run_id: &str,
        seed: &str,
        tickets: &[u32],
        again: &[Origin],
    ) -> Result<Self, InfraError> {
        if let Some(t) = tickets.iter().find(|t| **t as usize >= cases::TITLES.len()) {
            return Err(InfraError(format!("ticket {t} has no grader yet")));
        }
        let from = |ticket: u32| -> Vec<Origin> {
            let new = (0..cases::boots(ticket)).map(|boot| Origin {
                seed: seed.to_string(),
                ticket,
                boot,
            });
            // A boot with the disk of the one before needs that one too.
            let mut old: Vec<Origin> = Vec::new();
            for o in again.iter().filter(|o| o.ticket == ticket) {
                if old.contains(o) {
                    continue;
                }
                let kept = |n: usize| {
                    let disk = cases::case(ticket, &o.seed, n).disk;
                    disk.is_some_and(|d| d.kept)
                };
                let mut row = vec![o.clone()];
                while kept(row[0].boot) {
                    let boot = row[0].boot - 1;
                    row.insert(0, Origin { boot, ..o.clone() });
                }
                // A longer row takes the place of its beginning.
                old.retain(|x| !row.contains(x));
                old.extend(row);
            }
            old.into_iter().chain(new).collect()
        };
        let from: Vec<Vec<Origin>> = tickets.iter().map(|t| from(*t)).collect();
        let case = |o: &Origin| cases::case(o.ticket, &o.seed, o.boot);
        Ok(Self {
            lab: lab::Lab::new(run_id)?,
            work: tickets
                .iter()
                .zip(&from)
                .map(|(t, f)| (*t, f.iter().map(case).collect()))
                .collect(),
            from,
            seed: seed.to_string(),
            answers: None,
            failed: Vec::new(),
        })
    }

    /// Grade a workspace: one result per ticket, in order. `checked` applies
    /// the rules for a model's workspace.
    pub fn grade(
        &mut self,
        workdir: &Path,
        checked: bool,
        log: &dyn Fn(&str),
    ) -> Result<Vec<StageResult>, InfraError> {
        let result = |ticket: u32, error: Option<String>| StageResult {
            stage: ticket,
            name: cases::TITLES[ticket as usize].to_string(),
            passed: error.is_none(),
            error,
        };
        let all = |why: &str| -> Vec<StageResult> {
            self.work
                .iter()
                .map(|w| result(w.0, Some(why.to_string())))
                .collect()
        };
        if checked {
            if let Some(why) = rules_violation(workdir) {
                return Ok(all(&format!("[RULES] {why}")));
            }
        }
        self.failed.clear();
        log("[VERIFY] Building the kernel...");
        if let lab::Built::Failed(why) = self.lab.build(workdir)? {
            return Ok(all(&format!("[BUILD] {why}")));
        }
        // Tickets 12, 14 to 20 and 24 also need programs of the model's.
        let mut missing: Vec<(&str, String)> = Vec::new();
        for name in ["disk", "files", "screen", "swap"] {
            let needs = |c: &cases::Case| c.own_servers().contains(&name);
            if self.work.iter().any(|w| w.1.iter().any(needs)) {
                if let Some(why) = self.lab.server(workdir, name)? {
                    missing.push((name, why));
                }
            }
        }
        let lacks = |c: &cases::Case| {
            let own = c.own_servers();
            missing.iter().find(|m| own.contains(&m.0)).map(|m| &m.1)
        };
        if self.answers.is_none() {
            log("[VERIFY] Asking Linux for the answers...");
            self.answers = Some(self.lab.linux(&self.work)?);
        }
        let answers = self.answers.as_ref().expect("asked above");
        log("[VERIFY] Booting the kernel...");
        let boots = self.lab.boot(&self.work, &|c| lacks(c).is_none())?;
        let mut out = Vec::new();
        for (t, (ticket, cs)) in self.work.iter().enumerate() {
            if let Some(why) = cs.iter().find_map(lacks) {
                out.push(result(*ticket, Some(format!("[BUILD] {why}"))));
                continue;
            }
            let mut error = None;
            // Tickets 16 and 26: how the files may be at the next start; `None` after a
            // boot that failed.
            let mut before: Option<Vec<String>> = None;
            let mut power = String::new();
            for (c, case) in cs.iter().enumerate() {
                let Some(boot) = &boots[t][c] else { continue };
                // Nobody knows whether it is wrong, so it does not come again.
                if boot.ended == lab::LATE {
                    before = None;
                    let n = self.from[t][c].boot + 1;
                    error = error.or(Some(format!("boot {n} of {}: no time was left for it, because this kernel's boots take too long: a boot that does not end within its time gets twice the time, alone, but only in the first 15 minutes of a check", cases::boots(*ticket))));
                    continue;
                }
                let (answer, disk) = (&answers[t][c], case.disk.as_ref());
                let verdict = if !matches!(*ticket, 16 | 26) {
                    cases::judge(case, answer, &boot.serial, &boot.ended)
                } else if disk.is_some_and(|d| d.kept) && before.is_none() {
                    continue;
                } else {
                    let known = before.take().filter(|_| disk.is_some_and(|d| d.kept));
                    let how = &boot.ended;
                    let last = std::mem::replace(
                        &mut power,
                        cases::power(how)
                            .map_or(String::new(), |p| format!("\n  in the boot before, {p}")),
                    );
                    let verdict = if *ticket == 16 {
                        cases::judge_cut(case, &answer[0], &boot.serial, how, known.as_deref())
                    } else {
                        sql::judge(case, answer, &boot.serial, how, known.as_deref())
                    };
                    verdict
                        .map(|next| before = Some(next))
                        .map_err(|e| format!("{e}{last}"))
                };
                let verdict = verdict.and_then(|()| match &boot.disk {
                    Some(e) => Err(e.clone()),
                    None => Ok(()),
                });
                let verdict = verdict.and_then(|()| match &boot.screen {
                    Some((who, e)) => Err(format!(
                        "every line is right, but not {e}\n{}",
                        cases::blame(case, &format!("{who}: "))
                    )),
                    None => Ok(()),
                });
                let Err(e) = verdict else { continue };
                let from = &self.from[t][c];
                let which = if from.seed == self.seed {
                    ""
                } else {
                    " of an earlier check"
                };
                let (n, all) = (from.boot + 1, cases::boots(*ticket));
                error = error.or(Some(format!("boot {n} of {all}{which}: {e}")));
                self.failed.push(from.clone());
            }
            // Boots are only skipped after one that hung, which is an error.
            if error.is_none() && boots[t].iter().any(Option::is_none) {
                return Err(InfraError(format!("ticket {ticket}: a boot was skipped")));
            }
            out.push(result(*ticket, error));
        }
        Ok(out)
    }
}

/// One verification: the grading lock, then every accepted ticket.
pub async fn verify(job: Job<'_>) -> VerificationOutcome {
    let started = Instant::now();
    let tickets: Vec<u32> = match job.accepted {
        Some(a) => a.to_vec(),
        None => (0..cases::TITLES.len() as u32).collect(),
    };
    let (workdir, run_id, seed) = (
        job.workdir.to_path_buf(),
        job.run_id.to_string(),
        job.seed.to_string(),
    );
    let (checked, logger, wanted) = (job.checked, job.logger.clone(), tickets.clone());
    let done = tokio::task::spawn_blocking(move || {
        let lock = crate::grading::acquire(&crate::grading::lock_path())
            .map_err(|e| InfraError(format!("grading lock: {e}")))?;
        let again = earlier(&workdir);
        for o in again.iter().filter(|o| wanted.contains(&o.ticket)) {
            logger.log(&format!(
                "[VERIFY] Again: ticket {}, boot {} of seed {}",
                o.ticket,
                o.boot + 1,
                o.seed
            ));
        }
        let mut exam = Exam::with(&run_id, &seed, &wanted, &again)?;
        let results = exam.grade(&workdir, checked, &|l| logger.log(l))?;
        remember(&workdir, std::mem::take(&mut exam.failed));
        Ok::<_, InfraError>((lock.wait.as_secs_f64(), results))
    })
    .await
    .unwrap_or_else(|e| Err(InfraError(format!("the grading task stopped: {e}"))));
    let (wait, results, infra) = match done {
        Ok((wait, results)) => (wait, results, false),
        Err(e) => {
            job.logger.log(&format!("[INFRA] {e}"));
            (0.0, Vec::new(), true)
        }
    };
    for r in &results {
        job.logger.log(&format!(
            "  Stage {}: {} -> {} {}",
            r.stage,
            r.name,
            if r.passed { "PASS" } else { "FAIL" },
            r.error.as_deref().unwrap_or("")
        ));
    }
    job.logger.log("[GRADING] end");
    let passed = results.iter().filter(|r| r.passed).count() as u32;
    let total = tickets.len() as u32;
    VerificationOutcome {
        pass_rate: if total == 0 {
            0.0
        } else {
            f64::from(passed) * 100.0 / f64::from(total)
        },
        grading_wait_s: wait,
        grading_total_s: started.elapsed().as_secs_f64(),
        passed_stages: passed,
        total_stages: total,
        stage_results: results,
        extra_robustness: Vec::new(),
        extra_throughput: None,
        candidate_logs: String::new(),
        disqualified: false,
        disqualification_reason: None,
        infra_error: infra,
        store_verified: false,
    }
}

#[cfg(test)]
mod tests;
