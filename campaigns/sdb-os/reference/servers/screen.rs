//! The reference screen driver (ticket 20): a virtio display, one command at a
//! time. The harness's own `screen` program is this file. It keeps the picture
//! as numbers of colours and turns it into light when it is shown.
#![no_std]
#![no_main]
#![allow(static_mut_refs)]
use core::arch::{asm, global_asm};
use core::ptr::{read_volatile, write_volatile};
global_asm!(".globl _start", "_start: andi sp, sp, -16", "call umain");
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { sys(93, [99, 0, 0, 0]); loop {} }
fn sys(n: usize, a: [usize; 4]) -> isize { let r; unsafe { asm!("ecall", in("a7") n, inlateout("a0") a[0] => r, in("a1") a[1], in("a2") a[2], in("a3") a[3]) } r }
fn fence() { unsafe { asm!("fence iorw, iorw") } }

const W: usize = 320; const H: usize = 200; const ALL: usize = W * H;
/// The picture's memory comes in pieces of at most 64 KiB.
const PIECE: usize = 65536; const PIECES: usize = (ALL * 4).div_ceil(PIECE);
static mut ASKED: [u8; 4096] = [0; 4096]; static mut DOTS: [u8; ALL] = [0; ALL]; static mut COLOURS: [u32; 256] = [0; 256];
/// The device's registers; memory that it can reach, and where that is for it.
static mut AT: usize = 0; static mut MEM: usize = 0; static mut BUS: usize = 0; static mut TURN: u16 = 0; static mut LIGHT: [usize; PIECES] = [0; PIECES];
unsafe fn get(r: usize) -> u32 { read_volatile((AT + r) as *const u32) }
unsafe fn set(r: usize, v: usize) { write_volatile((AT + r) as *mut u32, v as u32) }
unsafe fn memory(len: usize) -> Option<(usize, usize)> { let mut bus = [0usize]; let at = sys(506, [len, bus.as_mut_ptr() as usize, 0, 0]); if at < 0 { None } else { Some((at as usize, read_volatile(&bus[0]))) } }
unsafe fn begin() -> Option<()> {
    let at = sys(505, [2, 0, 0, 0]); if at < 0 { return None } AT = at as usize; (MEM, BUS) = memory(4096)?;
    if get(0) != 0x7472_6976 || get(4) != 2 || get(8) != 16 { return None }
    set(0x70, 0); set(0x70, 1); set(0x70, 3);
    set(0x24, 0); set(0x20, 0); set(0x24, 1); set(0x20, 1); set(0x70, 11); if get(0x70) & 8 == 0 { return None }
    set(0x30, 0); if get(0x34) < 8 { return None } set(0x38, 8);
    for (r, at) in [(0x80, 0), (0x90, 512), (0xa0, 1024)] { set(r, BUS + at); set(r + 4, (BUS + at) >> 32) }
    set(0x44, 1); set(0x70, 15);
    let mut pieces = [0u32; 2 + PIECES * 4]; pieces[0] = 1; pieces[1] = PIECES as u32;
    for i in 0..PIECES { let (at, bus) = memory(PIECE)?; LIGHT[i] = at; pieces[2 + i * 4..][..4].copy_from_slice(&[bus as u32, (bus >> 32) as u32, PIECE as u32, 0]) }
    let (w, h) = (W as u32, H as u32);
    // A picture, its memory, and that the screen shows it.
    if command(0x101, &[1, 2, w, h]) && command(0x106, &pieces) && command(0x103, &[0, 0, w, h, 0, 1]) { Some(()) } else { None } }
/// One command, at MEM + 2048, with its answer at MEM + 3072; whether it went well.
unsafe fn command(kind: u32, words: &[u32]) -> bool {
    let head = (MEM + 2048) as *mut u32; for i in 0..6 { write_volatile(head.add(i), if i == 0 { kind } else { 0 }) } for (i, w) in words.iter().enumerate() { write_volatile(head.add(6 + i), *w) }
    for (i, at, len, flags) in [(0, 2048, 24 + words.len() * 4, 1), (1, 3072, 24, 2)] { let d = (MEM + i * 16) as *mut u64; write_volatile(d, (BUS + at) as u64); write_volatile(d.add(1), (len | flags << 32 | (i + 1) << 48) as u64) }
    write_volatile((MEM + 3072) as *mut u32, 0);
    let ring = (MEM + 512) as *mut u16; write_volatile(ring.add(2 + TURN as usize % 8), 0); fence(); TURN = TURN.wrapping_add(1); write_volatile(ring.add(1), TURN); fence(); set(0x50, 0);
    loop { if sys(507, [2, 0, 0, 0]) != 0 { return false } set(0x64, get(0x60) as usize); fence(); if read_volatile((MEM + 1026) as *const u16) == TURN { break } }
    fence(); read_volatile((MEM + 3072) as *const u32) == 0x1100 }
unsafe fn show() -> bool {
    for i in 0..ALL { let at = i * 4; write_volatile((LIGHT[at / PIECE] + at % PIECE) as *mut u32, COLOURS[DOTS[i] as usize]) }
    let (w, h) = (W as u32, H as u32); command(0x105, &[0, 0, w, h, 0, 0, 1, 0]) && command(0x104, &[0, 0, w, h, 1, 0]) }
#[no_mangle]
extern "C" fn umain() -> ! { unsafe {
    if begin().is_none() || sys(503, [4, 0, 0, 0]) != 0 { sys(93, [1, 0, 0, 0]); }
    let mut who = [0usize];
    loop {
        let got = sys(501, [usize::MAX, ASKED.as_mut_ptr() as usize, 4096, who.as_mut_ptr() as usize]); if got < 32 { continue }
        let [op, first, count, _] = (ASKED.as_ptr() as *const [usize; 4]).read_volatile(); let data = &ASKED[32..got as usize];
        let fits = |all: usize, size: usize| count >= 1 && first < all && count <= all - first && data.len() == count * size;
        let r = match op {
            64 if fits(ALL, 1) => { DOTS[first..first + count].copy_from_slice(data); count as isize }
            65 if fits(256, 3) => { for i in 0..count { let c = &data[i * 3..]; COLOURS[first + i] = (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32 } count as isize }
            66 => if show() { 0 } else { -5 },
            _ => -22 };
        let said = [r as usize, 0]; sys(500, [who.as_ptr().read_volatile(), said.as_ptr() as usize, 16, 0]);
    } } }
