//! Tickets 21 and later (phase 5, DECISIONS #74): their steps and their boots. In a
//! file of its own, with its own library, so that nothing of tickets 0-20 changes
//! (`r161_e1_the_old_tickets_did_not_change`).

use super::cases::{Case, Order, Server};
use super::programs::{Program, Rng, Step};

/// The library of these programs (`lab/drive.py` compiles it).
pub const LIBRARY: &str = concat!(
    include_str!("lab/threads.rs"),
    include_str!("lab/copies.rs")
);
/// A program with this line is linked with it.
pub const USES: &str = "use hard::*;\n";

/// One step of a program of these tickets.
#[derive(Debug, Clone, PartialEq, Eq)]
#[rustfmt::skip]
pub enum Hard {
    // Ticket 21, `lab/threads.rs`.
    Crew { k: u64, rounds: u64, v: u64 },
    Bank { k: u64, each: u64, v: u64 },
    Belt { makers: u64, takers: u64, count: u64, room: u64, v: u64 },
    Circle { k: u64, rounds: u64, says: u64, v: u64 },
    Waits { ms: u64, v: u64 },
    Bells { k: u64, ask: u64, copied: bool },
    /// `gone`: the protection that a thread gives an area, or 9: it gives it back.
    Shelf { k: u64, each: u64, room: u64, gone: u64, v: u64 },
    Desk { k: u64, each: u64, len: u64, v: u64 },
    Clerks { names: Vec<String>, len: u64, piece: u64, v: u64 },
    /// `who` ends them: 0 a thread, 1 the main one, 2 another program.
    Ends { k: u64, who: u64, how: u64, times: u64, code: u64 },
    Forks { k: u64, rounds: u64, v: u64 },
    Many { n: u64, v: u64 },
    Across { rounds: u64, v: u64 },
    Apart { ms: u64 },
    // Ticket 22, `lab/copies.rs`; `pages` of 4096 bytes.
    Crowd { pages: u64, k: u64, every: u64, v: u64 },
    Chain { pages: u64, depth: u64, v: u64 },
    Reads { pages: u64, touches: u64, v: u64 },
    Calls { v: u64, up: bool },
    Rights { pages: u64, first: u64, v: u64, up: bool },
    Drops { pages: u64, times: u64, v: u64 },
    Last { pages: u64, times: u64, v: u64 },
    Shares { pages: u64, v: u64 },
    Full { pages: u64, k: u64, v: u64 },
}

fn mib(pages: &u64) -> String {
    if *pages < 256 {
        format!("{pages} pages")
    } else {
        format!("{} MiB", pages / 256)
    }
}

impl Hard {
    #[rustfmt::skip]
    pub fn story(&self) -> String {
        match self {
            Hard::Crew { k, .. } => format!("{k} threads at the same time compute, and check `tp`, gettid and getpid; it prints each one's result"),
            Hard::Bank { k, each, .. } => format!("{k} threads each change numbers {each} times behind a lock made of `futex`; some sleep while they hold it"),
            Hard::Belt { makers, takers, count, room, .. } => format!("{makers} threads each make {count} numbers, {takers} threads take them; there is place for {room} between them, and who must wait sleeps in `futex`"),
            Hard::Circle { k, rounds, .. } => format!("{k} threads take turns, {rounds} rounds: each waits with `futex` for its number"),
            Hard::Waits { ms, .. } => format!("`futex`: another value (twice), waking nobody, address + 2, address 4096, a time of 10^9 ns, a wait of {ms} ms, another value with a time"),
            Hard::Bells { k, ask, copied } => format!("{k} threads sleep on one word; it wakes {ask} at a time and counts who is awake{}", if *copied { "; meanwhile a child has a copy of the memory and wakes its own word" } else { "" }),
            Hard::Shelf { k, each, gone, .. } => format!("{k} threads each map {each} areas and fill them at the same time; it reads all; then a thread {} one, and a child touches that", match gone { 9 => "gives back", 0 => "forbids", _ => "makes read-only" }),
            Hard::Desk { k, each, len, .. } => format!("a thread makes a pipe, {k} others each write {each} records of {len} bytes, the last one closes it; the main one reads"),
            Hard::Clerks { names, len, .. } => format!("{} threads at the same time each write a file of about {len} bytes, read it again and compare", names.len()),
            Hard::Ends { k, who, how, times, .. } => format!("{times} times a child with {k} busy or waiting threads; {} it all", match who { 0 => format!("another thread ends ({})", WAYS[*how as usize]), 1 => format!("the main thread ends ({})", WAYS[*how as usize]), _ => "kill(child, 9) ends".into() }),
            Hard::Forks { k, .. } => format!("{k} threads, one after the other, each start a child (`clone(17, ...)`); all wait for theirs at the same time"),
            Hard::Many { n, .. } => format!("{n} threads one after the other"),
            Hard::Across { rounds, .. } => format!("takes {rounds} turns with a child on a word in shared memory, with `futex`"),
            Hard::Apart { ms } => format!("a child waits {ms} ms on a private word; the program wakes the same address, where nobody waits"),
            Hard::Crowd { pages, k, every, .. } => format!("writes to {}, starts {k} children that all exist at once; each writes to one page in {every} and checks the rest", mib(pages)),
            Hard::Chain { pages, depth, .. } => format!("writes to {}, starts a child that starts a child, {depth} deep, all at once; each changes some pages", mib(pages)),
            Hard::Reads { pages, touches, .. } => format!("reads every page of a new area of {}, writes to {touches} and reads all again", mib(pages)),
            Hard::Calls { up, .. } => format!("{} lets clock_gettime, pipe2, read and wait4 store into pages that both have since `clone`", if *up { "a child" } else { "with a child, it" }),
            Hard::Rights { pages, first, up, .. } => format!("shares {} since a `clone`; {} calls mprotect with {first} and with 3, and writes; later a child writes to a read-only page", mib(pages), if *up { "the child" } else { "the parent" }),
            Hard::Drops { pages, times, .. } => format!("{times} times writes to {} and gives the pages back with madvise(.., 4); then a child does it with half of them", mib(pages)),
            Hard::Last { pages, times, .. } => format!("{times} times starts a child that ends at once, and then writes to all of its {}", mib(pages)),
            Hard::Shares { pages, .. } => format!("a shared and a private area of {}; a child and its child write to both", mib(pages)),
            Hard::Full { pages, k, .. } => format!("{k} children each write to all of their copy of {}: more than there is", mib(pages)),
        }
    }

    #[rustfmt::skip]
    pub fn code(&self) -> String {
        match self {
            Hard::Crew { k, rounds, v } => format!("crew(&mut o, {k}, {rounds}, {v});"),
            Hard::Bank { k, each, v } => format!("bank(&mut o, {k}, {each}, {v});"),
            Hard::Belt { makers, takers, count, room, v } => format!("belt(&mut o, {makers}, {takers}, {count}, {room}, {v});"),
            Hard::Circle { k, rounds, says, v } => format!("circle(&mut o, me, {k}, {rounds}, {says}, {v});"),
            Hard::Waits { ms, v } => format!("waits(&mut o, {ms}, {v});"),
            Hard::Bells { k, ask, copied } => format!("bells(&mut o, {k}, {ask}, {copied});"),
            Hard::Shelf { k, each, room, gone, v } => format!("shelf(&mut o, {k}, {each}, {room}, {gone}, {v});"),
            Hard::Desk { k, each, len, v } => format!("desk(&mut o, {k}, {each}, {len}, {v});"),
            Hard::Clerks { names, len, piece, v } => {
                let names: Vec<String> = names.iter().map(|n| format!("b\"{n}\\0\"")).collect();
                format!("clerks(&mut o, &[{}], {len}, {piece}, {v});", names.join(", "))
            }
            Hard::Ends { k, who, how, times, code } => format!("endings(&mut o, {k}, {who}, {how}, {times}, {code});"),
            Hard::Forks { k, rounds, v } => format!("forks(&mut o, {k}, {rounds}, {v});"),
            Hard::Many { n, v } => format!("many(&mut o, {n}, {v});"),
            Hard::Across { rounds, v } => format!("across(&mut o, {rounds}, {v});"),
            Hard::Apart { ms } => format!("apart(&mut o, {ms});"),
            Hard::Crowd { pages, k, every, v } => format!("crowd(&mut o, {pages}, {k}, {every}, {v});"),
            Hard::Chain { pages, depth, v } => format!("chain(&mut o, {pages}, {depth}, {v});"),
            Hard::Reads { pages, touches, v } => format!("reads(&mut o, {pages}, {touches}, {v});"),
            Hard::Calls { v, up } => format!("calls(&mut o, {v}, {up});"),
            Hard::Rights { pages, first, v, up } => format!("rights(&mut o, {pages}, {first}, {v}, {up});"),
            Hard::Drops { pages, times, v } => format!("drops(&mut o, {pages}, {times}, {v});"),
            Hard::Last { pages, times, v } => format!("last(&mut o, {pages}, {times}, {v});"),
            Hard::Shares { pages, v } => format!("shares(&mut o, {pages}, {v});"),
            Hard::Full { pages, k, v } => format!("full(&mut o, {pages}, {k}, {v});"),
        }
    }

    /// How many programs and threads it has beside its own, at the most.
    #[cfg(test)]
    pub fn most(&self) -> u64 {
        match self {
            Hard::Crew { k, .. } | Hard::Bank { k, .. } | Hard::Circle { k, .. } => *k,
            Hard::Shelf { k, .. } | Hard::Desk { k, .. } => *k,
            Hard::Bells { k, .. } => k + 1,
            Hard::Belt { makers, takers, .. } => makers + takers,
            Hard::Clerks { names, .. } => names.len() as u64,
            Hard::Ends { k, .. } => k + 2,
            Hard::Forks { k, .. } => 2 * k,
            Hard::Crowd { k, .. } | Hard::Full { k, .. } => *k,
            Hard::Chain { depth, .. } => *depth,
            Hard::Shares { .. } | Hard::Calls { .. } => 2,
            _ => 1,
        }
    }

    /// The pages it holds at the same time when nothing is copied without need, and
    /// when every `clone` copies all.
    #[cfg(test)]
    pub fn pages(&self) -> (u64, u64) {
        match self {
            Hard::Crowd {
                pages, k, every, ..
            } => (pages + (k + 1) * pages.div_ceil(*every), pages * (k + 1)),
            Hard::Chain { pages, depth, .. } => {
                (pages + depth * pages.div_ceil(97), pages * (depth + 1))
            }
            Hard::Reads { pages, touches, .. } => (*touches, *pages),
            Hard::Drops { pages, .. } => (pages + pages / 2 + 20, 2 * pages),
            Hard::Last { pages, .. } => (*pages, 2 * pages),
            Hard::Shares { pages, .. } => (3 * pages, 4 * pages),
            Hard::Rights { pages, .. } => (2 * pages, 2 * pages),
            _ => (0, 0),
        }
    }
}

const WAYS: [&str; 5] = [
    "exit_group",
    "a store to address 64",
    "an illegal instruction",
    "recursion without end",
    "ebreak",
];

/// Names that no other program of the boot has.
struct Names(Vec<String>);
impl Names {
    fn new(&mut self, rng: &mut Rng) -> String {
        loop {
            let len = rng.range(2, 9);
            let s: String = (0..len)
                .map(|_| rng.pick(b"abcdefghijklmnopqrstuvwxyz") as char)
                .collect();
            if !["init", "files", "disk", "screen"].contains(&s.as_str()) && !self.0.contains(&s) {
                self.0.push(s.clone());
                return s;
            }
        }
    }
}

pub fn case(ticket: u32, rng: &mut Rng, n: usize) -> Case {
    let mut names = Names(Vec::new());
    let together = n > 4 + usize::from(ticket == 22);
    let mut server = None;
    let mut all: Vec<Vec<Hard>> = match ticket {
        21 => {
            if matches!(n, 1 | 3 | 6) {
                server = Some(if n == 3 {
                    Server::Ours(Vec::new())
                } else {
                    Server::Own
                });
            }
            let files = server.is_some();
            threads(rng, n, if together { 3 } else { 4 }, files, &mut names)
        }
        _ => copies(rng, n, together),
    };
    for steps in &mut all {
        rng.shuffle(steps);
    }
    let programs: Vec<Program> = all
        .into_iter()
        .map(|steps| {
            let mut steps: Vec<Step> = steps.into_iter().map(Step::Hard).collect();
            steps.push(super::cases::exit(rng));
            Program::new(names.new(rng), steps, rng)
        })
        .collect();
    let started: Vec<String> = programs.iter().map(|p| p.name.clone()).collect();
    let mut init = if together {
        format!("together {}\n", started.join(" "))
    } else {
        super::cases::script("run", &started, rng)
    };
    if server.is_some() {
        init.insert_str(0, "server files\n");
    }
    Case {
        init,
        programs,
        files: Vec::new(),
        order: if together { Order::Free } else { Order::Turn },
        server,
        disk: None,
        cores: 1,
        screen: None,
    }
}

/// Ticket 21. In every check each kind comes at least three times: the kinds go round.
fn threads(
    rng: &mut Rng,
    n: usize,
    programs: usize,
    files: bool,
    names: &mut Names,
) -> Vec<Vec<Hard>> {
    let side = programs == 3;
    // Side by side there is less room: at most 40 programs and threads in all.
    let most = |lo: u64, hi: u64, rng: &mut Rng| rng.range(lo, if side { hi.min(8) } else { hi });
    (0..programs)
        .map(|i| {
            let mut steps: Vec<Hard> = (0..if side { 3 } else { 4 })
                .map(|j| {
                    let v = rng.draw() >> 8;
                    match (n * 5 + i * 4 + j * 3 + rng.range(0, 1) as usize) % 13 {
                        0 => Hard::Crew {
                            k: most(3, 16, rng),
                            rounds: rng.range(100, 60_000),
                            v,
                        },
                        1 => Hard::Bank {
                            k: most(3, 9, rng),
                            each: rng.range(20, 60),
                            v,
                        },
                        2 => Hard::Belt {
                            makers: rng.range(1, 4),
                            takers: rng.range(1, 4),
                            count: rng.range(40, 300),
                            room: rng.range(1, 8),
                            v,
                        },
                        3 => Hard::Circle {
                            k: most(2, 9, rng),
                            rounds: rng.range(10, 60),
                            says: rng.range(1, 3),
                            v,
                        },
                        4 => Hard::Waits {
                            ms: rng.range(1, 60),
                            v,
                        },
                        5 | 6 => {
                            let k = most(3, 12, rng);
                            Hard::Bells {
                                k,
                                ask: rng.range(1, k - 1),
                                copied: rng.range(0, 1) > 0,
                            }
                        }
                        7 => Hard::Shelf {
                            k: most(2, 9, rng),
                            each: rng.range(2, 6),
                            room: rng.range(5_000, 40_000),
                            gone: rng.pick(&[0, 1, 9]),
                            v,
                        },
                        8 => Hard::Desk {
                            k: most(2, 9, rng),
                            each: rng.range(5, 60),
                            len: rng.range(16, 512),
                            v,
                        },
                        9 | 10 => {
                            let who = rng.range(0, 2);
                            Hard::Ends {
                                k: rng.range(2, 6),
                                who,
                                how: if who == 2 {
                                    0
                                } else {
                                    rng.pick(&[0, 0, 1, 1, 2, 3, 4])
                                },
                                times: rng.range(2, 14),
                                code: rng.range(0, 90),
                            }
                        }
                        11 => Hard::Forks {
                            k: rng.range(2, if side { 4 } else { 7 }),
                            rounds: rng.range(100, 20_000),
                            v,
                        },
                        _ => match rng.range(0, 2) {
                            0 => Hard::Many {
                                n: rng.range(30, 200),
                                v,
                            },
                            1 => Hard::Across {
                                rounds: rng.range(20, 200),
                                v,
                            },
                            _ => Hard::Apart {
                                ms: rng.range(5, 40),
                            },
                        },
                    }
                })
                .collect();
            if files && i < 2 {
                let names = (0..rng.range(2, 5)).map(|_| names.new(rng)).collect();
                steps.push(Hard::Clerks {
                    names,
                    len: rng.range(2_000, 20_000),
                    piece: rng.range(600, 9_000),
                    v: rng.draw() >> 8,
                });
            }
            steps
        })
        .collect()
}

/// Ticket 22. Boots 0-5 hold more than the machine has, if every `clone` copies all.
fn copies(rng: &mut Rng, n: usize, together: bool) -> Vec<Vec<Hard>> {
    let small = |rng: &mut Rng, kind: u64| {
        let v = rng.draw() >> 8;
        match kind % 4 {
            0 => Hard::Calls {
                v,
                up: rng.range(0, 1) > 0,
            },
            1 => Hard::Rights {
                pages: rng.range(4, 200),
                first: rng.pick(&[0, 1, 1]),
                v,
                up: rng.range(0, 1) > 0,
            },
            2 => Hard::Shares {
                pages: rng.range(6, 200),
                v,
            },
            _ => Hard::Drops {
                pages: rng.range(41, 200),
                times: rng.range(1, 5),
                v,
            },
        }
    };
    if together {
        return (0..3)
            .map(|i| (0..4).map(|k| small(rng, i + k)).collect())
            .collect();
    }
    let large = |rng: &mut Rng, kind: usize| {
        let v = rng.draw() >> 8;
        match kind % 6 {
            0 => {
                let k = rng.range(4, 9);
                Hard::Crowd {
                    pages: rng.range(6_900, 7_600),
                    k,
                    every: rng.range(60, 200),
                    v,
                }
            }
            1 => Hard::Chain {
                pages: rng.range(6_900, 7_600),
                depth: rng.range(4, 9),
                v,
            },
            2 => Hard::Reads {
                pages: rng.range(35_000, 65_536),
                touches: rng.range(5, 60),
                v,
            },
            3 => Hard::Drops {
                pages: rng.range(4_500, 6_000),
                times: rng.range(8, 12),
                v,
            },
            4 => Hard::Last {
                pages: rng.range(6_900, 7_600),
                times: rng.range(6, 12),
                v,
            },
            _ => {
                let k = rng.range(4, 7);
                Hard::Full {
                    pages: rng.range(7_000, 7_600),
                    k,
                    v,
                }
            }
        }
    };
    (0..2)
        .map(|i| {
            let mut steps = vec![large(rng, n + i * 3), large(rng, n + i * 3 + 1 + n / 3)];
            steps.extend((0..2).map(|k| small(rng, (n + i * 2 + k) as u64)));
            steps
        })
        .collect()
}
