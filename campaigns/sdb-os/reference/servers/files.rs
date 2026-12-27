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
    if sys(503, [2, 0, 0, 0]) != 0 { sys(93, [1, 0, 0, 0]); }
    let mut who = [0usize];
    loop {
        let got = sys(501, [usize::MAX, ASKED.as_mut_ptr() as usize, 4096, who.as_mut_ptr() as usize]);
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
