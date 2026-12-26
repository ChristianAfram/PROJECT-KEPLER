//! What the ground and the water look like from above. Decoration, fed by the
//! sim's cells: damp, trees, soil, warmth and height.

use bevy::math::DVec3;
use kepler_sim::planet::RADIUS_KM;

use super::cube::sim;
use super::dale::Round;
use super::noise::{gradient, rough, sloped, smooth};

/// The broad strokes of the dry ground's colour.
#[derive(Clone, Copy, Default)]
struct Tones {
    /// Where the pattern is read from: pushed about, so that the patches of
    /// colour are drawn out and folded.
    push: DVec3,
    /// Regions, hillsides, and where the earth is red.
    broad: f64,
    middle: f64,
    red: f64,
}

impl Tones {
    fn at(dir: DVec3, texel_km: f64) -> Self {
        let most = if nearness(texel_km) > 0.5 { 2 } else { 5 };
        let push = |salt| detail(dir, 70.0, most, texel_km, salt);
        let push = DVec3::new(push(61), push(62), push(63)) * (13.0 / RADIUS_KM);
        let p = (dir + push).normalize();
        Self {
            push,
            broad: detail(p, 110.0, 4, texel_km, 11),
            middle: detail(p, 22.0, 4, texel_km, 12),
            red: detail(p, 60.0, 5, texel_km, 14),
        }
    }

    fn towards(&self, other: &Self, t: f64) -> Self {
        let mix = |a: f64, b: f64| a + (b - a) * t;
        Self {
            push: self.push.lerp(other.push, t),
            broad: mix(self.broad, other.broad),
            middle: mix(self.middle, other.middle),
            red: mix(self.red, other.red),
        }
    }
}

/// Below this texel size, kilometres, the broad strokes are read between the
/// net's points too.
const READ_BELOW_KM: f64 = 0.6;

/// What the cells say about a point. It changes slowly, so a patch asks on a
/// coarse net and reads between.
#[derive(Clone, Copy, Default)]
pub struct Cells {
    /// Metres above the sea of the cells' own ground.
    height: f64,
    /// Of spring, summer, autumn and winter, degrees C, at that height.
    warmth: [f64; 4],
    damp: f64,
    wood: f64,
    soil: f64,
    steep: f64,
    /// Regions of sand, gravel and dune, -1..=1.
    sandy: f64,
    stony: f64,
    tones: Tones,
}

impl Cells {
    pub fn at(round: &Round, dir: DVec3, texel_km: f64) -> Self {
        let terrain = round.terrain;
        let planet = &terrain.planet;
        let around = planet.sphere.around(sim(bent(dir, texel_km)));
        // Eased shares: no crease along the lines between cells.
        // Near by, a cell under water says what the land beside it says, or every
        // shore is a wedge of dry sand shaped like the cells.
        let near = nearness(texel_km);
        let eased = around.map(|(c, s)| (c.index(), s * s * (3.0 - 2.0 * s) + 1e-9));
        let total: f64 = eased.iter().map(|a| a.1).sum();
        let mean = |of: &dyn Fn(usize) -> f64| -> f64 {
            eased.iter().map(|(i, s)| of(*i) * s).sum::<f64>() / total
        };
        let grown = |own: f64, told: f64| own + (told - own) * near;
        let told = &terrain.growth;
        Self {
            height: mean(&|i| planet.height[i].max(0.0)),
            warmth: [0, 1, 2, 3].map(|season| mean(&|i| planet.warmth[i][season])),
            damp: mean(&|i| grown(planet.damp[i].min(2.5), told[i].damp)),
            wood: round.wood(dir, mean(&|i| grown(planet.wood[i], told[i].wood))),
            soil: mean(&|i| grown(planet.soil[i], told[i].soil)),
            steep: mean(&|i| planet.steep[i]),
            sandy: detail(dir, 60.0, 3, texel_km, 71),
            stony: detail(dir, 45.0, 4, texel_km, 72),
            tones: if texel_km < READ_BELOW_KM {
                Tones::at(dir, texel_km)
            } else {
                Tones::default()
            },
        }
    }

    /// Between two, `t` of the way to the other.
    pub fn towards(&self, other: &Self, t: f64) -> Self {
        let mix = |a: f64, b: f64| a + (b - a) * t;
        Self {
            height: mix(self.height, other.height),
            warmth: [0, 1, 2, 3].map(|k| mix(self.warmth[k], other.warmth[k])),
            damp: mix(self.damp, other.damp),
            wood: mix(self.wood, other.wood),
            soil: mix(self.soil, other.soil),
            steep: mix(self.steep, other.steep),
            sandy: mix(self.sandy, other.sandy),
            stony: mix(self.stony, other.stony),
            tones: self.tones.towards(&other.tones, t),
        }
    }
}

impl Cells {
    /// How much of the ground is a sea of sand: dry, sandy and flat.
    fn dunes(&self) -> f64 {
        let dry = smooth(0.16, 0.07, self.damp);
        dry * smooth(0.02, 0.22, self.sandy) * smooth(9.0, 3.0, self.steep)
    }

    /// What the fragment shader draws hills and dunes from, each 0..=1: how
    /// hilly, how much of a sand sea, how damp and how rocky.
    pub fn traits(&self) -> [f64; 4] {
        let hills = 0.10
            + 0.55 * smooth(1.0, 34.0, self.steep)
            + 0.35 * smooth(500.0, 3_000.0, self.height);
        [
            hills,
            self.dunes(),
            self.damp / 2.5,
            smooth(8.0, 60.0, self.steep),
        ]
    }
}

/// One texel of dry or wet ground.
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
    pub sandy: f64,
    pub stony: f64,
    tones: Tones,
    /// Ridges and gullies finer than the cells, -1..=1: for colour alone.
    pub ridges: f64,
    /// Metres the shading adds to the ground: eroded hills, dunes, canopy.
    pub raised: f64,
    /// 0 in a hollow, 1 on a crest; 0.5 where nothing is known.
    pub exposed: f64,
    /// How much of the finer drawing this texel can show.
    pub near: f64,
    /// Sharp crests of dunes, 0..=1.
    pub dune: f64,
    /// A dry river bed, 0..=1.
    pub bed: f64,
    pub texel_km: f64,
}

/// How much of what is drawn for the middle heights a texel of this size
/// takes: none from orbit.
pub fn nearness(texel_km: f64) -> f64 {
    smooth(1.3, 0.6, texel_km)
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

/// Sharp ridges with gullies between them, for the views from far off.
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

/// Hills as water leaves them: creased noise whose finer waves die where the
/// slope is already steep, so that ridges are sharp and floors smooth. The
/// height, 0..=1, and how much of a crest the point is.
fn eroded(p: DVec3, texel_km: f64) -> (f64, f64) {
    // A gentle push only: a strong one draws everything out into streaks.
    let push = |salt| detail(p, 30.0, 2, texel_km, salt);
    let q = p * RADIUS_KM + DVec3::new(push(41), push(42), push(43)) * 3.0;
    let (mut sum, mut all, mut weight, mut wave) = (0.0, 0.0, 1.0, 17.0);
    let (mut crest, mut crests) = (0.0, 0.0);
    let mut lean = DVec3::ZERO;
    for octave in 0..8u64 {
        let shown = smooth(2.0, 3.5, wave / texel_km);
        if shown <= 0.0 {
            break;
        }
        let (n, slope) = sloped(q / wave + DVec3::splat(0.37 * octave as f64), 80 + octave);
        let soft = (n * n + 0.004).sqrt();
        let ridge = (1.0 - 1.35 * soft).max(0.0);
        lean -= (slope - p * slope.dot(p)) * (n / soft) * 0.5;
        sum += weight * shown * ridge * ridge / (1.0 + 0.45 * lean.length_squared());
        all += weight;
        if octave < 4 {
            crest += weight * ridge;
            crests += weight;
        }
        weight *= 0.52;
        wave *= 0.48;
    }
    if all <= 0.0 {
        return (0.35, 0.5);
    }
    let crest = smooth(0.45, 0.85, crest / crests);
    (sum / all * 1.3, crest)
}

/// Bends a direction, so that what follows the cells has no straight edges.
fn bent(p: DVec3, texel_km: f64) -> DVec3 {
    let most = if nearness(texel_km) > 0.5 { 3 } else { 5 };
    let push = |salt| detail(p, 45.0, most, texel_km, salt);
    (p + DVec3::new(push(1), push(2), push(3)) * (13.0 / RADIUS_KM)).normalize()
}

impl Land {
    /// The land at a point of the net, whose points stand two texels apart.
    pub fn at(cells: &Cells, dir: DVec3, surface_m: f64, texel_km: f64) -> Self {
        let near = nearness(texel_km);
        // No wave shorter than the net can carry.
        let finest = 1.7 * texel_km;
        let above = surface_m.max(0.0) - cells.height;
        // Hills stand where the sim says the land is high or steep, and
        // nowhere on the plains.
        let strength = (1_100.0 * smooth(3.0, 26.0, cells.steep)
            + 600.0 * smooth(700.0, 3_200.0, cells.height))
        .min(1_400.0);
        let far = if near < 1.0 {
            ridges(dir, texel_km)
        } else {
            0.0
        };
        let relief_far = (100.0 + 34.0 * cells.steep).min(1_600.0);
        let (mut hill, mut crest) = (0.35, 0.5);
        if near > 0.0 && strength > 20.0 {
            (hill, crest) = eroded(dir, finest);
        }
        let mountains = strength / 1_400.0;
        let exposed = 0.5 + near * (crest - 0.5) * smooth(0.02, 0.25, mountains);

        // Dunes: long sharp crests across a steady wind, on flat dry sand.
        let dry = smooth(0.16, 0.07, cells.damp);
        let field = cells.dunes();
        let shown = near * smooth(0.6, 0.3, texel_km) * field;
        let mut dune = 0.0;
        if shown > 0.01 {
            let at = dir * RADIUS_KM;
            let along = at.dot(DVec3::new(0.71, -0.33, 0.62));
            let wander = 1.6 * detail(dir, 9.0, 2, finest, 73);
            let phase = along / 2.6 + wander;
            dune = (1.0 - (std::f64::consts::PI * phase).sin().abs()) * shown;
        }
        // Where water ran once: winding threads that join and part.
        let mut bed = 0.0;
        if near > 0.0 && dry > 0.0 {
            // Stretches, not loops: each thread shows only here and there.
            let line = |wave: f64, width: f64, salt: u64| {
                let n = detail(dir, wave, 5, finest, salt).abs();
                let stretch = detail(dir, 0.7 * wave, 2, finest, salt + 9);
                smooth(width + texel_km / wave, width * 0.3, n) * smooth(-0.05, 0.3, stretch)
            };
            bed = line(34.0, 0.014, 74).max(0.6 * line(11.0, 0.012, 75)) * dry * near;
        }

        let worn = far + (hill - 0.45) * 1.7 * near;
        let relief_m = relief_far + (strength - relief_far) * near;
        let colder =
            0.0058 * (above + (far * relief_far * (1.0 - near)) + (hill - 0.4) * strength * near);
        let warmth = cells.warmth.map(|t| t - colder);
        Self {
            dir,
            height: surface_m,
            warmth,
            mean: warmth.iter().sum::<f64>() / 4.0,
            hottest: warmth.into_iter().fold(f64::MIN, f64::max),
            damp: cells.damp,
            wood: cells.wood,
            soil: cells.soil,
            sandy: cells.sandy,
            stony: cells.stony,
            tones: cells.tones,
            ridges: worn,
            raised: far * relief_m * (1.0 - near) + 1.8 * hill * strength * near + 110.0 * dune,
            exposed,
            near,
            dune,
            bed,
            texel_km,
        }
    }

    /// The land without anything drawn on it: the shader does that near by.
    pub fn plain(cells: &Cells, dir: DVec3, surface_m: f64, texel_km: f64) -> Self {
        let colder = 0.0058 * (surface_m.max(0.0) - cells.height);
        let warmth = cells.warmth.map(|t| t - colder);
        Self {
            dir,
            height: surface_m,
            warmth,
            mean: warmth.iter().sum::<f64>() / 4.0,
            hottest: warmth.into_iter().fold(f64::MIN, f64::max),
            damp: cells.damp,
            wood: cells.wood,
            soil: cells.soil,
            sandy: cells.sandy,
            stony: cells.stony,
            tones: cells.tones,
            ridges: 0.0,
            raised: 0.0,
            exposed: 0.5,
            near: 1.0,
            dune: 0.0,
            bed: 0.0,
            texel_km,
        }
    }

    /// Half way between two points of the net.
    pub fn between(&self, other: &Self, dir: DVec3, surface_m: f64) -> Self {
        let half = |a: f64, b: f64| (a + b) / 2.0;
        Self {
            dir,
            height: surface_m,
            warmth: [0, 1, 2, 3].map(|k| half(self.warmth[k], other.warmth[k])),
            mean: half(self.mean, other.mean),
            hottest: half(self.hottest, other.hottest),
            damp: half(self.damp, other.damp),
            wood: half(self.wood, other.wood),
            soil: half(self.soil, other.soil),
            sandy: half(self.sandy, other.sandy),
            stony: half(self.stony, other.stony),
            tones: self.tones.towards(&other.tones, 0.5),
            ridges: half(self.ridges, other.ridges),
            raised: half(self.raised, other.raised),
            exposed: half(self.exposed, other.exposed),
            near: self.near,
            dune: half(self.dune, other.dune),
            bed: half(self.bed, other.bed),
            texel_km: self.texel_km,
        }
    }
}

fn rgb(r: f64, g: f64, b: f64) -> DVec3 {
    DVec3::new(r, g, b)
}

/// The ground with nothing standing on it.
struct Turf {
    /// Linear.
    colour: DVec3,
    /// Where the patterns are read from, and those that others share.
    p: DVec3,
    broad: f64,
    middle: f64,
    fine: f64,
    /// How much a river near by waters it.
    banks: f64,
}

fn turf(land: &Land, banks: f64) -> Turf {
    let t = land.texel_km;
    let near = land.near;
    let tones = if t < READ_BELOW_KM {
        land.tones
    } else {
        Tones::at(land.dir, t)
    };
    let Tones {
        push,
        broad,
        middle,
        red: reddening,
    } = tones;
    let p = (land.dir + push).normalize();
    let fine = detail(p, 5.0, 4, t, 13);
    let ragged = 1.0 + 1.1 * middle + 0.9 * fine;
    let mut banks = (banks * ragged).clamp(0.0, 1.0);
    if banks > 0.0 && near > 0.0 {
        // The green beside a river is here broad, there hardly anything.
        let uneven = 1.7 * detail(p, 9.0, 4, t, 21);
        let shaped = smooth(0.12, 0.75, banks * (1.0 + 1.3 * uneven));
        banks += (shaped - banks) * near;
    }
    let damp = land.damp * (1.0 + 0.45 * broad + 0.3 * middle) + 0.9 * banks;

    // Bare earth and rock under everything: pale sand, ochre, red, grey.
    let sand = rgb(0.32, 0.205, 0.100);
    let ochre = rgb(0.24, 0.132, 0.058);
    let red = rgb(0.24, 0.105, 0.048);
    let stony = rgb(0.13, 0.095, 0.068);
    let mut desert = sand.lerp(ochre, smooth(-0.25, 0.35, broad + 0.4 * middle));
    desert = desert.lerp(red, 0.75 * smooth(0.12, 0.5, reddening));
    desert = desert.lerp(stony, 0.85 * smooth(0.08, 0.42, detail(p, 35.0, 5, t, 15)));
    // Gravel plains, darker and speckled.
    let gravel = near * smooth(0.05, 0.2, land.stony);
    if gravel > 0.0 {
        let grit = 1.0 + 0.5 * detail(p, 1.1, 3, t, 16);
        desert = desert.lerp(rgb(0.15, 0.105, 0.068) * grit, 0.8 * gravel);
    }
    // Sand sea: warm crests, shaded troughs.
    let sea = near * smooth(0.02, 0.22, land.sandy);
    desert = desert.lerp(rgb(0.37, 0.215, 0.085), 0.7 * sea);
    desert *= 1.0 + 0.3 * land.dune - 0.08 * sea;
    // Dry river beds, pale silt with a darker edge.
    let edge = 4.0 * land.bed * (1.0 - land.bed);
    desert = desert.lerp(rgb(0.30, 0.22, 0.13), 0.5 * land.bed);
    desert *= 1.0 - 0.22 * edge;

    let steppe = rgb(0.20, 0.155, 0.075).lerp(rgb(0.13, 0.12, 0.05), smooth(-0.3, 0.3, middle));
    let grass = rgb(0.075, 0.105, 0.030).lerp(rgb(0.135, 0.135, 0.050), smooth(-0.25, 0.3, fine));
    let lush = rgb(0.040, 0.085, 0.022);
    let mut colour = desert.lerp(steppe, smooth(0.10, 0.33, damp));
    colour = colour.lerp(grass, smooth(0.34, 0.70, damp));
    colour = colour.lerp(lush, smooth(0.9, 1.5, damp) * smooth(8.0, 20.0, land.mean));

    // Cold ground: moss, sedge and stones.
    let tundra = rgb(0.105, 0.090, 0.058).lerp(rgb(0.068, 0.072, 0.040), smooth(-0.2, 0.3, fine));
    colour = colour.lerp(tundra, smooth(12.0, 7.5, land.hottest + 2.0 * middle));
    Turf {
        colour,
        p,
        broad,
        middle,
        fine,
        banks,
    }
}

/// Linear colour of the open ground as the shader wants it, and how much it
/// bears wood, about -1..=1: there is wood where this is above 0. The shader
/// frays its edges with waves shorter than half a kilometre.
pub fn open(land: &Land, banks: f64) -> (DVec3, f64) {
    let Turf {
        colour,
        p,
        middle,
        fine,
        banks,
        ..
    } = turf(land, 0.75 * banks);
    let patch = land.wood + 1.1 * middle + 0.7 * fine - 0.57 + 0.35 * banks;
    let patch = patch + 0.8 * detail(p, 2.4, 3, land.texel_km, 22);
    // Where no tree grows at all no wave may bring one.
    let ragged = (1.0 + 1.3 * middle + 0.9 * fine).max(0.0);
    let most = (14.0 * land.wood * ragged).max(2.6 * banks) - 0.85;
    (colour, patch.min(most).clamp(-1.0, 1.0))
}

/// Linear colour of dry ground without snow, and how much of it is wood.
/// `steep` is rise over run, `banks` how much a river near by waters it.
pub fn ground(land: &Land, steep: f64, banks: f64) -> (DVec3, f64) {
    let t = land.texel_km;
    let near = land.near;
    let Turf {
        mut colour,
        p,
        broad,
        middle,
        fine,
        banks,
    } = turf(land, banks);

    // Woods in patches, the more the sim's share of trees.
    let mut patch = land.wood + 1.1 * middle + 0.7 * fine - 0.5 + 0.35 * banks;
    let mut clearing = 0.0;
    if near > 0.0 {
        // A broken edge, with clearings inside and copses outside.
        patch += near * 0.8 * detail(p, 2.4, 4, t, 22);
        clearing = near * smooth(0.22, 0.36, detail(p, 1.8, 3, t, 23));
    }
    let edge = 0.13 - 0.09 * near;
    let cover = smooth(0.07 - edge, 0.07 + edge, patch)
        * smooth(0.02, 0.2, land.wood.max(banks * 0.4))
        * (1.0 - 0.85 * clearing);
    let conifer = rgb(0.012, 0.028, 0.017);
    let broadleaf = rgb(0.024, 0.052, 0.013);
    let jungle = rgb(0.010, 0.038, 0.012);
    let mut trees = conifer.lerp(broadleaf, smooth(3.0, 9.0, land.mean + 3.0 * broad));
    trees = trees.lerp(jungle, smooth(19.0, 24.0, land.mean));
    trees *= 1.0 + 0.35 * detail(p, 2.0, 3, t, 18) + near * 0.7 * detail(p, 0.6, 3, t, 24);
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
    // Rock in beds along the slope.
    let strata = 1.0 + near * 0.35 * detail(p, 1.4, 3, t, 25);
    colour = colour.lerp(rock * strata, bare * 0.9);

    // Gullies lie darker than the ridges beside them.
    let worn = 1.0 + 0.26 * land.ridges.clamp(-0.8, 0.8);
    let grain = 1.0 + 0.13 * fine + 0.08 * detail(p, 1.2, 3, t, 20);
    (colour * worn * grain, cover)
}

/// What lies between water and land: sand, or rock where it is steep.
pub fn shore(land: &Land, steep: f64) -> DVec3 {
    let t = land.texel_km;
    let grain = 1.0 + 0.2 * detail(land.dir, 1.5, 3, t, 26);
    let sand = rgb(0.36, 0.29, 0.18).lerp(rgb(0.22, 0.19, 0.14), smooth(8.0, -4.0, land.mean));
    sand.lerp(rgb(0.19, 0.16, 0.125), smooth(0.06, 0.2, steep)) * grain
}

/// Linear colour of water over so many metres of bed.
pub fn water(depth_m: f64, off_km: f64, p: DVec3, texel_km: f64) -> DVec3 {
    let swirl = detail(p, 90.0, 5, texel_km, 30);
    let deep = rgb(0.0030, 0.0105, 0.034).lerp(rgb(0.0045, 0.019, 0.047), smooth(-0.3, 0.4, swirl));
    let shelf = rgb(0.006, 0.040, 0.072);
    let shallow = rgb(0.028, 0.135, 0.135);
    let depth = depth_m * (1.0 + 0.6 * swirl);
    let colour = deep.lerp(shelf, (-depth / 260.0).exp());
    let colour = colour.lerp(shallow, (-depth / 22.0).exp());
    // The last few hundred metres pale towards the land.
    let width = 0.25 + 0.3 * swirl.max(0.0);
    let fade = (-off_km / width).exp() * nearness(texel_km);
    colour.lerp(shallow * 1.25, 0.8 * fade)
}

/// Linear colour of a river or lake from far above.
pub fn river(land: &Land) -> DVec3 {
    let muddy = smooth(0.6, 0.15, land.damp) * smooth(5.0, 18.0, land.mean);
    rgb(0.008, 0.030, 0.050).lerp(rgb(0.050, 0.055, 0.035), muddy * 0.7)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kepler_sim::planet::{CellId, Planet};

    use super::super::data::Terrain;
    use super::*;

    /// Walks from the middle of one triangle of cells to that of the next, over
    /// the side they share: how many there are on which dampness or wood changes
    /// at all, on how many of them most of it changes within one kilometre, and
    /// the largest share that does.
    fn edges(terrain: &Terrain, texel_km: f64) -> (usize, usize, f64) {
        let planet = &terrain.planet;
        let sphere = &planet.sphere;
        let centre = |c: CellId| DVec3::from(sphere.centre(c));
        let sea = |c: &CellId| planet.sea[c.index()];
        let (mut walks, mut sharp, mut worst) = (0, 0, 0.0_f64);
        for a in sphere.cells().filter(|c| sea(c)) {
            let ring = sphere.neighbours(a);
            for (k, &b) in ring.iter().enumerate() {
                let sides = [ring.len() - 1, 1].map(|off| ring[(k + off) % ring.len()]);
                // Two cells of the sea with land on a side, each pair once.
                if !sea(&b) || b < a || sides.iter().all(sea) {
                    continue;
                }
                let [from, to] = sides.map(|c| (centre(a) + centre(b) + centre(c)).normalize());
                let steps = (from.distance(to) * RADIUS_KM).ceil() as usize;
                let seen: Vec<Cells> = (0..=steps)
                    .map(|s| from.lerp(to, s as f64 / steps as f64).normalize())
                    .map(|d| Cells::at(&Round::new(terrain, Vec::new()), d, texel_km))
                    .collect();
                for of in [|c: &Cells| c.damp, |c: &Cells| c.wood] {
                    let low = seen.iter().map(of).fold(f64::MAX, f64::min);
                    let high = seen.iter().map(of).fold(f64::MIN, f64::max);
                    if high - low < 0.1 {
                        continue;
                    }
                    let step = |pair: &[Cells]| (of(&pair[0]) - of(&pair[1])).abs();
                    let most = seen.windows(2).map(step).fold(0.0, f64::max) / (high - low);
                    walks += 1;
                    sharp += usize::from(most > 0.6);
                    worst = worst.max(most);
                }
            }
        }
        (walks, sharp, worst)
    }

    /// Triangles of cells that all lie under water still hold land. Were it to
    /// look as those cells do, it would end at the triangle's straight sides.
    #[test]
    fn no_straight_edge_runs_between_two_cells_of_the_sea() {
        let terrain = Terrain::new(Arc::new(Planet::new(7)));
        for texel_km in [0.024, 0.1, 0.38] {
            let (walks, sharp, worst) = edges(&terrain, texel_km);
            println!("texel {texel_km} km: {sharp} sharp edges of {walks}, the worst {worst:.2}");
            assert!(walks > 300, "{walks}");
            assert_eq!(sharp, 0, "{worst:.2} of a change lies within one kilometre");
        }
    }
}
