//! One square of the ground: its mesh and its three pictures, made off the
//! main thread as a pure function of the terrain and the square.
//!
//! The mesh lies on the sim's surface, water flat on its own level. A skirt
//! hangs from its edge, so that a neighbour of another level leaves no gap.
//!
//! `approximate`: colour, snow and the drawing of rivers are made for the eye
//! from the sim's cells and rivers; detail below a cell is noise. Shading
//! makes slopes steeper than they are.

use bevy::math::{DVec3, Vec3};
use kepler_sim::planet::{Flow, RADIUS_KM, Wet};

use super::colour::{self, Land};
use super::cube::{self, Key, sim};
use super::data::{River, Terrain};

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
    let (heights, points) = shape(terrain, key);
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
    let (albedo, normal, climate) = paint(terrain, key, &heights);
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

/// With one texel to spare on every side, for slopes and soft shores.
const WIDE: usize = TEXELS + 2;

fn sample(terrain: &Terrain, key: Key, heights: &[f64]) -> Vec<Texel> {
    let valleys = key.level >= VALLEYS_FROM;
    let mut out = Vec::with_capacity(WIDE * WIDE);
    for row in 0..WIDE {
        for column in 0..WIDE {
            let share = |k: usize| (k as f64 - 1.0) / (TEXELS - 1) as f64;
            let (u, v) = (share(column), share(row));
            let d = key.dir(u, v);
            let spot = terrain.planet.relief(sim(d));
            let wet = spot.wet != Wet::Dry;
            let mut surface = spot.surface;
            // Where the mesh follows a valley, the shading follows the mesh.
            if valleys && !wet && terrain.by_a_river(d) {
                surface = mesh_height(heights, u, v) * 1_000.0;
            }
            out.push(Texel {
                dir: d,
                surface,
                depth: (spot.surface - spot.height).max(0.0),
                wet,
            });
        }
    }
    out
}

fn strokes(terrain: &Terrain, key: Key) -> Vec<Stroke> {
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
    for river in &terrain.rivers {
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

fn byte(v: f64) -> u8 {
    (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

fn srgb(linear: f64) -> u8 {
    let v = linear.clamp(0.0, 1.0);
    byte(if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    })
}

fn paint(terrain: &Terrain, key: Key, heights: &[f64]) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let texels = sample(terrain, key, heights);
    let strokes = strokes(terrain, key);
    let texel_km = key.side_km() / (TEXELS - 1) as f64;
    let bytes = TEXELS * TEXELS * 4;
    let (mut albedo, mut normal, mut climate) = (
        Vec::with_capacity(bytes),
        Vec::with_capacity(bytes),
        Vec::with_capacity(bytes),
    );
    let raised = |k: usize, steep: f64| {
        let t: &Texel = &texels[k];
        t.dir * (RADIUS_KM + steep * t.surface / 1_000.0)
    };
    let lands: Vec<Land> = texels
        .iter()
        .map(|t| Land::at(terrain, t.dir, t.surface, texel_km))
        .collect();
    // For the shading alone: ridges and gullies on dry ground.
    let worked = |k: usize| {
        let (t, land) = (&texels[k], &lands[k]);
        let ridge = if t.wet {
            0.0
        } else {
            land.ridges * land.relief_m
        };
        t.dir * (RADIUS_KM + (STEEPER * t.surface + ridge) / 1_000.0)
    };
    for row in 1..=TEXELS {
        for column in 1..=TEXELS {
            let k = row * WIDE + column;
            let here = texels[k];
            let across = worked(k + 1) - worked(k - 1);
            let up = worked(k + WIDE) - worked(k - WIDE);
            let slope = across.cross(up).normalize();
            let rise = |a: usize, b: usize| (texels[a].surface - texels[b].surface) / 1_000.0;
            let span = (raised(k + 1, 0.0) - raised(k - 1, 0.0)).length();
            let steep = rise(k + 1, k - 1).hypot(rise(k + WIDE, k - WIDE)) / span;
            // Three by three, the middle heaviest: a shore without stairs.
            let mut wet = 0.0;
            for (dy, weight) in [(0, 1.0), (1, 2.0), (2, 1.0)] {
                let at = (row + dy - 1) * WIDE + column;
                let line = [at - 1, at, at + 1].map(|i| f64::from(u8::from(texels[i].wet)));
                wet += weight * (line[0] + 2.0 * line[1] + line[2]) / 16.0;
            }
            let stroke = strokes[(row - 1) * TEXELS + column - 1];
            let land = &lands[k];
            let water = wet.max(f64::from(stroke.water));
            let ground = colour::ground(land, steep, f64::from(stroke.banks));
            let depth = if here.wet { here.depth } else { 0.0 };
            // A shore belongs to the sea or lake beside it, not to a river.
            let under = if here.wet || wet > f64::from(stroke.water) {
                colour::water(depth, here.dir, texel_km)
            } else {
                colour::river(land)
            };
            let seen = ground.lerp(under, water.clamp(0.0, 1.0));
            albedo.extend([srgb(seen.x), srgb(seen.y), srgb(seen.z), byte(water)]);
            let lean = cube::render(slope - here.dir) * (1.0 - water);
            let deep = (depth / 400.0).clamp(0.0, 1.0).sqrt();
            normal.extend([
                byte(0.5 + lean.x),
                byte(0.5 + lean.y),
                byte(0.5 + lean.z),
                byte(deep),
            ]);
            climate.extend(land.warmth.map(|t| byte((t + 40.0) / 80.0)));
        }
    }
    (albedo, normal, climate)
}

/// The picture and its smaller copies, one after the other, down to one texel.
pub fn with_mips(picture: Vec<u8>, srgb_colour: bool) -> (Vec<u8>, u32) {
    let to_linear = |b: u8| {
        let v = f32::from(b) / 255.0;
        if srgb_colour { v.powf(2.2) } else { v }
    };
    let from_linear = |v: f32| {
        let v = if srgb_colour { v.powf(1.0 / 2.2) } else { v };
        (v * 255.0 + 0.5) as u8
    };
    let mut all = picture;
    let (mut size, mut start, mut levels) = (TEXELS, 0, 1);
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
