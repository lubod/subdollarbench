//! A test program (ticket 1): it prints its name and ends with code 7. It runs
//! on Linux (`qemu-riscv64`) and on your kernel.
#![no_std]
#![no_main]
use core::arch::{asm, global_asm};

global_asm!(".globl _start", "_start: mv a0, sp", "andi sp, sp, -16", "call umain");

fn sys(number: usize, a: usize, b: usize, c: usize) -> isize {
    let result;
    unsafe { asm!("ecall", in("a7") number, inlateout("a0") a => result, in("a1") b, in("a2") c) }
    result
}

#[no_mangle]
extern "C" fn umain(sp: *const usize) -> ! {
    let name = unsafe { *sp.add(1) as *const u8 };
    let mut length = 0;
    while unsafe { *name.add(length) } != 0 {
        length += 1;
    }
    sys(64, 1, name as usize, length);
    let text = b": hello\n";
    sys(64, 1, text.as_ptr() as usize, text.len());
    sys(93, 7, 0, 0);
    loop {}
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
