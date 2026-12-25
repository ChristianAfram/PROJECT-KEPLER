//! The pictures the air shader reads, made at start: where clouds may stand
//! (seen from above) and the billows that give them their shape. Both tile.

#[cfg(test)]
use super::sun::smooth;

/// Texels per side of the cloud map and of the billow cube.
pub const MAP_SIZE: usize = 512;
pub const BILLOW_SIZE: usize = 64;
/// Heaps of cloud along one side of the map.
const HEAPS: usize = 12;
/// How a cloud's footprint fades in about the threshold; as in air.wesl.
#[cfg(test)]
pub const EDGE: (f32, f32) = (-0.03, 0.14);

/// A repeatable number in 0..1 for a lattice point.
fn lattice(x: usize, y: usize, z: usize, salt: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ (z as u32).wrapping_mul(0xC2B2_AE3D)
        ^ salt.wrapping_mul(0x27D4_EB2F);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / (1u32 << 24) as f32
}

/// Gradient noise in about 0..1 repeating every `period` lattice cells; `p` is
/// in cells. (Value noise would leave square clouds.)
fn gradient(p: [f32; 2], period: usize, salt: u32) -> f32 {
    let cell = p.map(|c| c.floor() as usize);
    let [fx, fy] = p.map(|c| c - c.floor());
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let at = |dx: usize, dy: usize| {
        let turn = lattice((cell[0] + dx) % period, (cell[1] + dy) % period, 0, salt)
            * std::f32::consts::TAU;
        let (sin, cos) = turn.sin_cos();
        cos * (fx - dx as f32) + sin * (fy - dy as f32)
    };
    let low = at(0, 0) + (at(1, 0) - at(0, 0)) * fade(fx);
    let high = at(0, 1) + (at(1, 1) - at(0, 1)) * fade(fx);
    0.5 + 0.7 * (low + (high - low) * fade(fy))
}

fn fbm(u: f32, v: f32, coarsest: usize, octaves: u32, salt: u32) -> f32 {
    let (mut sum, mut weight) = (0.0, 0.5);
    for o in 0..octaves {
        let period = coarsest << o;
        let p = [u * period as f32, v * period as f32];
        sum += weight * gradient(p, period, salt + o);
        weight *= 0.55;
    }
    sum
}

/// Replace each value by the share of values below it, so that a threshold
/// picks exactly that share of the sky.
fn equalise(values: &[f32]) -> Vec<f32> {
    let mut order: Vec<u32> = (0..values.len() as u32).collect();
    order.sort_by(|a, b| values[*a as usize].total_cmp(&values[*b as usize]));
    let mut ranks = vec![0.0; values.len()];
    for (rank, &i) in order.iter().enumerate() {
        ranks[i as usize] = rank as f32 / (values.len() - 1) as f32;
    }
    ranks
}

/// RG texels: where clouds stand (evenly spread over 0..1) and a second,
/// finer field that mottles sheets and mist.
pub fn cloud_map() -> Vec<u8> {
    let at = |k: usize| {
        let u = (k % MAP_SIZE) as f32 / MAP_SIZE as f32;
        let v = (k / MAP_SIZE) as f32 / MAP_SIZE as f32;
        (u, v)
    };
    let clumps: Vec<f32> = (0..MAP_SIZE * MAP_SIZE)
        .map(|k| {
            let (u, v) = at(k);
            // Rounded heaps about a kilometre across, their outlines broken,
            // gathered in patches and not spread evenly.
            let heap = worley([u * HEAPS as f32, v * HEAPS as f32, 0.0], HEAPS, 61);
            0.7 * heap + 0.55 * fbm(u, v, 16, 3, 3) + 0.4 * fbm(u, v, 4, 2, 40)
        })
        .collect();
    equalise(&clumps)
        .into_iter()
        .enumerate()
        .flat_map(|(k, here)| {
            let (u, v) = at(k);
            let fine = fbm(u, v, 24, 4, 90);
            [(here * 255.0).round() as u8, (fine.min(1.0) * 255.0) as u8]
        })
        .collect()
}

/// 1 at feature points, falling off with distance; repeats every `cells`.
fn worley(p: [f32; 3], cells: usize, salt: u32) -> f32 {
    let base = p.map(|c| c.floor() as isize);
    let mut nearest = 1.0f32;
    for n in 0..27 {
        let cell = [
            base[0] + n % 3 - 1,
            base[1] + (n / 3) % 3 - 1,
            base[2] + n / 9 - 1,
        ];
        let [i, j, k] = cell.map(|c| c.rem_euclid(cells as isize) as usize);
        let mut square = 0.0;
        for (axis, c) in cell.iter().enumerate() {
            let point = *c as f32 + lattice(i, j, k, salt + axis as u32);
            square += (point - p[axis]) * (point - p[axis]);
        }
        nearest = nearest.min(square);
    }
    1.0 - nearest.sqrt()
}

/// One byte per texel of the billow cube: rounded lumps at three sizes, spread
/// evenly over 0..1.
pub fn billows() -> Vec<u8> {
    let size = BILLOW_SIZE;
    let sums: Vec<f32> = (0..size * size * size)
        .map(|k| {
            let at = [k % size, (k / size) % size, k / (size * size)];
            let lumps = |cells: usize, salt| {
                worley(
                    at.map(|c| c as f32 * cells as f32 / size as f32),
                    cells,
                    salt,
                )
            };
            0.68 * lumps(3, 7) + 0.25 * lumps(7, 17) + 0.07 * lumps(14, 27)
        })
        .collect();
    equalise(&sums)
        .into_iter()
        .map(|v| (v * 255.0).round() as u8)
        .collect()
}

/// How much of a cloud stands where the map reads `here`, at a cover of
/// 0..=1. The shader does the same.
#[cfg(test)]
pub fn footprint(here: f32, cover: f32) -> f32 {
    let threshold = 1.0 - cover;
    smooth(threshold + EDGE.0, threshold + EDGE.1, here)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_spreads_evenly_and_covers_what_is_asked() {
        let map = cloud_map();
        let texels = map.as_chunks::<2>().0;
        let below = |x: u8| texels.iter().filter(|t| t[0] < x).count() as f32 / texels.len() as f32;
        assert!((below(128) - 0.5).abs() < 0.02 && (below(64) - 0.25).abs() < 0.02);
    }
}
