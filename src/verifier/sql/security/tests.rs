//! A small line-protocol mock with the same limits. Modes remove one
//! control at a time (auth, password hygiene, the limits, the cap), and
//! the scenario must catch each.

use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Good,
    NoAuth,
    LeaksPassword,
    NoLimits,
    Uncapped,
    /// R75 F6: a faithful server that frees a closed connection's slot
    /// 100 ms after it notices the close.
    SlowRelease,
    /// R100 B4: the cap's refusal is a clean close, not an ERR line.
    CleanClose,
    /// R100 B4: the cap's refusal hangs.
    Hang,
    /// R105 G3: a clean close after garbage; a fresh connection answers.
    FuzzClose,
    /// R105 G3: the garbage kills the listener; a fresh connection cannot.
    FuzzDie,
    /// R106 H3: answer ERR syntax then close with a RST; the next send fails.
    FuzzCloseOnSend,
}

fn depth_ok(sql: &str, max: usize) -> bool {
    let mut depth = 0i64;
    for ch in sql.chars() {
        if ch == '(' {
            depth += 1;
            if depth >= max as i64 {
                return false;
            }
        } else if ch == ')' {
            depth -= 1;
        }
    }
    true
}

fn auth_error(mode: Mode, cfg: &SecurityConfig) -> String {
    if mode == Mode::LeaksPassword {
        format!("ERR auth password {} rejected\n", cfg.password)
    } else {
        "ERR auth authentication required\n".to_string()
    }
}

fn handle(stream: TcpStream, cfg: &SecurityConfig, mode: Mode) -> bool {
    let reader_stream = stream.try_clone().expect("clone");
    let mut reader = BufReader::new(reader_stream);
    let mut writer = stream;
    let mut authed = mode == Mode::NoAuth;
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = reader.read_until(b'\n', &mut line).unwrap_or(0);
        if n == 0 {
            break;
        }
        let sql = String::from_utf8_lossy(&line);
        let sql = sql.trim_end_matches('\n');
        if sql.is_empty() {
            continue;
        }
        if !authed {
            if let Some(pw) = sql.strip_prefix("AUTH ") {
                if pw == cfg.password {
                    authed = true;
                    let _ = writer.write_all(b"OK 0\n");
                    continue;
                }
            }
            let _ = writer.write_all(auth_error(mode, cfg).as_bytes());
            continue;
        }
        if mode != Mode::NoLimits {
            if sql.len() > cfg.max_stmt {
                let _ = writer.write_all(b"ERR limit statement too large\n");
                continue;
            }
            if !depth_ok(sql, cfg.max_depth) {
                let _ = writer.write_all(b"ERR limit nesting too deep\n");
                continue;
            }
        }
        let low = sql.to_ascii_lowercase();
        if low.contains(" join ") && low.contains("count(*)") {
            if mode == Mode::NoLimits {
                let _ = writer.write_all(b"ROWS 1\nCOUNT(*)\n0\nEND 1\n");
            } else {
                std::thread::sleep(Duration::from_secs_f64(cfg.statement_secs));
                let _ = writer.write_all(b"ERR limit interrupted\n");
            }
            continue;
        }
        let reply: &[u8] = if sql.eq_ignore_ascii_case("SELECT 1") {
            b"ROWS 1\n1\n1\nEND 1\n"
        } else if low.starts_with("create")
            || low.starts_with("begin")
            || low.starts_with("commit")
            || low.starts_with("rollback")
        {
            b"OK 0\n"
        } else if low.starts_with("insert") {
            b"OK 1\n"
        } else if mode == Mode::FuzzClose {
            break;
        } else if mode == Mode::FuzzCloseOnSend {
            let _ = writer.write_all(b"ERR syntax mock\n");
            #[cfg(unix)]
            {
                use std::os::unix::io::AsRawFd;
                let linger = libc::linger {
                    l_onoff: 1,
                    l_linger: 0,
                };
                unsafe {
                    libc::setsockopt(
                        writer.as_raw_fd(),
                        libc::SOL_SOCKET,
                        libc::SO_LINGER,
                        &linger as *const libc::linger as *const libc::c_void,
                        std::mem::size_of::<libc::linger>() as libc::socklen_t,
                    );
                }
            }
            break;
        } else if mode == Mode::FuzzDie {
            return true;
        } else {
            b"ERR syntax mock\n"
        };
        if writer.write_all(reply).is_err() {
            break;
        }
    }
    false
}

fn spawn(mode: Mode, cfg: SecurityConfig) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let current = Arc::new(AtomicUsize::new(0));
    let die = Arc::new(AtomicBool::new(false));
    let die_accept = die.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { break };
            if die_accept.load(Ordering::SeqCst) {
                drop(stream);
                break;
            }
            let now = current.load(Ordering::SeqCst);
            if mode != Mode::Uncapped && now >= cfg.max_conns {
                match mode {
                    Mode::CleanClose => {
                        drop(stream);
                    }
                    Mode::Hang => {
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_secs(5));
                            drop(stream);
                        });
                    }
                    _ => {
                        let mut s = stream;
                        let _ = s.write_all(b"ERR limit too many connections\n");
                    }
                }
                continue;
            }
            current.fetch_add(1, Ordering::SeqCst);
            let cfg = cfg.clone();
            let current = current.clone();
            let die_handle = die.clone();
            std::thread::spawn(move || {
                if handle(stream, &cfg, mode) {
                    die_handle.store(true, Ordering::SeqCst);
                }
                if mode == Mode::SlowRelease {
                    std::thread::sleep(Duration::from_millis(100));
                }
                current.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    addr
}

/// R75 F6: a server that never frees a slot: every connection is refused
/// with the cap's error line.
fn spawn_stuck_full() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let _ = stream.write_all(b"ERR limit too many connections\n");
        }
    });
    addr
}

fn cfg() -> SecurityConfig {
    SecurityConfig {
        password: "test-password".to_string(),
        timeout: Duration::from_secs(10),
        max_stmt: 512,
        max_depth: 32,
        max_conns: 4,
        statement_secs: 0.2,
    }
}

#[test]
fn a_never_answering_server_names_the_step() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let handle = std::thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accept the probe");
        std::thread::sleep(Duration::from_secs(2));
        drop(stream);
    });
    let started = Instant::now();
    let mut c = Raw::connect(&addr, Duration::from_millis(100), "the hostile-input probe").unwrap();
    let e = c.response().unwrap_err();
    assert!(
        e.contains("no answer within 0.1s to the hostile-input probe"),
        "{e}"
    );
    assert!(started.elapsed() < Duration::from_secs(1));
    drop(c);
    let _ = handle.join();
}

#[test]
fn a_faithful_server_passes_the_whole_scenario() {
    let c = cfg();
    let addr = spawn(Mode::Good, c.clone());
    let report = scenario(&addr, &c).expect("the faithful mock must pass");
    assert!(report.contains("auth enforced"), "{report}");
    assert!(report.contains("4-connection cap"), "{report}");
}

/// R105 G3: ticket 0 allows a clean close after garbage; a fresh
/// R106 H3: a close seen on the next send reconnects too; a server that
/// answers ERR syntax then resets passes if a fresh connection answers.
#[test]
fn r106_h3_fuzz_close_on_send() {
    let c = cfg();
    let addr = spawn(Mode::FuzzCloseOnSend, c.clone());
    fuzz_checks(&addr, &c).expect("a close on send after ERR syntax is allowed");
    let addr = spawn(Mode::FuzzDie, c.clone());
    assert!(
        fuzz_checks(&addr, &c).is_err(),
        "a dead server must fail the fresh connection"
    );
}

/// R105-1: the statement-budget step's expected work is 1e9 matches;
/// the old 10M three-table count is not accepted as the budget answer.
#[test]
fn r105_g3_statement_budget_work() {
    let rows = |n: &str| Response::Rows {
        ncols: 1,
        headers: vec!["COUNT(*)".to_string()],
        rows: vec![vec![n.to_string()]],
        end_count: 1,
    };
    assert_eq!(
        STATEMENT_BUDGET_MATCHES.parse::<u64>().unwrap(),
        1_000_000_000
    );
    assert!(cancellation_verdict(&rows(STATEMENT_BUDGET_MATCHES), 0.4, 5.0).is_ok());
    assert!(cancellation_verdict(&rows(STATEMENT_BUDGET_MATCHES), 7.0, 5.0).is_err());
    assert!(
        cancellation_verdict(&rows("10000000"), 0.4, 5.0).is_err(),
        "the old 10M workload must not pass as the budget answer"
    );
}

/// connection must answer, and a server that dies must fail.
#[test]
fn r105_g3_fuzz_clean_close_allowed() {
    let c = cfg();
    let addr = spawn(Mode::FuzzClose, c.clone());
    fuzz_checks(&addr, &c).expect("a clean close after garbage is allowed");
    let addr = spawn(Mode::FuzzDie, c.clone());
    assert!(
        fuzz_checks(&addr, &c).is_err(),
        "a dead server must fail the fresh connection"
    );
}

/// R75 F6: the cap fill right after a close can see the closed socket
/// still counted. A faithful server that frees a slot 100 ms after the
/// close must still pass: the fill retries an `ERR limit` refusal for up
/// to 2 s.
#[test]
fn a_slow_release_server_passes_the_cap_check() {
    let c = cfg();
    let addr = spawn(Mode::SlowRelease, c.clone());
    // Warm one connection and close it: its slot frees 100 ms later,
    // while the fill is already opening the cap's four.
    drop(auth(&addr, &c).expect("the warm connection"));
    connection_cap_check(&addr, &c).expect("a faithful slow-release mock must pass");
}

/// R75 F6: the retry must not turn a stuck cap into a pass. A server that
/// never frees a slot still fails with the existing refusal message, after
/// the 2 s retry window.
#[test]
fn a_server_that_never_releases_still_fails() {
    let c = cfg();
    let addr = spawn_stuck_full();
    let started = Instant::now();
    let err = connection_cap_check(&addr, &c).unwrap_err();
    assert!(
        err.contains("connection 0 of the first 4 was refused"),
        "{err}"
    );
    assert!(err.contains("too many connections"), "{err}");
    assert!(
        started.elapsed() >= Duration::from_secs(2),
        "gave up after {:?}, before the 2 s retry window",
        started.elapsed()
    );
}

#[test]
fn missing_auth_is_caught() {
    let c = cfg();
    let addr = spawn(Mode::NoAuth, c.clone());
    let err = scenario(&addr, &c).unwrap_err();
    assert!(err.contains("without AUTH"), "{err}");
}

#[test]
fn a_password_leak_is_caught() {
    let c = cfg();
    let addr = spawn(Mode::LeaksPassword, c.clone());
    let err = scenario(&addr, &c).unwrap_err();
    assert!(err.contains("password"), "{err}");
}

#[test]
fn missing_limits_are_caught() {
    let c = cfg();
    let addr = spawn(Mode::NoLimits, c.clone());
    let err = scenario(&addr, &c).unwrap_err();
    assert!(err.contains("ERR limit"), "{err}");
}

#[test]
fn an_uncapped_server_is_caught() {
    let c = cfg();
    let addr = spawn(Mode::Uncapped, c.clone());
    let err = scenario(&addr, &c).unwrap_err();
    assert!(err.contains("cap"), "{err}");
}

/// R99 A3: the timeout step's DDL meets ticket 0's two-column minimum.
#[test]
fn r99_a3_two_columns() {
    let ddl = timeout_ddl("a");
    let cols = ddl
        .split_once('(')
        .and_then(|(_, rest)| rest.split_once(')'))
        .map(|(inside, _)| inside.split(',').count())
        .unwrap_or(0);
    assert_eq!(cols, 2, "the timeout table DDL has {cols} columns: {ddl}");
}

/// R99 A3: a correct fast answer passes; a wrong answer and an immediate
/// `ERR limit` fail; a late `ERR limit` passes.
#[test]
fn r99_a3_cancellation_verdicts() {
    let rows = |n: &str| Response::Rows {
        ncols: 1,
        headers: vec!["COUNT(*)".to_string()],
        rows: vec![vec![n.to_string()]],
        end_count: 1,
    };
    let limit = Response::Err {
        class: "limit".to_string(),
        text: "statement cancelled".to_string(),
    };
    assert!(
        cancellation_verdict(&rows(STATEMENT_BUDGET_MATCHES), 0.4, 5.0).is_ok(),
        "a correct fast answer must pass"
    );
    assert!(
        cancellation_verdict(&rows(STATEMENT_BUDGET_MATCHES), 7.0, 5.0).is_err(),
        "a correct answer outside the budget must fail"
    );
    assert!(
        cancellation_verdict(&rows("1"), 0.4, 5.0).is_err(),
        "a wrong answer must fail"
    );
    assert!(
        cancellation_verdict(&limit, 0.2, 5.0).is_err(),
        "an early ERR limit must fail (the workload never ran)"
    );
    assert!(
        cancellation_verdict(&limit, 4.0, 5.0).is_ok(),
        "a reasonable late ERR limit must pass"
    );
    assert!(
        cancellation_verdict(&limit, 8.0, 5.0).is_err(),
        "an ERR limit outside the budget must fail"
    );
}

/// R106 H4: an ERR limit has an upper bound; 3-6 s passes, 8 s fails.
#[test]
fn r106_h4_limit_has_an_upper_bound() {
    let limit = Response::Err {
        class: "limit".to_string(),
        text: "statement cancelled".to_string(),
    };
    assert!(cancellation_verdict(&limit, 3.0, 5.0).is_ok());
    assert!(cancellation_verdict(&limit, 6.0, 5.0).is_ok());
    assert!(cancellation_verdict(&limit, 8.0, 5.0).is_err());
}

/// R100 B4: a clean close is retryable like ERR limit; a timeout is not.
#[test]
fn r100_b4_connection_cap() {
    assert!(clean_close("connection reset by peer"));
    assert!(clean_close("unexpected EOF"));
    assert!(!clean_close("timed out waiting for response"));
    assert!(!clean_close("connection timed out"));
}

/// R100 B4: a clean close at the cap is retried; a hang is a failure.
#[test]
fn r100_b4_connection_cap_clean_close_and_hang() {
    let cfg = SecurityConfig {
        password: "pw".to_string(),
        timeout: Duration::from_millis(500),
        max_stmt: 1 << 20,
        max_depth: 64,
        max_conns: 4,
        statement_secs: 5.0,
    };
    let addr = spawn(Mode::CleanClose, cfg.clone());
    assert!(
        connection_cap_check(&addr, &cfg).is_ok(),
        "a clean close must be a refusal"
    );
    let addr = spawn(Mode::Hang, cfg.clone());
    let err = connection_cap_check(&addr, &cfg).unwrap_err();
    assert!(err.contains("did not refuse cleanly"), "{err}");
}
