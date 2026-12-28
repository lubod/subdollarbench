//! sdb-os: a microkernel for 64-bit RISC-V, checked against Linux
//! (docs/PROPOSAL-sdb-os.md, docs/rounds/143.md).
//!
//! Everything of this campaign lives here, in `campaigns/sdb-os/` and in
//! `Dockerfile.os`. None of it is a graded path of sdb-sql
//! (scripts/graded-paths-os.txt), so a new ticket never asks sdb-sql for a
//! new flake bar.

use crate::pipeline::{PipelineLogger, VerificationOutcome};
use std::path::Path;
use std::sync::Arc;

/// The rules version of sdb-os runs. **Not frozen yet**: nothing graded under
/// `os.*` is published.
pub const RULES_VERSION: &str = "os.1";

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
    pub target: u32,
    pub agent_failed: bool,
    /// A model's workspace is checked for crates and copied kernels; a proof's
    /// own reference is not.
    pub checked: bool,
    pub logger: &'a Arc<dyn PipelineLogger>,
}

/// Round 143 brings the grader. Until then every verification is a harness
/// fault, so no run can get a score.
pub async fn verify(job: Job<'_>) -> VerificationOutcome {
    job.logger
        .log("[INFRA] sdb-os has no grader yet (round 143)");
    let total = job.accepted.map_or(0, |a| a.len() as u32);
    VerificationOutcome {
        pass_rate: 0.0,
        grading_wait_s: 0.0,
        grading_total_s: 0.0,
        passed_stages: 0,
        total_stages: total,
        stage_results: Vec::new(),
        extra_robustness: Vec::new(),
        extra_throughput: None,
        candidate_logs: String::new(),
        disqualified: false,
        disqualification_reason: None,
        infra_error: true,
        store_verified: false,
    }
}

#[cfg(test)]
mod tests;
