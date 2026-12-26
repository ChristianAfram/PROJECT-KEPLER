//! What the ground and the water look like from above. Decoration, fed by the
//! sim's cells: damp, trees, soil, warmth and height.

use bevy::math::DVec3;
use kepler_sim::planet::RADIUS_KM;

use super::cube::sim;
use super::data::Terrain;
use super::noise::{gradient, rough, smooth};

/// What the cells say about a point, mixed so that no cell shows.
pub struct Land {
    pub dir: DVec3,
    /// Metres above the sea.
    pub height: f64,
    /// Of spring, summer, autumn and winter, degrees C, at this height.
    pub warmth: [f64; 4],
    pub mean: f64,
    pub hottest: f64,
    pub damp: f64,
    pub wood: f64,
    pub soil: f64,
    /// Ridges and gullies finer than the cells, -1..=1: for shading alone.
    pub ridges: f64,
    /// How high they stand in the shading, metres.
    pub relief_m: f64,
    pub texel_km: f64,
}

/// Noise whose finest waves are still two texels long; `first` is the longest
/// wave in kilometres.
fn detail(p: DVec3, first_km: f64, most: u32, texel_km: f64, salt: u64) -> f64 {
    let mut octaves = 0;
    let mut wave = first_km;
    while octaves < most && wave > 2.0 * texel_km {
        octaves += 1;
        wave /= 2.03;
    }
    if octaves == 0 {
        return 0.0;
    }
    rough(p * (RADIUS_KM / first_km), octaves, salt)
}

/// Sharp ridges with gullies between them, branching as they get finer: the
/// look of ground that water has worked.
fn ridges(p: DVec3, texel_km: f64) -> f64 {
    let push = |salt| detail(p, 26.0, 3, texel_km, salt);
    let q = p + DVec3::new(push(41), push(42), push(43)) * (7.0 / RADIUS_KM);
    let (mut sum, mut weight, mut wave, mut held) = (0.0, 0.55, 24.0, 1.0);
    for octave in 0..7u64 {
        if wave < 2.5 * texel_km {
            break;
        }
        let crest = 1.0 - 2.0 * gradient(q * (RADIUS_KM / wave), 50 + octave).abs();
        // The finer ones gather on the ridges and leave the floors smooth.
        sum += weight * held * crest;
        held = (0.55 + 0.6 * crest).clamp(0.15, 1.0);
        weight *= 0.58;
        wave *= 0.47;
    }
    sum
}

/// Bends a direction, so that what follows the cells has no straight edges.
fn bent(p: DVec3, texel_km: f64) -> DVec3 {
    let push = |salt| detail(p, 45.0, 5, texel_km, salt);
    (p + DVec3::new(push(1), push(2), push(3)) * (13.0 / RADIUS_KM)).normalize()
}

impl Land {
    pub fn at(terrain: &Terrain, dir: DVec3, surface_m: f64, texel_km: f64) -> Self {
        let planet = &terrain.planet;
        let around = planet.sphere.around(sim(bent(dir, texel_km)));
        // Eased shares: no crease along the lines between cells.
        let eased = around.map(|(c, s)| (c.index(), s * s * (3.0 - 2.0 * s)));
        let total: f64 = eased.iter().map(|a| a.1).sum();
        let mean = |of: &dyn Fn(usize) -> f64| -> f64 {
            eased.iter().map(|(i, s)| of(*i) * s).sum::<f64>() / total
        };
        let cells_height = mean(&|i| planet.height[i].max(0.0));
        // The ridges stand colder than the valleys, so the snow finds them.
        let relief_m = (100.0 + 34.0 * mean(&|i| planet.steep[i])).min(1_600.0);
        let worn = ridges(dir, texel_km);
        let colder = 0.0058 * (surface_m.max(0.0) + worn * relief_m - cells_height);
        let warmth = [0, 1, 2, 3].map(|season| mean(&|i| planet.warmth[i][season]) - colder);
        Self {
            dir,
            height: surface_m,
            warmth,
            mean: warmth.iter().sum::<f64>() / 4.0,
            hottest: warmth.into_iter().fold(f64::MIN, f64::max),
            damp: mean(&|i| planet.damp[i].min(2.5)),
            wood: mean(&|i| planet.wood[i]),
            soil: mean(&|i| planet.soil[i]),
            ridges: worn,
            relief_m,
            texel_km,
        }
    }
}

fn rgb(r: f64, g: f64, b: f64) -> DVec3 {
    DVec3::new(r, g, b)
}

/// Linear colour of dry ground without snow. `steep` is rise over run, `banks`
/// how much a river near by waters the ground.
pub fn ground(land: &Land, steep: f64, banks: f64) -> DVec3 {
    let t = land.texel_km;
    // Pushed about, so that the patches of colour are drawn out and folded.
    let push = |salt| detail(land.dir, 70.0, 5, t, salt);
    let p = (land.dir + DVec3::new(push(61), push(62), push(63)) * (13.0 / RADIUS_KM)).normalize();
    // Three sizes of variation: regions, hillsides, copses.
    let broad = detail(p, 110.0, 4, t, 11);
    let middle = detail(p, 22.0, 4, t, 12);
    let fine = detail(p, 5.0, 4, t, 13);
    let ragged = 1.0 + 1.1 * middle + 0.9 * fine;
    let banks = (banks * ragged).clamp(0.0, 1.0);
    let damp = land.damp * (1.0 + 0.45 * broad + 0.3 * middle) + 0.9 * banks;

    // Bare earth and rock under everything: pale sand, ochre, red, grey.
    let sand = rgb(0.32, 0.205, 0.100);
    let ochre = rgb(0.24, 0.132, 0.058);
    let red = rgb(0.24, 0.105, 0.048);
    let stony = rgb(0.13, 0.095, 0.068);
    let mut desert = sand.lerp(ochre, smooth(-0.25, 0.35, broad + 0.4 * middle));
    desert = desert.lerp(red, 0.75 * smooth(0.12, 0.5, detail(p, 60.0, 5, t, 14)));
    desert = desert.lerp(stony, 0.85 * smooth(0.08, 0.42, detail(p, 35.0, 5, t, 15)));
    // Dry water courses, dark threads through the sand.
    let gullies = 1.0 - detail(p, 14.0, 4, t, 16).abs() * 5.0;
    desert *= 1.0 - 0.22 * gullies.max(0.0);
    // Dunes in long pale streaks.
    let dunes = (detail(p, 2.2, 3, t, 17) * 3.0).clamp(-1.0, 1.0);
    desert *= 1.0 + 0.07 * dunes * smooth(0.0, 0.3, broad);

    let steppe = rgb(0.20, 0.155, 0.075).lerp(rgb(0.13, 0.12, 0.05), smooth(-0.3, 0.3, middle));
    let grass = rgb(0.075, 0.105, 0.030).lerp(rgb(0.135, 0.135, 0.050), smooth(-0.25, 0.3, fine));
    let lush = rgb(0.040, 0.085, 0.022);
    let mut colour = desert.lerp(steppe, smooth(0.10, 0.33, damp));
    colour = colour.lerp(grass, smooth(0.34, 0.70, damp));
    colour = colour.lerp(lush, smooth(0.9, 1.5, damp) * smooth(8.0, 20.0, land.mean));

    // Cold ground: moss, sedge and stones.
    let tundra = rgb(0.105, 0.090, 0.058).lerp(rgb(0.068, 0.072, 0.040), smooth(-0.2, 0.3, fine));
    colour = colour.lerp(tundra, smooth(12.0, 7.5, land.hottest + 2.0 * middle));

    // Woods in patches, the more the sim's share of trees.
    let patch = land.wood + 1.1 * middle + 0.7 * fine - 0.5 + 0.35 * banks;
    let cover = smooth(-0.06, 0.20, patch) * smooth(0.02, 0.2, land.wood.max(banks * 0.4));
    let conifer = rgb(0.012, 0.028, 0.017);
    let broadleaf = rgb(0.024, 0.052, 0.013);
    let jungle = rgb(0.010, 0.038, 0.012);
    let mut trees = conifer.lerp(broadleaf, smooth(3.0, 9.0, land.mean + 3.0 * broad));
    trees = trees.lerp(jungle, smooth(19.0, 24.0, land.mean));
    trees *= 1.0 + 0.35 * detail(p, 2.0, 3, t, 18);
    colour = colour.lerp(trees, cover * 0.95);

    // Fields of good soil where it is open: a faint patchwork.
    let farm = smooth(0.45, 0.8, land.soil) * (1.0 - cover);
    let plots = gradient(p * (RADIUS_KM / 3.0), 19);
    if t < 1.0 {
        colour *= 1.0 + 0.25 * farm * plots;
    }

    // Steep and high ground shows its rock.
    let rock = rgb(0.115, 0.098, 0.082).lerp(rgb(0.19, 0.16, 0.125), smooth(-0.2, 0.3, fine));
    let bare = smooth(0.09, 0.24, steep + 0.05 * middle).max(smooth(
        2_300.0,
        3_600.0,
        land.height + 700.0 * middle,
    ));
    colour = colour.lerp(rock, bare * 0.9);

    // A pale strand where low ground meets water.
    let strand =
        smooth(14.0, 2.0, land.height) * smooth(1.2, 0.2, t) * smooth(-2.0, 6.0, land.mean);
    colour = colour.lerp(rgb(0.34, 0.27, 0.17), strand * 0.75);
    // Gullies lie darker than the ridges beside them.
    let worn = 1.0 + 0.26 * land.ridges.clamp(-0.8, 0.8);
    colour * worn * (1.0 + 0.13 * fine + 0.08 * detail(p, 1.2, 3, t, 20))
}

/// Linear colour of water over so many metres of bed.
pub fn water(depth_m: f64, p: DVec3, texel_km: f64) -> DVec3 {
    let swirl = detail(p, 90.0, 5, texel_km, 30);
    let deep = rgb(0.0030, 0.0105, 0.034).lerp(rgb(0.0045, 0.019, 0.047), smooth(-0.3, 0.4, swirl));
    let shelf = rgb(0.006, 0.040, 0.072);
    let shallow = rgb(0.028, 0.135, 0.135);
    let depth = depth_m * (1.0 + 0.6 * swirl);
    let colour = deep.lerp(shelf, (-depth / 260.0).exp());
    colour.lerp(shallow, (-depth / 22.0).exp())
}

/// Linear colour of a river or lake from far above.
pub fn river(land: &Land) -> DVec3 {
    let muddy = smooth(0.6, 0.15, land.damp) * smooth(5.0, 18.0, land.mean);
    rgb(0.008, 0.030, 0.050).lerp(rgb(0.050, 0.055, 0.035), muddy * 0.7)
}
