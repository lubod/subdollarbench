//! The part that all test programs share, compiled once a verification.
#![no_std]
#![allow(unused, static_mut_refs)]
use core::arch::{asm, global_asm};
use core::hint::black_box;
use core::ptr::addr_of_mut;
global_asm!(".globl _start", "_start: mv a0, sp", "andi sp, sp, -16", "call umain");
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { sys(93, 99, 0, 0); loop {} }
pub fn sys(n: usize, a: usize, b: usize, c: usize) -> isize { let r; unsafe { asm!("ecall", in("a7") n, inlateout("a0") a => r, in("a1") b, in("a2") c) } r }
/// argv[0], the name the program was started under.
pub fn name(sp: *const usize) -> &'static [u8] { unsafe { let a = *sp.add(1) as *const u8; let mut n = 0; while *a.add(n) != 0 { n += 1 } core::slice::from_raw_parts(a, n) } }
/// One line, printed with one write.
pub struct Line { pub b: [u8; 256], pub n: usize }
impl Line {
    pub fn start(&mut self, me: &[u8]) { self.n = 0; self.s(me).s(b": "); }
    pub fn s(&mut self, s: &[u8]) -> &mut Self { for &c in s { if self.n < 255 { self.b[self.n] = c; self.n += 1 } } self }
    pub fn d(&mut self, v: isize) -> &mut Self { if v < 0 { self.s(b"-"); } let mut t = [0; 20]; let mut i = 20; let mut u = v.unsigned_abs(); loop { i -= 1; t[i] = b'0' + (u % 10) as u8; u /= 10; if u == 0 { break } } self.s(&t[i..]) }
    pub fn end(&mut self) { self.b[self.n] = b'\n'; sys(64, 1, self.b.as_ptr() as usize, self.n + 1); }
}
pub fn clock() -> usize { let mut t = [0usize; 2]; if sys(113, 1, t.as_mut_ptr() as usize, 0) != 0 { return 0 } t[0] * 1_000_000_000 + t[1] }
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
pub static mut KEPT: [u64; 30] = [0; 30];
pub fn kept(base: u64, rounds: u64) -> u64 { unsafe { registers(addr_of_mut!(KEPT) as *mut u64, base, rounds); KEPT.iter().fold(7, |h, v| (h ^ *v).wrapping_mul(0x100000001b3)) } }

// ---- sleeping ----
pub fn nap(seconds: isize, nanos: isize) -> isize { let t = [seconds, nanos]; sys6(115, [1, 0, t.as_ptr() as usize, 0, 0, 0]) }

// ---- copies of this program ----
pub fn sys6(n: usize, a: [usize; 6]) -> isize { let r; unsafe { asm!("ecall", in("a7") n, inlateout("a0") a[0] => r, in("a1") a[1], in("a2") a[2], in("a3") a[3], in("a4") a[4], in("a5") a[5]) } r }
pub fn fork() -> isize { sys6(220, [17, 0, 0, 0, 0, 0]) }
pub fn wait(pid: isize, options: usize) -> (isize, usize) { let mut s = [0i32; 2]; let r = sys6(260, [pid as usize, s.as_mut_ptr() as usize, options, 0, 0, 0]); (r, black_box(s)[0] as u32 as usize) }
pub fn ended(o: &mut Line, s: usize) { if s & 127 == 0 { o.s(b"exit ").d((s >> 8 & 255) as isize); } else { o.s(b"killed ").d((s & 127) as isize); } }
/// The parent changes it after every start; a child must keep the value it got.
pub static mut MARK: usize = 0;
pub fn mark(v: usize) { unsafe { addr_of_mut!(MARK).write_volatile(v) } }
pub fn marked() -> usize { unsafe { addr_of_mut!(MARK).read_volatile() } }
/// Every program starts two more, `depth` levels deep; the codes flow back up.
pub fn tree(depth: usize, s: usize) -> usize {
    if depth == 0 { return s.wrapping_mul(7) & 255 }
    let mut p = [0isize; 2];
    for i in 0..2 { p[i] = fork(); if p[i] == 0 { sys(93, tree(depth - 1, s * 2 + i + 1), 0, 0); } }
    let mut r = s;
    for i in 0..2 { let (w, e) = wait(p[i], 0); r = r.wrapping_mul(3) + if w == p[i] { e >> 8 & 255 } else { 999 } }
    r & 255
}

// ---- memory on request ----
pub static mut MAPS: [(usize, usize); 8] = [(0, 0); 8];
pub fn map(slot: usize, len: usize, prot: usize) -> isize { map_as(slot, len, prot, 0x22) }
pub fn map_as(slot: usize, len: usize, prot: usize, flags: usize) -> isize {
    let r = sys6(222, [0, len, prot, flags, usize::MAX, 0]);
    if r < 0 && r > -4096 { return r }
    unsafe { MAPS[slot] = (r as usize, len) } (r & 4095) as isize
}
pub fn at(slot: usize, offset: usize) -> usize { unsafe { black_box(MAPS)[slot].0.wrapping_add(offset) } }
pub fn unmap(slot: usize, offset: usize, len: usize) -> isize { sys(215, at(slot, offset), len, 0) }
pub fn protect(slot: usize, offset: usize, len: usize, prot: usize) -> isize { sys(226, at(slot, offset), len, prot) }
pub fn dirty(a: usize, len: usize) -> usize { let mut n = 0; for i in 0..len { if unsafe { ((a + i) as *const u8).read_volatile() } != 0 { n += 1 } } n }
pub fn sum(a: usize, len: usize) -> usize { let mut h = 0xcbf29ce484222325usize; for i in 0..len { h = (h ^ unsafe { ((a + i) as *const u8).read_volatile() } as usize).wrapping_mul(0x100000001b3) } h }
pub fn fill(a: usize, len: usize, base: usize) { for i in 0..len { unsafe { ((a + i) as *mut u8).write_volatile((i.wrapping_mul(base) >> 5) as u8) } } }
/// Map, use every page, give back; returns what went wrong.
pub fn churn(len: usize, times: usize) -> usize {
    let mut bad = 0;
    for t in 0..times { if map(7, len, 3) != 0 { return 1000 + t }
        for p in (0..len).step_by(4096) { let q = at(7, p) as *mut usize; unsafe { if q.read_volatile() != 0 { bad += 1 } q.write_volatile(p + t + 1) } }
        if unmap(7, 0, len) != 0 { return 2000 + t } }
    bad
}
/// A few pages of a large mapping, and one that only a call touches.
pub fn sparse(len: usize, touches: usize, base: usize) -> isize {
    let r = map(6, len, 3); if r != 0 { return r }
    let gap = len / touches & !4095; let mut bad = 0;
    for i in 0..touches { let q = at(6, i * gap + base % 500 * 8) as *mut usize; unsafe { if q.read_volatile() != 0 { bad += 1 } q.write_volatile(base ^ i) } }
    for i in 0..touches { let q = at(6, i * gap + base % 500 * 8) as *mut usize; if unsafe { q.read_volatile() } != base ^ i { bad += 100 } }
    let t = at(6, gap - 4096); if sys(113, 1, t, 0) != 0 { bad += 10_000 }
    if unsafe { (t as *const [usize; 2]).read_volatile() } == [0, 0] { bad += 20_000 }
    if unmap(6, 0, len) != 0 { bad += 40_000 } bad
}

// ---- shared memory ----
/// Two programs count in turn through one shared page; nobody waits in the kernel.
pub fn relay(rounds: usize, base: usize) -> usize {
    use core::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    if map_as(5, 4096, 3, 0x21) != 0 { return 1 }
    let page = unsafe { &*(at(5, 0) as *const [AtomicUsize; 2]) };
    let p = fork(); let me = (p == 0) as usize;
    for i in 0..rounds {
        if i % 2 != me { continue }
        while page[0].load(SeqCst) != i { sys(124, 0, 0, 0); }
        page[1].store(page[1].load(SeqCst).wrapping_mul(31) ^ base ^ i, SeqCst); page[0].store(i + 1, SeqCst);
    }
    if p == 0 { sys(93, 0, 0, 0); }
    let (w, _) = wait(p, 0); let h = page[1].load(SeqCst); if w != p || unmap(5, 0, 4096) != 0 { 2 } else { h }
}
/// Share, let a child write every page, look, give back.
pub fn churn_shared(len: usize, times: usize) -> usize {
    let mut bad = 0;
    for t in 0..times { if map_as(4, len, 3, 0x21) != 0 { return 1000 + t }
        let p = fork(); if p == 0 { for q in (0..len).step_by(4096) { unsafe { (at(4, q) as *mut usize).write_volatile(q + t + 1) } } sys(93, 0, 0, 0); }
        wait(p, 0); for q in (0..len).step_by(4096) { if unsafe { (at(4, q) as *const usize).read_volatile() } != q + t + 1 { bad += 1 } }
        if unmap(4, 0, len) != 0 { return 2000 + t } }
    bad
}

// ---- files (ticket 12) and what pipes share with them (ticket 13) ----
pub static mut FD: [isize; 10] = [-1; 10];
pub fn fd(slot: usize) -> usize { unsafe { black_box(FD)[slot] as usize } }
static mut BIG: [u8; 80_000] = [0; 80_000];
pub fn big(at: usize) -> usize { black_box(addr_of_mut!(BIG) as usize + at) }
/// `name` ends with a zero byte.
pub fn open(slot: usize, name: &[u8], flags: usize) -> isize { let r = sys6(56, [-100isize as usize, name.as_ptr() as usize, flags, 0o644, 0, 0]); unsafe { FD[slot] = r } r }
pub fn remove(name: &[u8]) -> isize { sys(35, -100isize as usize, name.as_ptr() as usize, 0) }
pub fn shut(slot: usize) -> isize { sys(57, fd(slot), 0, 0) }
pub fn seek(slot: usize, by: isize, whence: usize) -> isize { sys(62, fd(slot), by as usize, whence) }
pub fn put(slot: usize, at: usize, len: usize, base: usize) -> isize { fill(big(at), len, base); sys(64, fd(slot), big(at), len) }
/// The result, and a hash of the whole buffer: nothing after the bytes that
/// were read may have changed.
pub fn get(o: &mut Line, slot: usize, at: usize, len: usize) { fill(big(at), len, 77); let r = sys(63, fd(slot), big(at), len); o.s(b"get ").d(r).s(b" ").d((sum(big(at), len) % 100_000) as isize); }
/// Record `id` at `a`: its number, then bytes that only it has.
fn record(a: usize, id: usize, len: usize, base: usize) { fill(a, len, base ^ id << 9 | 1); unsafe { (a as *mut usize).write_unaligned(id) } }
/// Several children write records to the end of one file; none may be torn or
/// lost, in whatever order they come.
pub fn appenders(o: &mut Line, name: &[u8], k: usize, each: usize, len: usize, base: usize) {
    o.s(b"appenders"); let mut p = [0isize; 8];
    for i in 0..k { p[i] = fork(); if p[i] == 0 { open(9, name, 0x441); let mut bad = 0;
        for j in 0..each { record(big(8), i * 100 + j, len, base); if sys(64, fd(9), big(8), len) != len as isize { bad += 1 } if j % 2 == 0 { sys(124, 0, 0, 0); } } sys(93, bad, 0, 0); } }
    for i in 0..k { let (_, e) = wait(p[i], 0); o.s(b" "); ended(o, e); }
    open(9, name, 0); let (mut n, mut h) = (0, 0usize);
    loop { let r = sys(63, fd(9), big(8), len); if r != len as isize { o.s(b", then ").d(r); break } n += 1; h = h.wrapping_add(sum(big(8), len)); }
    o.s(b", ").d(n).s(b" records ").d((h % 100_000) as isize); shut(9); o.s(b" ").d(remove(name));
}
/// Files with a hole, made and removed again; returns what went wrong.
pub fn holes(name: &[u8], times: usize, v: usize) -> usize {
    let mut bad = 0; let mut before = 0;
    for t in 0..times {
        if open(9, name, 0xc2) < 0 { return 100_000 + t }
        let end = 1_000_000 + t * 8; seek(9, end as isize, 0); let x = [t + 1]; if sys(64, fd(9), x.as_ptr() as usize, 8) != 8 { bad += 1 }
        // Where the last file had data, this one has none.
        seek(9, before as isize, 0); if sys(63, fd(9), big(0), 200) != 200 || dirty(big(0), 200) != 0 { bad += 10 }
        before = (v >> t % 40) % 900_000; seek(9, before as isize, 0); if put(9, 0, 200, v | 1) != 200 { bad += 100 }
        seek(9, -8, 2); let mut y = [0usize]; if sys(63, fd(9), y.as_mut_ptr() as usize, 8) != 8 || black_box(y)[0] != t + 1 { bad += 1000 }
        shut(9); if remove(name) != 0 { bad += 10_000 }
    }
    bad
}
/// Several small files at once: `name` with two more digits each.
pub fn few(o: &mut Line, name: &[u8], count: usize, v: usize) {
    let mut n = [0u8; 64]; let l = name.len() - 1; n[..l].copy_from_slice(&name[..l]); let (mut bad, mut h) = (0, 7usize);
    let mut call = |i: usize| { n[l] = b'0' + (i / 10) as u8; n[l + 1] = b'0' + (i % 10) as u8; black_box(n) };
    for i in 0..count { let m = call(i); if open(9, &m, 0xc1) < 0 || put(9, 0, 20 + i * 7, v ^ i << 6 | 1) != 20 + i as isize * 7 { bad += 1 } shut(9); }
    for i in 0..count { let m = call(i); if open(9, &m, 0) < 0 { bad += 100 } let r = sys(63, fd(9), big(0), 1000); h = h.wrapping_mul(31) ^ sum(big(0), r.clamp(0, 1000) as usize); shut(9); }
    for i in 0..count { let m = call(i); if remove(&m) != 0 || open(9, &m, 0) != -2 { bad += 10_000 } }
    o.s(b"few ").d(bad).s(b" ").d((h % 100_000) as isize);
}
