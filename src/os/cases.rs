//! What each ticket boots, and the comparison with Linux. Pure code: the
//! containers are in `lab.rs`.

use super::programs::{
    Blocks, Flow, Hostile, Message, Needs, Program, Ptr, Rng, Step, Wrong, BAD_FILES, BAD_KILLS,
    BAD_MAPS, BAD_PIPES, BAD_SECTORS, BAD_WRITES, VICTIMS, WRONG_CALLS,
};

/// Boots per ticket in one verification.
const CASES: usize = 8;

/// How many boots a ticket has. A power cut hits one moment of many, so that
/// ticket has more of them.
pub fn boots(ticket: u32) -> usize {
    match ticket {
        16 => 3 * CASES,
        26 => 12,
        _ => CASES,
    }
}

/// How long one boot may take, in seconds of the host; the prompts name it. The
/// machine runs in real time while a disk may answer, and these two tickets start
/// servers over and over: the reference needs up to 7 s.
pub fn seconds(ticket: u32) -> u32 {
    if matches!(ticket, 17 | 18 | 24 | 26) {
        30
    } else {
        10
    }
}

/// How often a slow boot's second run, alone, gets that time (R166 F1). In ticket 19 time
/// is what is measured: its prompt says that a machine with fewer than four processors at
/// work does not end within its 10 seconds, and with three it ends after 20.
pub fn second_run(ticket: u32) -> u32 {
    if ticket == 19 {
        1
    } else {
        2
    }
}

/// The line the kernel prints when it is up; grading starts after it.
pub const READY: &str = "sdb-os: ready";

/// The tickets that exist so far.
pub const TITLES: [&str; 27] = [
    "Boot and list the bundle",
    "Run programs one after the other",
    "A wrong access stops only its program",
    "Bad calls and bad pointers get an error",
    "Several programs share the processor",
    "Programs that sleep",
    "Start a copy and wait for it",
    "Memory on request",
    "Messages",
    "Shared memory",
    "A partner that dies",
    "A console program",
    "A file server",
    "Pipes",
    "A disk driver",
    "Files that stay",
    "The power goes",
    "A server that is killed comes back",
    "Hostile programs",
    "Four processors",
    "A 3D game",
    "Threads",
    "Copies that share memory",
    "Signals",
    "More memory than the machine has",
    "An unchanged SQLite",
    "Everything at once",
];

#[derive(Debug, Clone)]
pub struct Case {
    pub init: String,
    pub programs: Vec<Program>,
    /// Plain files, in bundle order after `init`.
    pub files: Vec<(String, Vec<u8>)>,
    pub order: Order,
    /// Ticket 12: the file server this boot starts, and what its folder holds.
    pub server: Option<Server>,
    /// Ticket 14: the machine's disk.
    pub disk: Option<Disk>,
    /// Ticket 19: how many processors the machine has.
    pub cores: u32,
    /// Ticket 20: the machine has a screen and keys.
    pub screen: Option<Screen>,
    /// Ticket 26: `Cut::after` counts only the lines that say this; "": all lines.
    pub counted: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// The harness's own `screen` program drives it, not the model's.
    pub ours: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    pub sectors: u64,
    /// What `fill` makes of this number is on it at first; 0: zeros.
    pub base: u64,
    /// The harness's own `disk` program drives it, not the model's.
    pub ours: bool,
    /// It is the disk of the boot before, as that one left it (ticket 15).
    pub kept: bool,
    /// Afterwards it must hold what Linux's file does (ticket 14).
    pub compared: bool,
    pub cut: Option<Cut>,
}

/// Ticket 16: when the power goes, chosen among the writes that the machine made
/// (`lab/drive.py`, `power_cut`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cut {
    /// While no program has printed a line yet, if the servers write then.
    pub early: bool,
    /// Else during the first call after so many lines that writes something.
    pub after: u64,
    /// Which of these writes, in percent; from 100 on, of the smallest ones that have two
    /// sectors or more, at a place that this chooses first.
    pub place: u64,
    /// How much of it is made, rounded down to sectors.
    pub eighths: u64,
}

impl Case {
    /// Ticket 24: a program of the model's moves pages to the disk.
    pub fn swap(&self) -> bool {
        self.init.starts_with("server disk swap\n")
    }

    /// The programs of the model's that this boot needs.
    pub fn own_servers(&self) -> Vec<&'static str> {
        let mut all = Vec::new();
        if self.disk.as_ref().is_some_and(|d| !d.ours) {
            all.push("disk");
        }
        if self.server == Some(Server::Own) {
            all.push("files");
        }
        if self.screen.as_ref().is_some_and(|s| !s.ours) {
            all.push("screen");
        }
        if self.swap() {
            all.push("swap");
        }
        all
    }
}

/// Who answers for files in a boot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Server {
    /// The model's `servers/files.rs`; the folder is empty at first.
    Own,
    /// The harness's own program, which holds these files (name, size, and what
    /// `fill` in `lab/prelude.rs` makes of the last number).
    Ours(Vec<(String, u64, u64)>),
}

/// The bytes that the test programs' `fill` writes.
pub fn filled(len: u64, base: u64) -> Vec<u8> {
    (0..len)
        .map(|i| (i.wrapping_mul(base) >> 5) as u8)
        .collect()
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
            0 => steps.push(Step::Yield(rng.range(1, 4))),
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
    let mut steps = Vec::new();
    let mut areas: Vec<Pages> = Vec::new();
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
        steps.extend(look(slot, &areas[slot as usize]));
    }
    // Half the programs end by touching a page they may not touch.
    if rng.range(0, 1) == 0 {
        steps.extend(forbidden_page(rng, &areas));
    }
    steps
}

/// The protection of each page of an area; `None` once it is given back.
type Pages = Vec<Option<u64>>;
const PAGE: u64 = 4096;

/// Read the first readable run of pages.
fn look(slot: u64, pages: &Pages) -> Option<Step> {
    let readable = |p: &Option<u64>| p.is_some_and(|p| p & 1 == 1);
    let first = pages.iter().position(readable)?;
    let n = pages[first..].iter().take_while(|p| readable(p)).count() as u64;
    Some(Step::Sum {
        slot,
        at: first as u64 * PAGE,
        len: n * PAGE,
    })
}

/// Touch a page in a way that ends the program.
fn forbidden_page(rng: &mut Rng, areas: &[Pages]) -> Option<Step> {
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
    if wrong.is_empty() {
        return None;
    }
    let i = rng.range(0, wrong.len() as u64 - 1) as usize;
    Some(wrong.swap_remove(i))
}

/// Ticket 9. Slots 0 and 1 are shared, the last one is private; parent and
/// child write in turn, because the parent waits for each child.
fn sharer(rng: &mut Rng) -> Vec<Step> {
    let mut steps = Vec::new();
    if rng.range(0, 2) == 0 {
        steps.push(Step::Relay {
            rounds: rng.range(10, 400),
            seed: rng.draw(),
        });
    }
    if rng.range(0, 3) == 0 {
        // More than the machine has, if it is not given back.
        steps.push(Step::ChurnShared {
            len: rng.range(900 << 10, 1 << 20),
            times: rng.range(80, 100),
        });
    }
    let mut areas: Vec<Pages> = Vec::new();
    let shared = rng.range(1, 2);
    for slot in 0..=shared {
        let any = rng.range(1, 60_000);
        let len = rng.pick(&[1, 4096, 4097, any, any, any]);
        let prot = 3;
        steps.push(if slot < shared {
            Step::Share { slot, len }
        } else {
            Step::Map { slot, len, prot }
        });
        areas.push(vec![Some(prot); len.div_ceil(PAGE) as usize]);
    }
    for _ in 0..rng.range(2, 3) {
        // Often nobody has touched the page before the child does.
        if rng.range(0, 1) == 0 {
            steps.extend(change(rng, &mut areas, false));
        }
        let mut mine = areas.clone();
        let mut child = Vec::new();
        for _ in 0..rng.range(1, 3) {
            child.extend(change(rng, &mut mine, true));
        }
        if rng.range(0, 3) == 0 {
            let mut inner = change(rng, &mut mine.clone(), true);
            inner.push(exit(rng));
            child.push(Step::Child(inner));
            child.extend(look(0, &mine[0]));
        }
        let last = (rng.range(0, 2) == 0).then(|| forbidden_page(rng, &mine));
        child.push(last.flatten().unwrap_or_else(|| exit(rng)));
        steps.push(Step::Child(child));
        for (slot, pages) in areas.iter().enumerate() {
            steps.extend(look(slot as u64, pages));
        }
    }
    steps
}

/// One change to one area of a program, and a look at the result.
fn change(rng: &mut Rng, areas: &mut [Pages], child: bool) -> Vec<Step> {
    let slot = rng.range(0, areas.len() as u64 - 1);
    let pages = &mut areas[slot as usize];
    let from = rng.range(0, pages.len() as u64 - 1);
    let to = rng.range(from + 1, (from + 6).min(pages.len() as u64));
    let (at, len) = (from * PAGE, (to - from) * PAGE);
    let range = from as usize..to as usize;
    let mut steps: Vec<Step> = Vec::new();
    // What the others wrote is there before this program writes.
    if child {
        steps.extend(look(slot, pages));
    }
    let all = |want: fn(u64) -> bool| pages[range.clone()].iter().all(|p| p.is_some_and(want));
    match rng.range(0, 7) {
        0 => {
            steps.push(Step::Unmap { slot, at, len });
            pages[range].fill(None);
        }
        1 | 2 if all(|_| true) => {
            let prot = rng.pick(&[0, 1, 1, 3]);
            steps.push(Step::Protect {
                slot,
                at,
                len,
                prot,
            });
            pages[range].fill(Some(prot));
        }
        _ if all(|p| p == 3) => steps.push(Step::Fill {
            slot,
            at,
            len,
            seed: rng.draw() | 1,
        }),
        _ => {}
    }
    steps.extend(look(slot, &areas[slot as usize]));
    steps
}

/// Tickets 8 and 10: programs that talk to their children.
fn talker(rng: &mut Rng, dying: bool) -> Vec<Step> {
    (0..rng.range(2, 4))
        .map(|_| {
            let (v, how) = (rng.draw(), rng.range(0, 3));
            // Contents, and buffers that begin anywhere in a page.
            let (x, y) = (rng.range(0, 3900), rng.range(8192, 12_200));
            Step::Message(if dying {
                match rng.range(0, 6) {
                    0 | 1 => {
                        let count = rng.range(1, 6);
                        Message::Crash {
                            count,
                            at: rng.range(0, count - 1),
                            how,
                            v,
                        }
                    }
                    2 | 3 => Message::Gone {
                        kind: rng.range(0, 5),
                        how,
                    },
                    4 | 5 => Message::Abandoned {
                        k: rng.range(2, 4),
                        take: rng.range(0, 1) == 0,
                        how,
                    },
                    _ => Message::Later { v, how },
                }
            } else {
                match rng.range(0, 7) {
                    0 | 1 => Message::Requests {
                        chain: rng.range(0, 1) == 0,
                        count: rng.range(1, 12),
                        v,
                        x,
                        y,
                    },
                    2 | 3 => Message::Clients {
                        k: rng.range(2, 4),
                        each: rng.range(1, 4),
                        v,
                    },
                    4 | 5 => {
                        let naps = turns(rng);
                        let mut order: Vec<usize> = (0..naps.len()).collect();
                        rng.shuffle(&mut order);
                        if rng.range(0, 1) == 0 {
                            order.clear();
                        }
                        Message::Queue {
                            late: rng.pick(&[0, 600 + 200 * naps.len() as u64]),
                            naps,
                            order,
                            v,
                        }
                    }
                    6 => {
                        let len = rng.range(2, 4096);
                        Message::Cut {
                            len,
                            room: rng.range(0, len - 1),
                            v,
                        }
                    }
                    _ => {
                        let mut kinds: Vec<u64> = (0..WRONG_CALLS.len() as u64).collect();
                        rng.shuffle(&mut kinds);
                        kinds.truncate(rng.range(3, 6) as usize);
                        Message::Wrongs { kinds, v }
                    }
                }
            })
        })
        .collect()
}

/// Ticket 11: every step starts a console program of its own.
fn writer(rng: &mut Rng) -> Vec<Step> {
    (0..rng.range(2, 4))
        .map(|_| {
            let (v, how) = (rng.draw(), rng.range(0, 3));
            Step::Message(match rng.range(0, 6) {
                0..=2 => {
                    let list: Vec<(u64, u64, u64)> = (0..rng.range(1, 8))
                        .map(|_| {
                            // One message, exactly one, one byte more, several.
                            let any = rng.range(1, 12_000);
                            let len = rng.pick(&[1, 100, 4064, 4065, 8128, any, any, any]);
                            (rng.range(1, 2), rng.range(0, 4_300), len)
                        })
                        .collect();
                    let all: u64 = list.iter().map(|w| w.2).sum();
                    // Full in the middle of a piece, or exactly between two
                    // pieces of one write: the second gives the error.
                    let long = list.iter().position(|w| w.2 > 4064);
                    let room = match (rng.range(0, 3), long) {
                        (0, _) => Some(rng.range(0, all)),
                        (1, Some(i)) => {
                            let before: u64 = list[..i].iter().map(|w| w.2).sum();
                            Some(before + 4064)
                        }
                        _ => None,
                    };
                    Message::Writes { list, room, v }
                }
                3 | 4 => Message::Writers {
                    k: rng.range(2, 4),
                    each: rng.range(1, 4),
                    v,
                },
                5 => {
                    let mut kinds: Vec<u64> = (0..BAD_WRITES.len() as u64).collect();
                    rng.shuffle(&mut kinds);
                    kinds.truncate(rng.range(3, 6) as usize);
                    Message::BadWrites { kinds, v }
                }
                _ => Message::Fall {
                    k: rng.range(2, 4),
                    how,
                    v,
                },
            })
        })
        .collect()
}

/// When each of 2 to 4 children acts, in ms after a moment before the first of
/// them started; the order is certain on every kernel that keeps the prompts'
/// promises. 600 ms to start them all; 200 ms between two, because a program may
/// run 10 ms late for each other one that is ready (ticket 5), at most a dozen.
/// The machine skips the time in which everybody sleeps.
fn turns(rng: &mut Rng) -> Vec<u64> {
    let mut at: Vec<u64> = (0..rng.range(2, 4)).map(|i| 600 + 200 * i).collect();
    rng.shuffle(&mut at);
    at
}

/// The names that the programs of one boot use, and how many more bytes each
/// file may get: what a prompt promises holds for every order of the calls.
struct Folder {
    names: Vec<(String, u64)>,
    /// A name for the steps that make and remove files of their own.
    spare: String,
    small: u64,
}
/// All files of a boot that stay, together.
const FOLDER_MAX: u64 = 1_000_000;

impl Folder {
    fn new(rng: &mut Rng, mark: &str, share: u64) -> Self {
        let mut names: Vec<(String, u64)> = Vec::new();
        while names.len() < 5 {
            let mut name = format!("{mark}{}", rng.pick(b"abcxyzABCXYZ0189") as char);
            for _ in 0..rng.range(0, 19) {
                name.push(rng.pick(b"abcdefXYZ0189._-") as char);
            }
            if !names.iter().any(|n| n.0 == name) {
                names.push((name, FOLDER_MAX / share / 5));
            }
        }
        Self {
            names,
            spare: format!("{mark}Q{}", rng.range(0, 999)),
            small: if share == 1 { 40 } else { 15 },
        }
    }

    /// Whether file `name` may get `by` more bytes.
    fn grow(&mut self, name: &str, by: u64) -> bool {
        let left = &mut self.names.iter_mut().find(|n| n.0 == name).unwrap().1;
        let ok = *left >= by;
        *left -= if ok { by } else { 0 };
        ok
    }
}

/// Ticket 14: a program that uses the sectors `at..at + n` of a disk with `all`.
fn blocks(rng: &mut Rng, at: u64, n: u64, all: u64) -> Vec<Step> {
    (0..rng.range(2, 4))
        .map(|_| {
            Step::Blocks(match rng.range(0, 7) {
                0..=2 => Blocks::Requests(
                    (0..rng.range(2, 9))
                        .map(|_| {
                            let count = rng.range(1, 7);
                            let sector = at + rng.range(0, n - count);
                            (rng.range(0, 1) == 0, sector, count, rng.draw() | 1)
                        })
                        .collect(),
                ),
                3 | 4 => {
                    let count = rng.range(1, (n / 2).min(60));
                    Blocks::Copy {
                        from: at + rng.range(0, n / 2 - count),
                        to: at + n / 2 + rng.range(0, n / 2 - count),
                        n: count,
                        piece: rng.range(1, 7),
                    }
                }
                5 | 6 => {
                    let k = rng.range(2, 4).min(n / 16);
                    Blocks::Crowd {
                        k,
                        each: rng.range(2, 8),
                        at: at + rng.range(0, n - k * 16),
                        v: rng.draw() | 1,
                    }
                }
                _ => {
                    let mut kinds: Vec<u64> = (0..BAD_SECTORS.len() as u64).collect();
                    rng.shuffle(&mut kinds);
                    kinds.truncate(rng.range(3, 6) as usize);
                    Blocks::Bad {
                        kinds,
                        last: all - 1,
                    }
                }
            })
        })
        .collect()
}

/// Ticket 16: calls that change one file each, and Linux's word on all files
/// after each call. Also the lines before each call that changes a file, and
/// whether it writes over many old bytes.
fn careful(rng: &mut Rng, names: &[String]) -> (Vec<Step>, Vec<(u64, bool)>) {
    let all = names.to_vec();
    let mut steps = vec![Step::Look(all.clone()), Step::Clear(all.clone())];
    steps.push(Step::State(all.clone()));
    let mut lines = 2;
    let mut risks = Vec::new();
    let mut sizes: Vec<Option<u64>> = vec![None; names.len()];
    for _ in 0..rng.range(10, 16) {
        let i = rng.range(0, names.len() as u64 - 1) as usize;
        let (slot, name) = (i as u64, names[i].clone());
        let open = |flags| Step::Open {
            slot,
            name: name.clone(),
            flags,
        };
        let put = |rng: &mut Rng, len| Step::Put {
            slot,
            at: rng.range(0, 3000),
            len,
            seed: rng.draw() | 1,
        };
        let len = rng.pick(&[1, 4000, 4064]).max(rng.range(1, 4064));
        let mut over = false;
        // (a step, whether the files change)
        let todo: Vec<(Step, bool)> = match (sizes[i], rng.range(0, 9)) {
            (None, _) => {
                sizes[i] = Some(len);
                vec![(open(0x42), true), (put(rng, len), true)]
            }
            (Some(_), 0 | 1) => {
                sizes[i] = None;
                vec![(Step::Shut(slot), false), (Step::Remove(name), true)]
            }
            (Some(_), 2) => {
                sizes[i] = Some(0);
                vec![(Step::Shut(slot), false), (open(0x202), true)]
            }
            (Some(size), kind) => {
                // Over old bytes, or behind the end.
                let by = match kind {
                    3 | 4 if size < 12_000 => size + rng.pick(&[0, 0, 5000]),
                    _ => rng.range(0, size.saturating_sub(len)),
                };
                over = by + 1000 < size && len > 1000;
                sizes[i] = Some(size.max(by + len));
                let seek = Step::Seek {
                    slot,
                    by: by as i64,
                    whence: 0,
                };
                vec![(seek, false), (put(rng, len), true)]
            }
        };
        for (step, changes) in todo {
            if changes {
                risks.push((lines, over));
            }
            lines += 1;
            steps.push(step);
            steps.push(Step::State(all.clone()));
        }
    }
    (steps, risks)
}

/// Which name each of a program's files has.
type Slots = [Option<String>; 6];

/// Ticket 12. `held`: files that the harness's own server has from the start.
fn filer(rng: &mut Rng, folder: &mut Folder, held: &[(String, u64, u64)]) -> Vec<Step> {
    let mut slots: Slots = Default::default();
    let mut steps = Vec::new();
    for (i, h) in held.iter().take(2).enumerate() {
        let (slot, name) = (i as u64, h.0.clone());
        slots[i] = Some(name.clone());
        steps.push(Step::Open {
            slot,
            name,
            flags: 0,
        });
        steps.push(Step::Get {
            slot,
            at: rng.range(0, 4_000),
            len: rng.range(1, 30_000),
        });
    }
    let first = steps.len() as u64;
    let mut left = rng.range(8, 24);
    while left > 0 {
        if left > 4 && rng.range(0, 7) == 0 {
            // The child has the same open files and moves their positions.
            let mut theirs = slots.clone();
            let mut child = Vec::new();
            for _ in 0..rng.range(1, 4) {
                child.push(file_call(rng, folder, &mut theirs, &slots));
                left -= 1;
            }
            child.push(if rng.range(0, 3) == 0 {
                Step::Access(Wrong::Break)
            } else {
                exit(rng)
            });
            steps.push(Step::Child(child));
        } else {
            steps.push(file_call(rng, folder, &mut slots, &Slots::default()));
            left -= 1;
        }
    }
    let (name, seed) = (folder.spare.clone(), rng.draw());
    let own = match rng.range(0, 3) {
        0 => Step::Appenders {
            name,
            k: rng.range(2, 4),
            each: rng.range(2, 6),
            len: rng.range(8, 4_000),
            seed,
        },
        1 => Step::Holes {
            name,
            times: rng.range(60, 100),
            seed,
        },
        _ => Step::Few {
            name,
            count: rng.range(2, folder.small),
            seed,
        },
    };
    steps.insert(rng.range(first, steps.len() as u64) as usize, own);
    steps
}

/// Ticket 17: which servers a program ends, and when.
fn strikes(rng: &mut Rng, n: u64) -> Vec<(u64, u64)> {
    (0..n)
        .map(|_| {
            let wait = rng.range(0, 6_000);
            (rng.range(2, 3), rng.pick(&[0, wait, wait, wait / 8]))
        })
        .collect()
}

/// Ticket 17: a program of ticket 12 that ends servers between its calls, then
/// children that work while it does so, and children that it kills.
/// `long`: very often. `turn` goes through the kinds of victims.
fn striker(rng: &mut Rng, folders: &mut [Folder], long: bool, turn: usize) -> Vec<Step> {
    let names = |f: &Folder| f.names.iter().map(|n| n.0.clone()).collect::<Vec<_>>();
    let mut steps = vec![Step::Look(folders.iter().flat_map(names).collect())];
    let mine = rng.range(0, 1) as usize;
    let mut calls = filer(rng, &mut folders[mine], &[]);
    // At most 41 in a boot: the prompt says up to 45.
    for _ in 0..3 {
        let at = rng.range(1, calls.len() as u64) as usize;
        calls.insert(at, Step::Strikes(strikes(rng, 1)));
    }
    steps.extend(calls);
    let mut last = vec![Step::Storm {
        names: names(&folders[2])[..rng.range(2, 4) as usize].to_vec(),
        each: if long { 45 } else { rng.range(8, 25) },
        list: {
            let n = if long { 20 } else { rng.range(3, 6) };
            strikes(rng, n)
        },
        seed: rng.draw() | 1,
    }];
    for i in 0..3 {
        last.push(Step::Slay {
            kind: ((turn * 3 + i) % VICTIMS.len()) as u64,
            // Every program has run by then, however the kernel shares.
            us: rng.range(60_000, 90_000),
            name: names(&folders[2])[0].clone(),
        });
    }
    if turn.is_multiple_of(3) {
        last.push(Step::Cull {
            times: rng.range(60, 80),
            name: names(&folders[2])[0].clone(),
        });
    }
    let mut kinds: Vec<u64> = (0..BAD_KILLS.len() as u64).collect();
    rng.shuffle(&mut kinds);
    last.push(Step::BadKills(kinds));
    rng.shuffle(&mut last);
    steps.extend(last);
    if rng.range(0, 2) == 0 {
        steps.push(Step::Fall);
    }
    steps
}

/// Ticket 19: one of five programs that run at the same time on four processors.
/// Time is the host's there, so nothing depends on who comes first. Together they
/// are never more than 30 programs.
fn parallel(rng: &mut Rng, folder: &mut Folder, kind: usize) -> Vec<Step> {
    let mut steps = match kind {
        0 => {
            let mut steps = filer(rng, folder, &[]);
            steps.push(Step::Storm {
                names: ["1", "2", "3"]
                    .map(|n| format!("{}{n}", folder.spare))
                    .into(),
                each: rng.range(10, 40),
                list: Vec::new(),
                seed: rng.draw() | 1,
            });
            steps
        }
        1 => {
            let mut steps = talker(rng, false);
            steps.extend(talker(rng, true));
            steps.extend(talker(rng, false));
            steps.retain(|s| {
                !matches!(
                    s,
                    Step::Message(Message::Queue { .. } | Message::Abandoned { take: true, .. })
                )
            });
            steps.push(Step::Message(Message::Clients {
                k: 4,
                each: rng.range(20, 60),
                v: rng.draw(),
            }));
            steps
        }
        2 => {
            let mut steps = parent(rng, 2);
            steps.extend(parent(rng, 2));
            steps.retain(|s| !matches!(s, Step::Poll { .. } | Step::Family { .. } | Step::Many(_)));
            steps
        }
        3 => {
            let mut steps = sharer(rng);
            for s in &mut steps {
                if let Step::ChurnShared { times, .. } = s {
                    *times /= 4;
                }
            }
            steps.push(Step::Counter {
                k: 4,
                each: rng.range(1_000, 4_000),
                seed: rng.draw(),
            });
            steps
        }
        _ => {
            let jobs = (0..4).map(|_| (rng.range(1, 300_000), rng.draw()));
            let jobs = jobs.collect();
            vec![
                registers(rng),
                Step::Churn {
                    len: 1 << 20,
                    times: rng.range(20, 60),
                },
                Step::Family { jobs, order: None },
                registers(rng),
            ]
        }
    };
    // All starts of a boot together stay under 200, or a kernel that takes 15 ms
    // for each could be too slow.
    let at = rng.range(0, steps.len() as u64) as usize;
    steps.insert(at, Step::Many(rng.range(15, 25)));
    steps
}

/// Ticket 19: a program that has the machine for itself, and needs all of it.
fn alone(rng: &mut Rng) -> Vec<Step> {
    let meet = |rng: &mut Rng| Step::Meet {
        k: 4,
        rounds: rng.range(12_000, 14_000),
        seed: rng.draw(),
    };
    let counter = Step::Counter {
        k: 4,
        each: rng.range(2_000, 6_000),
        seed: rng.draw(),
    };
    vec![meet(rng), counter, Step::Many(25), meet(rng)]
}

/// Ticket 18: one thing a hostile program does. `turn` goes through the kinds.
fn attack(rng: &mut Rng, folder: &Folder, turn: usize) -> Step {
    let name = format!("{}w", folder.spare);
    let seed = rng.draw() | 1;
    Step::Hostile(match turn % 10 {
        0 => Hostile::Hogs {
            k: rng.range(1, 3),
            rounds: rng.range(1, 2),
            len: rng.range(130, 256) << 20,
        },
        1 => Hostile::Deaf {
            k: rng.range(1, 3),
            name,
            seed,
        },
        2 => Hostile::Bomb,
        3 => Hostile::Fuzz {
            count: rng.range(1_000, 3_000),
            seed,
        },
        4 => Hostile::Flood {
            k: rng.range(1, 4),
            count: rng.range(200, 800),
            name,
            seed,
        },
        5 => Hostile::Stack(rng.pick(&[
            0,
            7,
            8,
            0x8020_0000,
            0x8400_0000,
            1 << 38,
            (1 << 63) + 5,
            0u64.wrapping_sub(8),
        ])),
        6 => Hostile::Tree {
            width: rng.range(2, 3),
            depth: rng.range(3, 4),
        },
        7 => Hostile::Hoard {
            k: rng.range(3, 6),
            name,
        },
        8 => Hostile::Sparse(1 << 30),
        _ => Hostile::Fat(rng.range(8, 12) << 20),
    })
}

/// Ticket 18: a program of ticket 12 that is hostile between its calls. In the
/// end it looks whether there is as much memory as before.
fn besieged(
    rng: &mut Rng,
    folder: &mut Folder,
    held: &[(String, u64, u64)],
    turn: usize,
) -> Vec<Step> {
    let mut steps = filer(rng, folder, held);
    for i in 0..4 {
        let at = rng.range(1, steps.len() as u64) as usize;
        steps.insert(at, attack(rng, folder, turn * 4 + i));
    }
    steps.push(Step::Remove(format!("{}w", folder.spare)));
    steps.push(Step::Churn {
        len: 32 << 20,
        times: 2,
    });
    if rng.range(0, 2) == 0 {
        steps.push(Step::Hostile(Hostile::Hog(rng.range(130, 256) << 20)));
    }
    steps
}

/// Ticket 18: takes memory and places while others work. It starts when they
/// have touched what they use.
fn siege(rng: &mut Rng, folder: &Folder, n: usize) -> Vec<Step> {
    let mut steps = vec![Step::Nap(100)];
    // Not the hoard: the others open files.
    let mut kinds = vec![0, 2, 6, [3, 4, 5][n % 3], 0];
    rng.shuffle(&mut kinds);
    steps.extend(kinds.into_iter().map(|k| attack(rng, folder, k)));
    steps
}

/// Ticket 18: works on files of its own while another program takes everything.
/// It starts no children and touches no new memory.
fn witness(rng: &mut Rng, folder: &mut Folder) -> Vec<Step> {
    let mut slots: Slots = Default::default();
    let mut steps = vec![Step::Zero, Step::Touch];
    for _ in 0..rng.range(30, 45) {
        steps.push(file_call(rng, folder, &mut slots, &Slots::default()));
        if rng.range(0, 1) == 0 {
            steps.push(match rng.range(0, 2) {
                0 => Step::Nap(rng.range(1, 25)),
                1 => registers(rng),
                _ => Step::Mix {
                    rounds: rng.range(50_000, 400_000),
                    seed: rng.draw(),
                },
            });
        }
    }
    steps
}

/// One call on a file; `parents`: what the parent has open.
fn file_call(rng: &mut Rng, folder: &mut Folder, slots: &mut Slots, parents: &Slots) -> Step {
    let used: Vec<u64> = (0..6).filter(|i| slots[*i as usize].is_some()).collect();
    if !used.is_empty() {
        let slot = rng.pick(&used);
        let name = slots[slot as usize].clone().unwrap();
        match rng.range(0, 15) {
            4..=6 => {
                let any = rng.range(1, 30_000);
                let len = rng.pick(&[1, 100, 4064, 4065, any, any]);
                return Step::Put {
                    slot,
                    at: rng.range(0, 4_100),
                    len: if folder.grow(&name, len) { len } else { 0 },
                    seed: rng.draw() | 1,
                };
            }
            7..=9 => {
                let any = rng.range(1, 30_000);
                return Step::Get {
                    slot,
                    at: rng.range(0, 4_100),
                    len: rng.pick(&[0, 1, 100, 4064, 4065, any, any, any]),
                };
            }
            10..=12 => {
                let whence = rng.range(0, 2);
                let by = match whence {
                    0 => rng.range(0, 40_000) as i64,
                    1 => rng.range(0, 24_000) as i64 - 12_000,
                    _ => rng.range(0, 18_000) as i64 - 14_000,
                };
                let ok = by <= 0 || folder.grow(&name, by as u64);
                return Step::Seek {
                    slot,
                    by: if ok { by } else { 0 },
                    whence,
                };
            }
            13 => {
                slots[slot as usize] = None;
                return Step::Shut(slot);
            }
            14 => {
                let open = |n: &String| slots.iter().chain(parents).flatten().any(|o| o == n);
                let names = folder.names.iter().map(|n| &n.0);
                let shut: Vec<&String> = names.filter(|n| !open(n)).collect();
                if !shut.is_empty() {
                    return Step::Remove(rng.pick(&shut).clone());
                }
            }
            15 => {
                return Step::BadFile {
                    kind: rng.range(0, BAD_FILES.len() as u64 - 1),
                    slot,
                }
            }
            _ => {}
        }
    }
    let free: Vec<u64> = (0..6).filter(|i| slots[*i as usize].is_none()).collect();
    if free.is_empty() {
        slots[0] = None;
        return Step::Shut(0);
    }
    let slot = rng.pick(&free);
    let names: Vec<&(String, u64)> = folder.names.iter().collect();
    let name = rng.pick(&names).0.clone();
    slots[slot as usize] = Some(name.clone());
    let flags = [
        0, 0, 1, 2, 0x40, 0x41, 0x42, 0x42, 0x42, 0x42, 0x241, 0x242, 0xc2, 0x441, 0x442, 0x402,
    ];
    Step::Open {
        slot,
        name,
        flags: rng.pick(&flags),
    }
}

/// What a sequence of single pipe calls has done so far: enough to know that
/// the next call neither waits for ever nor depends on how Linux packs bytes.
#[derive(Clone, Default)]
struct Pipes {
    /// The bytes of each pipe: for every write what is left, and its pages.
    bytes: Vec<Vec<(u64, u64)>>,
    /// Which pipe each number is an end of, and whether it is the writing one.
    ends: [Option<(usize, bool)>; 8],
    /// The same for the program that waits for this one to end.
    outer: [Option<(usize, bool)>; 8],
}

impl Pipes {
    fn open(&self, pipe: usize, write: bool) -> bool {
        let mut all = self.ends.iter().chain(&self.outer).flatten();
        all.any(|e| *e == (pipe, write))
    }
    /// Free pages of 4096 bytes, counted so that Linux has at least these.
    fn room(&self, pipe: usize) -> u64 {
        16 - self.bytes[pipe].iter().map(|w| w.1).sum::<u64>()
    }
    fn holding(&self, want: impl Fn(usize, bool) -> bool) -> Vec<u64> {
        let ends = self.ends.iter().enumerate();
        ends.filter(|(_, e)| e.is_some_and(|e| want(e.0, e.1)))
            .map(|(i, _)| i as u64)
            .collect()
    }

    /// One call, or none if the one drawn does not fit.
    fn call(&mut self, rng: &mut Rng) -> Option<Step> {
        let all = self.holding(|_, _| true);
        match rng.range(0, 13) {
            0 | 1 => {
                let slot = (0..3)
                    .find(|s| self.ends[2 * s].is_none() && self.ends[2 * s + 1].is_none())?;
                let pipe = self.bytes.len();
                self.bytes.push(Vec::new());
                self.ends[2 * slot] = Some((pipe, false));
                self.ends[2 * slot + 1] = Some((pipe, true));
                Some(Step::Pipe(2 * slot as u64))
            }
            2..=5 => {
                let ok = self.holding(|p, w| w && self.open(p, false) && self.room(p) > 0);
                let slot = *all
                    .iter()
                    .find(|_| !ok.is_empty())
                    .map(|_| &ok)?
                    .get(rng.range(0, ok.len() as u64 - 1) as usize)?;
                let pipe = self.ends[slot as usize]?.0;
                let most = self.room(pipe) * 4096;
                let any = rng.range(1, most);
                let len = rng
                    .pick(&[1, 100, 4095, 4096, 4097, any, any, most])
                    .min(most);
                self.bytes[pipe].push((len, len.div_ceil(4096)));
                Some(Step::Put {
                    slot,
                    at: rng.range(0, 4_100),
                    len,
                    seed: rng.draw() | 1,
                })
            }
            6..=9 => {
                let ok =
                    self.holding(|p, w| !w && (!self.bytes[p].is_empty() || !self.open(p, true)));
                if ok.is_empty() {
                    return None;
                }
                let slot = rng.pick(&ok);
                let pipe = self.ends[slot as usize]?.0;
                let there: u64 = self.bytes[pipe].iter().map(|w| w.0).sum();
                let any = rng.range(0, 66_000);
                let len = rng
                    .pick(&[1, 100, 4096, there, there.saturating_sub(1), any, any])
                    .min(66_000);
                let mut left = len;
                self.bytes[pipe].retain_mut(|w| {
                    let n = left.min(w.0);
                    left -= n;
                    w.0 -= n;
                    w.0 > 0
                });
                Some(Step::Get {
                    slot,
                    at: rng.range(0, 4_100),
                    len,
                })
            }
            10 => {
                if all.is_empty() {
                    return None;
                }
                let slot = rng.pick(&all);
                self.ends[slot as usize] = None;
                Some(Step::Shut(slot))
            }
            11 => {
                if all.is_empty() {
                    return None;
                }
                let from = rng.pick(&all);
                // A number of its own, or one that is open and gets closed.
                let over: Vec<u64> = all.iter().copied().filter(|s| *s != from).collect();
                let free = (6..8).find(|s| self.ends[*s as usize].is_none());
                let (slot, number) = match (free, rng.range(0, 1) == 0 || over.is_empty()) {
                    (Some(s), true) => (s, Some(rng.range(10, 24) + 15 * (s - 6))),
                    _ if !over.is_empty() => (rng.pick(&over), None),
                    _ => return None,
                };
                self.ends[slot as usize] = self.ends[from as usize];
                Some(Step::Dup { from, slot, number })
            }
            _ => {
                let kind = rng.range(0, BAD_PIPES.len() as u64 - 1);
                let ok = match BAD_PIPES[kind as usize].2 {
                    Needs::Nothing => return Some(Step::BadPipe { kind, slot: 0 }),
                    Needs::Any => all,
                    Needs::Read => self.holding(|_, w| !w),
                    Needs::Write => self.holding(|_, w| w),
                    Needs::Data => self.holding(|p, w| !w && !self.bytes[p].is_empty()),
                    Needs::Room => {
                        self.holding(|p, w| w && self.open(p, false) && self.room(p) > 0)
                    }
                };
                (!ok.is_empty()).then(|| Step::BadPipe {
                    kind,
                    slot: rng.pick(&ok),
                })
            }
        }
    }
}

/// Ticket 13: up to 16 single calls, some in a child.
fn pipe_calls(rng: &mut Rng) -> Vec<Step> {
    let mut now = Pipes::default();
    let mut steps = Vec::new();
    let mut left = rng.range(6, 16);
    while left > 0 {
        if left > 3 && now.ends.iter().any(Option::is_some) && rng.range(0, 6) == 0 {
            let mut child = Pipes {
                outer: now.ends,
                ..now.clone()
            };
            let mut inner = Vec::new();
            for _ in 0..rng.range(1, 4) {
                inner.extend(child.call(rng));
                left -= 1;
            }
            // Its last act may be a write that nobody can read any more.
            let dead = child.holding(|p, w| w && !child.open(p, false));
            if dead.is_empty() {
                inner.push(exit(rng));
            } else {
                inner.push(Step::Put {
                    slot: rng.pick(&dead),
                    at: 0,
                    len: rng.range(1, 5_000),
                    seed: 1,
                });
            }
            now.bytes = child.bytes;
            steps.push(Step::Child(inner));
        } else if let Some(s) = now.call(rng) {
            steps.push(s);
            left -= 1;
        }
    }
    steps.extend(now.holding(|_, _| true).into_iter().map(Step::Shut));
    steps
}

/// Ticket 13. `crowd`: other programs run at the same time.
fn piper(rng: &mut Rng, crowd: bool) -> Vec<Step> {
    let mut steps = Vec::new();
    for _ in 0..rng.range(2, 4) {
        let v = rng.draw() | 1;
        let long = |rng: &mut Rng| {
            let any = rng.range(1, 70_000);
            rng.pick(&[1_000, 4_095, 4_096, 5_000, 65_536, any, any])
        };
        steps.push(Step::Flow(match rng.range(0, 11) {
            0..=3 => {
                steps.extend(pipe_calls(rng));
                continue;
            }
            4 | 5 => Flow::Stream {
                total: rng.range(1_000, 300_000),
                v,
                wp: long(rng),
                rp: long(rng),
                up: rng.range(0, 1) == 0,
                late: rng.range(0, 2),
            },
            6 => {
                let any = rng.range(8, 4096);
                Flow::Records {
                    k: rng.range(2, 4),
                    each: rng.range(4, 30),
                    len: rng.pick(&[8, 4096, 3000, any]),
                    v,
                }
            }
            7 => Flow::Ends {
                naps: turns(rng),
                how: rng.range(0, 1),
            },
            8 => Flow::Broken {
                total: rng.range(74_000, 79_000),
                take: rng.range(0, 8_000),
                v,
            },
            9 => Flow::Sieve {
                max: rng.range(5, if crowd { 18 } else { 60 }),
            },
            10 => Flow::Redirect {
                len: rng.range(1, 60_000),
                v,
            },
            _ => Flow::Churn {
                times: rng.range(300, 1_500),
                v,
            },
        }));
    }
    steps
}

pub(super) fn exit(rng: &mut Rng) -> Step {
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
pub(super) fn script(verb: &str, names: &[String], rng: &mut Rng) -> String {
    let mut out = String::new();
    let mut rest = names;
    while !rest.is_empty() {
        let n = rng.range(1, rest.len().min(3) as u64) as usize;
        out.push_str(&format!("{verb} {}\n", rest[..n].join(" ")));
        rest = &rest[n..];
    }
    out
}

/// Boots that start their programs `together`, but compare only each one's own lines.
fn side_by_side(ticket: u32, n: usize) -> bool {
    match ticket {
        6 | 8..=10 | 12..=14 => n > 4,
        15 => matches!(n, 1 | 5 | 7),
        18 => n > 4,
        19 => n < 5,
        20 => n == 5,
        _ => false,
    }
}

pub fn cases(ticket: u32, seed: &str) -> Vec<Case> {
    (0..boots(ticket)).map(|n| case(ticket, seed, n)).collect()
}

pub fn case(ticket: u32, seed: &str, n: usize) -> Case {
    let mut rng = Rng::new(seed, ticket, n);
    let rng = &mut rng;
    if ticket == 20 {
        return arcade(rng, seed, n);
    }
    if ticket == 25 {
        return super::sql::case(seed, n);
    }
    if ticket == 26 {
        return super::sql::whole(seed, n);
    }
    if ticket > 20 {
        return super::hard::case(ticket, rng, n);
    }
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
            server: None,
            disk: None,
            cores: 1,
            screen: None,
            counted: "",
        };
    }
    let mut server = None;
    let mut disk = match ticket {
        14 => Some(Disk {
            sectors: rng.range(8, 512) * 8,
            base: rng.draw() | 1,
            ours: matches!(n, 1 | 6),
            kept: false,
            compared: true,
            cut: None,
        }),
        15 | 17 => Some(Disk {
            sectors: 16_384,
            base: 0,
            ours: matches!(n, 3..=5),
            kept: !matches!(n, 0 | 3 | 6),
            compared: false,
            cut: None,
        }),
        16 => Some(Disk {
            sectors: 16_384,
            base: 0,
            ours: n / 4 == 1,
            kept: !n.is_multiple_of(4),
            compared: false,
            // `after` follows from the program.
            cut: (n % 4 != 3).then(|| Cut {
                early: n % 4 == 1 || n % 4 == 2 && rng.range(0, 1) > 0,
                after: 0,
                // The last write of a call is often the one that makes it true.
                place: rng.range(0, 148).min(99),
                eighths: rng.pick(&[0, 3, 4, 5, 6, 7, 7, 8]),
            }),
        }),
        _ => None,
    };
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
        // Tickets 6 and 8-10 side by side: fewer programs, each with fewer children, so
        // that a boot stays within the memory its prompt promises.
        let side_by_side = side_by_side(ticket, n);
        let count = match ticket {
            16 => 1,
            17 => rng.range(2, 3),
            18 if side_by_side => 3,
            19 if side_by_side => 5,
            19 => 2,
            18 => rng.range(2, 4),
            _ => rng.range(2, if side_by_side { 3 } else { 5 }),
        };
        // Ticket 12: programs that run one after the other share the folder; side
        // by side each has names of its own.
        let mut folders: Vec<Folder> = match (ticket, side_by_side) {
            (12 | 18, false) => vec![Folder::new(rng, "", 1)],
            (12 | 18, true) => (0..count as usize)
                .map(|i| Folder::new(rng, ["p", "q", "r"][i], count))
                .collect(),
            (19, _) => vec![Folder::new(rng, "", 1)],
            // Tickets 15-17: the boots on one disk know each other's names.
            (15..=17, _) => (0..3)
                .map(|i| {
                    let boots = if ticket == 16 { 4 } else { 3 };
                    let row = &mut Rng::new(seed, ticket, 1000 + n / boots * 10 + i);
                    Folder::new(row, ["p", "q", "r"][i], 9)
                })
                .collect(),
            _ => Vec::new(),
        };
        if ticket == 12 && matches!(n, 1 | 6) || ticket == 18 && n == 1 {
            let held = rng.range(2, 4) as usize;
            let files = folders[0].names.iter_mut().take(held).map(|f| {
                let size = rng.range(1, 20_000);
                f.1 -= size;
                (f.0.clone(), size, rng.draw() | 1)
            });
            server = Some(Server::Ours(files.collect()));
        } else if matches!(ticket, 12 | 15..=19) {
            server = Some(Server::Own);
        }
        for _ in 0..count {
            let mut steps: Vec<Step> = Vec::new();
            if ticket == 5 {
                steps = sleeper(rng, n.is_multiple_of(2) && all.is_empty());
            } else if ticket == 6 {
                steps = parent(rng, if side_by_side { 2 } else { 3 });
            } else if ticket == 7 {
                steps = mapper(rng);
            } else if ticket == 9 {
                steps = sharer(rng);
            } else if ticket == 8 || ticket == 10 {
                steps = talker(rng, ticket == 10);
            } else if ticket == 11 {
                steps = writer(rng);
            } else if ticket == 13 {
                steps = piper(rng, side_by_side);
            } else if ticket == 14 {
                let all_of = disk.as_ref().map_or(0, |d| d.sectors);
                // Side by side nobody writes the last sectors: one may read them.
                let part = if side_by_side {
                    (all_of - 8) / count
                } else {
                    all_of
                };
                let at = if side_by_side {
                    all.len() as u64 * part
                } else {
                    0
                };
                steps = blocks(rng, at, part, all_of);
                if matches!(n, 2 | 3) && all.is_empty() {
                    // Each of these calls once in a check at the least.
                    let kinds = (0..BAD_SECTORS.len() as u64).filter(|k| k % 2 == n as u64 % 2);
                    steps.push(Step::Blocks(Blocks::Bad {
                        kinds: kinds.collect(),
                        last: all_of - 1,
                    }));
                }
                if matches!(n, 0 | 1 | 4 | 6) && all.is_empty() {
                    steps.push(Step::Blocks(Blocks::Leavers {
                        k: rng.range(6, 10),
                        reads: rng.range(250, 400),
                        at: at + rng.range(0, part - 2),
                    }));
                }
            } else if ticket == 16 {
                let names: Vec<String> = folders[0].names.iter().map(|f| f.0.clone()).collect();
                let risks;
                (steps, risks) = careful(rng, &names);
                if let Some(cut) = disk.as_mut().and_then(|d| d.cut.as_mut()) {
                    // Most often where a server without care does the most harm.
                    let over: Vec<(u64, bool)> = risks.iter().filter(|r| r.1).copied().collect();
                    if rng.range(0, 2) > 0 && !over.is_empty() {
                        cut.after = rng.pick(&over).0;
                    } else {
                        cut.after = rng.pick(&risks).0;
                    }
                }
            } else if ticket == 19 {
                steps = if side_by_side {
                    parallel(rng, &mut folders[0], (all.len() + n) % 5)
                } else {
                    alone(rng)
                };
            } else if ticket == 18 {
                let held = match &server {
                    Some(Server::Ours(files)) if all.is_empty() => files.as_slice(),
                    _ => &[],
                };
                let i = all.len();
                let folder = &mut folders[if side_by_side { i } else { 0 }];
                steps = match (side_by_side, i) {
                    (false, _) => besieged(rng, folder, held, n * 4 + i),
                    (true, 0) => siege(rng, folder, n),
                    (true, _) => witness(rng, folder),
                };
            } else if ticket == 17 {
                let first = all.is_empty();
                steps = striker(
                    rng,
                    &mut folders,
                    first && matches!(n, 2 | 4),
                    n + all.len(),
                );
            } else if ticket == 15 {
                let mine = if side_by_side {
                    all.len()
                } else {
                    rng.range(0, 2) as usize
                };
                let names = |f: &Folder| f.names.iter().map(|n| n.0.clone()).collect();
                steps.push(Step::Look(if side_by_side {
                    names(&folders[mine])
                } else {
                    folders
                        .iter()
                        .flat_map(|f| names(f) as Vec<String>)
                        .collect()
                }));
                steps.extend(filer(rng, &mut folders[mine], &[]));
            } else if ticket == 12 {
                let held = match &server {
                    Some(Server::Ours(files)) if all.is_empty() => files.as_slice(),
                    _ => &[],
                };
                let folder = all.len().min(folders.len() - 1);
                steps = filer(rng, &mut folders[folder], held);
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
            if !matches!(
                steps.last(),
                Some(Step::Reach { .. } | Step::Fall | Step::Hostile(Hostile::Hog(_)))
            ) {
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
        _ if side_by_side(ticket, n) => Order::Free,
        _ => Order::Turn,
    };
    let mut init = if order != Order::Turn {
        format!("together {}\n", names.join(" "))
    } else {
        script("run", &names, rng)
    };
    match (&disk, &server) {
        _ if ticket == 17 => init.insert_str(0, "keep disk files\n"),
        (Some(_), Some(_)) => init.insert_str(0, "server disk files\n"),
        (Some(_), None) => init.insert_str(0, "server disk\n"),
        (None, Some(_)) => init.insert_str(0, "server files\n"),
        (None, None) => {}
    }
    Case {
        init,
        programs,
        files: Vec::new(),
        order,
        server,
        disk,
        cores: if ticket == 19 { 4 } else { 1 },
        screen: None,
        counted: "",
    }
}

/// Ticket 20: programs that use the screen, one at a time.
fn arcade(rng: &mut Rng, seed: &str, n: usize) -> Case {
    // The last boot plays the level that the one before left on the disk.
    let row = &mut Rng::new(seed, 20, 1000 + n.min(6));
    let mut names: Vec<String> = Vec::new();
    let mut name = |rng: &mut Rng, first: char| loop {
        let s: String = (0..rng.range(2, 9))
            .map(|_| rng.pick(b"abcdefghijklmnopqrstuvwxyz") as char)
            .collect();
        let s = format!("{first}{s}");
        if !names.contains(&s) {
            names.push(s.clone());
            return s;
        }
    };
    let levels = [name(row, 'l'), name(row, 'l')];
    let keys = |rng: &mut Rng, count: u64| -> String {
        (0..count)
            .map(|_| rng.pick(b"wwwwwwwwaaadddseee") as char)
            .collect()
    };
    let patterns = |rng: &mut Rng| {
        let frames = rng.range(7, 9);
        Step::Patterns {
            frames,
            keys: keys(rng, frames + 1),
            seed: rng.draw(),
        }
    };
    let level = |rng: &mut Rng, k: usize| Step::Level {
        name: levels[k].clone(),
        seed: rng.draw(),
    };
    let game = |rng: &mut Rng, k: usize| {
        let count = rng.range(12, 24);
        Step::Game {
            name: levels[k].clone(),
            keys: keys(rng, count),
            k: rng.range(0, 3),
            seed: rng.draw() | 1,
            timed: n != 5,
        }
    };
    let mut all: Vec<Vec<Step>> = match n {
        0 => vec![vec![patterns(rng)], vec![patterns(rng)]],
        1 => vec![vec![patterns(rng)], vec![level(rng, 0)], vec![game(rng, 0)]],
        4 => vec![
            vec![level(rng, 0), level(rng, 1)],
            vec![game(rng, 0)],
            vec![game(rng, 1)],
        ],
        5 => {
            // The others only compute, keep files and ask servers of their own.
            let mut folder = Folder::new(rng, "", 1);
            vec![
                vec![level(rng, 0)],
                vec![game(rng, 0)],
                witness(rng, &mut folder),
                parallel(rng, &mut folder, 1),
            ]
        }
        6 => vec![vec![level(rng, 0), level(rng, 1)], vec![game(rng, 0)]],
        7 => vec![vec![game(rng, 1)], vec![patterns(rng)]],
        _ => vec![vec![level(rng, 0)], vec![game(rng, 0)]],
    };
    for steps in &mut all {
        if !matches!(steps.last(), Some(Step::Reach { .. } | Step::Fall)) {
            steps.push(exit(rng));
        }
    }
    let programs: Vec<Program> = all
        .into_iter()
        .map(|steps| Program::new(name(rng, 'g'), steps, rng))
        .collect();
    let names: Vec<String> = programs.iter().map(|p| p.name.clone()).collect();
    let ours = n == 1;
    let (first, order) = if n == 5 {
        let others = names[1..].join(" ");
        (
            format!("run {}\ntogether {others}\n", names[0]),
            Order::Free,
        )
    } else {
        (script("run", &names, rng), Order::Turn)
    };
    let disk = (n > 5).then_some(Disk {
        sectors: 16_384,
        base: 0,
        ours: false,
        kept: n == 7,
        compared: false,
        cut: None,
    });
    let servers = match n {
        0 => "screen",
        6 | 7 => "disk files screen",
        _ => "files screen",
    };
    Case {
        init: format!("server {servers}\n{first}"),
        programs,
        files: Vec::new(),
        order,
        server: match n {
            0 => None,
            1 => Some(Server::Ours(Vec::new())),
            _ => Some(Server::Own),
        },
        disk,
        cores: 1,
        screen: Some(Screen { ours }),
        counted: "",
    }
}

/// What is wrong with a picture (`P6`, 320 x 200) beside Linux's.
pub fn seen(want: &[u8], got: &[u8]) -> Option<String> {
    const HEAD: &[u8] = b"P6\n320 200\n255\n";
    let Some(got) = got
        .strip_prefix(HEAD)
        .filter(|g| g.len() == want.len() - HEAD.len())
    else {
        let size = got.split(|b| *b == b'\n').nth(1).unwrap_or(b"nothing");
        return Some(format!(
            "the screen shows no picture of 320 x 200, but {}",
            String::from_utf8_lossy(size)
        ));
    };
    let dots = || want[HEAD.len()..].chunks(3).zip(got.chunks(3)).enumerate();
    let wrong = dots().filter(|(_, (a, b))| a != b).count();
    let (i, (a, b)) = dots().find(|(_, (a, b))| a != b)?;
    let light = |c: &[u8]| format!("red {}, green {}, blue {}", c[0], c[1], c[2]);
    Some(format!(
        "{wrong} of 64000 pixels differ, the first at x {}, y {}\n  expected: {}\n  got:      {}",
        i % 320,
        i / 320,
        light(a),
        light(b)
    ))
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

/// How the power went, from the driver's words (`power_cut`).
pub fn power(ended: &str) -> Option<String> {
    let n: Vec<u64> = ended
        .strip_prefix("cut ")?
        .split(' ')
        .map_while(|n| n.parse().ok())
        .collect();
    let [lines, n, all, made, sectors] = n[..] else {
        return None;
    };
    let when = match lines {
        0 => "before the first line".to_string(),
        _ => format!("after line {lines}"),
    };
    Some(format!("the power went {when}, at write request {n} of {all} there: {made} of its {sectors} sectors were written"))
}

/// Ticket 16. `before`: how the files may be when the boot begins (one line for
/// each way, without the program's name). Returns the same for the next boot.
pub fn judge_cut(
    case: &Case,
    answer: &Answer,
    serial: &[u8],
    ended: &str,
    before: Option<&[String]>,
) -> Result<Vec<String>, String> {
    let output = String::from_utf8_lossy(&answer.output);
    let start = format!("{}: ", case.programs[0].name);
    let (states, lines): (Vec<&str>, Vec<&str>) = output
        .lines()
        .partition(|l| l.starts_with(&format!("{start}= ")));
    let states: Vec<String> = states
        .iter()
        .map(|l| l[start.len() + 2..].to_string())
        .collect();
    let first = lines.first().map_or("", |l| &l[start.len()..]).to_string();
    let before = before.map_or(vec![first], <[String]>::to_vec);

    let serial = String::from_utf8_lossy(serial).replace("\r\n", "\n");
    let ready = format!("{READY}\n");
    let from = serial
        .find(&ready)
        .map_or(serial.len(), |at| at + ready.len());
    // A line that the power cut off says nothing.
    let to = serial.rfind('\n').map_or(from, |at| (at + 1).max(from));
    let got: Vec<&str> = serial[from..to].lines().collect();
    let found = got.first().and_then(|l| l.strip_prefix(&start));
    let known = found.filter(|f| before.iter().any(|b| b == f));
    if let (Some(found), None) = (found.filter(|f| f.starts_with("there is")), known) {
        let ways: Vec<String> = before
            .iter()
            .map(|b| format!("  expected: {b}\n"))
            .collect();
        return Err(format!(
            "after the power went, the files are not as the last finished call left them, nor as the call after it\n{}  got:      {found}\n{}",
            ways.join("  or\n"),
            blame(case, got[0])
        ));
    }
    // The right lines, with the way that was found.
    let mut want: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    if let (Some(l), Some(k)) = (want.first_mut(), known) {
        *l = format!("{start}{k}");
    }
    if !ended.starts_with("cut") {
        let text: String = want.iter().map(|l| format!("{l}\n")).collect();
        let full = Answer {
            output: text.into_bytes(),
            end: answer.end.clone(),
        };
        judge(case, &[full], serial.as_bytes(), ended)?;
        return Ok(states.last().cloned().into_iter().collect());
    }
    want.push(format!("[{}] {}", case.programs[0].name, answer.end));
    let want: Vec<&str> = want.iter().map(String::as_str).collect();
    in_order(case, &want[..got.len().min(want.len())], &got)?;
    let made = got.len().min(lines.len());
    Ok(match made {
        0 => before,
        // Lines 1 and 2 look and clear; from then on each line has its state.
        _ => states
            .iter()
            .skip(made.max(2) - 2)
            .take(2)
            .cloned()
            .collect(),
    })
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
    let mut lines: Vec<&str> = got.lines().collect();
    if case.init.starts_with("keep ") {
        lines = without_servers(case, &lines)?;
    }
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

/// Ticket 17: the lines of the programs. The kernel must have said of each kill
/// of a server that it ended; how often one ends by itself is its own affair.
fn without_servers<'a>(case: &Case, lines: &[&'a str]) -> Result<Vec<&'a str>, String> {
    let steps = || case.programs.iter().flat_map(|p| &p.steps);
    for (name, who) in [("files", 2), ("disk", 3)] {
        let killed: usize = steps()
            .map(|s| match s {
                Step::Strikes(list) | Step::Storm { list, .. } => {
                    list.iter().filter(|s| s.0 == who).count()
                }
                _ => 0,
            })
            .sum();
        let line = format!("[{name}] killed 9");
        let said = lines.iter().filter(|l| **l == line).count();
        // Fewer can also mean that a program stopped early: its lines say more.
        if said > killed {
            return Err(format!(
                "`{line}` came {said} times, but the programs killed it {killed} times\n{}",
                blame(case, "")
            ));
        }
        let all_ran = case.programs.iter().all(|p| {
            lines
                .iter()
                .any(|l| l.starts_with(&format!("[{}] ", p.name)))
        });
        if all_ran && said < killed {
            return Err(format!(
                "`{line}` came {said} times, but the programs killed it {killed} times\n{}",
                blame(case, "")
            ));
        }
    }
    let server = |l: &&&str| ["[files] ", "[disk] "].iter().any(|s| l.starts_with(s));
    Ok(lines.iter().filter(|l| !server(l)).copied().collect())
}

fn how(ended: &str) -> &'static str {
    match ended {
        e if e.starts_with("cut") => "the power went",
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
pub fn blame(case: &Case, line: &str) -> String {
    let mut out = format!("  init:     {}", case.init.trim_end().replace('\n', " | "));
    match &case.server {
        Some(Server::Own) => out.push_str("\n  files:    your servers/files.rs"),
        Some(Server::Ours(held)) => {
            let held: Vec<String> = held
                .iter()
                .map(|f| format!("{} ({} bytes)", f.0, f.1))
                .collect();
            out.push_str(&format!(
                "\n  files:    the harness's own server; it holds {}",
                held.join(", ")
            ));
        }
        None => {}
    }
    if let Some(disk) = &case.disk {
        let who = if disk.ours {
            "the harness's own"
        } else {
            "your servers/disk.rs"
        };
        let what = match (disk.kept, disk.base) {
            (true, _) => "as the boot before left it",
            (_, 0) => "full of zeros",
            _ => "full of bytes",
        };
        out.push_str(&format!(
            "\n  disk:     {} sectors, {what}; its driver: {who}",
            disk.sectors
        ));
    }
    if let Some(screen) = &case.screen {
        out.push_str("\n  screen:   its driver: ");
        out.push_str(if screen.ours {
            "the harness's own"
        } else {
            "your servers/screen.rs"
        });
    }
    if case.cores > 1 {
        out.push_str(&format!(
            "\n  machine:  {} processors, in real time",
            case.cores
        ));
    }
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
/// 10 ms per wake-up, and per `sched_yield`, for each program that computes.
pub fn due(case: &Case) -> Vec<Vec<(f64, Option<f64>)>> {
    let computes = |p: &Program| p.steps.iter().any(|s| matches!(s, Step::Mix { .. }));
    let busy = case.programs.iter().filter(|p| computes(p)).count() as f64;
    case.programs
        .iter()
        .map(|p| {
            let (mut at, mut waits) = (0.0, 1.0);
            p.steps
                .iter()
                .map(|s| {
                    at += s.at_least();
                    waits += match s {
                        Step::Nap(_) => 1.0,
                        Step::Yield(n) => *n as f64,
                        _ => 0.0,
                    };
                    let latest = at + 25.0 + 10.0 * busy * waits;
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
