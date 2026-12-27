//! The shape of the valley, a pure function of the seed.
//!
//! The land is laid out in a rotated frame: `u` runs downstream, `v` across.
//! A broad floor follows a wandering axis, ranges rise on both sides of it, and
//! the river meanders about the axis. The river bed depends on `u` alone and is
//! flat for more than a cell diagonal either side of the centre line, so the
//! interpolated height along the river only ever falls. The village stands on
//! the floor beside the river, with its fields around it.
//!
//! The same layout serves every homeland. Its `Profile::terrain` says how high the
//! hills are, how rough the floor, how wide the water, and what covers the
//! ground: scattered woods, closed forest with clearings, bare fells, or a green
//! strip along the river through dunes and rock.

use std::f64::consts::TAU;
use std::sync::{Mutex, PoisonError};

use noise::permutationtable::{NoiseHasher, PermutationTable};

use crate::dice::Dice;
use crate::gods::{Feeling, God};
use crate::homeland::{Homeland, Terrain};
use crate::works::WorkKind;

pub const SIZE_M: f32 = 64_000.0;
/// Height samples per side; cells are 250 m.
pub const GRID: usize = 257;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    Water,
    Farmland,
    Meadow,
    Forest,
    /// Bare ground: rock, and in the desert the dunes too.
    Rock,
}

/// A rectangular field. Positions are metres from the south-west corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    pub centre: [f32; 2],
    /// Full width and length, metres.
    pub size: [f32; 2],
    /// Radians, counter-clockwise.
    pub angle: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Valley {
    pub seed: u64,
    pub homeland: Homeland,
    /// Metres above sea level, `GRID * GRID`, row by row from the south.
    pub heights: Vec<f32>,
    /// Same layout as `heights`.
    pub cover: Vec<Cover>,
    /// River centre line from source to mouth.
    pub river: Vec<[f32; 2]>,
    pub square: [f32; 2],
    /// One position per home plot, best plots first.
    pub homes: Vec<[f32; 2]>,
    pub workshops: Vec<[f32; 2]>,
    /// Where woodcutters work.
    pub forest_sites: Vec<[f32; 2]>,
    pub fields: Vec<Field>,
    /// Where works stand or could: for every kind in the order of
    /// `WorkKind::ALL`, as many as it can have. See [`Valley::site`].
    pub sites: Vec<[f32; 2]>,
    /// The fields that clearings would add, one for each. Their sites are the
    /// centres.
    pub clearings: Vec<Field>,
    /// Where shrines stand or could, one for each god and feeling. See
    /// [`Valley::shrine`].
    pub shrines: Vec<[f32; 2]>,
}

/// Metres between height samples.
const CELL_M: f32 = SIZE_M / (GRID - 1) as f32;
const HALF_M: f64 = SIZE_M as f64 / 2.0;

/// The river is followed this far up and down `u` from the map centre, metres.
const REACH_M: f64 = 46_000.0;
/// Spacing of river points along `u`, metres.
const RIVER_STEP_M: f64 = 120.0;
/// Half-width of the flat river bed, metres. Must exceed a cell diagonal (354 m).
const BED_HALF_M: f64 = 360.0;
/// Distance from the river at which the banks reach full height, metres.
const BANK_TOP_M: f64 = 620.0;
/// Height of the banks above the bed, metres.
const BANK_M: f64 = 6.0;
/// River distances are not resolved beyond this, metres.
const RIVER_FAR_M: f64 = 1_500.0;

/// Fall of the river bed across the followed reach, metres.
const BED_DROP_M: (f64, f64) = (220.0, 380.0);
/// Height of the bed at the downstream end of the reach, metres above sea.
const MOUTH_M: (f64, f64) = (120.0, 340.0);
/// Distance from the foot of the hills to the crest, metres.
const FLANK_M: f64 = 15_000.0;

/// Gradient above which nothing but rock holds.
const ROCK_SLOPE: f32 = 0.55;
/// Metres by which the edges of woods and rock are ragged, for a grain of one.
const RAGGED_M: f64 = 90.0;
/// And more than that ever comes to: noise lies within one and [`fbm`] within 1.6.
const RAGGED_MOST_M: f32 = 150.0;

const HOMES: usize = 120;
/// Closest two houses or workshops may stand, metres.
const HOME_GAP_M: f32 = 22.0;
const HOME_REACH_M: f32 = 440.0;
/// Homes keep at least this far from the river, metres.
const HOME_RIVER_M: f32 = 480.0;
/// Distance from river to village square, metres.
const SQUARE_RIVER_M: f64 = 700.0;

/// Gradient below which land counts as gentle.
const GENTLE_SLOPE: f32 = 0.01;
/// Radius searched for gentle land, metres.
const ARABLE_REACH_M: f32 = 2_500.0;
/// Fields keep this far from the water, metres.
const FIELD_BANK_M: f32 = 50.0;
/// Width of the hedge or track between fields, metres.
const HEDGE_M: f32 = 14.0;
/// Works in the village stand at least this far from the square, and from
/// houses, workshops and each other. Metres.
const SITE_FROM_M: f32 = 72.0;
const SITE_GAP_M: f32 = 33.0;
/// Works at the river stand this far from the middle of it, metres. The water
/// itself is far narrower than `Cover::Water`, which is its whole bed.
const SITE_BANK_M: f32 = 50.0;
/// River points between the mill and where the channel leaves the river.
const INTAKE_STEPS: usize = 2;

impl Valley {
    /// The homeland that all this began with.
    pub fn generate(seed: u64) -> Self {
        Self::generate_in(Homeland::Valley, seed)
    }

    pub fn generate_in(homeland: Homeland, seed: u64) -> Self {
        let mut valley = Self::laid_out(homeland, seed, 1);
        // Last, with dice of their own: nothing above depends on them (gate L4).
        valley.clearings = place_clearings(seed, &valley);
        valley.sites = place_sites(seed, &valley);
        valley.shrines = place_shrines(seed, &valley);
        valley
    }

    /// The land of such a valley, for those who need to know no more of it. How many
    /// threads survey it never matters.
    pub(crate) fn land_in(homeland: Homeland, seed: u64, threads: usize) -> crate::world::Land {
        Self::laid_out(homeland, seed, threads).land()
    }

    /// All but the places where something may be built or cleared one day.
    fn laid_out(homeland: Homeland, seed: u64, threads: usize) -> Self {
        let ground = &homeland.profile().terrain;
        let course = Course::new(seed);
        let (heights, cover, river_dist) = terrain(seed, &course, ground, threads);
        let river = course.clipped();
        let square = place_square(seed, &course, &river, field_river_m(ground));
        let mut valley = Self {
            seed,
            homeland,
            heights,
            cover,
            river,
            square,
            homes: Vec::new(),
            workshops: Vec::new(),
            forest_sites: Vec::new(),
            fields: Vec::new(),
            sites: Vec::new(),
            clearings: Vec::new(),
            shrines: Vec::new(),
        };
        valley.workshops = place_workshops(seed, square);
        valley.homes = place_homes(seed, square, &valley.workshops, &valley.river);
        valley.fields = place_fields(seed, &valley, course.angle);
        valley.clear_around_village(&river_dist);
        valley.forest_sites = plant_forest_sites(seed, &mut valley, &river_dist);
        valley
    }

    /// Where the `nth` work of a kind stands.
    pub fn site(&self, kind: WorkKind, nth: u32) -> [f32; 2] {
        let before = WorkKind::ALL.iter().take_while(|k| **k != kind);
        let first: u32 = before.map(|k| k.most()).sum();
        self.sites[(first + nth.min(kind.most() - 1)) as usize]
    }

    /// Where the shrine to a god stands that is built of trust or of fear.
    pub fn shrine(&self, god: God, built_of: Feeling) -> [f32; 2] {
        self.shrines[god as usize * Feeling::ALL.len() + built_of as usize]
    }

    /// Height anywhere, interpolated bilinearly. Clamps at the edges.
    pub fn height_at(&self, at: [f32; 2]) -> f32 {
        let cell = |m: f32| {
            let c = (m / CELL_M).clamp(0.0, (GRID - 1) as f32);
            let i = (c as usize).min(GRID - 2);
            (i, c - i as f32)
        };
        let ((x, fx), (y, fy)) = (cell(at[0]), cell(at[1]));
        let h = |x: usize, y: usize| self.heights[y * GRID + x];
        let south = h(x, y) + (h(x + 1, y) - h(x, y)) * fx;
        let north = h(x, y + 1) + (h(x + 1, y + 1) - h(x, y + 1)) * fx;
        south + (north - south) * fy
    }

    /// The physical facts the simulation depends on.
    pub fn land(&self) -> crate::world::Land {
        let forest = self.cover.iter().filter(|c| **c == Cover::Forest).count();
        let forest_permille = (forest * 1000 / self.cover.len()) as i32;
        let slope_sum: f32 = (0..GRID * GRID)
            .map(|i| slope(&self.heights, i % GRID, i / GRID))
            .sum();
        let mean_slope = slope_sum / (GRID * GRID) as f32;
        // Steep ground sheds rain, woodland holds it.
        let runoff = 180.0 + 1_100.0 * mean_slope - 0.2 * (forest_permille - 300) as f32;
        crate::world::Land {
            arable_ha: self.arable_ha().round() as i32,
            forest_permille,
            runoff_permille: (runoff.round() as i32).clamp(200, 320),
            home_plots: self.homes.len() as u32,
        }
    }

    /// Cropland the village can work, set by how much gentle dry ground is near.
    fn arable_ha(&self) -> f32 {
        let (mut near, mut gentle) = (0u32, 0u32);
        for (x, y) in samples_within(self.square, ARABLE_REACH_M) {
            near += 1;
            let i = y * GRID + x;
            if self.cover[i] != Cover::Water && slope(&self.heights, x, y) < GENTLE_SLOPE {
                gentle += 1;
            }
        }
        let share = gentle as f32 / near.max(1) as f32;
        let ground = &self.homeland.profile().terrain;
        let (low, high) = ground.gentle_share;
        let t = (share - low) / (high - low);
        let (least, most) = ground.arable_ha;
        least + (most - least) * t.clamp(0.0, 1.0)
    }

    /// Farmland under and between the fields, open meadow round the houses.
    fn clear_around_village(&mut self, river_dist: &[f32]) {
        let ground = &self.homeland.profile().terrain;
        for (x, y) in samples_within(self.square, 1_800.0) {
            let i = y * GRID + x;
            if self.cover[i] != Cover::Water && river_dist[i] > ground.water_half as f32 {
                let at = sample_pos(x, y);
                if self
                    .fields
                    .iter()
                    .any(|f| distance_to(f, at) < CELL_M * 0.6)
                {
                    self.cover[i] = Cover::Farmland;
                } else if dist(at, self.square) < 1_100.0 && ground.is_green(river_dist[i]) {
                    self.cover[i] = Cover::Meadow;
                }
            }
        }
    }
}

impl Terrain {
    /// Whether anything grows this far from the river, metres.
    fn is_green(&self, river_dist: f32) -> bool {
        self.green_half.is_none_or(|half| river_dist < half)
    }
}

fn field_river_m(ground: &Terrain) -> f32 {
    ground.water_half as f32 + FIELD_BANK_M
}

/// The river's course in the rotated frame.
struct Course {
    /// Direction of flow, radians counter-clockwise from east.
    angle: f64,
    sin: f64,
    cos: f64,
    /// `v` of the river at `u = -REACH_M + n * RIVER_STEP_M`.
    v: Vec<f64>,
    axis: Vec<f64>,
}

impl Course {
    fn new(seed: u64) -> Self {
        let mut dice = Dice::new(seed, "valley-course", 0);
        let angle = dice.below(4) as f64 * TAU / 4.0 + dice.range(-0.4, 0.4);
        let wander = Noise::drawn(&mut dice);
        let sweep_m = dice.range(2_500.0, 6_000.0);
        let meander_m = dice.range(220.0, 520.0);
        let wavelength = dice.range(3_000.0, 4_800.0);
        let phase = dice.range(0.0, TAU);
        let offset = dice.range(-3_000.0, 3_000.0);
        let count = (2.0 * REACH_M / RIVER_STEP_M) as usize + 1;
        let (mut v, mut axis) = (Vec::new(), Vec::new());
        for n in 0..count {
            let u = -REACH_M + n as f64 * RIVER_STEP_M;
            let a = offset + sweep_m * wander.at(u / 34_000.0, 0.37);
            // Uneven loops: drifting phase and strength.
            let loops = meander_m * (1.0 + 1.3 * wander.at(u / 7_000.0, 5.3));
            let turn = TAU * u / wavelength + phase + 7.5 * wander.at(u / 6_000.0, 9.1);
            axis.push(a);
            v.push(a + loops * turn.sin() + 900.0 * wander.at(u / 8_000.0, 13.7));
        }
        let (sin, cos) = angle.sin_cos();
        Self {
            angle,
            sin,
            cos,
            v,
            axis,
        }
    }

    fn to_frame(&self, x: f64, y: f64) -> (f64, f64) {
        let (dx, dy) = (x - HALF_M, y - HALF_M);
        (dx * self.cos + dy * self.sin, dy * self.cos - dx * self.sin)
    }

    fn to_map(&self, u: f64, v: f64) -> [f64; 2] {
        [
            HALF_M + u * self.cos - v * self.sin,
            HALF_M + u * self.sin + v * self.cos,
        ]
    }

    fn sample(line: &[f64], u: f64) -> f64 {
        let c = ((u + REACH_M) / RIVER_STEP_M).clamp(0.0, (line.len() - 1) as f64);
        let i = (c as usize).min(line.len() - 2);
        line[i] + (line[i + 1] - line[i]) * (c - i as f64)
    }

    /// Distance from a frame point to the river, at most `RIVER_FAR_M`.
    fn river_distance(&self, u: f64, v: f64) -> f64 {
        let reach = (RIVER_FAR_M / RIVER_STEP_M) as usize + 1;
        let mid = ((u + REACH_M) / RIVER_STEP_M).max(0.0) as usize;
        let lo = mid.saturating_sub(reach);
        let hi = (mid + reach).min(self.v.len() - 1);
        let mut best = RIVER_FAR_M * RIVER_FAR_M;
        for i in lo..hi {
            let (pu, pv) = (u - (-REACH_M + i as f64 * RIVER_STEP_M), v - self.v[i]);
            let (du, dv) = (RIVER_STEP_M, self.v[i + 1] - self.v[i]);
            let t = ((pu * du + pv * dv) / (du * du + dv * dv)).clamp(0.0, 1.0);
            let (ex, ey) = (pu - t * du, pv - t * dv);
            best = best.min(ex * ex + ey * ey);
        }
        best.sqrt()
    }

    /// The longest stretch of the river inside the map, ending on its edges.
    fn clipped(&self) -> Vec<[f32; 2]> {
        let size = f64::from(SIZE_M);
        let inside = |p: [f64; 2]| p.iter().all(|c| (0.0..=size).contains(c));
        let point = |i: usize| self.to_map(-REACH_M + i as f64 * RIVER_STEP_M, self.v[i]);
        // Where the segment from `a` (inside) to `b` (outside) leaves the map.
        let edge = |a: [f64; 2], b: [f64; 2]| {
            let mut t: f64 = 1.0;
            for k in 0..2 {
                if b[k] > size {
                    t = t.min((size - a[k]) / (b[k] - a[k]));
                } else if b[k] < 0.0 {
                    t = t.min(a[k] / (a[k] - b[k]));
                }
            }
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        };
        let (mut best, mut start) = (0..0, 0);
        for i in 0..=self.v.len() {
            if i == self.v.len() || !inside(point(i)) {
                if i - start > best.len() {
                    best = start..i;
                }
                start = i + 1;
            }
        }
        let mut line: Vec<[f64; 2]> = best.clone().map(point).collect();
        if best.start > 0 && !line.is_empty() {
            line.insert(0, edge(line[0], point(best.start - 1)));
        }
        if best.end < self.v.len() && !line.is_empty() {
            line.push(edge(line[line.len() - 1], point(best.end)));
        }
        line.iter()
            .map(|p| [p[0] as f32, p[1] as f32].map(|c| c.clamp(0.0, SIZE_M)))
            .collect()
    }
}

/// `noise::Perlin` in two dimensions, to the last bit. The land of every village that
/// is founded asks it a million times, so it takes no step aside for the sake of a
/// direction, of which any is as likely as the next.
struct Noise([u8; 256]);

impl Noise {
    fn drawn(dice: &mut Dice) -> Self {
        Self::new(dice.below(u32::MAX as usize) as u32)
    }

    fn new(seed: u32) -> Self {
        let table = PermutationTable::new(seed);
        Self(std::array::from_fn(|n| table.hash(&[n as isize]) as u8))
    }

    #[inline]
    fn at(&self, x: f64, y: f64) -> f64 {
        /// The greatest slope comes to one.
        const SCALE: f64 = 2.0 / std::f64::consts::SQRT_2;
        const SIGN: [f64; 2] = [1.0, -1.0];
        // The corner below, which for a whole number that is not above zero is the
        // one before it.
        let corner = |c: f64| {
            let whole = c as i32 - i32::from(c <= 0.0);
            let far = c - f64::from(whole);
            (whole as u8, far, ease(far.clamp(0.0, 1.0)))
        };
        let ((cx, dx, ex), (cy, dy, ey)) = (corner(x), corner(y));
        let (west, east) = (self.0[cx as usize], self.0[cx.wrapping_add(1) as usize]);
        let (south, north) = (cy, cy.wrapping_add(1));
        let slope = |column: u8, row: u8, x: f64, y: f64| {
            let way = self.0[(column ^ row) as usize];
            SIGN[(way & 1) as usize] * x + SIGN[(way >> 1 & 1) as usize] * y
        };
        let (px, py) = (dx - 1.0, dy - 1.0);
        let left = between(slope(west, south, dx, dy), slope(west, north, dx, py), ey);
        let right = between(slope(east, south, px, dy), slope(east, north, px, py), ey);
        (between(left, right, ex) * SCALE).clamp(-1.0, 1.0)
    }
}

#[inline]
fn ease(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn between(a: f64, b: f64, share: f64) -> f64 {
    b * share + a * (1.0 - share)
}

/// Summed octaves of noise, roughly in -1..1.
fn fbm(noise: &Noise, x: f64, y: f64, octaves: u32) -> f64 {
    let (mut sum, mut amp, mut freq, mut total) = (0.0, 1.0, 1.0, 0.0);
    for o in 0..octaves {
        let shift = f64::from(o) * 17.31;
        sum += amp * noise.at(x * freq + shift, y * freq - shift);
        total += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    1.6 * sum / total
}

/// Sharp crests and rounded hollows, in 0..1.
fn ridged(noise: &Noise, x: f64, y: f64, octaves: u32) -> f64 {
    let (mut sum, mut amp, mut freq, mut total) = (0.0, 1.0, 1.0, 0.0);
    for o in 0..octaves {
        let shift = f64::from(o) * 29.7;
        let n = 1.0 - (1.5 * noise.at(x * freq + shift, y * freq + shift)).abs();
        sum += amp * n.max(0.0).powi(2);
        total += amp;
        amp *= 0.5;
        freq *= 2.1;
    }
    sum / total
}

fn smooth(lo: f64, hi: f64, x: f64) -> f64 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Something for every sample, which looks at no other, on so many threads. Each takes
/// the next rows that nobody has taken: hills take longer than plains.
fn survey<T: Copy + Send>(blank: T, threads: usize, of: impl Fn(usize) -> T + Sync) -> Vec<T> {
    const SHARE: usize = 8 * GRID;
    let mut all = vec![blank; GRID * GRID];
    let waiting = Mutex::new(all.chunks_mut(SHARE).enumerate());
    let next = || {
        let mut waiting = waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.next()
    };
    let work = || {
        while let Some((part, rows)) = next() {
            for (n, one) in rows.iter_mut().enumerate() {
                *one = of(part * SHARE + n);
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..threads {
            scope.spawn(work);
        }
        work();
    });
    all
}

/// Of a sample: height without the hills, hills yet to be scaled, the river bed there
/// and the distance to the river.
#[derive(Clone, Copy, Default)]
struct Ground {
    low: f64,
    hills: f64,
    bed: f64,
    river_dist: f32,
}

/// Heights, natural cover and each sample's distance to the river.
fn terrain(
    seed: u64,
    course: &Course,
    ground: &Terrain,
    threads: usize,
) -> (Vec<f32>, Vec<Cover>, Vec<f32>) {
    let mut dice = Dice::new(seed, "valley-terrain", 0);
    let shape = Noise::drawn(&mut dice);
    let ridge = Noise::drawn(&mut dice);
    let woods = Noise::drawn(&mut dice);
    let relief = dice.range(ground.relief.0, ground.relief.1);
    let drop = dice.range(BED_DROP_M.0, BED_DROP_M.1);
    let mouth = dice.range(MOUTH_M.0, MOUTH_M.1);
    let floor_half = [(); 2].map(|_| dice.range(ground.floor_half.0, ground.floor_half.1));
    // One range usually stands taller than the other.
    let tall = [dice.range(0.7, 1.0), 1.0];
    let tall = if dice.chance(0.5) {
        tall
    } else {
        [tall[1], tall[0]]
    };
    let woodiness = dice.range(ground.woodiness.0, ground.woodiness.1);

    let samples = survey(Ground::default(), threads, |i| {
        let at = sample_pos(i % GRID, i / GRID);
        let (x, y) = (f64::from(at[0]), f64::from(at[1]));
        let (u, v) = course.to_frame(x, y);
        let down = ((u + REACH_M) / (2.0 * REACH_M)).clamp(0.0, 1.0);
        let bed = mouth + drop * (0.65 * (1.0 - down) + 0.35 * (1.0 - down).powi(2));
        let d = if (v - Course::sample(&course.v, u)).abs() < 4_000.0 {
            course.river_distance(u, v)
        } else {
            RIVER_FAR_M
        };
        let across = v - Course::sample(&course.axis, u);
        let side = usize::from(across > 0.0);
        // Spurs and embayments along the foot of the hills.
        let foot = floor_half[side] + 2_600.0 * fbm(&shape, u / 9_000.0, side as f64 * 7.0, 3);
        let into = across.abs() + 1_300.0 * fbm(&shape, x / 5_000.0, y / 5_000.0, 3) - foot;

        let dry = smooth(BANK_TOP_M, RIVER_FAR_M, d);
        let swell = 0.5 + 0.5 * fbm(&shape, x / 2_600.0, y / 2_600.0, 2).clamp(-1.0, 1.0);
        let low = bed
            + BANK_M * smooth(BED_HALF_M, BANK_TOP_M, d)
            + dry * ground.swell * swell
            + dry * 0.003 * across.abs();
        let mut hills = 0.0;
        if into > 0.0 {
            let up = smooth(0.0, FLANK_M, into);
            let crests = ridged(&ridge, x / 13_000.0, y / 13_000.0, 3);
            // Side streams cut across the flank, so stretch the noise that way.
            let gullies = ridged(&ridge, u / 4_200.0 + 40.0, v / 12_000.0, 2);
            let foothills = smooth(0.0, 2_500.0, into);
            hills = tall[side]
                * (up * (0.55 + 0.65 * crests) * (1.12 - 0.3 * gullies)
                    + 0.07 * foothills * (1.0 - gullies));
        }
        Ground {
            low,
            hills,
            bed,
            river_dist: d as f32,
        }
    });

    // Scale the hills so the whole map spans exactly the chosen relief.
    let lowest = samples.iter().map(|s| s.low).fold(f64::MAX, f64::min);
    let scale = samples
        .iter()
        .filter(|s| s.hills > 0.01)
        .map(|s| (lowest + relief - s.low) / s.hills)
        .fold(f64::MAX, f64::min);
    let scale = if scale < f64::MAX { scale } else { 0.0 };
    let heights: Vec<f32> = samples
        .iter()
        .map(|s| (s.low + s.hills * scale) as f32)
        .collect();
    let river_dist: Vec<f32> = samples.iter().map(|s| s.river_dist).collect();

    let cover = survey(Cover::Meadow, threads, |i| {
        let (x, y) = (i % GRID, i / GRID);
        let at = sample_pos(x, y);
        let (px, py) = (f64::from(at[0]), f64::from(at[1]));
        let rise = heights[i] - samples[i].bed as f32;
        if f64::from(river_dist[i]) < ground.water_half {
            return Cover::Water;
        }
        if rise - RAGGED_MOST_M > ground.rock_rise || slope(&heights, x, y) > ROCK_SLOPE {
            return Cover::Rock;
        }
        let grain = fbm(&woods, px / 2_200.0, py / 2_200.0, 4);
        let ragged = (RAGGED_M * grain) as f32;
        if rise + ragged > ground.rock_rise || !ground.is_green(river_dist[i] + ragged) {
            Cover::Rock
        } else {
            // Thick on the lower slopes, scattered on the floor and up high.
            let belt = f64::from(smooth(15.0, 90.0, f64::from(rise)) as f32)
                * (1.0 - smooth(380.0, 700.0, f64::from(rise + ragged)));
            if grain + woodiness + ground.wooded_slopes * belt > 0.48 {
                Cover::Forest
            } else {
                Cover::Meadow
            }
        }
    });
    (heights, cover, river_dist)
}

fn sample_pos(x: usize, y: usize) -> [f32; 2] {
    [x as f32 * CELL_M, y as f32 * CELL_M]
}

/// Grid indices of the samples within `reach` of `at`.
fn samples_within(at: [f32; 2], reach: f32) -> impl Iterator<Item = (usize, usize)> {
    let span = |c: f32| {
        let lo = ((c - reach) / CELL_M).ceil().max(0.0) as usize;
        let hi = ((c + reach) / CELL_M).floor().max(0.0) as usize;
        lo..=hi.min(GRID - 1)
    };
    let xs = span(at[0]);
    span(at[1])
        .flat_map(move |y| xs.clone().map(move |x| (x, y)))
        .filter(move |&(x, y)| dist(sample_pos(x, y), at) <= reach)
}

/// Gradient (rise over run) at a sample.
fn slope(heights: &[f32], x: usize, y: usize) -> f32 {
    let (w, e) = (x.saturating_sub(1), (x + 1).min(GRID - 1));
    let (s, n) = (y.saturating_sub(1), (y + 1).min(GRID - 1));
    let gx = (heights[y * GRID + e] - heights[y * GRID + w]) / ((e - w) as f32 * CELL_M);
    let gy = (heights[n * GRID + x] - heights[s * GRID + x]) / ((n - s) as f32 * CELL_M);
    (gx * gx + gy * gy).sqrt()
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    let (x, y) = (a[0] - b[0], a[1] - b[1]);
    (x * x + y * y).sqrt()
}

fn distance_to_line(line: &[[f32; 2]], p: [f32; 2]) -> f32 {
    line.windows(2)
        .map(|s| {
            let (a, b) = (s[0], s[1]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len = (dx * dx + dy * dy).max(1e-6);
            let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len).clamp(0.0, 1.0);
            dist(p, [a[0] + t * dx, a[1] + t * dy])
        })
        .fold(f32::MAX, f32::min)
}

/// The part of the river close enough to matter to the village.
fn river_near(river: &[[f32; 2]], at: [f32; 2]) -> Vec<[f32; 2]> {
    let near = |p: &[f32; 2]| dist(*p, at) < 4_500.0;
    let first = river.iter().position(near).unwrap_or(0);
    let last = river.iter().rposition(near).map_or(river.len(), |i| i + 1);
    river[first..last].to_vec()
}

/// Distance from a point to a field's rectangle; zero inside it.
fn distance_to(field: &Field, p: [f32; 2]) -> f32 {
    let (sin, cos) = field.angle.sin_cos();
    let (dx, dy) = (p[0] - field.centre[0], p[1] - field.centre[1]);
    let x = (dx * cos + dy * sin).abs() - field.size[0] / 2.0;
    let y = (dy * cos - dx * sin).abs() - field.size[1] / 2.0;
    dist([x.max(0.0), y.max(0.0)], [0.0, 0.0])
}

/// Whether segments `ab` and `cd` cross.
fn crosses(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> bool {
    let side = |o: [f32; 2], p: [f32; 2], q: [f32; 2]| {
        (p[0] - o[0]) * (q[1] - o[1]) - (p[1] - o[1]) * (q[0] - o[0])
    };
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// A spot beside the river, on whichever bank and reach leaves most dry room.
fn place_square(seed: u64, course: &Course, river: &[[f32; 2]], field_river: f32) -> [f32; 2] {
    let mut dice = Dice::new(seed, "valley-village", 0);
    let mut best = ([SIZE_M / 2.0; 2], -1i32);
    for _ in 0..24 {
        let u = dice.range(-15_000.0, 15_000.0);
        let side = if dice.chance(0.5) { 1.0 } else { -1.0 };
        let mut off = SQUARE_RIVER_M;
        let spot = loop {
            let v = Course::sample(&course.v, u) + side * off;
            if course.river_distance(u, v) >= SQUARE_RIVER_M || off > 4_000.0 {
                break course.to_map(u, v);
            }
            off += 30.0;
        };
        let spot = [spot[0] as f32, spot[1] as f32];
        let margin = 5_000.0..=SIZE_M - 5_000.0;
        if !spot.iter().all(|c| margin.contains(c)) {
            continue;
        }
        let near = river_near(river, spot);
        let mut room = 0;
        for ring in [450.0, 750.0, 1_050.0f32] {
            for k in 0..16 {
                let (sin, cos) = (k as f32 * std::f32::consts::TAU / 16.0).sin_cos();
                let p = [spot[0] + ring * cos, spot[1] + ring * sin];
                room += i32::from(distance_to_line(&near, p) > field_river + 100.0);
            }
        }
        if room > best.1 {
            best = (spot, room);
        }
    }
    best.0
}

fn around(centre: [f32; 2], radius: f32, angle: f32) -> [f32; 2] {
    let (sin, cos) = angle.sin_cos();
    [centre[0] + radius * cos, centre[1] + radius * sin]
}

fn place_workshops(seed: u64, square: [f32; 2]) -> Vec<[f32; 2]> {
    let mut dice = Dice::new(seed, "valley-workshops", 0);
    let count = 4 + dice.below(3);
    let start = dice.range(0.0, TAU) as f32;
    (0..count)
        .map(|k| {
            let turn = (k as f64 + dice.range(-0.2, 0.2)) / count as f64 * TAU;
            around(square, dice.range(35.0, 65.0) as f32, start + turn as f32)
        })
        .collect()
}

/// Houses strung along winding lanes that leave the square, nearest first.
fn place_homes(
    seed: u64,
    square: [f32; 2],
    workshops: &[[f32; 2]],
    river: &[[f32; 2]],
) -> Vec<[f32; 2]> {
    let mut dice = Dice::new(seed, "valley-homes", 0);
    let river = river_near(river, square);
    let mut homes: Vec<[f32; 2]> = Vec::new();
    let try_add = |homes: &mut Vec<[f32; 2]>, p: [f32; 2]| {
        let r = dist(p, square);
        if (38.0..=HOME_REACH_M).contains(&r)
            && homes
                .iter()
                .chain(workshops)
                .all(|o| dist(*o, p) >= HOME_GAP_M)
            && distance_to_line(&river, p) >= HOME_RIVER_M
        {
            homes.push(p);
        }
    };

    let lanes = 4 + dice.below(3);
    let start = dice.range(0.0, TAU) as f32;
    for lane in 0..lanes {
        let mut heading = start + (lane as f64 / lanes as f64 * TAU) as f32;
        heading += dice.range(-0.3, 0.3) as f32;
        let mut tip = around(square, 40.0, heading);
        let mut bend = dice.range(-0.1, 0.1) as f32;
        for _ in 0..11 {
            bend = (bend + dice.range(-0.08, 0.08) as f32).clamp(-0.16, 0.16);
            heading += bend;
            tip = around(tip, 30.0, heading);
            for side in [-1.0, 1.0f32] {
                let across = heading + side * std::f32::consts::FRAC_PI_2;
                let setback = dice.range(13.0, 30.0) as f32;
                try_add(&mut homes, around(tip, setback, across));
            }
        }
    }
    // Back plots behind the lanes, then anywhere with room, until enough.
    let mut tries = 0;
    while homes.len() < HOMES + 10 && tries < 3_000 {
        tries += 1;
        let from = if homes.is_empty() {
            square
        } else {
            *dice.pick(&homes)
        };
        let p = around(
            from,
            dice.range(28.0, 45.0) as f32,
            dice.range(0.0, TAU) as f32,
        );
        if dist(p, square) < 300.0 || tries > 1_000 {
            try_add(&mut homes, p);
        }
    }
    homes.sort_by(|a, b| dist(*a, square).total_cmp(&dist(*b, square)));
    homes.truncate(HOMES);
    homes
}

/// A patchwork in rows ringing the village, sharing out exactly the arable land.
fn place_fields(seed: u64, valley: &Valley, flow: f64) -> Vec<Field> {
    let mut dice = Dice::new(seed, "valley-fields", 0);
    let square = valley.square;
    let river = river_near(&valley.river, square);
    let village = valley
        .homes
        .iter()
        .map(|h| dist(*h, square))
        .fold(0.0, f32::max)
        + 35.0;

    let ground = &valley.homeland.profile().terrain;
    let field_river = field_river_m(ground);
    let count = ground.fields.0 + dice.below(ground.fields.1);
    let weights: Vec<f64> = (0..count).map(|_| dice.range(0.6, 1.4)).collect();
    let total: f64 = weights.iter().sum();
    let arable_m2 = valley.arable_ha().round() * 10_000.0;
    let areas: Vec<f32> = weights
        .iter()
        .map(|w| (w / total) as f32 * arable_m2)
        .collect();

    let angle = (flow + dice.range(-0.35, 0.35)) as f32;
    let (sin, cos) = angle.sin_cos();
    let to_map = |x: f32, y: f32| [square[0] + x * cos - y * sin, square[1] + x * sin + y * cos];
    // Row bands (lower edge, depth), working outwards on both sides.
    let mut bands = Vec::new();
    let mut top = dice.range(-120.0, 0.0) as f32;
    let mut bottom = top - HEDGE_M;
    for _ in 0..12 {
        let depth = dice.range(190.0, 290.0) as f32;
        bands.push((top, depth));
        top += depth + HEDGE_M;
        let depth = dice.range(190.0, 290.0) as f32;
        bands.push((bottom - depth, depth));
        bottom -= depth + HEDGE_M;
    }

    let clear = |f: &Field| {
        let (w, d) = (f.size[0], f.size[1]);
        let steps = |len: f32| (len / 60.0).ceil() as usize;
        distance_to(f, square) > village
            && !river
                .windows(2)
                .any(|s| crosses(square, f.centre, s[0], s[1]))
            && (0..=steps(w)).all(|i| {
                (0..=steps(d)).all(|j| {
                    let x = w * (i as f32 / steps(w) as f32 - 0.5);
                    let y = d * (j as f32 / steps(d) as f32 - 0.5);
                    let p = [
                        f.centre[0] + x * cos - y * sin,
                        f.centre[1] + x * sin + y * cos,
                    ];
                    distance_to_line(&river, p) > field_river
                })
            })
    };

    let mut fields = Vec::new();
    let mut reach = 850.0f32;
    while fields.len() < count && reach < 3_500.0 {
        fields.clear();
        for &(low, depth) in &bands {
            let mid = low + depth / 2.0;
            let half = (reach * reach - mid * mid).max(0.0).sqrt();
            let mut x = -half;
            while x < half && fields.len() < count {
                let width = areas[fields.len()] / depth;
                let field = Field {
                    centre: to_map(x + width / 2.0, mid),
                    size: [width, depth],
                    angle,
                };
                if x + width <= half && clear(&field) {
                    fields.push(field);
                    x += width + HEDGE_M;
                } else {
                    x += 30.0;
                }
            }
        }
        reach += 90.0;
    }
    fields
}

/// A field for each clearing that can be made, beyond those there are.
fn place_clearings(seed: u64, valley: &Valley) -> Vec<Field> {
    let mut dice = Dice::new(seed, "valley-clearings", 0);
    let square = valley.square;
    let river = river_near(&valley.river, square);
    let dry = field_river_m(&valley.homeland.profile().terrain);
    let angle = valley.fields.first().map_or(0.0, |f| f.angle);
    let mut clearings: Vec<Field> = Vec::new();
    let mut tries = 0;
    while clearings.len() < WorkKind::Clearing.most() as usize {
        tries += 1;
        // Near the village if there is room, further out with every failure.
        let reach = 900.0 + tries as f32 * 2.0;
        let size = [
            dice.range(230.0, 330.0) as f32,
            dice.range(200.0, 270.0) as f32,
        ];
        let field = Field {
            centre: around(
                square,
                dice.range(620.0, f64::from(reach)) as f32,
                dice.range(0.0, TAU) as f32,
            ),
            size,
            angle,
        };
        // Half a diagonal around the centre covers the whole field.
        let half = size[0].hypot(size[1]) / 2.0;
        let free = distance_to_line(&river, field.centre) > dry + half
            && !river
                .windows(2)
                .any(|s| crosses(square, field.centre, s[0], s[1]))
            && valley
                .homes
                .iter()
                .all(|h| dist(*h, field.centre) > half + HOME_GAP_M)
            && valley
                .fields
                .iter()
                .chain(&clearings)
                .all(|f| distance_to(f, field.centre) > half + HEDGE_M);
        // Never without a clearing, however cramped the land.
        if free || tries > 4_000 {
            clearings.push(field);
        }
    }
    clearings
}

/// In the order that `Valley::site` expects.
fn place_sites(seed: u64, valley: &Valley) -> Vec<[f32; 2]> {
    let mut dice = Dice::new(seed, "valley-sites", 0);
    let square = valley.square;
    let river = river_near(&valley.river, square);
    // The nearest bank for the wheel; the water is taken out further up.
    let nearest = (0..river.len())
        .min_by(|a, b| dist(river[*a], square).total_cmp(&dist(river[*b], square)))
        .unwrap_or(0);
    let by_the_river = |i: usize| {
        let water = river[i];
        let (a, b) = (river[i.max(1) - 1], river[(i + 1).min(river.len() - 1)]);
        // Square to the water, on the village's side.
        let flow = (b[1] - a[1]).atan2(b[0] - a[0]);
        let across = flow + std::f32::consts::FRAC_PI_2;
        let (left, right) = (around(water, 1.0, across), around(water, -1.0, across));
        let side = if dist(left, square) < dist(right, square) {
            SITE_BANK_M
        } else {
            -SITE_BANK_M
        };
        // In a bend other water can be nearer than that beside it.
        (0..40)
            .map(|step| around(water, side + side.signum() * step as f32 * 2.0, across))
            .find(|p| distance_to_line(&valley.river, *p) >= SITE_BANK_M)
            .unwrap_or_else(|| around(water, side, across))
    };
    let mut sites: Vec<[f32; 2]> = Vec::new();
    for kind in WorkKind::ALL {
        for nth in 0..kind.most() {
            let site = match kind {
                WorkKind::Clearing => valley.clearings[nth as usize].centre,
                WorkKind::Mill => by_the_river(nearest),
                WorkKind::Channel => by_the_river(nearest.saturating_sub(INTAKE_STEPS)),
                _ => in_the_village(&mut dice, valley, &sites),
            };
            sites.push(site);
        }
    }
    sites
}

/// God by god, trust before fear. On free ground at the edge of the village.
fn place_shrines(seed: u64, valley: &Valley) -> Vec<[f32; 2]> {
    let mut dice = Dice::new(seed, "valley-shrines", 0);
    let mut taken = valley.sites.clone();
    let first = taken.len();
    while taken.len() < first + God::ALL.len() * Feeling::ALL.len() {
        let site = in_the_village(&mut dice, valley, &taken);
        let mut cleared = valley.clearings.iter();
        if cleared.all(|f| distance_to(f, site) > HEDGE_M) {
            taken.push(site);
        }
    }
    taken.split_off(first)
}

/// As near to the square as there is room between the houses.
fn in_the_village(dice: &mut Dice, valley: &Valley, taken: &[[f32; 2]]) -> [f32; 2] {
    let mut reach = SITE_FROM_M;
    loop {
        let r = dice.range(f64::from(SITE_FROM_M), f64::from(reach + 1.0)) as f32;
        let site = around(valley.square, r, dice.range(0.0, TAU) as f32);
        let mut others = valley.homes.iter().chain(&valley.workshops).chain(taken);
        if others.all(|o| dist(*o, site) >= SITE_GAP_M)
            && valley.fields.iter().all(|f| distance_to(f, site) > HEDGE_M)
        {
            return site;
        }
        reach += 0.5;
    }
}

/// Woods within walking reach for the woodcutters, planted where none grew.
fn plant_forest_sites(seed: u64, valley: &mut Valley, river_dist: &[f32]) -> Vec<[f32; 2]> {
    let mut dice = Dice::new(seed, "valley-forest", 0);
    let ground = &valley.homeland.profile().terrain;
    let square = valley.square;
    let count = 3 + dice.below(3);
    let mut sites: Vec<[f32; 2]> = Vec::new();
    for attempt in 0..400 {
        if sites.len() == count {
            break;
        }
        let spot = around(
            square,
            dice.range(1_800.0, 3_600.0) as f32,
            dice.range(0.0, TAU) as f32,
        );
        let at = spot.map(|c| (c / CELL_M).round() * CELL_M);
        let i = (at[1] / CELL_M) as usize * GRID + (at[0] / CELL_M) as usize;
        let apart = if attempt < 200 { 1_200.0 } else { 500.0 };
        if river_dist[i] < 500.0
            || !ground.is_green(river_dist[i])
            || sites.iter().any(|s| dist(*s, at) < apart)
        {
            continue;
        }
        let stretch = dice.range(0.0, TAU) as f32;
        let radius = dice.range(420.0, 700.0) as f32;
        for (x, y) in samples_within(at, radius * 1.5) {
            let p = sample_pos(x, y);
            let i = y * GRID + x;
            // An elongated, ragged patch rather than a disc.
            let lobe = ((p[1] - at[1]).atan2(p[0] - at[0]) - stretch).cos();
            if dist(p, at) <= radius * (0.7 + 0.8 * lobe * lobe)
                && river_dist[i] > ground.water_half as f32 + 120.0
                && ground.is_green(river_dist[i])
                && valley.cover[i] != Cover::Farmland
                && valley.fields.iter().all(|f| distance_to(f, p) > CELL_M)
                && dist(p, square) > 1_100.0
            {
                valley.cover[i] = Cover::Forest;
            }
        }
        if valley.cover[i] == Cover::Forest {
            sites.push(at);
        }
    }
    sites
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEEDS: std::ops::Range<u64> = 0..20;

    /// Every seed in every homeland, with a name for messages.
    fn every_land() -> impl Iterator<Item = (String, Valley)> {
        Homeland::ALL.into_iter().flat_map(|land| {
            SEEDS.map(move |seed| (format!("{land} {seed}"), Valley::generate_in(land, seed)))
        })
    }

    fn cover_at(v: &Valley, p: [f32; 2]) -> Cover {
        let [x, y] = p.map(|c| (c / CELL_M).round() as usize);
        v.cover[y * GRID + x]
    }

    fn on_edge(p: [f32; 2]) -> bool {
        p.iter().any(|c| *c < 1.0 || *c > SIZE_M - 1.0)
    }

    fn corners(f: &Field) -> [[f32; 2]; 4] {
        let (sin, cos) = f.angle.sin_cos();
        [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[i, j]: [f32; 2]| {
            let (x, y) = (i * f.size[0] / 2.0, j * f.size[1] / 2.0);
            [
                f.centre[0] + x * cos - y * sin,
                f.centre[1] + x * sin + y * cos,
            ]
        })
    }

    /// Separating axis test for two rectangles.
    fn overlap(a: &Field, b: &Field) -> bool {
        let (ca, cb) = (corners(a), corners(b));
        [a.angle, b.angle].iter().all(|angle| {
            let (sin, cos) = angle.sin_cos();
            [[cos, sin], [-sin, cos]].iter().all(|axis| {
                let span = |c: &[[f32; 2]; 4]| {
                    c.iter()
                        .map(|p| p[0] * axis[0] + p[1] * axis[1])
                        .fold((f32::MAX, f32::MIN), |(l, h), d| (l.min(d), h.max(d)))
                };
                let ((al, ah), (bl, bh)) = (span(&ca), span(&cb));
                al < bh - 0.5 && bl < ah - 0.5
            })
        })
    }

    #[test]
    fn the_noise_is_that_of_the_library() {
        use noise::{NoiseFn, Perlin};
        for seed in [0, 1, 7, 12_345, u32::MAX] {
            let (own, theirs) = (Noise::new(seed), Perlin::new(seed));
            let mut dice = Dice::new(u64::from(seed), "points", 0);
            let whole = (-6..6).flat_map(|x| (-6..6).map(move |y| [x, y]));
            let whole = whole.map(|p| p.map(|c| f64::from(c) / 2.0));
            let drawn = (0..100_000).map(|_| [(); 2].map(|()| dice.range(-300.0, 300.0)));
            for [x, y] in whole.chain(drawn) {
                let (own, theirs) = (own.at(x, y), theirs.get([x, y]));
                assert_eq!(own.to_bits(), theirs.to_bits(), "seed {seed}, {x} {y}");
            }
        }
    }

    #[test]
    fn same_seed_same_valley_and_seeds_differ() {
        assert_eq!(Valley::generate(3), Valley::generate(3));
        assert_ne!(Valley::generate(3).heights, Valley::generate(4).heights);
    }

    #[test]
    fn however_many_survey_a_valley_it_is_the_same() {
        for land in Homeland::ALL {
            let alone = Valley::laid_out(land, 5, 1);
            for threads in [2, 3, 7] {
                assert!(Valley::laid_out(land, 5, threads) == alone, "{land}");
            }
            assert_eq!(Valley::generate_in(land, 5).land(), alone.land());
        }
    }

    #[test]
    fn relief_is_mountainous_and_smooth_with_a_falling_river() {
        for (seed, v) in every_land() {
            let (least, most) = v.homeland.profile().terrain.relief;
            let lo = v.heights.iter().copied().fold(f32::MAX, f32::min);
            let hi = v.heights.iter().copied().fold(f32::MIN, f32::max);
            assert!(
                (least - 50.0..=most + 50.0).contains(&f64::from(hi - lo)),
                "{seed}"
            );
            for y in 0..GRID {
                for x in 0..GRID - 1 {
                    let east = v.heights[y * GRID + x + 1] - v.heights[y * GRID + x];
                    let north = v.heights[(x + 1) * GRID + y] - v.heights[x * GRID + y];
                    assert!(east.abs() < 190.0 && north.abs() < 190.0, "{seed}: spike");
                }
            }
            let (first, last) = (v.river[0], v.river[v.river.len() - 1]);
            assert!(
                on_edge(first) && on_edge(last),
                "{seed}: {first:?} {last:?}"
            );
            assert!(dist(first, last) > 40_000.0, "{seed}: short river");
            assert!(v.height_at(first) - v.height_at(last) > 100.0, "{seed}");
            for s in v.river.windows(2) {
                assert!(v.height_at(s[1]) <= v.height_at(s[0]) + 0.001, "{seed}");
                assert_eq!(cover_at(&v, s[0]), Cover::Water, "{seed}");
            }
            // Banks: step 650 m to either side and keep the points clear of loops.
            let (mut banks, mut above) = (0, 0);
            for s in v.river.windows(2).step_by(7) {
                let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
                let k = 650.0 / dist(s[0], s[1]).max(1.0);
                for p in [
                    [s[0][0] - dy * k, s[0][1] + dx * k],
                    [s[0][0] + dy * k, s[0][1] - dx * k],
                ] {
                    if distance_to_line(&v.river, p) > 620.0 {
                        banks += 1;
                        above += u32::from(v.height_at(p) > v.height_at(s[0]) + 2.0);
                    }
                }
            }
            assert!(above * 10 > banks * 9, "{seed}: {above}/{banks}");
        }
    }

    #[test]
    fn village_is_dry_spaced_and_near_the_river() {
        for (seed, v) in every_land() {
            let to_river = distance_to_line(&v.river, v.square);
            assert!((300.0..=900.0).contains(&to_river), "{seed}: {to_river}");
            assert_eq!(v.homes.len(), HOMES, "{seed}");
            assert!((4..=6).contains(&v.workshops.len()), "{seed}");
            for s in &v.workshops {
                assert!(dist(*s, v.square) < 100.0, "{seed}");
            }
            let mut before = 0.0;
            for (i, h) in v.homes.iter().enumerate() {
                let r = dist(*h, v.square);
                assert!(r >= before && r <= 450.0, "{seed}: home {i} at {r}");
                before = r;
                assert!(v.homes[..i].iter().all(|o| dist(*o, *h) >= 18.0), "{seed}");
                assert!(distance_to_line(&v.river, *h) > 300.0, "{seed}");
                assert!(cover_at(&v, *h) != Cover::Water, "{seed}");
                let bed = v
                    .river
                    .iter()
                    .min_by(|a, b| dist(**a, *h).total_cmp(&dist(**b, *h)));
                let bed = v.height_at(*bed.expect("river"));
                assert!(v.height_at(*h) > bed + 1.0, "{seed}: home {i} floods");
            }
        }
    }

    #[test]
    fn there_is_room_for_every_shrine() {
        for (name, v) in every_land() {
            let all = God::ALL.map(|god| Feeling::ALL.map(|f| v.shrine(god, f)));
            assert_eq!(all.as_flattened(), v.shrines, "{name}");
            for (i, at) in v.shrines.iter().enumerate() {
                let far = dist(*at, v.square);
                assert!(far < 600.0, "{name}: a shrine is {far} m away");
                assert!(distance_to_line(&v.river, *at) > 90.0, "{name}");
                let others = v.homes.iter().chain(&v.workshops).chain(&v.sites);
                for other in others.chain(&v.shrines[..i]) {
                    assert!(dist(*other, *at) >= SITE_GAP_M, "{name}: no room");
                }
                for field in v.fields.iter().chain(&v.clearings) {
                    assert!(distance_to(field, *at) > HEDGE_M, "{name}: in a field");
                }
            }
        }
    }

    #[test]
    fn there_is_room_for_every_work() {
        for (name, v) in every_land() {
            let mut sites = Vec::new();
            for kind in WorkKind::ALL {
                sites.extend((0..kind.most()).map(|nth| (kind, v.site(kind, nth))));
            }
            assert_eq!(sites.len(), v.sites.len(), "{name}");
            for (i, (kind, at)) in sites.iter().enumerate() {
                let on_the_river = matches!(kind, WorkKind::Mill | WorkKind::Channel);
                let river = distance_to_line(&v.river, *at);
                assert!(river > 49.0, "{name}: {kind:?} stands in the river");
                assert_eq!(river < 90.0, on_the_river, "{name}: {kind:?}");
                let reach = if on_the_river { 1_500.0 } else { 460.0 };
                if *kind != WorkKind::Clearing {
                    let far = dist(*at, v.square);
                    assert!(far < reach, "{name}: {kind:?} is {far} m away");
                }
                for home in v.homes.iter().chain(&v.workshops) {
                    assert!(dist(*home, *at) >= SITE_GAP_M, "{name}: {kind:?} in a yard");
                }
                for (other, there) in &sites[..i] {
                    assert!(dist(*there, *at) > 30.0, "{name}: {kind:?} on {other:?}");
                }
            }
            for (i, a) in v.clearings.iter().enumerate() {
                let others = v.fields.iter().chain(&v.clearings[..i]);
                assert!(others.into_iter().all(|b| !overlap(a, b)), "{name}");
                assert!(!overlap_any_home(&v, a), "{name}");
            }
        }
    }

    fn overlap_any_home(v: &Valley, field: &Field) -> bool {
        v.homes.iter().any(|h| distance_to(field, *h) < 5.0)
    }

    #[test]
    fn fields_and_woods_match_the_land() {
        for (seed, v) in every_land() {
            let land = v.land();
            let (least, most) = v.homeland.profile().terrain.arable_ha;
            let arable = land.arable_ha as f32;
            assert!((least..=most).contains(&arable), "{seed}: {land:?}");
            assert!((200..=320).contains(&land.runoff_permille), "{seed}");
            let forest = match v.homeland {
                Homeland::Valley => 100..=700,
                Homeland::Desert => 0..=10,
                Homeland::Woods => 600..=990,
                Homeland::Snow => 50..=350,
            };
            println!("{seed}: {land:?}");
            assert!(forest.contains(&land.forest_permille), "{seed}: {land:?}");
            assert_eq!(land.home_plots as usize, v.homes.len());
            let (fewest, counts) = v.homeland.profile().terrain.fields;
            let counts = fewest - 3..=fewest + counts + 2;
            assert!(counts.contains(&v.fields.len()), "{seed}");
            let ha: f32 = v.fields.iter().map(|f| f.size[0] * f.size[1] / 1e4).sum();
            let want = land.arable_ha as f32;
            assert!((ha - want).abs() <= 0.02 * want, "{seed}: {ha} vs {want}");
            for (i, f) in v.fields.iter().enumerate() {
                assert!(v.fields[..i].iter().all(|o| !overlap(f, o)), "{seed}");
                assert!(v.homes.iter().all(|h| distance_to(f, *h) > 5.0), "{seed}");
                assert!(distance_to(f, v.square) > 100.0, "{seed}");
                for s in v.river.windows(2) {
                    assert!(!crosses(v.square, f.centre, s[0], s[1]), "{seed}");
                }
                for s in &v.river {
                    assert!(distance_to(f, *s) > 100.0, "{seed}: field in river");
                }
            }
            assert!((3..=5).contains(&v.forest_sites.len()), "{seed}");
            for s in &v.forest_sites {
                let r = dist(*s, v.square);
                assert!((1_000.0..=4_000.0).contains(&r), "{seed}: {r}");
                assert_eq!(cover_at(&v, *s), Cover::Forest, "{seed}");
            }
        }
    }

    #[test]
    fn height_interpolates_and_clamps() {
        let v = Valley::generate(1);
        let (a, b) = (v.heights[0], v.heights[1]);
        assert_eq!(v.height_at([-500.0, -500.0]), a);
        assert!((v.height_at([CELL_M / 2.0, 0.0]) - (a + b) / 2.0).abs() < 0.01);
        assert_eq!(v.height_at([SIZE_M * 2.0; 2]), v.heights[GRID * GRID - 1]);
    }
}
