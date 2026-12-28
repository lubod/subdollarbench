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
    /// `exit` or `exit_group` with the whole argument.
    Exit {
        group: bool,
        code: u64,
    },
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

    /// What the program does, in words the model can act on.
    pub fn story(&self) -> String {
        let parts: Vec<String> = self.steps.iter().map(Step::story).collect();
        format!("{}: {}", self.name, parts.join("; "))
    }
}

impl Step {
    fn story(&self) -> String {
        let ptr = |p: &Ptr| match p {
            Ptr::Data => "its own data".to_string(),
            Ptr::At(a) => format!("{a:#x}"),
        };
        match self {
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
            Step::Exit { group, code } => {
                return format!("    sys({}, {code}, 0, 0);\n", if *group { 94 } else { 93 })
            }
        };
        format!("    o.start(me); {line}\n")
    }
}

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
            "static mut ZERO: [u8; {0}] = [0; {0}];\nfn data() -> usize {{ addr_of_mut!(ZERO) as usize }}\nfn zero() -> usize {{ unsafe {{ let z = &mut *addr_of_mut!(ZERO); let n = z.iter().filter(|c| **c != 0).count(); for (i, c) in z.iter_mut().enumerate() {{ *c = i as u8 | 1 }} n }} }}\n",
            rng.range(5_000, 90_000)
        ),
    ];
    rng.shuffle(&mut parts);
    let main: String = steps.iter().map(Step::code).collect();
    format!(
        "{}{}#[no_mangle]\nextern \"C\" fn umain(sp: *const usize) -> ! {{\n    let mut o = Line {{ b: [0; 256], n: 0 }};\n    let me = name(sp);\n{main}    loop {{}}\n}}\n",
        include_str!("lab/prelude.rs"),
        parts.join("")
    )
}
