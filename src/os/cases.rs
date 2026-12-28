//! What each ticket boots, and the comparison with Linux. Pure code: the
//! containers are in `lab.rs`.

use super::programs::{Program, Ptr, Rng, Step, Wrong, BAD_MAPS};

/// Boots per ticket in one verification.
pub const CASES: usize = 8;
/// The line the kernel prints when it is up; grading starts after it.
pub const READY: &str = "sdb-os: ready";

/// The tickets that exist so far.
pub const TITLES: [&str; 8] = [
    "Boot and list the bundle",
    "Run programs one after the other",
    "A wrong access stops only its program",
    "Bad calls and bad pointers get an error",
    "Several programs share the processor",
    "Programs that sleep",
    "Start a copy and wait for it",
    "Memory on request",
];

#[derive(Debug, Clone)]
pub struct Case {
    pub init: String,
    pub programs: Vec<Program>,
    /// Plain files, in bundle order after `init`.
    pub files: Vec<(String, Vec<u8>)>,
    pub order: Order,
}

/// Which order of the lines is right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// `run`: the programs one after the other.
    Turn,
    /// `together`: only each program's own lines are in order.
    Free,
    /// As `Free`, and none ends before all have printed a line (ticket 4).
    Share,
    /// As `Free`, and sleepers wake in time (ticket 5).
    Wake,
}

/// How a program ended on Linux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub output: Vec<u8>,
    /// `exit 7` or `killed 11`.
    pub end: String,
}

/// Addresses no program owns: null, the kernel, the bundle, devices, both
/// halves' edges and the top of the address space.
const FORBIDDEN: [u64; 11] = [
    0,
    8,
    0xfff,
    0x1000_0000,
    0x4000_0000,
    0x8020_0000,
    0x8400_0000,
    1 << 38,
    1 << 63,
    u64::MAX - 7,
    0xffff_ffc0_8000_0000,
];

fn text(rng: &mut Rng) -> String {
    let n = rng.range(0, 110);
    (0..n)
        .map(|_| rng.pick(b" abcdefghXYZ.,!?0123") as char)
        .collect()
}

fn ordinary(rng: &mut Rng) -> Step {
    match rng.range(0, 7) {
        0 | 1 => Step::Say(text(rng)),
        2 | 3 => Step::Mix {
            rounds: rng.range(1, 90_000),
            seed: rng.draw(),
        },
        4 => Step::Deep {
            // 1,200 levels stay under half of the promised 1 MiB of stack.
            levels: rng.range(1, 1_200),
            seed: rng.draw(),
        },
        5 => Step::Zero,
        6 => Step::Words(rng.range(0, 3), rng.range(0, 3)),
        _ => Step::Clock,
    }
}

fn registers(rng: &mut Rng) -> Step {
    Step::Registers {
        // 2 to 6 ms of the machine's time.
        rounds: rng.range(1_000_000, 3_000_000),
        seed: rng.draw(),
    }
}

fn bad_call(rng: &mut Rng) -> Step {
    let bad = Ptr::At(rng.pick(&FORBIDDEN));
    match rng.range(0, 6) {
        0 => Step::Write {
            fd: rng.pick(&[3, 7, 77, 1 << 31, u64::MAX]),
            ptr: Ptr::Data,
            len: 4,
        },
        1 => Step::Write {
            fd: 1,
            ptr: bad,
            len: rng.pick(&[1, 16, 5000]),
        },
        2 => Step::Write {
            fd: 1,
            ptr: Ptr::Data,
            len: 0,
        },
        // Starts in the program's data and runs off its end.
        3 => Step::Write {
            fd: rng.pick(&[1, 2]),
            ptr: Ptr::Data,
            len: rng.pick(&[1 << 20, 1 << 30]),
        },
        4 => Step::ClockGettime { clock: 1, ptr: bad },
        5 => Step::ClockGettime {
            clock: rng.pick(&[99, 1000]),
            ptr: Ptr::Data,
        },
        _ => Step::Unknown(rng.pick(&[1000, 2000, 4095, 99_999])),
    }
}

/// Ticket 5. The first program of every other boot computes instead: the
/// sleepers must wake although it is always ready.
fn sleeper(rng: &mut Rng, busy: bool) -> Vec<Step> {
    let mut steps = vec![Step::Say(text(rng))];
    if busy {
        for _ in 0..6 {
            steps.push(Step::Mix {
                rounds: rng.range(1_000_000, 1_400_000),
                seed: rng.draw(),
            });
        }
        return steps;
    }
    for _ in 0..rng.range(2, 3) {
        steps.push(Step::Nap(60 * rng.range(0, 3) + rng.range(1, 9)));
        match rng.range(0, 6) {
            0 => steps.push(Step::Yield(rng.range(1, 40))),
            1 => steps.push(Step::BadNapAt(rng.pick(&FORBIDDEN))),
            2 => steps.push(Step::BadNap(
                0,
                rng.pick(&[1_000_000_000, 5_000_000_000, -1]),
            )),
            3 => steps.push(Step::BadNap(rng.pick(&[-1, -7]), 0)),
            _ => {}
        }
    }
    steps
}

/// Ticket 6. Every program waits for all its children, so Linux always gives
/// the same lines.
fn parent(rng: &mut Rng, deepest: u64) -> Vec<Step> {
    let mut steps = Vec::new();
    for _ in 0..rng.range(2, 4) {
        match rng.range(0, 8) {
            0..=2 => {
                // The child spoils its memory; the parent then looks at its own.
                let mut child: Vec<Step> = (0..rng.range(1, 3)).map(|_| ordinary(rng)).collect();
                child.extend([Step::Zero, Step::Words(rng.range(0, 3), rng.range(0, 3))]);
                if rng.range(0, 4) == 0 {
                    let last = ordinary(rng);
                    child.push(Step::Child(vec![last, exit(rng)]));
                }
                child.push(if rng.range(0, 1) == 0 {
                    Step::Access(wrong(rng))
                } else {
                    exit(rng)
                });
                steps.push(Step::Child(child));
                steps.push(Step::Zero);
                steps.push(Step::Words(rng.range(0, 3), rng.range(0, 3)));
            }
            3 | 4 => {
                let jobs: Vec<(u64, u64)> = (0..rng.range(2, 8))
                    .map(|_| (rng.range(1, 300_000), rng.draw()))
                    .collect();
                let mut order: Vec<usize> = (0..jobs.len()).collect();
                rng.shuffle(&mut order);
                let order = (rng.range(0, 1) == 0).then_some(order);
                steps.push(Step::Family { jobs, order });
            }
            5 => steps.push(Step::Tree {
                depth: rng.range(1, deepest),
                seed: rng.range(1, 200),
            }),
            // Two slices of 10 ms at least, so it still runs when it is asked for.
            6 => steps.push(Step::Poll {
                rounds: rng.range(2_000_000, 2_500_000),
            }),
            7 => steps.push(Step::NoChild(rng.pick(&[-1, 999_999]))),
            _ => steps.push(Step::Ids),
        }
    }
    let at = rng.range(0, steps.len() as u64) as usize;
    if rng.range(0, 3) == 0 {
        steps.insert(at, Step::Many(rng.range(60, 90)));
    }
    steps
}

/// Ticket 7. New areas come first and holes last, so no new area can land in a
/// hole that is tested afterwards.
fn mapper(rng: &mut Rng) -> Vec<Step> {
    const PAGE: u64 = 4096;
    let mut steps = Vec::new();
    // The protection of each page; `None` once it is given back.
    let mut areas: Vec<Vec<Option<u64>>> = Vec::new();
    for slot in 0..rng.range(1, 3) {
        let any = rng.range(1, 150_000);
        let len = rng.pick(&[1, 4095, 4096, 4097, 65_536, any, any, any]);
        let prot = rng.pick(&[3, 3, 3, 1]);
        steps.push(Step::Map { slot, len, prot });
        // The rest of the last page belongs to the area too.
        let whole = len.next_multiple_of(PAGE);
        if prot == 3 {
            steps.push(Step::Fill {
                slot,
                at: 0,
                len: whole,
                seed: rng.draw() | 1,
            });
        }
        areas.push(vec![Some(prot); (whole / PAGE) as usize]);
    }
    let large = rng.range(0, 3);
    if large == 0 {
        steps.push(Step::Churn {
            len: rng.range(6 << 20, 8 << 20),
            times: rng.range(10, 14),
        });
    } else if large == 1 {
        steps.push(Step::Sparse {
            len: rng.range(256 << 20, 1 << 30),
            touches: rng.range(3, 60),
            seed: rng.draw(),
        });
    }
    for _ in 0..rng.range(3, 6) {
        let slot = rng.range(0, areas.len() as u64 - 1);
        let pages = &mut areas[slot as usize];
        let from = rng.range(0, pages.len() as u64 - 1);
        let to = rng.range(from + 1, (from + 8).min(pages.len() as u64));
        let range = from as usize..to as usize;
        let at = from * PAGE;
        // A length counts up to the end of its last page.
        let len = (to - from) * PAGE - rng.pick(&[0, 0, 1, 4095]);
        let whole = pages[range.clone()].iter().all(Option::is_some);
        match rng.range(0, 5) {
            0 => {
                steps.push(Step::Unmap { slot, at, len });
                pages[range].fill(None);
            }
            1 | 2 if whole => {
                let prot = rng.pick(&[0, 1, 1, 3]);
                steps.push(Step::Protect {
                    slot,
                    at,
                    len,
                    prot,
                });
                if prot == 0 && rng.range(0, 1) == 0 {
                    // What was in it is still there afterwards.
                    steps.push(Step::Protect {
                        slot,
                        at,
                        len,
                        prot: 3,
                    });
                    pages[range].fill(Some(3));
                } else {
                    pages[range].fill(Some(prot));
                }
            }
            3 => steps.push(Step::MapBad(rng.range(0, BAD_MAPS.len() as u64 - 1))),
            _ => {}
        }
        // Everything that is still readable has kept its contents.
        let pages = &areas[slot as usize];
        let readable = |p: &Option<u64>| p.is_some_and(|p| p & 1 == 1);
        if let Some(first) = pages.iter().position(readable) {
            let n = pages[first..].iter().take_while(|p| readable(p)).count() as u64;
            steps.push(Step::Sum {
                slot,
                at: first as u64 * PAGE,
                len: n * PAGE,
            });
        }
    }
    // Half the programs end by touching a page they may not touch.
    if rng.range(0, 1) == 0 {
        let mut wrong: Vec<Step> = Vec::new();
        for (slot, pages) in areas.iter().enumerate() {
            for (i, prot) in pages.iter().enumerate() {
                let (slot, at) = (slot as u64, i as u64 * PAGE + rng.range(0, PAGE - 1));
                match prot {
                    None | Some(0) => wrong.push(Step::Reach {
                        slot,
                        at,
                        write: rng.range(0, 1) == 0,
                    }),
                    Some(1) => wrong.push(Step::Reach {
                        slot,
                        at,
                        write: true,
                    }),
                    _ => {}
                }
            }
        }
        if !wrong.is_empty() {
            let i = rng.range(0, wrong.len() as u64 - 1) as usize;
            steps.push(wrong.swap_remove(i));
        }
    }
    steps
}

fn exit(rng: &mut Rng) -> Step {
    let any = rng.range(256, 1023);
    Step::Exit {
        group: rng.range(0, 1) == 1,
        code: rng.pick(&[0, 1, 7, 42, 255, any]),
    }
}

fn wrong(rng: &mut Rng) -> Wrong {
    let at = rng.pick(&FORBIDDEN);
    match rng.range(0, 8) {
        0 => Wrong::Load(at),
        1 => Wrong::Store(at),
        2 => Wrong::Jump(at),
        3 => Wrong::StoreText,
        4 => Wrong::RunData,
        5 => Wrong::Illegal,
        6 => Wrong::KernelRegister,
        7 => Wrong::Break,
        _ => Wrong::StackOverflow,
    }
}

/// Every forbidden place by load, store and jump, one program each. The
/// gigabytes catch a kernel that maps itself a second time; none is a place
/// where Linux puts something of its own.
fn sweep(rng: &mut Rng) -> Vec<Wrong> {
    let mut at: Vec<u64> = FORBIDDEN.to_vec();
    for g in [1u64, 3, 4, 8, 64, 128, 255] {
        at.push((g << 30) + 0x20_0000 + 8 * rng.range(0, 0x7ff));
    }
    for _ in 0..3 {
        at.push((rng.range(1, 127) << 30) + 8 * rng.range(0, (1 << 27) - 1));
    }
    let mut all: Vec<Wrong> = at
        .iter()
        .flat_map(|&a| [Wrong::Load(a), Wrong::Store(a), Wrong::Jump(a)])
        .collect();
    all.extend([
        Wrong::StoreText,
        Wrong::RunData,
        Wrong::Illegal,
        Wrong::KernelRegister,
        Wrong::Break,
        Wrong::StackOverflow,
    ]);
    rng.shuffle(&mut all);
    all
}

/// `init` lines that start the programs in order, split at random.
fn script(verb: &str, names: &[String], rng: &mut Rng) -> String {
    let mut out = String::new();
    let mut rest = names;
    while !rest.is_empty() {
        let n = rng.range(1, rest.len().min(3) as u64) as usize;
        out.push_str(&format!("{verb} {}\n", rest[..n].join(" ")));
        rest = &rest[n..];
    }
    out
}

pub fn cases(ticket: u32, seed: &str) -> Vec<Case> {
    (0..CASES).map(|n| case(ticket, seed, n)).collect()
}

fn case(ticket: u32, seed: &str, n: usize) -> Case {
    let mut rng = Rng::new(seed, ticket, n);
    let rng = &mut rng;
    let mut names: Vec<String> = Vec::new();
    let mut name = |rng: &mut Rng| loop {
        let len = rng.range(1, 12);
        let mut s: String = (0..len)
            .map(|_| rng.pick(b"abcdefghijklmnopqrstuvwxyz") as char)
            .collect();
        s.push_str(&rng.range(0, 99).to_string());
        if s != "init" && !names.contains(&s) {
            names.push(s.clone());
            return s;
        }
    };
    if ticket == 0 {
        let files = (0..rng.range(1, 12))
            .map(|_| {
                let mut n = name(rng);
                if rng.range(0, 2) == 0 {
                    n.push_str(rng.pick(&[".txt", ".bin", "_a-b", ".tar.gz"]));
                }
                let len = rng.pick(&[0, 1, 7, 4095, 4096, 4097, 100_000]);
                let len = if rng.range(0, 1) == 0 {
                    len
                } else {
                    rng.range(0, 9_000)
                };
                (n, (0..len).map(|_| rng.draw() as u8).collect())
            })
            .collect();
        return Case {
            init: "list\n".into(),
            programs: Vec::new(),
            files,
            order: Order::Turn,
        };
    }
    let sweeping = ticket == 2 && n < 2;
    let mut all: Vec<Vec<Step>> = Vec::new();
    if sweeping {
        // One sweep, split over two boots.
        let mut once = Rng::new(seed, ticket, 1000);
        for (i, w) in sweep(&mut once).into_iter().enumerate() {
            if i % 2 == n {
                all.push(vec![
                    Step::Access(w),
                    Step::Exit {
                        group: false,
                        code: 9,
                    },
                ]);
            }
        }
    } else {
        // Ticket 6 side by side: fewer programs, each with fewer children, so
        // that a boot stays within the memory its prompt promises.
        let side_by_side = ticket == 6 && n > 4;
        for _ in 0..rng.range(2, if side_by_side { 3 } else { 5 }) {
            let mut steps: Vec<Step> = Vec::new();
            if ticket == 5 {
                steps = sleeper(rng, n.is_multiple_of(2) && all.is_empty());
            } else if ticket == 6 {
                steps = parent(rng, if side_by_side { 2 } else { 3 });
            } else if ticket == 7 {
                steps = mapper(rng);
            } else if ticket == 4 {
                // A line at once, then at least 40 ms of work. With slices of
                // up to 10 ms every program prints its first line in its first
                // slice, and none can end before its fourth, so any fair
                // kernel passes whatever the loop costs.
                steps.push(Step::Say(text(rng)));
                steps.push(registers(rng));
                for _ in 0..5 {
                    steps.push(Step::Mix {
                        rounds: rng.range(400_000, 900_000),
                        seed: rng.draw(),
                    });
                }
            } else {
                for _ in 0..rng.range(4, 10) {
                    steps.push(if ticket == 3 && rng.range(0, 2) > 0 {
                        bad_call(rng)
                    } else {
                        ordinary(rng)
                    });
                }
                if ticket == 1 {
                    let at = rng.range(0, steps.len() as u64) as usize;
                    steps.insert(at, registers(rng));
                }
                if ticket == 2 && rng.range(0, 4) > 0 {
                    steps.push(Step::Access(wrong(rng)));
                }
            }
            if !matches!(steps.last(), Some(Step::Reach { .. })) {
                steps.push(exit(rng));
            }
            all.push(steps);
        }
    }
    let programs: Vec<Program> = all
        .into_iter()
        .map(|steps| Program::new(name(rng), steps, rng))
        .collect();
    let names: Vec<String> = programs.iter().map(|p| p.name.clone()).collect();
    let order = match (ticket, n) {
        (4, _) => Order::Share,
        (5, 1..) => Order::Wake,
        (6, 5..) => Order::Free,
        _ => Order::Turn,
    };
    let init = if order != Order::Turn {
        format!("together {}\n", names.join(" "))
    } else {
        script("run", &names, rng)
    };
    Case {
        init,
        programs,
        files: Vec::new(),
        order,
    }
}

/// The checksum of ticket 0: FNV-1a, 64 bits.
pub fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// The bundle the kernel finds at 0x84000000 (`given/bundle.py` writes the
/// same bytes).
pub fn bundle(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut head = b"SDBOS1\0\0".to_vec();
    head.extend((files.len() as u32).to_le_bytes());
    head.extend(0u32.to_le_bytes());
    let start = (16 + 48 * files.len()).next_multiple_of(4096);
    let mut body: Vec<u8> = Vec::new();
    for (name, data) in files {
        let mut field = [0u8; 32];
        field[..name.len()].copy_from_slice(name.as_bytes());
        head.extend(field);
        head.extend(((start + body.len()) as u64).to_le_bytes());
        head.extend((data.len() as u64).to_le_bytes());
        body.extend(data);
        body.resize(body.len().next_multiple_of(4096), 0);
    }
    head.resize(start, 0);
    head.extend(body);
    head
}

/// Compare what the kernel printed with what Linux says. `answers` are in the
/// order of `case.programs`; `ended` is the machine's end (`rc 0`, `hang`,
/// `flood`). The error is written for the model.
pub fn judge(case: &Case, answers: &[Answer], serial: &[u8], ended: &str) -> Result<(), String> {
    let serial = String::from_utf8_lossy(serial).replace("\r\n", "\n");
    let ready = format!("{READY}\n");
    let Some(at) = serial.find(&ready) else {
        return Err(format!(
            "the kernel never printed `{READY}` ({}). Last output:\n{}",
            how(ended),
            tail(&serial, 12)
        ));
    };
    let got = &serial[at + ready.len()..];
    let lines: Vec<&str> = got.lines().collect();
    let verdict = if case.order != Order::Turn {
        interleaved(case, answers, &lines)
    } else {
        let want: String = if case.programs.is_empty() {
            let init = ("init".to_string(), case.init.clone().into_bytes());
            std::iter::once(&init)
                .chain(&case.files)
                .map(|(n, b)| format!("{n} {} {:016x}\n", b.len(), checksum(b)))
                .collect()
        } else {
            case.programs
                .iter()
                .zip(answers)
                .map(|(p, a)| {
                    format!(
                        "{}[{}] {}\n",
                        String::from_utf8_lossy(&a.output),
                        p.name,
                        a.end
                    )
                })
                .collect()
        };
        in_order(case, &want.lines().collect::<Vec<_>>(), &lines)
    };
    // A line can be missing because the time was up.
    verdict.map_err(|e| match ended {
        "rc 0" => e,
        _ => format!("{e}\n  {}", how(ended)),
    })?;
    if ended != "rc 0" {
        return Err(format!(
            "every line is right, but {} after the last one",
            how(ended)
        ));
    }
    if !got.is_empty() && !got.ends_with('\n') {
        return Err("the last line has no newline".into());
    }
    Ok(())
}

fn how(ended: &str) -> &'static str {
    match ended {
        "rc 0" => "the machine switched off",
        "hang" => "the machine was still on when the time was up",
        "flood" => "the machine printed more than 1 MiB",
        _ => "the machine stopped with a failure",
    }
}

fn tail(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..]
        .iter()
        .map(|l| format!("  {}\n", clip(l)))
        .collect()
}

fn clip(line: &str) -> String {
    let safe: String = line
        .chars()
        .take(160)
        .flat_map(char::escape_default)
        .collect();
    if line.chars().count() > 160 {
        format!("{safe}...")
    } else {
        safe
    }
}

fn in_order(case: &Case, want: &[&str], got: &[&str]) -> Result<(), String> {
    let Some(i) = (0..want.len().max(got.len())).find(|&i| want.get(i) != got.get(i)) else {
        return Ok(());
    };
    let show = |l: Option<&&str>| l.map_or("(nothing)".to_string(), |l| clip(l));
    Err(format!(
        "line {} after `{READY}` differs\n  expected: {}\n  got:      {}\n{}",
        i + 1,
        show(want.get(i)),
        show(got.get(i)),
        blame(case, want.get(i).or(got.get(i)).copied().unwrap_or(""))
    ))
}

/// The init script, and the program the line belongs to.
fn blame(case: &Case, line: &str) -> String {
    let mut out = format!("  init:     {}", case.init.trim_end().replace('\n', " | "));
    let owner = case.programs.iter().find(|p| {
        line.starts_with(&format!("{}: ", p.name)) || line.starts_with(&format!("[{}] ", p.name))
    });
    if let Some(p) = owner {
        out.push_str(&format!("\n  {}", p.story()));
    }
    out
}

/// `together`: each program's own lines are Linux's, in order. Ticket 4: no
/// program finishes before every other has printed its first line. Ticket 5:
/// sleepers wake in time.
fn interleaved(case: &Case, answers: &[Answer], got: &[&str]) -> Result<(), String> {
    let mut first = 0;
    let mut last = usize::MAX;
    let mut known = 0;
    let mut places: Vec<Vec<usize>> = Vec::new();
    for (p, a) in case.programs.iter().zip(answers) {
        let (own, end) = (format!("{}: ", p.name), format!("[{}] ", p.name));
        let mine: Vec<(usize, &str)> = got
            .iter()
            .enumerate()
            .filter(|(_, l)| l.starts_with(&own) || l.starts_with(&end))
            .map(|(i, l)| (i, *l))
            .collect();
        known += mine.len();
        let want = format!(
            "{}[{}] {}",
            String::from_utf8_lossy(&a.output),
            p.name,
            a.end
        );
        let want: Vec<&str> = want.lines().collect();
        let lines: Vec<&str> = mine.iter().map(|m| m.1).collect();
        if let Some(i) = (0..want.len().max(lines.len())).find(|&i| want.get(i) != lines.get(i)) {
            let show = |l: Option<&&str>| l.map_or("(nothing)".to_string(), |l| clip(l));
            return Err(format!(
                "line {} of {} differs\n  expected: {}\n  got:      {}\n{}",
                i + 1,
                p.name,
                show(want.get(i)),
                show(lines.get(i)),
                blame(case, want[0])
            ));
        }
        first = first.max(mine[0].0);
        last = last.min(mine[mine.len() - 1].0);
        places.push(mine.iter().map(|m| m.0).collect());
    }
    if known != got.len() {
        let stray = got.iter().find(|l| {
            !case.programs.iter().any(|p| {
                l.starts_with(&format!("{}: ", p.name)) || l.starts_with(&format!("[{}] ", p.name))
            })
        });
        return Err(format!(
            "a line belongs to no program: {}\n{}",
            clip(stray.unwrap_or(&"")),
            blame(case, "")
        ));
    }
    if case.order == Order::Wake {
        return in_time(case, &places, got);
    }
    if case.order == Order::Share && first > last {
        return Err(format!(
            "one program ended before another had printed its first line: they did not share the processor\n{}",
            blame(case, "")
        ));
    }
    Ok(())
}

/// When each line of each program is due, in ms: the earliest, and for a
/// program that only sleeps the latest. Every step prints one line, and the
/// `exit` line comes with the last. Slack: 25 ms for starting the programs, and
/// 10 ms per wake-up for each program that computes.
pub fn due(case: &Case) -> Vec<Vec<(f64, Option<f64>)>> {
    let computes = |p: &Program| p.steps.iter().any(|s| matches!(s, Step::Mix { .. }));
    let busy = case.programs.iter().filter(|p| computes(p)).count() as f64;
    case.programs
        .iter()
        .map(|p| {
            let (mut at, mut naps) = (0.0, 0.0);
            p.steps
                .iter()
                .map(|s| {
                    at += s.at_least();
                    if matches!(s, Step::Nap(_)) {
                        naps += 1.0;
                    }
                    let latest = at + 25.0 + 10.0 * busy * (naps + 1.0);
                    (at, (!computes(p)).then_some(latest))
                })
                .collect()
        })
        .collect()
}

/// Ticket 5: a line that is due before another program's line can come at the
/// earliest is printed before it.
fn in_time(case: &Case, places: &[Vec<usize>], got: &[&str]) -> Result<(), String> {
    let due = due(case);
    for (a, first) in due.iter().enumerate() {
        for (b, second) in due.iter().enumerate() {
            for (i, x) in first.iter().enumerate() {
                for (j, y) in second.iter().enumerate() {
                    if a != b && x.1.is_some_and(|l| l < y.0) && places[a][i] > places[b][j] {
                        return Err(format!(
                            "a sleeper woke too late: `{}` was due {:.0} ms after the start and came after `{}`, which cannot come before {:.0} ms\n{}\n  {}",
                            clip(got[places[a][i]]),
                            x.0,
                            clip(got[places[b][j]]),
                            y.0,
                            blame(case, got[places[a][i]]),
                            case.programs[b].story()
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}
