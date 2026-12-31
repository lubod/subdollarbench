
// ---- copies that share memory (ticket 22) ----
const PAGE: usize = 4096;
/// Where in page `p` its number stands, and which.
fn cell(at: usize, p: usize) -> *mut usize { (at + p * PAGE + p.wrapping_mul(1096) % PAGE) as *mut usize }
fn stamp(p: usize, v: usize) -> usize { p.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ v }
fn set(at: usize, p: usize, v: usize) { unsafe { cell(at, p).write_volatile(stamp(p, v)) } }
fn is(at: usize, p: usize, v: usize) -> bool { unsafe { cell(at, p).read_volatile() == stamp(p, v) } }
fn set_all(at: usize, pages: usize, v: usize) { for p in 0..pages { set(at, p, v) } }
/// How many pages hold something else.
fn odd(at: usize, pages: usize, want: impl Fn(usize) -> usize) -> usize { (0..pages).filter(|&p| !is(at, p, want(p))).count() }
/// Words that parent and children share, to wait for each other.
fn board() -> &'static [AtomicU32; 8] { unsafe { &*(area(PAGE, true) as *const [AtomicU32; 8]) } }
fn until_is(w: &AtomicU32, v: u32) { while w.load(SeqCst) < v { nap(0, 300_000); } }

/// `k` children have the program's memory, all at the same time. Each writes to one
/// page in `every`, the program too; nobody sees what another one wrote.
pub fn crowd(o: &mut Line, pages: usize, k: usize, every: usize, v: usize) { let at = area(pages * PAGE, false); let b = board(); set_all(at, pages, v); let mut p = [0isize; 16];
    for i in 1..=k { p[i] = fork(); if p[i] < 0 { o.s(b"clone gave ").d(p[i]).end(); sys(94, 97, 0, 0); }
        if p[i] == 0 { let mine = |q: usize| if q % every == i { v ^ i << 32 } else { v }; let mut bad = odd(at, pages, |_| v); for q in (i..pages).step_by(every) { set(at, q, v ^ i << 32) }
            bad += odd(at, pages, mine); b[0].fetch_add(1, SeqCst); until_is(&b[1], 1); bad += odd(at, pages, mine); sys(94, bad.min(255), 0, 0); } }
    until_is(&b[0], k as u32); for q in (0..pages).step_by(every) { set(at, q, !v) } b[1].store(1, SeqCst);
    o.s(b"crowd"); for i in 1..=k { let (_, s) = wait(p[i], 0); o.s(b" "); ended(o, s); }
    o.s(b" odd ").d(odd(at, pages, |q| if q % every == 0 { !v } else { v }) as isize).s(b" ").d(small(sum(at + pages / 2 * PAGE, 2 * PAGE))).end(); give_back(at, pages * PAGE); give_back(b as *const _ as usize, PAGE); }

/// A copy of a copy of a copy; each changes some pages, and all exist until the last
/// one has looked at its memory.
pub fn chain(o: &mut Line, pages: usize, depth: usize, v: usize) { let at = area(pages * PAGE, false); set_all(at, pages, v);
    fn level(at: usize, pages: usize, d: usize, depth: usize, v: usize) -> usize { let want = |q: usize| { let l = q % 97; if l > 0 && l <= d { v ^ l << 40 } else { v } };
        let mut bad = odd(at, pages, want); if d < depth { let p = fork(); if p < 0 { return 240 }
            if p == 0 { for q in (d + 1..pages).step_by(97) { set(at, q, v ^ (d + 1) << 40) } let r = level(at, pages, d + 1, depth, v); sys(94, r, 0, 0); }
            let (_, s) = wait(p, 0); if s & 127 != 0 { return 241 } bad += (s >> 8) + odd(at, pages, want); } bad.min(239) }
    let bad = level(at, pages, 0, depth, v); o.s(b"chain ").d(bad as isize).s(b" ").d(small(sum(at + pages / 3 * PAGE, PAGE))).end(); give_back(at, pages * PAGE); }

/// Reads every page of an area that nobody wrote to, itself and through a call; then
/// writes to a few and reads all again.
pub fn reads(o: &mut Line, pages: usize, touches: usize, v: usize) { let at = area(pages * PAGE, false); let full = |p: usize| unsafe { cell(at, p).read_volatile() }; let mut n = (0..pages).filter(|&p| full(p) != 0).count();
    let mut fds = [0u32; 2]; sys(59, fds.as_mut_ptr() as usize, 0, 0); let f = black_box(fds); let mut b = [1u8; 512]; let mut r = 0;
    for i in 0..6 { r += sys(64, f[1] as usize, at + (v ^ i * 7919) % pages * PAGE + 100, 512); r += sys(63, f[0] as usize, b.as_mut_ptr() as usize, 512); if b.iter().any(|c| *c != 0) { n += 1 } } for x in f { sys(57, x as usize, 0, 0); }
    let step = pages / touches; for t in 0..touches { set(at, t * step + (v ^ t) % step, v) } let wrote = (0..pages).filter(|&p| full(p) != 0).count(); let bad = (0..touches).filter(|&t| !is(at, t * step + (v ^ t) % step, v)).count();
    o.s(b"reads ").d(n as isize).s(b" calls ").d(r).s(b" wrote ").d(wrote as isize).s(b" bad ").d(bad as isize).end(); give_back(at, pages * PAGE); }

/// The kernel's own writes: `clock_gettime`, `read`, `wait4` and `pipe2` store into pages
/// that two programs share. `up`: the child makes these calls, else its parent.
pub fn calls(o: &mut Line, v: usize, up: bool) { let at = area(8 * PAGE, false); let b = board(); for p in 0..8 { fill(at + p * PAGE, PAGE, v ^ p | 1) } let whole = sum(at, 8 * PAGE); let x = v % 400 * 8;
    let work = || { let mut bad = 0usize; let q = |p: usize| at + p * PAGE + x; if sys(113, 1, q(0), 0) != 0 { bad += 1 } if sys(59, q(3), 0, 0) != 0 { bad += 2 }
        let f = unsafe { (q(3) as *const [u32; 2]).read_volatile() }; let text = black_box([v as u8 | 1; 700]); if sys(64, f[1] as usize, text.as_ptr() as usize, 700) != 700 || sys(63, f[0] as usize, at + 2 * PAGE - 350, 700) != 700 { bad += 4 }
        if (0..700).any(|i| unsafe { ((at + 2 * PAGE - 350 + i) as *const u8).read_volatile() } != v as u8 | 1) { bad += 8 } for y in f { sys(57, y as usize, 0, 0); }
        let g = fork(); if g == 0 { sys(94, v & 63, 0, 0); } if sys6(260, [g as usize, q(4), 0, 0, 0, 0]) != g || unsafe { (q(4) as *const u32).read_volatile() } != (v as u32 & 63) << 8 { bad += 16 }
        let t = unsafe { (q(0) as *const [usize; 2]).read_volatile() }; if t[1] >= 1_000_000_000 || t[0] > 1 << 40 { bad += 32 } bad };
    let p = fork(); if p == 0 { let r = if up { work() } else { until_is(&b[0], 1); (sum(at, 8 * PAGE) != whole) as usize * 64 }; sys(94, r, 0, 0); }
    let mine = if up { 0 } else { let r = work(); b[0].store(1, SeqCst); r }; let (_, s) = wait(p, 0); if up && sum(at, 8 * PAGE) != whole { o.s(b"changed "); }
    o.s(b"calls ").d(mine as isize).s(b" "); ended(o, s); o.s(b" ").d(small(whole)).end(); give_back(at, 8 * PAGE); give_back(b as *const _ as usize, PAGE); }

/// `mprotect` on pages that two programs share: each has its own rights, and a page
/// that becomes writable again is still not the other one's.
pub fn rights(o: &mut Line, pages: usize, first: usize, v: usize, up: bool) { let at = area(pages * PAGE, false); let b = board(); set_all(at, pages, v);
    let work = || { let r = sys(226, at, pages * PAGE, first) + sys(226, at, pages * PAGE, 3); for p in (0..pages).step_by(3) { set(at, p, !v) } r as usize + odd(at, pages, |p| if p % 3 == 0 { !v } else { v }) };
    let p = fork(); if p == 0 { let r = if up { work() } else { until_is(&b[0], 1); odd(at, pages, |_| v) }; sys(94, r.min(255), 0, 0); }
    let mine = if up { 0 } else { let r = work(); b[0].store(1, SeqCst); r }; let (_, s) = wait(p, 0); let bad = odd(at, pages, |p| if !up && p % 3 == 0 { !v } else { v });
    o.s(b"rights ").d(mine as isize).s(b" "); ended(o, s); o.s(b" odd ").d(bad as isize);
    // Shared since a `clone`, and only for reading: a write is still wrong.
    sys(226, at, pages * PAGE, 1); let p = fork(); if p == 0 { let q = at + v % pages * PAGE; if odd(at, pages, |p| if !up && p % 3 == 0 { !v } else { v }) == 0 { unsafe { (q as *mut u8).write_volatile(1) } } sys(94, 96, 0, 0); }
    let (_, s) = wait(p, 0); o.s(b" then "); ended(o, s); o.end(); give_back(at, pages * PAGE); give_back(b as *const _ as usize, PAGE); }

/// `madvise(.., 4)`: the pages are gone, the area is not. More goes through it than the
/// machine has.
pub fn drops(o: &mut Line, pages: usize, times: usize, v: usize) { let at = area(pages * PAGE, false); let zero = |from: usize, n: usize| (from..from + n).filter(|&p| unsafe { cell(at, p).read_volatile() } != 0).count(); let half = pages / 2; let mut bad = 0; let mut r = 0;
    for t in 0..times { set_all(at, pages, v ^ t); r += sys(233, at, half * PAGE, 4); bad += zero(0, half) + (half..pages).filter(|&p| !is(at, p, v ^ t)).count(); r += sys(233, at + half * PAGE, (pages - half) * PAGE - 5, 4); bad += zero(half, pages - half); }
    set_all(at, pages, v); let p = fork(); if p == 0 { let r = sys(233, at, half * PAGE, 4); let bad = zero(0, half) + (half..pages).filter(|&p| !is(at, p, v)).count(); set_all(at, 20, 1); sys(94, (r != 0) as usize * 100 + bad.min(99), 0, 0); }
    let (_, s) = wait(p, 0); let kept = odd(at, pages, |_| v); let e = [sys(233, at + 8, PAGE, 4), sys(233, at, 0, 4)];
    o.s(b"drops ").d(r).s(b" bad ").d(bad as isize).s(b" kept ").d(kept as isize).s(b" "); ended(o, s); for x in e { o.s(b" ").d(x); } o.end(); give_back(at, pages * PAGE); }

/// Children that end at once, `times` times; after each the program writes to all of
/// its memory again: a page that has one owner needs no new one.
pub fn last(o: &mut Line, pages: usize, times: usize, v: usize) { let at = area(pages * PAGE, false); set_all(at, pages, v); let mut bad = 0;
    for t in 0..times { let p = fork(); if p <= 0 { sys(94, (p < 0) as usize * 95 + (t & 7), 0, 0); } let (_, s) = wait(p, 0); if s != (t & 7) << 8 { bad += 10_000 } for q in 0..pages { if !is(at, q, v ^ t.saturating_sub(1)) { bad += 1 } set(at, q, v ^ t) } }
    o.s(b"last ").d(bad).s(b" ").d(small(sum(at, 3 * PAGE))).end(); give_back(at, pages * PAGE); }

/// A shared area stays shared, a private one beside it does not, whatever the pages went
/// through before.
pub fn shares(o: &mut Line, pages: usize, v: usize) { let (all, own) = (area(pages * PAGE, true), area(pages * PAGE, false)); set_all(all, pages / 2, v); set_all(own, pages, v); let b = board();
    let p = fork(); if p == 0 { let q = fork(); let me = if q == 0 { 2 } else { 1 }; for x in (me..pages).step_by(3) { set(all, x, v ^ me); set(own, x, v ^ me) } b[0].fetch_add(1, SeqCst); until_is(&b[0], 2);
        let bad = odd(own, pages, |x| if x % 3 == me { v ^ me } else { v }) + (0..pages).filter(|&x| x % 3 > 0 && !is(all, x, v ^ x % 3)).count(); let more = if q > 0 { wait(q, 0).1 >> 8 } else { 0 }; sys(94, (bad + more).min(255), 0, 0); }
    let (_, s) = wait(p, 0); o.s(b"shares "); ended(o, s); o.s(b" all ").d((0..pages).filter(|&x| x % 3 > 0 && !is(all, x, v ^ x % 3)).count() as isize).s(b" own ").d(odd(own, pages, |_| v) as isize).end();
    give_back(all, pages * PAGE); give_back(own, pages * PAGE); give_back(b as *const _ as usize, PAGE); }

/// More copies are written to than there is memory. A child may be ended for it with
/// signal 9, but what the program has stays as it is.
pub fn full(o: &mut Line, pages: usize, k: usize, v: usize) { let at = area(pages * PAGE, false); set_all(at, pages, v); let mut p = [0isize; 16]; let mut bad = 0;
    for i in 0..k { p[i] = fork(); if p[i] == 0 { for q in 0..pages { if !is(at, q, v) { sys(94, 2, 0, 0); } set(at, q, v ^ i) } nap(0, 30_000_000); sys(94, (odd(at, pages, |_| v ^ i) > 0) as usize * 3, 0, 0); } if p[i] < 0 { bad += 100 } }
    for i in 0..k { let (_, s) = wait(p[i], 0); if s != 0 && s != 9 { bad += 1 } } let kept = odd(at, pages, |_| v); set_all(at, pages, !v);
    o.s(b"full ").d(bad).s(b" kept ").d(kept as isize).s(b" ").d(odd(at, pages, |_| !v) as isize).s(b" ").d(small(sum(at + PAGE, PAGE))).end(); give_back(at, pages * PAGE); }
