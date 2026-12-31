//! What the programs of tickets 21 and later share, beside `lab`. Linux has all of
//! these calls, so there is no twin.
#![no_std]
#![allow(unused, static_mut_refs)]
use core::arch::{asm, global_asm};
use core::hint::black_box;
use core::ptr::addr_of_mut;
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering::SeqCst};
use lab::*;

/// What a call gave that must not fail: the program says so and ends.
pub fn must(what: &[u8], r: isize) -> usize { if r < 0 && r > -4096 { let mut o = Line { b: [0; 256], n: 0 }; o.s(what).s(b" gave ").d(r).end(); sys(94, 98, 0, 0); } r as usize }
pub fn area(len: usize, shared: bool) -> usize { must(b"mmap", sys6(222, [0, len, 3, 0x22 - shared as usize, usize::MAX, 0])) }
pub fn give_back(at: usize, len: usize) -> isize { sys(215, at, len, 0) }
/// Numbers that depend on each other, in registers.
#[inline(never)]
pub fn grind(rounds: usize, v: usize) -> usize {
    let (mut a, mut b, mut c, mut d, mut e, mut f) = black_box((v, v ^ 99, !v, v << 3, v >> 5, 7usize));
    for i in 0..rounds { a = a.wrapping_mul(b | 1) ^ i; b = b.rotate_left(9) ^ c; c = c.wrapping_add(d ^ a); d = d.wrapping_sub(e) ^ (a >> 7); e = e.rotate_left(23) ^ f; f = f.wrapping_mul(0x100000001b3) ^ b }
    a ^ b ^ c ^ d ^ e ^ f
}
fn small(v: usize) -> isize { (v & 0xffff_ffff) as isize }

// ---- threads (ticket 21) ----
/// Memory, files and signals are shared, `tp` is given, the thread's number is
/// written, and at its end a word is cleared: what a C library asks for.
const THREAD: usize = 0x3d0f00;
type Run = extern "C" fn(&'static Seat);
/// A thread's own things; its `tp` points here.
#[repr(C)]
pub struct Seat { i: usize, a: [usize; 5], out: AtomicUsize, number: AtomicU32, here: AtomicU32, stack: usize, handed: isize }
const SEATS_N: usize = 24;
static mut SEATS: [Seat; SEATS_N] = [const { Seat { i: 0, a: [0; 5], out: AtomicUsize::new(0), number: AtomicU32::new(0), here: AtomicU32::new(0), stack: 0, handed: 0 } }; SEATS_N];
fn seat(i: usize) -> &'static Seat { unsafe { &*addr_of_mut!(SEATS[i]) } }
// begin(flags, stack, number, tls, cleared, run): the thread finds `run` where its
// parent had it, in a5, as every other register.
global_asm!(".globl begin", "begin: li a7, 220", "ecall", "bnez a0, 1f", "mv a0, tp", "jalr a5", "li a0, 0", "li a7, 93", "ecall", "1: ret",
    ".globl tls", "tls: mv a0, tp", "ret");
extern "C" { fn begin(flags: usize, stack: usize, number: usize, seat: usize, here: usize, run: Run) -> isize; fn tls() -> usize; }
const STACK: usize = 5 * 4096; const PLACE: usize = 4096;
/// Start thread `i`. Below its stack is a page that nobody may touch.
fn launch(i: usize, run: Run, a: [usize; 5]) -> isize { unsafe {
    let s = &mut *addr_of_mut!(SEATS[i]);
    if s.stack == 0 { s.stack = area(STACK, false); sys(226, s.stack, 4096, 0); }
    s.i = i; s.a = a; s.out = AtomicUsize::new(0); s.number = AtomicU32::new(0); s.here = AtomicU32::new(1);
    let at = s as *mut Seat as usize;
    s.handed = begin(THREAD, s.stack + STACK, &s.number as *const _ as usize, at, &s.here as *const _ as usize, run);
    must(b"clone", s.handed); s.handed
} }
/// Wait until the kernel has cleared the thread's word; what the thread left.
fn join(i: usize) -> usize { let s = seat(i); loop { let v = s.here.load(SeqCst); if v == 0 { return s.out.load(SeqCst) } sleep_on(&s.here, v as usize, 0); } }
pub fn futex(at: usize, op: usize, v: usize, time: usize) -> isize { sys6(98, [at, op, v, time, 0, 0]) }
/// Bit 128 says that only this program uses the word: it changes nothing here.
fn sleep_on(w: &AtomicU32, v: usize, private: usize) -> isize { futex(w as *const _ as usize, private, v, 0) }
fn wake(w: &AtomicU32, n: usize, private: usize) -> isize { futex(w as *const _ as usize, 1 | private, n, 0) }
const ALL: usize = 0x7fff_ffff;

/// 0 closed, 1 open.
static GATE: AtomicU32 = AtomicU32::new(0);
fn at_gate() { while GATE.load(SeqCst) == 0 { sleep_on(&GATE, 0, 128); } }
fn open_gate() { GATE.store(1, SeqCst); wake(&GATE, ALL, 128); }
fn close_gate() { GATE.store(0, SeqCst) }

/// 0 free, 1 taken, 2 taken and somebody may sleep.
static LOCK: AtomicU32 = AtomicU32::new(0);
fn take() { if LOCK.compare_exchange(0, 1, SeqCst, SeqCst).is_ok() { return } while LOCK.swap(2, SeqCst) != 0 { sleep_on(&LOCK, 2, 128); } }
fn give() { if LOCK.swap(0, SeqCst) == 2 { wake(&LOCK, 1, 128); } }

/// `clone(17, ...)` when no other thread runs or has just ended: the emulator that gives
/// Linux's answers can hang for ever in a copy that it makes then.
fn child() -> isize { nap(0, 4_000_000); fork() }

extern "C" fn crew_body(s: &'static Seat) {
    let [rounds, v, pid, ..] = s.a; at_gate(); let at = unsafe { tls() }; let mut h = v ^ s.i.wrapping_mul(977);
    for r in 0..3 { h = grind(rounds, h); if r == s.i % 3 { sys(124, 0, 0, 0); } }
    let fine = at == s as *const _ as usize && unsafe { tls() } == at && sys(178, 0, 0, 0) == s.number.load(SeqCst) as isize && sys(172, 0, 0, 0) as usize == pid;
    s.out.store(if fine { h | 1 } else { 0 }, SeqCst);
}
/// All of them exist at once; each computes, and knows its number and its place.
pub fn crew(o: &mut Line, k: usize, rounds: usize, v: usize) {
    let pid = sys(172, 0, 0, 0); let mut odd = (sys(178, 0, 0, 0) != pid) as isize; close_gate();
    for i in 0..k { let r = launch(i, crew_body, [rounds, v, pid as usize, 0, 0]);
        if r == pid || r != seat(i).number.load(SeqCst) as isize || (0..i).any(|j| seat(j).handed == r) { odd += 1 } }
    open_gate(); o.s(b"crew"); for n in 0..k { let i = (n * 5 + v) % k; if k % 5 != 0 { o.s(b" ").d(small(join(i))); } else { o.s(b" ").d(small(join(n))); } }
    o.s(b" odd ").d(odd).end();
}

static mut BANK: [usize; 3] = [0; 3];
extern "C" fn bank_body(s: &'static Seat) { let [each, v, ..] = s.a; at_gate();
    for n in 0..each { take(); unsafe { let b = addr_of_mut!(BANK) as *mut usize; let x = b.read_volatile();
        if b.add(1).read_volatile() != x.wrapping_mul(3) { b.add(2).write_volatile(b.add(2).read_volatile() + 1) }
        b.write_volatile(x.wrapping_add(v ^ s.i ^ n)); match (n + s.i) % 9 { 0 => { sys(124, 0, 0, 0); } 4 => { nap(0, 60_000); } _ => {} }
        b.add(1).write_volatile(b.read_volatile().wrapping_mul(3)); } give(); } }
/// Threads that sleep inside a lock that the others wait for.
pub fn bank(o: &mut Line, k: usize, each: usize, v: usize) { unsafe { BANK = [0; 3] } close_gate();
    for i in 0..k { launch(i, bank_body, [each, v, 0, 0, 0]); } open_gate(); for i in 0..k { join(i); }
    let b = unsafe { black_box(BANK) }; o.s(b"bank ").d(small(b[0])).s(b" broken ").d(b[2] as isize).end(); }

static mut RING: [usize; 8] = [0; 8]; static mut HELD: [usize; 3] = [0; 3];
static FULL: AtomicU32 = AtomicU32::new(0); static EMPTY: AtomicU32 = AtomicU32::new(0);
extern "C" fn maker(s: &'static Seat) { let [count, room, v, ..] = s.a;
    for n in 0..count { let x = grind(n % 40, v ^ s.i << 20 ^ n); take();
        unsafe { while HELD[1] - HELD[0] >= room { let e = FULL.load(SeqCst); give(); sleep_on(&FULL, e as usize, 128); take(); }
            RING[HELD[1] % room] = x; HELD[1] += 1; } EMPTY.fetch_add(1, SeqCst); give(); wake(&EMPTY, 1, 128); } }
extern "C" fn taker(s: &'static Seat) { let [all, room, ..] = s.a; let mut h = 0usize;
    loop { take(); let x = unsafe { loop { if HELD[0] == all { give(); s.out.store(h, SeqCst); return }
                if HELD[0] < HELD[1] { break } let e = EMPTY.load(SeqCst); give(); sleep_on(&EMPTY, e as usize, 128); take(); }
            let x = RING[HELD[0] % room]; HELD[0] += 1; if HELD[0] == all { EMPTY.fetch_add(1, SeqCst); wake(&EMPTY, ALL, 128); } x };
        FULL.fetch_add(1, SeqCst); give(); wake(&FULL, 1, 128); h = h.wrapping_add(grind(x % 30, x)); } }
/// A few places between threads that make things and threads that take them.
pub fn belt(o: &mut Line, makers: usize, takers: usize, count: usize, room: usize, v: usize) { unsafe { HELD = [0; 3] }
    for i in 0..takers { launch(makers + i, taker, [makers * count, room, 0, 0, 0]); }
    for i in 0..makers { launch(i, maker, [count, room, v, 0, 0]); }
    let mut h = 0usize; for i in 0..makers + takers { h = h.wrapping_add(join(i)); } o.s(b"belt ").d(small(h)).end(); }

static TURN: AtomicU32 = AtomicU32::new(0); static mut SPUN: usize = 0;
extern "C" fn circle_body(s: &'static Seat) { let [k, rounds, v, says, name] = s.a;
    for r in 0..rounds { let mine = r * k + s.i;
        loop { let t = TURN.load(SeqCst); if t as usize == mine { break } sleep_on(&TURN, t as usize, 128); }
        unsafe { SPUN = SPUN.wrapping_mul(31) ^ v ^ s.i ^ r; if r < says { let mut o = Line { b: [0; 256], n: 0 }; let me: &[u8] = *(name as *const &[u8]); o.start(me); o.s(b"round ").d(r as isize).s(b" thread ").d(s.i as isize).s(b" ").d(small(SPUN)).end(); } }
        TURN.store(mine as u32 + 1, SeqCst); wake(&TURN, ALL, 128); } }
/// One after the other, round after round; the first rounds are printed.
pub fn circle(o: &mut Line, me: &'static [u8], k: usize, rounds: usize, says: usize, v: usize) { TURN.store(0, SeqCst); unsafe { SPUN = v }
    let name = &me as *const &[u8] as usize; for i in 0..k { launch(i, circle_body, [k, rounds, v, says, name]); } for i in 0..k { join(i); }
    o.s(b"circle ").d(small(unsafe { black_box(SPUN) })).end(); }

/// What `futex` answers when it does not sleep, and how long it sleeps.
pub fn waits(o: &mut Line, ms: usize, v: usize) { let w = AtomicU32::new(v as u32 | 1); let at = &w as *const _ as usize; let right = (v as u32 | 1) as usize;
    o.s(b"waits ").d(futex(at, 0, right ^ 2, 0)).s(b" ").d(futex(at, 128, right.wrapping_add(4) & 0xffff_ffff, 0)).s(b" ").d(wake(&w, ALL, 0)).s(b" ").d(futex(at + 2, 0, right, 0)).s(b" ").d(futex(4096, 0, right, 0));
    let bad = [0usize, 1_000_000_000]; o.s(b" ").d(futex(at, 0, right, bad.as_ptr() as usize));
    let t = [0usize, ms * 1_000_000]; let from = clock(); let r = futex(at, 128, right, t.as_ptr() as usize); let slept = clock() - from;
    o.s(b" ").d(r).s(if slept >= ms * 1_000_000 { b" slept" } else { b" early" });
    let r = futex(at, 0, right ^ 1, t.as_ptr() as usize); o.s(b" ").d(r).end(); }

/// Two words in one page.
#[repr(C, align(64))] struct Two { word: AtomicU32, near: AtomicU32 }
static BELL: Two = Two { word: AtomicU32::new(0), near: AtomicU32::new(0) };
/// The same in an area: a kernel that copies its page late gives it another place.
static mut TOWER: usize = 0; fn tower() -> &'static Two { unsafe { &*(black_box(TOWER) as *const Two) } }
static UP: AtomicU32 = AtomicU32::new(0);
extern "C" fn bell_body(s: &'static Seat) { UP.fetch_add(0x10000, SeqCst); let r = sleep_on(&tower().word, 5, 128); s.out.store(r as usize, SeqCst); UP.fetch_add(1, SeqCst); }
/// `k` threads sleep on one word; it wakes them `ask` at a time and counts who is up.
/// With `copied`, a child has a copy of the memory meanwhile, and the page changes.
pub fn bells(o: &mut Line, k: usize, ask: usize, copied: bool) { unsafe { TOWER = area(PLACE, false) } tower().word.store(5, SeqCst); tower().near.store(1, SeqCst); UP.store(0, SeqCst); let (mut woken, mut odd) = (0, 0);
    for i in 0..k { launch(i, bell_body, [0; 5]); } while (UP.load(SeqCst) >> 16) < k as u32 { nap(0, 200_000); }
    let child = if copied { child() } else { 1 };
    if child == 0 { let mut heard = 0; for _ in 0..8 { nap(0, 1_500_000); heard += wake(&tower().word, ALL, 0) + wake(&tower().word, ALL, 128); } sys(94, if heard != 0 { 9 } else { tower().near.load(SeqCst) as usize }, 0, 0); }
    if copied { tower().near.store(2, SeqCst); } let end = clock() + 5_000_000_000;
    while woken < k as isize && clock() < end { let r = wake(&tower().word, ask, 128); if r < 0 || r > ask as isize { odd += 1; break } woken += r;
        while (UP.load(SeqCst) & 0xffff) < woken as u32 && clock() < end { sys(124, 0, 0, 0); } if r > 0 { nap(0, 1_000_000); } if UP.load(SeqCst) & 0xffff != woken as u32 { odd += 1 } }
    o.s(b"bells ").d(woken).s(b" odd ").d(odd); if woken == k as isize { let mut sum = 0; for i in 0..k { sum += join(i) as isize } o.s(b" gave ").d(sum); }
    if copied { let (_, s) = wait(child, 0); o.s(b" child "); ended(o, s); } o.end(); give_back(unsafe { TOWER }, PLACE); }

static mut SHELF: [usize; 64] = [0; 64];
extern "C" fn shelf_body(s: &'static Seat) { let [each, v, room, ..] = s.a; at_gate();
    for n in 0..each { let len = 1 + (v ^ s.i * 7919 ^ n * 104729) % room; let at = area(len, n % 3 == 2); fill(at, len, v ^ s.i ^ n | 1); unsafe { addr_of_mut!(SHELF[s.i * 6 + n]).write_volatile(at) } if n % 2 == s.i % 2 { sys(124, 0, 0, 0); } } }
extern "C" fn clear_body(s: &'static Seat) { let [at, len, prot, ..] = s.a; let r = if prot == 9 { give_back(at, len) } else { sys(226, at, len, prot) }; s.out.store(r as usize, SeqCst); }
/// Threads ask for memory at the same time, the program reads all of it; then a
/// thread takes one area away, and a child finds that out.
pub fn shelf(o: &mut Line, k: usize, each: usize, room: usize, gone: usize, v: usize) { close_gate();
    for i in 0..k { launch(i, shelf_body, [each, v, room, 0, 0]); } open_gate(); for i in 0..k { join(i); }
    let len = |i: usize, n: usize| 1 + (v ^ i * 7919 ^ n * 104729) % room; let at = |i: usize, n: usize| unsafe { addr_of_mut!(SHELF[i * 6 + n]).read_volatile() };
    let mut h = 0usize; for i in 0..k { for n in 0..each { h = h.wrapping_mul(31) ^ sum(at(i, n), len(i, n)); } }
    launch(0, clear_body, [at(k - 1, 0), len(k - 1, 0), gone, 0, 0]); let r = join(0) as isize;
    let p = child(); if p == 0 { if gone == 1 { unsafe { (at(k - 1, 0) as *mut u8).write_volatile(1) } } else { black_box(unsafe { (at(k - 1, 0) as *const u8).read_volatile() }); } sys(94, 3, 0, 0); }
    let (_, s) = wait(p, 0); o.s(b"shelf ").d(small(h)).s(b" then ").d(r).s(b" "); ended(o, s); o.end();
    for i in 0..k { for n in 0..each { give_back(at(i, n), len(i, n)); } } }

static mut ENDS_OF: [u32; 2] = [0; 2]; static LEFT: AtomicU32 = AtomicU32::new(0);
extern "C" fn opener(s: &'static Seat) { let r = unsafe { sys(59, addr_of_mut!(ENDS_OF) as usize, 0, 0) }; s.out.store(r as usize, SeqCst); }
extern "C" fn desk_body(s: &'static Seat) { let [each, len, v, ..] = s.a; let to = unsafe { black_box(ENDS_OF)[1] } as usize; let mut b = [0u8; 512];
    for n in 0..each { b[0] = s.i as u8; b[1] = n as u8; for i in 2..len { b[i] = (v ^ s.i ^ n * 7 ^ i) as u8 } let r = sys(64, to, b.as_ptr() as usize, len); if r != len as isize { s.out.store(r as usize, SeqCst); break } }
    if LEFT.fetch_sub(1, SeqCst) == 1 { sys(57, to, 0, 0); } }
/// One thread makes a pipe, others write records into it, and the last of them closes it.
pub fn desk(o: &mut Line, k: usize, each: usize, len: usize, v: usize) { launch(0, opener, [0; 5]); let made = join(0) as isize; LEFT.store(k as u32, SeqCst);
    for i in 0..k { launch(i, desk_body, [each, len, v, 0, 0]); } let from = unsafe { black_box(ENDS_OF)[0] } as usize; let mut b = [0u8; 512]; let mut at = [0u8; 16]; let (mut got, mut bad) = (0, 0);
    loop { let mut n = 0; while n < len { let r = sys(63, from, b.as_mut_ptr() as usize + n, len - n); if r <= 0 { if r < 0 || n > 0 { bad += 1000 } break } n += r as usize }
        if n < len { break } let (i, m) = (b[0] as usize & 15, b[1]); if at[i] != m { bad += 1 } at[i] = m + 1; for j in 2..len { if b[j] != (v ^ i ^ m as usize * 7 ^ j) as u8 { bad += 1; break } } got += 1; }
    let mut wrote = 0; for i in 0..k { wrote += join(i) as isize } o.s(b"desk ").d(made).s(b" records ").d(got).s(b" bad ").d(bad).s(b" ").d(wrote).s(b" closed ").d(sys(57, unsafe { black_box(ENDS_OF)[1] } as usize, 0, 0)).s(b" ").d(sys(57, from, 0, 0)).end(); }

static mut NAMES: &[&[u8]] = &[];
extern "C" fn clerk_body(s: &'static Seat) { let [len, piece, v, ..] = s.a; let name = unsafe { black_box(NAMES)[s.i] }; at_gate();
    let f = sys6(56, [-100isize as usize, name.as_ptr() as usize, 0x242, 0o644, 0, 0]); if f < 0 { s.out.store(f as usize, SeqCst); return }
    let a = area(len, false); fill(a, len, v ^ s.i.wrapping_mul(0x9e37_79b9) | 1); let mut at = 0; let mut bad = 0;
    while at < len { let n = piece.min(len - at); let r = sys(64, f as usize, a + at, n); if r != n as isize { bad += 1; break } at += n }
    let want = sum(a, len); for i in 0..len { unsafe { ((a + i) as *mut u8).write_volatile(0) } } if sys(62, f as usize, 0, 0) != 0 { bad += 100 }
    at = 0; while at < len { let r = sys(63, f as usize, a + at, piece.min(len - at)); if r <= 0 { bad += 10_000; break } at += r as usize }
    if sum(a, len) != want { bad += 1_000_000 } if sys(57, f as usize, 0, 0) != 0 { bad += 7 } give_back(a, len); s.out.store(if bad > 0 { bad } else { want | 1 << 31 }, SeqCst); }
/// Every thread keeps a file of its own at the same time.
pub fn clerks(o: &mut Line, names: &'static [&'static [u8]], len: usize, piece: usize, v: usize) { unsafe { NAMES = names } close_gate();
    for i in 0..names.len() { launch(i, clerk_body, [len + i * 311, piece, v, 0, 0]); } open_gate(); o.s(b"clerks"); for i in 0..names.len() { o.s(b" ").d(small(join(i))); }
    for n in names { let r = remove(n); if r != 0 { o.s(b" remove ").d(r); } } o.end(); }

extern "C" fn stays(s: &'static Seat) { let [kind, from, ..] = s.a; UP.fetch_add(1, SeqCst); let mut b = [0u8; 8];
    match (kind + s.i) % 5 { 0 => loop { black_box(&b); } 1 => { nap(9, 0); } 2 => { sleep_on(&BELL.word, BELL.word.load(SeqCst) as usize, 128); } 3 => { sys(63, from, b.as_mut_ptr() as usize, 8); } _ => loop { sys(124, 0, 0, 0); } } loop { nap(9, 0); } }
fn way_out(how: usize, code: usize) -> ! { match how { 0 => { sys(94, code, 0, 0); } 1 => unsafe { (64 as *mut u8).write_volatile(1) }, 2 => unsafe { asm!("unimp") }, 3 => { deep(1, code); } _ => unsafe { asm!("ebreak") } } loop {} }
#[inline(never)] fn deep(n: usize, v: usize) -> usize { let b = black_box([v; 60]); if v == usize::MAX { return n } deep(n + 1, b[n % 60]) + b[(n + 7) % 60] }
extern "C" fn leaves(s: &'static Seat) { let [how, code, ..] = s.a; nap(0, 1_500_000); way_out(how, code) }
/// `times` children, each with `k` busy threads. One of these threads (`who` 0), the
/// main one (1) or this program (2) ends them all.
pub fn endings(o: &mut Line, k: usize, who: usize, how: usize, times: usize, code: usize) { o.s(b"ends"); let page = area(4096, true) as *mut AtomicU32; let mut last = usize::MAX; let mut same = 0;
    for t in 0..times { unsafe { (*page).store(0, SeqCst); } let p = child();
        if p == 0 { UP.store(0, SeqCst); let mut fds = [0u32; 2]; sys(59, fds.as_mut_ptr() as usize, 0, 0); for i in 1..=k { launch(i, stays, [code + t, fds[0] as usize, 0, 0, 0]); } while UP.load(SeqCst) < k as u32 { nap(0, 300_000); }
            unsafe { (*page).store(1, SeqCst); } if who == 0 { launch(0, leaves, [how, code, 0, 0, 0]); loop { sleep_on(&LEFT, LEFT.load(SeqCst) as usize, 128); } } nap(0, 700_000); if who == 1 { way_out(how, code) } loop { nap(1, 0); } }
        if who == 2 { while unsafe { (*page).load(SeqCst) } == 0 { nap(0, 300_000); } nap(0, 1_000_000); sys(129, p as usize, 9, 0); }
        let (w, s) = wait(p, 0); if w != p { o.s(b" lost"); } if s == last { same += 1 } else { o.s(b" "); ended(o, s); last = s } }
    o.s(b" again ").d(same).end(); give_back(page as usize, 4096); }

/// Whose turn it is to start a child; each thread sleeps on its own word, and ends when
/// the last one has had its turn.
static TURNS: [AtomicU32; 17] = [const { AtomicU32::new(0) }; 17];
extern "C" fn fork_body(s: &'static Seat) { let [rounds, v, pid, ..] = s.a; let h = grind(rounds, v ^ s.i); while TURNS[s.i].load(SeqCst) == 0 { sleep_on(&TURNS[s.i], 0, 128); } let p = child();
    if p == 0 { let me = sys(172, 0, 0, 0); let fine = sys(178, 0, 0, 0) == me && me as usize != pid && sys(173, 0, 0, 0) as usize == pid && grind(rounds, v ^ s.i) == h && unsafe { tls() } == s as *const _ as usize; sys(94, if fine { h & 127 } else { 200 }, 0, 0); }
    TURNS[s.i + 1].store(1, SeqCst); wake(&TURNS[s.i + 1], ALL, 128); let (w, e) = wait(p, 0); let last = &TURNS[s.a[3]]; while last.load(SeqCst) == 0 { sleep_on(last, 0, 128); } s.out.store(if w == p { e } else { 99999 }, SeqCst); }
/// Every thread starts a copy of the program, with only itself in it, and waits for it.
pub fn forks(o: &mut Line, k: usize, rounds: usize, v: usize) { let pid = sys(172, 0, 0, 0) as usize; for t in &TURNS { t.store(0, SeqCst) } for i in 0..k { launch(i, fork_body, [rounds, v, pid, k, 0]); } TURNS[0].store(1, SeqCst); wake(&TURNS[0], 1, 128);
    o.s(b"forks"); for i in 0..k { let s = join(i); o.s(b" "); ended(o, s); } o.s(b" left ").d(wait(-1, 0).0).end(); }

extern "C" fn one_body(s: &'static Seat) { let v = s.a[0]; s.out.store(grind(20, v) ^ v, SeqCst); }
/// Threads one after the other on the same stack.
pub fn many(o: &mut Line, n: usize, v: usize) { let mut h = 0usize; for i in 0..n { launch(i & 1, one_body, [v ^ i, 0, 0, 0, 0]); h = h.wrapping_mul(33) ^ join(i & 1); } o.s(b"many ").d(small(h)).end(); }

/// Two programs take turns on a word in shared memory.
pub fn across(o: &mut Line, rounds: usize, v: usize) { let page = area(4096, true) as *const [AtomicU32; 4]; let w = unsafe { &*page }; let p = child(); let me = (p == 0) as usize;
    for r in 0..rounds { if r % 2 != me { continue } loop { let t = w[0].load(SeqCst); if t as usize == r { break } sleep_on(&w[0], t as usize, 0); }
        w[2].store(w[2].load(SeqCst).wrapping_mul(31) ^ (v ^ r) as u32, SeqCst); w[0].store(r as u32 + 1, SeqCst); wake(&w[0], 1, 0); }
    if p == 0 { sys(94, 5, 0, 0); } let (_, s) = wait(p, 0); o.s(b"across ").d(w[2].load(SeqCst) as isize).s(b" "); ended(o, s); o.end(); give_back(page as usize, 4096); }
/// The same address in two programs, but not the same memory: nobody hears the other.
pub fn apart(o: &mut Line, ms: usize) { let page = area(4096, true) as *const AtomicU32; let sleeps = unsafe { &*page }; BELL.word.store(1, SeqCst); let p = child();
    if p == 0 { sleeps.store(1, SeqCst); let t = [0usize, ms * 1_000_000]; let r = futex(&BELL.word as *const _ as usize, 0, 1, t.as_ptr() as usize); sys(94, (r == -110) as usize + 1, 0, 0); }
    while sleeps.load(SeqCst) == 0 { nap(0, 200_000); } let mut heard = 0; for _ in 0..6 { nap(0, (ms * 100_000) as isize); heard += wake(&BELL.word, ALL, 0); }
    let (_, s) = wait(p, 0); o.s(b"apart ").d(heard).s(b" "); ended(o, s); o.end(); give_back(page as usize, 4096); }
