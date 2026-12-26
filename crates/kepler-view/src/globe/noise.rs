//! Gradient noise in three dimensions, for the looks alone: the sim knows
//! nothing finer than what `Planet::spot` says.

use bevy::math::DVec3;

fn lattice(x: i64, y: i64, z: i64, salt: u64) -> u64 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (z as u64).wrapping_mul(0x1656_67B1_9E37_79F9)
        ^ salt.wrapping_mul(0x85EB_CA77_C2B2_AE63);
    h = (h ^ (h >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^ (h >> 32)
}

fn slope(h: u64, x: f64, y: f64, z: f64) -> f64 {
    let (u, v) = match h % 6 {
        0 => (x, y),
        1 => (x, z),
        2 => (y, z),
        3 => (x, -y),
        4 => (x, -z),
        _ => (y, -z),
    };
    let sign = |bit: u64, w: f64| if h & bit == 0 { w } else { -w };
    sign(8, u) + sign(16, v)
}

/// About -1..=1.
pub fn gradient(p: DVec3, salt: u64) -> f64 {
    let low = p.floor();
    let f = p - low;
    let [x, y, z] = [low.x as i64, low.y as i64, low.z as i64];
    let at = |dx: i64, dy: i64, dz: i64| {
        let h = lattice(x + dx, y + dy, z + dz, salt);
        slope(h, f.x - dx as f64, f.y - dy as f64, f.z - dz as f64)
    };
    let fade = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let row = |dy, dz| mix(at(0, dy, dz), at(1, dy, dz), fade.x);
    let sheet = |dz| mix(row(0, dz), row(1, dz), fade.y);
    mix(sheet(0), sheet(1), fade.z)
}

/// Octaves of halving size and weight, about -1..=1.
pub fn rough(p: DVec3, octaves: u32, salt: u64) -> f64 {
    let (mut sum, mut weight, mut at) = (0.0, 1.0, p);
    for octave in 0..octaves {
        sum += weight * gradient(at, salt + u64::from(octave));
        weight *= 0.55;
        at = at * 2.03 + DVec3::new(11.3, 5.7, 3.1);
    }
    sum * 0.6
}

pub fn smooth(from: f64, to: f64, x: f64) -> f64 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The twelve ways to the middle of a cube's edges.
const EDGES: [[f64; 3]; 12] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
];

/// Gradient noise and how it slopes.
pub fn sloped(p: DVec3, salt: u64) -> (f64, DVec3) {
    let low = p.floor();
    let f = p - low;
    let [x, y, z] = [low.x as i64, low.y as i64, low.z as i64];
    let fade = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let turn = 30.0 * f * f * (f * (f - 2.0) + 1.0);
    let (mut value, mut slope) = (0.0, DVec3::ZERO);
    for corner in 0..8i64 {
        let [dx, dy, dz] = [corner & 1, (corner >> 1) & 1, corner >> 2];
        let h = lattice(x + dx, y + dy, z + dz, salt);
        let g = DVec3::from(EDGES[(h % 12) as usize]);
        let v = g.dot(f - DVec3::new(dx as f64, dy as f64, dz as f64));
        let share = |d: i64, fade: f64, turn: f64| {
            if d == 1 {
                (fade, turn)
            } else {
                (1.0 - fade, -turn)
            }
        };
        let (a, da) = share(dx, fade.x, turn.x);
        let (b, db) = share(dy, fade.y, turn.y);
        let (c, dc) = share(dz, fade.z, turn.z);
        value += a * b * c * v;
        slope += g * (a * b * c) + DVec3::new(da * b * c, a * db * c, a * b * dc) * v;
    }
    (value, slope)
}
