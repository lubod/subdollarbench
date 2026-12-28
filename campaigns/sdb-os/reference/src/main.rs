//! Reference microkernel, tickets 0-10: the bundle, programs in user mode, page
//! tables, checked calls, a timer that shares the processor, sleeping, copies
//! of a program, memory on request, messages, shared memory.
#![no_std]
#![no_main]
use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
global_asm!(
    ".section .text.entry", ".globl _start", "_start:",
    "la sp, _stack", "la t0, _bss", "la t1, _ebss",
    "1: bgeu t0, t1, 2f", "sd zero, 0(t0)", "addi t0, t0, 8", "j 1b", "2: call kmain",
    ".align 4", ".globl trap", "trap:",
    "csrrw a0, sscratch, a0",
    "sd ra, 8(a0)", "sd sp, 16(a0)", "sd gp, 24(a0)", "sd tp, 32(a0)", "sd t0, 40(a0)", "sd t1, 48(a0)", "sd t2, 56(a0)", "sd s0, 64(a0)", "sd s1, 72(a0)",
    "sd a1, 88(a0)", "sd a2, 96(a0)", "sd a3, 104(a0)", "sd a4, 112(a0)", "sd a5, 120(a0)", "sd a6, 128(a0)", "sd a7, 136(a0)",
    "sd s2, 144(a0)", "sd s3, 152(a0)", "sd s4, 160(a0)", "sd s5, 168(a0)", "sd s6, 176(a0)", "sd s7, 184(a0)", "sd s8, 192(a0)", "sd s9, 200(a0)", "sd s10, 208(a0)", "sd s11, 216(a0)",
    "sd t3, 224(a0)", "sd t4, 232(a0)", "sd t5, 240(a0)", "sd t6, 248(a0)",
    "csrr t0, sscratch", "sd t0, 80(a0)", "csrr t0, sepc", "sd t0, 0(a0)",
    "la sp, _stack", "call on_trap",
    ".globl enter", "enter:", // a0 = frame, a1 = satp
    "csrw satp, a1", "sfence.vma", "ld t0, 0(a0)", "csrw sepc, t0", "csrw sscratch, a0",
    "ld ra, 8(a0)", "ld sp, 16(a0)", "ld gp, 24(a0)", "ld tp, 32(a0)", "ld t0, 40(a0)", "ld t1, 48(a0)", "ld t2, 56(a0)", "ld s0, 64(a0)", "ld s1, 72(a0)",
    "ld a1, 88(a0)", "ld a2, 96(a0)", "ld a3, 104(a0)", "ld a4, 112(a0)", "ld a5, 120(a0)", "ld a6, 128(a0)", "ld a7, 136(a0)",
    "ld s2, 144(a0)", "ld s3, 152(a0)", "ld s4, 160(a0)", "ld s5, 168(a0)", "ld s6, 176(a0)", "ld s7, 184(a0)", "ld s8, 192(a0)", "ld s9, 200(a0)", "ld s10, 208(a0)", "ld s11, 216(a0)",
    "ld t3, 224(a0)", "ld t4, 232(a0)", "ld t5, 240(a0)", "ld t6, 248(a0)", "ld a0, 80(a0)", "sret"
);
extern "C" { fn trap(); fn enter(frame: *const usize, satp: usize) -> !; static _end: u8; }

fn sbi(ext: usize, fid: usize, a: usize, b: usize) { unsafe { asm!("ecall", in("a7") ext, in("a6") fid, inlateout("a0") a => _, inlateout("a1") b => _, out("a2") _, out("a3") _, out("a4") _, out("a5") _) } }
fn put(s: &[u8]) { for &c in s { sbi(1, 0, c as usize, 0) } }
fn off(fail: bool) -> ! { sbi(0x53525354, 0, 0, fail as usize); loop {} }
struct Out; impl Write for Out { fn write_str(&mut self, s: &str) -> fmt::Result { put(s.as_bytes()); Ok(()) } }
macro_rules! say { ($($t:tt)*) => { let _ = writeln!(Out, $($t)*); } }
#[panic_handler] fn panic(i: &core::panic::PanicInfo) -> ! { say!("kernel panic: {}", i); off(true) }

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
static mut NEXT: usize = 0; static mut FREE: usize = 0;
fn page() -> Option<usize> { unsafe {
    let p = if FREE != 0 { let p = FREE; FREE = *(p as *const usize); p } else {
        if NEXT == 0 { NEXT = (&_end as *const u8 as usize + 4095) & !4095 }
        if NEXT + 4096 > BUNDLE { return None } NEXT += 4096; NEXT - 4096 };
    core::ptr::write_bytes(p as *mut u8, 0, 4096); USERS[(p - RAM) >> 12] = 1; Some(p) } }
/// How many page tables name each page: more than one for shared memory.
const RAM: usize = 0x8000_0000; static mut USERS: [u16; (RAM_END - RAM) >> 12] = [0; (RAM_END - RAM) >> 12];
fn free(p: usize) { unsafe { let n = &mut USERS[(p - RAM) >> 12]; *n -= 1; if *n == 0 { *(p as *mut usize) = FREE; FREE = p } } }
const V: usize = 1; const R: usize = 2; const W: usize = 4; const X: usize = 8; const U: usize = 16; const AD: usize = 0xc0;
// Two bits the hardware ignores: a page the program asked for (it gets memory
// when it is first touched), and one that holds memory but allows nothing.
const ASKED: usize = 0x100; const HELD: usize = 0x200;
// The `global` bit, which changes nothing here (every switch flushes all): a
// page that the children share instead of copying it.
const SHARED: usize = 0x20;
fn slot(root: usize, va: usize, make: bool) -> Option<*mut usize> { unsafe {
    let mut t = root;
    for l in [2usize, 1] { let e = (t as *mut usize).add(va >> (12 + 9 * l) & 511);
        if *e & V == 0 { if !make { return None } *e = page()? >> 12 << 10 | V }
        if *e & (R | W | X) != 0 { return None } t = *e >> 10 << 12 }
    Some((t as *mut usize).add(va >> 12 & 511)) } }
/// The physical address of a user byte the program itself may read or write.
fn user(root: usize, va: usize, need: usize) -> Option<usize> {
    if va >= 1 << 38 { return None } let s = slot(root, va, false)?;
    unsafe { if *s & (V | HELD | ASKED) == ASKED && *s & need == need { *s = page()? >> 12 << 10 | *s | V | U | AD } } let e = unsafe { *s };
    if e & (V | U | need) == V | U | need { Some((e >> 10 << 12) + (va & 4095)) } else { None } }
fn space() -> Option<usize> { let root = page()?; unsafe { *(root as *mut usize).add(2) = 0x8000_0000usize >> 12 << 10 | V | R | W | X | AD } Some(root) }
fn drop_space(t: usize, level: usize) { for i in 0..512 { let e = unsafe { *(t as *const usize).add(i) };
    if e & (V | HELD) != 0 && !(level == 2 && e & R != 0) { let p = e >> 10 << 12; if level > 0 { drop_space(p, level - 1) } else { free(p) } } } free(t) }

/// Copy the tables and the program's pages; `false` when memory ran out.
fn copy_space(from: usize, to: usize, level: usize) -> bool { for i in 0..512 { unsafe {
    let e = *(from as *const usize).add(i); let new = (to as *mut usize).add(i);
    if level == 2 && e & R != 0 || e & (V | HELD) == 0 { *new = e; continue }
    if level == 0 && e & SHARED != 0 { *new = e; USERS[((e >> 10 << 12) - RAM) >> 12] += 1; continue }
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
    let (at, n) = (p.free_at, (len + 4095) >> 12); p.free_at += (n + 1) << 12;
    for i in 0..n { match slot(p.root, at + (i << 12), true) { Some(s) => unsafe { *s = ASKED | perms(prot);
        // Shared memory exists at once: otherwise parent and child could each get a page of their own.
        if flags == 0x21 { let Some(q) = page() else { munmap(p, at, len); return -12 }; *s = q >> 12 << 10 | ASKED | SHARED | if perms(prot) == 0 { HELD } else { perms(prot) | V | U | AD } } }, None => { munmap(p, at, len); return -12 } } } at as isize }
fn pages(at: usize, len: usize) -> Option<usize> { if at & 4095 != 0 || len >= 1 << 38 || at >= 1 << 38 { None } else { Some((len + 4095) >> 12) } }
fn munmap(p: &mut Proc, at: usize, len: usize) -> isize {
    let Some(n) = pages(at, len) else { return -22 }; if n == 0 { return -22 }
    for i in 0..n { if let Some(s) = slot(p.root, at + (i << 12), false) { unsafe { if *s & (V | HELD) != 0 { free(*s >> 10 << 12) } *s = 0 } } } 0 }
fn mprotect(p: &mut Proc, at: usize, len: usize, prot: usize) -> isize {
    let Some(n) = pages(at, len) else { return -22 };
    for i in 0..n { match slot(p.root, at + (i << 12), false) { Some(s) if unsafe { *s } != 0 => unsafe {
        let held = *s & (V | HELD) != 0; let to = perms(prot);
        *s = *s >> 10 << 10 | *s & SHARED | ASKED | to | if !held { 0 } else if to == 0 { HELD } else { V | U | AD } }, _ => return -12 } } 0 }

// ---- programs ----
#[repr(C)] #[derive(Clone, Copy)] struct Proc { f: [usize; 32], root: usize, state: State, pid: usize, parent: usize, free_at: usize, name: &'static str }
#[derive(Clone, Copy, PartialEq)] enum State { Free, Ready, Sleep(usize), Wait(isize, usize), Dead(usize),
    /// Waits until this program takes its message; the number says since when.
    Send(usize, usize),
    /// Waits for a message of this program, or of any (-1).
    Receive(isize) }
/// The parent of a program that `init` started, and of one whose parent is gone.
const INIT: usize = 0; const NOBODY: usize = usize::MAX;
const MAX: usize = 64; static mut PIDS: usize = 0;
fn new_pid() -> usize { unsafe { PIDS += 1; PIDS } }
static mut PROCS: [Proc; MAX] = [Proc { f: [0; 32], root: 0, state: State::Free, pid: 0, parent: 0, free_at: 0, name: "" }; MAX];
static mut CUR: usize = 0;
const TOP: usize = 0x3f_ffff_f000; const STACK: usize = 1 << 20;
fn load(name: &'static str) -> Result<Proc, &'static str> {
    let b = find(name).ok_or("not found")?; let a = b.as_ptr() as usize;
    if b.len() < 64 || &b[..5] != b"\x7fELF\x02" || r16(a + 18) != 243 || r16(a + 16) != 2 { return Err("not a program") }
    let root = space().ok_or("no memory")?;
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
    // argc = 1, argv[0] = the name, no environment, an empty aux vector.
    let sp = TOP - 128; let k = user(root, sp, W).unwrap(); unsafe { let q = k as *mut usize; *q = 1; *q.add(1) = sp + 64; core::ptr::copy_nonoverlapping(name.as_ptr(), (k + 64) as *mut u8, name.len()) }
    let mut f = [0; 32]; f[0] = r64(a + 24); f[2] = sp; unsafe { asm!("fence.i") }
    Ok(Proc { f, root, state: State::Ready, pid: new_pid(), parent: INIT, free_at: 0x20_0000_0000, name })
}
fn start(name: &'static str) { match load(name) { Err(e) => { say!("[{}] {}", name, e); }
    Ok(p) => unsafe { for i in 0..MAX { if PROCS[i].state == State::Free { PROCS[i] = p; return } } say!("[{}] too many programs", name); } } }
fn stop(why: &str, n: usize) { unsafe { let me = PROCS[CUR]; if me.parent == INIT { say!("[{}] {} {}", me.name, why, n); }
    asm!("csrw satp, zero", "sfence.vma"); drop_space(me.root, 2);
    for p in PROCS.iter_mut() { if p.state != State::Free && p.parent == me.pid { p.parent = NOBODY; if let State::Dead(_) = p.state { p.state = State::Free } } }
    // Whoever waits for this program will not hear from it.
    for p in PROCS.iter_mut() { match p.state { State::Send(to, _) if to == me.pid => {} State::Receive(from) if from == me.pid as isize => {} _ => continue }
        p.f[10] = -3isize as usize; p.state = State::Ready }
    let status = if why == "exit" { n << 8 } else { n };
    PROCS[CUR].state = if me.parent == INIT || me.parent == NOBODY { State::Free } else { State::Dead(status) } } }
/// `wait4` for program `w`: `None` while a child it asks for still runs.
fn reap(w: usize, pid: isize, status: usize) -> Option<isize> { unsafe { let me = PROCS[w]; let mut any = false;
    for p in PROCS.iter_mut() { if p.state == State::Free || p.parent != me.pid || pid != -1 && pid != p.pid as isize { continue } any = true;
        if let State::Dead(s) = p.state { if status != 0 && !to_user(me.root, status, &(s as u32).to_le_bytes()) { return Some(-14) } p.state = State::Free; return Some(p.pid as isize) } }
    if any { None } else { Some(-10) } } }
fn fork(p: &Proc) -> isize { unsafe { let Some(i) = (0..MAX).find(|&i| PROCS[i].state == State::Free) else { return -11 };
    let Some(root) = page() else { return -12 }; if !copy_space(p.root, root, 2) { drop_space(root, 2); return -12 }
    let mut c = *p; c.root = root; c.f[10] = 0; c.pid = new_pid(); c.parent = p.pid; PROCS[i] = c; c.pid as isize } }
// ---- messages ----
// A message is copied from sender to receiver when both are there. What each of
// them asked for is still in its registers: send(to, address, length),
// receive(from, address, room, sender), call(to, address, length, answer, room).
static mut TURN: usize = 0;
fn alive(pid: isize) -> Option<usize> { unsafe { (0..MAX).find(|&i| PROCS[i].pid as isize == pid && !matches!(PROCS[i].state, State::Free | State::Dead(_))) } }
fn own(root: usize, at: usize, len: usize, need: usize) -> bool { let mut i = 0;
    while i < len { if user(root, at.wrapping_add(i), need).is_none() { return false } i += 4096 - (at.wrapping_add(i) & 4095) } true }
fn copy(from: usize, a: usize, to: usize, b: usize, len: usize) { let mut i = 0; while i < len {
    let n = (len - i).min(4096 - (a + i & 4095)).min(4096 - (b + i & 4095));
    let (Some(s), Some(d)) = (user(from, a + i, R), user(to, b + i, W)) else { return };
    unsafe { core::ptr::copy(s as *const u8, d as *mut u8, n) } i += n } }
fn deliver(s: usize, r: usize) { unsafe { let (from, to) = (PROCS[s], PROCS[r]);
    let (at, room) = if to.f[17] == 502 { (to.f[13], to.f[14]) } else { (to.f[11], to.f[12]) };
    copy(from.root, from.f[11], to.root, at, from.f[12].min(room));
    if to.f[17] == 501 && to.f[13] != 0 { to_user(to.root, to.f[13], &from.pid.to_le_bytes()); }
    PROCS[r].f[10] = from.f[12]; PROCS[r].state = State::Ready;
    if from.f[17] == 502 { PROCS[s].state = State::Receive(to.pid as isize) } else { PROCS[s].f[10] = 0; PROCS[s].state = State::Ready } } }
/// `Some(result)`, or `None` when the program has to wait.
fn send(p: Proc) -> Option<isize> { unsafe { let (to, call) = (p.f[10] as isize, p.f[17] == 502);
    if p.f[12] > 4096 { return Some(-90) }
    if !own(p.root, p.f[11], p.f[12], R) || call && !own(p.root, p.f[13], p.f[14], W) { return Some(-14) }
    if to == p.pid as isize { return Some(-35) } let Some(r) = alive(to) else { return Some(-3) };
    match PROCS[r].state { State::Receive(from) if from == -1 || from == p.pid as isize => { deliver(CUR, r); if call { None } else { Some(0) } }
        _ => { TURN += 1; PROCS[CUR].state = State::Send(to as usize, TURN); None } } } }
fn receive(p: Proc) -> Option<isize> { unsafe { let from = p.f[10] as isize;
    if !own(p.root, p.f[11], p.f[12], W) || p.f[13] != 0 && !own(p.root, p.f[13], 8, W) { return Some(-14) }
    if from == p.pid as isize { return Some(-35) } if from != -1 && alive(from).is_none() { return Some(-3) }
    // Of those who wait to be heard, the one that has waited longest.
    let mut best = (usize::MAX, 0);
    for i in 0..MAX { if let State::Send(to, since) = PROCS[i].state { if to == p.pid && (from == -1 || from == PROCS[i].pid as isize) && since < best.0 { best = (since, i) } } }
    if best.0 == usize::MAX { PROCS[CUR].state = State::Receive(from); return None }
    deliver(best.1, CUR); Some(PROCS[CUR].f[10] as isize) } }
fn time() -> usize { let t; unsafe { asm!("rdtime {}", out(reg) t) } t }
fn tick() { let t: usize; unsafe { asm!("rdtime {}", out(reg) t) } sbi(0x54494D45, 0, t + 10_000, 0) }
fn next() -> ! { unsafe { loop {
    let mut alive = false; let mut first = usize::MAX; let now = time();
    for k in 1..=MAX { let i = (CUR + k) % MAX;
        match PROCS[i].state { State::Free | State::Dead(_) => continue, State::Send(..) | State::Receive(_) => { alive = true; continue } State::Ready => {}
            State::Sleep(t) if now < t => { alive = true; first = first.min(t); continue } State::Sleep(_) => {}
            State::Wait(pid, status) => match reap(i, pid, status) { None => { alive = true; continue } Some(r) => PROCS[i].f[10] = r as usize } }
        PROCS[i].state = State::Ready; CUR = i; let p = &PROCS[i]; enter(p.f.as_ptr(), 8 << 60 | p.root >> 12) }
    // Everybody sleeps: so does the machine, until the first one is due.
    if alive { sbi(0x54494D45, 0, first, 0); asm!("wfi"); tick(); continue }
    if !step() { off(false) } } } }

fn write(root: usize, fd: usize, ptr: usize, len: usize) -> isize {
    if fd != 1 && fd != 2 { return -9 } let len = len.min(0x7fff_f000); let mut done = 0;
    // All of the buffer is checked before a byte is printed.
    while done < len { if user(root, ptr.wrapping_add(done), R).is_none() { return -14 } done += 4096 - (ptr.wrapping_add(done) & 4095) }
    done = 0; while done < len { let v = ptr + done; let n = (4096 - (v & 4095)).min(len - done); put(bytes(user(root, v, R).unwrap(), n)); done += n } len as isize }
fn call(p: &mut Proc) -> bool { let (a0, a1, a2) = (p.f[10], p.f[11], p.f[12]); p.f[0] += 4;
    let r = match p.f[17] { 64 => write(p.root, a0, a1, a2), 93 | 94 => { stop("exit", a0 & 255); return true } 124 => { p.f[10] = 0; return true }
        113 => { let t: usize; unsafe { asm!("rdtime {}", out(reg) t) } if a0 > 1 { -22 } else { let mut v = [0; 16];
            v[..8].copy_from_slice(&(t / 10_000_000).to_le_bytes()); v[8..].copy_from_slice(&(t % 10_000_000 * 100).to_le_bytes());
            if to_user(p.root, a1, &v) { 0 } else { -14 } } }
        115 => if a0 > 1 || a1 != 0 { -22 } else { match (from_user(p.root, a2), from_user(p.root, a2.wrapping_add(8))) { (Some(s), Some(n)) => {
            if (s as isize) < 0 || n >= 1_000_000_000 { -22 } else { p.f[10] = 0;
                p.state = State::Sleep(time().saturating_add(s.saturating_mul(10_000_000)).saturating_add(n.div_ceil(100) + 1)); return true } } _ => -14 } },
        500 | 502 => match send(*p) { Some(r) => r, None => return true }, 501 => match receive(*p) { Some(r) => r, None => return true },
        172 => p.pid as isize, 173 => p.parent as isize,
        220 => if a0 != 17 || a1 != 0 { -22 } else { fork(p) },
        260 => { match unsafe { reap(CUR, a0 as isize, a1) } { Some(r) => r, None if a2 & 1 != 0 => 0, None => { p.state = State::Wait(a0 as isize, a1); return true } } }
        222 => mmap(p, a1, a2, p.f[13]), 215 => munmap(p, a0, a1), 226 => mprotect(p, a0, a1, a2),
        _ => -38 }; p.f[10] = r as usize; false }
#[no_mangle] extern "C" fn on_trap(_f: *mut usize) -> ! { let (cause, status): (usize, usize); unsafe { asm!("csrr {}, scause", "csrr {}, sstatus", out(reg) cause, out(reg) status) }
    if status & 0x100 != 0 { let (e, v): (usize, usize); unsafe { asm!("csrr {}, sepc", "csrr {}, stval", out(reg) e, out(reg) v) } panic!("trap {} at {:x} value {:x}", cause, e, v) }
    let p = unsafe { &mut *core::ptr::addr_of_mut!(PROCS[CUR]) }; let mut again = true; let at: usize; unsafe { asm!("csrr {}, stval", out(reg) at) }
    match cause { 12 | 13 | 15 if user(p.root, at, match cause { 12 => X, 13 => R, _ => W }).is_some() => {} 0x8000_0000_0000_0005 => { tick(); again = false } 8 => again = !call(p), 2 => { stop("killed", 4); again = false } 3 => { stop("killed", 5); again = false } _ => { stop("killed", 11); again = false } }
    if again { unsafe { enter(p.f.as_ptr(), 8 << 60 | p.root >> 12) } } next() }

// ---- init: `list`, `run a`, `together a b c` ----
static mut AT: usize = 0;
/// The names of a `run` line whose turn has not come yet.
static mut WAITING: &str = "";
fn step() -> bool { let s = find("init").expect("no init"); unsafe {
    let mut w = WAITING.split_ascii_whitespace(); if let Some(n) = w.next() { WAITING = &WAITING[n.as_ptr() as usize - WAITING.as_ptr() as usize + n.len()..]; start(n); return true }
    if AT >= s.len() { return false }
    let e = s[AT..].iter().position(|&c| c == b'\n').map_or(s.len(), |n| AT + n); let line = core::str::from_utf8(&s[AT..e]).unwrap_or(""); AT = e + 1;
    let mut w = line.split_ascii_whitespace(); match w.next() { None => {} 
        Some("list") => for (n, b) in entries() { let h = b.iter().fold(0xcbf29ce484222325u64, |h, &c| (h ^ c as u64).wrapping_mul(0x100000001b3)); say!("{} {} {:016x}", n, b.len(), h); },
        Some("run") => WAITING = line.trim_start().strip_prefix("run").unwrap_or(""), Some("together") => for n in w { start(n) }, Some(c) => { say!("init: unknown command {}", c); } } } true }
#[no_mangle] extern "C" fn kmain() -> ! { let _ = RAM_END; unsafe { asm!("csrw stvec, {}", "csrs sie, {}", "csrc sstatus, {}", in(reg) trap as usize, in(reg) 32usize, in(reg) 0x100usize) }
    say!("sdb-os: ready"); tick(); next() }
