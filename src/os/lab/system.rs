
// ---- what a C library asks for (ticket 25) ----
/// A program after this one reads it: SQLite its SQL.
pub fn scribe(o: &mut Line, name: &[u8], text: &[u8]) { open(9, name, 0x241); let r = sys(64, fd(9), text.as_ptr() as usize, text.len()); o.s(b"scribe ").d(r).s(b" ").d(shut(9)).end(); }

global_asm!(
    // floats(call, out, base, step, fcsr, rounds): every floating-point register gets a value
    // of its own; then some turns and a call; then all of them, and fcsr, go to `out`.
    ".globl floats", "floats:", "addi sp, sp, -112",
    "fsd fs0, 0(sp)", "fsd fs1, 8(sp)", "fsd fs2, 16(sp)", "fsd fs3, 24(sp)", "fsd fs4, 32(sp)", "fsd fs5, 40(sp)", "fsd fs6, 48(sp)", "fsd fs7, 56(sp)", "fsd fs8, 64(sp)", "fsd fs9, 72(sp)", "fsd fs10, 80(sp)", "fsd fs11, 88(sp)",
    "sd a1, 96(sp)", "mv t6, a0", "mv t5, a5", "fscsr a4",
    "fmv.d.x f0, a2", "add a2, a2, a3", "fmv.d.x f1, a2", "add a2, a2, a3", "fmv.d.x f2, a2", "add a2, a2, a3", "fmv.d.x f3, a2", "add a2, a2, a3", "fmv.d.x f4, a2", "add a2, a2, a3", "fmv.d.x f5, a2", "add a2, a2, a3", "fmv.d.x f6, a2", "add a2, a2, a3", "fmv.d.x f7, a2", "add a2, a2, a3",
    "fmv.d.x f8, a2", "add a2, a2, a3", "fmv.d.x f9, a2", "add a2, a2, a3", "fmv.d.x f10, a2", "add a2, a2, a3", "fmv.d.x f11, a2", "add a2, a2, a3", "fmv.d.x f12, a2", "add a2, a2, a3", "fmv.d.x f13, a2", "add a2, a2, a3", "fmv.d.x f14, a2", "add a2, a2, a3", "fmv.d.x f15, a2", "add a2, a2, a3",
    "fmv.d.x f16, a2", "add a2, a2, a3", "fmv.d.x f17, a2", "add a2, a2, a3", "fmv.d.x f18, a2", "add a2, a2, a3", "fmv.d.x f19, a2", "add a2, a2, a3", "fmv.d.x f20, a2", "add a2, a2, a3", "fmv.d.x f21, a2", "add a2, a2, a3", "fmv.d.x f22, a2", "add a2, a2, a3", "fmv.d.x f23, a2", "add a2, a2, a3",
    "fmv.d.x f24, a2", "add a2, a2, a3", "fmv.d.x f25, a2", "add a2, a2, a3", "fmv.d.x f26, a2", "add a2, a2, a3", "fmv.d.x f27, a2", "add a2, a2, a3", "fmv.d.x f28, a2", "add a2, a2, a3", "fmv.d.x f29, a2", "add a2, a2, a3", "fmv.d.x f30, a2", "add a2, a2, a3", "fmv.d.x f31, a2",
    "1: addi t5, t5, -1", "bnez t5, 1b", "ld a7, 0(t6)", "ld a0, 8(t6)", "ld a1, 16(t6)", "ld a2, 24(t6)", "li a3, 0", "li a4, 0", "ecall",
    "ld t1, 96(sp)", "frcsr t0", "sd t0, 256(t1)",
    "fsd f0, 0(t1)", "fsd f1, 8(t1)", "fsd f2, 16(t1)", "fsd f3, 24(t1)", "fsd f4, 32(t1)", "fsd f5, 40(t1)", "fsd f6, 48(t1)", "fsd f7, 56(t1)", "fsd f8, 64(t1)", "fsd f9, 72(t1)", "fsd f10, 80(t1)", "fsd f11, 88(t1)", "fsd f12, 96(t1)", "fsd f13, 104(t1)", "fsd f14, 112(t1)", "fsd f15, 120(t1)",
    "fsd f16, 128(t1)", "fsd f17, 136(t1)", "fsd f18, 144(t1)", "fsd f19, 152(t1)", "fsd f20, 160(t1)", "fsd f21, 168(t1)", "fsd f22, 176(t1)", "fsd f23, 184(t1)", "fsd f24, 192(t1)", "fsd f25, 200(t1)", "fsd f26, 208(t1)", "fsd f27, 216(t1)", "fsd f28, 224(t1)", "fsd f29, 232(t1)", "fsd f30, 240(t1)", "fsd f31, 248(t1)",
    "fscsr zero", "fld fs0, 0(sp)", "fld fs1, 8(sp)", "fld fs2, 16(sp)", "fld fs3, 24(sp)", "fld fs4, 32(sp)", "fld fs5, 40(sp)", "fld fs6, 48(sp)", "fld fs7, 56(sp)", "fld fs8, 64(sp)", "fld fs9, 72(sp)", "fld fs10, 80(sp)", "fld fs11, 88(sp)", "addi sp, sp, 112", "ret",
);
extern "C" { fn floats(call: *const usize, out: *mut u64, base: usize, step: usize, fcsr: usize, rounds: usize) -> isize; }
/// Values for all of them, some rounds, a call: its result, and how many are not the same.
fn carried(v: usize, rounds: usize, call: [usize; 4]) -> (isize, usize) { let (base, step) = (v | 1, (v >> 7 | 1) << 9 | 7); let fcsr = v % 5 << 5 | v >> 9 & 31; let mut out = [0u64; 33];
    let r = unsafe { floats(call.as_ptr(), out.as_mut_ptr(), base, step, fcsr, rounds) }; let out = black_box(out); let mut bad = (out[32] != fcsr as u64) as usize; for i in 0..32 { if out[i] != base.wrapping_add(step.wrapping_mul(i)) as u64 { bad += 1 } } (r, bad) }
/// Several programs use the floating-point registers at the same time, over turns, sleeps
/// and copies of themselves; then all of them calculate.
pub fn reals(o: &mut Line, k: usize, rounds: usize, v: usize) { let t = [0usize, 2_000_000]; let mut p = [0isize; 8];
    let work = |i: usize| { let mut bad = 0; let v = v ^ i << 40 ^ i; for (n, call) in [[124, 0, 0, 0], [115, 1, 0, t.as_ptr() as usize], [178, 0, 0, 0], [64, 1, t.as_ptr() as usize, 0]].into_iter().enumerate() { bad += carried(v.rotate_left(n as u32 * 9), rounds, call).1 } bad };
    for i in 1..=k { p[i] = fork(); if p[i] == 0 { let bad = work(i); sys(94, bad.min(99) + (part(i, rounds / 40, v) % 100) as usize, 0, 0); } }
    let bad = work(0); let (r, more) = carried(!v, 10, [220, 17, 0, 0]); if r == 0 { sys(94, more.min(99) + 100, 0, 0); } let (_, s) = wait(r, 0);
    o.s(b"reals ").d((bad + more) as isize).s(b" "); ended(o, s); for i in 1..=k { let (_, s) = wait(p[i], 0); o.s(b" "); ended(o, s); } o.s(b" sum ").d((part(0, rounds / 40, v) >> 12 & 0xff_ffff) as isize).end(); }
/// The bits of a long sum: one wrong register, or one wrong rounding, changes them.
fn part(i: usize, n: usize, v: usize) -> u64 { let mut x = 1.0 + (v % 1000) as f64 / 7.0 + i as f64; let mut s = 0.0f64; for j in 1..n.max(50) { let d = black_box(j) as f64; s += x / d - 1.0 / (x + d); x = x * 0.75 + 1.0 / d } (s + x).to_bits() }

/// The heap: more, less, and more again; what comes new is full of zeros.
pub fn heap(o: &mut Line, pages: usize, v: usize) { let brk = |a: usize| sys(214, a, 0, 0) as usize; let start = brk(0); let end = start + pages * PAGE + v % PAGE; let mut bad = 0; let got = brk(end); if got != end { bad += 1 } if brk(0) != end { bad += 10 }
    let first = (start + PAGE - 1) & !(PAGE - 1); if dirty(start, end - start) != 0 { bad += 100 } fill(start, end - start, v | 1); let h = sum(start, end - start);
    let half = first + pages / 2 * PAGE; if brk(half) != half { bad += 1000 } if brk(end) != end { bad += 10_000 } if dirty(half, end - half) != 0 { bad += 100_000 } fill(start, end - start, v | 1); if sum(start, end - start) != h { bad += 1_000_000 }
    // What is not possible changes nothing.
    let same = brk(1 << 45) == end && brk(start - 4096 * 64) == end && brk(8) == end; let c = fork(); if c == 0 { let r = brk(first + PAGE); sys(94, (r == first + PAGE) as usize, 0, 0); } let (_, s) = wait(c, 0); let still = brk(0) == end && sum(start, end - start) == h;
    let c = fork(); if c == 0 { brk(half); unsafe { ((end - 1) as *mut u8).write_volatile(1) } sys(94, 1, 0, 0); } let (_, s2) = wait(c, 0); o.s(b"heap ").d(bad).s(b" same ").d(same as isize).s(b" copy "); ended(o, s); o.s(b" still ").d(still as isize).s(b" gone "); ended(o, s2); if brk(start) != start { o.s(b" not back"); } o.end(); }

/// `mmap` at an address: over a part of an area, which gets new pages there; and an area
/// that allows nothing.
pub fn places(o: &mut Line, pages: usize, v: usize) { let at = area(pages * PAGE, false); fill(at, pages * PAGE, v | 1); let (a, n) = (1 + v % (pages / 2), 1 + v / 7 % (pages / 3)); let fixed = |addr: usize, len: usize, prot: usize| sys6(222, [addr, len, prot, 0x32, usize::MAX, 0]);
    let r = fixed(at + a * PAGE, n * PAGE, 3); let new = dirty(at + a * PAGE, n * PAGE); let rest = |from: usize, to: usize| (from * PAGE..to * PAGE).filter(|&i| unsafe { ((at + i) as *const u8).read_volatile() } != (i.wrapping_mul(v | 1) >> 5) as u8).count(); let old = rest(0, a) + rest(a + n, pages);
    fill(at + a * PAGE, n * PAGE, !v | 1); let r2 = fixed(at + a * PAGE, PAGE, 0); let odd = fixed(at + a * PAGE + 8, PAGE, 3); let c = fork(); if c == 0 { black_box(unsafe { ((at + a * PAGE + v % PAGE) as *const u8).read_volatile() }); sys(94, 1, 0, 0); } let (_, s) = wait(c, 0);
    let before = old + rest(0, a) + rest(a + n, pages); o.s(b"places ").d((r == (at + a * PAGE) as isize) as isize).s(b" new ").d(new as isize).s(b" old ").d(before as isize).s(b" closed ").d((r2 == (at + a * PAGE) as isize) as isize).s(b" "); ended(o, s); o.s(b" odd ").d(odd).end(); give_back(at, pages * PAGE); }

/// `fstat` and `newfstatat`: the kind (the upper bits of the mode), the size, whether the
/// links are at least 1.
fn told(o: &mut Line, r: isize, s: &[u32; 32]) { let s = black_box(*s); if r != 0 { o.s(b" ").d(r); return } o.s(b" ").d((s[4] >> 12) as isize).s(b":").d(if s[4] >> 12 == 4 { 0 } else { (s[12] as usize | (s[13] as usize) << 32) as isize }); if s[5] == 0 { o.s(b" no links"); } }
fn stat(o: &mut Line, slot: usize) -> usize { let mut s = [7u32; 32]; let r = sys(80, fd(slot), s.as_mut_ptr() as usize, 0); told(o, r, &s); let s = black_box(s); s[2] as usize }
fn stat_of(o: &mut Line, name: &[u8]) -> usize { let mut s = [7u32; 32]; let r = sys6(79, [-100isize as usize, name.as_ptr() as usize, s.as_mut_ptr() as usize, 0, 0, 0]); told(o, r, &s); let s = black_box(s); s[2] as usize }

/// A file gets shorter and longer; `pread64` and `pwrite64` leave the position alone.
pub fn sizes(o: &mut Line, name: &[u8], len: usize, v: usize) { o.s(b"sizes").d(open(8, name, 0x242).min(0)); let cut = |n: usize| sys(46, fd(8), n, 0); put(8, 0, len, v | 1); stat(o, 8); let less = 1 + v % (len - 1);
    o.s(b" cut ").d(cut(less)); stat(o, 8); o.s(b" ").d(cut(len)); stat(o, 8); let at = |slot: usize, n: usize, a: usize, off: isize, w: bool| sys6(if w { 68 } else { 67 }, [fd(slot), a, n, off as usize, 0, 0]);
    // What was cut off is zeros now, and the position is where the first write left it.
    let r = at(8, len, big(0), 0, false); let zeros = dirty(big(less), len - less); let h = sum(big(0), less); fill(big(0), less, v | 1); let same = h == sum(big(0), less); let x = [v; 2]; let w = at(8, 16, x.as_ptr() as usize, (len + 5000) as isize, true); let place = seek(8, 0, 1);
    o.s(b" got ").d(r).s(b" ").d(zeros as isize).s(b" ").d(same as isize).s(b" put ").d(w).s(b" at ").d(place); stat(o, 8); let r = at(8, 100, big(0), (len + 4950) as isize, false); o.s(b" end ").d(r).s(b" ").d(small(sum(big(0), 66)));
    let none = at(8, 100, big(0), (len + 9000) as isize, false); let below = at(8, 100, big(0), -1, false); open(7, name, 0); let read_only = sys(46, fd(7), 1, 0); let w = at(7, 4, big(0), 0, true); shut(7); let under = cut(-5isize as usize); let synced = sys(82, fd(8), 0, 0) + sys(83, fd(8), 0, 0); let no = sys(82, 60, 0, 0); shut(8);
    o.s(b" no ").d(none).s(b" ").d(below).s(b" ").d(read_only).s(b" ").d(w).s(b" ").d(under).s(b" ").d(synced).s(b" ").d(no).s(b" ").d(remove(name)); stat_of(o, name); o.end(); }

/// One call that writes, or reads, several pieces.
pub fn pieces(o: &mut Line, name: &[u8], v: usize) { open(8, name, 0x242); let l = [1 + v % 700, 0, 5000 + v / 3 % 3000, 9]; fill(big(0), 20_000, v | 1); let list = |from: usize| [[big(from), l[0]], [8, l[1]], [big(from + 4001), l[2]], [big(from + 15_000), l[3]]];
    let all = l.iter().sum::<usize>(); let w = list(0); let r = sys(66, fd(8), w.as_ptr() as usize, 4); let h = [sum(big(0), l[0]), sum(big(4001), l[2]), sum(big(15_000), l[3])]; seek(8, 0, 0); for i in 0..20_000 { unsafe { (big(20_000 + i) as *mut u8).write_volatile(7) } } let w = list(20_000); let g = sys(65, fd(8), w.as_ptr() as usize, 4);
    let same = h == [sum(big(20_000), l[0]), sum(big(24_001), l[2]), sum(big(35_000), l[3])]; let beside = unsafe { ((big(20_000) + l[0]) as *const u8).read_volatile() }; let end = sys(65, fd(8), w.as_ptr() as usize, 4); seek(8, -5, 2); let few = sys(65, fd(8), w.as_ptr() as usize, 4); let bad = sys(66, fd(8), 64, 2); let many = sys(66, fd(8), w.as_ptr() as usize, 1025); let none = sys(66, fd(8), w.as_ptr() as usize, 0);
    o.s(b"pieces ").d(r - all as isize).s(b" ").d(g - all as isize).s(b" ").d(same as isize).s(b" ").d(beside as isize).s(b" then ").d(end).s(b" ").d(few).s(b" no ").d(bad).s(b" ").d(many).s(b" ").d(none).s(b" "); shut(8); o.d(remove(name)).end(); }

/// The folder, and what names mean.
pub fn folder(o: &mut Line, name: &[u8], v: usize) { o.s(b"folder"); stat_of(o, b".\0"); let r = open(8, b".\0", 0x90000); o.s(b" ").d(r.min(0)); stat(o, 8); o.s(b" sync ").d(sys(82, fd(8), 0, 0)).s(b" ").d(sys(63, fd(8), big(0), 10)).s(b" ").d(shut(8)); let mut b = [0u8; 200]; let r = sys(17, b.as_mut_ptr() as usize, 200, 0); let b = black_box(b); let n = b.iter().position(|c| *c == 0).unwrap_or(0) as isize;
    o.s(b" here ").d((r == n + 1 && b[0] == b'/') as isize).s(b" ").d(sys(17, b.as_ptr() as usize, 1, 0)); stat_of(o, name); open(8, name, 0x241); put(8, 0, 10 + v % 90, v); stat_of(o, name); let mut dotted = [0u8; 70]; dotted[..2].copy_from_slice(b"./"); dotted[2..2 + name.len()].copy_from_slice(name); let two = stat_of(o, &dotted); open(7, name, 0); let same = stat(o, 7) == two && stat(o, 8) == two; shut(7); shut(8);
    // Another file is another inode.
    let mut other = [0u8; 70]; other[0] = b'z'; other[1..1 + name.len()].copy_from_slice(name); open(7, &other, 0xc1); let same = same && stat(o, 7) != two; shut(7); let same = same && remove(&other) == 0;
    o.s(b" same ").d(same as isize).s(b" flags ").d(sys6(56, [-100isize as usize, name.as_ptr() as usize, 0xa8000, 0, 0, 0]).min(0)).s(b" way ").d(sys6(56, [-100isize as usize, b"none/x\0".as_ptr() as usize, 0x42, 0o600, 0, 0])).s(b" ").d(remove(name)); for n in 3..8 { sys(57, n, 0, 0); } o.end(); }

/// Two or three programs lock parts of one file, one after the other in an order that all
/// know. `x`: another one has it; for a question: `-` free, a letter who has it.
pub fn locks(o: &mut Line, name: &[u8], k: usize, n: usize, v: usize) { let b = board(); open(8, name, 0x242); put(8, 0, 50, 3); shut(8); let say = |t: usize| unsafe { &*((b as *const _ as usize + 512 + t) as *const core::sync::atomic::AtomicU8) }; let mut p = [0isize; 4]; let mut me = 0; b[1].store(sys(172, 0, 0, 0) as u32, SeqCst);
    for i in 1..=k { p[i] = fork(); if p[i] == 0 { me = i; b[1 + i].store(sys(172, 0, 0, 0) as u32, SeqCst); break } }
    let who = |t: usize| stamp(t + 3, v) >> 40; if me == 0 { for i in 1..=k { until_is(&b[1 + i], 1); } b[7].store(1, SeqCst); } else { until_is(&b[7], 1); } open(8, name, 2);
    for t in 0..n { if who(t) % (k + 1) != me { until_is(&b[0], t as u32 + 1); continue } let x = stamp(t + 9, v ^ 0x55) >> 13; let (from, len) = (x % 24, if x >> 6 & 15 == 0 { 0 } else { 1 + (x >> 10) % 9 }); let mut f = [(x >> 20) % 3, from, len, 0]; let kind = (x >> 30) % 11; let a = f.as_mut_ptr() as usize;
        let c = if kind < 7 { match sys(25, fd(8), 6, a) { 0 => b'0', -11 => b'x', _ => b'?' } } else if kind < 10 { f[0] %= 2; let r = sys(25, fd(8), 5, a); let f = black_box(f); if r != 0 { b'?' } else if f[0] & 0xffff == 2 { b'-' } else if k > 1 { b'!' } else { let owner = (0..=k).find(|&i| b[1 + i].load(SeqCst) == f[3] as u32); b'a' + owner.unwrap_or(20) as u8 } }
            // Closing any number of the file ends all locks of the program on it.
            else { open(7, name, 0); shut(7); b'c' }; say(t).store(c, SeqCst); b[0].store(t as u32 + 1, SeqCst); }
    if me > 0 { sys(94, 0, 0, 0); } for i in 1..=k { wait(p[i], 0); } let f = [1usize, 0, 0, 0]; let r = sys(25, fd(8), 6, f.as_ptr() as usize); let odd = [3usize, 0, 0, 0]; let r2 = sys(25, fd(8), 6, odd.as_ptr() as usize); open(7, name, 0); let r3 = sys(25, fd(7), 6, f.as_ptr() as usize); shut(7); let r4 = sys(25, 60, 6, f.as_ptr() as usize); let r5 = sys(25, fd(8), 1, 0) + sys(25, fd(8), 2, 1); shut(8);
    o.s(b"locks "); for t in 0..n.min(150) { o.s(&[say(t).load(SeqCst)]); } o.s(b" then ").d(r).s(b" ").d(r2).s(b" ").d(r3).s(b" ").d(r4).s(b" ").d(r5).s(b" ").d(remove(name)).end(); give_back(b as *const _ as usize, PAGE); }

/// Ticket 26: what round `j` of `steady` does: its bytes, how many go where, the size after
/// `ftruncate`, and the two pieces that follow.
fn turn(v: usize, j: usize) -> [usize; 6] { let x = v.wrapping_mul(j * 2 + 3); let (n, off) = (4200 + (x >> 20) % 4000, (x >> 40) % 3000); [x | 1, n, off, off + (x >> 7) % n, 1 + (x >> 9) % 3000, 4100 + (x >> 30) % 1000] }
/// A file's calls again and again while its server is killed, each after a short sleep, so
/// that the server can be away when it is made. Each may be sent twice. The file is there,
/// and empty. Wrong ones by kind: write, read, cut, size, pieces, position.
pub fn steady(o: &mut Line, name: &[u8], rounds: usize, v: usize) { let mut bad = [(open(8, name, 2) < 0) as isize, 0, 0, 0, 0, 0]; let rest = || { nap(0, 1_000_000); }; let at = |n: usize, a: usize, off: usize, w: bool| sys6(if w { 68 } else { 67 }, [fd(8), a, n, off, 0, 0]) == n as isize;
    for j in 0..rounds { let [x, n, off, less, a, b] = turn(v, j); seek(8, j as isize, 0); fill(big(0), n.max(a + b), x);
        rest(); if !at(n, big(0), off, true) { bad[0] += 1 } fill(big(20_000), n, 77); rest(); if !at(n, big(20_000), off, false) || sum(big(0), n) != sum(big(20_000), n) { bad[1] += 1 }
        rest(); if sys(46, fd(8), less, 0) != 0 { bad[2] += 1 } let mut s = [7u32; 32]; rest(); if sys(80, fd(8), s.as_mut_ptr() as usize, 0) != 0 || black_box(s)[12] as usize != less { bad[3] += 1 } if seek(8, 0, 1) != j as isize { bad[5] += 1 }
        let list = |from: usize| [[big(from), a], [big(from + a), b]]; seek(8, off as isize, 0); let w = list(0); rest(); if sys(66, fd(8), w.as_ptr() as usize, 2) != (a + b) as isize { bad[4] += 1 }
        seek(8, off as isize, 0); fill(big(20_000), a + b, 77); let w = list(20_000); rest(); if sys(65, fd(8), w.as_ptr() as usize, 2) != (a + b) as isize || sum(big(0), a + b) != sum(big(20_000), a + b) { bad[4] += 1 } if seek(8, 0, 1) != (off + a + b) as isize { bad[5] += 1 } }
    o.s(b"steady"); for x in bad { o.s(b" ").d(x); } o.s(b" ").d(shut(8)).end(); }
/// Ticket 26: the file of `steady` in the next boot, after the power went or not. It is as
/// after some of its calls; of the one that was under way the first bytes may be there.
pub fn left(o: &mut Line, name: &[u8], rounds: usize, v: usize) { const ROOM: usize = 12_288; let at = area(3 * ROOM, false); let part = |i: usize| unsafe { core::slice::from_raw_parts_mut((at + i * ROOM) as *mut u8, ROOM) }; let (old, new, got) = (part(0), part(1), part(2));
    let r = open(8, name, 0); let mut size = 0; if r >= 0 { loop { let n = sys(63, fd(8), at + 2 * ROOM + size, ROOM - size); if n <= 0 { break } size += n as usize } shut(8); }
    let mut had = 0; let mut good = r >= 0 && size == 0;
    for j in 0..rounds { let [x, n, off, less, a, b] = turn(v, j); for (cut, len) in [(false, n), (true, 0), (false, a + b)] { new.copy_from_slice(old); let has;
            if cut { new[less..].fill(0); has = less; good |= size == has && got == new }
            else { for i in 0..len { new[off + i] = (i.wrapping_mul(x) >> 5) as u8 } has = had.max(off + len); let same = (0..off + len).find(|&i| got[i] != new[i]).unwrap_or(off + len); good |= same >= off && got[same..] == old[same..] && (size == had || size > had && size <= same) }
            old.copy_from_slice(new); had = has; } }
    o.s(b"left ").s(if good { b"whole" } else { b"a mix" }); if !good { o.s(b", ").d(if r < 0 { r } else { size as isize }); } o.end(); give_back(at, 3 * ROOM); }
