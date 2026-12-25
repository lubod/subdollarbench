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
    { let mut p = [0isize; 8]; let me = sys(172, 0, 0, 0);
      for i in 0..k { p[i] = fork(); if p[i] == 0 { nap(0, naps[i] as isize * 1_000_000); let n = letter(0, i, v); let r = send(me, place(0), n); fill(place(0), n, 3); sys(93, -r as usize & 255, 0, 0); } }
      nap(0, late as isize * 1_000_000); let mut who = 0;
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
/// one that was heard and waits for its answer.
pub fn abandoned(o: &mut Line, k: usize, take: bool, how: usize) {
    o.s(b"abandoned");
    #[cfg(not(twin))]
    { let s = fork(); if s == 0 { let mut who = 0; if take { receive(-1, place(0), 4096, &mut who); } nap(0, 80_000_000); fail(how) }
      let mut p = [0isize; 8];
      for i in 0..k { p[i] = fork(); if p[i] == 0 { nap(0, i as isize * 5_000_000); let r = if i % 2 == 0 { call(s, place(0), 9, place(8192), 4096) } else { send(s, place(0), 9) }; sys(93, -r as usize & 255, 0, 0); } }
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
