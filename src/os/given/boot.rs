//! The first instructions: a stack, a clean .bss, then `kmain`. Copy this
//! into your kernel. The three calls below are the firmware's (SBI).
use core::arch::{asm, global_asm};

global_asm!(
    ".section .text.entry",
    ".globl _start",
    "_start:",
    "la sp, _stack",
    "la t0, _bss",
    "la t1, _ebss",
    "1: bgeu t0, t1, 2f",
    "sd zero, 0(t0)",
    "addi t0, t0, 8",
    "j 1b",
    "2: call kmain",
);

fn sbi(extension: usize, function: usize, a: usize, b: usize) {
    unsafe {
        asm!("ecall", in("a7") extension, in("a6") function,
            inlateout("a0") a => _, inlateout("a1") b => _,
            out("a2") _, out("a3") _, out("a4") _, out("a5") _);
    }
}
/// Print one byte.
pub fn putchar(c: u8) {
    sbi(1, 0, c as usize, 0);
}
/// Interrupt me (supervisor timer) when `time` reaches this value; 10 MHz.
pub fn set_timer(time: usize) {
    sbi(0x54494D45, 0, time, 0);
}
/// Switch the machine off.
pub fn power_off() -> ! {
    sbi(0x53525354, 0, 0, 0);
    loop {}
}
