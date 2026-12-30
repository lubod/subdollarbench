//! Reference microkernel, tickets 0-24: the bundle, programs in user mode, page
//! tables, checked calls, a timer that shares the processor, sleeping, copies
//! of a program, memory on request, messages, shared memory, a console and a
//! file server that are programs, pipes, a disk whose driver is a program,
//! servers that start again, and no panic when a program takes all there is,
//! up to eight processors, of which one at a time is in the kernel, threads that
//! wait with `futex`, copies that share their pages until one writes, signals, and
//! pages that a program of its own moves to the disk when memory is short.
#![no_std]
#![no_main]
use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
global_asm!(
    ".section .text.entry", ".globl _start", "_start:",
    "la sp, _stack", "la t0, _bss", "la t1, _ebss",
    "1: bgeu t0, t1, 2f", "sd zero, 0(t0)", "addi t0, t0, 8", "j 1b", "2: call kmain",
    // Another processor: a0 = its number, a1 = its stack.
    ".globl second", "second:", "mv sp, a1", "call joined",
    // What a handler returns to, in a page that every program sees.
    ".align 12", ".globl back", "back:", "li a7, 139", "ecall", ".align 12",
    ".globl trap", "trap:",
    "csrrw a0, sscratch, a0",
    "sd ra, 8(a0)", "sd sp, 16(a0)", "sd gp, 24(a0)", "sd tp, 32(a0)", "sd t0, 40(a0)", "sd t1, 48(a0)", "sd t2, 56(a0)", "sd s0, 64(a0)", "sd s1, 72(a0)",
    "sd a1, 88(a0)", "sd a2, 96(a0)", "sd a3, 104(a0)", "sd a4, 112(a0)", "sd a5, 120(a0)", "sd a6, 128(a0)", "sd a7, 136(a0)",
    "sd s2, 144(a0)", "sd s3, 152(a0)", "sd s4, 160(a0)", "sd s5, 168(a0)", "sd s6, 176(a0)", "sd s7, 184(a0)", "sd s8, 192(a0)", "sd s9, 200(a0)", "sd s10, 208(a0)", "sd s11, 216(a0)",
    "sd t3, 224(a0)", "sd t4, 232(a0)", "sd t5, 240(a0)", "sd t6, 248(a0)",
    "csrr t0, sscratch", "sd t0, 80(a0)", "csrr t0, sepc", "sd t0, 0(a0)",
    "ld sp, 256(a0)", "call on_trap",
    // pause(at): the kernel stops here, its place in `at`, while two servers run; `leap`
    // goes on from there.
    ".globl pause", "pause:", "addi sp, sp, -112", "sd ra, 0(sp)", "sd s0, 8(sp)", "sd s1, 16(sp)", "sd s2, 24(sp)", "sd s3, 32(sp)", "sd s4, 40(sp)", "sd s5, 48(sp)", "sd s6, 56(sp)", "sd s7, 64(sp)", "sd s8, 72(sp)", "sd s9, 80(sp)", "sd s10, 88(sp)", "sd s11, 96(sp)", "sd sp, 0(a0)", "call deep",
    ".globl leap", "leap:", "mv sp, a0", "ld ra, 0(sp)", "ld s0, 8(sp)", "ld s1, 16(sp)", "ld s2, 24(sp)", "ld s3, 32(sp)", "ld s4, 40(sp)", "ld s5, 48(sp)", "ld s6, 56(sp)", "ld s7, 64(sp)", "ld s8, 72(sp)", "ld s9, 80(sp)", "ld s10, 88(sp)", "ld s11, 96(sp)", "addi sp, sp, 112", "ret",
    ".globl enter", "enter:", // a0 = frame, a1 = satp, a2 = this processor's stack
    "sd a2, 256(a0)", "csrw satp, a1", "sfence.vma", "ld t0, 0(a0)", "csrw sepc, t0", "csrw sscratch, a0",
    "ld ra, 8(a0)", "ld sp, 16(a0)", "ld gp, 24(a0)", "ld tp, 32(a0)", "ld t0, 40(a0)", "ld t1, 48(a0)", "ld t2, 56(a0)", "ld s0, 64(a0)", "ld s1, 72(a0)",
    "ld a1, 88(a0)", "ld a2, 96(a0)", "ld a3, 104(a0)", "ld a4, 112(a0)", "ld a5, 120(a0)", "ld a6, 128(a0)", "ld a7, 136(a0)",
    "ld s2, 144(a0)", "ld s3, 152(a0)", "ld s4, 160(a0)", "ld s5, 168(a0)", "ld s6, 176(a0)", "ld s7, 184(a0)", "ld s8, 192(a0)", "ld s9, 200(a0)", "ld s10, 208(a0)", "ld s11, 216(a0)",
    "ld t3, 224(a0)", "ld t4, 232(a0)", "ld t5, 240(a0)", "ld t6, 248(a0)", "ld a0, 80(a0)", "sret"
);
extern "C" { fn back(); fn trap(); fn pause(at: *mut usize); fn leap(at: usize) -> !; fn second(); fn enter(frame: *const usize, satp: usize, stack: usize) -> !; static _end: u8; }

fn sbi(ext: usize, fid: usize, a: usize, b: usize) { unsafe { asm!("ecall", in("a7") ext, in("a6") fid, inlateout("a0") a => _, inlateout("a1") b => _, out("a2") _, out("a3") _, out("a4") _, out("a5") _) } }
fn put(s: &[u8]) { for &c in s { sbi(1, 0, c as usize, 0) } }
fn off(fail: bool) -> ! { sbi(0x53525354, 0, 0, fail as usize); loop {} }
struct Out; impl Write for Out { fn write_str(&mut self, s: &str) -> fmt::Result { put(s.as_bytes()); Ok(()) } }
macro_rules! say { ($($t:tt)*) => { let _ = writeln!(Out, $($t)*); } }
#[panic_handler] fn panic(i: &core::panic::PanicInfo) -> ! { say!("kernel panic: {}", i); off(true) }

// ---- processors ----
/// Whoever holds LOCK is in the kernel; the others wait here or run programs.
const HARTS: usize = 8; static LOCK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// The processor that holds the lock, the program it runs or ran last, how many there are.
static mut HART: usize = 0; static mut RUNS: [usize; HARTS] = [0; HARTS]; static mut COUNT: usize = 0;
#[repr(align(16))] struct Stacks(#[allow(dead_code)] [[u8; 65536]; HARTS]); static mut STACKS: Stacks = Stacks([[0; 65536]; HARTS]);
fn stack(h: usize) -> usize { core::ptr::addr_of!(STACKS) as usize + (h + 1) * 65536 }
fn lock(h: usize) { while LOCK.swap(true, core::sync::atomic::Ordering::Acquire) { while LOCK.load(core::sync::atomic::Ordering::Relaxed) { core::hint::spin_loop() } } unsafe { HART = h; CUR = RUNS[h] } }
fn unlock() { unsafe { if CHANGED { CHANGED = false; if COUNT > 1 { asm!("ecall", in("a7") 0x52464E43usize, in("a6") 1, inlateout("a0") 0usize => _, inlateout("a1") usize::MAX => _, in("a2") 0, in("a3") usize::MAX) } } } LOCK.store(false, core::sync::atomic::Ordering::Release) }

// ---- the bundle: magic, count, then {name[32], offset, len} ----
const BUNDLE: usize = 0x8400_0000; const RAM_END: usize = 0x8800_0000;
fn r32(a: usize) -> usize { unsafe { (a as *const u32).read_unaligned() as usize } }
fn r64(a: usize) -> usize { unsafe { (a as *const u64).read_unaligned() as usize } }
fn r16(a: usize) -> usize { unsafe { (a as *const u16).read_unaligned() as usize } }
fn bytes(a: usize, n: usize) -> &'static [u8] { unsafe { core::slice::from_raw_parts(a as *const u8, n) } }
fn entries() -> impl Iterator<Item = (&'static str, &'static [u8])> {
    if bytes(BUNDLE, 8) != b"SDBOS1\0\0" { panic!("no bundle") }
    (0..r32(BUNDLE + 8)).map(|i| { let e = BUNDLE + 16 + i * 48; let n = bytes(e, 32); let l = n.iter().position(|&c| c == 0).unwrap_or(32);
        (core::str::from_utf8(&n[..l]).unwrap_or("?"), bytes(BUNDLE + r64(e + 32), r64(e + 40))) })
}
fn find(name: &str) -> Option<&'static [u8]> { entries().find(|e| e.0 == name).map(|e| e.1) }

// ---- pages ----
static mut NEXT: usize = 0; static mut FREE: usize = 0; static mut LOOSE: usize = 0;
/// How many pages nobody has.
fn spare() -> usize { unsafe { LOOSE + if NEXT == 0 { 9999 } else { (BUNDLE - NEXT) >> 12 } } }
/// A page of zeros. When few are left, others go to the disk first; the last ones are
/// for pages that come back from there: those make room on the disk, new ones do not.
fn page() -> Option<usize> { unsafe { if ROOM > 0 && NEST == 0 { if spare() < FEW { evict() } if spare() < LEAST { return None } } take() } }
fn take() -> Option<usize> { unsafe {
    let p = if FREE != 0 { let p = FREE; FREE = *(p as *const usize); LOOSE -= 1; p } else {
        if NEXT == 0 { NEXT = (&_end as *const u8 as usize + 4095) & !4095 }
        if NEXT + 4096 > BUNDLE { return None } NEXT += 4096; NEXT - 4096 };
    core::ptr::write_bytes(p as *mut u8, 0, 4096); USERS[(p - RAM) >> 12] = 1; Some(p) } }
/// How many page tables name each page: more than one for shared memory.
const RAM: usize = 0x8000_0000; static mut USERS: [u16; (RAM_END - RAM) >> 12] = [0; (RAM_END - RAM) >> 12];
fn free(p: usize) { if p < RAM || p == zero() || p == back as *const () as usize { return } unsafe { let n = &mut USERS[(p - RAM) >> 12]; *n -= 1; if *n == 0 { forget(p); LOOSE += 1; *(p as *mut usize) = FREE; FREE = p } } }
const V: usize = 1; const R: usize = 2; const W: usize = 4; const X: usize = 8; const U: usize = 16; const AD: usize = 0xc0; const D: usize = 0x80;
// Two bits the hardware ignores: a page the program asked for (it gets memory
// when it is first touched), and one that holds memory but allows nothing.
const ASKED: usize = 0x100; const HELD: usize = 0x200;
// The `global` bit, which changes nothing here (every switch flushes all): a
// page that the children share instead of copying it.
const SHARED: usize = 0x20;
// A page that is there, but not `dirty`: its program may write to it, and gets a page
// of its own when it does, unless nobody else has this one.
/// What a page holds that was only read.
#[repr(align(4096))] struct Zero([u8; 4096]); static ZERO: Zero = Zero([0; 4096]);
fn zero() -> usize { ZERO.0.as_ptr() as usize }
/// Whether the program may write to the page of this entry as it is.
fn mine(e: usize) -> bool { let p = e >> 10 << 12; e & SHARED != 0 || p < RAM || p != zero() && unsafe { USERS[(p - RAM) >> 12] == 1 && PLACE[(p - RAM) >> 12] == 0 } }
/// What the program may do with the page, whether it is there or not.
fn rights(e: usize) -> usize { e & (R | W | X) | if e & (V | D) == V { W } else { 0 } }
/// Another processor may still know a page as it was: tell all before anybody goes on.
static mut CHANGED: bool = false;
fn slot(root: usize, va: usize, make: bool) -> Option<*mut usize> { unsafe {
    let mut t = root;
    for l in [2usize, 1] { let e = (t as *mut usize).add(va >> (12 + 9 * l) & 511);
        if *e & V == 0 { if !make { return None } *e = page()? >> 12 << 10 | V }
        if *e & (R | W | X) != 0 { return None } t = *e >> 10 << 12 }
    Some((t as *mut usize).add(va >> 12 & 511)) } }
/// The physical address of a user byte the program itself may read or write.
fn user(root: usize, va: usize, need: usize) -> Option<usize> {
    if va >= 1 << 38 { return None } let s = slot(root, va, false)?;
    unsafe { let e = *s;
        if away(e) && e & need == need { fetch(s)? }
        else if e & (V | HELD | ASKED) == ASKED && e & need == need { *s = if need & W != 0 { page()? >> 12 << 10 | e | V | U | AD } else { zero() >> 12 << 10 | e & !W | V | U | if e & W != 0 { AD & !D } else { AD } } }
        else if need & W != 0 && e & (V | U | D) == V | U { let p = e >> 10 << 12; CHANGED = true; pin(p); if p >= RAM && USERS[(p - RAM) >> 12] == 1 { forget(p) }
            *s = if mine(e) { e | W | D } else { let q = page()?; core::ptr::copy_nonoverlapping(p as *const u8, q as *mut u8, 4096); free(p); q >> 12 << 10 | e & 0x3ff | W | D } } }
    let mut e = unsafe { *s }; if need & W != 0 && e & (V | U | D) == V | U { return user(root, va, need) }
    if e & (V | U | need) == V | U | need { e = e >> 10 << 12; pin(e); Some(e + (va & 4095)) } else { None } }
/// Whether the program may touch this and only the memory for it is missing.
fn starved(root: usize, va: usize, need: usize) -> bool { va < 1 << 38 && slot(root, va, false).is_some_and(|s| unsafe { *s & (HELD | ASKED) == ASKED && rights(*s) & need == need && *s & need != need || *s & (V | HELD | ASKED) == ASKED && *s & need == need }) }
/// The page table while no program is chosen: the devices stay in sight.
static mut KERNEL: usize = 0;
fn space() -> Option<usize> { let root = page()?; unsafe { *(root as *mut usize).add(2) = 0x8000_0000usize >> 12 << 10 | V | R | W | X | AD; *(root as *mut usize).add(3) = V | R | W | AD } Some(root) }
/// Where the kernel sees the devices: the machine's first gigabyte.
const DEVICES: usize = 0xc000_0000;
fn drop_space(t: usize, level: usize) { for i in 0..512 { let e = unsafe { *(t as *const usize).add(i) };
    if level == 0 && away(e) { left(e >> 10) } if e & (V | HELD) != 0 && !(level == 2 && e & R != 0) { let p = e >> 10 << 12; if level > 0 { drop_space(p, level - 1) } else { free(p) } } } free(t) }

/// How many new pages `copy_space` takes for this table.
fn weight(t: usize, level: usize) -> usize { let mut n = 1; for i in 0..512 { let e = unsafe { *(t as *const usize).add(i) }; if e & V != 0 && !(level == 2 && e & R != 0) { n += if level > 0 { weight(e >> 10 << 12, level - 1) } else { (e & (ASKED | SHARED) == 0) as usize } } } n }
/// Copy the tables and the program's pages; `false` when memory ran out.
fn copy_space(from: usize, to: usize, level: usize) -> bool { for i in 0..512 { unsafe {
    let old = (from as *mut usize).add(i); let e = *old; let new = (to as *mut usize).add(i);
    if level == 0 && away(e) { PLACES[e >> 10] += 1 }
    if level == 2 && e & R != 0 || e & (V | HELD) == 0 { *new = e; continue }
    if level == 0 && e & SHARED != 0 { *new = e; USERS[((e >> 10 << 12) - RAM) >> 12] += 1; continue }
    if level == 0 && e & V != 0 && (e >> 10 << 12) < RAM { continue } // a device stays with its driver
    if level == 0 && e >> 10 << 12 == back as *const () as usize { *new = e; continue }
    // The pages of an area belong to both until one of them writes; code, data and
    // stack are copied, so that they never need memory later.
    if level == 0 && e & ASKED != 0 { let p = e >> 10 << 12; if p != zero() { USERS[(p - RAM) >> 12] += 1 } if e & (V | W) == V | W { *old = e & !(W | D); CHANGED = true } *new = *old; continue }
    let Some(p) = page() else { return false }; *new = p >> 12 << 10 | e & 0x3ff;
    if level > 0 { if !copy_space(e >> 10 << 12, p, level - 1) { return false } }
    else { core::ptr::copy_nonoverlapping((e >> 10 << 12) as *const u8, p as *mut u8, 4096) } } } true }
/// Copy to or from the program, if every byte is its own.
fn to_user(root: usize, va: usize, from: &[u8]) -> bool {
    if (0..from.len()).any(|i| user(root, va.wrapping_add(i), W).is_none()) { return false }
    for (i, b) in from.iter().enumerate() { unsafe { *(user(root, va + i, W).unwrap() as *mut u8) = *b } } true }
fn from_user(root: usize, va: usize) -> Option<usize> { let mut v = [0u8; 8];
    for (i, b) in v.iter_mut().enumerate() { *b = unsafe { *(user(root, va.wrapping_add(i), R)? as *const u8) } } Some(usize::from_le_bytes(v)) }
/// Linux's protection bits (1 read, 2 write, 4 run) as page bits.
fn perms(prot: usize) -> usize { prot << 1 & (R | W | X) | if prot & 2 != 0 { R } else { 0 } }
const LARGEST: usize = 4 << 30;
fn mmap(p: &mut Proc, len: usize, prot: usize, flags: usize) -> isize {
    if len == 0 || flags != 0x22 && flags != 0x21 { return -22 } if len > LARGEST { return -12 }
    let (at, n) = (team(p).free_at, (len + 4095) >> 12); team(p).free_at += (n + 1) << 12;
    for i in 0..n { match slot(p.root, at + (i << 12), true) { Some(s) => unsafe { *s = ASKED | perms(prot);
        // Shared memory exists at once: otherwise parent and child could each get a page of their own.
        if flags == 0x21 { let Some(q) = page() else { munmap(p, at, len); return -12 }; *s = q >> 12 << 10 | ASKED | SHARED | if perms(prot) == 0 { HELD } else { perms(prot) | V | U | AD } } }, None => { munmap(p, at, len); return -12 } } } at as isize }
fn pages(at: usize, len: usize) -> Option<usize> { if at & 4095 != 0 || len >= 1 << 38 || at >= 1 << 38 { None } else { Some((len + 4095) >> 12) } }
fn munmap(p: &mut Proc, at: usize, len: usize) -> isize {
    let Some(n) = pages(at, len) else { return -22 }; if n == 0 { return -22 }
    for i in 0..n { if let Some(s) = slot(p.root, at + (i << 12), false) { unsafe { if away(*s) { left(*s >> 10) } if *s & (V | HELD) != 0 { free(*s >> 10 << 12) } *s = 0; CHANGED = true } } } 0 }
fn mprotect(p: &mut Proc, at: usize, len: usize, prot: usize) -> isize {
    let Some(n) = pages(at, len) else { return -22 };
    for i in 0..n { match slot(p.root, at + (i << 12), false) { Some(s) if unsafe { *s } != 0 => unsafe {
        let held = *s & (V | HELD) != 0; let to = perms(prot);
        CHANGED = true;
        *s = if away(*s) { *s >> 10 << 10 | ASKED | AWAY | to } else { *s >> 10 << 10 | *s & SHARED | ASKED | if !held { to } else if to == 0 { HELD } else if to & W != 0 && !mine(*s) { to & !W | V | U | AD & !D } else { to | V | U | AD } } }, _ => return -12 } } 0 }
/// `madvise(.., 4)`: the pages are gone, and zeros when they are touched again.
fn discard(p: &mut Proc, at: usize, len: usize, advice: usize) -> isize {
    if advice != 4 { return -22 } let Some(n) = pages(at, len) else { return -22 }; let mut r = 0;
    for i in 0..n { match slot(p.root, at + (i << 12), false) { Some(s) if unsafe { *s } != 0 => unsafe { let e = *s; if away(e) { left(e >> 10); *s = ASKED | rights(e) } if e & (V | HELD) != 0 && e & SHARED == 0 { free(e >> 10 << 12); *s = ASKED | rights(e); CHANGED = true } }, _ => r = -12 } } r }

// ---- pages on the disk ----
/// Of a page that is not there: its number is a place on the disk (4096 bytes each).
const AWAY: usize = 0x40; fn away(e: usize) -> bool { e & (V | HELD | AWAY) == AWAY }
/// How many entries of page tables, and pages in memory that are still the same, name
/// each place; the place of a page that is still the same, plus one; and that page.
const MOST: usize = 65536; static mut PLACES: [u16; MOST] = [0; MOST]; static mut PLACE: [u32; (RAM_END - RAM) >> 12] = [0; (RAM_END - RAM) >> 12]; static mut HERE: [u16; MOST] = [0; MOST];
/// How many places there are (0: no `swap`); below LOOK none is free.
static mut ROOM: usize = 0; static mut LOOK: usize = 0;
const FEW: usize = 64; const LEAST: usize = 40; const BATCH: usize = 32;
fn left(d: usize) { unsafe { PLACES[d] -= 1; if PLACES[d] == 0 && d < LOOK { LOOK = d } } }
fn forget(p: usize) { unsafe { let k = &mut PLACE[(p - RAM) >> 12]; if *k > 0 { HERE[*k as usize - 1] = 0; left(*k as usize - 1); *k = 0 } } }
/// The pages that the kernel works with now stay.
static mut PINS: [usize; 8] = [0; 8]; static mut PIN: usize = 0;
fn pin(p: usize) { unsafe { PIN = (PIN + 1) % 8; PINS[PIN] = p } }
fn room() -> Option<usize> { unsafe { for again in [true, false] { while LOOK < ROOM { if PLACES[LOOK] == 0 { return Some(LOOK) } LOOK += 1 }
    // Nothing is free: pages that are in memory need no place.
    if again { for k in 0..PLACE.len() { forget(RAM + (k << 12)) } } } None } }
/// Where the search for the next page goes on: the program, and the address.
static mut HAND: (usize, usize) = (0, AREA); const AREA: usize = 0x20_0000_0000;
/// Up to 32 pages of areas go to the disk, in turn over all programs; not those of servers.
fn evict() { unsafe { let Some(s) = idle() else { return }; let kept = (PINS, PIN); let mut list = [0usize; BATCH]; let mut n = 0; let mut rounds = 0; let goal = spare() + BATCH;
    while rounds < 3 && n < BATCH && spare() < goal { let (i, va) = HAND; if i >= MAX { HAND = (0, AREA); rounds += 1; continue }
        let p = &PROCS[i]; if matches!(p.state, State::Free | State::Dead(_)) || p.lead != i || p.server || va >= TEAMS[i].free_at { HAND = (i + 1, AREA); continue }
        let Some(e) = slot(p.root, va, false) else { HAND.1 = (va | (1 << 21) - 1) + 1; continue }; HAND.1 += 4096;
        let v = *e; let q = v >> 10 << 12; if v & ASKED == 0 || v & SHARED != 0 || v & (V | HELD) == 0 || q < RAM || q == zero() || kept.0.contains(&q) { continue }
        let k = (q - RAM) >> 12; if PLACE[k] == 0 { let Some(d) = room() else { break }; PLACES[d] = 1; PLACE[k] = d as u32 + 1; HERE[d] = k as u16; list[n] = d; copy(0, q, PROCS[s].root, BUFFER + (n + 1) * 4096, 4096); n += 1 }
        let d = PLACE[k] as usize - 1; CHANGED = true; let mut go = |e: *mut usize| { PLACES[d] += 1; *e = d << 10 | AWAY | ASKED | rights(*e); free(q) };
        // Copies of a program have the page at the same address.
        if USERS[k] > 1 { for j in 0..MAX { if j != i && PROCS[j].lead == j && !matches!(PROCS[j].state, State::Free | State::Dead(_)) { if let Some(e) = slot(PROCS[j].root, va, false) { if *e & (V | HELD) != 0 && *e >> 10 << 12 == q { go(e) } } } } } go(e) }
    if n > 0 { job(s, 64, &list[..n]); } (PINS, PIN) = kept; } }
/// The page of this entry comes back. It is clean: its place stays its own until
/// somebody writes to it.
fn fetch(e: *mut usize) -> Option<()> { unsafe { let v = *e; let d = v >> 10; let back = |p: usize| *e = p >> 12 << 10 | ASKED | V | U | v & (R | X) | if v & W != 0 { AD & !D } else { AD };
    // A copy of the program has it already.
    if HERE[d] != 0 { let k = HERE[d] as usize; USERS[k] += 1; left(d); back(RAM + (k << 12)); return Some(()) } if spare() < FEW { evict() } let s = idle()?; let kept = (PINS, PIN); let p = take()?; let good = job(s, 63, &[d]) == 0; copy(PROCS[s].root, BUFFER + 4096, 0, p, 4096); (PINS, PIN) = kept; if !good { free(p); return None }
    PLACE[(p - RAM) >> 12] = d as u32 + 1; HERE[d] = ((p - RAM) >> 12) as u16; back(p); Some(()) } }
/// `swap`, when it and the disk wait for work.
fn idle() -> Option<usize> { unsafe { if NEST != 0 { return None } let s = (0..MAX).find(|&i| PROCS[i].state == State::Job)?; let d = server(3)?; if matches!(PROCS[d].state, State::Receive(-1)) { Some(s) } else { None } } }
/// Call 520 of `swap`: where its buffer is, and what the last job gave.
static mut BUFFER: usize = 0; static mut RESULT: usize = 0;
/// Where the kernel stopped in the middle of something, while `swap` and the disk work.
static mut NEST: usize = 0;
fn job(s: usize, op: usize, list: &[usize]) -> usize { unsafe { let (cur, h) = (CUR, HART); let mut head = [0usize; BATCH + 1]; head[0] = list.len(); head[1..=list.len()].copy_from_slice(list);
    copy(0, head.as_ptr() as usize, PROCS[s].root, BUFFER, 8 * head.len()); PROCS[s].f[10] = op; PROCS[s].state = State::Ready; pause(core::ptr::addr_of_mut!(NEST)); NEST = 0; CUR = cur; RUNS[h] = cur; HART = h; RESULT } }
#[no_mangle] extern "C" fn deep() -> ! { unsafe { let h = HART; loop {
    for i in 0..MAX { let p = &mut PROCS[i]; if p.pid != SERVICE[5] && p.pid != SERVICE[3] { continue } if p.on == h + 1 { p.on = 0 } if p.state == State::Ready { go(i) } }
    asm!("csrw satp, {}", "sfence.vma", in(reg) 8usize << 60 | KERNEL >> 12); sbi(0x54494D45, 0, usize::MAX, 0); unlock(); asm!("wfi"); lock(h); interrupted() } } }
fn swap(p: &mut Proc, result: usize, at: usize, places: usize) -> isize { unsafe { if SERVICE[5] != p.pid { return -1 } p.state = State::Job; p.on = 0; RESULT = result; BUFFER = at; ROOM = places.min(MOST); if NEST != 0 { tick(); leap(NEST) } 0 } }

// ---- programs ----
#[repr(C)] #[derive(Clone, Copy)] struct Proc { f: [usize; 32], stack: usize, root: usize,
    /// The processor that runs it now, plus one; another one wants it to end.
    on: usize, doomed: bool,
     state: State, pid: usize, parent: usize, name: &'static str, ask: Ask,
    /// Started by `server` or `keep`, and has said what it provides: nobody waits for it.
    server: bool, provided: bool,
    /// Started by `keep`: when it ends, it starts again.
    keep: bool,
    /// The place of the program's first thread (its own place for that one), and the
    /// word that is cleared when this thread ends.
    lead: usize, clear: usize,
    /// How the whole program ends, once its threads on other processors have stopped.
    fate: Option<(&'static str, usize)>,
    /// Signals: blocked, waiting, what each is about, and the mask from before `rt_sigsuspend`.
    mask: usize, waits: usize, about: [usize; 32], before: Option<usize> }
/// What all threads of a program share, at the place of its first one: its open files
/// (places in OPEN), and where its next area comes.
#[derive(Clone, Copy)] struct Team { fds: [u8; FDS], free_at: usize,
    /// For each signal: the handler (0 default, 1 ignore), its flags, what it blocks.
    acts: [[usize; 3]; 65],
    /// When signal 14 comes (0: never), and how long after that again.
    alarm: usize, every: usize }
static mut TEAMS: [Team; MAX] = [Team { fds: [SHUT; FDS], free_at: 0, acts: [[0; 3]; 65], alarm: 0, every: 0 }; MAX];
fn team(p: &Proc) -> &'static mut Team { unsafe { &mut *core::ptr::addr_of_mut!(TEAMS[p.lead]) } }
#[derive(Clone, Copy, PartialEq)] enum State { Free, Ready, Sleep(usize), Wait(isize, usize), Dead(usize),
    /// Waits until this program takes its message; the number says since when.
    Send(usize, usize),
    /// Waits for a message of this program, or of any (-1).
    Receive(isize),
    /// Waits for room or data in a pipe.
    Pipe,
    /// Waits for the disk's interrupt.
    Interrupt(usize),
    /// Waits until somebody presses a key.
    Key,
    /// Waits until somebody provides this again.
    Held(usize),
    /// Waits until the program with this number, which another processor runs, has ended.
    Kill(usize),
    /// Sleeps in `futex`: whose word (0: a shared one), where, until when, since when.
    Futex(usize, usize, usize, usize),
    /// The first thread of a program has ended, and others go on.
    Gone(usize),
    /// Waits in `rt_sigsuspend` until a handler has run.
    Suspend,
    /// `swap` waits for pages to move.
    Job }
/// The parent of a program that `init` started, and of one whose parent is gone.
const INIT: usize = 0; const NOBODY: usize = usize::MAX;
const MAX: usize = 64; static mut PIDS: usize = 0;
fn new_pid() -> usize { unsafe { PIDS += 1; PIDS } }
static mut PROCS: [Proc; MAX] = [Proc { f: [0; 32], stack: 0, on: 0, doomed: false, root: 0, state: State::Free, pid: 0, parent: 0, name: "", ask: NOTHING, server: false, provided: false, keep: false, lead: 0, clear: 0, fate: None, mask: 0, waits: 0, about: [0; 32], before: None }; MAX];
static mut CUR: usize = 0;
const TOP: usize = 0x3f_ffff_f000; const STACK: usize = 1 << 20; const BACK: usize = TOP - STACK - 65536;
fn load(name: &'static str) -> Result<Proc, &'static str> {
    let b = find(name).ok_or("not found")?; let a = b.as_ptr() as usize;
    if b.len() < 64 || &b[..5] != b"\x7fELF\x02" || r16(a + 18) != 243 || r16(a + 16) != 2 { return Err("not a program") }
    let root = space().ok_or("no memory")?; let p = fill(name, b, root); if p.is_err() { drop_space(root, 2) } p }
fn fill(name: &'static str, b: &'static [u8], root: usize) -> Result<Proc, &'static str> { let a = b.as_ptr() as usize;
    let (ph, n) = (r64(a + 32), r16(a + 56));
    for i in 0..n { let p = a + ph + i * 56; if r32(p) != 1 { continue }
        let (fl, o, va, fs, ms) = (r32(p + 4), r64(p + 8), r64(p + 16), r64(p + 32), r64(p + 40));
        if o + fs > b.len() || va + ms > TOP - STACK || fs > ms { return Err("bad program") }
        let perm = V | U | AD | if fl & 4 != 0 { R } else { 0 } | if fl & 2 != 0 { W | R } else { 0 } | if fl & 1 != 0 { X } else { 0 };
        let mut v = va & !4095; while v < va + ms { let e = slot(root, v, true).ok_or("no memory")?;
            unsafe { if *e & V == 0 { *e = page().ok_or("no memory")? >> 12 << 10 } *e |= perm;
                let pa = *e >> 10 << 12; let (s, t) = (v.max(va), (v + 4096).min(va + fs));
                if s < t { core::ptr::copy_nonoverlapping((a + o + s - va) as *const u8, (pa + (s & 4095)) as *mut u8, t - s) } } v += 4096 } }
    for k in 0..STACK / 4096 { unsafe { *slot(root, TOP - (k + 1) * 4096, true).ok_or("no memory")? = page().ok_or("no memory")? >> 12 << 10 | V | U | R | W | AD } }
    unsafe { *slot(root, BACK, true).ok_or("no memory")? = back as *const () as usize >> 12 << 10 | V | U | R | X | AD }
    // argc = 1, argv[0] = the name, no environment, an empty aux vector.
    let sp = TOP - 128; let k = user(root, sp, W).unwrap(); unsafe { let q = k as *mut usize; *q = 1; *q.add(1) = sp + 64; core::ptr::copy_nonoverlapping(name.as_ptr(), (k + 64) as *mut u8, name.len()) }
    let mut f = [0; 32]; f[0] = r64(a + 24); f[2] = sp; unsafe { asm!("fence.i") }
    Ok(Proc { f, stack: 0, on: 0, doomed: false, root, state: State::Ready, pid: new_pid(), parent: INIT, name, ask: NOTHING, server: false, provided: false, keep: false, lead: 0, clear: 0, fate: None, mask: 0, waits: 0, about: [0; 32], before: None })
}
fn start(name: &'static str, server: bool, keep: bool) { match load(name) { Err(e) => { say!("[{}] {}", name, e); }
    Ok(mut p) => unsafe { p.server = server; p.keep = keep; for i in 0..MAX { if PROCS[i].state == State::Free { p.lead = i; PROCS[i] = p; let mut fds = [SHUT; FDS]; fds[..3].fill(0); TEAMS[i] = Team { fds, free_at: AREA, acts: [[0; 3]; 65], alarm: 0, every: 0 }; return } } say!("[{}] too many programs", name); } } }
fn stop(why: &'static str, n: usize) { end(unsafe { CUR }, why, n) }
/// The program of thread `i` ends with all its threads, whatever they do or wait for now.
fn end(i: usize, why: &'static str, n: usize) { unsafe { let l = PROCS[i].lead; let mut busy = false;
    for t in 0..MAX { if PROCS[t].lead != l || matches!(PROCS[t].state, State::Free | State::Dead(_)) { continue }
        // Those on other processors must come into the kernel first; the last one ends the program.
        if PROCS[t].on > 0 && t != CUR { PROCS[t].doomed = true; busy = true } else { silent(t); PROCS[t].state = if t == l { State::Gone(0) } else { State::Free } } }
    if busy { if PROCS[l].fate.is_none() { PROCS[l].fate = Some((why, n)) } return }
    let me = PROCS[l]; if me.parent == INIT { say!("[{}] {} {}", me.name, why, n); }
    asm!("csrw satp, {}", "sfence.vma", in(reg) 8usize << 60 | KERNEL >> 12); drop_space(me.root, 2);
    for e in TEAMS[l].fds { release(e as usize) }
    for p in PROCS.iter_mut() { if p.state != State::Free && p.parent == me.pid { p.parent = NOBODY; if let State::Dead(_) = p.state { p.state = State::Free } } }
    let status = if why == "exit" { n << 8 } else { n };
    PROCS[l].fate = None; PROCS[l].state = if me.parent == INIT || me.parent == NOBODY { State::Free } else { State::Dead(status) };
    if let State::Dead(_) = PROCS[l].state { if let Some(p) = (0..MAX).find(|&i| PROCS[i].pid == me.parent && PROCS[i].state != State::Free) { post(p, 17, me.pid) } }
    if me.keep { start(me.name, true, true) } } }
/// Thread `i` will not answer any more. What a program asked of a server that comes
/// back, it asks again.
fn silent(i: usize) { unsafe { let me = PROCS[i]; for u in 0..2 { if DRIVER[u] == me.pid { let_go(u) } } PROCS[i].ask = NOTHING;
    let was = (1..6).find(|&k| SERVICE[k] == me.pid).unwrap_or(0); if was > 0 { SERVICE[was] = 0; COMING[was] = me.keep }
    for p in PROCS.iter_mut() { match p.state { State::Send(to, _) if to == me.pid => {} State::Receive(from) if from == me.pid as isize => {} _ => continue }
        if p.ask.op != 0 && COMING[was] { p.state = State::Held(was); continue }
        p.f[10] = if p.ask.op != 0 { -5isize } else { -3 } as usize; p.ask = NOTHING; p.state = State::Ready } } }
/// `exit`: this thread ends, and the program with its last one.
fn leave(code: usize) { unsafe { let c = CUR; let l = PROCS[c].lead; let p = PROCS[c];
    if p.clear != 0 && to_user(p.root, p.clear, &[0; 4]) { wake(&p, p.clear, 1); }
    let alone = (0..MAX).all(|t| t == c || PROCS[t].lead != l || matches!(PROCS[t].state, State::Free | State::Gone(_)));
    if alone { return stop("exit", if let State::Gone(first) = PROCS[l].state { first } else { code }) }
    silent(c); PROCS[c].state = if c == l { State::Gone(code) } else { State::Free } } }
/// `clone` as a C library calls it for a thread.
fn thread(p: &Proc, stack: usize, number: usize, tls: usize, clear: usize) -> isize { unsafe { let Some(i) = (0..MAX).find(|&i| PROCS[i].state == State::Free) else { return -11 };
    let mut c = *p; c.pid = new_pid(); if !to_user(p.root, number, &(c.pid as u32).to_le_bytes()) { return -14 }
    c.on = 0; c.f[10] = 0; c.f[2] = stack; c.f[4] = tls; c.parent = NOBODY; c.clear = clear; c.waits = 0; c.keep = false; PROCS[i] = c; c.pid as isize } }
/// Which word this is: programs that share its page mean the same one, others do not.
/// A private page can move, so its address counts, not its place in memory.
fn place(p: &Proc, at: usize) -> (usize, usize) { match slot(p.root, at, false) { Some(s) if unsafe { *s } & SHARED != 0 => (0, unsafe { *s } >> 10 << 12 | at & 4095), _ => (p.lead + 1, at) } }
/// Wake up to `n` that sleep on this word, the one that sleeps longest first.
fn wake(p: &Proc, at: usize, n: usize) -> isize { let (whose, word) = place(p, at); let mut woken = 0; unsafe { while woken < n { let mut best = (usize::MAX, 0);
    for i in 0..MAX { if let State::Futex(w, a, _, since) = PROCS[i].state { if w == whose && a == word && since < best.0 { best = (since, i) } } }
    if best.0 == usize::MAX { break } PROCS[best.1].f[10] = 0; PROCS[best.1].state = State::Ready; woken += 1 } } woken as isize }
fn futex(p: &mut Proc, at: usize, op: usize, v: usize, limit: usize) -> Option<isize> { if at & 3 != 0 { return Some(-22) }
    match op & !128 { 1 => Some(wake(p, at, v & 0x7fff_ffff)), 0 => {
            let until = if limit == 0 { usize::MAX } else { match (from_user(p.root, limit), from_user(p.root, limit.wrapping_add(8))) { (Some(s), Some(n)) => { if s as isize >= 0 && n < 1_000_000_000 { time().saturating_add(s.saturating_mul(10_000_000)).saturating_add(n.div_ceil(100) + 1) } else { return Some(-22) } } _ => return Some(-14) } };
            let Some(word) = user(p.root, at, R) else { return Some(-14) }; if unsafe { *(word as *const u32) } != v as u32 { return Some(-11) }
            let (whose, word) = place(p, at); unsafe { TURN += 1; p.state = State::Futex(whose, word, until, TURN) } None }
        _ => Some(-38) } }
// ---- signals ----
const RESTART: usize = 0x1000_0000; const NODEFER: usize = 0x4000_0000; const RESETHAND: usize = 0x8000_0000;
/// What the frame of a handler holds: 128 bytes about the signal, then 176 to the registers.
const FRAME: usize = 128 + 176 + 32 * 8 + 33 * 8; const REGISTERS: usize = 128 + 176; const MASK: usize = 128 + 40;
/// Signal `sig` for the program at `l`; `about`: who sent it. A thread that waits hears of it.
fn post(l: usize, sig: usize, about: usize) { unsafe { let l = PROCS[l].lead; let [handler, flags, _] = TEAMS[l].acts[sig]; let bit = 1 << (sig - 1);
    let mine = |t: usize| PROCS[t].lead == l && !matches!(PROCS[t].state, State::Free | State::Dead(_) | State::Gone(_));
    let Some(t) = (0..MAX).find(|&t| mine(t) && PROCS[t].mask & bit == 0).or((0..MAX).find(|&t| mine(t))) else { return };
    let p = &mut PROCS[t]; let blocked = p.mask & bit != 0; let nothing = handler == 1 || handler == 0 && matches!(sig, 17 | 18 | 23 | 28);
    if nothing && !blocked { return } if handler == 0 && !blocked { return end(l, "killed", sig) }
    p.waits |= bit; if sig < 32 { p.about[sig] = about } if blocked { return }
    // A wait ends with -4, or begins again after the handler.
    let again = flags & RESTART != 0;
    match p.state { State::Sleep(_) | State::Suspend => p.f[10] = -4isize as usize,
        State::Futex(_, _, until, _) if until != usize::MAX => p.f[10] = -4isize as usize,
        State::Pipe if p.ask.done > 0 => { p.f[10] = p.ask.done; p.ask.done = 0 }
        State::Wait(..) | State::Pipe | State::Key | State::Futex(..) => if again { p.f[0] -= 4 } else { p.f[10] = -4isize as usize }, _ => return }
    p.state = State::Ready } }
/// Before thread `i` goes on: the handlers of what waits for it. `false`: it has ended.
fn handlers(i: usize) -> bool { unsafe { loop { let p = &mut PROCS[i]; let due = p.waits & !p.mask; if due == 0 { return true } let sig = due.trailing_zeros() as usize + 1; p.waits &= !(1 << (sig - 1));
    let [handler, flags, more] = TEAMS[p.lead].acts[sig];
    if handler < 2 { if handler == 1 || matches!(sig, 17 | 18 | 23 | 28) { continue } CUR = i; stop("killed", sig); return false }
    let sp = p.f[2].wrapping_sub(FRAME) & !15; let mut room = [0usize; FRAME / 8]; room[0] = sig; room[2] = if sig < 32 { p.about[sig] } else { 0 }; room[MASK / 8] = p.before.take().unwrap_or(p.mask); room[REGISTERS / 8] = p.f[0]; room[REGISTERS / 8 + 1..REGISTERS / 8 + 32].copy_from_slice(&p.f[1..32]);
    let bytes = core::slice::from_raw_parts(room.as_ptr() as *const u8, FRAME); if !to_user(p.root, sp, bytes) { CUR = i; stop("killed", 11); return false }
    p.f[0] = handler; p.f[1] = BACK; p.f[2] = sp; p.f[10] = sig; p.f[11] = sp; p.f[12] = sp + 128;
    p.mask |= more | if flags & NODEFER == 0 { 1 << (sig - 1) } else { 0 }; p.mask &= !(1 << 8 | 1 << 18); if flags & RESETHAND != 0 { TEAMS[p.lead].acts[sig][0] = 0 } } } }
/// `rt_sigreturn`: everything is again as the frame says.
fn resume(p: &mut Proc) { let at = p.f[2]; for i in 0..32 { match from_user(p.root, at + REGISTERS + i * 8) { Some(v) => p.f[i] = v, None => return stop("killed", 11) } } p.mask = from_user(p.root, at + MASK).unwrap_or(0) & !(1 << 8 | 1 << 18) }
/// The program did something that has a signal: its handler, or its end.
fn fault(p: &mut Proc, sig: usize, at: usize) -> bool { let bit = 1 << (sig - 1); if team(p).acts[sig][0] < 2 || p.mask & bit != 0 { stop("killed", sig); return false } p.waits |= bit; p.about[sig] = at; true }
fn sigaction(p: &Proc, sig: usize, new: usize, old: usize, size: usize) -> isize { if size != 8 || sig < 1 || sig > 64 || new != 0 && (sig == 9 || sig == 19) { return -22 }
    let was = team(p).acts[sig]; let mut to = [0; 3]; if new != 0 { for (i, v) in to.iter_mut().enumerate() { match from_user(p.root, new.wrapping_add(i * 8)) { Some(n) => *v = n, None => return -14 } } }
    if old != 0 { for (i, v) in was.iter().enumerate() { if !to_user(p.root, old.wrapping_add(i * 8), &v.to_le_bytes()) { return -14 } } } if new != 0 { team(p).acts[sig] = to } 0 }
fn sigprocmask(p: &mut Proc, how: usize, new: usize, old: usize, size: usize) -> isize { if size != 8 { return -22 } let was = p.mask;
    if new != 0 { let Some(set) = from_user(p.root, new) else { return -14 }; p.mask = match how { 0 => was | set, 1 => was & !set, 2 => set, _ => return -22 } & !(1 << 8 | 1 << 18) }
    if old != 0 && !to_user(p.root, old, &was.to_le_bytes()) { return -14 } 0 }
/// `setitimer(0, new, old)`: seconds and microseconds, first of every round, then of the first time.
fn setitimer(p: &Proc, which: usize, new: usize) -> isize { if which != 0 { return -22 } let mut v = [0; 4]; for (i, v) in v.iter_mut().enumerate() { match from_user(p.root, new.wrapping_add(i * 8)) { Some(n) => *v = n, None => return -14 } }
    if v[1] >= 1_000_000 || v[3] >= 1_000_000 { return -22 } let units = |s: usize, u: usize| s.saturating_mul(10_000_000).saturating_add(u * 10); let first = units(v[2], v[3]); let t = team(p); t.every = units(v[0], v[1]); t.alarm = if first == 0 { 0 } else { time() + first }; 0 }
/// The clocks that ring now; when the next one does.
fn clocks() -> usize { let now = time(); let mut next = usize::MAX; unsafe { for l in 0..MAX { let t = &mut TEAMS[l]; if t.alarm == 0 || matches!(PROCS[l].state, State::Free | State::Dead(_)) { t.alarm = 0; continue }
    if now >= t.alarm { t.alarm = if t.every > 0 { now + t.every } else { 0 }; post(l, 14, 0) } if TEAMS[l].alarm > 0 { next = next.min(TEAMS[l].alarm) } } } next }
fn kill(pid: isize, sig: usize) -> isize { if sig > 64 { return -22 }
    let Some(i) = (0..MAX).find(|&i| unsafe { PROCS[i].pid as isize == pid && PROCS[i].state != State::Free }) else { return -3 };
    if sig == 9 && !matches!(unsafe { PROCS[i].state }, State::Dead(_)) { end(i, "killed", 9); unsafe { let l = PROCS[i].lead; if PROCS[l].fate.is_some() && PROCS[CUR].lead != l { PROCS[CUR].state = State::Kill(pid as usize) } } } else if sig > 0 { let me = unsafe { PROCS[PROCS[CUR].lead].pid }; post(i, sig, me) } 0 }
/// `wait4` for program `w`: `None` while a child it asks for still runs.
fn reap(w: usize, pid: isize, status: usize) -> Option<isize> { unsafe { let me = PROCS[PROCS[w].lead]; let mut any = false;
    for p in PROCS.iter_mut() { if p.state == State::Free || p.parent != me.pid || pid != -1 && pid != p.pid as isize { continue } any = true;
        if let State::Dead(s) = p.state { if status != 0 && !to_user(me.root, status, &(s as u32).to_le_bytes()) { return Some(-14) } p.state = State::Free; return Some(p.pid as isize) } }
    if any { None } else { Some(-10) } } }
fn fork(p: &Proc) -> isize { unsafe { let Some(i) = (0..MAX).find(|&i| PROCS[i].state == State::Free) else { return -11 };
    // While the copy is made, no page that it shares can be moved away: make room before.
    if ROOM > 0 { let need = weight(p.root, 2) + FEW; while spare() < need { let was = spare(); evict(); if spare() <= was { break } } }
    let Some(root) = page() else { return -12 }; if !copy_space(p.root, root, 2) { drop_space(root, 2); return -12 }
    let mut c = *p; c.on = 0; c.doomed = false; c.root = root; c.f[10] = 0; c.pid = new_pid(); c.parent = PROCS[p.lead].pid; c.lead = i; c.clear = 0; c.waits = 0; TEAMS[i] = TEAMS[p.lead]; TEAMS[i].alarm = 0; PROCS[i] = c;
    for e in TEAMS[i].fds { if e != SHUT { OPEN[e as usize].users += 1 } } c.pid as isize } }
// ---- messages ----
// A message is copied from sender to receiver when both are there. What each of
// them asked for is still in its registers: send(to, address, length),
// receive(from, address, room, sender), call(to, address, length, answer, room).
static mut TURN: usize = 0;
fn alive(pid: isize) -> Option<usize> { unsafe { (0..MAX).find(|&i| PROCS[i].pid as isize == pid && !matches!(PROCS[i].state, State::Free | State::Dead(_) | State::Gone(_))) } }
fn own(root: usize, at: usize, len: usize, need: usize) -> bool { let mut i = 0;
    while i < len { if user(root, at.wrapping_add(i), need).is_none() { return false } i += 4096 - (at.wrapping_add(i) & 4095) } true }
/// Memory of the program with these page tables, or the kernel's own (0).
fn reach(root: usize, at: usize, need: usize) -> Option<usize> { if root == 0 { Some(at) } else { user(root, at, need) } }
fn copy(from: usize, a: usize, to: usize, b: usize, len: usize) { let mut i = 0; while i < len {
    let n = (len - i).min(4096 - (a + i & 4095)).min(4096 - (b + i & 4095));
    let (Some(s), Some(d)) = (reach(from, a + i, R), reach(to, b + i, W)) else { return };
    unsafe { core::ptr::copy(s as *const u8, d as *mut u8, n) } i += n } }
fn deliver(s: usize, r: usize) { unsafe { let (from, to) = (PROCS[s], PROCS[r]);
    // A call that the kernel passes on is sent from, and answered into, its note.
    let (source, start, len) = if from.ask.op != 0 { (0, note(s), from.ask.note) } else { (from.root, from.f[11], from.f[12]) };
    let (sink, at, room) = if to.ask.op != 0 { (0, note(r), 4096) } else if to.f[17] == 502 { (to.root, to.f[13], to.f[14]) } else { (to.root, to.f[11], to.f[12]) };
    copy(source, start, sink, at, len.min(room));
    if to.ask.op == 0 && to.f[17] == 501 && to.f[13] != 0 { to_user(to.root, to.f[13], &from.pid.to_le_bytes()); }
    if to.ask.op != 0 { answered(r) } else { PROCS[r].f[10] = len; PROCS[r].state = State::Ready }
    if from.ask.op != 0 || from.f[17] == 502 { PROCS[s].state = State::Receive(to.pid as isize) } else { PROCS[s].f[10] = 0; PROCS[s].state = State::Ready } } }
/// `Some(result)`, or `None` when the program has to wait. 508 never waits.
fn send(p: Proc) -> Option<isize> { unsafe { let (to, call) = (p.f[10] as isize, p.f[17] == 502);
    if p.f[12] > 4096 { return Some(-90) }
    if !own(p.root, p.f[11], p.f[12], R) || call && !own(p.root, p.f[13], p.f[14], W) { return Some(-14) }
    if to == p.pid as isize { return Some(-35) } let Some(r) = alive(to) else { return Some(-3) };
    match PROCS[r].state { State::Receive(from) if from == -1 || from == p.pid as isize => { deliver(CUR, r); if call { None } else { Some(0) } }
        _ if p.f[17] == 508 => Some(-11),
        _ => { TURN += 1; PROCS[CUR].state = State::Send(to as usize, TURN); None } } } }
fn receive(p: Proc) -> Option<isize> { unsafe { let from = p.f[10] as isize;
    if !own(p.root, p.f[11], p.f[12], W) || p.f[13] != 0 && !own(p.root, p.f[13], 8, W) { return Some(-14) }
    if from == p.pid as isize { return Some(-35) } if from != -1 && alive(from).is_none() { return Some(-3) }
    // Of those who wait to be heard, the one that has waited longest.
    let mut best = (usize::MAX, 0);
    for i in 0..MAX { if let State::Send(to, since) = PROCS[i].state { if to == p.pid && (from == -1 || from == PROCS[i].pid as isize) && since < best.0 { best = (since, i) } } }
    if best.0 == usize::MAX { PROCS[CUR].state = State::Receive(from); return None }
    deliver(best.1, CUR); Some(PROCS[CUR].f[10] as isize) } }
// ---- open files ----
#[derive(Clone, Copy, PartialEq)] enum Kind { Free, Console, File(usize), Read(usize), Write(usize) }
/// One open file: children share it, with its position. 0 is the console.
#[derive(Clone, Copy)] struct Open { kind: Kind, users: usize, at: usize, flags: usize }
static mut OPEN: [Open; 256] = [Open { kind: Kind::Free, users: 0, at: 0, flags: 0 }; 256];
const FDS: usize = 64; const SHUT: u8 = 255; const APPEND: usize = 0x400;
fn number(p: &Proc, fd: usize) -> Option<usize> { let fds = &team(p).fds; if fd < FDS && fds[fd] != SHUT { Some(fds[fd] as usize) } else { None } }
fn lowest(p: &Proc) -> Option<usize> { team(p).fds.iter().position(|e| *e == SHUT) }
fn entry(kind: Kind, flags: usize) -> Option<usize> { unsafe { let e = (1..255).find(|&e| OPEN[e].kind == Kind::Free)?; OPEN[e] = Open { kind, users: 1, at: 0, flags }; Some(e) } }
fn release(e: usize) { unsafe { if e == 0 || e == SHUT as usize { return } let o = &mut OPEN[e]; o.users -= 1; if o.users > 0 { return }
    if let Kind::Read(k) | Kind::Write(k) = o.kind { let q = &mut PIPES[k]; q.ends[matches!(o.kind, Kind::Write(_)) as usize] = false; if q.ends == [false; 2] { for p in q.pages { free(p) } } } o.kind = Kind::Free } }

// ---- calls that a server answers ----
/// What a call still wants: the call's number (0: nothing), the open file (or an
/// `openat`'s flags), the program's buffer, how much of it is done, how much was
/// asked for last, and the length of the note.
#[derive(Clone, Copy)] struct Ask { op: usize, file: usize, ptr: usize, len: usize, done: usize, last: usize, note: usize }
const NOTHING: Ask = Ask { op: 0, file: 0, ptr: 0, len: 0, done: 0, last: 0, note: 0 };
static mut NOTES: [[u8; 4096]; MAX] = [[0; 4096]; MAX];
fn note(i: usize) -> usize { unsafe { core::ptr::addr_of_mut!(NOTES[i]) as usize } }
/// Which program is the console (1), keeps the files (2), drives the disk (3)
/// and the screen (4), and moves pages to the disk (5).
static mut SERVICE: [usize; 6] = [0; 6];
/// Its program was killed or ended, and starts again.
static mut COMING: [bool; 6] = [false; 6];
fn server(k: usize) -> Option<usize> { unsafe { if SERVICE[k] == 0 { None } else { alive(SERVICE[k] as isize) } } }
fn provide(p: &mut Proc, k: usize) -> isize { if k < 1 || k > 5 { return -22 } if server(k).is_some() { return -16 } p.provided = true;
    unsafe { SERVICE[k] = p.pid; COMING[k] = false; for i in 0..MAX { if PROCS[i].state == State::Held(k) { if PROCS[i].ask.op == 0 { done(i, p.pid as isize) } else { ask(i) } } } } 0 }
fn done(i: usize, r: isize) { unsafe { PROCS[i].f[10] = r as usize; PROCS[i].ask = NOTHING; PROCS[i].state = State::Ready } }
/// Send the next message of program `i`'s call.
fn ask(i: usize) { unsafe { let p = &mut PROCS[i]; let a = p.ask; let o = OPEN[if a.op == 63 || a.op == 64 || a.op == 62 { a.file } else { 0 }];
    let (service, name) = match o.kind { Kind::File(n) => (2, n), _ if a.op == 64 => (1, p.f[10]), _ => (2, a.file) };
    let Some(s) = server(service) else { if COMING[service] { p.state = State::Held(service); return } return done(i, -5) };
    let last = (a.len - a.done).min(4064); let carried = if a.op == 63 || a.op == 62 { 0 } else { last };
    let at = if service == 1 || a.op != 63 && a.op != 64 { 0 } else if a.op == 64 && o.flags & APPEND != 0 { usize::MAX } else { o.at };
    *(note(i) as *mut [usize; 4]) = [a.op, name, at, if a.op == 63 { last } else { 0 }];
    copy(p.root, a.ptr + a.done, 0, note(i) + 32, carried);
    p.ask.last = last; p.ask.note = 32 + carried; TURN += 1; p.state = State::Send(PROCS[s].pid, TURN); let me = p.pid as isize;
    if let State::Receive(from) = PROCS[s].state { if from == -1 || from == me { deliver(i, s) } } } }
/// The server's answer is in the note.
fn answered(i: usize) { unsafe { let p = &mut PROCS[i]; let a = p.ask; let [n, second] = *(note(i) as *const [usize; 2]); let r = n as isize;
    if r < 0 { return done(i, if a.done > 0 { a.done as isize } else { r }) }
    match a.op { 63 | 64 => { if a.op == 63 { copy(0, note(i) + 16, p.root, a.ptr + a.done, n) } if a.file != 0 { OPEN[a.file].at = second }
            p.ask.done += n; if n < a.last || a.done + n >= a.len { done(i, (a.done + n) as isize) } else { ask(i) } }
        56 => done(i, match entry(Kind::File(n), a.file) { None => -23, Some(e) => { match lowest(p) { Some(fd) => { team(p).fds[fd] = e as u8; fd as isize } None => { release(e); -24 } } } }),
        62 => { let at = r.wrapping_add(a.ptr as isize); if at >= 0 { OPEN[a.file].at = at as usize } done(i, if at < 0 { -22 } else { at }) }
        _ => done(i, r) } } }
/// The length of a name in the program's memory, which ends with a zero byte.
fn name_len(root: usize, at: usize) -> Option<usize> { (0..256).find_map(|n| match user(root, at.wrapping_add(n), R) { None => Some(None), Some(b) if unsafe { *(b as *const u8) } == 0 => Some(Some(n)), _ => None }).flatten() }

// ---- the drivers of the disk (1) and the screen (2) are programs ----
/// Who has a device's registers (0: nobody), whether the device has called since
/// that program asked last, and whether it may call again.
static mut DRIVER: [usize; 2] = [0; 2]; static mut CALLED: [bool; 2] = [false; 2]; static mut TAKEN: [bool; 2] = [false; 2];
const PLIC: usize = DEVICES + 0x0c00_0000; const UNITS: [usize; 2] = [0x1000_1000, 0x1000_2000];
fn poke(a: usize, v: u32) { unsafe { (a as *mut u32).write_volatile(v) } }
/// Take the interrupt if there is one: the driver hears of it, and the
/// controller sends no more until it asks again.
fn interrupted() { unsafe { let n = ((PLIC + 0x20_1004) as *const u32).read_volatile(); if n == 0 { return } if n > 2 { return poke(PLIC + 0x20_1004, n) } let n = n as usize - 1; TAKEN[n] = true; CALLED[n] = true;
    for p in PROCS.iter_mut() { if p.state == State::Interrupt(n) { CALLED[n] = false; p.f[10] = 0; p.state = State::Ready } } } }
fn again(n: usize) { unsafe { if TAKEN[n] { TAKEN[n] = false; poke(PLIC + 0x20_1004, n as u32 + 1) } } }
/// The driver is gone: its device must not write into memory that others get.
fn let_go(n: usize) { unsafe { poke(DEVICES + UNITS[n] + 0x70, 0); again(n); DRIVER[n] = 0; CALLED[n] = false } }
/// `device`, `dma` and `interrupt`; `None` when the program has to wait.
fn drive(p: &mut Proc, op: usize, a: usize, b: usize) -> Option<isize> { unsafe { if !p.server { return Some(-1) }
    match op { 505 => { if a < 1 || a > 2 { return Some(-22) } if DRIVER[a - 1] != 0 { return Some(-16) } let at = team(p).free_at; let Some(s) = slot(p.root, at, true) else { return Some(-12) };
            *s = UNITS[a - 1] >> 12 << 10 | ASKED | V | R | W | U | AD; team(p).free_at += 2 << 12; DRIVER[a - 1] = p.pid; CALLED[a - 1] = false; Some(at as isize) }
        506 => { if a == 0 || a > 65536 { return Some(-22) } if !own(p.root, b, 8, W) { return Some(-14) } let (at, n) = (team(p).free_at, (a + 4095) >> 12);
            for i in 0..n { if slot(p.root, at + (i << 12), true).is_none() { return Some(-12) } }
            // Pages that were never used lie side by side.
            let first = NEXT; if NEXT + n * 4096 > BUNDLE { return Some(-12) } let kept = FREE; FREE = 0; team(p).free_at += (n + 1) << 12;
            for i in 0..n { *slot(p.root, at + (i << 12), false).unwrap() = page().unwrap() >> 12 << 10 | ASKED | SHARED | V | R | W | U | AD }
            FREE = kept; to_user(p.root, b, &first.to_le_bytes()); Some(at as isize) }
        _ => { if a < 1 || a > 2 { return Some(-22) } let n = a - 1; if DRIVER[n] != p.pid { return Some(-1) } if CALLED[n] { CALLED[n] = false; return Some(0) } p.state = State::Interrupt(n); again(n); None } } } }

// ---- pipes ----
const HOLDS: usize = 65536;
/// `ends`: whether anybody can still read, and write.
#[derive(Clone, Copy)] struct Pipe { pages: [usize; HOLDS / 4096], at: usize, len: usize, ends: [bool; 2] }
static mut PIPES: [Pipe; 64] = [Pipe { pages: [0; HOLDS / 4096], at: 0, len: 0, ends: [false; 2] }; 64];
fn new_pipe() -> Option<usize> { unsafe { let k = (0..64).find(|&k| PIPES[k].ends == [false; 2])?; let q = &mut PIPES[k];
    for n in 0..q.pages.len() { match page() { Some(p) => q.pages[n] = p, None => { for p in &q.pages[..n] { free(*p) } return None } } }
    q.at = 0; q.len = 0; q.ends = [true; 2]; Some(k) } }
/// Copy between a program and the bytes of a pipe from `at` on.
fn pump(q: &Pipe, at: usize, root: usize, ptr: usize, len: usize, into: bool) { let mut i = 0; while i < len { let o = (at + i) % HOLDS; let n = (len - i).min(4096 - (o & 4095)); let k = q.pages[o >> 12] + (o & 4095);
    if into { copy(root, ptr + i, 0, k, n) } else { copy(0, k, root, ptr + i, n) } i += n } }
const BROKEN: isize = isize::MIN;
/// The read or write that program `i` waits in: its result, or `None` to wait on.
fn pipe(i: usize) -> Option<isize> { unsafe { let p = &mut PROCS[i]; let len = p.f[12].min(0x7fff_f000);
    match OPEN[team(p).fds[p.f[10]] as usize].kind {
        Kind::Read(k) => { let q = &mut PIPES[k]; if q.len == 0 { return if q.ends[1] { None } else { Some(0) } }
            let n = q.len.min(len); pump(q, q.at, p.root, p.f[11], n, false); q.at = (q.at + n) % HOLDS; q.len -= n; Some(n as isize) }
        Kind::Write(k) => { let q = &mut PIPES[k]; if !q.ends[0] { return Some(BROKEN) } let room = HOLDS - q.len;
            if len <= 4096 && room < len { return None }
            let n = room.min(len - p.ask.done); pump(q, q.at + q.len, p.root, p.f[11] + p.ask.done, n, true); q.len += n; p.ask.done += n;
            if p.ask.done == len { p.ask.done = 0; Some(len as isize) } else { None } }
        _ => Some(-9) } } }
/// A byte that has come over the serial line.
fn key() -> Option<u8> { let c: isize; unsafe { asm!("ecall", in("a7") 2, lateout("a0") c, lateout("a1") _) } u8::try_from(c).ok() }
fn alive_or_not(pid: usize) -> bool { unsafe { PROCS.iter().any(|p| p.pid == pid && !matches!(p.state, State::Free | State::Dead(_))) } }
fn time() -> usize { let t; unsafe { asm!("rdtime {}", out(reg) t) } t }
fn tick() { let t: usize; unsafe { asm!("rdtime {}", out(reg) t) } sbi(0x54494D45, 0, t + 10_000, 0) }
/// Run program `i` on this processor; the lock is free from here on.
fn go(i: usize) -> ! { unsafe { let h = HART; RUNS[h] = i; let p = &mut PROCS[i]; p.on = h + 1; let (f, root) = (p.f.as_ptr(), p.root); unlock(); enter(f, 8 << 60 | root >> 12, if NEST != 0 { NEST } else { stack(h) }) } }
fn next() -> ! { unsafe { if NEST != 0 { deep() } let h = HART; for p in PROCS.iter_mut() { if p.on == h + 1 { p.on = 0 } }
    // The program that ran here can go on, and end, on another processor.
    asm!("csrw satp, {}", "sfence.vma", in(reg) 8usize << 60 | KERNEL >> 12);
    'scan: loop {
    let mut alive = false; let mut first = clocks(); let now = time();
    for k in 1..=MAX { let i = (CUR + k) % MAX; let counts = !(PROCS[i].server && PROCS[PROCS[i].lead].provided);
        if PROCS[i].on > 0 { alive |= counts; continue }
        match PROCS[i].state { State::Free | State::Dead(_) => continue, State::Send(..) | State::Receive(_) | State::Interrupt(_) | State::Held(_) | State::Gone(_) | State::Suspend | State::Job => { alive |= counts; continue } State::Ready => {}
            State::Futex(_, _, until, _) => { if now < until { alive |= counts; first = first.min(until); continue } PROCS[i].f[10] = -110isize as usize }
            State::Sleep(t) if now < t => { alive |= counts; first = first.min(t); continue } State::Sleep(_) => {}
            State::Key => match key() { None => { alive |= counts; first = first.min(now + 10_000); continue } Some(c) => { to_user(PROCS[i].root, PROCS[i].f[11], &[c]); PROCS[i].f[10] = 1 } },
            State::Kill(pid) => if alive_or_not(pid) { alive |= counts; continue } else { PROCS[i].f[10] = 0 },
            State::Pipe => match pipe(i) { None => { alive |= counts; continue } Some(BROKEN) => { PROCS[i].f[10] = -32isize as usize; PROCS[i].state = State::Ready; post(i, 13, 0); continue 'scan } Some(r) => PROCS[i].f[10] = r as usize },
            State::Wait(pid, status) => match reap(i, pid, status) { None => { alive |= counts; continue } Some(r) => PROCS[i].f[10] = r as usize } }
        PROCS[i].state = State::Ready; if !handlers(i) { continue 'scan } go(i) }
    // Everybody sleeps: so does this processor, until the first one is due; where
    // there are others, they can have work for it soon.
    if alive { if COUNT > 1 { first = first.min(now + 10_000) } sbi(0x54494D45, 0, first, 0); unlock(); asm!("wfi"); lock(h); tick(); interrupted(); continue }
    if !step() { off(false) } } } }

fn print(root: usize, ptr: usize, len: usize) -> isize { let mut done = 0;
    // All of the buffer is checked before a byte is printed.
    while done < len { if user(root, ptr.wrapping_add(done), R).is_none() { return -14 } done += 4096 - (ptr.wrapping_add(done) & 4095) }
    done = 0; while done < len { let v = ptr + done; let n = (4096 - (v & 4095)).min(len - done); put(bytes(user(root, v, R).unwrap(), n)); done += n } len as isize }
/// `read` and `write`; `None` when the program has to wait.
fn transfer(p: &mut Proc, op: usize) -> Option<isize> { unsafe { let (ptr, len) = (p.f[11], p.f[12].min(0x7fff_f000)); let Some(e) = number(p, p.f[10]) else { return Some(-9) }; let o = OPEN[e];
    let open = match o.kind { Kind::Console => true, Kind::Read(_) => op == 63, Kind::Write(_) => op == 64, _ => if op == 63 { o.flags & 3 != 1 } else { o.flags & 3 != 0 } };
    if !open { return Some(-9) }
    if o.kind == Kind::Console { if op == 63 { if !own(p.root, ptr, len, W) { return Some(-14) } if len == 0 { return Some(0) } p.state = State::Key; return None } if server(1).is_none_or(|s| PROCS[s].pid == p.pid) { return Some(print(p.root, ptr, len)) } }
    if !own(p.root, ptr, len, if op == 63 { W } else { R }) { return Some(-14) } if len == 0 { return Some(0) }
    if let Kind::Read(_) | Kind::Write(_) = o.kind { p.ask.done = 0; p.state = State::Pipe; return None }
    p.ask = Ask { op, file: e, ptr, len, ..NOTHING }; ask(CUR); None } }
/// `openat` and `unlinkat`.
fn by_name(p: &mut Proc, op: usize, at: usize, flags: usize) -> Option<isize> { let Some(len) = name_len(p.root, at) else { return Some(-14) }; if op == 56 && lowest(p).is_none() { return Some(-24) }
    p.ask = Ask { op, file: flags, ptr: at, len, ..NOTHING }; unsafe { ask(CUR) } None }
fn seek(p: &mut Proc, fd: usize, by: usize, whence: usize) -> Option<isize> { unsafe { let Some(e) = number(p, fd) else { return Some(-9) }; let Kind::File(_) = OPEN[e].kind else { return Some(-29) };
    let from = match whence { 0 => 0, 1 => OPEN[e].at, 2 => { p.ask = Ask { op: 62, file: e, ptr: by, ..NOTHING }; ask(CUR); return None } _ => return Some(-22) };
    let at = (from as isize).wrapping_add(by as isize); if at < 0 { return Some(-22) } OPEN[e].at = at as usize; Some(at) } }
fn pipe2(p: &mut Proc, at: usize, flags: usize) -> isize { if flags != 0 { return -22 } if !own(p.root, at, 8, W) { return -14 }
    if team(p).fds.iter().filter(|e| **e == SHUT).count() < 2 { return -24 } let Some(k) = new_pipe() else { return -23 };
    let mut fds = [0u8; 8]; for (n, kind) in [Kind::Read(k), Kind::Write(k)].into_iter().enumerate() { let (Some(e), Some(fd)) = (entry(kind, 0), lowest(p)) else { return -23 }; team(p).fds[fd] = e as u8; fds[n * 4] = fd as u8 }
    to_user(p.root, at, &fds); 0 }
fn dup3(p: &mut Proc, old: usize, new: usize, flags: usize) -> isize { if old == new || flags != 0 { return -22 } let Some(e) = number(p, old) else { return -9 }; if new >= FDS { return -9 }
    if let Some(gone) = number(p, new) { release(gone) } team(p).fds[new] = e as u8; unsafe { OPEN[e].users += 1 } new as isize }
fn call(p: &mut Proc) -> bool { let (a0, a1, a2) = (p.f[10], p.f[11], p.f[12]); p.f[0] += 4;
    let r = match p.f[17] { op @ (63 | 64) => match transfer(p, op) { Some(r) => r, None => return true },
        56 => match by_name(p, 56, a1, a2) { Some(r) => r, None => return true }, 35 => match by_name(p, 35, a1, 0) { Some(r) => r, None => return true },
        57 => match number(p, a0) { Some(e) => { release(e); team(p).fds[a0] = SHUT; 0 } None => -9 }, 62 => match seek(p, a0, a1, a2) { Some(r) => r, None => return true },
        59 => pipe2(p, a0, a1), 24 => dup3(p, a0, a1, a2), 503 => provide(p, a0), 129 => { let r = kill(a0 as isize, a1); if p.state != State::Ready { return true } r }
        504 => if a0 < 1 || a0 > 4 { -22 } else { match server(a0) { Some(s) => unsafe { PROCS[s].pid as isize }, None if unsafe { COMING[a0] } => { p.state = State::Held(a0); return true } None => -3 } },
        520 => { let r = swap(p, a0, a1, a2); if r == 0 { return true } r }
        op @ 505..=507 => match drive(p, op, a0, a1) { Some(r) => r, None => return true }, 93 => { leave(a0 & 255); return true } 94 => { stop("exit", a0 & 255); return true } 124 => { p.f[10] = 0; return true }
        113 => { let t: usize; unsafe { asm!("rdtime {}", out(reg) t) } if a0 > 1 { -22 } else { let mut v = [0; 16];
            v[..8].copy_from_slice(&(t / 10_000_000).to_le_bytes()); v[8..].copy_from_slice(&(t % 10_000_000 * 100).to_le_bytes());
            if to_user(p.root, a1, &v) { 0 } else { -14 } } }
        115 => if a0 > 1 || a1 != 0 { -22 } else { match (from_user(p.root, a2), from_user(p.root, a2.wrapping_add(8))) { (Some(s), Some(n)) => {
            if (s as isize) < 0 || n >= 1_000_000_000 { -22 } else { p.f[10] = 0;
                p.state = State::Sleep(time().saturating_add(s.saturating_mul(10_000_000)).saturating_add(n.div_ceil(100) + 1)); return true } } _ => -14 } },
        500 | 502 | 508 => match send(*p) { Some(r) => r, None => return true }, 501 => match receive(*p) { Some(r) => r, None => return true },
        134 => sigaction(p, a0, a1, a2, p.f[13]), 135 => sigprocmask(p, a0, a1, a2, p.f[13]), 136 => if a1 != 8 { -22 } else if to_user(p.root, a0, &p.waits.to_le_bytes()) { 0 } else { -14 },
        139 => { resume(p); return p.state != State::Ready } 103 => setitimer(p, a0, a1),
        133 => if a1 != 8 { -22 } else { match from_user(p.root, a0) { None => -14, Some(set) => { p.before = Some(p.mask); p.mask = set & !(1 << 8 | 1 << 18); if p.waits & !p.mask == 0 { p.state = State::Suspend; return true } -4 } } },
        172 => unsafe { PROCS[p.lead].pid as isize }, 173 => unsafe { PROCS[p.lead].parent as isize }, 178 => p.pid as isize,
        220 => if a0 == 0x3d0f00 { thread(p, a1, a2, p.f[13], p.f[14]) } else if a0 != 17 || a1 != 0 { -22 } else { fork(p) },
        98 => match futex(p, a0, a1, a2, p.f[13]) { Some(r) => r, None => return true },
        260 => { match unsafe { reap(CUR, a0 as isize, a1) } { Some(r) => r, None if a2 & 1 != 0 => 0, None => { p.state = State::Wait(a0 as isize, a1); return true } } }
        222 => mmap(p, a1, a2, p.f[13]), 215 => munmap(p, a0, a1), 233 => discard(p, a0, a1, a2), 226 => mprotect(p, a0, a1, a2),
        _ => -38 }; p.f[10] = r as usize; false }
#[no_mangle] extern "C" fn on_trap(_f: *mut usize) -> ! { let (cause, status): (usize, usize); unsafe { asm!("csrr {}, scause", "csrr {}, sstatus", out(reg) cause, out(reg) status) }
    if status & 0x100 != 0 { let (e, v): (usize, usize); unsafe { asm!("csrr {}, sepc", "csrr {}, stval", out(reg) e, out(reg) v) } panic!("trap {} at {:x} value {:x}", cause, e, v) }
    lock((unsafe { *_f.add(32) } + 65535 - stack(0)) / 65536);
    let p = unsafe { &mut *core::ptr::addr_of_mut!(PROCS[CUR]) }; if p.doomed { if cause == 0x8000_0000_0000_0005 { tick() } p.doomed = false; let (why, n) = unsafe { PROCS[p.lead].fate.unwrap_or(("killed", 9)) }; stop(why, n); next() } let mut again = true; let at: usize; unsafe { asm!("csrr {}, stval", out(reg) at) }
    let need = match cause { 12 => X, 13 => R, _ => W };
    match cause { 12 | 13 | 15 if user(p.root, at, need).is_some() => {} 12 | 13 | 15 if starved(p.root, at, need) => { stop("killed", 9); again = false } 0x8000_0000_0000_0005 => { tick(); again = false } 0x8000_0000_0000_0009 => { interrupted(); again = false } 8 => again = !call(p), 2 => again = fault(p, 4, p.f[0]), 3 => again = fault(p, 5, p.f[0]), _ => again = fault(p, 11, at) }
    if again && handlers(unsafe { CUR }) { go(unsafe { CUR }) } next() }

// ---- init: `list`, `run a`, `together a b c`, `server a`, `keep a` ----
static mut AT: usize = 0;
/// The names of a `run`, `server` or `keep` line whose turn has not come yet.
static mut WAITING: &str = ""; static mut SERVERS: (bool, bool) = (false, false);
fn step() -> bool { let s = find("init").expect("no init"); unsafe {
    let mut w = WAITING.split_ascii_whitespace(); if let Some(n) = w.next() { WAITING = &WAITING[n.as_ptr() as usize - WAITING.as_ptr() as usize + n.len()..]; start(n, SERVERS.0, SERVERS.1); return true }
    if AT >= s.len() { return false }
    let e = s[AT..].iter().position(|&c| c == b'\n').map_or(s.len(), |n| AT + n); let line = core::str::from_utf8(&s[AT..e]).unwrap_or(""); AT = e + 1;
    let mut w = line.split_ascii_whitespace(); match w.next() { None => {} 
        Some("list") => for (n, b) in entries() { let h = b.iter().fold(0xcbf29ce484222325u64, |h, &c| (h ^ c as u64).wrapping_mul(0x100000001b3)); say!("{} {} {:016x}", n, b.len(), h); },
        Some(c @ ("run" | "server" | "keep")) => { SERVERS = (c != "run", c == "keep"); WAITING = line.trim_start().strip_prefix(c).unwrap_or("") } Some("together") => for n in w { start(n, false, false) }, Some(c) => { say!("init: unknown command {}", c); } } } true }
fn ready() { unsafe { asm!("csrw stvec, {}", "csrs sie, {}", "csrc sstatus, {}", in(reg) trap as usize, in(reg) 0x220usize, in(reg) 0x100usize); COUNT += 1 } }
/// The processors that the first one started; `wfi` lets them wait for work.
#[no_mangle] extern "C" fn joined(h: usize) -> ! { lock(h); ready(); tick(); next() }
#[no_mangle] extern "C" fn kmain(h: usize) -> ! { let _ = RAM_END; lock(h); ready();
    unsafe { OPEN[0].kind = Kind::Console } for (a, v) in [(4, 1), (8, 1), (0x2080, 6), (0x20_1000, 0)] { poke(PLIC - DEVICES + a, v) } unsafe { KERNEL = space().unwrap(); asm!("csrw satp, {}", "sfence.vma", in(reg) 8usize << 60 | KERNEL >> 12) } say!("sdb-os: ready"); tick();
    // Those that do not exist give an error.
    for other in 0..HARTS { if other != h { unsafe { asm!("ecall", in("a7") 0x48534Dusize, in("a6") 0usize, inlateout("a0") other => _, inlateout("a1") second as usize => _, in("a2") stack(other)) } } }
    next() }
