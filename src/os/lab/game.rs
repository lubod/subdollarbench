
// ---- the screen, the keys and the 3D game (ticket 20) ----
const W: usize = 320; const H: usize = 200; const DOTS: usize = W * H;
/// The picture that a program works on, and its colours.
static mut CANVAS: [u8; DOTS] = [0; DOTS]; static mut COLOURS: [u8; 768] = [0; 768];
fn canvas() -> &'static mut [u8; DOTS] { unsafe { &mut *black_box(addr_of_mut!(CANVAS)) } }
fn colours() -> &'static mut [u8; 768] { unsafe { &mut *black_box(addr_of_mut!(COLOURS)) } }
/// On Linux: what the screen's program holds, and the file that a picture becomes.
#[cfg(twin)] static mut HELD: [u8; DOTS] = [0; DOTS];
#[cfg(twin)] static mut LIGHT: [u8; 768] = [0; 768];
#[cfg(twin)] static mut SHOWN: [u8; 15 + DOTS * 3] = [0; 15 + DOTS * 3];
/// One request to the screen: `64, first pixel, count`, `65, first colour, count` or `66`.
#[cfg(not(twin))]
fn screen(op: usize, first: usize, count: usize, data: &[u8]) -> isize {
    unsafe { (place(0) as *mut [usize; 4]).write_volatile([op, first, count, 0]) } bytes(32, data.len()).copy_from_slice(data);
    let n = call(sys(504, 4, 0, 0), place(0), 32 + data.len(), place(8192), 16);
    if n != 16 { if n < 0 { n - 1000 } else { -999 } } else { unsafe { (place(8192) as *const isize).read_volatile() } } }
#[cfg(twin)]
fn screen(op: usize, first: usize, count: usize, data: &[u8]) -> isize { unsafe {
    let fits = |all: usize, size: usize| count >= 1 && first < all && count <= all - first && data.len() == count * size;
    match op {
        64 if fits(DOTS, 1) => { HELD[first..first + count].copy_from_slice(data); count as isize }
        65 if fits(256, 3) => { LIGHT[first * 3..(first + count) * 3].copy_from_slice(data); count as isize }
        66 => { SHOWN[..15].copy_from_slice(b"P6\n320 200\n255\n"); for i in 0..DOTS { SHOWN[15 + i * 3..18 + i * 3].copy_from_slice(&LIGHT[HELD[i] as usize * 3..][..3]) } 0 }
        _ => -22 } } }
/// The harness takes a picture of the screen after this line, then presses a key.
fn key(o: &mut Line, me: &[u8], n: usize) -> u8 {
    #[cfg(twin)]
    { let mut name = [0u8; 80]; let mut l = Line { b: [0; 256], n: 0 }; l.s(me).s(b".").d(n as isize).s(b".ppm\0"); let f = sys6(56, [-100isize as usize, l.b.as_ptr() as usize, 0x241, 0o644, 0, 0]);
      let (mut at, all) = (0, 15 + DOTS * 3); while at < all { let w = sys(64, f as usize, unsafe { addr_of_mut!(SHOWN) as usize } + at, all - at); if w <= 0 { sys(93, 97, 0, 0); } at += w as usize } sys(57, f as usize, 0, 0); }
    o.start(me); o.s(b"frame ").d(n as isize).end(); o.start(me);
    let mut k = [0u8; 8]; let r = sys(63, 0, k.as_mut_ptr() as usize, 1); let k = black_box(k); if r != 1 || k[1] != 0 { o.s(b"no key: ").d(r).end(); sys(93, 96, 0, 0); } k[0] }
/// The whole canvas, `row` pixels in a message; how many answers were wrong.
fn paint(row: usize) -> isize { let (mut at, mut bad) = (0, 0); while at < DOTS { let n = row.min(DOTS - at); if screen(64, at, n, &canvas()[at..at + n]) != n as isize { bad += 1 } at += n } if screen(66, 0, 0, &[]) != 0 { bad += 1 } bad }

/// Parts of a picture and of its colours, wrong requests, and what nobody may see yet.
pub fn patterns(o: &mut Line, me: &[u8], frames: usize, v: usize) {
    let mut r = v | 1; let mut draw = |n: usize| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; r % n };
    for i in 0..768 { colours()[i] = draw(256) as u8 }
    for i in 0..DOTS { canvas()[i] = ((i % W * (3 + v % 5)) ^ (i / W * 5)) as u8 }
    let first = screen(65, 0, 256, &*colours()); let bad = paint(4064); o.s(b"colours ").d(first).s(b", wrong: ").d(bad).end();
    for n in 0..frames {
        // This is written, but nobody asked to show it.
        let at = draw(DOTS - 4064); let len = 1 + draw(4064); for i in 0..len { canvas()[at + i] = draw(256) as u8 } let a = screen(64, at, len, &canvas()[at..at + len]);
        let c = draw(256); let many = 1 + draw(256 - c); for i in c * 3..(c + many) * 3 { colours()[i] = draw(256) as u8 } let b = screen(65, c, many, &colours()[c * 3..(c + many) * 3]);
        let pressed = key(o, me, n); o.s(b"key ").d(pressed as isize).s(b", ").d(a - len as isize).s(b" ").d(b - many as isize);
        let some = &canvas()[..64]; let e = match (n + v) % 7 { 0 => screen(64, DOTS - 10, 11, &some[..11]), 1 => screen(64, 0, 0, &[]), 2 => screen(64, 5, 9, &some[..8]), 3 => screen(67, 0, 0, &[]), 4 => screen(65, 250, 7, &some[..21]), 5 => screen(65, 0, 4, &some[..13]), _ => screen(64, DOTS, 1, &some[..1]) };
        let s = screen(66, 0, 0, &[]); o.s(b", wrong one ").d(e).s(b", show ").d(s).end(); }
    key(o, me, frames); }

// The level's file: 24 x 24 fields, 4 walls and 2 things of 32 x 32, 768 bytes of
// colours, where the player starts. Colour = 16 x tone + light.
const SIDE: usize = 24; const LEVEL: usize = SIDE * SIDE + 6 * 1024 + 768 + 8;
fn level() -> &'static mut [u8] { unsafe { core::slice::from_raw_parts_mut(big(0) as *mut u8, LEVEL) } }
/// Fields: 0 free, 1-4 walls, 5 a door, 6 a gem, 7 a guard.
pub fn make_level(o: &mut Line, name: &[u8], v: usize) {
    let mut r = v | 1; let mut draw = |n: usize| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; r % n }; let l = level();
    let map = &mut l[..SIDE * SIDE]; for i in 0..SIDE * SIDE { map[i] = 1 + ((i % SIDE / 6 + i / SIDE / 6) % 4) as u8 }
    // Halls, and ways between them that begin with a door.
    let mut last = (0, 0);
    for n in 0..9 { let (w, h) = (3 + draw(4), 3 + draw(4)); let (x, y) = (1 + draw(SIDE - 2 - w), 1 + draw(SIDE - 2 - h)); for j in y..y + h { for i in x..x + w { map[j * SIDE + i] = 0 } }
        if w > 4 && h > 4 { map[(y + 2) * SIDE + x + 2] = 1 + draw(4) as u8 }
        let c = (x + w / 2, y + h / 2); if n > 0 { let (mut a, b) = (last, c); let mut walls = 0;
            while a != b { if a.0 != b.0 { if a.0 < b.0 { a.0 += 1 } else { a.0 -= 1 } } else if a.1 < b.1 { a.1 += 1 } else { a.1 -= 1 }
                let f = &mut map[a.1 * SIDE + a.0]; if (1..5).contains(f) { walls += 1; *f = if walls == 1 { 5 } else { 0 } } } }
        last = c; }
    let mut n = 0; while n < 40 { let i = draw(SIDE * SIDE); if map[i] == 0 { map[i] = if n < 35 { 6 } else { 7 }; n += 1 } }
    let start = loop { let i = draw(SIDE * SIDE); if map[i] == 0 { break i } };
    for k in 0..6 { for y in 0..32usize { for x in 0..32usize { let grain = draw(3);
        let dot = match k {
            0 => { let edge = y % 8 == 0 || (x + y / 8 % 2 * 8) % 16 == 0; 16 + if edge { 5 } else { 11 + grain } }
            1 => { let edge = x % 16 == 0 || y % 16 == 0; 32 + if edge { 6 } else { 9 + (x / 16 + y / 16) % 2 * 3 + grain } }
            2 => 48 + 8 + (x * x / 40 + y * 3) % 6 + grain,
            3 => 64 + if (x / 4 + y / 4) % 2 == 0 { 12 + grain } else { 7 + grain },
            // A gem and a guard; 0 is air.
            4 => { let d = x.abs_diff(16) + y.abs_diff(22); if d > 8 { 0 } else { 80 + 15 - d } }
            _ => { let (a, b) = (x.abs_diff(16), y); let head = a * a + b.abs_diff(8) * b.abs_diff(8) < 36; if head && b == 7 && (a == 2 || a == 3) { 16 * 7 + 15 } else if head { 96 + 13 } else if b > 13 && a < 9 - (b - 14) / 6 { 96 + 7 + grain } else { 0 } } };
        l[SIDE * SIDE + k * 1024 + y * 32 + x] = dot as u8 } } }
    let tones: [[usize; 3]; 16] = [[90, 100, 130], [200, 90, 70], [90, 150, 210], [210, 170, 80], [110, 190, 120], [80, 240, 255], [240, 70, 90], [255, 255, 255], [120, 110, 100], [60, 70, 110], [255, 200, 60], [150, 90, 200], [90, 200, 180], [220, 120, 200], [160, 160, 160], [255, 120, 40]];
    let turn = draw(40); for i in 0..256 { for c in 0..3 { l[SIDE * SIDE + 6144 + i * 3 + c] = (tones[i / 16][c].saturating_sub(turn * (c % 2)) * (i % 16 + 1) / 16) as u8 } }
    let end = LEVEL - 8; l[end..].copy_from_slice(&[(start % SIDE) as u8, (start / SIDE) as u8, draw(256) as u8, 0, 0, 0, 0, 0]);
    let f = lab::open(0, name, 0x241); let w = sys(64, fd(0), big(0), LEVEL); let c = shut(0); o.s(b"level ").d(f.min(0)).s(b" ").d(w).s(b" ").d(c).s(b" ").d((sum(big(0), LEVEL) % 100_000) as isize).end(); }

/// The sine of `a` / 1024 of a turn, times 65536 (Bhaskara's).
fn sine(a: i64) -> i64 { let a = a.rem_euclid(1024); let (x, s) = if a < 512 { (a, 1) } else { (a - 512, -1) }; let p = x * (512 - x); s * ((16 * p) << 16) / (5 * 512 * 512 - 4 * p) }
/// What the player and those who draw share: where the player is, which way,
/// how many gems, how often a guard was there, steps, and the fields.
#[repr(C)] struct World { x: i64, y: i64, way: i64, gems: usize, hurt: usize, steps: usize, map: [u8; SIDE * SIDE], dots: [u8; DOTS] }
const VIEW: usize = 176;
fn darker(c: u8, by: i64) -> u8 { (c & 0xf0) | ((c & 15) as i64 - by).max(0) as u8 }
/// The columns `from` to `to` of the view.
fn view(w: &mut World, from: usize, to: usize) {
    let art = &level()[SIDE * SIDE..]; let (dx, dy) = (sine(w.way + 256), sine(w.way)); let (px, py) = (-dy * 2 / 3, dx * 2 / 3); let half = VIEW as i64 / 2;
    for c in from..to { let cam = (2 * c as i64 - W as i64) * 65536 / W as i64; let (rx, ry) = (dx + (px * cam >> 16), dy + (py * cam >> 16));
        let far = 1i64 << 40; let (sx, sy) = (if rx == 0 { far } else { ((1i64 << 32) / rx).abs() }, if ry == 0 { far } else { ((1i64 << 32) / ry).abs() });
        let (mut mx, mut my) = (w.x >> 16, w.y >> 16); let (fx, fy) = (w.x & 65535, w.y & 65535);
        let mut nx = (if rx < 0 { fx } else { 65536 - fx }) * sx >> 16; let mut ny = (if ry < 0 { fy } else { 65536 - fy }) * sy >> 16;
        // From field to field until there is a wall.
        let (side, wall) = loop { let side = nx > ny; if side { ny += sy; my += if ry < 0 { -1 } else { 1 } } else { nx += sx; mx += if rx < 0 { -1 } else { 1 } }
            let f = w.map[my as usize * SIDE + mx as usize]; if (1..6).contains(&f) { break (side, f) } };
        let depth = (if side { ny - sy } else { nx - sx }).max(2048); let high = (VIEW as i64 * 65536 / depth).max(1);
        let hit = if side { w.x + (depth * rx >> 16) } else { w.y + (depth * ry >> 16) }; let u = (hit >> 11 & 31) as usize; let dim = depth / 98304 + side as i64;
        for y in 0..VIEW { let q = y as i64 - half; let dot = if q >= -high / 2 && q < (high + 1) / 2 {
                let v = ((q + high / 2) * 32 / high).clamp(0, 31) as usize; if wall == 5 { darker(if u % 8 == 0 || v % 16 == 2 { 163 } else { 16 * 8 + 12 }, dim) } else { darker(art[(wall as usize - 1) * 1024 + v * 32 + u], dim) }
            } else if q < 0 { 9 * 16 + 1 + (-q as u8) / 9 } else { let d = half * 65536 / (q + 1); let (a, b) = (w.x + (d * rx >> 16), w.y + (d * ry >> 16)); darker(if (a >> 15 ^ b >> 15) & 1 == 0 { 8 * 16 + 11 } else { 8 * 16 + 8 }, d / 98304) };
            w.dots[y * W + c] = dot }
        // Gems and guards in front of the wall, the farthest first.
        let mut shown = far; loop { let mut best = (0i64, 0usize, 0i64); let det = (px * dy - dx * py) >> 16;
            for i in 0..SIDE * SIDE { if w.map[i] < 6 { continue } let (ex, ey) = (((i % SIDE) as i64) << 16 | 32768, ((i / SIDE) as i64) << 16 | 32768); let (ex, ey) = (ex - w.x, ey - w.y);
                let deep = (px * ey - py * ex) / det; if deep > best.0 && deep < shown && deep < depth && deep > 16384 { let off = (dy * ex - dx * ey) / det; best = (deep, i, off) } }
            if best.0 == 0 { break } shown = best.0; let size = VIEW as i64 * 65536 / best.0; let at = W as i64 / 2 + W as i64 / 2 * best.2 / best.0 - size / 2; let u = (c as i64 - at) * 32; if u < 0 || u / size > 31 { continue } let u = (u / size) as usize;
            let art = &art[(w.map[best.1] as usize - 2) * 1024..]; for y in (half - size / 2).max(0)..(half + size / 2).min(VIEW as i64) { let v = ((y - half + size / 2) * 32 / size).min(31) as usize; let d = art[v * 32 + u]; if d != 0 { w.dots[y as usize * W + c] = darker(d, best.0 / 131072) } } } } }
/// The strip below the view: gems, wounds, steps, and the fields seen from above.
fn strip(w: &mut World) {
    const FONT: [u16; 10] = [0o75557, 0o26227, 0o71747, 0o71717, 0o55711, 0o74717, 0o74757, 0o71122, 0o75757, 0o75717];
    for y in VIEW..H { for x in 0..W { w.dots[y * W + x] = if y == VIEW { 10 * 16 + 12 } else { 14 * 16 + 2 + ((x ^ y) & 1) as u8 } } }
    for (at, n, tone) in [(12, w.gems, 95), (92, w.hurt, 111), (172, w.steps, 127)] { for (k, d) in [n / 100 % 10, n / 10 % 10, n % 10].into_iter().enumerate() {
        for y in 0..15 { for x in 0..9 { if FONT[d] >> (14 - (y / 3 * 3 + x / 3)) & 1 == 1 { w.dots[(VIEW + 5 + y) * W + at + k * 12 + x] = tone } } } } }
    for i in 0..SIDE * SIDE { let (x, y) = (i % SIDE, i / SIDE); if y == 0 { continue } let f = w.map[i]; w.dots[(VIEW + y) * W + W - 30 + x] = if (x, y) == ((w.x >> 16) as usize, (w.y >> 16) as usize) { 127 } else { [16, 27, 42, 58, 75, 172, 95, 111][f as usize & 7] } } }
fn turn(w: &mut World, key: u8, luck: &mut usize) {
    let free = |w: &World, x: i64, y: i64| !(1..6).contains(&w.map[(y >> 16) as usize * SIDE + (x >> 16) as usize]); w.steps += 1;
    match key { b'a' => w.way -= 64, b'd' => w.way += 64,
        b'w' | b's' => { let by = if key == b'w' { 1 } else { -1 }; let (sx, sy) = (by * sine(w.way + 256) / 2, by * sine(w.way) / 2); // Not closer to a wall than a quarter of a field.
            if free(w, w.x + sx + sx.signum() * 16384, w.y) { w.x += sx } if free(w, w.x, w.y + sy + sy.signum() * 16384) { w.y += sy } }
        // Opens the door in front.
        _ => { let (x, y) = (w.x + sine(w.way + 256), w.y + sine(w.way)); let f = &mut w.map[(y >> 16) as usize * SIDE + (x >> 16) as usize]; if *f == 5 { *f = 0 } } }
    let here = (w.y >> 16) as usize * SIDE + (w.x >> 16) as usize; if w.map[here] == 6 { w.gems += 1; w.map[here] = 0 }
    // Each guard goes one field on, if it is free.
    let was = w.map; for i in 0..SIDE * SIDE { if was[i] != 7 { continue } *luck = luck.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let to = [i + 1, i - 1, i + SIDE, i - SIDE][*luck >> 40 & 3]; if to == here { w.hurt += 1 } else if w.map[to] == 0 { w.map[to] = 7; w.map[i] = 0 } } }
/// The level comes from a file; `k` children draw with the player; what they share
/// is one area. Each waits at a pipe of its own for its turn.
pub fn game(o: &mut Line, me: &[u8], name: &[u8], keys: usize, k: usize, v: usize, timed: bool) {
    let f = lab::open(0, name, 0); let mut got = 0; while got < LEVEL { let n = sys(63, fd(0), big(got), (LEVEL - got).min(3000)); if n <= 0 { break } got += n as usize } let c = shut(0);
    o.s(b"read ").d(f.min(0)).s(b" ").d(got as isize).s(b" ").d(c).s(b" ").d((sum(big(0), LEVEL) % 100_000) as isize).end(); o.start(me); if got != LEVEL { return }
    let len = core::mem::size_of::<World>(); if map_as(5, len, 3, 0x21) != 0 { o.s(b"no memory").end(); return } let w = unsafe { &mut *(at(5, 0) as *mut World) };
    let end = &level()[LEVEL - 8..]; w.map.copy_from_slice(&level()[..SIDE * SIDE]); w.x = (end[0] as i64) << 16 | 32768; w.y = (end[1] as i64) << 16 | 32768; w.way = end[2] as i64 * 4;
    let ends = |n: &mut [i32; 2]| { let r = sys(59, n.as_mut_ptr() as usize, 0, 0); *n = black_box(*n); r }; let (mut go, mut back) = ([[0i32; 2]; 4], [0i32; 2]); let mut bad = ends(&mut back); let mut pids = [0isize; 4]; let part = W / (k + 1);
    for i in 0..k { bad += ends(&mut go[i]); pids[i] = fork(); if pids[i] == 0 { let mut b = [0u8; 8]; loop { let r = sys(63, go[i][0] as usize, b.as_mut_ptr() as usize, 1); if r != 1 || black_box(b)[0] == 0 { sys(93, 40 + i, 0, 0); } view(w, i * part, (i + 1) * part); sys(64, back[1] as usize, b.as_ptr() as usize, 1); } } }
    colours().copy_from_slice(&level()[SIDE * SIDE + 6144..][..768]); if screen(65, 0, 256, &*colours()) != 256 { bad += 1 }
    let (mut luck, mut slow) = (v, 0); let go_on = [1u8; 8];
    for n in 0..keys { for i in 0..k { if sys(64, go[i][1] as usize, go_on.as_ptr() as usize, 1) != 1 { bad += 1 } } view(w, k * part, W); let mut left = k; let mut b = [0u8; 8]; while left > 0 { let r = sys(63, back[0] as usize, b.as_mut_ptr() as usize, left); if r <= 0 { bad += 1; break } left -= r as usize }
        strip(w); canvas().copy_from_slice(&w.dots); let since = clock(); bad += paint(4000); if clock() - since > 100_000_000 { slow += 1 }
        let pressed = key(o, me, n); if n + 1 < keys { turn(w, pressed, &mut luck) } }
    for i in 0..k { let stop = [0u8; 8]; sys(64, go[i][1] as usize, stop.as_ptr() as usize, 1); let (q, s) = wait(pids[i], 0); if q != pids[i] || s != (40 + i) << 8 { bad += 1 } }
    o.s(b"gems ").d(w.gems as isize).s(b", hurt ").d(w.hurt as isize).s(b", steps ").d(w.steps as isize).s(b", wrong: ").d(bad); if timed { o.s(if slow * 2 > keys { b", too slow" } else { b", in time" }); } o.end();
    unmap(5, 0, len); }
