//! Test programs from a seed, as Rust source.
//!
//! Each program is compiled for its run, so its machine code differs from
//! seed to seed. There is no script or marker in it: a kernel can only get
//! the right output by running it. The same binary runs on Linux
//! (`qemu-riscv64`), which says what it must print and how it must end.

/// SplitMix64: small, and the same on every host.
pub struct Rng(u64);

impl Rng {
    /// The generator of one case of one ticket of one verification.
    pub fn new(seed: &str, ticket: u32, case: usize) -> Self {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in seed
            .bytes()
            .chain([0xff, ticket as u8, 0xfe, case as u8, (case >> 8) as u8])
        {
            h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        Self(h)
    }
    pub fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// A number from `lo` to `hi`, both included.
    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.draw() % (hi - lo + 1)
    }
    pub fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.range(0, xs.len() as u64 - 1) as usize]
    }
    pub fn shuffle<T>(&mut self, xs: &mut [T]) {
        for i in (1..xs.len()).rev() {
            xs.swap(i, self.range(0, i as u64) as usize);
        }
    }
}

/// Where a call's pointer points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ptr {
    /// The program's own readable and writable data.
    Data,
    /// An address the program has no right to.
    At(u64),
}

/// A forbidden access. Linux ends the program with the signal in brackets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrong {
    /// Load, store or jump to an address outside the program (11).
    Load(u64),
    Store(u64),
    Jump(u64),
    /// Store into its own code, or run its own data (11).
    StoreText,
    RunData,
    /// An illegal instruction, and a register of the kernel (4).
    Illegal,
    KernelRegister,
    /// A breakpoint (5).
    Break,
    /// Recursion without an end (11).
    StackOverflow,
}

/// One use of messages. `v` is where the contents come from, `how` a failing
/// partner's end (0 exit, 1 a wrong store, 2 an illegal instruction, 3 ebreak).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Requests {
        chain: bool,
        count: u64,
        v: u64,
        x: u64,
        y: u64,
    },
    Clients {
        k: u64,
        each: u64,
        v: u64,
    },
    /// Children send after these sleeps (ms); `order` empty: take any.
    Queue {
        naps: Vec<u64>,
        late: u64,
        order: Vec<usize>,
        v: u64,
    },
    Cut {
        len: u64,
        room: u64,
        v: u64,
    },
    Wrongs {
        kinds: Vec<u64>,
        v: u64,
    },
    Crash {
        count: u64,
        at: u64,
        how: u64,
        v: u64,
    },
    Gone {
        kind: u64,
        how: u64,
    },
    Abandoned {
        k: u64,
        take: bool,
        how: u64,
    },
    Later {
        v: u64,
        how: u64,
    },
    /// Ticket 11: writes (number, place in the buffer, length) to a console
    /// program that takes `room` bytes in all.
    Writes {
        list: Vec<(u64, u64, u64)>,
        room: Option<u64>,
        v: u64,
    },
    Writers {
        k: u64,
        each: u64,
        v: u64,
    },
    BadWrites {
        kinds: Vec<u64>,
        v: u64,
    },
    Fall {
        k: u64,
        how: u64,
        v: u64,
    },
}

impl Message {
    fn story(&self) -> String {
        let how = |h: &u64| {
            [
                "exit(3)",
                "a store to address 8",
                "an illegal instruction",
                "ebreak",
            ][*h as usize]
        };
        match self {
            Message::Requests { chain, count, .. } => format!(
                "starts a server{} and calls it {count} times (1 to 4096 bytes), then sends it an empty message, which ends it",
                if *chain { " that asks a second server" } else { "" }
            ),
            Message::Clients { k, each, .. } => format!("starts a server and {k} children that each call it {each} times"),
            Message::Queue { naps, late, order, .. } => format!(
                "starts {} children that send one message each, {naps:?} ms after the start; it receives {late} ms after the start, {}",
                naps.len(),
                if order.is_empty() { "from -1".to_string() } else { format!("by number, in the order {order:?}") }
            ),
            Message::Cut { len, room, .. } => format!("receives a message of {len} bytes into a buffer of {room}"),
            Message::Wrongs { kinds, .. } => {
                let what: Vec<&str> = kinds.iter().map(|k| WRONG_CALLS[*k as usize]).collect();
                format!("starts a server p, tries {}, then calls p once properly", what.join(", "))
            }
            Message::Crash { count, at, how: h, .. } => format!("calls a server {count} times; before call {at} the server ends by {} instead of answering, and a new one is started", how(h)),
            Message::Gone { kind, how: h } => format!(
                "{} a child that {} by {}",
                ["sends to", "calls", "receives from", "sends to", "sends to", "receives from"][*kind as usize],
                ["ends meanwhile", "ends meanwhile", "ends meanwhile", "has ended", "has ended and was waited for, while another child runs,", "has ended"][*kind as usize],
                how(h)
            ),
            Message::Abandoned { k, take, how: h } => format!(
                "starts a server that {}sleeps and ends by {}, and {k} children that call it or send to it",
                if *take { "receives one message, " } else { "" },
                how(h)
            ),
            Message::Later { how: h, .. } => format!("receives from -1 while one child ends by {} and another sends later", how(h)),
            Message::Writes { list, room, .. } => {
                let what: Vec<String> = list.iter().map(|w| format!("{} bytes to {}", w.2, w.0)).collect();
                format!(
                    "starts a child that becomes the console{}, and writes {}",
                    room.map_or(String::new(), |r| format!(" and takes only {r} bytes in all, then answers -28")),
                    what.join(", ")
                )
            }
            Message::Writers { k, each, .. } => format!("starts a child that becomes the console, and {k} children that each write {each} times (up to 6000 bytes)"),
            Message::BadWrites { kinds, .. } => {
                let what: Vec<&str> = kinds.iter().map(|k| BAD_WRITES[*k as usize]).collect();
                format!("starts a child that becomes the console, tries {}, then writes 60 bytes", what.join(", "))
            }
            Message::Fall { k, how: h, .. } => format!("starts a child that becomes the console and {k} children that write; the console ends by {} while they wait; then a new one takes over", how(h)),
        }
    }

    fn code(&self) -> String {
        let act = match self {
            Message::Requests {
                chain,
                count,
                v,
                x,
                y,
            } => format!("requests(&mut o, {chain}, {count}, {v}, {x}, {y})"),
            Message::Clients { k, each, v } => format!("clients(&mut o, {k}, {each}, {v})"),
            Message::Queue {
                naps,
                late,
                order,
                v,
            } => format!("queue(&mut o, &{naps:?}, {late}, &{order:?}, {v})"),
            Message::Cut { len, room, v } => format!("cut(&mut o, {len}, {room}, {v})"),
            Message::Wrongs { kinds, v } => format!("wrongs(&mut o, &{kinds:?}, {v})"),
            Message::Crash { count, at, how, v } => {
                format!("crash(&mut o, {count}, {at}, {how}, {v})")
            }
            Message::Gone { kind, how } => format!("gone(&mut o, {kind}, {how})"),
            Message::Abandoned { k, take, how } => format!("abandoned(&mut o, {k}, {take}, {how})"),
            Message::Later { v, how } => format!("later(&mut o, {v}, {how})"),
            Message::Writes { list, room, v } => {
                let room = room.map_or("usize::MAX".to_string(), |r| r.to_string());
                format!("writes(&mut o, me, &{list:?}, {room}, {v})")
            }
            Message::Writers { k, each, v } => format!("writers(&mut o, me, {k}, {each}, {v})"),
            Message::BadWrites { kinds, v } => format!("bad_writes(&mut o, me, &{kinds:?}, {v})"),
            Message::Fall { k, how, v } => format!("fall(&mut o, me, {k}, {how}, {v})"),
        };
        format!("{act};")
    }
}

/// Ticket 14: one use of the disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocks {
    /// (write, sector, count, where the bytes come from)
    Requests(Vec<(bool, u64, u64, u64)>),
    Copy {
        from: u64,
        to: u64,
        n: u64,
        piece: u64,
    },
    Crowd {
        k: u64,
        each: u64,
        at: u64,
        v: u64,
    },
    /// One child reads `reads` times; `k` others sleep 1 to `k` ms and end.
    Leavers {
        k: u64,
        reads: u64,
        at: u64,
    },
    Bad {
        kinds: Vec<u64>,
        last: u64,
    },
}

/// Ticket 18: a program that takes what it can get, or sends nonsense
/// (`lab/messages.rs`). Nobody else may notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hostile {
    /// `rounds` times: `k` children use the pages of an area of `len` bytes,
    /// more than there are, until the kernel ends them.
    Hogs {
        k: u64,
        rounds: u64,
        len: u64,
    },
    /// The program itself does so.
    Hog(u64),
    /// Uses one page of every 2 MiB: most of the memory goes to page tables.
    Sparse(u64),
    Bomb,
    Tree {
        width: u64,
        depth: u64,
    },
    /// A child with this many bytes, and more each time, starts others until
    /// there is no room, 5 times.
    Fat(u64),
    Fuzz {
        count: u64,
        seed: u64,
    },
    /// Children send the file server messages that are none, while another one
    /// uses a file.
    Flood {
        k: u64,
        count: u64,
        name: String,
        seed: u64,
    },
    /// A child asks the file server and never listens.
    Deaf {
        k: u64,
        name: String,
        seed: u64,
    },
    /// Computes and calls with this number in `sp`.
    Stack(u64),
    Hoard {
        k: u64,
        name: String,
    },
}

impl Hostile {
    fn story(&self) -> String {
        match self {
            Hostile::Hogs { k, rounds, len } => format!("maps {len} bytes; {rounds} times {k} children then use page after page of them, until the kernel ends them with signal 9"),
            Hostile::Hog(len) => format!("maps {len} bytes and uses page after page, until the kernel ends it with signal 9"),
            Hostile::Sparse(len) => format!("a child maps {len} bytes again and again and uses one page of every 2 MiB, until it gets an error or is ended"),
            Hostile::Bomb => "starts up to 200 children that sleep, until `clone` gives an error (-11 or -12), and waits for all".into(),
            Hostile::Tree { width, depth } => format!("starts a tree of programs, {width} from each, {depth} levels deep; a `clone` may give an error"),
            Hostile::Fat(len) => format!("a child uses {len} bytes; five times it uses a quarter more, starts up to 8 children of its own, until `clone` gives -11 or -12, and waits for them"),
            Hostile::Fuzz { count, .. } => format!("a child closes all its files and makes {count} calls with senseless arguments"),
            Hostile::Flood { k, count, name, .. } => format!("{k} children each `send` the file server {count} messages that are none, while another one writes and reads {name}"),
            Hostile::Deaf { k, name, .. } => format!("{k} children each `send` the file server a read request and then sleep 3 s without listening; meanwhile another one writes and reads {name}, and must be done first"),
            Hostile::Stack(sp) => format!("computes and calls with sp = {sp:#x}"),
            Hostile::Hoard { k, name } => format!("{k} children each open {name} until they get an error, and end without closing"),
        }
    }

    fn code(&self) -> String {
        match self {
            Hostile::Hogs { k, rounds, len } => format!("hogs(&mut o, {k}, {rounds}, {len});"),
            Hostile::Hog(len) => format!("o.s(b\"now\").end(); hog({len});"),
            Hostile::Sparse(len) => format!("sparse_hog(&mut o, {len});"),
            Hostile::Bomb => "bomb(&mut o);".into(),
            Hostile::Tree { width, depth } => format!("bush(&mut o, {width}, {depth});"),
            Hostile::Fat(len) => format!("fat(&mut o, {len});"),
            Hostile::Fuzz { count, seed } => format!("fuzz(&mut o, {count}, {seed});"),
            Hostile::Flood {
                k,
                count,
                name,
                seed,
            } => format!("flood(&mut o, {k}, {count}, b\"{name}\\0\", {seed});"),
            Hostile::Deaf { k, name, seed } => {
                format!("deaf(&mut o, {k}, b\"{name}\\0\", {seed});")
            }
            Hostile::Stack(sp) => format!("odd_stack(&mut o, {sp});"),
            Hostile::Hoard { k, name } => format!("hoard(&mut o, {k}, b\"{name}\\0\");"),
        }
    }
}

/// The calls of ticket 14 that must give an error, as `bad_sectors` numbers them.
pub const BAD_SECTORS: [&str; 13] = [
    "a read of 0 sectors",
    "a read of 8 sectors",
    "a read of 2 from the last sector",
    "a read of sector 2^63",
    "message 99 to the disk",
    "a write behind the last sector",
    "find(9)",
    "find(2)",
    "device(1)",
    "dma(4096, ...)",
    "interrupt(1)",
    "provide(3)",
    "a write of 2 sectors with the bytes of one",
];

impl Blocks {
    fn story(&self) -> String {
        match self {
            Blocks::Requests(list) => {
                let one = |r: &(bool, u64, u64, u64)| {
                    let what = if r.0 { "writes" } else { "reads" };
                    format!("{what} {} from sector {}", r.2, r.1)
                };
                let all: Vec<String> = list.iter().map(one).collect();
                format!(
                    "{} (each: what the disk answers, and a hash of what was read)",
                    all.join(", ")
                )
            }
            Blocks::Copy { from, to, n, piece } => {
                format!("copies {n} sectors from {from} to {to}, {piece} at a time")
            }
            Blocks::Crowd { k, each, at, .. } => format!(
                "{k} children at the same time each write and read back {each} times in 16 sectors of their own, from sector {at} on"
            ),
            Blocks::Leavers { k, reads, at } => format!(
                "one child reads sectors {at} and {} {reads} times; {k} others sleep 1 to {k} ms and end meanwhile",
                at + 1
            ),
            Blocks::Bad { kinds, .. } => {
                let all: Vec<&str> = kinds.iter().map(|k| BAD_SECTORS[*k as usize]).collect();
                format!("tries {}; then asks for the size and reads the last sector", all.join(", "))
            }
        }
    }

    fn code(&self) -> String {
        match self {
            Blocks::Requests(list) => format!("requested(&mut o, &{list:?});"),
            Blocks::Copy { from, to, n, piece } => {
                format!("copied(&mut o, {from}, {to}, {n}, {piece});")
            }
            Blocks::Crowd { k, each, at, v } => format!("crowd(&mut o, {k}, {each}, {at}, {v});"),
            Blocks::Leavers { k, reads, at } => format!("leavers(&mut o, {k}, {reads}, {at});"),
            Blocks::Bad { kinds, last } => format!("bad_sectors(&mut o, &{kinds:?}, {last});"),
        }
    }
}

/// The calls of ticket 8 that must give an error, as `wrongs` numbers them.
pub const WRONG_CALLS: [&str; 13] = [
    "send(999999, ...)",
    "call(999999, ...)",
    "receive(999999, ...)",
    "send to itself",
    "call to itself",
    "receive from itself",
    "send(p) of 4097 bytes",
    "call(p) of 5000 bytes",
    "send(p) of 2^40 bytes",
    "send(p) from address 0x40000000",
    "call(p) from address 0x80200000",
    "call(p) with its answer to 0x40000000",
    "receive(-1) into address 8",
];

/// The calls of ticket 11 that send the console nothing, as `bad_writes`
/// numbers them.
pub const BAD_WRITES: [&str; 6] = [
    "write(3, ..., 8)",
    "write(1, 0x40000000, 8)",
    "write(2, its own data, 2^20), which runs off its end",
    "write(1, ..., 0)",
    "provide(1) while the console lives",
    "provide(77)",
];

/// One thing a program does; each prints one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Say(String),
    /// Twelve values kept in registers through a long loop.
    Mix {
        rounds: u64,
        seed: u64,
    },
    /// Every register but `sp` holds a value of its own through a call and
    /// `rounds` turns of a loop. A compiled loop need not use them all.
    Registers {
        rounds: u64,
        seed: u64,
    },
    /// Recursion with 256-byte frames.
    Deep {
        levels: u64,
        seed: u64,
    },
    /// Counts the bytes that are not zero in fresh zero-filled memory, then
    /// dirties them.
    Zero,
    /// Data that starts with values.
    Words(u64, u64),
    /// The monotonic clock goes forward.
    Clock,
    Write {
        fd: u64,
        ptr: Ptr,
        len: u64,
    },
    ClockGettime {
        clock: u64,
        ptr: Ptr,
    },
    Unknown(u64),
    Access(Wrong),
    /// Ticket 5: sleeps, and checks that it did not wake early.
    Nap(u64),
    Yield(u64),
    /// `clock_nanosleep` with these seconds and nanoseconds, or this address.
    BadNap(i64, i64),
    BadNapAt(u64),
    /// Ticket 6: starts one child, which does these steps, and waits for it.
    Child(Vec<Step>),
    /// Starts one child per entry (rounds, seed). Each computes and ends with
    /// a code of its own. The parent waits for them in `order`, or for any.
    Family {
        jobs: Vec<(u64, u64)>,
        order: Option<Vec<usize>>,
    },
    Tree {
        depth: u64,
        seed: u64,
    },
    /// Starts and awaits this many children, one after the other.
    Many(u64),
    /// Asks once without waiting while the child still computes.
    Poll {
        rounds: u64,
    },
    NoChild(i64),
    Ids,
    /// Ticket 7.
    Map {
        slot: u64,
        len: u64,
        prot: u64,
    },
    Fill {
        slot: u64,
        at: u64,
        len: u64,
        seed: u64,
    },
    Sum {
        slot: u64,
        at: u64,
        len: u64,
    },
    Unmap {
        slot: u64,
        at: u64,
        len: u64,
    },
    Protect {
        slot: u64,
        at: u64,
        len: u64,
        prot: u64,
    },
    /// Touches a page it may not touch; ends the program.
    Reach {
        slot: u64,
        at: u64,
        write: bool,
    },
    MapBad(u64),
    Churn {
        len: u64,
        times: u64,
    },
    Sparse {
        len: u64,
        touches: u64,
        seed: u64,
    },
    /// Ticket 9: an area that this program's children share.
    Share {
        slot: u64,
        len: u64,
    },
    Relay {
        rounds: u64,
        seed: u64,
    },
    ChurnShared {
        len: u64,
        times: u64,
    },
    /// Tickets 8, 10 and 11 (`lab/messages.rs`).
    Message(Message),
    Blocks(Blocks),
    /// Ticket 15: opens each of these files, and says what is in it.
    Look(Vec<String>),
    /// Ticket 16: removes these files, whatever is there.
    Clear(Vec<String>),
    /// Linux's program says how these files are now; the kernel's says nothing.
    State(Vec<String>),
    /// Ticket 17: ends servers: (2 files or 3 disk, microseconds before).
    Strikes(Vec<(u64, u64)>),
    /// Children that each write and read a file of their own, while the program
    /// ends servers.
    Storm {
        names: Vec<String>,
        each: u64,
        list: Vec<(u64, u64)>,
        seed: u64,
    },
    /// Ends a child that is busy with one of `VICTIMS`, after `us` microseconds.
    Slay {
        kind: u64,
        us: u64,
        name: String,
    },
    BadKills(Vec<u64>),
    /// Kills this many children at once after their start; each has five open files.
    Cull {
        times: u64,
        name: String,
    },
    /// Ends itself.
    Fall,
    Hostile(Hostile),
    /// Ticket 19: `k` children go on only when all of them have come, `rounds`
    /// times, without a call.
    Meet {
        k: u64,
        rounds: u64,
        seed: u64,
    },
    /// Ticket 20: parts of pictures, wrong requests and what must not be seen yet.
    Patterns {
        frames: u64,
        keys: String,
        seed: u64,
    },
    /// A new level for the game, in a file.
    Level {
        name: String,
        seed: u64,
    },
    /// The 3D game: one picture before each key; `k` children help to draw.
    Game {
        name: String,
        keys: String,
        k: u64,
        seed: u64,
        timed: bool,
    },
    /// `k` children count together under a lock of their own.
    Counter {
        k: u64,
        each: u64,
        seed: u64,
    },
    /// Uses every page of its data and bss, and 180 KiB of stack.
    Touch,
    /// Tickets 21 and later (`hard.rs`).
    Hard(super::hard::Hard),
    /// Ticket 12: one call on the open file in `slot`.
    Open {
        slot: u64,
        name: String,
        flags: u64,
    },
    Shut(u64),
    Put {
        slot: u64,
        at: u64,
        len: u64,
        seed: u64,
    },
    Get {
        slot: u64,
        at: u64,
        len: u64,
    },
    Seek {
        slot: u64,
        by: i64,
        whence: u64,
    },
    Remove(String),
    /// One of `BAD_FILES`, on the open file in `slot`.
    BadFile {
        kind: u64,
        slot: u64,
    },
    Appenders {
        name: String,
        k: u64,
        each: u64,
        len: u64,
        seed: u64,
    },
    Holes {
        name: String,
        times: u64,
        seed: u64,
    },
    Few {
        name: String,
        count: u64,
        seed: u64,
    },
    /// Ticket 13: a pipe; its two ends are the open files `slot` and `slot + 1`.
    Pipe(u64),
    /// A second number for `from`: `number`, or the one that `slot` has now.
    Dup {
        from: u64,
        slot: u64,
        number: Option<u64>,
    },
    /// One of `BAD_PIPES`, on the open file in `slot`.
    BadPipe {
        kind: u64,
        slot: u64,
    },
    Flow(Flow),
    /// `exit` or `exit_group` with the whole argument.
    Exit {
        group: bool,
        code: u64,
    },
}

/// Calls of ticket 7 that must give an error: in words, and as code.
pub const BAD_MAPS: [(&str, &str); 9] = [
    (
        "mmap of 0 bytes, and prints the result",
        "sys6(222, [0, 0, 3, 0x22, usize::MAX, 0])",
    ),
    (
        "mmap of 2^40 bytes, and prints the result",
        "sys6(222, [0, 1 << 40, 3, 0x22, usize::MAX, 0])",
    ),
    (
        "mmap of 2^62 bytes, and prints the result",
        "sys6(222, [0, 1 << 62, 3, 0x22, usize::MAX, 0])",
    ),
    (
        "munmap from an address that is no multiple of 4096, and prints the result",
        "sys(215, data() / 4096 * 4096 + 8, 4096, 0)",
    ),
    (
        "munmap of 0 bytes, and prints the result",
        "sys(215, data() / 4096 * 4096, 0, 0)",
    ),
    (
        "mprotect from an address that is no multiple of 4096, and prints the result",
        "sys(226, data() / 4096 * 4096 + 1, 4096, 3)",
    ),
    (
        "mprotect of memory nobody asked for (address 0x3000000000), and prints the result",
        "sys(226, 0x30_0000_0000, 4096, 3)",
    ),
    (
        "munmap of memory nobody asked for (address 0x3000000000), and prints the result",
        "sys(215, 0x30_0000_0000, 8192, 0)",
    ),
    (
        "mprotect of 0 bytes, and prints the result",
        "sys(226, data() / 4096 * 4096, 0, 3)",
    ),
];

/// Calls of ticket 12 that must give an error: in words, and as code. `#` is
/// the number of an open file.
pub const BAD_FILES: [(&str, &str); 10] = [
    (
        "openat of a name at 0x40000000",
        "sys6(56, [-100isize as usize, 0x4000_0000, 0x42, 0o644, 0, 0])",
    ),
    ("close(33)", "sys(57, 33, 0, 0)"),
    ("read(33, ..., 8)", "sys(63, 33, big(0), 8)"),
    ("write(33, ..., 8)", "sys(64, 33, big(0), 8)"),
    ("lseek(33, 0, 1)", "sys(62, 33, 0, 1)"),
    ("lseek(1, 0, 1)", "sys(62, 1, 0, 1)"),
    ("lseek with whence 7", "sys(62, #, 0, 7)"),
    ("lseek to position -1", "sys(62, #, -1isize as usize, 0)"),
    (
        "write from address 0x40000000",
        "{ let r = sys(64, #, big(0), 0); if r < 0 { r } else { sys(64, #, 0x4000_0000, 10) } }",
    ),
    (
        "read into address 8",
        "{ let r = sys(63, #, big(0), 0); if r < 0 { r } else { sys(63, #, 8, 10) } }",
    ),
];

/// Ticket 17: what a child does when `kill` ends it (`slay` in `lab/messages.rs`).
pub const VICTIMS: [&str; 9] = [
    "computes",
    "sleeps",
    "calls sched_yield again and again",
    "opens and reads a file again and again",
    "waits for a child of its own",
    "has ended with exit(7)",
    "waits in receive(-1)",
    "waits in a call to its parent",
    "waits in a send to its parent",
];

/// Ticket 17: calls of `kill` that end nobody.
pub const BAD_KILLS: [(&str, &str); 4] = [
    ("kill(999999, 9)", "sys(129, 999_999, 9, 0)"),
    ("kill(999999, 0)", "sys(129, 999_999, 0, 0)"),
    (
        "kill(its own number, 0)",
        "sys(129, sys(172, 0, 0, 0) as usize, 0, 0)",
    ),
    (
        "kill(its own number, 65)",
        "sys(129, sys(172, 0, 0, 0) as usize, 65, 0)",
    ),
];

/// What the open file of a `BAD_PIPES` call must be.
pub enum Needs {
    Nothing,
    Any,
    Read,
    Write,
    /// An end to read from, with bytes in the pipe.
    Data,
    /// An end to write to, with room and a reader.
    Room,
}

/// Calls of ticket 13 that must give an error, like `BAD_FILES`. `pipe2` with a
/// bad address is not here: qemu-riscv64 then leaves the two numbers in use,
/// which Linux does not.
pub const BAD_PIPES: [(&str, &str, Needs); 10] = [
    ("close(50)", "sys(57, 50, 0, 0)", Needs::Nothing),
    (
        "write(50, ..., 8)",
        "sys(64, 50, big(0), 8)",
        Needs::Nothing,
    ),
    ("dup3(50, 51, 0)", "sys(24, 50, 51, 0)", Needs::Nothing),
    (
        "dup3 with the same number twice",
        "sys(24, #, #, 0)",
        Needs::Any,
    ),
    ("lseek(..., 0, 1)", "sys(62, #, 0, 1)", Needs::Any),
    ("write(..., 8)", "sys(64, #, big(0), 8)", Needs::Read),
    ("read(..., 8)", "sys(63, #, big(0), 8)", Needs::Write),
    ("read(..., 0)", "sys(63, #, big(0), 0)", Needs::Read),
    ("read into address 8", "sys(63, #, 8, 10)", Needs::Data),
    (
        "write from address 0x40000000",
        "sys(64, #, 0x4000_0000, 10)",
        Needs::Room,
    ),
];

/// Ticket 13: programs joined by pipes (the functions of `lab/prelude.rs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Flow {
    Stream {
        total: u64,
        v: u64,
        wp: u64,
        rp: u64,
        up: bool,
        late: u64,
    },
    Records {
        k: u64,
        each: u64,
        len: u64,
        v: u64,
    },
    Ends {
        naps: Vec<u64>,
        how: u64,
    },
    Broken {
        total: u64,
        take: u64,
        v: u64,
    },
    Sieve {
        max: u64,
    },
    Redirect {
        len: u64,
        v: u64,
    },
    Churn {
        times: u64,
        v: u64,
    },
}

impl Flow {
    fn story(&self) -> String {
        match self {
            Flow::Stream { total, wp, rp, up, late, .. } => format!(
                "{} {total} bytes through a pipe, {wp} a write and up to {rp} a read{}",
                if *up { "gets from a child" } else { "sends a child" },
                ["", "; the reader starts 30 ms late", "; the writer starts 30 ms late"][*late as usize]
            ),
            Flow::Records { k, each, len, .. } => format!("{k} children each write {each} records of {len} bytes into one pipe at the same time"),
            Flow::Ends { naps, how } => format!(
                "children hold a pipe open, write one letter {naps:?} ms after the start and end by {}; prints the letters and the last read's result",
                ["exit(5)", "a bad access"][*how as usize]
            ),
            Flow::Broken { total, take, .. } => format!("a child writes {total} bytes at once; the program reads {take} of them and closes the pipe"),
            Flow::Sieve { max } => format!("finds the primes up to {max} with a chain of programs, one for each prime"),
            Flow::Redirect { len, .. } => format!("a child gets pipes as its 0 and 1, reads {len} bytes at 0 and prints a line; the program prints what came"),
            Flow::Churn { times, .. } => format!("{times} pipes, one after the other; a child leaves every eighth open when it ends"),
        }
    }

    fn code(&self) -> String {
        match self {
            Flow::Stream {
                total,
                v,
                wp,
                rp,
                up,
                late,
            } => format!("stream(&mut o, {total}, {v}, {wp}, {rp}, {up}, {late})"),
            Flow::Records { k, each, len, v } => {
                format!("records(&mut o, {k}, {each}, {len}, {v})")
            }
            Flow::Ends { naps, how } => format!("ends(&mut o, &{naps:?}, {how})"),
            Flow::Broken { total, take, v } => format!("broken(&mut o, {total}, {take}, {v})"),
            Flow::Sieve { max } => format!("sieve(&mut o, {max})"),
            Flow::Redirect { len, v } => format!("redirect(&mut o, me, {len}, {v})"),
            Flow::Churn { times, v } => {
                format!("o.s(b\"pipes \").d(many_pipes({times}, {v}) as isize)")
            }
        }
    }
}

/// Names as a program's C strings.
fn strings(names: &[String]) -> String {
    let all: Vec<String> = names.iter().map(|n| format!("b\"{n}\\0\"")).collect();
    all.join(", ")
}

/// A list of strikes in words.
fn strikes_say(list: &[(u64, u64)]) -> String {
    let n = |who| list.iter().filter(|s| s.0 == who).count();
    format!(
        "`files` {} times and `disk` {} times (find, a sleep of 0 to 6 ms, kill)",
        n(2),
        n(3)
    )
}

/// `openat`'s flags in words.
fn flags_say(flags: u64) -> String {
    let mut out = ["for reading", "for writing", "for both"][(flags & 3) as usize].to_string();
    for (bit, word) in [
        (0x40, "make it"),
        (0x80, "only if it is new"),
        (0x200, "empty it"),
        (0x400, "write at the end"),
    ] {
        if flags & bit != 0 {
            out.push_str(&format!(", {word}"));
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub name: String,
    pub steps: Vec<Step>,
    pub source: String,
}

impl Program {
    pub fn new(name: String, steps: Vec<Step>, rng: &mut Rng) -> Self {
        let source = source(&steps, rng);
        Self {
            name,
            steps,
            source,
        }
    }

    /// The keys to press, one after each picture that it shows.
    pub fn keys(&self) -> Option<&str> {
        self.steps.iter().find_map(|s| match s {
            Step::Patterns { keys, .. } | Step::Game { keys, .. } => Some(keys.as_str()),
            _ => None,
        })
    }

    /// What the program does, in words the model can act on.
    pub fn story(&self) -> String {
        let told = self.steps.iter().filter(|s| !matches!(s, Step::State(_)));
        let parts: Vec<String> = told.map(Step::story).collect();
        format!("{}: {}", self.name, parts.join("; "))
    }
}

impl Step {
    /// The least time the step takes, in ms of the machine's time (one
    /// instruction is one nanosecond). A round of `mix` has twelve operations
    /// on values that depend on each other, a compare and a jump.
    pub fn at_least(&self) -> f64 {
        match self {
            Step::Nap(ms) => *ms as f64,
            Step::Mix { rounds, .. } => *rounds as f64 * 14e-6,
            Step::Registers { rounds, .. } => *rounds as f64 * 2e-6,
            _ => 0.0,
        }
    }

    fn story(&self) -> String {
        let ptr = |p: &Ptr| match p {
            Ptr::Data => "its own data".to_string(),
            Ptr::At(a) => format!("{a:#x}"),
        };
        match self {
            Step::Hard(h) => h.story(),
            Step::Say(t) => format!("prints {} bytes", t.len()),
            Step::Mix { rounds, .. } => {
                format!("computes in 12 registers for {rounds} rounds and prints the result")
            }
            Step::Registers { rounds, .. } => format!(
                "fills every register but sp, loops {rounds} times, calls write(1, its own data, 0), and prints a hash of all registers"
            ),
            Step::Deep { levels, .. } => format!("recurses {levels} levels (about 300 bytes each)"),
            Step::Zero => {
                "counts the non-zero bytes of its .bss (0 the first time) and fills it".into()
            }
            Step::Words(..) => "reads and changes its .data".into(),
            Step::Clock => "reads clock 1 twice (call 113); it must move forward".into(),
            Step::Write { fd, ptr: p, len } => {
                format!("write({fd}, {}, {len}) and prints the result", ptr(p))
            }
            Step::ClockGettime { clock, ptr: p } => {
                format!("clock_gettime({clock}, {}) and prints the result", ptr(p))
            }
            Step::Unknown(n) => format!("call number {n} and prints the result"),
            Step::Access(w) => match w {
                Wrong::Load(a) => format!("loads from {a:#x}"),
                Wrong::Store(a) => format!("stores to {a:#x}"),
                Wrong::Jump(a) => format!("jumps to {a:#x}"),
                Wrong::StoreText => "stores into its own code".into(),
                Wrong::RunData => "jumps into its own data".into(),
                Wrong::Illegal => "runs an illegal instruction".into(),
                Wrong::KernelRegister => "reads sstatus".into(),
                Wrong::Break => "runs ebreak".into(),
                Wrong::StackOverflow => "recurses without end".into(),
            },
            Step::Nap(ms) => format!("sleeps {ms} ms (call 115)"),
            Step::Yield(n) => format!("calls sched_yield {n} times"),
            Step::BadNap(s, n) => format!("clock_nanosleep(1, 0, ...) of {s} s and {n} ns, and prints the result"),
            Step::BadNapAt(a) => format!("clock_nanosleep(1, 0, {a:#x}, 0) and prints the result"),
            Step::Child(steps) => {
                let parts: Vec<String> = steps.iter().map(Step::story).collect();
                format!("starts a child that ({}), and waits for it", parts.join("; "))
            }
            Step::Family { jobs, order } => format!(
                "starts {} children that compute, and waits for {}",
                jobs.len(),
                if order.is_some() { "each by its number" } else { "any child until none is left" }
            ),
            Step::Tree { depth, .. } => format!("starts a tree of programs {depth} levels deep"),
            Step::Many(n) => format!("starts {n} children one after the other and waits for each"),
            Step::Poll { .. } => {
                "starts a child that computes, asks for it with WNOHANG (0), then waits".into()
            }
            Step::NoChild(p) => format!("wait4({p}) without a child, and prints the result"),
            Step::Ids => "compares getpid, getppid and the result of clone".into(),
            Step::Map { slot, len, prot } => format!("maps {len} bytes as area {slot} with protection {prot}, and counts the bytes that are not zero"),
            Step::Fill { slot, at, len, .. } => format!("fills {len} bytes from offset {at} of area {slot}"),
            Step::Sum { slot, at, len } => format!("reads {len} bytes from offset {at} of area {slot}"),
            Step::Unmap { slot, at, len } => format!("munmap of {len} bytes from offset {at} of area {slot}"),
            Step::Protect { slot, at, len, prot } => format!("mprotect of {len} bytes from offset {at} of area {slot} to {prot}"),
            Step::Reach { slot, at, write } => format!("{} offset {at} of area {slot}, which it must not", if *write { "stores to" } else { "loads from" }),
            Step::MapBad(n) => BAD_MAPS[*n as usize].0.into(),
            Step::Churn { len, times } => format!("{times} times: maps {len} bytes, uses every page, gives them back"),
            Step::Share { slot, len } => format!("maps {len} bytes as shared area {slot}, and counts the bytes that are not zero"),
            Step::Relay { rounds, .. } => format!("counts to {rounds} in turn with a child through a shared page"),
            Step::ChurnShared { len, times } => format!("{times} times: shares {len} bytes with a child that writes every page, reads them, gives them back"),
            Step::Message(m) => m.story(),
            Step::Blocks(b) => b.story(),
            Step::Clear(names) => format!("removes {}, those that are there", names.join(", ")),
            Step::State(_) => String::new(),
            Step::Hostile(h) => h.story(),
            Step::Meet { k, rounds, .. } => format!("{k} children meet {rounds} times in shared memory: each waits for all others in a loop, without a call"),
            Step::Patterns { frames, .. } => format!("finds the screen (504 with 4), sets all colours and pixels, then {frames} times: changes some of both, waits for a key before it asks to show them, and sends a request that is wrong"),
            Step::Level { name, .. } => format!("writes a level of 7,496 bytes to the file {name}"),
            Step::Game { name, keys, k, .. } => format!("plays the 3D game with the level in the file {name}: {k} children help to draw into shared memory and hear of each picture through a pipe; it shows {} pictures and reads a key after each (the keys: {keys})", keys.len()),
            Step::Counter { k, each, .. } => format!("{k} children each add {each} times to numbers in shared memory, behind a lock made of lr.d and sc.d"),
            Step::Touch => "uses every page of its data and 180 KiB of its stack".into(),
            Step::Strikes(list) => format!("ends {}", strikes_say(list)),
            Step::Storm { names, each, list, .. } => format!(
                "starts {} children that each write and read back {each} times up to 6000 bytes in a file of their own ({}), and meanwhile ends {}",
                names.len(), names.join(", "), strikes_say(list)
            ),
            Step::Slay { kind, us, name } => format!(
                "starts a child that {}{}, and after {us} us kills it, with kill(p, 0) before and after",
                VICTIMS[*kind as usize],
                if *kind == 3 { format!(" ({name})") } else { String::new() }
            ),
            Step::BadKills(kinds) => {
                let all: Vec<&str> = kinds.iter().map(|k| BAD_KILLS[*k as usize].0).collect();
                format!("tries {}", all.join(", "))
            }
            Step::Cull { times, name } => format!("{times} times: opens {name} five times, starts a child that sleeps, kills it at once, waits for it and closes the five"),
            Step::Fall => "kills itself with kill(its own number, 9)".into(),
            Step::Look(names) => format!("opens {} and prints the size and a hash of each, or the error", names.join(", ")),
            Step::Open { slot, name, flags } => format!("opens {name} as file {slot} ({})", flags_say(*flags)),
            Step::Shut(slot) => format!("closes file {slot}"),
            Step::Put { slot, len, .. } => format!("writes {len} bytes to file {slot}"),
            Step::Get { slot, len, .. } => format!("reads up to {len} bytes of file {slot} (result, and a hash of the buffer)"),
            Step::Seek { slot, by, whence } => format!("lseek(file {slot}, {by}, {whence})"),
            Step::Remove(name) => format!("removes {name}"),
            Step::BadFile { kind, slot } => format!("{} (file {slot}) and prints the result", BAD_FILES[*kind as usize].0),
            Step::Appenders { name, k, each, len, .. } => format!("starts {k} children that each write {each} records of {len} bytes to the end of {name}, then reads them and removes the file"),
            Step::Holes { name, times, .. } => format!("{times} times: makes {name} with 8 bytes behind position 1000000, reads zeros in the hole, removes it"),
            Step::Pipe(slot) => format!("makes a pipe: file {slot} to read, file {} to write; prints both numbers", slot + 1),
            Step::Dup { from, slot, number } => match number {
                Some(n) => format!("dup3(file {from}, {n}, 0), now also file {slot}"),
                None => format!("dup3(file {from}, the number of file {slot}, 0)"),
            },
            Step::BadPipe { kind, slot } => {
                let (say, _, needs) = &BAD_PIPES[*kind as usize];
                match needs {
                    Needs::Nothing => format!("{say} and prints the result"),
                    _ => format!("{say} on file {slot} and prints the result"),
                }
            }
            Step::Flow(f) => f.story(),
            Step::Few { name, count, .. } => format!("makes {count} small files {name}00, {name}01, ..., reads and removes them"),
            Step::Sparse { len, touches, .. } => format!("maps {len} bytes, uses {touches} pages of them and one more through clock_gettime, and gives them back"),
            Step::Exit { group, code } => format!(
                "calls {}({code})",
                if *group { "exit_group" } else { "exit" }
            ),
        }
    }

    fn code(&self) -> String {
        let ptr = |p: &Ptr| match p {
            Ptr::Data => "data()".to_string(),
            Ptr::At(a) => format!("{a}usize"),
        };
        let gives = |what: String| format!("let r = {what}; o.s(b\"gives \").d(r).end();");
        let result = |what: String| format!("let r = {what}; o.s(b\" gives \").d(r).end();");
        let line = match self {
            Step::Say(t) => format!("o.s(b\"{t}\").end();"),
            Step::Mix { rounds, seed } => {
                format!("o.s(b\"mix \").d(mix({rounds}, {seed}) as isize).end();")
            }
            Step::Deep { levels, seed } => {
                format!("o.s(b\"deep \").d(deep({levels}, {seed}) as isize).end();")
            }
            Step::Registers { rounds, seed } => {
                format!("o.s(b\"registers \").d(kept({seed}, {rounds}) as isize).end();")
            }
            Step::Zero => "o.s(b\"not zero \").d(zero() as isize).end();".into(),
            Step::Words(a, b) => format!("o.s(b\"word \").d(word({a}, {b}) as isize).end();"),
            Step::Clock => {
                "let a = clock(); black_box(mix(200_000, 1)); let b = clock(); o.s(if b > a { b\"the clock moves\" } else { b\"the clock stands\" }).end();".into()
            }
            Step::Write { fd, ptr: p, len } => {
                result(format!("sys(64, {fd}usize, {}, {len}usize)", ptr(p)))
            }
            Step::ClockGettime { clock, ptr: p } => {
                result(format!("sys(113, {clock}usize, {}, 0)", ptr(p)))
            }
            Step::Unknown(n) => result(format!("sys({n}usize, 1, data(), 4)")),
            Step::Access(w) => {
                let act = match w {
                    Wrong::Load(a) => format!("({a}usize as *const u8).read_volatile();"),
                    Wrong::Store(a) => format!("({a}usize as *mut u8).write_volatile(1);"),
                    Wrong::Jump(a) => format!("asm!(\"jalr {{}}\", in(reg) {a}usize);"),
                    Wrong::StoreText => "(umain as usize as *mut u8).write_volatile(1);".into(),
                    Wrong::RunData => "asm!(\"jalr {}\", in(reg) data());".into(),
                    Wrong::Illegal => "asm!(\"unimp\");".into(),
                    Wrong::KernelRegister => {
                        "let x: usize; asm!(\"csrr {}, sstatus\", out(reg) x); black_box(x);".into()
                    }
                    Wrong::Break => "asm!(\"ebreak\");".into(),
                    Wrong::StackOverflow => "black_box(deep(1 << 40, 1));".into(),
                };
                format!("o.s(b\"now\").end(); unsafe {{ {act} }} o.start(me); o.s(b\"still here\").end();")
            }
            Step::Nap(ms) => format!(
                "let a = clock(); let r = nap({}, {}); let b = clock(); o.s(if r == 0 && b >= a + {ms}_000_000 {{ b\"slept \" }} else {{ b\"woke too early from \" }}).d({ms}).end();",
                ms / 1000,
                ms % 1000 * 1_000_000
            ),
            Step::Yield(n) => result(format!("(0..{n}).map(|_| sys(124, 0, 0, 0)).sum::<isize>()")),
            Step::BadNap(s, n) => result(format!("nap({s}, {n})")),
            Step::BadNapAt(a) => result(format!("sys6(115, [1, 0, {a}, 0, 0, 0])")),
            Step::Child(steps) => {
                let inner: String = steps.iter().map(Step::code).collect();
                format!("let p = fork(); if p == 0 {{\n{inner}    sys(93, 99, 0, 0); }} let (w, s) = wait(p, 0); o.start(me); o.s(if w == p {{ b\"child \" }} else {{ b\"wrong child \" }}); ended(&mut o, s); o.end();")
            }
            Step::Family { jobs, order } => {
                let n = jobs.len();
                let list: Vec<String> = jobs.iter().map(|j| format!("({}usize, {}usize)", j.0, j.1)).collect();
                let start = format!(
                    "let jobs = black_box([{}]); let mut pids = [0isize; {n}]; for i in 0..{n} {{ mark(jobs[i].1 >> 9); let p = fork(); if p == 0 {{ let v = mix(jobs[i].0, jobs[i].1) ^ marked() ^ i; sys(93, v & 255, 0, 0); }} pids[i] = p; }} mark(77);",
                    list.join(", ")
                );
                let end = match order {
                    Some(order) => format!(
                        "o.s(b\"children\"); for i in {order:?} {{ let (w, s) = wait(pids[i as usize], 0); o.s(if w == pids[i as usize] {{ b\" \" }} else {{ b\" wrong \" }}); ended(&mut o, s); }} o.end();"
                    ),
                    None => format!(
                        "let (mut known, mut codes) = (0, 0); for _ in 0..{n} {{ let (w, s) = wait(-1, 0); for q in pids.iter_mut() {{ if w > 0 && *q == w {{ *q = 0; known += 1; codes += s >> 8 & 255 }} }} }} let (w, _) = wait(-1, 0); o.s(b\"any \").d(known).s(b\" codes \").d(codes as isize).s(b\" then \").d(w).end();"
                    ),
                };
                format!("{start} {end}")
            }
            Step::Tree { depth, seed } => {
                format!("o.s(b\"tree \").d(tree({depth}, {seed}) as isize).end();")
            }
            Step::Many(n) => format!(
                "let mut t = 0; for i in 0..{n}usize {{ let p = fork(); if p == 0 {{ sys(93, i * 7 & 255, 0, 0); }} let (w, s) = wait(p, 0); if w != p {{ t += 100_000 }} t += s >> 8 & 255 }} o.s(b\"many \").d(t as isize).end();"
            ),
            Step::Poll { rounds } => format!(
                "let p = fork(); if p == 0 {{ let v = mix({rounds}, 3); sys(93, v & 255, 0, 0); }} let (a, _) = wait(p, 1); let (b, s) = wait(p, 0); o.s(b\"poll \").d(a).s(if b == p {{ b\" then \" }} else {{ b\" wrong \" }}); ended(&mut o, s); o.end();"
            ),
            Step::NoChild(p) => result(format!("wait({p}, 0).0")),
            Step::Ids => "let a = sys(172, 0, 0, 0); let p = fork(); if p == 0 { let (b, c) = (sys(172, 0, 0, 0), sys(173, 0, 0, 0)); sys(93, 1 + (b > 0 && b != a) as usize + 2 * (c == a) as usize, 0, 0); } let (w, s) = wait(p, 0); o.s(b\"numbers \").d((a > 0 && p > 0 && p != a && w == p) as isize).s(b\" \"); ended(&mut o, s); o.end();".into(),
            Step::Map { slot, len, prot } => {
                let count = if prot & 1 == 1 { format!("dirty(at({slot}, 0), {len})") } else { "0".into() };
                format!("let r = map({slot}, {len}, {prot}); o.s(b\"map \").d(r); let n = if r == 0 {{ {count} }} else {{ 0 }}; o.s(b\" not zero \").d(n as isize).end();")
            }
            Step::Fill { slot, at, len, seed } => format!("fill(at({slot}, {at}), {len}, {seed}); o.s(b\"fill\").end();"),
            Step::Sum { slot, at, len } => format!("o.s(b\"sum \").d(sum(at({slot}, {at}), {len}) as isize).end();"),
            Step::Unmap { slot, at, len } => result(format!("unmap({slot}, {at}, {len})")),
            Step::Protect { slot, at, len, prot } => result(format!("protect({slot}, {at}, {len}, {prot})")),
            Step::Reach { slot, at, write } => {
                let act = if *write { "(q as *mut u8).write_volatile(1)" } else { "black_box((q as *const u8).read_volatile())" };
                format!("let q = at({slot}, {at}); o.s(b\"now\").end(); unsafe {{ {act}; }} o.start(me); o.s(b\"still here\").end();")
            }
            Step::MapBad(n) => result(BAD_MAPS[*n as usize].1.into()),
            Step::Churn { len, times } => format!("o.s(b\"churn \").d(churn({len}, {times}) as isize).end();"),
            Step::Sparse { len, touches, seed } => format!("o.s(b\"sparse \").d(sparse({len}, {touches}, {seed})).end();"),
            Step::Share { slot, len } => format!("let r = map_as({slot}, {len}, 3, 0x21); o.s(b\"share \").d(r); let n = if r == 0 {{ dirty(at({slot}, 0), {len}) }} else {{ 0 }}; o.s(b\" not zero \").d(n as isize).end();"),
            Step::Relay { rounds, seed } => format!("o.s(b\"relay \").d(relay({rounds}, {seed}) as isize).end();"),
            Step::ChurnShared { len, times } => format!("o.s(b\"shared churn \").d(churn_shared({len}, {times}) as isize).end();"),
            Step::Message(m) => m.code(),
            Step::Hard(h) => h.code(),
            Step::Blocks(b) => b.code(),
            Step::Look(names) => format!("look(&mut o, &[{}]); o.end();", strings(names)),
            Step::Clear(names) => format!("cleared(&mut o, &[{}]);", strings(names)),
            Step::State(names) => format!("state(&mut o, &[{}]);", strings(names)),
            Step::Hostile(h) => h.code(),
            Step::Meet { k, rounds, seed } => format!("meet(&mut o, {k}, {rounds}, {seed});"),
            Step::Patterns { frames, seed, .. } => format!("patterns(&mut o, me, {frames}, {seed});"),
            Step::Level { name, seed } => format!("make_level(&mut o, b\"{name}\\0\", {seed});"),
            Step::Game { name, keys, k, seed, timed } => format!("game(&mut o, me, b\"{name}\\0\", {}, {k}, {seed}, {timed});", keys.len()),
            Step::Counter { k, each, seed } => format!("counter(&mut o, {k}, {each}, {seed});"),
            Step::Touch => "let a = addr_of_mut!(WORDS) as usize; let b = data(); deep(600, 1); o.s(b\"touched \").d(touched(a, b + ZEROS)).end();".into(),
            Step::Strikes(list) => format!("strikes(&mut o, &{list:?});"),
            Step::Storm { names, each, list, seed } => format!("storm(&mut o, &[{}], {each}, &{list:?}, {seed});", strings(names)),
            Step::Slay { kind, us, name } => format!("slay(&mut o, {kind}, {us}, b\"{name}\\0\");"),
            Step::BadKills(kinds) => {
                let all: Vec<&str> = kinds.iter().map(|k| BAD_KILLS[*k as usize].1).collect();
                format!("o.s(b\"bad kills\"); for r in [{}] {{ o.s(b\" \").d(r); }} o.end();", all.join(", "))
            }
            Step::Cull { times, name } => format!("cull(&mut o, {times}, b\"{name}\\0\");"),
            Step::Fall => "o.s(b\"now\").end(); sys(129, sys(172, 0, 0, 0) as usize, 9, 0); o.start(me); o.s(b\"still here\").end();".into(),
            Step::Open { slot, name, flags } => format!("let r = open({slot}, b\"{name}\\0\", {flags}); o.s(b\"open \").d(r).end();"),
            Step::Shut(slot) => format!("let r = shut({slot}); o.s(b\"close \").d(r).end();"),
            Step::Put { slot, at, len, seed } => format!("let r = put({slot}, {at}, {len}, {seed}); o.s(b\"put \").d(r).end();"),
            Step::Get { slot, at, len } => format!("get(&mut o, {slot}, {at}, {len}); o.end();"),
            Step::Seek { slot, by, whence } => format!("let r = seek({slot}, {by}, {whence}); o.s(b\"seek \").d(r).end();"),
            Step::Remove(name) => format!("let r = remove(b\"{name}\\0\"); o.s(b\"remove \").d(r).end();"),
            Step::BadFile { kind, slot } => gives(BAD_FILES[*kind as usize].1.replace('#', &format!("fd({slot})"))),
            Step::Appenders { name, k, each, len, seed } => format!("appenders(&mut o, b\"{name}\\0\", {k}, {each}, {len}, {seed}); o.end();"),
            Step::Holes { name, times, seed } => format!("o.s(b\"holes \").d(holes(b\"{name}\\0\", {times}, {seed}) as isize).end();"),
            Step::Pipe(slot) => format!("let r = pipe({slot}); o.s(b\"pipe \").d(r).s(b\" \").d(fd({slot}) as isize).s(b\" \").d(fd({slot} + 1) as isize).end();"),
            Step::Dup { from, slot, number } => {
                let number = number.map_or(format!("fd({slot})"), |n| n.to_string());
                format!("let r = dup({from}, {slot}, {number}); o.s(b\"dup \").d(r).end();")
            }
            Step::BadPipe { kind, slot } => gives(BAD_PIPES[*kind as usize].1.replace('#', &format!("fd({slot})"))),
            Step::Flow(f) => format!("{}; o.end();", f.code()),
            Step::Few { name, count, seed } => format!("few(&mut o, b\"{name}\\0\", {count}, {seed}); o.end();"),
            Step::Exit { group, code } => {
                return format!("    sys({}, {code}, 0, 0);\n", if *group { 94 } else { 93 })
            }
        };
        format!("    o.start(me); {line}\n")
    }
}

/// The libraries of the test programs (`lab/drive.py` compiles them).
pub const LAB: &str = include_str!("lab/prelude.rs");
pub const TALK: &str = concat!(include_str!("lab/messages.rs"), include_str!("lab/game.rs"));
const HEAD: &str = "#![no_std]\n#![no_main]\n#![allow(unused, static_mut_refs)]\nuse core::arch::asm;\nuse core::hint::black_box;\nuse core::ptr::addr_of_mut;\nuse lab::*;\n";
/// A program with this line has a twin for Linux, which has no such calls.
pub const TALKS: &str = "use talk::*;\n";

/// The program's source. The loop body, constants, table sizes and the order
/// of functions come from the seed.
fn source(steps: &[Step], rng: &mut Rng) -> String {
    const NAMES: &[u8; 12] = b"abcdefghijkl";
    let mut ops: Vec<String> = NAMES
        .iter()
        .map(|n| {
            let x = *n as char;
            let (y, z) = (rng.pick(NAMES) as char, rng.pick(NAMES) as char);
            match rng.range(0, 4) {
                0 => format!(
                    "{x} = {x}.wrapping_mul({}).wrapping_add({y});",
                    rng.draw() | 1
                ),
                1 => format!("{x} ^= {y} >> {};", rng.range(1, 40)),
                2 => format!("{x} = {x}.wrapping_add({y} ^ t);"),
                3 => format!("{x} = {x}.rotate_left({}) ^ {z};", rng.range(1, 60)),
                _ => format!("{x} = {x}.wrapping_sub({y} << {});", rng.range(1, 20)),
            }
        })
        .collect();
    rng.shuffle(&mut ops);
    let lets: Vec<String> = NAMES
        .iter()
        .map(|n| format!("mut {}", *n as char))
        .collect();
    let xor: Vec<String> = NAMES.iter().map(|n| (*n as char).to_string()).collect();
    let mut parts = [
        format!(
            "#[inline(never)]\nfn mix(n: usize, s: usize) -> usize {{\n    let mut v = black_box([0usize; 12]);\n    for i in 0..12 {{ v[i] = s.wrapping_add(i * {}) }}\n    let [{}] = v;\n    for t in 0..n {{\n        {}\n    }}\n    {}\n}}\n",
            rng.range(3, 999), lets.join(", "), ops.join("\n        "), xor.join(" ^ ")
        ),
        format!(
            "#[inline(never)]\nfn deep(n: usize, x: usize) -> usize {{\n    let mut a = [0usize; 32];\n    for i in 0..32 {{ a[i] = x.wrapping_mul(i + n) }}\n    let a = black_box(a);\n    let r = if n == 0 {{ 1 }} else {{ deep(n - 1, x ^ a[{}]) }};\n    a.iter().fold(r, |s, v| s.wrapping_mul({}).wrapping_add(*v))\n}}\n",
            rng.range(0, 31), rng.range(3, 9999) | 1
        ),
        format!(
            "static mut WORDS: [u64; 4] = [{}, {}, {}, {}];\nfn word(i: usize, j: usize) -> u64 {{ unsafe {{ let w = &mut *addr_of_mut!(WORDS); w[i] ^= w[j] >> 3; w[i] }} }}\n",
            rng.draw(), rng.draw(), rng.draw(), rng.draw()
        ),
        format!(
            "const ZEROS: usize = {0};\nstatic mut ZERO: [u8; {0}] = [0; {0}];\nfn data() -> usize {{ addr_of_mut!(ZERO) as usize }}\nfn zero() -> usize {{ unsafe {{ let z = &mut *addr_of_mut!(ZERO); let n = z.iter().filter(|c| **c != 0).count(); for (i, c) in z.iter_mut().enumerate() {{ *c = i as u8 | 1 }} n }} }}\n",
            rng.range(5_000, 90_000)
        ),
    ];
    rng.shuffle(&mut parts);
    let main: String = steps.iter().map(Step::code).collect();
    let talks = |s: &Step| {
        matches!(
            s,
            Step::Message(_)
                | Step::Blocks(_)
                | Step::Clear(_)
                | Step::Strikes(_)
                | Step::Storm { .. }
                | Step::Slay { .. }
                | Step::Cull { .. }
                | Step::Hostile(_)
                | Step::Meet { .. }
                | Step::Patterns { .. }
                | Step::Level { .. }
                | Step::Game { .. }
                | Step::Counter { .. }
        )
    };
    let messages = if steps.iter().any(talks) {
        format!("{TALKS}{}", serve(rng))
    } else {
        String::new()
    };
    let hard = match steps.iter().any(|s| matches!(s, Step::Hard(_))) {
        true => super::hard::USES,
        false => "",
    };
    format!(
        "{}{hard}{}{messages}#[no_mangle]\nextern \"C\" fn umain(sp: *const usize) -> ! {{\n    let mut o = Line {{ b: [0; 256], n: 0 }};\n    let me = name(sp);\n{main}    loop {{}}\n}}\n",
        HEAD,
        parts.join("")
    )
}

/// What this program's servers do with a request: from the seed, with a state
/// for each of eight clients.
fn serve(rng: &mut Rng) -> String {
    format!(
        "#[no_mangle]\nfn serve(st: &mut [usize; 8], b: &mut [u8], n: usize) -> usize {{\n    let c = b[0] as usize & 7; let mut h = st[c] ^ {};\n    for i in 1..n {{ h = (h ^ b[i] as usize).wrapping_mul({}); b[i] = (h >> {}) as u8; }}\n    st[c] = h.rotate_left({}); let m = 1 + (h >> {}) % 4096;\n    for i in n..m {{ b[i] = (h >> (i & 7) * 8) as u8 ^ i as u8; }}\n    b[0] = (h >> 3) as u8; m\n}}\n",
        rng.draw(),
        rng.draw() | 1,
        rng.range(8, 50),
        rng.range(3, 60),
        rng.range(5, 40)
    )
}
