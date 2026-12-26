//! Where clouds stand: a picture for the six faces of a cube about the planet,
//! made once from the sim's rain for the season.
//!
//! `approximate`: the sim has weather only where its villages are. The layer
//! is thick where a season rains much, and storms, bands and wisps are made up.

use std::f64::consts::TAU;

use bevy::math::DVec3;
use kepler_sim::planet::Planet;

use super::cube::sim;
use super::noise::{rough, smooth};

/// Texels along the side of each face, 3 km each.
pub const SIZE: usize = 512;

struct Storm {
    middle: DVec3,
    /// Radius as an angle.
    far: f64,
    /// Which way it winds: that of its half of the planet.
    spin: f64,
}

fn storms(seed: u64) -> Vec<Storm> {
    (0..13u64)
        .map(|k| {
            // Spread by the golden angle, in the belts where storms are born.
            let k = k + seed % 7;
            let turn = TAU * (k as f64 * 0.618_034 + (seed % 101) as f64 / 101.0);
            let north = if k.is_multiple_of(2) { 1.0 } else { -1.0 };
            let lat = north * (0.62 + 0.28 * ((k * 37 % 11) as f64 / 11.0));
            let (sin, cos) = turn.sin_cos();
            Storm {
                middle: DVec3::new(lat.cos() * cos, lat.cos() * sin, lat.sin()),
                far: 0.17 + 0.17 * ((k * 53 % 13) as f64 / 13.0),
                spin: north,
            }
        })
        .collect()
}

/// Cover and thickness, 0..=1, over a point of the planet.
fn at(planet: &Planet, storms: &[Storm], season: usize, seed: u64, p: DVec3) -> [f64; 2] {
    let around = planet.sphere.around(sim(p));
    let rain: f64 = around
        .iter()
        .map(|(c, share)| share * planet.rain[c.index()][season])
        .sum();
    // Millimetres a season: hardly any over deserts, hundreds where it pours.
    let wet = smooth(20.0, 420.0, rain);

    // Wind the air about the storms' middles before anything is drawn in it.
    let mut wound = p;
    let mut eye: f64 = 0.0;
    for storm in storms {
        let away = p.angle_between(storm.middle);
        if away >= storm.far {
            continue;
        }
        let near = 1.0 - away / storm.far;
        // No two wound alike, and none a clean spiral.
        let uneven = 1.0 + 0.9 * rough(p * 5.0, 3, 76);
        let turn = storm.spin * 2.8 * uneven * near * near;
        let middle = storm.middle;
        let (sin, cos) = turn.sin_cos();
        wound = wound * cos + middle.cross(wound) * sin + middle * middle.dot(wound) * (1.0 - cos);
        // Arms, seen in the unwound air.
        let east = DVec3::Z.cross(middle).normalize_or(DVec3::X);
        let north = middle.cross(east);
        let bearing = (p - middle).dot(north).atan2((p - middle).dot(east));
        let ragged = 4.5 * rough(p * 9.0, 5, 77);
        let arm = (2.0 * bearing - storm.spin * 6.0 * (away / storm.far) + ragged).cos();
        eye = eye.max(smooth(0.0, 0.8, near) * (0.65 + 0.35 * arm));
    }
    // Drawn out along the parallels, and pushed about.
    let push = |salt| rough(wound * 3.1, 4, salt);
    let warped = wound + DVec3::new(push(seed + 1), push(seed + 2), push(seed + 3)) * 0.17;
    let stretched = DVec3::new(warped.x, warped.y, warped.z * 2.1);
    let body = rough(stretched * 4.6, 6, seed + 10);
    let wisps = rough(stretched * 17.0, 5, seed + 20);
    let puffs = rough(warped * 70.0, 3, seed + 30);

    let lat = p.z.asin().abs();
    let belts = 0.16 * smooth(0.22, 0.0, lat) - 0.16 * smooth(0.28, 0.0, (lat - 0.42).abs())
        + 0.12 * smooth(0.45, 0.0, (lat - 0.95).abs());
    // Broad decks of cloud and clear skies between them.
    let decks = rough(warped * 2.3, 4, seed + 40);
    let weight = body * 0.8
        + decks * 0.55
        + wisps * 0.4
        + (wet - 0.45) * 0.55
        + belts
        + eye * (0.22 + 0.65 * body)
        - 0.14;
    let cover = smooth(-0.04, 0.66, weight) * (0.80 + 0.6 * puffs + 0.5 * wisps).clamp(0.0, 1.0);
    let thick = smooth(0.2, 0.85, weight + 0.3 * puffs);
    [cover, thick]
}

/// Direction of a texel as the graphics card reads a cube: in the picture's
/// frame, `u` and `v` from -1 to 1.
fn texel_dir(face: usize, u: f64, v: f64) -> DVec3 {
    let d = match face {
        0 => DVec3::new(1.0, -v, -u),
        1 => DVec3::new(-1.0, -v, u),
        2 => DVec3::new(u, 1.0, v),
        3 => DVec3::new(u, -1.0, -v),
        4 => DVec3::new(u, -v, 1.0),
        _ => DVec3::new(-u, -v, -1.0),
    };
    d.normalize()
}

/// Two bytes a texel, face after face.
pub fn bake(planet: &Planet, season: usize, size: usize) -> Vec<u8> {
    let seed = planet.seed % 10_000;
    let storms = storms(planet.seed);
    let mut out = Vec::with_capacity(6 * size * size * 2);
    for face in 0..6 {
        for row in 0..size {
            for column in 0..size {
                let at_ = |k: usize| (k as f64 + 0.5) / size as f64 * 2.0 - 1.0;
                let r = texel_dir(face, at_(column), at_(row));
                // The picture's frame back into the planet's.
                let p = DVec3::new(r.x, -r.z, r.y);
                let found = at(planet, &storms, season, seed, p);
                out.extend(found.map(|v| (v * 255.0 + 0.5) as u8));
            }
        }
    }
    out
}
