use super::*;

/// Round-13 R1: a prompt that starts with `-` must arrive as one
/// positional value after the `--` separator.
#[test]
fn test_push_prompt_args_keep_a_dash_leading_prompt_positional() {
    let mut args = vec!["-p".to_string(), "--model=x".to_string()];
    push_prompt_args(
        &mut args,
        "--- harness note (added by the benchmark, not the ticket) ---\nbody",
    );
    assert_eq!(args.len(), 4);
    assert_eq!(args[2], "--", "the separator precedes the prompt");
    assert!(args[3].starts_with("---"), "the prompt arrives verbatim");
    assert_eq!(
        args.iter().filter(|a| a.contains("harness note")).count(),
        1,
        "exactly one argument carries the prompt: {args:?}"
    );
    let sep = args.iter().position(|a| a == "--").unwrap();
    assert!(
        args[..sep].iter().all(|a| a.starts_with('-')),
        "nothing before the separator is the prompt: {args:?}"
    );
}

/// Source guard: neither harness builder may hand the prompt to
/// `.arg(...)` directly, or the 0-turn-agent bug comes straight back.
#[test]
fn test_harness_builders_route_the_prompt_through_the_separator() {
    for (name, src) in [
        ("omp.rs", include_str!("omp.rs")),
        ("opencode.rs", include_str!("opencode.rs")),
    ] {
        assert!(
            src.contains("push_prompt_args("),
            "{name} must pass the prompt via push_prompt_args"
        );
        assert!(
            !src.contains(".arg(&effective_prompt)") && !src.contains(".arg(effective_prompt)"),
            "{name} must not pass the prompt as a bare positional"
        );
    }
}

/// R121 P1: a prompt over the cap is cut at a UTF-8 boundary with a note
/// and fits one argument (a real spawn succeeds where the uncapped prompt
/// fails with E2BIG); a prompt under the cap passes byte for byte.
#[test]
fn r121_p1_prompt_fits_one_argument() {
    let under = "a".repeat(PROMPT_ARG_MAX - 1);
    let mut args = Vec::new();
    push_prompt_args(&mut args, &under);
    assert_eq!(args.len(), 2);
    assert_eq!(args[0], "--");
    assert_eq!(
        args[1], under,
        "a prompt under the cap is passed byte for byte"
    );

    // 16 MiB with a two-byte character straddling the cut.
    let cut_at = PROMPT_ARG_MAX - PROMPT_CUT_NOTE.len();
    let mut big = "x".repeat(cut_at - 1);
    big.push('é');
    big.push_str(&"y".repeat(16 * 1024 * 1024));
    let mut args = Vec::new();
    push_prompt_args(&mut args, &big);
    assert_eq!(args[0], "--", "the separator still precedes the prompt");
    let fitted = &args[1];
    assert!(fitted.len() <= PROMPT_ARG_MAX, "len {}", fitted.len());
    assert!(fitted.len() < 128 * 1024);
    assert!(fitted.ends_with(PROMPT_CUT_NOTE));
    assert!(big.starts_with(&fitted[..fitted.len() - PROMPT_CUT_NOTE.len()]));
    assert!(
        !fitted.contains('é'),
        "the cut stays on a character boundary"
    );

    #[cfg(unix)]
    {
        let ok = std::process::Command::new("/bin/echo")
            .arg(fitted)
            .stdout(std::process::Stdio::null())
            .status()
            .expect("spawn with the capped prompt");
        assert!(ok.success());
        let err = std::process::Command::new("/bin/echo")
            .arg(&big)
            .stdout(std::process::Stdio::null())
            .status()
            .expect_err("the uncapped 16 MiB prompt must not spawn");
        assert_eq!(err.raw_os_error(), Some(7), "E2BIG: {err}");
    }
}
