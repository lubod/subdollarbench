
// ---- signals (ticket 23) ----
const RESTART: usize = 0x1000_0000; const NODEFER: usize = 0x4000_0000; const RESETHAND: usize = 0x8000_0000; const EVERY: usize = usize::MAX;
type Handler = extern "C" fn(usize, *const i32, *mut usize);
fn bit(s: usize) -> usize { 1 << (s - 1) }
/// `rt_sigaction`: the handler's address (0: what happens by default, 1: nothing). The
/// mask stands there twice: Linux takes the third number, the emulator the fourth.
fn act(sig: usize, handler: usize, flags: usize, mask: usize) -> isize { let a = black_box([handler, flags, mask, mask]); sys6(134, [sig, a.as_ptr() as usize, 0, 8, 0, 0]) }
fn on(sig: usize, h: Handler, flags: usize, mask: usize) { must(b"rt_sigaction", act(sig, h as usize, flags, mask)); }
/// `rt_sigprocmask`: 0 block, 1 unblock, 2 set; what was blocked before.
fn blocks(how: usize, set: usize) -> usize { let s = black_box([set]); let mut old = [0usize]; must(b"rt_sigprocmask", sys6(135, [how, s.as_ptr() as usize, old.as_mut_ptr() as usize, 8, 0, 0])); black_box(old)[0] }
fn waiting() -> usize { let mut s = [0usize]; must(b"rt_sigpending", sys(136, s.as_mut_ptr() as usize, 8, 0)); black_box(s)[0] }
/// `rt_sigsuspend`: sleep with this mask until a handler has run.
fn suspend(set: usize) -> isize { let s = black_box([set]); sys(133, s.as_ptr() as usize, 8, 0) }
fn me() -> usize { sys(172, 0, 0, 0) as usize }
fn send(to: usize, sig: usize) -> isize { sys(129, to, sig, 0) }
fn raise(sig: usize) -> isize { send(me(), sig) }

static mut SEEN: [usize; 64] = [0; 64]; static SEEN_N: AtomicUsize = AtomicUsize::new(0);
fn note(v: usize) { let n = SEEN_N.fetch_add(1, SeqCst); if n < 64 { unsafe { addr_of_mut!(SEEN[n]).write_volatile(v) } } }
fn seen(o: &mut Line) { let n = SEEN_N.swap(0, SeqCst); for i in 0..n.min(24) { o.s(b" ").d(unsafe { addr_of_mut!(SEEN[i]).read_volatile() } as isize); } if n == 0 { o.s(b" none"); } }
/// Says which signal, and 1000 more if what it was given does not fit.
extern "C" fn notes(sig: usize, info: *const i32, uc: *mut usize) { let fits = unsafe { info.read_volatile() == sig as i32 && info.add(2).read_volatile() == 0 && info.add(4).read_volatile() > 0 } && !uc.is_null() && uc as usize % 16 == 0; note(if fits { sig } else { sig + 1000 }) }
extern "C" fn counts(_: usize, _: *const i32, _: *mut usize) { UP.fetch_add(1, SeqCst); }

/// Signals to itself: the handler has run when `kill` comes back.
pub fn taps(o: &mut Line, sigs: &[usize], v: usize) { o.s(b"taps"); for &s in sigs { on(s, notes, if v % 2 == 0 { 4 } else { RESTART }, 0); let h = grind(300, v ^ s); let r = raise(s); if r != 0 || h != grind(300, v ^ s) { o.s(b" bad"); } seen(o); act(s, 0, 0, 0); } o.end(); }

/// Blocked signals wait, each one once, and come lowest number first.
pub fn masks(o: &mut Line, sigs: &[usize], v: usize) { let mut set = 0; for &s in sigs { on(s, notes, 0, EVERY); set |= bit(s); } let old = blocks(0, set);
    for i in 0..sigs.len() * 2 { raise(sigs[(i * 3 + v) % sigs.len()]); raise(sigs[i % sigs.len()]); } let w = waiting(); o.s(b"masks ").d(old as isize).s(b" waiting ").d(w as isize); seen(o); o.s(b" then");
    if v % 2 == 0 { blocks(1, set); } else { blocks(2, 0); } seen(o); o.s(b" left ").d(waiting() as isize).s(b" ").d(blocks(0, bit(9) | bit(19)) as isize).s(b" ").d(blocks(2, 0) as isize);
    // One that waits already when the program goes to sleep for it.
    let s = sigs[v % sigs.len()]; blocks(0, bit(s)); raise(s); o.s(b" sleep ").d(suspend(EVERY ^ bit(s))); seen(o); o.s(b" ").d((blocks(2, 0) == bit(s)) as isize).end(); for &s in sigs { act(s, 0, 0, 0); } }

extern "C" fn nested(sig: usize, _: *const i32, _: *mut usize) { let d = UP.fetch_add(1, SeqCst) as usize + 1; note(d * 10); if d < 4 { raise(sig); } note(d * 10 + 1); }
/// A handler that gets its own signal: after it, or with NODEFER at once; and one that
/// is there for one time only.
pub fn nests(o: &mut Line, sig: usize) { o.s(b"nests"); for f in [0, NODEFER] { UP.store(0, SeqCst); on(sig, nested, f, 0); raise(sig); seen(o); o.s(b" |"); }
    let p = fork(); if p == 0 { on(sig, notes, RESETHAND, 0); raise(sig); if SEEN_N.load(SeqCst) != 1 { sys(94, 9, 0, 0); } raise(sig); sys(94, 8, 0, 0); } act(sig, 0, 0, 0); let (_, s) = wait(p, 0); o.s(b" "); ended(o, s); o.end(); }

/// A signal comes while the program waits: `kind` 0 a sleep, 1 `wait4`, 2 `read` from a pipe,
/// 3 `futex`, 4 `futex` with a time, 5 `rt_sigsuspend`. With `again` (1-3) the call goes on after
/// the handler, and ends when what it waits for is there.
pub fn cuts(o: &mut Line, kind: usize, again: bool, sig: usize, v: usize) { let b = board(); let mut f = [0u32; 2]; sys(59, f.as_mut_ptr() as usize, 0, 0); let f = black_box(f); UP.store(0, SeqCst); let to = me();
    let gone = again && kind >= 1 && kind <= 3; on(sig, counts, if again { RESTART } else { 0 }, 0); if kind == 5 { blocks(0, bit(sig)); }
    let p = fork(); if p == 0 { act(sig, 1, 0, 0); if gone { for _ in 0..4 { nap(0, 4_000_000); send(to, sig); } nap(0, 4_000_000); if kind == 2 { sys(64, f[1] as usize, b"x".as_ptr() as usize, 1); } if kind == 3 { b[1].store(1, SeqCst); wake(&b[1], 1, 0); } }
        else { while b[0].load(SeqCst) == 0 { nap(0, 4_000_000); send(to, sig); } } sys(94, 3 + (v & 63), 0, 0); }
    let mut c = [0u8; 8]; let mut st = [0i32; 2]; let t = [9usize, 0]; let r = match kind { 0 => nap(9, 0), 1 => sys6(260, [p as usize, st.as_mut_ptr() as usize, 0, 0, 0, 0]), 2 => sys(63, f[0] as usize, c.as_mut_ptr() as usize, 8), 3 => sleep_on(&b[1], 0, 0), 4 => futex(&b[1] as *const _ as usize, 0, 0, t.as_ptr() as usize), _ => suspend(0) };
    b[0].store(1, SeqCst); o.s(b"cuts "); if r == p { o.s(b"child"); } else { o.d(r); } let s = if kind == 1 && gone { black_box(st)[0] as usize } else { loop { let (w, s) = wait(p, 0); if w == p { break s } } };
    o.s(b" "); ended(o, s); o.s(if UP.load(SeqCst) > 0 { b" handled" } else { b" unheard" }).end(); act(sig, 1, 0, 0); if kind == 5 { blocks(2, 0); } act(sig, 0, 0, 0); for x in f { sys(57, x as usize, 0, 0); } give_back(b as *const _ as usize, PAGE); }

static mut FENCE: [usize; 3] = [0; 3];
extern "C" fn opens(_: usize, info: *const i32, _: *mut usize) { unsafe { let a = (info as *const usize).add(2).read_volatile(); let [at, len, was] = FENCE; if a < at || a >= at + len { sys(94, 90, 0, 0); } FENCE[2] = was * 31 + (a - at); UP.fetch_add(1, SeqCst); sys(226, a & !(PAGE - 1), PAGE, 3); } }
/// Every page is forbidden until somebody touches it: the handler learns where, and allows it.
pub fn fences(o: &mut Line, pages: usize, v: usize) { let at = area(pages * PAGE, false); set_all(at, pages, v); UP.store(0, SeqCst); unsafe { FENCE = [at, pages * PAGE, 7] } on(11, opens, 0, 0); sys(226, at, pages * PAGE, v & 1);
    for p in 0..pages { let q = (p * 7 + v) % pages; if pages % 7 != 0 { set(at, q, !v) } else { set(at, p, !v) } } let bad = odd(at, pages, |_| !v); act(11, 0, 0, 0); o.s(b"fences ").d(UP.load(SeqCst) as isize).s(b" odd ").d(bad as isize).s(b" ").d(small(unsafe { black_box(FENCE)[2] })).end(); give_back(at, pages * PAGE); }

// wrongs(kind, a, b): an instruction that Linux ends the program for; what a1 holds then.
global_asm!(".option push", ".option norvc", ".globl wrong_here", "wrong_here: mv a3, a0", "mv a0, a1", "mv a1, a2", "beqz a3, 1f", ".4byte 0x00100073", "j 2f", "1: .4byte 0xc0001073", "2: add a0, a0, a1", "ret", ".option pop");
extern "C" { fn wrong_here(kind: usize, a: usize, b: usize) -> usize; }
/// The frame: 128 bytes about the signal, then 176 to the registers: pc, x1, x2 ...
extern "C" fn repairs(sig: usize, _: *const i32, uc: *mut usize) { unsafe { let r = uc.add(22); note(sig); r.write_volatile(r.read_volatile() + 4); let a1 = r.add(11); a1.write_volatile(a1.read_volatile().wrapping_mul(3) ^ sig); } }
/// The handler steps over a wrong instruction and changes a register of the program.
pub fn repaired(o: &mut Line, v: usize) { on(4, repairs, 0, 0); on(5, repairs, 0, 0); let (x, y) = (v & 0xffff, v >> 20 & 0xffff); o.s(b"repaired"); for k in [v & 1, !v & 1] { let r = unsafe { wrong_here(k, x, y) }; seen(o); o.s(b" ").d(r as isize).s(if r == x + (y * 3 ^ (4 + k)) { b" right" } else { b" wrong" }); } o.end(); act(4, 0, 0, 0); act(5, 0, 0, 0); }

fn every(first: usize, then: usize) -> isize { let t = black_box([then / 1000, then % 1000 * 1000, first / 1000, first % 1000 * 1000]); sys(103, 0, t.as_ptr() as usize, 0) }
/// A clock rings while the program computes, with a value in every register.
pub fn rings(o: &mut Line, ms: usize, n: usize, v: usize) { let calm = kept(v as u64, 200_000); UP.store(0, SeqCst); on(14, counts, RESTART, 0); let r = every(ms, ms); let (mut h, mut bad) = (v, 0);
    while (UP.load(SeqCst) as usize) < n { if kept(v as u64, 200_000) != calm { bad += 1 } h = grind(5_000, h); if h == 0 { break } } every(0, 0); let mut g = v; let _ = h; for _ in 0..3 { g = grind(9_000, g) }
    let was = UP.load(SeqCst); nap(0, (ms * 2_500_000) as isize); let quiet = UP.load(SeqCst) == was; UP.store(0, SeqCst); every(ms, 0); while UP.load(SeqCst) == 0 { nap(3, 0); } let k = nap(0, (ms * 2_500_000) as isize);
    o.s(b"rings ").d(r).s(b" bad ").d(bad).s(b" ").d(small(g)).s(if quiet { b" quiet" } else { b" noisy" }).s(b" once ").d(UP.load(SeqCst) as isize).s(b" ").d(k).end(); act(14, 0, 0, 0); }

/// Two programs wake each other with signals, and none is lost.
pub fn rally(o: &mut Line, rounds: usize, v: usize) { let b = board(); UP.store(0, SeqCst); let old = blocks(0, bit(10) | bit(12)); on(10, counts, 0, 0); on(12, counts, 0, 0); let parent = me(); let p = fork(); let (to, sig, wait_for) = if p == 0 { (parent, 10, 12) } else { (p as usize, 12, 10) };
    let mut bad = 0; if p == 0 { while UP.load(SeqCst) < 1 { if suspend(EVERY ^ bit(wait_for)) != -4 { bad += 1 } } }
    for r in 0..rounds { b[1].store(b[1].load(SeqCst).wrapping_mul(31) ^ (v ^ r) as u32 ^ (p == 0) as u32, SeqCst); send(to, sig); let want = r as u32 + 1 + (p == 0) as u32; if p == 0 && r + 1 == rounds { break } while UP.load(SeqCst) < want { if suspend(EVERY ^ bit(wait_for)) != -4 { bad += 1 } } if blocks(0, 0) & (bit(10) | bit(12)) != bit(10) | bit(12) { bad += 100 } }
    if p == 0 { sys(94, bad, 0, 0); } let (_, s) = wait(p, 0); act(10, 0, 0, 0); act(12, 0, 0, 0); blocks(2, old); o.s(b"rally ").d(b[1].load(SeqCst) as isize).s(b" bad ").d(bad as isize).s(b" "); ended(o, s); o.end(); give_back(b as *const _ as usize, PAGE); }

static GONE: AtomicU32 = AtomicU32::new(0);
extern "C" fn reaps(sig: usize, _: *const i32, _: *mut usize) { if sig != 17 { sys(94, 91, 0, 0); } loop { let (p, s) = wait(-1, 1); if p <= 0 { break } GONE.fetch_add((s >> 8) as u32, SeqCst); UP.fetch_add(1, SeqCst); } }
/// The end of a child is a signal; one can stand for several.
pub fn kids(o: &mut Line, naps: &[usize], v: usize) { UP.store(0, SeqCst); GONE.store(0, SeqCst); let old = blocks(0, bit(17)); on(17, reaps, 0, 0); for (i, n) in naps.iter().enumerate() { if fork() == 0 { nap(0, (n * 1_000_000) as isize); sys(94, (v ^ i) & 31, 0, 0); } }
    while (UP.load(SeqCst) as usize) < naps.len() { suspend(EVERY ^ bit(17)); } blocks(2, old); act(17, 0, 0, 0); o.s(b"kids ").d(UP.load(SeqCst) as isize).s(b" ").d(GONE.load(SeqCst) as isize).s(b" ").d(wait(-1, 1).0).end(); }

/// A pipe that nobody reads: ignored, handled, and by default.
pub fn cracks(o: &mut Line, v: usize) { let mut f = [0u32; 2]; sys(59, f.as_mut_ptr() as usize, 0, 0); let f = black_box(f); sys(57, f[0] as usize, 0, 0); let put = || sys(64, f[1] as usize, b"abcdefgh".as_ptr() as usize, 1 + (v & 7)); act(13, 1, 0, 0); o.s(b"cracks ").d(put()); seen(o);
    on(13, notes_pipe, 0, 0); o.s(b" ").d(put()); seen(o); act(13, 0, 0, 0); let p = fork(); if p == 0 { put(); sys(94, 7, 0, 0); } let (_, s) = wait(p, 0); o.s(b" "); ended(o, s); sys(57, f[1] as usize, 0, 0); o.end(); }
extern "C" fn notes_pipe(sig: usize, _: *const i32, _: *mut usize) { note(sig) }

/// A child has its parent's handlers and mask, but not the signals that wait.
pub fn heirs(o: &mut Line, v: usize) { on(10, notes, 0, 0); on(12, notes, 0, 0); let old = blocks(0, bit(12) | bit(15)); raise(12); let p = fork();
    if p == 0 { let mut r = 0; if waiting() != 0 { r |= 1 } if blocks(0, 0) & !old != bit(12) | bit(15) { r |= 2 } raise(10); if SEEN_N.load(SeqCst) != 1 { r |= 4 } raise(12); if waiting() != bit(12) || SEEN_N.load(SeqCst) != 1 { r |= 8 } blocks(1, bit(12)); if SEEN_N.load(SeqCst) != 2 { r |= 16 } if v % 2 == 0 { blocks(2, 0); raise(15); } sys(94, r, 0, 0); }
    let (_, s) = wait(p, 0); o.s(b"heirs "); ended(o, s); o.s(b" waiting ").d((waiting() == bit(12)) as isize); blocks(2, old); seen(o); act(10, 0, 0, 0); act(12, 0, 0, 0); o.end(); }

/// What signals do by themselves: most end the program that sleeps, some do nothing.
pub fn plain(o: &mut Line, sigs: &[usize]) { let b = board(); o.s(b"plain"); for &s in sigs { b[0].store(0, SeqCst); let calm = matches!(s, 17 | 18 | 23 | 28); let p = fork(); if p == 0 { b[0].store(1, SeqCst); if calm { let r = nap(0, 20_000_000); sys(94, 5 + (r != 0) as usize, 0, 0); } loop { nap(9, 0); } }
    until_is(&b[0], 1); nap(0, 2_000_000); send(p as usize, s); if calm { send(p as usize, s); } let (_, e) = wait(p, 0); o.s(b" ").d(s as isize).s(b": "); ended(o, e); } o.end(); give_back(b as *const _ as usize, PAGE); }

/// Wrong calls, and what the calls say about before.
pub fn oddities(o: &mut Line) { let a = black_box([notes as usize, 0, 0, 0]); let at = a.as_ptr() as usize; let mut old = [5usize; 4]; let was = old.as_mut_ptr() as usize; on(10, notes, RESTART, bit(3));
    o.s(b"oddities ").d(sys6(134, [9, at, 0, 8, 0, 0])).s(b" ").d(sys6(134, [0, at, 0, 8, 0, 0])).s(b" ").d(sys6(134, [65, at, 0, 8, 0, 0])).s(b" ").d(sys6(134, [10, 4096, 0, 8, 0, 0])).s(b" ").d(sys6(135, [7, at, 0, 8, 0, 0])).s(b" ").d(sys6(135, [0, 4096, 0, 8, 0, 0])).s(b" ").d(raise(65)).s(b" ").d(raise(0)).s(b" ").d(send(7_999_999, 10));
    let r = sys6(134, [10, 0, was, 8, 0, 0]); let old = black_box(old); o.s(b" ").d(r).s(if old[0] == notes as usize && old[1] == RESTART && old[2] == bit(3) { b" same" } else { b" other" }); act(10, 0, 0, 0); let mut old = [5usize; 4]; sys6(134, [10, 0, old.as_mut_ptr() as usize, 8, 0, 0]); o.s(b" ").d(black_box(old)[0] as isize).end(); }

extern "C" fn stumbles(_: usize, _: *const i32, _: *mut usize) { if UP.fetch_add(1, SeqCst) > 3 { sys(94, 92, 0, 0); } unsafe { (64 as *mut u8).write_volatile(1) } sys(94, 93, 0, 0); }
/// A wrong access that no handler may take: in the handler itself, blocked, ignored, or
/// because the stack is full.
pub fn stuck(o: &mut Line, kind: usize) { let p = fork(); if p == 0 { UP.store(0, SeqCst); match kind { 0 => { on(11, stumbles, 0, 0); } 1 => { on(11, counts, 0, 0); blocks(0, bit(11)); } 2 => { act(11, 1, 0, 0); } _ => { on(11, counts, 0, 0); deep(1, 3); sys(94, 94, 0, 0); } }
        unsafe { (64 as *mut u8).write_volatile(1) } sys(94, 95, 0, 0); } let (_, s) = wait(p, 0); o.s(b"stuck "); ended(o, s); o.end(); }
