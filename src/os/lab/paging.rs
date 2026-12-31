
// ---- more memory than the machine has (ticket 24) ----
/// Numbers in every word of page `p` that nothing makes smaller.
fn pour(at: usize, p: usize, v: usize) { let q = (at + p * PAGE) as *mut usize; let mut x = stamp(p, v) | 1; for i in 0..PAGE / 8 { x = x.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f); unsafe { q.add(i).write_volatile(x ^ x >> 29) } } }
fn holds(at: usize, p: usize, v: usize) -> bool { let q = (at + p * PAGE) as *const usize; let mut x = stamp(p, v) | 1; let mut same = true; for i in 0..PAGE / 8 { x = x.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f); same &= unsafe { q.add(i).read_volatile() } == x ^ x >> 29 } same }
/// A number for step `i`, below `n`.
fn some(i: usize, v: usize, n: usize) -> usize { (stamp(i + 1, v).rotate_left(23) ^ v >> 7) % n }
const LEAVES: usize = 24_000; const CLOSED: usize = 300;
/// How often each page was written.
static mut TIMES: [u8; LEAVES] = [0; LEAVES];
fn times(p: usize) -> usize { unsafe { addr_of_mut!(TIMES[p]).read_volatile() as usize } }
fn again(at: usize, p: usize, v: usize) { let t = times(p) + 1; pour(at, p, v ^ t); unsafe { addr_of_mut!(TIMES[p]).write_volatile(t as u8) } }

/// How many of `n` pages, chosen here and there, are not what they should be. All of them
/// one after the other would take a disk too long.
fn lost(at: usize, pages: usize, n: usize, pick: usize, of: impl Fn(usize) -> usize) -> usize { (0..n).filter(|&i| { let p = some(i, pick, pages); !holds(at, p, of(p)) }).count() }

/// Writes all, then changes and reads pages here and there, and at the end looks at some.
/// It gives nothing back: the next program needs the room. With many `looks` more pages
/// come back than the disk has free places: one that is in memory again must not keep its own.
pub fn brim(o: &mut Line, pages: usize, steps: usize, looks: usize, v: usize) { let at = area(pages * PAGE, false); unsafe { TIMES = [0; LEAVES] } for p in 0..pages { pour(at, p, v) } let mut bad = 0;
    for i in 0..steps { let p = some(i, v, pages); if !holds(at, p, v ^ times(p)) { bad += 1 } if i % 3 > 0 { again(at, p, v) } } o.s(b"brim ").d(bad); let more = lost(at, pages, looks, !v, |p| v ^ times(p)); let q = v % pages; o.s(b" then ").d(more as isize).s(b" ").d(small(sum(at + q * PAGE, PAGE))).end(); }

/// `k` children have copies, each writes to all of its own but every seventh page; `times`
/// over, so that in all more goes to the disk than it has room for.
pub fn litter(o: &mut Line, pages: usize, k: usize, times: usize, v: usize) { let at = area(pages * PAGE, false); for p in 0..pages { pour(at, p, v) } let b = board(); let mut kids = [0isize; 8]; o.s(b"litter");
    for t in 0..times { b[0].store(0, SeqCst); for i in 1..=k { kids[i] = fork(); if kids[i] == 0 { let v2 = v ^ i << 40 ^ t << 50; let of = |p: usize| if p % 7 == i { v } else { v2 }; for p in 0..pages { if p % 7 != i { pour(at, p, v2) } } b[0].fetch_add(1, SeqCst); until_is(&b[0], k as u32); let bad = lost(at, pages, pages / 6, v2, of); sys(94, bad.min(255), 0, 0); } }
        for i in 1..=k { let (_, s) = wait(kids[i], 0); o.s(b" "); ended(o, s); } }
    let bad = lost(at, pages, pages / 6, !v, |_| v); o.s(b" kept ").d(bad as isize).s(b" ").d(small(sum(at + v % pages * PAGE, PAGE))).end(); give_back(at, pages * PAGE); give_back(b as *const _ as usize, PAGE); }

/// Beside an area that is in use all the time, a small and a large one are filled and given
/// back over and over, with `madvise` and with `munmap`: more in all than the disk has.
pub fn laundry(o: &mut Line, base: usize, pages: usize, rounds: usize, v: usize) { let at = area(base * PAGE, false); for p in 0..base { pour(at, p, v) } let (mut bad, mut r, mut left) = (0, 0, 0); let kept = area(base * PAGE, false);
    for t in 0..rounds { for p in 0..base { pour(kept, p, v ^ t << 40) } let q = area(pages * PAGE, false); for p in 0..pages { pour(q, p, !v ^ t) }
        bad += lost(q, pages, 100, v ^ t, |_| !v ^ t) + lost(kept, base, 100, v ^ t, |_| v ^ t << 40) + lost(at, base, base, v ^ t, |_| v); r += give_back(q, pages * PAGE) + sys(233, kept, base * PAGE, 4); left += (0..base).step_by(3).filter(|&p| dirty(kept + p * PAGE, PAGE) > 0).count(); }
    o.s(b"laundry ").d(r).s(b" bad ").d(bad as isize).s(b" left ").d(left as isize).end(); give_back(at, base * PAGE); give_back(kept, base * PAGE); }

/// Calls that point into pages which may be on the disk; rights that change there; a part
/// that is given back; and a copy of it all.
pub fn errands(o: &mut Line, pages: usize, n: usize, v: usize) { let shut = area(CLOSED * PAGE, false); for p in 0..CLOSED { pour(shut, p, !v); sys(226, shut + p * PAGE, PAGE, p % 2); } let at = area(pages * PAGE, false); unsafe { TIMES = [0; LEAVES] } for p in 0..pages { pour(at, p, v) } let mut f = [0u32; 2]; sys(59, f.as_mut_ptr() as usize, 0, 0); let f = black_box(f); let mut bad = 0; let half = pages / 2;
    // The lower half is read by calls, the upper half written by them.
    for i in 0..n { let p = some(i, v, half - 1); let q = half + some(i, v ^ 5, half - 1); let x = PAGE - 100 - v % 300; let (from, to) = (at + p * PAGE + x, at + q * PAGE + x); let len = 500;
        if sys(64, f[1] as usize, from, len) != len as isize || sys(63, f[0] as usize, to, len) != len as isize { bad += 1 } for j in 0..len { if unsafe { ((from + j) as *const u8).read_volatile() != ((to + j) as *const u8).read_volatile() } { bad += 1; break } } pour(at, q, v); pour(at, q + 1, v);
        let q = half + some(i, v ^ 9, half); let w = (at + q * PAGE + 8 * (i % 512)) as *mut usize; match i % 3 { 0 => { if sys(113, 1, at + q * PAGE + 8 * (i % 511), 0) != 0 { bad += 1 } } 1 => { let p = fork(); if p == 0 { sys(94, 21, 0, 0); } if sys6(260, [p as usize, w as usize, 0, 0, 0, 0]) != p || unsafe { w.read_volatile() } as u32 != 21 << 8 { bad += 1 } } _ => { let r = sys6(135, [0, 0, w as usize, 8, 0, 0]); if r != 0 || unsafe { w.read_volatile() } != 0 { bad += 1 } } } pour(at, q, v); }
    o.s(b"errands ").d(bad); let mut wrong = 0usize;
    for i in 0..n { let p = some(i, v ^ 77, pages); let a = at + p * PAGE; sys(226, a, PAGE, i % 2); if i % 3 == 0 { let c = fork(); if c == 0 { if i % 2 == 0 { black_box(unsafe { (a as *const u8).read_volatile() }); } else { unsafe { (a as *mut u8).write_volatile(1) } } sys(94, 1, 0, 0); } if wait(c, 0).1 != 11 { wrong += 1 } } if i % 2 == 1 && !holds(at, p, v) { wrong += 1 } sys(226, a, PAGE, 3); if !holds(at, p, v) { wrong += 1 } }
    // Pages that were closed, or read-only, all the time.
    for i in 0..8 { let p = some(i, v, CLOSED / 2) * 2 + i % 2; let c = fork(); if c == 0 { if i % 2 == 0 { black_box(unsafe { ((shut + p * PAGE) as *const u8).read_volatile() }); } else { unsafe { ((shut + p * PAGE) as *mut u8).write_volatile(1) } } sys(94, 1, 0, 0); } if wait(c, 0).1 != 11 { wrong += 1 } }
    sys(226, shut, CLOSED * PAGE, 3); wrong += (0..CLOSED).filter(|&p| !holds(shut, p, !v)).count(); give_back(shut, CLOSED * PAGE); o.s(b" rights ").d(wrong as isize); let c = fork(); if c == 0 { let bad = lost(at, pages, pages / 9, v ^ 3, |_| v); sys(94, bad.min(255), 0, 0); } for p in (0..pages).step_by(3) { give_back(at + p * PAGE, PAGE); } let left = (0..pages / 9).filter(|&i| { let p = some(i, !v, pages / 3) * 3 + 1 + i % 2; p < pages && !holds(at, p, v) }).count();
    let (_, s) = wait(c, 0); o.s(b" copy "); ended(o, s); let c = fork(); if c == 0 { black_box(unsafe { ((at + pages / 3 * 3 * PAGE) as *const u8).read_volatile() }); if pages % 3 == 0 { unsafe { (at as *mut u8).write_volatile(1) } } sys(94, 2, 0, 0); } let (_, s) = wait(c, 0); o.s(b" left ").d(left as isize).s(b" "); ended(o, s); o.end(); for x in f { sys(57, x as usize, 0, 0); } give_back(at, pages * PAGE); }

/// A child wants more than the machine and its disk have, at the end in small steps. It may be
/// ended for that; what the program has stays, wherever it is, and it looks at it all the while.
pub fn flood(o: &mut Line, pages: usize, more: usize, v: usize) { let at = area(pages * PAGE, false); for p in 0..pages { pour(at, p, v) }
    let c = fork(); if c == 0 { let a = area(more * PAGE, false); for p in 0..more { pour(a, p, v); if p > more / 2 && p % 16 == 0 { nap(0, 500_000); } } sys(94, 0, 0, 0); } let mut torn = 0; let mut i = 0; let s = loop { let (r, s) = wait(c, 1); if r != 0 { break s } for _ in 0..16 { i += 1; if !holds(at, some(i, v, pages), v) { torn += 1 } } }; o.s(if s == 0 || s == 9 { b"flood over" } else { b"flood wrong" });
    let bad = torn + (0..pages).filter(|&p| !holds(at, p, v)).count(); for p in 0..pages { pour(at, p, !v) } let more = (0..pages).filter(|&p| !holds(at, p, !v)).count(); o.s(b" kept ").d(bad as isize).s(b" ").d(more as isize).s(b" ").d(small(sum(at, PAGE))).end(); give_back(at, pages * PAGE); }
