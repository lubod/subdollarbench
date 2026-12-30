//! R165: what one thing costs on a finished kernel. One program for each figure, so that a
//! kernel that cannot do it, or hangs, loses only this one. Prints instructions.
#![no_std]
#![no_main]
#![allow(static_mut_refs)]
use core::hint::black_box;
use lab::*;
const KIND: usize = 0;
/// The machine counts instructions: one is one nanosecond of its clock, in steps of 100.
fn cost(times: usize, mut what: impl FnMut() -> bool) -> isize {
    // The first ones warm up: pages, tables, a server that has just started.
    for _ in 0..times / 10 + 1 { if !what() { return -1 } }
    let from = clock(); for _ in 0..times { if !what() { return -1 } } ((clock() - from) / times) as isize }
static mut A: [u8; 4096] = [1; 4096]; static mut B: [u8; 4096] = [0; 4096];
fn a() -> usize { black_box(unsafe { A.as_mut_ptr() } as usize) }
fn b() -> usize { black_box(unsafe { B.as_mut_ptr() } as usize) }
/// A message of `n` bytes to a child that sends it back.
fn message(n: usize) -> isize { let p = fork(); if p < 0 { return -1 }
    if p == 0 { let mut who = [0isize; 2]; loop { let got = sys6(501, [usize::MAX, b(), 4096, who.as_mut_ptr() as usize, 0, 0]); if got < 1 { sys(93, 1, 0, 0); } let to = black_box(who)[0]; sys6(500, [to as usize, b(), got as usize, 0, 0, 0]); if got == 1 { sys(93, 0, 0, 0); } } }
    let r = cost(1000, || sys6(502, [p as usize, a(), n, b(), 4096, 0]) == n as isize); if r >= 0 { sys6(502, [p as usize, a(), 1, b(), 4096, 0]); wait(p, 0); } r }
/// A copy of this program that ends at once, with so many more bytes in use.
fn copy(more: usize) -> isize { if more > 0 { let at = map(0, more, 3); if at < 0 { return -1 } fill(at as usize, more, 7); }
    cost(60, || { let p = fork(); if p == 0 { sys(93, 3, 0, 0); } p > 0 && wait(p, 0) == (p, 3 << 8) }) }
fn file() -> isize { let name = b"speed\0"; if open(0, name, 0x242) < 0 { return -1 } for _ in 0..16 { if sys(64, fd(0), a(), 4096) != 4096 { return -1 } }
    let mut n = 0; cost(320, || { if n % 16 == 0 && seek(0, 0, 0) != 0 { return false } n += 1; sys(63, fd(0), b(), 4096) == 4096 }) }
/// Two programs give the processor to each other: twice for each round.
fn turn() -> isize { let p = fork(); if p < 0 { return -1 } if p == 0 { for _ in 0..3000 { sys(124, 0, 0, 0); } sys(93, 0, 0, 0); } let r = cost(1000, || sys(124, 0, 0, 0) == 0); wait(p, 0); r / 2 }
#[no_mangle]
extern "C" fn umain(sp: *const usize) -> ! { let mut o = Line { b: [0; 256], n: 0 }; let me = name(sp);
    let r = match KIND { 0 => message(64), 1 => message(4096), 2 => copy(0), 3 => copy(1 << 20), 4 => file(), _ => turn() };
    o.start(me); o.s(b"cost ").d(r).end(); sys(93, 0, 0, 0); loop {} }
