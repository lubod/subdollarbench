//! The programs that talk to each other, compiled twice: for the kernel and,
//! with `cfg(twin)`, for Linux.
#![no_std]
#![allow(unused, static_mut_refs)]
use core::arch::asm;
use core::hint::black_box;
use core::ptr::addr_of_mut;
use lab::*;
extern "Rust" {
    /// What a server does with a request; every test program brings its own.
    #[link_name = "serve"]
    fn own_serve(st: &mut [usize; 8], b: &mut [u8], n: usize) -> usize;
}
fn serve(st: &mut [usize; 8], b: &mut [u8], n: usize) -> usize { unsafe { own_serve(st, b, n) } }

// ---- messages. With `cfg(twin)`, for Linux, a request calls the server's code
// directly; without it, for the kernel, it is a message to another program. ----
static mut BOX: [u8; 16384] = [0; 16384];
fn place(at: usize) -> usize { black_box(addr_of_mut!(BOX) as usize + at) }
fn bytes(at: usize, n: usize) -> &'static mut [u8] { unsafe { core::slice::from_raw_parts_mut(place(at) as *mut u8, n) } }
fn send(to: isize, a: usize, n: usize) -> isize { sys6(500, [to as usize, a, n, 0, 0, 0]) }
fn receive(from: isize, a: usize, n: usize, who: &mut isize) -> isize { let mut w = [0isize; 2]; let r = sys6(501, [from as usize, a, n, w.as_mut_ptr() as usize, 0, 0]); *who = black_box(w)[0]; r }
fn call(to: isize, a: usize, n: usize, b: usize, m: usize) -> isize { sys6(502, [to as usize, a, n, b, m, 0]) }
/// Message `i` of a row: 1 to 4096 bytes; the first says who asks.
fn letter(x: usize, i: usize, v: usize) -> usize {
    let n = 1 + (v.wrapping_mul(i * 2 + 3) >> 7) % 4096;
    fill(place(x), n, v.wrapping_add(i * 2) | 1); bytes(x, 1)[0] = (i & 7) as u8; n
}
fn small(a: usize, n: isize) -> isize { (sum(a, n.clamp(0, 4096) as usize) % 100_000) as isize }
fn tell(o: &mut Line, i: usize, n: isize) { o.s(b" ").d(i as isize).s(b":").d(n).s(b":").d(small(place(8192), n)); }
const SOUND: usize = 9;
/// How a program ends that fails: by itself, or by a wrong access.
fn fail(how: usize) -> ! {
    match how { 0 => { sys(93, 3, 0, 0); } 1 => unsafe { (black_box(8) as *mut u8).write_volatile(1) }, 2 => unsafe { asm!("unimp") }, _ => unsafe { asm!("ebreak") } }
    loop {}
}
#[cfg(twin)]
fn failed(o: &mut Line, how: usize) { ended(o, [3 << 8, 11, 4, 5][how & 3]); }

/// A server answers until an empty message comes. One that is to fail (`how` is
/// not SOUND) does so when a message begins with 0xEE. With
/// `next` it asks a second server before it answers.
#[cfg(not(twin))]
fn server(next: isize, how: usize) -> ! {
    let (mut st, mut served, mut who) = ([0usize; 8], 0, 0);
    loop {
        let n = receive(-1, place(5000), 4096, &mut who);
        if n <= 0 { sys(93, if n == 0 { served & 255 } else { 98 }, 0, 0); }
        if how != SOUND && bytes(5000, 1)[0] == 0xEE { fail(how) }
        let mut m = serve(&mut st, bytes(5000, 4096), n as usize) as isize;
        if next > 0 { m = call(next, place(5000), m as usize, place(5000), 4096); }
        send(who, place(5000), m as usize); served += 1;
    }
}
#[cfg(not(twin))]
fn open(chain: bool, how: usize) -> [isize; 2] {
    let mut s = [0isize; 2];
    if chain { s[1] = fork(); if s[1] == 0 { server(0, how) } }
    s[0] = fork(); if s[0] == 0 { server(s[1], how) }
    s
}
#[cfg(not(twin))]
fn ask(s: &[isize; 2], x: usize, n: usize, y: usize) -> isize { call(s[0], place(x), n, place(y), 4096) }
#[cfg(not(twin))]
fn died(o: &mut Line, s: &[isize; 2]) { let (w, e) = wait(s[0], 0); if w != s[0] { o.s(b"wrong "); } ended(o, e); }
#[cfg(not(twin))]
fn close(o: &mut Line, s: &[isize; 2]) { for p in s { if *p != 0 { let r = send(*p, place(0), 0); let (w, e) = wait(*p, 0); o.s(if r == 0 && w == *p { b" " } else { b" wrong " }); ended(o, e); } } }

#[cfg(twin)]
static mut TWIN: ([[usize; 8]; 2], [usize; 2], usize) = ([[0; 8]; 2], [0; 2], 0);
#[cfg(twin)]
fn open(chain: bool, how: usize) -> [isize; 2] { unsafe { TWIN = ([[0; 8]; 2], [0; 2], how) } [1, chain as isize] }
#[cfg(twin)]
fn ask(s: &[isize; 2], x: usize, n: usize, y: usize) -> isize { unsafe {
    let t = &mut *addr_of_mut!(TWIN); if bytes(x, 1)[0] == 0xEE { return -3 }
    bytes(y, n).copy_from_slice(bytes(x, n)); let mut m = serve(&mut t.0[0], bytes(y, 4096), n); t.1[0] += 1;
    if s[1] != 0 { m = serve(&mut t.0[1], bytes(y, 4096), m); t.1[1] += 1 } m as isize } }
#[cfg(twin)]
fn died(o: &mut Line, _: &[isize; 2]) { failed(o, unsafe { TWIN.2 }) }
#[cfg(twin)]
fn close(o: &mut Line, s: &[isize; 2]) { for i in 0..2 { if s[i] != 0 { o.s(b" "); ended(o, unsafe { TWIN.1[i] } << 8 & 0xff00); } } }

fn one(s: &[isize; 2], i: usize, v: usize, x: usize, y: usize) -> usize {
    let n = letter(x, i, v); let r = ask(s, x, n, y);
    r as usize ^ sum(place(x), n) ^ if r > 0 { sum(place(y), r.min(4096) as usize).rotate_left(9) } else { 0 }
}
/// One program asks; the server may ask a second one.
pub fn requests(o: &mut Line, chain: bool, count: usize, v: usize, x: usize, y: usize) {
    let s = open(chain, SOUND); let mut h = 0usize;
    for i in 0..count { h = h.wrapping_mul(31) ^ one(&s, i, v, x, y); }
    o.s(b"requests ").d(h as isize); close(o, &s); o.end();
}
/// Client `i` always asks as the same one; the server keeps a state for each.
fn client(s: &[isize; 2], i: usize, m: usize, v: usize) -> usize {
    let mut h = 0usize; for j in 0..m { h = h.wrapping_mul(31) ^ one(s, i, v ^ j << 9, 100, 8200); } h & 255
}
pub fn clients(o: &mut Line, k: usize, m: usize, v: usize) {
    let s = open(false, SOUND); o.s(b"clients");
    #[cfg(not(twin))]
    { let mut p = [0isize; 8]; for i in 0..k { p[i] = fork(); if p[i] == 0 { sys(93, client(&s, i, m, v), 0, 0); } }
      for i in 0..k { let (w, e) = wait(p[i], 0); o.s(if w == p[i] { b" " } else { b" wrong " }); ended(o, e); } }
    #[cfg(twin)]
    for i in 0..k { o.s(b" "); ended(o, client(&s, i, m, v) << 8); }
    o.s(b","); close(o, &s); o.end();
}
/// Each child sends one message after its sleep; the parent takes them late: in
/// the order in which they began to wait, or by the names in `order`.
pub fn queue(o: &mut Line, naps: &[usize], late: usize, order: &[usize], v: usize) {
    let k = naps.len(); o.s(b"queue");
    #[cfg(not(twin))]
    { let mut p = [0isize; 8]; let me = sys(172, 0, 0, 0); let from = clock();
      for i in 0..k { p[i] = fork(); if p[i] == 0 { until(from, naps[i]); let n = letter(0, i, v); let r = send(me, place(0), n); fill(place(0), n, 3); sys(93, -r as usize & 255, 0, 0); } }
      until(from, late); let mut who = 0;
      for j in 0..k { let n = receive(if order.is_empty() { -1 } else { p[order[j]] }, place(8192), 4096, &mut who); tell(o, p[..k].iter().position(|q| *q == who).unwrap_or(99), n); }
      for i in 0..k { let (_, e) = wait(p[i], 0); o.s(b" "); ended(o, e); } }
    #[cfg(twin)]
    { let mut next = [0usize; 8]; for j in 0..k { next[j] = if order.is_empty() { (0..k).find(|&i| naps.iter().filter(|n| **n < naps[i]).count() == j).unwrap() } else { order[j] }; }
      for j in 0..k { let n = letter(8192, next[j], v); tell(o, next[j], n as isize); }
      for _ in 0..k { o.s(b" "); ended(o, 0); } }
    o.end();
}
/// A message longer than the buffer: the result is its length, and nothing
/// after the buffer changes.
pub fn cut(o: &mut Line, n: usize, room: usize, v: usize) {
    fill(place(8192), 4096, v ^ 0x5a5a5); let r;
    #[cfg(not(twin))]
    { let me = sys(172, 0, 0, 0); let p = fork(); if p == 0 { fill(place(3), n, v); sys(93, -send(me, place(3), n) as usize & 255, 0, 0); }
      let mut who = 0; r = receive(p, place(8192), room, &mut who); wait(p, 0); }
    #[cfg(twin)]
    { fill(place(3), n, v); let m = n.min(room); bytes(8192, m).copy_from_slice(bytes(3, m)); r = n as isize; }
    o.s(b"cut ").d(r).s(b" ").d(small(place(8192), 4096)).end();
}
/// Calls that must give an error, then a good request: none of the bad ones
/// may have reached the server.
pub fn wrongs(o: &mut Line, kinds: &[usize], v: usize) {
    let s = open(false, SOUND); o.s(b"wrong calls");
    for k in kinds {
        #[cfg(not(twin))]
        let r = { let (p, a, b, me) = (s[0], place(0), place(8192), sys(172, 0, 0, 0)); let mut who = 0; match k {
            0 => send(999_999, a, 8), 1 => call(999_999, a, 8, b, 8), 2 => receive(999_999, b, 8, &mut who),
            3 => send(me, a, 8), 4 => call(me, a, 8, b, 8), 5 => receive(me, b, 8, &mut who),
            6 => send(p, a, 4097), 7 => call(p, a, 5000, b, 8), 8 => send(p, a, 1 << 40),
            9 => send(p, 0x4000_0000, 8), 10 => call(p, 0x8020_0000, 8, b, 8), 11 => call(p, a, 8, 0x4000_0000, 8), _ => receive(-1, 8, 8, &mut who) } };
        #[cfg(twin)]
        let r = [-3, -3, -3, -35, -35, -35, -90, -90, -90, -14, -14, -14, -14][*k];
        o.s(b" ").d(r);
    }
    let h = one(&s, 1, v, 0, 8192); o.s(b", ").d((h % 100_000) as isize); close(o, &s); o.end();
}

// ---- a partner that dies ----
/// The server fails at one request; the client starts a new one and asks again.
pub fn crash(o: &mut Line, count: usize, at: usize, how: usize, v: usize) {
    let mut s = open(false, how); let mut h = 0usize; o.s(b"crash ");
    for i in 0..count {
        if i == at { letter(200, i, v); bytes(200, 1)[0] = 0xEE; let r = ask(&s, 200, 9, 8300); o.d(r).s(b" "); died(o, &s); s = open(false, how); }
        h = h.wrapping_mul(31) ^ one(&s, i, v, 200, 8300);
    }
    o.s(b" ").d(h as isize); close(o, &s); o.end();
}
/// The partner ends while this program waits for it (0 send, 1 call, 2
/// receive), before (3 send, 5 receive), or is long gone and others have come (4).
pub fn gone(o: &mut Line, kind: usize, how: usize) {
    o.s(b"gone ");
    #[cfg(not(twin))]
    { let p = fork(); if p == 0 { if kind < 3 { nap(0, 30_000_000); } fail(how) }
      if kind > 2 { nap(0, 60_000_000); }
      let mut end = (0, 0); let mut q = 0;
      if kind == 4 { end = wait(p, 0); q = fork(); if q == 0 { nap(0, 40_000_000); sys(93, 7, 0, 0); } }
      let mut who = 0; let r = match kind { 1 => call(p, place(0), 9, place(8192), 4096), 2 | 5 => receive(p, place(8192), 4096, &mut who), _ => send(p, place(0), 9) };
      if kind != 4 { end = wait(p, 0); }
      o.d(r).s(if end.0 == p { b" " } else { b" wrong " }); ended(o, end.1);
      if kind == 4 { let (w, e) = wait(q, 0); o.s(if w == q && q != p { b" " } else { b" wrong " }); ended(o, e); } }
    #[cfg(twin)]
    { o.d(-3).s(b" "); failed(o, how); if kind == 4 { o.s(b" exit 7"); } }
    o.end();
}
/// Several programs wait for one that fails: some to be heard, and with `take`
/// one that was heard and waits for its answer: the first, which calls. (One that
/// only sends is done once it was heard.)
pub fn abandoned(o: &mut Line, k: usize, take: bool, how: usize) {
    o.s(b"abandoned");
    #[cfg(not(twin))]
    { let from = clock(); let s = fork(); if s == 0 { let mut who = 0; if take { receive(-1, place(0), 4096, &mut who); } until(from, 1000); fail(how) }
      let mut p = [0isize; 8];
      for i in 0..k { p[i] = fork(); if p[i] == 0 { until(from, 600 + 200 * (i > 0) as usize); let r = if i % 2 == 0 { call(s, place(0), 9, place(8192), 4096) } else { send(s, place(0), 9) }; sys(93, -r as usize & 255, 0, 0); } }
      for i in 0..k { let (_, e) = wait(p[i], 0); o.s(b" "); ended(o, e); }
      let (_, e) = wait(s, 0); o.s(b", "); ended(o, e); }
    #[cfg(twin)]
    { for _ in 0..k { o.s(b" exit 3"); } o.s(b", "); failed(o, how); }
    o.end();
}
/// Waiting for anybody goes on when one program dies: another one may send.
pub fn later(o: &mut Line, v: usize, how: usize) {
    o.s(b"later");
    #[cfg(not(twin))]
    { let me = sys(172, 0, 0, 0); let a = fork(); if a == 0 { nap(0, 10_000_000); fail(how) }
      let b = fork(); if b == 0 { nap(0, 60_000_000); let n = letter(0, 1, v); sys(93, -send(me, place(0), n) as usize & 255, 0, 0); }
      let mut who = 0; let n = receive(-1, place(8192), 4096, &mut who); tell(o, if who == b { 1 } else { 99 }, n);
      let (_, e) = wait(a, 0); o.s(b" "); ended(o, e); let (_, e) = wait(b, 0); o.s(b" "); ended(o, e); }
    #[cfg(twin)]
    { let n = letter(8192, 1, v); tell(o, 1, n as isize); o.s(b" "); failed(o, how); o.s(b" exit 0"); }
    o.end();
}

// ---- a console program (ticket 11) ----
/// What the console program remembers. It takes `room` bytes, then no more; a
/// quiet one prints only at its end.
struct Console { st: [usize; 8], count: usize, room: usize, quiet: bool }
static mut CON: Console = Console { st: [0; 8], count: 0, room: 0, quiet: false };
/// A message as the kernel sends it: four numbers, then at most 4064 bytes.
static mut EAR: [u8; 8192] = [0; 8192];
const HEAD: usize = 32;
const PIECE: usize = 4064;
/// One message with `n` bytes of a write to `fd`: say what came, and take it.
fn heard(me: &[u8], fd: usize, n: usize) -> isize { unsafe {
    let c = &mut *addr_of_mut!(CON); let ear = &mut *addr_of_mut!(EAR); c.count += 1;
    let k = ear[HEAD] as usize & 7; serve(&mut c.st, &mut ear[HEAD..HEAD + 4096], n);
    if !c.quiet { let mut o = Line { b: [0; 256], n: 0 }; o.start(me); o.s(b"console: number ").d(fd as isize).s(b", ").d(n as isize).s(b" bytes, ").d((c.st[k] % 100_000) as isize).end(); }
    if c.room == 0 { return -28 } let t = n.min(c.room); c.room -= t; t as isize } }
fn goodbye(me: &[u8]) { unsafe { let c = &*addr_of_mut!(CON); if !c.quiet { return }
    let mut o = Line { b: [0; 256], n: 0 }; o.start(me); o.s(b"console: ").d(c.count as isize).s(b" messages"); for s in c.st { o.s(b" ").d((s % 100_000) as isize); } o.end(); } }
#[cfg(not(twin))]
fn console(me: &[u8], parent: isize, how: usize) -> ! { unsafe {
    let ear = addr_of_mut!(EAR) as usize; let mut who = 0;
    let r = [sys(503, 1, 0, 0)]; send(parent, r.as_ptr() as usize, 8);
    if how != SOUND { nap(1, 200_000_000); }
    loop {
        let n = receive(-1, black_box(ear), 4096, &mut who);
        if n <= 0 { goodbye(me); sys(93, if n == 0 { (*addr_of_mut!(CON)).count & 255 } else { 98 }, 0, 0); }
        let head = black_box(ear as *const [usize; 4]).read_volatile();
        if head[0] != 64 || n <= HEAD as isize { sys(93, 97, 0, 0); }
        if how != SOUND && EAR[HEAD] == 0xEE { fail(how) }
        let a = [heard(me, head[1], n as usize - HEAD), 0]; send(who, a.as_ptr() as usize, 16);
    } } }
/// Start a console program; its number, and what `provide` gave it.
fn begin(me: &[u8], room: usize, quiet: bool, how: usize) -> (isize, isize) {
    unsafe { *addr_of_mut!(CON) = Console { st: [0; 8], count: 0, room, quiet }; }
    #[cfg(not(twin))]
    { let parent = sys(172, 0, 0, 0); let p = fork(); if p == 0 { console(me, parent, how) }
      let mut r = [99isize]; let mut who = 0; receive(p, r.as_mut_ptr() as usize, 8, &mut who); (p, black_box(r)[0]) }
    #[cfg(twin)]
    { unsafe { TWIN.2 = how } (1, 0) }
}
#[cfg(not(twin))]
fn write(_: &[u8], fd: usize, a: usize, n: usize) -> isize { sys(64, fd, a, n) }
#[cfg(twin)]
fn write(me: &[u8], fd: usize, a: usize, n: usize) -> isize { unsafe {
    let mut done = 0; while done < n { let m = PIECE.min(n - done);
        core::ptr::copy_nonoverlapping((a + done) as *const u8, (addr_of_mut!(EAR) as *mut u8).add(HEAD), m);
        if TWIN.2 != SOUND && EAR[HEAD] == 0xEE { return -5 }
        let t = heard(me, fd, m); if t < 0 { return if done > 0 { done as isize } else { t } }
        done += t as usize; if (t as usize) < m { break } } done as isize } }
fn finish(o: &mut Line, me: &[u8], s: (isize, isize)) {
    #[cfg(not(twin))]
    { send(s.0, place(0), 0); let (w, e) = wait(s.0, 0); o.s(b", ").d(s.1).s(if w == s.0 { b" " } else { b" wrong " }); ended(o, e); }
    #[cfg(twin)]
    { goodbye(me); o.s(b", 0 "); ended(o, unsafe { (*addr_of_mut!(CON)).count } << 8 & 0xff00); }
}
/// One program writes: (number, where in the buffer, length).
pub fn writes(o: &mut Line, me: &[u8], list: &[(usize, usize, usize)], room: usize, v: usize) {
    let s = begin(me, room, false, SOUND); let mut r = [0isize; 8];
    for (i, w) in list.iter().enumerate() { fill(place(w.1), w.2, v.wrapping_add(i * 2) | 1); r[i] = write(me, w.0, place(w.1), w.2); }
    o.s(b"writes"); for x in &r[..list.len()] { o.s(b" ").d(*x); } finish(o, me, s); o.end();
}
fn writer(me: &[u8], i: usize, each: usize, v: usize) -> usize {
    let mut bad = 0;
    for j in 0..each { let x = v.wrapping_mul(i * 16 + j * 2 + 3); let n = 1 + (x >> 9) % 6000; fill(place(100), n, x | 1);
        // Every piece begins with the writer's number.
        for p in (0..n).step_by(PIECE) { bytes(100 + p, 1)[0] = i as u8; }
        if write(me, 1 + (x >> 40 & 1), place(100), n) != n as isize { bad += 1 } }
    bad
}
/// Several children write at the same time; the console keeps a state for each.
pub fn writers(o: &mut Line, me: &[u8], k: usize, each: usize, v: usize) {
    let s = begin(me, usize::MAX, true, SOUND); let mut e = [0usize; 8];
    #[cfg(not(twin))]
    { let mut p = [0isize; 8]; for i in 0..k { p[i] = fork(); if p[i] == 0 { sys(93, writer(me, i, each, v), 0, 0); } } for i in 0..k { e[i] = wait(p[i], 0).1; } }
    #[cfg(twin)]
    for i in 0..k { e[i] = writer(me, i, each, v) << 8; }
    o.s(b"writers"); for x in &e[..k] { o.s(b" "); ended(o, *x); } finish(o, me, s); o.end();
}
/// Calls that must give an error, then a good write: the console heard nothing
/// of the bad ones.
pub fn bad_writes(o: &mut Line, me: &[u8], kinds: &[usize], v: usize) {
    let s = begin(me, usize::MAX, false, SOUND); let mut r = [0isize; 8];
    for (i, k) in kinds.iter().enumerate() {
        #[cfg(not(twin))]
        { let a = place(0); r[i] = match k { 0 => sys(64, 3, a, 8), 1 => sys(64, 1, 0x4000_0000, 8), 2 => sys(64, 2, place(16000), 1 << 20), 3 => sys(64, 1, a, 0), 4 => sys(503, 1, 0, 0), _ => sys(503, 77, 0, 0) }; }
        #[cfg(twin)]
        { r[i] = [-9, -14, -14, 0, -16, -22][*k]; }
    }
    fill(place(7), 60, v | 1); let good = write(me, 2, place(7), 60);
    o.s(b"bad writes"); for x in &r[..kinds.len()] { o.s(b" ").d(*x); } o.s(b", good ").d(good); finish(o, me, s); o.end();
}
/// The console ends at the first message, while the others wait for it; then the kernel prints again,
/// and a new one can take over.
pub fn fall(o: &mut Line, me: &[u8], k: usize, how: usize, v: usize) {
    let s = begin(me, usize::MAX, false, how); let mut e = [0usize; 8]; let mut last = 0;
    #[cfg(not(twin))]
    { let mut p = [0isize; 8]; let from = clock(); for i in 0..k { p[i] = fork(); if p[i] == 0 { until(from, 600 + 200 * (i > 0) as usize); fill(place(0), 9, v | 1); bytes(0, 1)[0] = if i == 0 { 0xEE } else { 1 }; sys(93, -sys(64, 1, place(0), 9) as usize & 255, 0, 0); } }
      for i in 0..k { e[i] = wait(p[i], 0).1; } last = wait(s.0, 0).1; }
    #[cfg(twin)]
    { e = [5 << 8; 8]; last = [3 << 8, 11, 4, 5][how & 3]; }
    o.s(b"fall ").d(s.1); for x in &e[..k] { o.s(b" "); ended(o, *x); } o.s(b", "); ended(o, last); o.end();
    let s = begin(me, usize::MAX, false, SOUND); fill(place(5), 5000, v | 1); let r = write(me, 1, place(5), 5000);
    o.start(me); o.s(b"again ").d(r); finish(o, me, s); o.end();
}
