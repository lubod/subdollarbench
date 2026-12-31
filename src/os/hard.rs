//! Tickets 21 and later (phase 5, DECISIONS #74): their steps and their boots. In a
//! file of its own, with its own library, so that nothing of tickets 0-20 changes
//! (`r161_e1_the_old_tickets_did_not_change`).

use super::cases::{Case, Order, Server};
use super::programs::{Program, Rng, Step};

/// The library of these programs (`lab/drive.py` compiles it).
pub const LIBRARY: &str = concat!(
    include_str!("lab/threads.rs"),
    include_str!("lab/copies.rs"),
    include_str!("lab/signals.rs"),
    include_str!("lab/paging.rs"),
    include_str!("lab/system.rs")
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
    // Ticket 23, `lab/signals.rs`.
    Taps { sigs: Vec<u64>, v: u64 },
    Masks { sigs: Vec<u64>, v: u64 },
    Nests { sig: u64 },
    Cuts { kind: u64, again: bool, sig: u64, v: u64 },
    Fences { pages: u64, v: u64 },
    Repaired { v: u64 },
    Rings { ms: u64, n: u64, v: u64 },
    Rally { rounds: u64, v: u64 },
    Kids { naps: Vec<u64>, v: u64 },
    Cracks { v: u64 },
    Heirs { v: u64 },
    Plain { sigs: Vec<u64> },
    Oddities,
    Stuck { kind: u64 },
    // Ticket 24, `lab/paging.rs`.
    Brim { pages: u64, steps: u64, looks: u64, v: u64 },
    Litter { pages: u64, k: u64, times: u64, v: u64 },
    Laundry { base: u64, pages: u64, rounds: u64, v: u64 },
    Errands { pages: u64, n: u64, v: u64 },
    Flood { pages: u64, more: u64, v: u64 },
    // Ticket 25, `lab/system.rs`: file names and their texts; SQLite with its script.
    Scribe { files: Vec<(String, String)> },
    Sql { text: String },
    Reals { k: u64, rounds: u64, v: u64 },
    Heap { pages: u64, v: u64 },
    Places { pages: u64, v: u64 },
    Sizes { name: String, len: u64, v: u64 },
    Pieces { name: String, v: u64 },
    Steady { name: String, rounds: u64, v: u64 },
    Left { name: String, rounds: u64, v: u64 },
    Folder { name: String, v: u64 },
    Locks { name: String, k: u64, n: u64, v: u64 },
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
            Hard::Brim { pages, steps, looks, .. } => format!("fills {} with numbers, looks at {steps} pages here and there and changes most of them, and then looks at {looks}", mib(pages)),
            Hard::Litter { pages, k, times, .. } => format!("fills {}; {times} times {k} children write to their copies, all but every seventh page, and look at them", mib(pages)),
            Hard::Laundry { base, pages, rounds, .. } => format!("keeps {} in use while as much again and {} are filled {rounds} times and given back, one with madvise, the other with munmap", mib(base), mib(pages)),
            Hard::Errands { pages, n, .. } => format!("fills {}; {n} times each: write and read (pipe), clock_gettime, wait4 and rt_sigprocmask with addresses there, and pages there get other rights with mprotect; then a copy of all, and every third page is given back", mib(pages)),
            Hard::Flood { pages, more, .. } => format!("fills {}; a child wants {}, more than there is, while it looks at its own; then it writes to all of it", mib(pages), mib(more)),
            Hard::Scribe { files } => format!("writes the file{} {}", if files.len() == 1 { "" } else { "s" }, files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>().join(", ")),
            Hard::Sql { text } => format!("is SQLite; its script:\n{}", text.lines().map(|l| format!("    {}\n", l.chars().take(400).collect::<String>())).collect::<String>()),
            Hard::Reals { k, .. } => format!("{k} children and the program itself each give all 32 floating-point registers and fcsr values of their own, compute, make a call, and look; one is made while they are full; then all calculate with them"),
            Hard::Heap { pages, .. } => format!("`brk`: {pages} pages more, half of them less, more again (new pages are zeros), what is not possible, a child that changes its own, access to what was given back; then back to the start"),
            Hard::Places { pages, .. } => format!("`mmap` with 0x32 over a part of an area of {pages} pages, with protection 3 and 0, and at an address that is no page's; the rest of the area stays"),
            Hard::Sizes { name, len, .. } => format!("`{name}`: {len} bytes, `ftruncate` shorter and longer, `fstat`, `pread64` and `pwrite64` before and behind the end, the position after them, `fsync`, and what gives errors"),
            Hard::Left { name, .. } => format!("`{name}`, which a program of the boot before worked in: it must be as after one of that program's calls (`pwrite64`, `ftruncate`, `writev`), or with the first bytes of the next one"),
            Hard::Steady { name, rounds, .. } => format!("`{name}`, {rounds} times: `pwrite64` of 4200 to 8200 bytes and `pread64` of the same, `ftruncate`, `fstat`, `writev` and `readv` of two pieces, the position after each; prints how many were wrong of each kind"),
            Hard::Pieces { name, .. } => format!("`{name}`: `writev` and `readv` with 4 pieces, one of them empty; at the end of the file; a bad list; 1025 pieces; none"),
            Hard::Folder { name, .. } => format!("`newfstatat`, `openat`, `fstat`, `fsync`, `read` and `close` with the folder `.`; `getcwd`; `{name}` and `./{name}`: missing, then there; the same inode; more flags; a name with another `/`"),
            Hard::Locks { name, k, n, .. } => format!("{} programs lock, unlock and ask for parts of `{name}` with `fcntl`, {n} times in turn (0 done, x another one has it, - free, a b who has it, c closed a number of the file); then the children have ended, and it locks all", k + 1),
            Hard::Taps { sigs, .. } => format!("sends itself the signals {sigs:?}, one after the other, with a handler that looks at a0, a1 and a2"),
            Hard::Masks { sigs, .. } => format!("blocks the signals {sigs:?}, sends each to itself several times, prints rt_sigpending, and allows them again: the handlers' order; then rt_sigsuspend for one that waits already"),
            Hard::Nests { sig } => format!("a handler sends its own signal {sig} again, three times deep: without a flag, then with NODEFER; a child uses RESETHAND"),
            Hard::Cuts { kind, again, sig, .. } => format!("signal {sig} comes, more than once, while it waits in {}; the handler is there {}SA_RESTART", ["clock_nanosleep", "wait4", "read from a pipe", "futex", "futex with a time", "rt_sigsuspend"][*kind as usize], if *again { "with " } else { "without " }),
            Hard::Fences { pages, .. } => format!("{pages} pages are forbidden or read-only; the handler of signal 11 finds the address and allows that page"),
            Hard::Repaired { .. } => "an illegal instruction and an ebreak: the handler adds 4 to the pc in its frame and changes a1".into(),
            Hard::Rings { ms, n, .. } => format!("setitimer every {ms} ms, {n} times, while it computes with a value in every register; then once"),
            Hard::Rally { rounds, .. } => format!("{rounds} rounds with a child: each waits in rt_sigsuspend for the other's signal"),
            Hard::Kids { naps, .. } => format!("{} children end after {naps:?} ms; the handler of signal 17 waits for them", naps.len()),
            Hard::Cracks { .. } => "writes to a pipe that nobody reads: signal 13 ignored, with a handler, and in a child by default".into(),
            Hard::Heirs { .. } => "blocks signals, one waits, and starts a child: handlers and mask are the child's too, the waiting signal is not".into(),
            Hard::Plain { sigs } => format!("sends {sigs:?}, each to a sleeping child without a handler"),
            Hard::Oddities => "wrong calls of rt_sigaction, rt_sigprocmask and kill, and the old handler that rt_sigaction gives".into(),
            Hard::Stuck { kind } => format!("a child's wrong access {}", ["in the handler of signal 11", "while signal 11 is blocked", "while signal 11 is ignored", "by recursion without end: signal 11 has a handler, but the stack is full"][*kind as usize]),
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
            Hard::Brim { pages, steps, looks, v } => format!("brim(&mut o, {pages}, {steps}, {looks}, {v});"),
            Hard::Litter { pages, k, times, v } => format!("litter(&mut o, {pages}, {k}, {times}, {v});"),
            Hard::Laundry { base, pages, rounds, v } => format!("laundry(&mut o, {base}, {pages}, {rounds}, {v});"),
            Hard::Errands { pages, n, v } => format!("errands(&mut o, {pages}, {n}, {v});"),
            Hard::Flood { pages, more, v } => format!("flood(&mut o, {pages}, {more}, {v});"),
            Hard::Scribe { files } => files.iter().map(|(name, text)| format!("scribe(&mut o, b\"{name}\\0\", b{text:?}); o.start(me); ")).collect::<String>(),
            Hard::Sql { .. } => unreachable!("SQLite is no program of the harness's"),
            Hard::Reals { k, rounds, v } => format!("reals(&mut o, {k}, {rounds}, {v});"),
            Hard::Heap { pages, v } => format!("heap(&mut o, {pages}, {v});"),
            Hard::Places { pages, v } => format!("places(&mut o, {pages}, {v});"),
            Hard::Sizes { name, len, v } => format!("sizes(&mut o, b\"{name}\\0\", {len}, {v});"),
            Hard::Left { name, rounds, v } => format!("left(&mut o, b\"{name}\\0\", {rounds}, {v});"),
            Hard::Steady { name, rounds, v } => format!("steady(&mut o, b\"{name}\\0\", {rounds}, {v});"),
            Hard::Pieces { name, v } => format!("pieces(&mut o, b\"{name}\\0\", {v});"),
            Hard::Folder { name, v } => format!("folder(&mut o, b\"{name}\\0\", {v});"),
            Hard::Locks { name, k, n, v } => format!("locks(&mut o, b\"{name}\\0\", {k}, {n}, {v});"),
            Hard::Taps { sigs, v } => format!("taps(&mut o, &{sigs:?}, {v});"),
            Hard::Masks { sigs, v } => format!("masks(&mut o, &{sigs:?}, {v});"),
            Hard::Nests { sig } => format!("nests(&mut o, {sig});"),
            Hard::Cuts { kind, again, sig, v } => format!("cuts(&mut o, {kind}, {again}, {sig}, {v});"),
            Hard::Fences { pages, v } => format!("fences(&mut o, {pages}, {v});"),
            Hard::Repaired { v } => format!("repaired(&mut o, {v});"),
            Hard::Rings { ms, n, v } => format!("rings(&mut o, {ms}, {n}, {v});"),
            Hard::Rally { rounds, v } => format!("rally(&mut o, {rounds}, {v});"),
            Hard::Kids { naps, v } => format!("kids(&mut o, &{naps:?}, {v});"),
            Hard::Cracks { v } => format!("cracks(&mut o, {v});"),
            Hard::Heirs { v } => format!("heirs(&mut o, {v});"),
            Hard::Plain { sigs } => format!("plain(&mut o, &{sigs:?});"),
            Hard::Oddities => "oddities(&mut o);".into(),
            Hard::Stuck { kind } => format!("stuck(&mut o, {kind});"),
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
            Hard::Crowd { k, .. } | Hard::Full { k, .. } | Hard::Litter { k, .. } => *k,
            Hard::Chain { depth, .. } => *depth,
            Hard::Shares { .. } | Hard::Calls { .. } => 2,
            Hard::Kids { naps, .. } => naps.len() as u64,
            Hard::Reals { k, .. } | Hard::Locks { k, .. } => *k,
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
            Hard::Brim { pages, .. } => (*pages, 0),
            Hard::Errands { pages, .. } => (pages + 300, 0),
            Hard::Litter { pages, k, .. } => (pages + pages * 6 / 7 * k, 0),
            Hard::Laundry { base, pages, .. } => (2 * base + pages, 0),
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
#[derive(Default)]
pub struct Names(Vec<String>);
impl Names {
    pub fn fresh(&mut self, rng: &mut Rng) -> String {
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
        22 => copies(rng, n, together),
        23 => signals(rng, if together { 3 } else { 4 }),
        _ => paging(rng, n),
    };
    for steps in &mut all {
        rng.shuffle(steps);
    }
    let programs: Vec<Program> = all
        .into_iter()
        .map(|steps| {
            let mut steps: Vec<Step> = steps.into_iter().map(Step::Hard).collect();
            steps.push(super::cases::exit(rng));
            Program::new(names.fresh(rng), steps, rng)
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
    // Ticket 24: the disk that pages go to, and what fills the memory above the bundle.
    let mut files = Vec::new();
    let mut disk = None;
    if ticket == 24 {
        init.insert_str(0, "server disk swap\n");
        files.push(("big".into(), vec![0; BIG]));
        disk = Some(super::cases::Disk {
            sectors: 8 * match n {
                0 => 256 * 19,
                1 | 2 => 256 * 16,
                4 => 256 * 20,
                3 => 256 * 10,
                _ => 256 * rng.range(24, 40),
            },
            base: 0,
            ours: matches!(n, 2 | 6),
            kept: false,
            compared: false,
            cut: None,
        });
    }
    Case {
        init,
        programs,
        files,
        order: if together { Order::Free } else { Order::Turn },
        server,
        disk,
        cores: 1,
        screen: None,
        counted: "",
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
                let names = (0..rng.range(2, 5)).map(|_| names.fresh(rng)).collect();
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

/// Signals that end a program without a handler, and leave no core behind.
const ENDING: [u64; 7] = [1, 2, 10, 12, 13, 14, 15];

/// Ticket 23: each of the 18 kinds comes in every boot; a boot with four programs has six
/// of them twice.
fn signals(rng: &mut Rng, programs: usize) -> Vec<Vec<Hard>> {
    let some = |rng: &mut Rng, lo: u64, hi: u64| {
        let mut all = ENDING.to_vec();
        rng.shuffle(&mut all);
        all.truncate(rng.range(lo, hi) as usize);
        all
    };
    let mut kinds: Vec<usize> = (0..18).collect();
    let mut more = kinds.clone();
    rng.shuffle(&mut more);
    kinds.extend(&more[..6 * programs - 18]);
    rng.shuffle(&mut kinds);
    // Which wait is interrupted, and whether it goes on: each pair in turn.
    let mut waits = rng.range(0, 11);
    let mut one = |rng: &mut Rng, kind: usize| {
        let v = rng.draw() >> 8;
        match kind {
            0 => Hard::Taps {
                sigs: some(rng, 2, 6),
                v,
            },
            1 => Hard::Masks {
                sigs: some(rng, 2, 6),
                v,
            },
            2 => Hard::Nests {
                sig: rng.pick(&ENDING),
            },
            3..=7 => {
                waits += 5;
                let (kind, again) = (waits % 6, !(waits / 6).is_multiple_of(2));
                Hard::Cuts {
                    kind,
                    again,
                    sig: rng.pick(&ENDING),
                    v,
                }
            }
            8 => Hard::Fences {
                pages: rng.range(3, 60),
                v,
            },
            9 => Hard::Repaired { v },
            10 => Hard::Rings {
                ms: rng.range(2, 12),
                n: rng.range(3, 9),
                v,
            },
            11 => Hard::Rally {
                rounds: rng.range(5, 60),
                v,
            },
            12 => {
                let naps = (0..rng.range(2, 7)).map(|_| rng.range(0, 12)).collect();
                Hard::Kids { naps, v }
            }
            13 => Hard::Cracks { v },
            14 => Hard::Heirs { v },
            15 => {
                let mut sigs = some(rng, 2, 4);
                sigs.push(rng.pick(&[17, 18, 23, 28]));
                rng.shuffle(&mut sigs);
                Hard::Plain { sigs }
            }
            16 => Hard::Oddities,
            _ => Hard::Stuck {
                kind: rng.range(0, 3),
            },
        }
    };
    kinds
        .chunks(6)
        .map(|c| c.iter().map(|k| one(rng, *k)).collect())
        .collect()
}

/// Ticket 24: with this file in the bundle the machine has 64 MiB and a little more.
const BIG: usize = 60 << 20;

/// Ticket 24: what each boot holds in pages. A machine without paging has at most 16,500;
/// one that pages needs a disk for what is above that.
#[rustfmt::skip]
fn paging(rng: &mut Rng, n: usize) -> Vec<Vec<Hard>> {
    let (v, w) = (rng.draw() >> 8, rng.draw() >> 8);
    match n {
        0 => {
            let mut all: Vec<_> = (0..2).map(|i| vec![Hard::Brim { pages: rng.range(17_500, 18_000), steps: rng.range(500, 900), looks: 3000, v: v ^ i }]).collect();
            // Until every place of the disk was used, by pages that are in memory again.
            all.push(vec![Hard::Brim { pages: rng.range(19_050, 19_190), steps: rng.range(500, 900), looks: 20_000, v: v ^ 2 }]);
            all
        }
        1 => {
            // All pages but each seventh are there k + 1 times.
            let k = rng.range(2, 3);
            let pages = rng.range(16_600, 17_000) * 7 / (6 * k + 7);
            vec![vec![Hard::Litter { pages, k, times: 2, v }]]
        }
        2 => {
            let base = rng.range(600, 900);
            let pages = rng.range(17_300, 17_700) - 2 * base;
            vec![vec![Hard::Laundry { base, pages, rounds: rng.range(4, 5), v }]]
        }
        3 => vec![vec![Hard::Flood { pages: rng.range(6000, 9000), more: 16_000, v }]],
        4 => vec![vec![Hard::Errands { pages: rng.range(17_300, 17_800), n: rng.range(300, 400), v }]],
        5 => {
            let one = rng.range(5000, 9000);
            let other = rng.range(17_500, 19_000) - one;
            vec![
                vec![Hard::Brim { pages: one, steps: rng.range(800, 1200), looks: one / 6, v }],
                vec![Hard::Brim { pages: other, steps: rng.range(800, 1200), looks: other / 6, v: w }],
            ]
        }
        6 => vec![
            vec![Hard::Errands { pages: rng.range(9000, 10_000), n: rng.range(200, 300), v }],
            vec![Hard::Litter { pages: rng.range(3200, 3300), k: 2, times: 1, v: w }],
        ],
        _ => vec![
            vec![Hard::Laundry { base: 1000, pages: 8000, rounds: rng.range(3, 4), v }],
            vec![Hard::Litter { pages: rng.range(2800, 3000), k: 2, times: 1, v: w }],
            vec![Hard::Reads { pages: 5000, touches: 20, v }],
        ],
    }
}
