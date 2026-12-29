//! The programs that talk to each other, compiled twice: for the kernel and,
//! with `cfg(twin)`, for Linux.
#![no_std]
#![allow(unused, static_mut_refs)]
use core::arch::{asm, global_asm};
use core::hint::black_box;
use core::ptr::addr_of_mut;
use core::sync::atomic::{AtomicUsize, Ordering::SeqCst};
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

// ---- a power cut (ticket 16) ----
/// Remove these files, those that are there.
pub fn cleared(o: &mut Line, names: &[&[u8]]) { for name in names { remove(name); } o.s(b"cleared").end(); }
/// Linux says after each call how the files are; the kernel's programs don't.
#[cfg(twin)]
pub fn state(o: &mut Line, names: &[&[u8]]) { o.s(b"= "); look(o, names); o.end(); }
#[cfg(not(twin))]
pub fn state(_: &mut Line, _: &[&[u8]]) {}

// ---- kill (ticket 17). On Linux no server ends: files are the system's own. ----
fn kill(p: isize, sig: usize) -> isize { sys(129, p as usize, sig, 0) }
/// End the file server (2) or the disk's driver (3), each some microseconds after
/// it was found; how many of them could not be found or ended.
fn strike(list: &[(usize, usize)]) -> isize {
    let mut bad = 0;
    #[cfg(not(twin))]
    for (who, us) in list { loop {
        let p = sys(504, *who, 0, 0); if p <= 0 { bad += 1; break } if *us > 0 { nap(0, *us as isize * 1000); }
        // It may have ended by itself in between: then there is a new one.
        match kill(p, 9) { 0 => break, -3 => {} _ => { bad += 1; break } } } }
    bad }
pub fn strikes(o: &mut Line, list: &[(usize, usize)]) { o.s(b"strikes, wrong: ").d(strike(list)).end(); }
/// Write and read back at many places of one file, with calls that may be done twice.
fn worker(name: &[u8], each: usize, v: usize) -> usize {
    let (mut bad, a, b) = (0, place(100), place(8200)); if lab::open(0, name, 0x42) < 0 { return 200 }
    for j in 0..each { let x = v.wrapping_mul(j * 2 + 3); let (n, at) = (1 + (x >> 20) % 6000, (x >> 40) % 9 * 1000);
        if j % 5 == 4 { if shut(0) != 0 || lab::open(0, name, 2) < 0 { bad += 1 } }
        fill(a, n, x | 1); if seek(0, at as isize, 0) != at as isize || sys(64, fd(0), a, n) != n as isize { bad += 1 }
        if seek(0, 0, 2) < (at + n) as isize || seek(0, -5, 1) < (at + n) as isize - 5 { bad += 1 }
        fill(b, n, 77); if seek(0, at as isize, 0) != at as isize || sys(63, fd(0), b, n) != n as isize || sum(a, n) != sum(b, n) { bad += 1 } }
    if shut(0) != 0 { bad += 1 } bad.min(199) }
pub fn storm(o: &mut Line, names: &[&[u8]], each: usize, list: &[(usize, usize)], v: usize) {
    o.s(b"storm"); let mut p = [0isize; 8];
    for (i, name) in names.iter().enumerate() { p[i] = fork(); if p[i] == 0 { sys(93, worker(name, each, v.wrapping_mul(i * 2 + 5)), 0, 0); } }
    let bad = strike(list); for i in 0..names.len() { let (w, e) = wait(p[i], 0); o.s(if w == p[i] { b" " } else { b" wrong " }); ended(o, e); }
    o.s(b", wrong: ").d(bad).s(b", "); look(o, names); o.end(); }
/// Kill a child that is busy with something.
pub fn slay(o: &mut Line, kind: usize, us: usize, name: &[u8]) {
    let me = sys(172, 0, 0, 0); let p = fork();
    if p == 0 {
        #[cfg(not(twin))]
        { let mut who = 0; match kind { 6 => { receive(-1, place(0), 9, &mut who); } 7 => { call(me, place(0), 9, place(99), 9); } 8 => { send(me, place(0), 9); } _ => {} } }
        match kind { 0 => loop { black_box(0); }, 2 => loop { sys(124, 0, 0, 0); }, 3 => loop { lab::open(0, name, 0x42); get_all(); shut(0); },
            4 => { let q = fork(); if q == 0 { nap(0, 40_000_000); sys(93, 0, 0, 0); } wait(q, 0); } 5 => { sys(93, 7, 0, 0); } _ => {} }
        loop { nap(1000, 0); } }
    nap(0, us as isize * 1000); let r = [kill(p, 0), kill(p, 9), kill(p, 9)]; let (w, e) = wait(p, 0); let mut s = [kill(p, 0), kill(p, 9), -3];
    #[cfg(not(twin))]
    { let mut who = 0; s[2] = receive(p, place(0), 9, &mut who); }
    o.s(b"killed a child:"); for x in r { o.s(b" ").d(x); } o.s(if w == p { b" " } else { b" wrong " }); ended(o, e); for x in s { o.s(b" ").d(x); } o.end(); }
/// Children that are killed as soon as they are there, with the parent's open files.
pub fn cull(o: &mut Line, times: usize, name: &[u8]) { let mut bad = 0;
    for _ in 0..times { for i in 0..5 { if lab::open(i, name, 0x42) < 0 { bad += 1 } }
        let p = fork(); if p == 0 { loop { nap(1000, 0); } } if kill(p, 9) != 0 { bad += 1 } let (w, e) = wait(p, 0); if w != p || e != 9 { bad += 1 }
        for i in 0..5 { if shut(i) != 0 { bad += 1 } } }
    o.s(b"killed ").d(times as isize).s(b" children, wrong: ").d(bad).end(); }
fn get_all() { while sys(63, fd(0), place(0), 3000) > 0 {} }

// ---- hostile programs (ticket 18). Linux's twin says what must come of them. ----
/// More than the machine has. Asked for while there is memory: without it even
/// the page tables of an area can be too much, and `mmap` may give an error.
fn area(len: usize) -> usize { let a = sys6(222, [0, len, 3, 0x22, usize::MAX, 0]); if a <= 0 { sys(93, 3, 0, 0); } a as usize }
/// Use page after page until the kernel ends this program.
fn eat(a: usize, len: usize) -> ! {
    #[cfg(twin)]
    kill(sys(172, 0, 0, 0), 9);
    for i in (0..len).step_by(4096) { unsafe { ((a + i) as *mut u8).write_volatile(1) } } sys(93, 4, 0, 0); loop {} }
pub fn hog(len: usize) -> ! { eat(area(len), len) }
pub fn hogs(o: &mut Line, k: usize, rounds: usize, len: usize) { o.s(b"hogs"); let a = area(len);
    for _ in 0..rounds { let mut p = [0isize; 8]; for i in 0..k { p[i] = fork(); if p[i] == 0 { nap(0, 120_000_000); eat(a, len) } }
        for i in 0..k { let (w, e) = wait(p[i], 0); o.s(if w == p[i] { b" " } else { b" wrong " }); ended(o, e); } } sys(215, a, len, 0); o.end(); }
/// Whatever comes of it: an error or the end.
pub fn sparse_hog(o: &mut Line, len: usize) { let p = fork();
    if p == 0 {
        #[cfg(not(twin))]
        loop { let a = area(len); for i in (0..len).step_by(2 << 20) { unsafe { ((a + i) as *mut u8).write_volatile(1) } } }
        sys(93, 0, 0, 0); }
    let (w, _) = wait(p, 0); o.s(if w == p { b"a sparse hog is gone" } else { b"wrong" }).end(); }
/// Start children until there is no place; all of them must come back.
pub fn bomb(o: &mut Line) {
    #[cfg(not(twin))]
    { let mut p = [0isize; 200]; let (mut n, mut e, mut bad) = (0, 0, 0);
      while n < 200 { let q = fork(); if q == 0 { nap(0, 300_000_000); sys(93, n & 63, 0, 0); } if q < 0 { e = q; break } p[n] = q; n += 1; }
      for i in 0..n { let (w, s) = wait(p[i], 0); if w != p[i] || s != (i & 63) << 8 { bad += 1 } }
      if n < 20 || bad > 0 || ![0, -11, -12].contains(&e) { o.s(b"wrong: ").d(n as isize).s(b" children, then ").d(e).s(b", bad ends ").d(bad).s(b"; "); } }
    o.s(b"bomb is over").end(); }
fn grow(width: usize, depth: usize) -> usize { let (mut n, mut bad) = (0, 0); if depth == 0 { nap(0, 20_000_000); return 0 }
    for _ in 0..width { let q = fork(); if q == 0 { sys(93, (grow(width, depth - 1) > 0) as usize, 0, 0); } if q > 0 { n += 1 } else if q != -11 && q != -12 { bad += 1 } }
    for _ in 0..n { let (w, s) = wait(-1, 0); if w <= 0 || s != 0 { bad += 1 } } if wait(-1, 0).0 != -10 { bad += 1 } bad }
pub fn bush(o: &mut Line, width: usize, depth: usize) {
    #[cfg(not(twin))]
    let bad = grow(width, depth);
    #[cfg(twin)]
    let bad = 0;
    o.s(b"tree is over, wrong: ").d(bad as isize).end(); }
/// A child with much memory starts others, whether there is room for them or not.
pub fn fat(o: &mut Line, len: usize) { let p = fork();
    if p == 0 {
        #[cfg(not(twin))]
        { let a = sys6(222, [0, len, 3, 0x22, usize::MAX, 0]); let mut bad = (a <= 0) as usize;
          if a > 0 { fill(a as usize, len, 77); let h = sum(a as usize, 9000);
            for _ in 0..5 { let b = sys6(222, [0, len / 4, 3, 0x22, usize::MAX, 0]); if b <= 0 { bad += 1; break } fill(b as usize, len / 4, 5); let mut n = 0; while n < 8 { let q = fork(); if q == 0 { let good = sum(a as usize, 9000) == h; nap(0, 200_000_000); sys(93, !good as usize, 0, 0); } if q > 0 { n += 1 } else { if q != -11 && q != -12 { bad += 1 } break } }
              for _ in 0..n { let (w, s) = wait(-1, 0); if w <= 0 || s != 0 { bad += 1 } } } }
          sys(93, bad, 0, 0); }
        sys(93, 0, 0, 0); }
    let (_, e) = wait(p, 0); o.s(b"fat "); ended(o, e); o.end(); }
fn dice(x: &mut usize) -> usize { *x ^= *x << 13; *x ^= *x >> 7; *x ^= *x << 17; *x }
/// Calls that nobody would make. None may wait, print, end another program or
/// name memory of this one.
#[cfg(not(twin))]
fn nonsense(x: &mut usize) {
    let far = 1 << 21 | dice(x) & 0xfffff; let any = dice(x);
    let odd = [0, 1, 7, usize::MAX, 1 << 63, 0x8020_0000, 0x8400_0000, 0x0c00_0000, 0x1000_1000, 1 << 38, (1 << 38) - 8, usize::MAX - 4095, 0xffff_ffff_8000_0000, any, any >> 20, any & 0xffff];
    let mut a = [0usize; 6]; for v in a.iter_mut() { *v = odd[dice(x) % odd.len()]; }
    let bad = [0, 8, 0x4000_0000, 0x8020_0000, 1 << 38, 1 << 63, usize::MAX - 7][dice(x) % 7]; let len = [0, 1, 4096, 1 << 20, 1 << 40, usize::MAX, 1 << 63][dice(x) % 7];
    let n = [57, 62, 63, 64, 59, 24, 113, 115, 129, 172, 173, 215, 226, 222, 35, 56, 260, 500, 501, 502, 508, 503, 504, 505, 506, 507, 600, 601][dice(x) % 28];
    match n { 57 | 62 | 63 | 64 => a[0] = [64, 65, 1 << 31, 1 << 32 | 77, usize::MAX, 1 << 63][dice(x) % 6], 59 => a = [bad, 0, 0, 0, 0, 0], 24 => a[0] = 64 + dice(x) % 100, 113 => a[1] = bad, 115 => a[2] = bad,
        129 => a[0] = far, 215 | 226 => { a[0] = [1 << 38, 1 << 63, usize::MAX - 4095, 0x8020_0000, 0x30_0000_0001][dice(x) % 5]; a[1] = len; } 222 => { a = [0, len, a[2], [0x22, 0x21, 0, 0x22][dice(x) % 4], usize::MAX, 0]; } 35 | 56 => a = [-100isize as usize, bad, if n == 35 { 0 } else { 2 }, 0, 0, 0],
        260 => { a[1] = bad; a[2] &= 1; a[3] = 0; } 500 | 501 | 502 | 508 => a[0] = far, 503 => a[0] = [0, 4, 99, usize::MAX, 1 << 32, 1 << 63][dice(x) % 6], _ => {} }
    let r = sys6(if n == 601 { any | 1 << 44 } else { n }, a); black_box(r); }
pub fn fuzz(o: &mut Line, count: usize, seed: usize) { let p = fork();
    if p == 0 { for i in 3..64 { sys(57, i, 0, 0); }
        #[cfg(not(twin))]
        { let mut x = seed | 1; for _ in 0..count { nonsense(&mut x); } }
        sys(93, 0, 0, 0); }
    let (w, _) = wait(p, 0); o.s(if w == p { b"fuzz is over" } else { b"wrong" }).end(); }
/// `file` numbers that the server never gave, short messages, unknown calls.
#[cfg(not(twin))]
fn rubbish(files: isize, x: &mut usize) -> isize {
    let v = dice(x); fill(place(0), 4096, v | 1); let head = place(0) as *mut [usize; 4]; let no = [1 << 40, usize::MAX, 1 << 63, 64 + v % 1000 * 1000][dice(x) % 4];
    let n = match v % 8 { 0 => v >> 8 & 31, 1 => { unsafe { head.write_volatile([[0, 57, 99, 1 << 32 | 64, usize::MAX][dice(x) % 5], 0, 0, 100]) } 32 + (v >> 9) % 4065 }
        2 => { unsafe { head.write_volatile([64, no, v >> 40, 0]) } 4096 } 3 => { unsafe { head.write_volatile([62, no, 0, 0]) } 32 } _ => { unsafe { head.write_volatile([63, no, v >> 30, usize::MAX]) } 32 } };
    send(files, place(0), n) }
pub fn flood(o: &mut Line, k: usize, count: usize, name: &[u8], seed: usize) { o.s(b"flood"); let mut p = [0isize; 8];
    for i in 0..k + 1 { p[i] = fork(); if p[i] == 0 { if i == k { sys(93, worker(name, 12, seed), 0, 0); } let mut bad = 0;
        #[cfg(not(twin))]
        { let files = sys(504, 2, 0, 0); let mut x = seed.wrapping_mul(i * 2 + 3) | 1; for _ in 0..count { if rubbish(files, &mut x) != 0 { bad += 1 } } }
        sys(93, bad.min(199), 0, 0); } }
    for i in 0..k + 1 { let (_, e) = wait(p[i], 0); o.s(b" "); ended(o, e); } o.end(); }
pub fn deaf(o: &mut Line, k: usize, name: &[u8], seed: usize) { o.s(b"deaf"); let mut p = [0isize; 8]; let from = clock();
    for i in 0..k { p[i] = fork(); if p[i] == 0 {
        #[cfg(not(twin))]
        { unsafe { (place(0) as *mut [usize; 4]).write_volatile([63, 0, 0, 4000]) } send(sys(504, 2, 0, 0), place(0), 32); }
        #[cfg(not(twin))]
        until(from, 3000);
        sys(93, i, 0, 0); } }
    #[cfg(not(twin))]
    until(from, 60);
    let q = fork(); if q == 0 { sys(93, worker(name, 12, seed), 0, 0); }
    let (_, e) = wait(q, 0); o.s(b" "); ended(o, e);
    // Nobody had to wait until the deaf ones ended.
    for i in 0..k { o.s(b" ").d(if cfg!(twin) { 0 } else { wait(p[i], 1).0 }); } for i in 0..k { let (_, e) = wait(p[i], 0); o.s(b" "); ended(o, e); } o.end(); }
global_asm!(".globl astray", "astray:", "mv t6, sp", "mv sp, a0", "mv t5, a1", "li a7, 172", "ecall", "mv t4, a0", "1: addi t5, t5, -1", "bnez t5, 1b",
    "li a7, 124", "ecall", "li a7, 172", "ecall", "sub a0, a0, t4", "mv sp, t6", "ret");
extern "C" { fn astray(sp: usize, rounds: usize) -> isize; }
pub fn odd_stack(o: &mut Line, sp: usize) { let r = unsafe { astray(sp, 12_000_000) }; o.s(b"odd stack ").d(r).end(); }
pub fn hoard(o: &mut Line, k: usize, name: &[u8]) { o.s(b"hoard"); let mut p = [0isize; 8];
    for i in 0..k { p[i] = fork(); if p[i] == 0 { for _ in 0..300 { if lab::open(0, name, 0x42) < 0 { break } } nap(0, 5_000_000); sys(93, 0, 0, 0); } }
    for i in 0..k { let (_, e) = wait(p[i], 0); o.s(b" "); ended(o, e); }
    let r = lab::open(8, name, 0x42); o.s(b", then ").d((r >= 0) as isize); if r >= 0 { shut(8); } o.end(); }

// ---- several processors (ticket 19) ----
#[cfg(not(twin))]
fn board() -> &'static [AtomicUsize; 8] { if map_as(5, 4096, 3, 0x21) != 0 { sys(93, 90, 0, 0); } unsafe { &*(at(5, 0) as *const [AtomicUsize; 8]) } }
/// What child `i` adds in round `r`.
fn share(i: usize, r: usize, v: usize) -> usize { (v ^ i * 77 + r).wrapping_mul(0x9e3779b97f4a7c15) >> 40 }
fn total(k: usize, rounds: usize, v: usize) -> usize { (0..k).map(|i| (0..rounds).map(|r| share(i, r, v)).sum::<usize>()).sum() }
/// Nobody goes on before all are there, and nobody tells the kernel: with a
/// processor for each this takes no time, otherwise a turn for each round.
pub fn meet(o: &mut Line, k: usize, rounds: usize, v: usize) {
    #[cfg(not(twin))]
    let (bad, sum) = { let b = board(); let mut p = [0isize; 8];
        for i in 0..k { p[i] = fork(); if p[i] == 0 { for r in 0..rounds { b[2].fetch_add(share(i, r, v), SeqCst);
            if b[0].fetch_add(1, SeqCst) == k - 1 { b[0].store(0, SeqCst); b[1].store(r + 1, SeqCst); } else { while b[1].load(SeqCst) == r { core::hint::spin_loop() } } } sys(93, 0, 0, 0); } }
        for i in 0..k { let (w, s) = wait(p[i], 0); if w != p[i] || s != 0 { b[3].fetch_add(1, SeqCst); } }
        let s = (b[3].load(SeqCst) as isize, b[2].load(SeqCst)); unmap(5, 0, 4096); s };
    #[cfg(twin)]
    let (bad, sum) = (0, total(k, rounds, v));
    o.s(b"met, wrong: ").d(bad).s(b", ").d((sum % 1_000_000) as isize).end(); }
/// The numbers behind the lock are read and written in pieces.
pub fn counter(o: &mut Line, k: usize, each: usize, v: usize) {
    #[cfg(not(twin))]
    let (bad, sum) = { let b = board(); let mut p = [0isize; 8];
        for i in 0..k { p[i] = fork(); if p[i] == 0 { let n = unsafe { (at(5, 1024) as *mut [usize; 2]) }; let mut bad = 0;
            for r in 0..each { let mut t = 0; while b[0].compare_exchange_weak(0, i + 1, SeqCst, SeqCst).is_err() { t += 1; if t % 200 == 0 { sys(124, 0, 0, 0); } }
                let mut x = unsafe { n.read_volatile() }; if x[0] != x[1] { bad = 1 } x[0] += share(i, r, v); unsafe { (n as *mut usize).write_volatile(x[0]); for _ in 0..r % 40 { core::hint::spin_loop() } (n as *mut usize).add(1).write_volatile(x[0]); }
                if b[0].swap(0, SeqCst) != i + 1 { bad = 1 } }
            sys(93, bad, 0, 0); } }
        let s = { let mut e = 0; for i in 0..k { let (w, s) = wait(p[i], 0); if w != p[i] || s != 0 { e += 1 } } (e, unsafe { (at(5, 1024) as *const usize).read_volatile() }) }; unmap(5, 0, 4096); s };
    #[cfg(twin)]
    let (bad, sum) = (0, total(k, each, v));
    o.s(b"counted, wrong: ").d(bad).s(b", ").d((sum % 1_000_000) as isize).end(); }

// ---- a disk (ticket 14). On Linux it is a file. ----
const SECTOR: usize = 512;
/// Read or write `n` sectors at `a`: what the driver answers.
#[cfg(not(twin))]
fn sectors(write: bool, sector: usize, n: usize, a: usize) -> isize { let len = n * SECTOR;
    if write { bytes(32, len).copy_from_slice(unsafe { core::slice::from_raw_parts(a as *const u8, len) }) }
    let r = driver([if write { 64 } else { 63 }, sector, n, 0], if write { len } else { 0 });
    if !write && r > 0 { unsafe { core::ptr::copy_nonoverlapping(place(8192 + 16) as *const u8, a as *mut u8, r as usize * SECTOR) } } r }
/// One message with `more` bytes after its four numbers; the first number of the answer.
#[cfg(not(twin))]
fn driver(ask: [usize; 4], more: usize) -> isize { unsafe { (place(0) as *mut [usize; 4]).write_volatile(ask) }
    let r = call(sys(504, 3, 0, 0), place(0), 32 + more, place(8192), 4096); if r < 16 { return -1000 + r } unsafe { (place(8192) as *const isize).read_volatile() } }
#[cfg(twin)]
fn disk() -> usize { static mut D: usize = 0; unsafe { if D == 0 { D = sys6(56, [-100isize as usize, b"disk\0".as_ptr() as usize, 2, 0, 0, 0]) as usize } D } }
#[cfg(twin)]
fn sectors(write: bool, sector: usize, n: usize, a: usize) -> isize { sys6(if write { 68 } else { 67 }, [disk(), a, n * SECTOR, sector * SECTOR, 0, 0]) / SECTOR as isize }
/// One program's requests: (write, sector, count, what to write).
pub fn requested(o: &mut Line, list: &[(bool, usize, usize, usize)]) {
    let a = place(12_300); o.s(b"sectors");
    for (write, sector, n, v) in list { fill(a, n * SECTOR, if *write { *v } else { 77 }); let r = sectors(*write, *sector, *n, a);
        o.s(if *write { b" w" } else { b" r" }).d(r); if !write { o.s(b":").d(small(a, (n * SECTOR) as isize)); } }
    o.end();
}
/// Copy `n` sectors, up to `piece` at a time.
pub fn copied(o: &mut Line, from: usize, to: usize, n: usize, piece: usize) {
    let (a, mut bad, mut i) = (place(12_300), 0, 0);
    while i < n { let m = piece.min(n - i); if sectors(false, from + i, m, a) != m as isize || sectors(true, to + i, m, a) != m as isize { bad += 1 } i += m }
    o.s(b"copied, wrong: ").d(bad).end();
}
/// Several children at the same time, each in its own 16 sectors from `at` on.
pub fn crowd(o: &mut Line, k: usize, each: usize, at: usize, v: usize) {
    o.s(b"crowd"); let mut p = [0isize; 8];
    for i in 0..k { p[i] = fork(); if p[i] == 0 { let (a, base, mut bad) = (place(12_300), at + i * 16, 0);
        for j in 0..each { let x = v.wrapping_mul(i * 32 + j * 2 + 3); let n = 1 + (x >> 9) % 7; let s = base + (x >> 20) % (17 - n); fill(a, n * SECTOR, x | 1); let h = sum(a, n * SECTOR);
            if sectors(true, s, n, a) != n as isize { bad += 1 } fill(a, n * SECTOR, 77); if sectors(false, s, n, a) != n as isize || sum(a, n * SECTOR) != h { bad += 1 } }
        sys(93, bad, 0, 0); } }
    for i in 0..k { let (_, e) = wait(p[i], 0); o.s(b" "); ended(o, e); }
    o.end();
}
/// One child reads all the time; `k` others end, each at another moment.
pub fn leavers(o: &mut Line, k: usize, reads: usize, at: usize) {
    o.s(b"leavers"); let mut p = [0isize; 16];
    for i in 0..k + 1 { p[i] = fork(); if p[i] == 0 { if i > 0 { nap(0, 1_000_000 * i as isize); sys(93, i, 0, 0); }
        let (a, mut bad, mut h) = (place(12_300), 0, 0); for j in 0..reads { if sectors(false, at, 2, a) != 2 { bad += 1 } let s = sum(a, 1024); if j > 0 && s != h { bad += 1 } h = s }
        sys(93, (bad > 0) as usize, 0, 0); } }
    for i in 0..k + 1 { let (_, e) = wait(p[i], 0); o.s(b" "); ended(o, e); }
    o.end();
}
/// Calls that must give an error, then a good read; `last`: the disk's last sector.
pub fn bad_sectors(o: &mut Line, kinds: &[usize], last: usize) {
    o.s(b"bad requests");
    for k in kinds {
        #[cfg(not(twin))]
        let r = match k { 0 => driver([63, 0, 0, 0], 0), 1 => driver([63, 0, 8, 0], 0), 2 => driver([63, last, 2, 0], 0), 3 => driver([63, 1 << 63, 1, 0], 0), 4 => driver([99, 0, 1, 0], 0),
            5 => driver([64, last + 1, 1, 0], 512), 6 => sys(504, 4, 0, 0), 7 => sys(504, 2, 0, 0), 8 => sys(505, 1, 0, 0), 9 => sys(506, 4096, place(0), 0), 10 => sys(507, 1, 0, 0), 11 => sys(503, 3, 0, 0), _ => driver([64, last - 1, 2, 0], 512) };
        #[cfg(twin)]
        let r = [-22, -22, -22, -22, -22, -22, -22, -3, -1, -1, -1, -16, -22][*k];
        o.s(b" ").d(r);
    }
    #[cfg(not(twin))]
    let all = driver([62, 0, 0, 0], 0);
    #[cfg(twin)]
    let all = last as isize + 1;
    o.s(b", size ").d(all); let a = place(12_300); o.s(b", good ").d(sectors(false, last, 1, a)).s(b" ").d(small(a, 512)).end();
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
