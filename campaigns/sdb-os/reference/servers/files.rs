//! The reference file server (ticket 12). The harness's own `files` program is
//! this file with some files in FIRST.
#![no_std]
#![no_main]
#![allow(static_mut_refs)]
use core::arch::{asm, global_asm};
global_asm!(".globl _start", "_start: andi sp, sp, -16", "call umain");
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { sys(93, [99, 0, 0, 0]); loop {} }
fn sys(n: usize, a: [usize; 4]) -> isize { let r; unsafe { asm!("ecall", in("a7") n, inlateout("a0") a[0] => r, in("a1") a[1], in("a2") a[2], in("a3") a[3]) } r }

/// held(call, after, base, rounds): give every register but sp a value of its own,
/// spin, make the call (its number and four arguments), and store what the
/// registers hold afterwards. A kernel may only change a0.
global_asm!(
    ".globl held", "held:", "addi sp, sp, -368", "sd ra, 0(sp)", "sd gp, 8(sp)", "sd tp, 16(sp)", "sd s0, 24(sp)", "sd s1, 32(sp)", "sd s2, 40(sp)",
    "sd s3, 48(sp)", "sd s4, 56(sp)", "sd s5, 64(sp)", "sd s6, 72(sp)", "sd s7, 80(sp)", "sd s8, 88(sp)", "sd s9, 96(sp)", "sd s10, 104(sp)",
    "sd s11, 112(sp)", "sd a1, 120(sp)", "mv t6, a2", "mv t5, a3", "mv t0, a0", "ld a7, 0(t0)", "ld a0, 8(t0)", "ld a1, 16(t0)", "ld a2, 24(t0)",
    "ld a3, 32(t0)", "addi ra, t6, 1", "addi gp, t6, 2", "addi tp, t6, 3", "addi t0, t6, 4", "addi t1, t6, 5", "addi t2, t6, 6", "addi s0, t6, 7",
    "addi s1, t6, 8", "addi a4, t6, 9", "addi a5, t6, 10", "addi a6, t6, 11", "addi s2, t6, 12", "addi s3, t6, 13", "addi s4, t6, 14",
    "addi s5, t6, 15", "addi s6, t6, 16", "addi s7, t6, 17", "addi s8, t6, 18", "addi s9, t6, 19", "addi s10, t6, 20", "addi s11, t6, 21",
    "addi t3, t6, 22", "addi t4, t6, 23", "beqz t5, 2f", "1: addi t5, t5, -1", "bnez t5, 1b", "2: ecall", "sd ra, 128(sp)", "sd gp, 136(sp)",
    "sd tp, 144(sp)", "sd t0, 152(sp)", "sd t1, 160(sp)", "sd t2, 168(sp)", "sd s0, 176(sp)", "sd s1, 184(sp)", "sd a4, 192(sp)", "sd a5, 200(sp)",
    "sd a6, 208(sp)", "sd s2, 216(sp)", "sd s3, 224(sp)", "sd s4, 232(sp)", "sd s5, 240(sp)", "sd s6, 248(sp)", "sd s7, 256(sp)", "sd s8, 264(sp)",
    "sd s9, 272(sp)", "sd s10, 280(sp)", "sd s11, 288(sp)", "sd t3, 296(sp)", "sd t4, 304(sp)", "sd t6, 312(sp)", "sd t5, 320(sp)", "sd a1, 328(sp)",
    "sd a2, 336(sp)", "sd a3, 344(sp)", "sd a7, 352(sp)", "ld t0, 120(sp)", "ld t1, 128(sp)", "sd t1, 0(t0)", "ld t1, 136(sp)", "sd t1, 8(t0)",
    "ld t1, 144(sp)", "sd t1, 16(t0)", "ld t1, 152(sp)", "sd t1, 24(t0)", "ld t1, 160(sp)", "sd t1, 32(t0)", "ld t1, 168(sp)", "sd t1, 40(t0)",
    "ld t1, 176(sp)", "sd t1, 48(t0)", "ld t1, 184(sp)", "sd t1, 56(t0)", "ld t1, 192(sp)", "sd t1, 64(t0)", "ld t1, 200(sp)", "sd t1, 72(t0)",
    "ld t1, 208(sp)", "sd t1, 80(t0)", "ld t1, 216(sp)", "sd t1, 88(t0)", "ld t1, 224(sp)", "sd t1, 96(t0)", "ld t1, 232(sp)", "sd t1, 104(t0)",
    "ld t1, 240(sp)", "sd t1, 112(t0)", "ld t1, 248(sp)", "sd t1, 120(t0)", "ld t1, 256(sp)", "sd t1, 128(t0)", "ld t1, 264(sp)", "sd t1, 136(t0)",
    "ld t1, 272(sp)", "sd t1, 144(t0)", "ld t1, 280(sp)", "sd t1, 152(t0)", "ld t1, 288(sp)", "sd t1, 160(t0)", "ld t1, 296(sp)", "sd t1, 168(t0)",
    "ld t1, 304(sp)", "sd t1, 176(t0)", "ld t1, 312(sp)", "sd t1, 184(t0)", "ld t1, 320(sp)", "sd t1, 192(t0)", "ld t1, 328(sp)", "sd t1, 200(t0)",
    "ld t1, 336(sp)", "sd t1, 208(t0)", "ld t1, 344(sp)", "sd t1, 216(t0)", "ld t1, 352(sp)", "sd t1, 224(t0)", "ld ra, 0(sp)", "ld gp, 8(sp)",
    "ld tp, 16(sp)", "ld s0, 24(sp)", "ld s1, 32(sp)", "ld s2, 40(sp)", "ld s3, 48(sp)", "ld s4, 56(sp)", "ld s5, 64(sp)", "ld s6, 72(sp)",
    "ld s7, 80(sp)", "ld s8, 88(sp)", "ld s9, 96(sp)", "ld s10, 104(sp)", "ld s11, 112(sp)", "addi sp, sp, 368", "ret",
);
extern "C" { fn held(call: *const usize, after: *mut usize, base: usize, rounds: usize) -> isize; }
const NAMES: [&str; 29] = ["ra", "gp", "tp", "t0", "t1", "t2", "s0", "s1", "a4", "a5", "a6", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9", "s10", "s11", "t3", "t4", "t6", "t5", "a1", "a2", "a3", "a7"];
static mut CALLS: usize = 0; static mut TOLD: bool = false;
/// A call that tells when a register was changed: this program was stopped in
/// the call, or in the rounds before it, and must go on as if nothing happened.
fn checked(n: usize, a: [usize; 4], rounds: usize) -> isize { unsafe {
    CALLS += 1; let base = 0x5000_0000 + CALLS * 64; let call = [n, a[0], a[1], a[2], a[3]]; let mut after = [0usize; 29];
    let r = held(call.as_ptr(), after.as_mut_ptr(), base, rounds);
    for (i, v) in after.iter().enumerate() { let was = match i { 0..=22 => base + i + 1, 23 => base, 24 => 0, 25..=27 => a[i - 24], _ => n };
        if *v != was && !TOLD { TOLD = true; for t in ["files: register ", NAMES[i], " was changed while this program waited or was stopped\n"] { sys(64, [1, t.as_ptr() as usize, t.len(), 0]); } } }
    r } }

/// Files that are there from the start: name, size, and what `fill` makes of it.
const FIRST: &[(&str, usize, usize)] = &[];
const PAGE: usize = 4096; const PAGES: usize = 1100; const FILES: usize = 64; const LARGEST: usize = 1 << 20;
const NONE: u16 = u16::MAX;
#[derive(Clone, Copy)] struct File { name: [u8; 61], long: usize, size: usize, pages: [u16; LARGEST / PAGE] }
/// `long` 0: no file.
static mut TABLE: [File; FILES] = [File { name: [0; 61], long: 0, size: 0, pages: [NONE; LARGEST / PAGE] }; FILES];
static mut DATA: [[u8; PAGE]; PAGES] = [[0; PAGE]; PAGES];
static mut USED: [bool; PAGES] = [false; PAGES];
static mut ASKED: [u8; 4096] = [0; 4096]; static mut SAID: [u8; 4096] = [0; 4096];

fn find(name: &[u8]) -> Option<usize> { unsafe { TABLE.iter().position(|f| f.long == name.len() && &f.name[..f.long] == name) } }
/// Give back all its pages.
fn empty(f: &mut File) { for p in f.pages.iter_mut() { if *p != NONE { unsafe { USED[*p as usize] = false } *p = NONE } } f.size = 0 }
fn open(name: &[u8], flags: usize) -> isize { unsafe {
    if let Some(n) = find(name) { if flags & 0xc0 == 0xc0 { return -17 } if flags & 0x200 != 0 { empty(&mut TABLE[n]) } return n as isize }
    if flags & 0x40 == 0 { return -2 } if name.is_empty() || name.len() > 60 { return -36 }
    let Some(n) = TABLE.iter().position(|f| f.long == 0) else { return -28 };
    TABLE[n].name[..name.len()].copy_from_slice(name); TABLE[n].long = name.len(); n as isize } }
fn write(n: usize, at: usize, from: &[u8]) -> isize { unsafe { let f = &mut TABLE[n]; if at + from.len() > LARGEST { return -27 }
    for (i, b) in from.iter().enumerate() { let o = at + i; let p = &mut f.pages[o / PAGE];
        if *p == NONE { let Some(q) = USED.iter().position(|u| !u) else { return -28 }; USED[q] = true; DATA[q] = [0; PAGE]; *p = q as u16 }
        DATA[*p as usize][o % PAGE] = *b }
    if !from.is_empty() { f.size = f.size.max(at + from.len()) } from.len() as isize } }
fn read(n: usize, at: usize, to: &mut [u8]) -> usize { unsafe { let f = &TABLE[n]; let len = to.len().min(f.size.saturating_sub(at));
    for (i, b) in to[..len].iter_mut().enumerate() { let p = f.pages[(at + i) / PAGE]; *b = if p == NONE { 0 } else { DATA[p as usize][(at + i) % PAGE] } } len } }
#[no_mangle]
extern "C" fn umain() -> ! { unsafe {
    for (name, size, base) in FIRST { let n = open(name.as_bytes(), 0x40) as usize; for i in 0..*size { write(n, i, &[(i.wrapping_mul(*base) >> 5) as u8]); } }
    if checked(503, [2, 0, 0, 0], 0) != 0 { sys(93, [1, 0, 0, 0]); }
    // More than a turn of 10 ms, while the next programs start.
    checked(124, [0; 4], 6_000_000);
    let mut who = [0usize];
    loop {
        let got = checked(501, [usize::MAX, ASKED.as_mut_ptr() as usize, 4096, who.as_mut_ptr() as usize], 0);
        if got < 32 { continue }
        let [op, a, b, c] = (ASKED.as_ptr() as *const [usize; 4]).read_volatile(); let more = &ASKED[32..got as usize]; let known = a < FILES && TABLE[a].long > 0;
        let mut second = 0; let mut long = 16;
        let r = match op { 56 => open(more, a), 35 => match find(more) { Some(n) => { empty(&mut TABLE[n]); TABLE[n].long = 0; 0 } None => -2 },
            _ if !known => -9, 62 => TABLE[a].size as isize,
            63 => { let n = read(a, b, &mut SAID[16..16 + c.min(4064)]); second = b + n; long += n; n as isize }
            64 => { let at = if b == usize::MAX { TABLE[a].size } else { b }; let n = write(a, at, more); second = at + more.len(); n }
            _ => -38isize };
        (SAID.as_mut_ptr() as *mut [usize; 2]).write_volatile([r as usize, second]);
        sys(500, [who.as_ptr().read_volatile(), SAID.as_ptr() as usize, long, 0]);
    } } }
