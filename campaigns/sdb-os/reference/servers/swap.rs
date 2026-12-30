//! The reference's `swap` (ticket 24): moves pages between the kernel's hands and the
//! disk. Its call, 520, gives the result of the last job and the address of a buffer, and
//! comes back with the next one: 64 (write) or 63 (read). At the buffer: how many pages,
//! then the place of each; 4096 bytes later the pages themselves.
#![no_std]
#![no_main]
#![allow(static_mut_refs)]
use core::arch::{asm, global_asm};
global_asm!(".globl _start", "_start: andi sp, sp, -16", "call umain");
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { sys(93, [99, 0, 0, 0, 0]); loop {} }
fn sys(n: usize, a: [usize; 5]) -> isize { let r; unsafe { asm!("ecall", in("a7") n, inlateout("a0") a[0] => r, in("a1") a[1], in("a2") a[2], in("a3") a[3], in("a4") a[4]) } r }

#[repr(align(4096))] struct Buffer([u8; 33 * 4096]); static mut BUFFER: Buffer = Buffer([0; 33 * 4096]);
#[repr(align(8))] struct Message([u8; 4096]); static mut ASKED: Message = Message([0; 4096]); static mut SAID: Message = Message([0; 4096]);
/// One request to the disk, 7 sectors at most: `Some(what it says)`.
unsafe fn disk(who: usize, op: usize, sector: usize, count: usize, data: *mut u8) -> isize {
    (ASKED.0.as_mut_ptr() as *mut [usize; 4]).write([op, sector, count, 0]); let len = count * 512; if op == 64 { core::ptr::copy_nonoverlapping(data, ASKED.0.as_mut_ptr().add(32), len) }
    let got = sys(502, [who, ASKED.0.as_ptr() as usize, if op == 64 { 32 + len } else { 32 }, SAID.0.as_mut_ptr() as usize, 4096]); if got < 16 { return -5 }
    if op == 63 { core::ptr::copy_nonoverlapping(SAID.0.as_ptr().add(16), data, len) } (SAID.0.as_ptr() as *const isize).read() }
#[no_mangle]
extern "C" fn umain() -> ! { unsafe {
    let who = sys(504, [3, 0, 0, 0, 0]); if who < 0 { sys(93, [1, 0, 0, 0, 0]); } let who = who as usize; let sectors = disk(who, 62, 0, 0, core::ptr::null_mut());
    if sectors < 8 || sys(503, [5, 0, 0, 0, 0]) != 0 { sys(93, [2, 0, 0, 0, 0]); }
    let at = BUFFER.0.as_mut_ptr(); let mut result = 0;
    loop { let op = sys(520, [result, at as usize, sectors as usize / 8, 0, 0]) as usize; let list = at as *const usize; let n = list.read_volatile(); let place = |i: usize| list.add(1 + i).read_volatile(); result = 0;
        // Places side by side go together, 7 sectors at a time.
        let mut i = 0; while i < n { let mut k = 1; while i + k < n && place(i + k) == place(i) + k { k += 1 }
            let (first, data, all) = (place(i) * 8, at.add((i + 1) * 4096), k * 8); let mut done = 0; while done < all { let c = (all - done).min(7); if disk(who, op, first + done, c, data.add(done * 512)) != c as isize { result = 1 } done += c } i += k } }
} }
