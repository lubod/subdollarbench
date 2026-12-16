/// Round-13 R1: both harnesses take the task prompt as a *positional*
/// argument and parse options with a leading-dash parser. A prompt that
/// begins with `-` (the campaign's harness note used to start with `---`)
/// was read as an unknown flag, so the agent never ran a turn and the
/// verifier graded the previous ticket's code. Every builder ends its argv
/// with `--` and then the prompt.
///
/// R121 P1: Linux caps one argument at 128 KiB (`MAX_ARG_STRLEN`); a repair
/// prompt carrying a candidate's huge log lines failed to spawn ("Argument
/// list too long"), twice, so the round was a harness fault. A prompt over
/// `PROMPT_ARG_MAX` bytes is cut at a UTF-8 boundary and ends with a note;
/// a shorter one passes byte for byte.
pub(crate) fn push_prompt_args(args: &mut Vec<String>, prompt: &str) {
    args.push("--".to_string());
    args.push(fit_prompt_arg(prompt));
}

/// R121 P1: the largest prompt argument passed as is (bytes), under the
/// kernel's 131,072-byte limit for one argument.
pub(crate) const PROMPT_ARG_MAX: usize = 120_000;

/// R121 P1: the note that ends a cut prompt.
pub(crate) const PROMPT_CUT_NOTE: &str = "\n\n[The rest of this message was cut: it is longer than a command line can carry. In a repair round the full report is in /workspace/FEEDBACK_REPORT.md.]\n";

pub(crate) fn fit_prompt_arg(prompt: &str) -> String {
    if prompt.len() <= PROMPT_ARG_MAX {
        return prompt.to_string();
    }
    let mut end = PROMPT_ARG_MAX - PROMPT_CUT_NOTE.len();
    while !prompt.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = String::with_capacity(end + PROMPT_CUT_NOTE.len());
    out.push_str(&prompt[..end]);
    out.push_str(PROMPT_CUT_NOTE);
    out
}

pub mod agent;
pub mod docker;
pub mod omp;
pub mod omp_updater;
pub mod opencode;
pub mod tool_normalizer;

pub use agent::{AgentExecutionLimits, AgentRunSpec, OmpSessionStats, ToolStall};
pub use docker::SandboxManager;
pub use omp::OmpRunner;
pub use omp_updater::{
    auto_update_if_needed, check_status as check_omp_status, update_sandbox_image, OmpVersionStatus,
};
pub use opencode::{OpenCodeRunner, OPENCODE_VERSION};
pub use tool_normalizer::extract_tool_calls;

/// Harness-agnostic agent runner. OMP and OpenCode both implement this;
/// `pipeline.rs` dispatches on the run's `harness` field. Stats use the
/// shared `OmpSessionStats` shape (prompt/cached/completion); harness
/// adapters map their native usage into it (see `opencode.rs` mapping).
pub trait AgentRunner {
    fn run_agent_with_logger<F>(
        spec: AgentRunSpec<'_>,
        log_fn: F,
    ) -> anyhow::Result<OmpSessionStats>
    where
        F: FnMut(String) + Send + 'static;
}

#[cfg(test)]
mod tests;
