//! Stage 18 (hostile input and limits): AUTH, fuzzing, recursion, statement
//! size, cancellation, slow-loris and the connection cap
//! (docs/PROPOSAL-sdb-sql.md, "18. Hostile input and limits").
//!
//! The pipeline restarts the candidate on a fresh scratch store with
//! `SDB_SQL_PASSWORD` set. This scenario drives the raw text protocol (the
//! differential client cannot authenticate) and checks, in order:
//!
//! 1. no `AUTH` / a wrong password -> `ERR auth`; the password never appears
//!    in an error; a correct `AUTH` unlocks the connection;
//! 2. deterministic byte fuzzing and grammar mutations never kill the
//!    server (a valid query still answers);
//! 3. a 10,000-deep expression -> `ERR limit`, no stack overflow;
//! 4. a statement over 16 MiB -> `ERR limit`, and the connection recovers;
//! 5. a query that runs for the 5 s statement budget -> `ERR limit`;
//! 6. a slow-loris client with a partial line does not starve another
//!    connection;
//! 7. at most 256 connections are open; the next is refused cleanly, an
//!    existing one still answers, and the cap releases after closes.

use super::wire::{read_response_ctx, Response};
use std::io::{BufReader, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

pub const FULL_MAX_STMT: usize = 16 * 1024 * 1024;
pub const FULL_MAX_DEPTH: usize = 10_000;
pub const FULL_MAX_CONNS: usize = 256;
pub const FULL_STATEMENT_SECS: f64 = 5.0;

/// The shape of one scenario run. The full config is the ticket's contract;
/// the unit tests shrink every limit and use a fast mock.
#[derive(Debug, Clone)]
pub struct SecurityConfig {
    pub password: String,
    pub timeout: Duration,
    pub max_stmt: usize,
    pub max_depth: usize,
    pub max_conns: usize,
    pub statement_secs: f64,
}

impl SecurityConfig {
    pub fn full(password: impl Into<String>) -> Self {
        Self {
            password: password.into(),
            timeout: Duration::from_secs(30),
            max_stmt: FULL_MAX_STMT,
            max_depth: FULL_MAX_DEPTH,
            max_conns: FULL_MAX_CONNS,
            statement_secs: FULL_STATEMENT_SECS,
        }
    }
}

/// A raw text-protocol connection (AUTH needs lines the differential client
/// would otherwise treat as statements).
struct Raw {
    reader: BufReader<TcpStream>,
    timeout: Duration,
    step: &'static str,
}

impl Raw {
    fn connect(addr: &str, timeout: Duration, step: &'static str) -> Result<Self, String> {
        let stream = TcpStream::connect(addr).map_err(|e| format!("connect: {e}"))?;
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|e| format!("read timeout: {e}"))?;
        stream
            .set_write_timeout(Some(timeout))
            .map_err(|e| format!("write timeout: {e}"))?;
        stream
            .set_nodelay(true)
            .map_err(|e| format!("nodelay: {e}"))?;
        Ok(Self {
            reader: BufReader::new(stream),
            timeout,
            step,
        })
    }

    fn set_step(&mut self, step: &'static str) {
        self.step = step;
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.reader
            .get_mut()
            .write_all(bytes)
            .map_err(|e| format!("write: {e}"))
    }

    fn response(&mut self) -> Result<Response, String> {
        read_response_ctx(&mut self.reader, Some((self.timeout, self.step)))
    }

    fn exec(&mut self, sql: &str) -> Result<Response, String> {
        self.send(sql.as_bytes())?;
        self.send(b"\n")?;
        self.response()
    }
}

fn auth(addr: &str, cfg: &SecurityConfig) -> Result<Raw, String> {
    let mut c = Raw::connect(addr, cfg.timeout, "AUTH")?;
    c.send(format!("AUTH {}\n", cfg.password).as_bytes())?;
    match c.response()? {
        Response::Ok(_) => Ok(c),
        other => Err(format!("AUTH answered {other:?}, expected OK")),
    }
}

fn expect_ok(resp: Response, what: &str) -> Result<(), String> {
    match resp {
        Response::Ok(_) => Ok(()),
        other => Err(format!("{what}: expected OK, got {other:?}")),
    }
}

fn expect_rows(resp: Response, what: &str) -> Result<Vec<Vec<String>>, String> {
    match resp {
        Response::Rows { rows, .. } => Ok(rows),
        other => Err(format!("{what}: expected ROWS, got {other:?}")),
    }
}

fn expect_limit(resp: Response, what: &str) -> Result<(), String> {
    match resp {
        Response::Err { class, .. } if class == "limit" => Ok(()),
        other => Err(format!("{what}: expected ERR limit, got {other:?}")),
    }
}

/// R99 A3: the cancellation step's contract. A correct join answer inside
/// the budget passes; an `ERR limit` before 3 s fails because the guard
/// did not run the workload; a late `ERR limit` passes. Anything else is
/// a wrong answer.
/// R105-1: the statement-budget join's expected count: three 1000-row
/// tables on one key.
pub(crate) const STATEMENT_BUDGET_MATCHES: &str = "1000000000";

fn cancellation_verdict(resp: &Response, elapsed: f64, statement_secs: f64) -> Result<(), String> {
    let floor = 3.0_f64.min(statement_secs * 0.6);
    // A correct answer counts only inside the budget plus a small margin
    // for the harness's own clock; a server with no timeout that answers
    // after 20 s is a failure.
    let budget = statement_secs + 1.0;
    match resp {
        Response::Rows { rows, .. }
            if rows == &[vec![STATEMENT_BUDGET_MATCHES.to_string()]] && elapsed <= budget =>
        {
            Ok(())
        }
        Response::Rows { rows, .. } if rows == &[vec![STATEMENT_BUDGET_MATCHES.to_string()]] => {
            Err(format!(
                "a correct answer took {elapsed:.2}s, outside the {budget:.1}s budget"
            ))
        }
        Response::Err { class, .. }
            if class == "limit" && elapsed >= floor && elapsed <= budget =>
        {
            Ok(())
        }
        Response::Err { class, .. } if class == "limit" && elapsed > budget => Err(format!(
            "the {statement_secs:.1}s statement was cancelled after {elapsed:.2}s, \
             outside the {budget:.1}s budget"
        )),
        Response::Err { class, .. } if class == "limit" => Err(format!(
            "the {statement_secs:.1}s statement was cancelled after {elapsed:.2}s; \
             the guard did not run the workload"
        )),
        other => Err(format!(
            "the statement-budget statement: expected the correct count or ERR limit, got {other:?}"
        )),
    }
}

fn no_password(text: &str, cfg: &SecurityConfig, what: &str) -> Result<(), String> {
    if text.contains(&cfg.password) {
        Err(format!("{what} leaked the password in its error text"))
    } else {
        Ok(())
    }
}

fn expect_one(c: &mut Raw, what: &str) -> Result<(), String> {
    let rows = expect_rows(c.exec("SELECT 1")?, what)?;
    if rows == vec![vec!["1".to_string()]] {
        Ok(())
    } else {
        Err(format!("{what}: SELECT 1 answered {rows:?}"))
    }
}

fn auth_checks(addr: &str, cfg: &SecurityConfig) -> Result<(), String> {
    // No AUTH.
    let mut c = Raw::connect(addr, cfg.timeout, "AUTH")?;
    match c.exec("SELECT 1")? {
        Response::Err { class, text } => {
            if class != "auth" {
                return Err(format!(
                    "without AUTH SELECT 1 answered ERR {class}, expected auth"
                ));
            }
            no_password(&text, cfg, "the missing-AUTH error")?;
        }
        other => {
            return Err(format!(
                "without AUTH SELECT 1 answered {other:?}, expected ERR auth"
            ))
        }
    }
    drop(c);

    // Wrong password (deliberately unrelated to the real one, so an echo
    // cannot be mistaken for a leak).
    let mut c = Raw::connect(addr, cfg.timeout, "AUTH")?;
    c.send(b"AUTH sdb-wrong-password\n")?;
    match c.response()? {
        Response::Err { class, text } => {
            if class != "auth" {
                return Err(format!(
                    "a wrong password answered ERR {class}, expected auth"
                ));
            }
            no_password(&text, cfg, "the wrong-password error")?;
        }
        other => {
            return Err(format!(
                "a wrong password answered {other:?}, expected ERR auth"
            ))
        }
    }
    drop(c);

    // Correct AUTH.
    let mut c = auth(addr, cfg)?;
    expect_one(&mut c, "after AUTH")?;
    Ok(())
}

fn fuzz_checks(addr: &str, cfg: &SecurityConfig) -> Result<(), String> {
    let mut c = auth(addr, cfg)?;
    c.set_step("byte fuzzing");
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    for _ in 0..60usize {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let len = 1 + (x as usize % 120);
        let mut line = Vec::with_capacity(len);
        // A leading letter guarantees the line is not whitespace-only (the
        // server may skip blank lines without answering).
        line.push(b'A' + (x % 26) as u8);
        while line.len() < len {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let b = (x & 0xff) as u8;
            line.push(if b == b'\n' || b == b'\r' { b'z' } else { b });
        }
        // R105 G3 / R106 H3: a close can surface on the write (EPIPE/
        // ECONNRESET) as well as the read; both reconnect, and only a
        // failed fresh AUTH fails the step.
        if c.send(&line).is_err() || c.send(b"\n").is_err() {
            c = auth(addr, cfg)?;
            c.set_step("byte fuzzing");
            continue;
        }
        match c.response() {
            Ok(_) => {}
            Err(_) => {
                c = auth(addr, cfg)?;
                c.set_step("byte fuzzing");
            }
        }
    }
    expect_one(&mut c, "after byte fuzzing")
}

fn mutation_checks(addr: &str, cfg: &SecurityConfig) -> Result<(), String> {
    let mut c = auth(addr, cfg)?;
    c.set_step("grammar mutations");
    let bases = [
        "SELECT 1",
        "CREATE TABLE mut (a INTEGER, b INTEGER)",
        "INSERT INTO mut VALUES (1, 1)",
        "SELECT a FROM mut",
        "SELECT COUNT(*) FROM mut",
    ];
    for (i, base) in bases.iter().enumerate() {
        for kind in 0..6 {
            let mut s = base.to_string();
            match kind {
                0 => s = s.replace(' ', ""),
                1 => s = s.to_uppercase(),
                2 => s.push(';'),
                3 => s = s.chars().rev().collect(),
                4 => s = s.replace("SELECT", "SELEC"),
                _ => s.insert(1, '('),
            }
            c.send(s.as_bytes())?;
            c.send(b"\n")?;
            match c.response() {
                Ok(_) => {}
                Err(e) => {
                    return Err(format!(
                        "grammar mutation {i}.{kind} ({s:?}) killed the connection: {e}"
                    ))
                }
            }
        }
    }
    expect_one(&mut c, "after grammar mutations")
}

fn nesting_check(addr: &str, cfg: &SecurityConfig) -> Result<(), String> {
    let mut c = auth(addr, cfg)?;
    c.set_step("the deeply nested expression");
    let depth = cfg.max_depth + 1;
    let sql = format!("SELECT {}1{}", "(".repeat(depth), ")".repeat(depth));
    expect_limit(c.exec(&sql)?, "a deeply nested expression")?;
    expect_one(&mut c, "after a deeply nested expression")
}

fn oversize_check(addr: &str, cfg: &SecurityConfig) -> Result<(), String> {
    let mut c = auth(addr, cfg)?;
    c.set_step("the oversized statement");
    let mut sql = String::with_capacity(cfg.max_stmt + 32);
    sql.push_str("SELECT '");
    sql.extend(std::iter::repeat_n('x', cfg.max_stmt + 1));
    sql.push('\'');
    c.send(sql.as_bytes())?;
    c.send(b"\n")?;
    expect_limit(c.response()?, "a statement over the size cap")?;
    expect_one(&mut c, "after an oversized statement")
}

fn slow_loris_check(addr: &str, cfg: &SecurityConfig) -> Result<(), String> {
    let mut slow = auth(addr, cfg)?;
    slow.set_step("the slow-loris partial line");
    slow.send(b"SELECT ")?; // a partial statement, no newline
    std::thread::sleep(Duration::from_millis(800));
    let mut c = auth(addr, cfg)?;
    c.set_step("another connection while slow-loris is pending");
    let started = Instant::now();
    expect_one(&mut c, "while a slow-loris client is pending")?;
    if started.elapsed() > Duration::from_secs(5) {
        return Err(format!(
            "a slow-loris client delayed another connection by {:.1}s",
            started.elapsed().as_secs_f64()
        ));
    }
    drop(slow);
    Ok(())
}

/// R99 A3: the timeout step's tables carry the ticket-0 minimum of two
/// columns, not the one-column shape ticket 0 rejects.
fn timeout_ddl(table: &str) -> String {
    format!("CREATE TABLE {table} (k INTEGER, v TEXT)")
}

fn statement_timeout_check(addr: &str, cfg: &SecurityConfig) -> Result<(), String> {
    let mut c = auth(addr, cfg)?;
    c.set_step("the statement-budget step");
    for t in ["a", "b", "c"] {
        // R99 A3: ticket 0 says 2-6 columns; one column is below it.
        expect_ok(c.exec(&timeout_ddl(t))?, &format!("CREATE TABLE {t}"))?;
    }
    // R105-1/H4: all 1000 rows of each table carry the same key, so the
    // three-table join is 1000^3 = 1e9 matches; the 5 s cancellation is
    // exercised. R105-4: table d is gone.
    for t in ["a", "b", "c"] {
        expect_ok(c.exec("BEGIN")?, "BEGIN (load)")?;
        for _ in 0..1000 {
            c.send(format!("INSERT INTO {t} VALUES (0, 'v')\n").as_bytes())?;
        }
        for i in 0..1000 {
            expect_ok(c.response()?, &format!("INSERT {t} row {i}"))?;
        }
        expect_ok(c.exec("COMMIT")?, "COMMIT (load)")?;
    }
    let started = Instant::now();
    let resp = c.exec(
        "SELECT COUNT(*) FROM a INNER JOIN b ON a.k = b.k \
         INNER JOIN c ON b.k = c.k",
    )?;
    let elapsed = started.elapsed();
    cancellation_verdict(&resp, elapsed.as_secs_f64(), cfg.statement_secs)?;
    expect_one(&mut c, "after the statement-budget step")
}

/// AUTH for the cap fill. A refusal answered `ERR limit` is retryable:
/// the earlier checks' closes can take a few ms to free their slots, and
/// a correct server may still count a closed socket when the fill starts
/// (CI 42655763250: "connection 3 of the first 4 was refused"). Any other
/// failure is final. The bool says whether the error may be retried.
/// R100 B4: the peer closed the socket without an error line. A timeout is
/// not a clean close.
fn clean_close(error: &str) -> bool {
    let l = error.to_ascii_lowercase();
    (l.contains("connection reset")
        || l.contains("connection closed")
        || l.contains("broken pipe")
        || l.contains("unexpected eof")
        || l.contains("eof"))
        && !l.contains("timed out")
        && !l.contains("timeout")
}

fn auth_for_cap(addr: &str, cfg: &SecurityConfig) -> Result<Raw, (bool, String)> {
    let mut c = match Raw::connect(addr, cfg.timeout, "AUTH") {
        Ok(c) => c,
        Err(e) => return Err((false, e)),
    };
    if let Err(e) = c.send(format!("AUTH {}\n", cfg.password).as_bytes()) {
        return Err((false, e));
    }
    match c.response() {
        Ok(Response::Ok(_)) => Ok(c),
        Ok(Response::Err { class, text }) if class == "limit" => {
            Err((true, format!("AUTH answered ERR limit: {text}")))
        }
        Ok(other) => Err((false, format!("AUTH answered {other:?}, expected OK"))),
        // R100 B4: a clean close is a refusal too; it is retried like
        // ERR limit. A timeout/hang is a real failure.
        Err(e) if clean_close(&e) => Err((true, e)),
        Err(e) => Err((false, e)),
    }
}

fn connection_cap_check(addr: &str, cfg: &SecurityConfig) -> Result<(), String> {
    let mut held = Vec::with_capacity(cfg.max_conns);
    // R75 F6: a refusal answered `ERR limit` is retried for up to 2 s,
    // 50 ms apart, like the release step at the end of this check. Any
    // other refusal, or a cap still full after 2 s, fails as before.
    let fill_deadline = Instant::now() + Duration::from_secs(2);
    for i in 0..cfg.max_conns {
        loop {
            match auth_for_cap(addr, cfg) {
                Ok(c) => {
                    held.push(c);
                    break;
                }
                Err((true, _)) if Instant::now() < fill_deadline => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err((_, e)) => {
                    return Err(format!(
                        "connection {i} of the first {} was refused: {e}",
                        cfg.max_conns
                    ))
                }
            }
        }
    }
    let mut extra = Raw::connect(addr, cfg.timeout, "the connection-cap probe")?;
    // A server that closes at once can also fail the send.
    let answer = extra
        .send(format!("AUTH {}\n", cfg.password).as_bytes())
        .and_then(|()| extra.response());
    match answer {
        Ok(Response::Ok(_)) => {
            return Err(format!(
                "connection {} was accepted beyond the {}-connection cap",
                cfg.max_conns + 1,
                cfg.max_conns
            ))
        }
        // A clean error line or a clean close are both refusals; a hang
        // (a timeout) is not.
        Ok(Response::Err { .. }) => {}
        Err(e) if clean_close(&e) => {}
        Err(e) => {
            return Err(format!(
                "connection {} did not refuse cleanly: {e}",
                cfg.max_conns + 1
            ))
        }
        Ok(other) => {
            return Err(format!(
                "connection {} answered {other:?}, expected a clean refusal",
                cfg.max_conns + 1
            ))
        }
    }
    held[0].set_step("an existing connection with the cap full");
    expect_one(&mut held[0], "an existing connection with the cap full")?;
    drop(extra);
    drop(held);

    // The cap must release when the held connections close.
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match auth(addr, cfg) {
            Ok(_) => return Ok(()),
            Err(e) => {
                if Instant::now() >= deadline {
                    return Err(format!("the connection cap did not release: {e}"));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

/// The stage-18 contract. The caller owns the password, the scratch store
/// and the cgroup/pids limits.
pub fn scenario(addr: &str, cfg: &SecurityConfig) -> Result<String, String> {
    auth_checks(addr, cfg)?;
    fuzz_checks(addr, cfg)?;
    mutation_checks(addr, cfg)?;
    nesting_check(addr, cfg)?;
    oversize_check(addr, cfg)?;
    slow_loris_check(addr, cfg)?;
    statement_timeout_check(addr, cfg)?;
    connection_cap_check(addr, cfg)?;
    Ok(format!(
        "auth enforced; fuzz/mutations survived; nesting, {}-byte, {:.0}s and slow-loris limits held; {}-connection cap enforced",
        cfg.max_stmt, cfg.statement_secs, cfg.max_conns
    ))
}

#[cfg(test)]
mod tests;
