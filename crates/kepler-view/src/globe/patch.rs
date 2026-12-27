//! One square of the ground: its mesh and its three pictures, made off the
//! main thread as a pure function of the terrain and the square.
//!
//! The mesh lies on the sim's surface, water flat on its own level. A skirt
//! hangs from its edge, so that a neighbour of another level leaves no gap.
//!
//! From [`NEAR_FROM`] on the pictures are those of `near.rs`; what follows here
//! paints the squares seen from farther off.
//!
//! `approximate`: colour, snow and the drawing of rivers are made for the eye
//! from the sim's cells and rivers; detail below a cell is noise. Shading
//! makes slopes steeper than they are.

use bevy::math::{DVec3, Vec3};
use kepler_sim::planet::{Flow, RADIUS_KM, Wet};

use super::colour::{self, Cells, Land};
use super::cube::{self, Key};
use super::dale::Round;
use super::data::{River, Terrain};
use super::near::{self, NEAR_FROM, Pictures};

/// Quads along one side of the mesh, and texels along one side of its pictures:
/// every fourth texel lies on a vertex.
pub const QUADS: usize = 32;
pub const TEXELS: usize = 4 * QUADS + 1;
/// From this level on the mesh follows the valleys rivers have cut.
pub const VALLEYS_FROM: u8 = 6;
/// How much steeper the shading takes slopes to be.
const STEEPER: f64 = 2.5;

pub struct Patch {
    pub key: Key,
    /// The middle, in the planet's frame, kilometres from its centre.
    pub middle: DVec3,
    /// Every vertex lies within this of the middle.
    pub radius: f64,
    /// Kilometres above sea level of the mesh, row by row.
    pub heights: Vec<f64>,
    /// In the picture's frame, about the middle; the skirt follows the grid.
    pub positions: Vec<Vec3>,
    pub uvs: Vec<[f32; 2]>,
    /// Colour (sRGB) and, in the fourth byte, how much of the texel is water.
    pub albedo: Vec<u8>,
    /// What the slope adds to the upright, and the depth of water.
    pub normal: Vec<u8>,
    /// Warmth of spring, summer, autumn and winter.
    pub climate: Vec<u8>,
    /// From near these three hold what [`Pictures`] says, and there are two
    /// more; else those are empty.
    pub fields: Vec<u8>,
    pub traits: Vec<u8>,
}

impl Patch {
    pub fn is_near(&self) -> bool {
        self.key.level >= NEAR_FROM
    }
}

/// Depth of the skirt, kilometres: more than any level can differ by from
/// another along an edge.
pub fn skirt_km(level: u8) -> f64 {
    (7.0 / f64::from(1u32 << level.min(8))).max(1.0)
}

/// Vertices of a patch's edge in order, anticlockwise from above.
fn rim() -> impl Iterator<Item = usize> {
    let n = QUADS + 1;
    let south = 0..QUADS;
    let east = (0..QUADS).map(move |j| j * n + QUADS);
    let north = (0..QUADS).map(move |i| QUADS * n + QUADS - i);
    let west = (0..QUADS).map(move |j| (QUADS - j) * n);
    south.chain(east).chain(north).chain(west)
}

/// The same for every patch.
pub fn indices() -> Vec<u32> {
    let n = (QUADS + 1) as u32;
    let mut out = Vec::new();
    for j in 0..QUADS as u32 {
        for i in 0..QUADS as u32 {
            let a = j * n + i;
            out.extend([a, a + 1, a + n + 1, a, a + n + 1, a + n]);
        }
    }
    let rim: Vec<u32> = rim().map(|v| v as u32).collect();
    let skirt = n * n;
    let around = rim.len() as u32;
    for k in 0..around {
        let next = (k + 1) % around;
        let (a, b) = (rim[k as usize], rim[next as usize]);
        let (below_a, below_b) = (skirt + k, skirt + next);
        out.extend([a, below_a, below_b, a, below_b, b]);
    }
    out
}

/// The mesh's vertices without the skirt: kilometres above sea level, and
/// where they lie in the planet's frame.
pub fn shape(terrain: &Terrain, key: Key) -> (Vec<f64>, Vec<DVec3>) {
    shape_of(&round(terrain, key), key)
}

/// The ground of a square, with the valleys of its sites once it is seen from near.
fn round(terrain: &Terrain, key: Key) -> Round<'_> {
    if key.level < NEAR_FROM {
        return Round::new(terrain, Vec::new());
    }
    // The corners, and what the widened net and its rivers reach beyond them.
    terrain.round(key.dir(0.5, 0.5), 0.85 * key.side_km() + 2.0)
}

fn shape_of(terrain: &Round, key: Key) -> (Vec<f64>, Vec<DVec3>) {
    let n = QUADS + 1;
    let valleys = key.level >= VALLEYS_FROM;
    let mut heights = Vec::with_capacity(n * n);
    let mut points = Vec::with_capacity(n * n);
    for j in 0..n {
        for i in 0..n {
            let d = key.dir(i as f64 / QUADS as f64, j as f64 / QUADS as f64);
            let h = terrain.spot(d, valleys).surface / 1_000.0;
            heights.push(h);
            points.push(d * (RADIUS_KM + h));
        }
    }
    (heights, points)
}

pub fn build(terrain: &Terrain, key: Key) -> Patch {
    let n = QUADS + 1;
    let terrain = &round(terrain, key);
    let (heights, points) = shape_of(terrain, key);
    let at = |k: usize| ((4 * k) as f32 + 0.5) / TEXELS as f32;
    let mut uvs: Vec<[f32; 2]> = (0..n * n).map(|v| [at(v % n), at(v / n)]).collect();
    let middle = key.dir(0.5, 0.5) * RADIUS_KM;
    let mut radius: f64 = 0.0;
    let mut positions = Vec::with_capacity(n * n + 4 * QUADS);
    for p in &points {
        radius = radius.max(p.distance(middle));
        positions.push(cube::render_f32(*p - middle));
    }
    for v in rim() {
        let p = points[v] - points[v].normalize() * skirt_km(key.level);
        positions.push(cube::render_f32(p - middle));
        uvs.push(uvs[v]);
    }
    let Pictures {
        albedo,
        normal,
        climate,
        fields,
        traits,
    } = if key.level >= NEAR_FROM {
        near::paint(terrain, key)
    } else {
        let (albedo, normal, climate) = paint(terrain, key, &heights);
        Pictures {
            albedo,
            normal,
            climate,
            fields: Vec::new(),
            traits: Vec::new(),
        }
    };
    Patch {
        key,
        middle,
        radius,
        heights,
        positions,
        uvs,
        albedo,
        normal,
        climate,
        fields,
        traits,
    }
}

/// The mesh's height at a share of the way across the patch.
pub fn mesh_height(heights: &[f64], u: f64, v: f64) -> f64 {
    let n = QUADS + 1;
    let cell = |w: f64| {
        let w = (w * QUADS as f64).clamp(0.0, QUADS as f64);
        let low = (w as usize).min(QUADS - 1);
        (low, w - low as f64)
    };
    let ((i, s), (j, t)) = (cell(u), cell(v));
    let at = |i: usize, j: usize| heights[j * n + i];
    // As the two triangles of a quad lie.
    let (a, c) = (at(i, j), at(i + 1, j + 1));
    if s >= t {
        a + (at(i + 1, j) - a) * s + (c - at(i + 1, j)) * t
    } else {
        a + (at(i, j + 1) - a) * t + (c - at(i, j + 1)) * s
    }
}

/// One texel's ground.
#[derive(Clone, Copy, Default)]
struct Texel {
    dir: DVec3,
    /// Metres above the sea of what is seen.
    surface: f64,
    /// Metres of water over the bed.
    depth: f64,
    wet: bool,
}

/// What rivers put on a texel.
#[derive(Clone, Copy, Default)]
struct Stroke {
    water: f32,
    /// How much the ground beside is watered.
    banks: f32,
}

/// Texels to spare on every side, for slopes and shores.
const SPARE: usize = 4;
const WIDE: usize = TEXELS + 2 * SPARE;
/// The cells are asked every so many texels, the land every other one.
const APART: usize = 4;
/// Under this texel size, kilometres, the sim's ground is asked at the mesh's
/// vertices alone and read between them; farther off at every other texel.
const FINE_KM: f64 = 0.12;

/// Where a column or row of the widened net lies, as a share of the patch.
fn share(k: usize) -> f64 {
    (k as f64 - SPARE as f64) / (TEXELS - 1) as f64
}

fn sample(terrain: &Round, key: Key, heights: &[f64]) -> Vec<Texel> {
    let valleys = key.level >= VALLEYS_FROM;
    let ask = |column: usize, row: usize| {
        let (u, v) = (share(column), share(row));
        let d = key.dir(u, v);
        let spot = terrain.spot(d, false);
        Texel {
            dir: d,
            surface: spot.surface,
            depth: (spot.surface - spot.height).max(0.0),
            wet: spot.wet != Wet::Dry,
        }
    };
    let mut out = vec![Texel::default(); WIDE * WIDE];
    let fine = key.side_km() / (TEXELS - 1) as f64 <= FINE_KM;
    let step = if fine { APART } else { 2 };
    for row in (0..WIDE).step_by(step) {
        for column in (0..WIDE).step_by(step) {
            out[row * WIDE + column] = ask(column, row);
        }
    }
    // Between four that agree the ground is read, at a shore it is asked.
    for row in 0..WIDE {
        for column in 0..WIDE {
            let (dx, dy) = (column % step, row % step);
            if dx == 0 && dy == 0 {
                continue;
            }
            let rows = [row - dy, (row - dy + step).min(WIDE - 1)];
            let columns = [column - dx, (column - dx + step).min(WIDE - 1)];
            let four = [0, 1, 2, 3].map(|k| out[rows[k / 2] * WIDE + columns[k % 2]]);
            let wet = four[0].wet;
            out[row * WIDE + column] = if four.iter().all(|t| t.wet == wet) {
                let (s, t) = (dx as f64 / step as f64, dy as f64 / step as f64);
                let read = |of: fn(&Texel) -> f64| {
                    let low = of(&four[0]) * (1.0 - s) + of(&four[1]) * s;
                    let high = of(&four[2]) * (1.0 - s) + of(&four[3]) * s;
                    low * (1.0 - t) + high * t
                };
                Texel {
                    dir: key.dir(share(column), share(row)),
                    surface: read(|t| t.surface),
                    depth: read(|t| t.depth),
                    wet,
                }
            } else {
                ask(column, row)
            };
        }
    }
    // Where the mesh follows a valley, the shading follows the mesh.
    if valleys {
        for row in 0..WIDE {
            for column in 0..WIDE {
                let t = &mut out[row * WIDE + column];
                if !t.wet && terrain.by_a_river(t.dir) {
                    t.surface = mesh_height(heights, share(column), share(row)) * 1_000.0;
                }
            }
        }
    }
    out
}

/// The cells' word for every texel of the widened net.
fn cells(terrain: &Round, key: Key, texel_km: f64) -> impl Fn(usize, usize) -> Cells {
    let nodes = (WIDE - 1) / APART + 1;
    let net: Vec<Cells> = (0..nodes * nodes)
        .map(|k| {
            let d = key.dir(share(APART * (k % nodes)), share(APART * (k / nodes)));
            Cells::at(terrain, d, texel_km)
        })
        .collect();
    move |column, row| {
        let low = |k: usize| (k / APART).min(nodes - 2);
        let (i, j) = (low(column), low(row));
        let part = |k: usize, low: usize| (k - APART * low) as f64 / APART as f64;
        let (s, t) = (part(column, i), part(row, j));
        let at = |i: usize, j: usize| &net[j * nodes + i];
        let near = at(i, j).towards(at(i + 1, j), s);
        near.towards(&at(i, j + 1).towards(at(i + 1, j + 1), s), t)
    }
}

/// The land of every texel: asked at every other one, read between.
fn lands(texels: &[Texel], cells: &impl Fn(usize, usize) -> Cells, texel_km: f64) -> Vec<Land> {
    let nodes = WIDE.div_ceil(2);
    let net: Vec<Land> = (0..nodes * nodes)
        .map(|k| {
            let (column, row) = (2 * (k % nodes), 2 * (k / nodes));
            let t = &texels[row * WIDE + column];
            Land::at(&cells(column, row), t.dir, t.surface, texel_km)
        })
        .collect();
    (0..WIDE * WIDE)
        .map(|k| {
            let (column, row) = (k % WIDE, k / WIDE);
            let at = |c: usize, r: usize| &net[r / 2 * nodes + c / 2];
            let (dx, dy) = (column % 2, row % 2);
            let t = &texels[k];
            // Of four the two opposite are enough for one in their middle.
            at(column - dx, row - dy).between(at(column + dx, row + dy), t.dir, t.surface)
        })
        .collect()
}

/// Texels from each texel to the nearest that is `wanted`, up to the spare.
fn away(texels: &[Texel], wanted: bool) -> Vec<f64> {
    let mut out: Vec<f64> = texels
        .iter()
        .map(|t| if t.wet == wanted { 0.0 } else { SPARE as f64 })
        .collect();
    let mut sweep = |k: usize, column: usize, row: usize, way: isize| {
        let mut best = out[k];
        for (dx, dy, cost) in [(-1, 0, 1.0), (0, -1, 1.0), (-1, -1, 1.414), (1, -1, 1.414)] {
            let x = column as isize + way * dx;
            let y = row as isize + way * dy;
            if (0..WIDE as isize).contains(&x) && (0..WIDE as isize).contains(&y) {
                best = best.min(out[y as usize * WIDE + x as usize] + cost);
            }
        }
        out[k] = best;
    };
    for row in 0..WIDE {
        for column in 0..WIDE {
            sweep(row * WIDE + column, column, row, 1);
        }
    }
    for row in (0..WIDE).rev() {
        for column in (0..WIDE).rev() {
            sweep(row * WIDE + column, column, row, -1);
        }
    }
    out
}

fn strokes(terrain: &Round, key: Key) -> Vec<Stroke> {
    let mut out = vec![Stroke::default(); TEXELS * TEXELS];
    let texel_km = key.side_km() / (TEXELS - 1) as f64;
    let middle = key.dir(0.5, 0.5);
    let cap = 2.0 * (key.angle() / 2.0).sin();
    let count = f64::from(1u32 << key.level);
    // A texel's place in the face, from the patch's first.
    let texel = |d: DVec3| {
        cube::on_face(key.face, d).map(|[s, t]| {
            let at = |w: f64, first: u32| (w * count - f64::from(first)) * (TEXELS - 1) as f64;
            [at(s, key.x), at(t, key.y)]
        })
    };
    for river in &terrain.terrain.rivers {
        let Some(look) = stroke_of(river, texel_km) else {
            continue;
        };
        let near = cap + river.reach + look.halo_km / RADIUS_KM;
        if river.middle.distance_squared(middle) > near * near {
            continue;
        }
        let way: Vec<Option<[f64; 2]>> = river.way.iter().map(|p| texel(*p)).collect();
        for pair in way.windows(2) {
            if let (Some(a), Some(b)) = (pair[0], pair[1]) {
                brush(&mut out, a, b, texel_km, look);
            }
        }
    }
    out
}

#[derive(Clone, Copy)]
struct Brush {
    half_km: f64,
    strength: f64,
    halo_km: f64,
    watering: f64,
}

/// A river is drawn wider than it is where it would vanish between the texels,
/// and fainter for it.
fn stroke_of(river: &River, texel_km: f64) -> Option<Brush> {
    let (least, firm, halo_km, watering): (f64, f64, f64, f64) = match river.flow {
        Flow::GreatRiver => (1.25, 0.92, 7.0, 1.0),
        Flow::River => (0.85, 0.78, 4.5, 0.85),
        Flow::Stream => (0.6, 0.45, 2.5, 0.55),
        Flow::Brook | Flow::Wash => (0.4, 0.25, 1.0, 0.3),
    };
    let too_small = match river.flow {
        Flow::Brook | Flow::Wash => texel_km > 0.15,
        Flow::Stream => texel_km > 1.6,
        Flow::River => texel_km > 7.0,
        Flow::GreatRiver => false,
    };
    if too_small {
        return None;
    }
    let width = river.width_km();
    let least = least * (1.0 + 0.7 * colour::nearness(texel_km));
    let drawn = width.max(least * texel_km);
    let strength = firm + (1.0 - firm) * (width / drawn);
    Some(Brush {
        half_km: drawn / 2.0,
        strength,
        halo_km: halo_km.max(drawn),
        watering,
    })
}

fn brush(out: &mut [Stroke], a: [f64; 2], b: [f64; 2], texel_km: f64, look: Brush) {
    let reach = look.halo_km.max(look.half_km + texel_km) / texel_km;
    let limit = (TEXELS - 1) as f64;
    let range = |low: f64, high: f64| {
        let low = (low - reach).ceil().max(0.0);
        let high = (high + reach).floor().min(limit);
        (low <= high).then_some(low as usize..=high as usize)
    };
    let (Some(columns), Some(rows)) = (
        range(a[0].min(b[0]), a[0].max(b[0])),
        range(a[1].min(b[1]), a[1].max(b[1])),
    ) else {
        return;
    };
    let ab = [b[0] - a[0], b[1] - a[1]];
    let long = (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-12);
    for row in rows {
        for column in columns.clone() {
            let ap = [column as f64 - a[0], row as f64 - a[1]];
            let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / long).clamp(0.0, 1.0);
            let off = [ap[0] - ab[0] * t, ap[1] - ab[1] * t];
            let away_km = (off[0] * off[0] + off[1] * off[1]).sqrt() * texel_km;
            let cover = ((look.half_km - away_km) / texel_km + 0.5).clamp(0.0, 1.0);
            let banks = (1.0 - away_km / look.halo_km).max(0.0) * look.watering;
            let stroke = &mut out[row * TEXELS + column];
            stroke.water = stroke.water.max((cover * look.strength) as f32);
            stroke.banks = stroke.banks.max(banks as f32);
        }
    }
}

pub(super) fn byte(v: f64) -> u8 {
    (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

pub(super) fn srgb(linear: f64) -> u8 {
    let v = linear.clamp(0.0, 1.0);
    byte(if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    })
}

fn paint(terrain: &Round, key: Key, heights: &[f64]) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let texels = sample(terrain, key, heights);
    let strokes = strokes(terrain, key);
    let texel_km = key.side_km() / (TEXELS - 1) as f64;
    let near = colour::nearness(texel_km);
    let bytes = TEXELS * TEXELS * 4;
    let (mut albedo, mut normal, mut climate) = (
        Vec::with_capacity(bytes),
        Vec::with_capacity(bytes),
        Vec::with_capacity(bytes),
    );
    let cells = cells(terrain, key, texel_km);
    let lands = lands(&texels, &cells, texel_km);
    let (to_water, to_land) = (away(&texels, true), away(&texels, false));
    let raised = |k: usize, steep: f64| {
        let t: &Texel = &texels[k];
        t.dir * (RADIUS_KM + steep * t.surface / 1_000.0)
    };
    // How far from the water a texel lies, 0..=1.
    let inland = |k: usize| (to_water[k] / SPARE as f64).clamp(0.0, 1.0);
    // For the shading alone: with the drawn hills.
    let worked = |k: usize| {
        let (t, land) = (&texels[k], &lands[k]);
        let ridge = if t.wet { 0.0 } else { land.raised * inland(k) };
        t.dir * (RADIUS_KM + (STEEPER * t.surface + ridge) / 1_000.0)
    };
    for row in SPARE..SPARE + TEXELS {
        for column in SPARE..SPARE + TEXELS {
            let k = row * WIDE + column;
            let here = texels[k];
            let across = worked(k + 1) - worked(k - 1);
            let up = worked(k + WIDE) - worked(k - WIDE);
            let slope = across.cross(up).normalize();
            // A dry texel's steepness is that of the land: the water's level
            // beside it would call every shore a cliff.
            let level = |k: usize| {
                if texels[k].wet && !here.wet {
                    here.surface
                } else {
                    texels[k].surface
                }
            };
            let rise = |a: usize, b: usize| (level(a) - level(b)) / 1_000.0;
            let span = (raised(k + 1, 0.0) - raised(k - 1, 0.0)).length();
            let steep = rise(k + 1, k - 1).hypot(rise(k + WIDE, k - WIDE)) / span;
            // Three by three, the middle heaviest: a shore without stairs.
            let mut wet = 0.0;
            for (dy, weight) in [(0, 1.0), (1, 2.0), (2, 1.0)] {
                let at = (row + dy - 1) * WIDE + column;
                let line = [at - 1, at, at + 1].map(|i| f64::from(u8::from(texels[i].wet)));
                wet += weight * (line[0] + 2.0 * line[1] + line[2]) / 16.0;
            }
            let stroke = strokes[(row - SPARE) * TEXELS + column - SPARE];
            let land = &lands[k];
            let water = wet.max(f64::from(stroke.water));
            // Steep faces of the drawn hills show their rock too.
            let face = (slope.cross(here.dir).length() - 0.12).max(0.0) * 0.45 * near;
            let (mut ground, wood) = colour::ground(land, steep + face, f64::from(stroke.banks));
            // A beach some hundred metres wide, not everywhere the same.
            let beach_km = 0.12 + 0.3 * (land.sandy + land.stony).abs().min(1.0);
            let beach_km = beach_km.max(0.8 * texel_km);
            let beach = near * (1.0 - (to_water[k] - 0.5) * texel_km / beach_km).clamp(0.0, 1.0);
            if beach > 0.0 && !here.wet {
                ground = ground.lerp(colour::shore(land, steep), beach);
            }
            let depth = if here.wet { here.depth } else { 0.0 };
            // A shore belongs to the sea or lake beside it, not to a river.
            let under = if here.wet || wet > f64::from(stroke.water) {
                let off = (to_land[k] - 0.5).max(0.0) * texel_km;
                let far = if to_land[k] >= SPARE as f64 { 1e3 } else { off };
                colour::water(depth, far, here.dir, texel_km)
            } else {
                colour::river(land)
            };
            let seen = ground.lerp(under, water.clamp(0.0, 1.0));
            albedo.extend([srgb(seen.x), srgb(seen.y), srgb(seen.z), byte(water)]);
            // Near by, level at the shore: a bank shaded as a wall draws a dark
            // ragged line round every water.
            let level = 1.0 - near * (1.0 - inland(k));
            let lean = cube::render(slope - here.dir) * (1.0 - water) * level;
            // Over water the fourth byte tells the depth, over land how much
            // of a crest it is: snow lies in the hollows.
            let fourth = if here.wet {
                (depth / 400.0).clamp(0.0, 1.0).sqrt()
            } else {
                land.exposed - 0.25 * wood * near * (land.exposed - 0.5)
            };
            normal.extend([
                byte(0.5 + lean.x),
                byte(0.5 + lean.y),
                byte(0.5 + lean.z),
                byte(fourth),
            ]);
            climate.extend(land.warmth.map(|t| byte((t + 40.0) / 80.0)));
        }
    }
    (albedo, normal, climate)
}

/// The picture of `side` texels a side and its smaller copies, one after the
/// other, down to one texel.
pub fn with_mips(picture: Vec<u8>, side: usize, srgb_colour: bool) -> (Vec<u8>, u32) {
    let to_linear = |b: u8| {
        let v = f32::from(b) / 255.0;
        if srgb_colour { v.powf(2.2) } else { v }
    };
    let from_linear = |v: f32| {
        let v = if srgb_colour { v.powf(1.0 / 2.2) } else { v };
        (v * 255.0 + 0.5) as u8
    };
    let mut all = picture;
    let (mut size, mut start, mut levels) = (side, 0, 1);
    while size > 1 {
        let next = size / 2;
        let mut small = Vec::with_capacity(next * next * 4);
        for y in 0..next {
            for x in 0..next {
                for c in 0..4 {
                    let at = |dx: usize, dy: usize| {
                        all[start + ((2 * y + dy) * size + 2 * x + dx) * 4 + c]
                    };
                    let four = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
                    small.push(if c < 3 {
                        from_linear(four.map(to_linear).iter().sum::<f32>() / 4.0)
                    } else {
                        (four.map(u16::from).iter().sum::<u16>() / 4) as u8
                    });
                }
            }
        }
        start = all.len();
        all.extend(small);
        size = next;
        levels += 1;
    }
    (all, levels)
}
