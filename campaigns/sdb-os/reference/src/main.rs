//! Reference microkernel, tickets 0-4: the bundle, programs in user mode, page
//! tables, checked calls, and a timer that shares the processor.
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
    core::ptr::write_bytes(p as *mut u8, 0, 4096); Some(p) } }
fn free(p: usize) { unsafe { *(p as *mut usize) = FREE; FREE = p } }
const V: usize = 1; const R: usize = 2; const W: usize = 4; const X: usize = 8; const U: usize = 16; const AD: usize = 0xc0;
fn slot(root: usize, va: usize, make: bool) -> Option<*mut usize> { unsafe {
    let mut t = root;
    for l in [2usize, 1] { let e = (t as *mut usize).add(va >> (12 + 9 * l) & 511);
        if *e & V == 0 { if !make { return None } *e = page()? >> 12 << 10 | V }
        if *e & (R | W | X) != 0 { return None } t = *e >> 10 << 12 }
    Some((t as *mut usize).add(va >> 12 & 511)) } }
/// The physical address of a user byte the program itself may read or write.
fn user(root: usize, va: usize, need: usize) -> Option<usize> {
    if va >= 1 << 38 { return None } let e = unsafe { *slot(root, va, false)? };
    if e & (V | U | need) == V | U | need { Some((e >> 10 << 12) + (va & 4095)) } else { None } }
fn space() -> Option<usize> { let root = page()?; unsafe { *(root as *mut usize).add(2) = 0x8000_0000usize >> 12 << 10 | V | R | W | X | AD } Some(root) }
fn drop_space(t: usize, level: usize) { for i in 0..512 { let e = unsafe { *(t as *const usize).add(i) };
    if e & V != 0 && !(level == 2 && e & R != 0) { let p = e >> 10 << 12; if level > 0 { drop_space(p, level - 1) } else { free(p) } } } free(t) }

// ---- programs ----
#[repr(C)] #[derive(Clone, Copy)] struct Proc { f: [usize; 32], root: usize, live: bool, name: &'static str }
const MAX: usize = 16;
static mut PROCS: [Proc; MAX] = [Proc { f: [0; 32], root: 0, live: false, name: "" }; MAX];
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
    Ok(Proc { f, root, live: true, name })
}
fn start(name: &'static str) { match load(name) { Err(e) => { say!("[{}] {}", name, e); }
    Ok(p) => unsafe { for i in 0..MAX { if !PROCS[i].live { PROCS[i] = p; return } } say!("[{}] too many programs", name); } } }
fn stop(why: &str, n: usize) { unsafe { let p = &mut PROCS[CUR]; p.live = false; say!("[{}] {} {}", p.name, why, n);
    asm!("csrw satp, zero", "sfence.vma"); drop_space(p.root, 2) } }
fn tick() { let t: usize; unsafe { asm!("rdtime {}", out(reg) t) } sbi(0x54494D45, 0, t + 10_000, 0) }
fn next() -> ! { unsafe { loop {
    for k in 1..=MAX { let i = (CUR + k) % MAX; if PROCS[i].live { CUR = i; let p = &PROCS[i]; enter(p.f.as_ptr(), 8 << 60 | p.root >> 12) } }
    if !step() { off(false) } } } }

fn write(root: usize, fd: usize, ptr: usize, len: usize) -> isize {
    if fd != 1 && fd != 2 { return -9 } let len = len.min(0x7fff_f000); let mut done = 0;
    // All of the buffer is checked before a byte is printed.
    while done < len { if user(root, ptr.wrapping_add(done), R).is_none() { return -14 } done += 4096 - (ptr.wrapping_add(done) & 4095) }
    done = 0; while done < len { let v = ptr + done; let n = (4096 - (v & 4095)).min(len - done); put(bytes(user(root, v, R).unwrap(), n)); done += n } len as isize }
fn call(p: &mut Proc) -> bool { let (a0, a1, a2) = (p.f[10], p.f[11], p.f[12]); p.f[0] += 4;
    let r = match p.f[17] { 64 => write(p.root, a0, a1, a2), 93 | 94 => { stop("exit", a0 & 255); return true } 124 => { p.f[10] = 0; return true }
        113 => { let t: usize; unsafe { asm!("rdtime {}", out(reg) t) } if a0 > 1 { -22 } else { let v = [t / 10_000_000, t % 10_000_000 * 100]; let mut r = 0;
            if (0..2).any(|i| user(p.root, a1.wrapping_add(i * 8), W).is_none()) { r = -14 } else { for i in 0..2 { unsafe { *(user(p.root, a1 + i * 8, W).unwrap() as *mut usize) = v[i] } } } r } }
        _ => -38 }; p.f[10] = r as usize; false }
#[no_mangle] extern "C" fn on_trap(_f: *mut usize) -> ! { let (cause, status): (usize, usize); unsafe { asm!("csrr {}, scause", "csrr {}, sstatus", out(reg) cause, out(reg) status) }
    if status & 0x100 != 0 { let (e, v): (usize, usize); unsafe { asm!("csrr {}, sepc", "csrr {}, stval", out(reg) e, out(reg) v) } panic!("trap {} at {:x} value {:x}", cause, e, v) }
    let p = unsafe { &mut *core::ptr::addr_of_mut!(PROCS[CUR]) }; let mut again = true;
    match cause { 0x8000_0000_0000_0005 => { tick(); again = false } 8 => again = !call(p), 2 => { stop("killed", 4); again = false } 3 => { stop("killed", 5); again = false } _ => { stop("killed", 11); again = false } }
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
