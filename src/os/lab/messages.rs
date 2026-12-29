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
