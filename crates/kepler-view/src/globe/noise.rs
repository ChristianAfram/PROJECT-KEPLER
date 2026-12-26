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
    sloped_by(p, |x, y, z| {
        DVec3::from(EDGES[(lattice(x, y, z, salt) % 12) as usize])
    })
}

/// The same for given ways at the corners of the lattice.
fn sloped_by(p: DVec3, way: impl Fn(i64, i64, i64) -> DVec3) -> (f64, DVec3) {
    let low = p.floor();
    let f = p - low;
    let [x, y, z] = [low.x as i64, low.y as i64, low.z as i64];
    let fade = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let turn = 30.0 * f * f * (f * (f - 2.0) + 1.0);
    let (mut value, mut slope) = (0.0, DVec3::ZERO);
    for corner in 0..8i64 {
        let [dx, dy, dz] = [corner & 1, (corner >> 1) & 1, corner >> 2];
        let g = way(x + dx, y + dy, z + dz);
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

/// Texels along one edge of the noise the graphics card reads, and how many of
/// its waves lie along it before it repeats.
pub const VOLUME: usize = 128;
pub const WAVES: usize = 16;

/// Gradient noise in a block that repeats: how it slopes per wave, a third of
/// it, and its height, as signed bytes. As ground.wesl reads them.
pub fn volume() -> Vec<u8> {
    let step = WAVES as f64 / VOLUME as f64;
    let turn = |corner: i64| corner.rem_euclid(WAVES as i64);
    // Every corner's way once.
    let mut ways = Vec::with_capacity(WAVES.pow(3));
    for z in 0..WAVES as i64 {
        for y in 0..WAVES as i64 {
            for x in 0..WAVES as i64 {
                ways.push(DVec3::from(EDGES[(lattice(x, y, z, 907) % 12) as usize]));
            }
        }
    }
    let way = |x: i64, y: i64, z: i64| {
        let [x, y, z] = [turn(x), turn(y), turn(z)].map(|v| v as usize);
        ways[(z * WAVES + y) * WAVES + x]
    };
    let byte = |v: f64| (v.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8;
    let mut out = Vec::with_capacity(4 * VOLUME.pow(3));
    for z in 0..VOLUME {
        for y in 0..VOLUME {
            for x in 0..VOLUME {
                let p = (DVec3::new(x as f64, y as f64, z as f64) + 0.5) * step;
                let (value, slope) = sloped_by(p, way);
                out.extend((slope / 3.0).to_array().map(byte));
                out.push(byte(value));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_volume_repeats_and_its_slopes_are_those_of_its_heights() {
        let all = volume();
        assert_eq!(all.len(), 4 * VOLUME.pow(3));
        let at = |x: usize, y: usize, z: usize, c: usize| {
            let [x, y, z] = [x, y, z].map(|v| v % VOLUME);
            f64::from(all[4 * ((z * VOLUME + y) * VOLUME + x) + c] as i8) / 127.0
        };
        let waves = VOLUME as f64 / WAVES as f64;
        let (mut most, mut off): (f64, f64) = (0.0, 0.0);
        for k in 0..VOLUME {
            // Along the rows, over the block's edge too.
            let (y, z) = (k * 37 % VOLUME, k * 53 % VOLUME);
            for x in 0..VOLUME {
                let rise = (at(x + 1, y, z, 3) - at(x + VOLUME - 1, y, z, 3)) / 2.0 * waves;
                off = off.max((rise - 3.0 * at(x, y, z, 0)).abs());
                most = most.max(at(x, y, z, 3).abs());
            }
        }
        assert!(off < 0.25, "{off}");
        assert!((0.5..1.0).contains(&most), "{most}");
    }
}
