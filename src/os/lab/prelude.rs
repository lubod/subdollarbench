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
