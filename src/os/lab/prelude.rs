#![no_std]
#![no_main]
#![allow(unused, static_mut_refs)]
use core::arch::{asm, global_asm};
use core::hint::black_box;
use core::ptr::addr_of_mut;
global_asm!(".globl _start", "_start: mv a0, sp", "andi sp, sp, -16", "call umain");
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { sys(93, 99, 0, 0); loop {} }
fn sys(n: usize, a: usize, b: usize, c: usize) -> isize { let r; unsafe { asm!("ecall", in("a7") n, inlateout("a0") a => r, in("a1") b, in("a2") c) } r }
/// argv[0], the name the program was started under.
fn name(sp: *const usize) -> &'static [u8] { unsafe { let a = *sp.add(1) as *const u8; let mut n = 0; while *a.add(n) != 0 { n += 1 } core::slice::from_raw_parts(a, n) } }
/// One line, printed with one write.
struct Line { b: [u8; 256], n: usize }
impl Line {
    fn start(&mut self, me: &[u8]) { self.n = 0; self.s(me).s(b": "); }
    fn s(&mut self, s: &[u8]) -> &mut Self { for &c in s { if self.n < 255 { self.b[self.n] = c; self.n += 1 } } self }
    fn d(&mut self, v: isize) -> &mut Self { if v < 0 { self.s(b"-"); } let mut t = [0; 20]; let mut i = 20; let mut u = v.unsigned_abs(); loop { i -= 1; t[i] = b'0' + (u % 10) as u8; u /= 10; if u == 0 { break } } self.s(&t[i..]) }
    fn end(&mut self) { self.b[self.n] = b'\n'; sys(64, 1, self.b.as_ptr() as usize, self.n + 1); }
}
fn clock() -> usize { let mut t = [0usize; 2]; if sys(113, 1, t.as_mut_ptr() as usize, 0) != 0 { return 0 } t[0] * 1_000_000_000 + t[1] }
/// registers(out, base, rounds): give every register but sp a value of its own,
/// spin through timer ticks, make a call that prints nothing, and store what the
/// registers hold afterwards. A kernel that loses one changes the result.
global_asm!(
    ".globl registers", "registers:", "addi sp, sp, -384", "sd ra, 0(sp)", "sd gp, 8(sp)", "sd tp, 16(sp)",
    "sd s0, 24(sp)", "sd s1, 32(sp)", "sd s2, 40(sp)", "sd s3, 48(sp)", "sd s4, 56(sp)", "sd s5, 64(sp)",
    "sd s6, 72(sp)", "sd s7, 80(sp)", "sd s8, 88(sp)", "sd s9, 96(sp)", "sd s10, 104(sp)", "sd s11, 112(sp)",
    "sd a0, 120(sp)", "mv t6, a1", "mv t5, a2", "mv a1, a0", "addi ra, t6, 17", "addi gp, t6, 34",
    "addi tp, t6, 51", "addi t0, t6, 68", "addi t1, t6, 85", "addi t2, t6, 102", "addi s0, t6, 119", "addi s1, t6, 136",
    "addi a3, t6, 153", "addi a4, t6, 170", "addi a5, t6, 187", "addi a6, t6, 204", "addi s2, t6, 221", "addi s3, t6, 238",
    "addi s4, t6, 255", "addi s5, t6, 272", "addi s6, t6, 289", "addi s7, t6, 306", "addi s8, t6, 323", "addi s9, t6, 340",
    "addi s10, t6, 357", "addi s11, t6, 374", "addi t3, t6, 391", "addi t4, t6, 408", "li a7, 64", "li a0, 1",
    "li a2, 0", "1: addi t5, t5, -1", "bnez t5, 1b", "ecall", "sd ra, 128(sp)", "sd gp, 136(sp)",
    "sd tp, 144(sp)", "sd t0, 152(sp)", "sd t1, 160(sp)", "sd t2, 168(sp)", "sd s0, 176(sp)", "sd s1, 184(sp)",
    "sd a3, 192(sp)", "sd a4, 200(sp)", "sd a5, 208(sp)", "sd a6, 216(sp)", "sd s2, 224(sp)", "sd s3, 232(sp)",
    "sd s4, 240(sp)", "sd s5, 248(sp)", "sd s6, 256(sp)", "sd s7, 264(sp)", "sd s8, 272(sp)", "sd s9, 280(sp)",
    "sd s10, 288(sp)", "sd s11, 296(sp)", "sd t3, 304(sp)", "sd t4, 312(sp)", "sd a0, 320(sp)", "sd a1, 328(sp)",
    "sd a2, 336(sp)", "sd a7, 344(sp)", "sd t5, 352(sp)", "sd t6, 360(sp)", "ld a0, 120(sp)", "ld t0, 128(sp)",
    "sd t0, 0(a0)", "ld t0, 136(sp)", "sd t0, 8(a0)", "ld t0, 144(sp)", "sd t0, 16(a0)", "ld t0, 152(sp)",
    "sd t0, 24(a0)", "ld t0, 160(sp)", "sd t0, 32(a0)", "ld t0, 168(sp)", "sd t0, 40(a0)", "ld t0, 176(sp)",
    "sd t0, 48(a0)", "ld t0, 184(sp)", "sd t0, 56(a0)", "ld t0, 192(sp)", "sd t0, 64(a0)", "ld t0, 200(sp)",
    "sd t0, 72(a0)", "ld t0, 208(sp)", "sd t0, 80(a0)", "ld t0, 216(sp)", "sd t0, 88(a0)", "ld t0, 224(sp)",
    "sd t0, 96(a0)", "ld t0, 232(sp)", "sd t0, 104(a0)", "ld t0, 240(sp)", "sd t0, 112(a0)", "ld t0, 248(sp)",
    "sd t0, 120(a0)", "ld t0, 256(sp)", "sd t0, 128(a0)", "ld t0, 264(sp)", "sd t0, 136(a0)", "ld t0, 272(sp)",
    "sd t0, 144(a0)", "ld t0, 280(sp)", "sd t0, 152(a0)", "ld t0, 288(sp)", "sd t0, 160(a0)", "ld t0, 296(sp)",
    "sd t0, 168(a0)", "ld t0, 304(sp)", "sd t0, 176(a0)", "ld t0, 312(sp)", "sd t0, 184(a0)", "ld t0, 320(sp)",
    "sd t0, 192(a0)", "ld t0, 328(sp)", "sd t0, 200(a0)", "ld t0, 336(sp)", "sd t0, 208(a0)", "ld t0, 344(sp)",
    "sd t0, 216(a0)", "ld t0, 352(sp)", "sd t0, 224(a0)", "ld t0, 360(sp)", "sd t0, 232(a0)", "ld ra, 0(sp)",
    "ld gp, 8(sp)", "ld tp, 16(sp)", "ld s0, 24(sp)", "ld s1, 32(sp)", "ld s2, 40(sp)", "ld s3, 48(sp)",
    "ld s4, 56(sp)", "ld s5, 64(sp)", "ld s6, 72(sp)", "ld s7, 80(sp)", "ld s8, 88(sp)", "ld s9, 96(sp)",
    "ld s10, 104(sp)", "ld s11, 112(sp)", "addi sp, sp, 384", "ret",
);
extern "C" { fn registers(out: *mut u64, base: u64, rounds: u64); }
static mut KEPT: [u64; 30] = [0; 30];
fn kept(base: u64, rounds: u64) -> u64 { unsafe { registers(addr_of_mut!(KEPT) as *mut u64, base, rounds); KEPT.iter().fold(7, |h, v| (h ^ *v).wrapping_mul(0x100000001b3)) } }
