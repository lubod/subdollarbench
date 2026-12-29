//! The reference disk driver (ticket 14): a virtio block device, one request at
//! a time. The harness's own `disk` program is this file. After every other
//! request it looks until the answer is there and only then waits for the
//! interrupt, which came before the call. It says late that it is the disk:
//! whoever comes after it has to wait for that.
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

static mut ASKED: [u8; 4096] = [0; 4096]; static mut SAID: [u8; 4096] = [0; 4096];
/// The device's registers; memory that it can reach, and where that is for it.
static mut AT: usize = 0; static mut MEM: usize = 0; static mut BUS: usize = 0; static mut SECTORS: usize = 0; static mut TURN: u16 = 0;
unsafe fn get(r: usize) -> u32 { read_volatile((AT + r) as *const u32) }
unsafe fn set(r: usize, v: usize) { write_volatile((AT + r) as *mut u32, v as u32) }
// In MEM: 0 the descriptors, 512 the ring we fill, 1024 the ring the device
// fills, 2048 the request's head, 2064 its status, 4096 the data.
unsafe fn desc(i: usize, at: usize, len: usize, flags: usize) { let d = (MEM + i * 16) as *mut u64; write_volatile(d, (BUS + at) as u64); write_volatile(d.add(1), (len | flags << 32 | (i + 1) << 48) as u64) }
unsafe fn begin() -> bool {
    let at = sys(505, [1, 0, 0, 0]); if at < 0 { return false } AT = at as usize;
    let mut bus = [0usize]; let mem = sys(506, [8192, bus.as_mut_ptr() as usize, 0, 0]); if mem < 0 { return false } MEM = mem as usize; BUS = read_volatile(&bus[0]);
    if get(0) != 0x7472_6976 || get(4) != 2 || get(8) != 2 { return false }
    set(0x70, 0); set(0x70, 1); set(0x70, 3);
    set(0x24, 0); set(0x20, 0); set(0x24, 1); set(0x20, 1); set(0x70, 11); if get(0x70) & 8 == 0 { return false }
    set(0x30, 0); if get(0x34) < 8 { return false } set(0x38, 8);
    for (r, at) in [(0x80, 0), (0x90, 512), (0xa0, 1024)] { set(r, BUS + at); set(r + 4, (BUS + at) >> 32) }
    set(0x44, 1); set(0x70, 15); SECTORS = get(0x100) as usize | (get(0x104) as usize) << 32; true }
/// One request with `len` bytes at MEM + 4096; whether it went well.
unsafe fn request(write: bool, sector: usize, len: usize) -> bool {
    let head = (MEM + 2048) as *mut u64; write_volatile(head, write as u64); write_volatile(head.add(1), sector as u64); write_volatile((MEM + 2064) as *mut u8, 9);
    desc(0, 2048, 16, 1); desc(1, 4096, len, if write { 1 } else { 3 }); desc(2, 2064, 1, 2);
    let ring = (MEM + 512) as *mut u16; write_volatile(ring.add(2 + TURN as usize % 8), 0); fence(); TURN = TURN.wrapping_add(1); write_volatile(ring.add(1), TURN); fence(); set(0x50, 0);
    let done = || { let n = read_volatile((MEM + 1026) as *const u16); fence(); n == TURN }; if TURN % 2 == 0 { while !done() {} for i in 0..20_000 { core::hint::black_box(i); } }
    loop { if sys(507, [1, 0, 0, 0]) != 0 { return false } set(0x64, get(0x60) as usize); fence(); if done() { break } }
    read_volatile((MEM + 2064) as *const u8) == 0 }
#[no_mangle]
extern "C" fn umain() -> ! { unsafe {
    let ms = [0usize, 5_000_000]; sys(115, [1, 0, ms.as_ptr() as usize, 0]);
    if !begin() || sys(503, [3, 0, 0, 0]) != 0 { sys(93, [1, 0, 0, 0]); }
    let mut who = [0usize];
    loop {
        let got = sys(501, [usize::MAX, ASKED.as_mut_ptr() as usize, 4096, who.as_mut_ptr() as usize]);
        if got < 32 { continue }
        let [op, sector, count, _] = (ASKED.as_ptr() as *const [usize; 4]).read_volatile(); let data = (MEM + 4096) as *mut u8; let len = count.wrapping_mul(512); let mut long = 16;
        let good = count >= 1 && count <= 7 && sector < SECTORS && count <= SECTORS - sector;
        let r = match op { 62 => SECTORS as isize, 63 | 64 if !good => -22,
            63 => if request(false, sector, len) { core::ptr::copy_nonoverlapping(data, SAID.as_mut_ptr().add(16), len); long += len; count as isize } else { -5 },
            64 if got as usize != 32 + len => -22,
            64 => { core::ptr::copy_nonoverlapping(ASKED.as_ptr().add(32), data, len); if request(true, sector, len) { count as isize } else { -5 } }
            _ => -22 };
        (SAID.as_mut_ptr() as *mut [usize; 2]).write_volatile([r as usize, 0]);
        sys(500, [who.as_ptr().read_volatile(), SAID.as_ptr() as usize, long, 0]);
    } } }
