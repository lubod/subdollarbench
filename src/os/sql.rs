//! Tickets 25 and 26: SQLite, unchanged, on the model's kernel. Here are the scripts that it
//! runs: whatever they print is the same on every machine that calculates and keeps files as
//! Linux does. One row of a result is one line, `NAME: a|b|c`.

use super::cases::{Answer, Case, Cut, Disk, Order, Server, READY};
use super::hard::{Hard, Names};
use super::programs::{Program, Rng, Step};
use std::collections::BTreeMap;

/// The text of a program that is SQLite itself (`lab/drive.py`, `Dockerfile.os`).
pub const SQLITE: &str = "// SQLite\n";

/// What a database holds, so that later scripts, also of later boots, can go on with it.
#[derive(Debug, Clone)]
pub struct Book {
    pub name: String,
    /// The most rows that `items` can have now.
    items: u64,
    /// Numbers the names that must be new.
    made: u64,
    /// Whether it has the tables that several programs change at the same time.
    counted: bool,
    /// Ticket 26: the file that a program of the boot before worked in: name, rounds, values.
    steady: Option<(String, u64, u64)>,
}

fn few(rng: &mut Rng) -> u64 {
    rng.range(3, 9)
}

/// A picture from arithmetic with real numbers: one wrong register changes it.
fn picture(rng: &mut Rng) -> String {
    let (wide, high) = (rng.range(30, 44), rng.range(9, 14));
    let (left, top) = (rng.range(190, 220), rng.range(100, 125));
    format!(
        "with recursive xs(x, i) as (values(-{left}/100.0, 0) union all select x + 3.0/{wide}, i + 1 from xs where i < {wide}), \
         ys(y, j) as (values(-{top}/100.0, 0) union all select y + 2.4/{high}, j + 1 from ys where j < {high}), \
         m(n, i, j, cx, cy, x, y) as (select 0, i, j, x, y, 0.0, 0.0 from xs, ys union all \
         select n + 1, i, j, cx, cy, x*x - y*y + cx, 2.0*x*y + cy from m where x*x + y*y < 4.0 and n < 20), \
         top(n, i, j) as (select max(n), i, j from m group by j, i) \
         select group_concat(substr(' .:-=+*#%@', 1 + min(n, 19)/2, 1), '') || '|' from (select * from top order by j, i) group by j;"
    )
}

/// A question that needs no table.
fn alone(rng: &mut Rng) -> String {
    let n = rng.range(20, 400);
    match rng.range(0, 7) {
        0 => format!("with recursive c(n, s) as (values({}, 0) union all select iif(n % 2, 3*n + 1, n/2), s + 1 from c where n > 1) select max(n), max(s), sum(n) from c;", rng.range(1000, 90_000)),
        1 => format!("with recursive n(i) as (values(1) union all select i + 1 from n where i < {n}) select sum(1.0/i), avg(i*i), total(1.0/(i*i)), printf('%.12f', sum(1.0/(i*i))) from n;"),
        2 => format!("select date('2026-12-30', '+{n} days'), strftime('%w %j %H:%M', '2027-03-0{}', '-{n} minutes'), julianday('2027-01-01') - julianday('1999-12-{}');", rng.range(1, 9), rng.range(10, 28)),
        3 => format!("select json_extract('{{\"a\":[1,{n},{{\"b\":2.5}}]}}', '$.a[1]', '$.a[2].b'), json_group_array(value * 2) from json_each('[{},{n},0.125]');", rng.range(1, 99)),
        4 => format!("select {n} * 1.1, {n} / 7.0, round({n} / 7.0, 3), cast({n} * 1.7 as int), {n} % 7, 1e300 * 1e10, -{n} >> 2, ~{n};"),
        5 => format!("with recursive p(n) as (values(2) union all select n + 1 from p where n < {}) select group_concat(n) from (select n from p where not exists (select 1 from p q where q.n < p.n and p.n % q.n = 0) order by n);", rng.range(40, 120)),
        6 => format!("select hex('x{n}'), quote(zeroblob({})), upper('abc') || lower('DEF'), replace('a-b-c', '-', '{n}'), instr('hello {n}', '{}'), unicode('~'), char(65, {}, 67);", rng.range(1, 9), n % 10, rng.range(68, 90)),
        _ => format!("select printf('%08.3f|%+d|%x|%e|%5s|%-5s|', {n} / 3.0, {n}, {n}, {n} * 1234.5678, 'ab', 'cd');"),
    }
}

impl Book {
    pub fn new(name: String) -> Self {
        Self {
            name,
            items: 0,
            made: 0,
            counted: false,
            steady: None,
        }
    }

    fn head(&self, rng: &mut Rng) -> String {
        let mode = rng.pick(&["delete", "delete", "truncate", "persist", "memory"]);
        // A small cache: pages are written before the end, and read again.
        let pages = rng.pick(&[5, 10, 20, 50, 500]);
        format!(
            "--db {}\npragma journal_mode={mode};\npragma cache_size={pages};\n",
            self.name
        )
    }

    /// The first script on a database.
    pub fn found(&mut self, rng: &mut Rng, counted: bool) -> String {
        self.items = rng.range(300, 1200);
        self.counted = counted;
        let mut s = format!(
            "--db {}\npragma page_size={};\npragma cache_size={};\n",
            self.name,
            rng.pick(&[512, 1024, 2048, 4096, 8192]),
            rng.pick(&[10, 20, 200]),
        );
        s.push_str("create table items(id integer primary key, a int, b text, c real);\ncreate table log(k text primary key, n int, w real) without rowid;\n");
        s.push_str(rng.pick(&[
            "create index by_a on items(a);\n",
            "create index by_a on items(a, b);\n",
            "create index by_a on items(a desc);\ncreate index by_half on items(b) where a % 2 = 0;\n",
        ]));
        let (x, y) = (rng.pick(&[7919, 104_729, 1299]), rng.pick(&[1009, 499, 97]));
        s.push_str(&format!(
            "begin;\nwith recursive n(i) as (values(1) union all select i + 1 from n where i < {}) insert into items select i, i * {x} % {y}, 'row ' || (i * 31 % 977), i / {}.0 from n;\n",
            self.items,
            rng.pick(&[3, 7, 9, 11]),
        ));
        s.push_str(&format!(
            "insert into log(k, n, w) select 'k' || (id * 17 % 4001), id, c * 1.5 from items where id <= {};\ncommit;\n",
            rng.range(50, 250)
        ));
        if counted {
            s.push_str("create table tally(who text, n int, r real);\ncreate table sums(id integer primary key, n int, r real);\ninsert into sums values(1, 0, 0.0), (2, 100, 0.5);\n");
        }
        for _ in 0..rng.range(2, 3) {
            s.push_str(&self.ask(rng));
            s.push('\n');
        }
        s
    }

    /// A question whose answer has one order only.
    fn ask(&self, rng: &mut Rng) -> String {
        let (n, at) = (few(rng), rng.range(1, self.items));
        let a = rng.range(5, 90);
        match rng.range(0, 11) {
            0 => "select count(*), sum(a), round(avg(c), 6), min(b), max(b), total(c) from items;".into(),
            1 => format!("select a % {n}, count(*), printf('%.5f', sum(c)), max(id) from items group by 1 order by 1;"),
            2 => format!("select group_concat(b, ',') from (select b from items where a between {a} and {} order by a, id limit {n});", a + 20),
            3 => format!("select id, a, sum(a) over (order by id rows 3 preceding), rank() over (order by a, id), c from items order by id limit {n} offset {};", at / 2),
            4 => format!("select k, n, w, (select count(*) from items where a % 97 = log.n % 97) from log order by w desc, k limit {n};"),
            5 => format!("select json_group_array(json_object('id', id, 'b', b, 'c', c)) from (select * from items order by a, id limit 3 offset {n});"),
            6 => format!("select upper(substr(b, 2, 3)), hex(b), length(b), replace(b, ' ', '_'), typeof(c), c from items where id >= {at} order by id limit 2;"),
            7 => format!("select x.id, y.k, x.c + y.w from items x join log y on x.id = y.n where x.a > {a} order by y.w, y.k limit {n};"),
            8 => format!("select sum(c), avg(c * c) - avg(c) * avg(c) from items where a < {};", a * 5),
            9 => "select name, type, tbl_name from sqlite_schema order by name; pragma page_count; pragma freelist_count;".into(),
            10 => format!("select a, count(*) from items group by a having count(*) > 1 order by 2 desc, 1 limit {n};"),
            _ => format!("select count(*) from items where b like '%{n}%' and id not in (select n from log);"),
        }
    }

    /// Something that changes the database, with what it says about it.
    fn change(&mut self, rng: &mut Rng) -> String {
        let (n, x) = (few(rng), rng.range(1, 900));
        let to = x + rng.range(20, 200);
        self.made += 1;
        let new = self.made;
        let grows = self.items < 2500;
        match rng.range(0, 11) {
            0 | 1 if grows => {
                let more = rng.range(50, 300);
                self.items += more;
                format!("begin; with recursive n(i) as (values(1) union all select i + 1 from n where i < {more}) insert into items(a, b, c) select i * {x} % 1013, 'more ' || i, i * 0.37 from n; select changes(), last_insert_rowid(); commit;")
            }
            2 => format!("update items set c = c * 1.25 + {n}, b = b || '!' where a between {x} and {to}; select changes();"),
            3 => format!("begin; delete from items where a % {n} = 1; select changes(), (select count(*) from items); rollback; select count(*) from items;"),
            4 => format!("delete from items where id between {x} and {to}; select changes();"),
            5 => format!("begin; savepoint s; update items set a = a + 1000 where id % {n} = 0; select sum(a) from items; rollback to s; insert or replace into log(k, n, w) values('new{new}', {x}, {n}.5); release s; commit; select sum(a), (select count(*) from log) from items;"),
            6 => format!("insert into log(k, n, w) values('k17', {x}, 0.5) on conflict(k) do update set n = n + excluded.n, w = w / 3.0; select n, w from log where k = 'k17';"),
            7 => "vacuum; pragma integrity_check;".into(),
            8 => format!("create table t{new}(p int references items(id), q text check(length(q) < 40), unique(p, q)); insert into t{new} select id, b from items where id <= {to}; select count(*), max(q) from t{new}; drop table t{new};"),
            9 => format!("create trigger r{new} after update of a on items when new.id % 50 = 0 begin insert into log(k, n, w) values('t{new}-' || new.id, old.a, new.a); end; update items set a = a + {n} where id <= {to}; drop trigger r{new}; select count(*), sum(n) from log where k like 't{new}-%';"),
            10 => format!("alter table log add column x{new} default {n}; select sum(x{new}) from log;"),
            _ => format!("reindex; analyze; select count(*) from sqlite_stat1; insert or ignore into log(k, n, w) select 'k' || (id * 17 % 4001), id, c from items where id < {to}; select changes();"),
        }
    }

    /// A later script: changes and questions, at the end a check of the whole file, or an
    /// error in the middle of a transaction.
    pub fn work(&mut self, rng: &mut Rng, heavy: bool) -> String {
        let mut s = self.head(rng);
        for i in 0..rng.range(4, 6) {
            let line = match (i + rng.range(0, 1)) % 3 {
                0 => self.ask(rng),
                1 => self.change(rng),
                _ if heavy => picture(rng),
                _ => alone(rng),
            };
            s.push_str(&line);
            s.push('\n');
        }
        if rng.range(0, 3) == 0 {
            s.push_str(&format!(
                "begin; delete from log; {}\n",
                rng.pick(&[
                    "insert into items(id) select min(id) from items;",
                    "select count(*) from nowhere;",
                    "select abs(-9223372036854775807 - 1);",
                ])
            ));
        } else {
            s.push_str("pragma integrity_check;\n");
        }
        s
    }

    /// One of several that change the same tables at the same time. The sums do not depend
    /// on who comes first.
    pub fn count(&self, rng: &mut Rng, who: &str, times: u64) -> String {
        let mode = rng.pick(&["delete", "truncate", "persist"]);
        let mut s = format!(
            "--db {}\npragma busy_timeout=60000;\npragma journal_mode={mode};\n",
            self.name
        );
        for _ in 0..times {
            let (n, r) = (rng.range(1, 99), rng.range(1, 64));
            s.push_str(&format!("begin immediate; insert into tally values('{who}', {n}, {r} / 64.0); update sums set n = n + {n}, r = r + {r} / 64.0 where id = 1; update sums set n = n - {n} where id = 2; commit;\n"));
        }
        s.push_str(&format!(
            "select count(*), sum(n), sum(r) from tally where who = '{who}';\n"
        ));
        s
    }

    /// Whether all of them are there.
    pub fn total(&self, rng: &mut Rng) -> String {
        format!("--db {}\nselect who, count(*), sum(n), sum(r) from tally group by who order by who;\nselect * from sums order by id;\nselect (select sum(n) from tally) = (select n from sums where id = 1), (select sum(r) from tally) = (select r from sums where id = 1);\n{}\npragma integrity_check;\n", self.name, alone(rng))
    }

    /// Ticket 26: the first script. One transaction changes a row of `sums`, all rows of
    /// `wide`, which are on several pages, and adds one to `tally`.
    fn begin(&mut self, rng: &mut Rng) -> String {
        self.items = rng.range(300, 700);
        // `wide` has 5 to 8 pages, whatever their size: a transaction makes some 150 writes.
        let (page, pad) = (rng.pick(&[512, 1024, 4096]), rng.range(60, 120));
        format!(
            "--db {}\npragma page_size={};\nbegin;\n\
             create table items(id integer primary key, a int, b text, c real);\n\
             create table log(k text primary key, n int, w real) without rowid;\n\
             create table tally(who text, i int, n int, r real);\n\
             create table sums(id integer primary key, n int, r real);\n\
             create table wide(id integer primary key, n int, pad text);\n\
             with recursive n(i) as (values(1) union all select i + 1 from n where i < {}) insert into items select i, i * 7919 % 499, 'row ' || (i * 31 % 977), i / 7.0 from n;\n\
             insert into log select 'k' || id, id, c * 1.5 from items where id <= 90;\n\
             insert into sums values(1, 0, 0.0), (2, 100, 0.5);\n\
             insert into wide select id, 0, hex(zeroblob({})) from items where id <= {};\n\
             commit;\nselect 'ready';\n",
            self.name,
            page,
            self.items,
            pad,
            rng.range(5, 8) * page / (2 * pad),
        )
    }

    /// Ticket 26: transactions one after the other, and a line as soon as one is done.
    fn note(&self, rng: &mut Rng, who: &str, times: u64) -> String {
        // The calls of these two may be done twice, when a server is killed.
        let mode = rng.pick(&["truncate", "persist"]);
        let mut s = format!(
            "--db {}\npragma busy_timeout=60000;\npragma journal_mode={mode};\n",
            self.name
        );
        for i in 1..=times {
            let (n, r) = (rng.range(1, 99), rng.range(1, 64));
            s.push_str(&format!("begin immediate; insert into tally values('{who}', {i}, {n}, {r} / 64.0); update sums set n = n + {n}, r = r + {r} / 64.0 where id = 1; update wide set n = n + 1; update sums set n = n - {n} where id = 2; commit; {DONE} {i};\n"));
        }
        s
    }

    /// Ticket 26: questions beside them, about what nobody changes.
    fn read(&self, rng: &mut Rng) -> String {
        let mut s = format!("--db {}\npragma busy_timeout=60000;\n", self.name);
        for i in 0..rng.range(4, 6) {
            let line = match i % 2 {
                0 => self.ask(rng),
                _ => picture(rng),
            };
            // The number of pages is no question for now.
            s.push_str(line.split(" pragma page_count").next().unwrap_or(""));
            s.push('\n');
        }
        s
    }

    /// Ticket 26: whether every transaction is there whole or not at all; and how many of
    /// whom, which [`judge`] compares with what they said.
    fn check(&self, rng: &mut Rng) -> String {
        format!(
            "--db {}\npragma integrity_check;\n\
             select count(distinct n), max(n) = (select count(*) from tally) from wide;\n\
             select s.n = (select coalesce(sum(n), 0) from tally), s.r = (select total(r) from tally), s.n + t.n from sums s, sums t where s.id = 1 and t.id = 2;\n\
             select count(*) from (select 1 from tally group by who having max(i) <> count(*) or min(i) <> 1);\n\
             {HAS}, who, count(*) from tally group by who order by who;\n{}\n",
            self.name,
            alone(rng)
        )
    }
}

const DONE: &str = "select 'done',";
/// What such a line has in it.
const SAYS: &str = ": done|";
const HAS: &str = "select 'has'";

/// What a program of ticket 26 is there for.
enum Role {
    /// It does so many transactions.
    Notes(u64),
    /// It says how many are there.
    Checks,
    Other,
}

fn role(p: &Program) -> Role {
    let text = script_of(p);
    match text.matches(DONE).count() {
        0 if text.contains(HAS) => Role::Checks,
        0 => Role::Other,
        n => Role::Notes(n as u64),
    }
}

/// Ticket 26. Like `cases::judge`, but how many transactions a check finds depends on when
/// the power went: each one that was said to be done, and at most one more of each program.
/// `before`: "NAME LOW HIGH" for each program of the boots before on this disk. Returns the
/// same for the next one.
pub fn judge(
    case: &Case,
    answers: &[Answer],
    serial: &[u8],
    ended: &str,
    before: Option<&[String]>,
) -> Result<Vec<String>, String> {
    use super::cases::{blame, judge as compare};
    let mut known: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for line in before.unwrap_or_default() {
        let mut w = line.split(' ');
        let who = w.next().unwrap_or_default().to_string();
        let mut n = || w.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        known.insert(who, (n(), n()));
    }
    let cut = ended.starts_with("cut");
    let text = String::from_utf8_lossy(serial).replace("\r\n", "\n");
    let ready = format!("{READY}\n");
    let from = text.find(&ready).map_or(text.len(), |at| at + ready.len());
    // A line that the power cut off says nothing.
    let to = text.rfind('\n').map_or(from, |at| (at + 1).max(from));
    let lines: Vec<&str> = text[from..to].lines().collect();
    let own = |p: &Program| -> Vec<&str> {
        let (says, ends) = (format!("{}: ", p.name), format!("[{}] ", p.name));
        let mine = |l: &&&str| l.starts_with(&says) || l.starts_with(&ends);
        lines.iter().filter(mine).copied().collect()
    };
    let found = |p: &Program, l: &str| -> Option<(String, u64)> {
        let l = l.strip_prefix(&format!("{}: has|", p.name))?;
        let (who, n) = l.split_once('|')?;
        Some((who.to_string(), n.parse().ok()?))
    };
    // What the others print is Linux's, whenever the power went.
    let mut want = answers.to_vec();
    let mut counts: Vec<&str> = Vec::new();
    for (p, a) in case.programs.iter().zip(&mut want) {
        let mine = own(p);
        let over = mine.iter().any(|l| l.starts_with('['));
        match role(p) {
            Role::Other => {}
            Role::Notes(all) => {
                let done = mine.iter().filter(|l| l.contains(SAYS)).count() as u64;
                let most = if over { done } else { (done + 1).min(all) };
                known.insert(p.name.clone(), (done, most));
            }
            Role::Checks => {
                let text = String::from_utf8_lossy(&a.output).into_owned();
                let kept = text
                    .split_inclusive('\n')
                    .filter(|l| found(p, l.trim_end()).is_none());
                a.output = kept.collect::<String>().into_bytes();
                let has: Vec<(&str, (String, u64))> = mine
                    .iter()
                    .filter_map(|l| Some((*l, found(p, l)?)))
                    .collect();
                counts.extend(has.iter().map(|h| h.0));
                if !over {
                    continue;
                }
                let has: BTreeMap<String, u64> = has.into_iter().map(|h| h.1).collect();
                for (who, (low, high)) in &mut known {
                    let n = has.get(who).copied().unwrap_or(0);
                    if n < *low || n > *high {
                        let much = if low == high {
                            format!("{low}")
                        } else {
                            format!("{low} or {high}")
                        };
                        return Err(format!(
                            "the database has {n} transactions of {who}, which said that {low} were done: expected {much}\n{}",
                            blame(case, &format!("{}: ", p.name))
                        ));
                    }
                    (*low, *high) = (n, n);
                }
                if let Some(who) = has.keys().find(|w| !known.contains_key(*w)) {
                    return Err(format!(
                        "the database has transactions of {who}, which never ran\n{}",
                        blame(case, &format!("{}: ", p.name))
                    ));
                }
            }
        }
    }
    let next = known
        .iter()
        .map(|(who, (low, high))| format!("{who} {low} {high}"))
        .collect();
    if !cut {
        let rest: String = text
            .split_inclusive('\n')
            .filter(|l| !counts.contains(&l.trim_end_matches('\n')))
            .collect();
        return compare(case, &want, rest.as_bytes(), ended).map(|()| next);
    }
    for (p, a) in case.programs.iter().zip(&want) {
        let all = format!(
            "{}[{}] {}",
            String::from_utf8_lossy(&a.output),
            p.name,
            a.end
        );
        let all: Vec<&str> = all.lines().collect();
        let mine: Vec<&str> = own(p).into_iter().filter(|l| !counts.contains(l)).collect();
        if let Some(i) = (0..mine.len()).find(|&i| all.get(i) != Some(&mine[i])) {
            return Err(format!(
                "line {} of {} differs\n  expected: {}\n  got:      {}\n{}",
                i + 1,
                p.name,
                all.get(i).unwrap_or(&"(nothing)"),
                mine[i],
                blame(case, mine[i])
            ));
        }
    }
    Ok(next)
}

/// The boots of ticket 26: four processors, `files` and `disk` are killed while several
/// SQLites change one database, and in two of three boots the power goes.
pub fn whole(seed: &str, n: usize) -> Case {
    let first = n / 3 * 3;
    let row = &mut Rng::new(seed, 26, 1000 + first);
    let mut names = Names::default();
    let mut book = Book::new(names.fresh(row));
    (first..=n)
        .map(|m| storm(seed, m, &mut names, &mut book))
        .last()
        .expect("one boot at the least")
}

fn storm(seed: &str, n: usize, names: &mut Names, book: &mut Book) -> Case {
    let rng = &mut Rng::new(seed, 26, n);
    let begins = n.is_multiple_of(3);
    let mut early = vec![program(names, rng, |rng, _| match begins {
        true => book.begin(rng),
        false => book.check(rng),
    })];
    let writers = rng.range(2, 3);
    let mut times = 0;
    let mut all: Vec<Program> = (0..writers)
        .map(|_| {
            let each = rng.range(12, 40 / writers + 5);
            times += each;
            program(names, rng, |rng, who| book.note(rng, who, each))
        })
        .collect();
    all.push(program(names, rng, |rng, _| book.read(rng)));
    // Beside them, the calls that a SQLite makes too seldom to be hit by every kill.
    // And floating-point registers in use on every processor, before and after.
    let mut reals = || {
        Step::Hard(Hard::Reals {
            k: rng.range(3, 5),
            rounds: rng.range(4, 8) * 1_000_000,
            v: rng.draw() >> 8,
        })
    };
    let (one, two) = (reals(), reals());
    let (file, rounds, v) = (names.fresh(rng), rng.range(60, 90), rng.draw() >> 8);
    let mut steady = vec![one];
    // What the power left of the last boot's file; then a new one.
    if let Some((name, rounds, v)) = book.steady.take().filter(|_| !begins) {
        steady.push(Step::Hard(Hard::Left { name, rounds, v }));
    }
    book.steady = Some((file.clone(), rounds, v));
    let name = file.clone();
    steady.push(Step::Hard(Hard::Steady { name, rounds, v }));
    steady.extend([two, super::cases::exit(rng)]);
    all.push(Program::new(names.fresh(rng), steady, rng));
    let mut late = Vec::new();
    if n % 3 == 2 {
        late.push(program(names, rng, |rng, _| book.check(rng)));
    }
    let scripts = early.iter().chain(&all).chain(&late);
    let files: Vec<(String, String)> = scripts
        .filter(|p| !script_of(p).is_empty())
        .map(|p| (format!("{}.sql", p.name), script_of(p).to_string()))
        .chain([(file, String::new())])
        .collect();
    let written = files.len() as u64;
    let writer = vec![Step::Hard(Hard::Scribe { files }), super::cases::exit(rng)];
    let writer = Program::new(names.fresh(rng), writer, rng);
    // Who ends the servers, and when: `kill` after so many microseconds.
    let strikes = (0..rng.range(6, 14))
        .map(|_| (rng.pick(&[2, 2, 3]), rng.range(1000, 40_000)))
        .collect();
    let killer = vec![Step::Strikes(strikes), super::cases::exit(rng)];
    all.push(Program::new(names.fresh(rng), killer, rng));
    let said = |ps: &[Program]| {
        ps.iter()
            .map(|p| p.name.clone())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut init = format!(
        "keep disk files\nrun {} {}\ntogether {}\n",
        writer.name,
        said(&early),
        said(&all)
    );
    if !late.is_empty() {
        init.push_str(&format!("run {}\n", said(&late)));
    }
    // Sometimes while the first check puts the database in order again.
    let (after, counted) = match rng.range(0, 3) {
        0 if !begins => (written, ""),
        _ => (rng.range(1, times - writers), SAYS),
    };
    let cut = Cut {
        early: false,
        after,
        place: rng.range(0, 148).min(99) + rng.pick(&[0, 100, 100]),
        // Mostly a part of it: a request has two sectors at the least.
        eighths: rng.pick(&[0, 4, 5, 6, 7, 7]),
    };
    let mut programs = vec![writer];
    programs.append(&mut early);
    programs.append(&mut all);
    programs.append(&mut late);
    Case {
        init,
        programs,
        files: Vec::new(),
        order: Order::Free,
        server: Some(Server::Own),
        disk: Some(Disk {
            sectors: 16_384,
            base: 0,
            ours: n / 3 == 1,
            kept: !begins,
            compared: false,
            cut: (n % 3 != 2).then_some(cut),
        }),
        cores: 4,
        screen: None,
        counted,
    }
}

/// A program that is SQLite, with its script.
fn program(
    names: &mut Names,
    rng: &mut Rng,
    text: impl FnOnce(&mut Rng, &str) -> String,
) -> Program {
    let name = names.fresh(rng);
    let text = text(rng, &name);
    Program {
        steps: vec![Step::Hard(Hard::Sql { text })],
        source: SQLITE.into(),
        name,
    }
}

/// The steps of ticket 25 that call the kernel themselves, each twice in a check.
fn calls(rng: &mut Rng, names: &mut Names, kind: u64) -> Hard {
    let v = rng.draw() >> 8;
    match kind % 8 {
        0 => Hard::Reals {
            k: rng.range(2, 4),
            rounds: rng.range(2_000_000, 5_000_000),
            v,
        },
        1 => Hard::Heap {
            pages: rng.range(20, 300),
            v,
        },
        2 => Hard::Places {
            pages: rng.range(12, 60),
            v,
        },
        3 => Hard::Sizes {
            name: names.fresh(rng),
            len: rng.range(9000, 30_000),
            v,
        },
        4 => Hard::Pieces {
            name: names.fresh(rng),
            v,
        },
        5 => Hard::Folder {
            name: names.fresh(rng),
            v,
        },
        6 => Hard::Locks {
            name: names.fresh(rng),
            k: 1,
            n: rng.range(90, 140),
            v,
        },
        _ => Hard::Locks {
            name: names.fresh(rng),
            k: 2,
            n: rng.range(90, 140),
            v,
        },
    }
}

/// The boots of ticket 25: three, three and two in a row on one disk each.
pub fn case(seed: &str, n: usize) -> Case {
    let first = n / 3 * 3;
    let row = &mut Rng::new(seed, 25, 1000);
    let mut kinds: Vec<u64> = (0..16).collect();
    row.shuffle(&mut kinds);
    let mut names = Names::default();
    let mut books: Vec<Book> = (0..3).map(|_| Book::new(names.fresh(row))).collect();
    // The boots before this one have changed the databases.
    (first..=n)
        .map(|m| boot(seed, m, &mut names, &mut books, &kinds[2 * m..2 * m + 2]))
        .last()
        .expect("one boot at the least")
}

fn boot(seed: &str, n: usize, names: &mut Names, books: &mut [Book], kinds: &[u64]) -> Case {
    let rng = &mut Rng::new(seed, 25, n);
    // What comes after the first program: `run` or `together`, and whose.
    let mut lines: Vec<(bool, Vec<Program>)> = Vec::new();
    let [a, b, c] = books else {
        unreachable!("three databases")
    };
    match n {
        0 | 3 | 6 => {
            let counted = n > 0;
            let mut all = vec![program(names, rng, |rng, _| a.found(rng, counted))];
            all.push(program(names, rng, |rng, _| b.found(rng, false)));
            all.push(program(names, rng, |rng, _| a.work(rng, false)));
            lines.push((false, all));
        }
        1 => {
            let mut all = vec![program(names, rng, |rng, _| {
                c.found(rng, false) + &picture(rng)
            })];
            all.push(program(names, rng, |rng, _| a.work(rng, true)));
            all.push(program(names, rng, |rng, _| b.work(rng, true)));
            lines.push((true, all));
        }
        4 | 7 => {
            let k = if n == 4 { 3 } else { 2 };
            let mut all: Vec<Program> = (0..k)
                .map(|_| program(names, rng, |rng, who| a.count(rng, who, 25)))
                .collect();
            if n == 7 {
                all.push(program(names, rng, |rng, _| b.work(rng, true)));
            }
            lines.push((true, all));
            lines.push((false, vec![program(names, rng, |rng, _| a.total(rng))]));
        }
        _ => {
            let mut all = vec![program(names, rng, |rng, _| a.work(rng, false))];
            all.push(program(names, rng, |rng, _| b.work(rng, false)));
            all.push(program(names, rng, |rng, _| {
                if n == 2 {
                    c.work(rng, false)
                } else {
                    a.total(rng)
                }
            }));
            lines.push((false, all));
        }
    }
    let files = lines
        .iter()
        .flat_map(|l| &l.1)
        .map(|p| (format!("{}.sql", p.name), script_of(p).to_string()));
    let mut steps = vec![Step::Hard(Hard::Scribe {
        files: files.collect(),
    })];
    for kind in kinds {
        steps.push(Step::Hard(calls(rng, names, *kind)));
    }
    steps.push(super::cases::exit(rng));
    let writer = Program::new(names.fresh(rng), steps, rng);
    let mut init = format!("server disk files\nrun {}\n", writer.name);
    let order = if lines.iter().any(|l| l.0) {
        Order::Free
    } else {
        Order::Turn
    };
    let mut programs = vec![writer];
    for (together, all) in lines {
        let names: Vec<String> = all.iter().map(|p| p.name.clone()).collect();
        let verb = if together { "together" } else { "run" };
        init.push_str(&format!("{verb} {}\n", names.join(" ")));
        programs.extend(all);
    }
    Case {
        init,
        programs,
        files: Vec::new(),
        order,
        server: Some(Server::Own),
        disk: Some(Disk {
            sectors: 16_384,
            base: 0,
            ours: matches!(n, 3..=5),
            kept: !n.is_multiple_of(3),
            compared: false,
            cut: None,
        }),
        cores: 1,
        screen: None,
        counted: "",
    }
}

/// The SQL of a program that is SQLite.
pub fn script_of(p: &Program) -> &str {
    match &p.steps[0] {
        Step::Hard(Hard::Sql { text }) => text,
        _ => "",
    }
}
