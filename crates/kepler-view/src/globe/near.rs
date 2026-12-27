//! The pictures of a square seen from below some 200 km. Here a texel holds no
//! finished colour but what the ground is like: how far the water is, how
//! steep, how wooded. ground.wesl draws the woods, gullies, beaches and dunes
//! from it, as fine as the screen shows them and the same from every height.
//!
//! What the sim knows is kept to the metre as well as a texel can: distances to
//! shores and rivers are measured to their lines, not counted in texels.

use bevy::math::{DVec2, DVec3};
use kepler_sim::planet::{Flow, RADIUS_KM};

use super::colour::{self, Cells, Land};
use super::cube::{self, Key};
use super::dale::Round;
use super::data::River;
use super::noise::smooth;
use super::patch::{TEXELS, VALLEYS_FROM, byte, srgb};

/// The first level drawn this way.
pub const NEAR_FROM: u8 = 5;
/// Texels along one side of the pictures of what changes slowly.
pub const COARSE: usize = (TEXELS - 1) / APART + 1;

/// Texels to spare on every side: so far a shore outside is heard.
const SPARE: usize = 12;
const WIDE: usize = TEXELS + 2 * SPARE;
/// The cells are asked every so many texels.
const APART: usize = 4;
/// So far from a river its distance is told, kilometres.
const HALO_KM: f64 = 1.5;
/// How high the ground stands beside a river's level floor, metres, where the
/// sim's own ground is flat: for the shading alone.
const BLUFF_M: f64 = 46.0;

/// What the fragment shader needs to know to read a square's pictures.
#[derive(Clone, Copy, Debug)]
pub struct Reading {
    /// Along the picture's sides, on the ground, in the planet's frame.
    pub right: DVec3,
    pub up: DVec3,
    pub texel_km: f64,
    /// Kilometres at which a distance to a shore or a river reads one half.
    pub shore_km: f64,
    pub river_km: f64,
}

pub fn reading(key: Key) -> Reading {
    let along = |a: [f64; 2], b: [f64; 2]| (key.dir(b[0], b[1]) - key.dir(a[0], a[1])).normalize();
    let texel_km = key.side_km() / (TEXELS - 1) as f64;
    Reading {
        right: along([0.0, 0.5], [1.0, 0.5]),
        up: along([0.5, 0.0], [0.5, 1.0]),
        texel_km,
        shore_km: 3.0 * texel_km,
        river_km: (2.0 * texel_km).max(0.1),
    }
}

pub struct Pictures {
    /// The open ground's colour (sRGB), and how much wood it bears.
    pub albedo: Vec<u8>,
    /// How the ground leans, and the depth of water.
    pub normal: Vec<u8>,
    /// Warmth of the four seasons, `COARSE` a side.
    pub climate: Vec<u8>,
    /// Distance to the shore and to the river, how wide that is, and on which
    /// side of it the texel lies.
    pub fields: Vec<u8>,
    /// How hilly, how much of a sand sea, how damp and how steep, `COARSE` a side.
    pub traits: Vec<u8>,
}

/// Where a column or row of the widened net lies, as a share of the patch.
fn share(k: usize) -> f64 {
    (k as f64 - SPARE as f64) / (TEXELS - 1) as f64
}

/// A number from anywhere pressed into -1..=1, finest about 0.
fn pressed(v: f64, half: f64) -> f64 {
    v / (v.abs() + half)
}

/// Values on a net wider than the patch, read between its nodes by a smooth
/// curve through them.
struct Net {
    step: usize,
    side: usize,
}

impl Net {
    fn new(step: usize) -> Self {
        Self {
            step,
            side: (WIDE - 1) / step + 3,
        }
    }

    fn ask<T>(&self, key: Key, of: impl Fn(DVec3) -> T) -> Vec<T> {
        let at = |k: usize| (k as f64 - 1.0) * self.step as f64 - SPARE as f64;
        let side = |k: usize| at(k) / (TEXELS - 1) as f64;
        (0..self.side * self.side)
            .map(|k| of(key.dir(side(k % self.side), side(k / self.side))))
            .collect()
    }

    /// The first of the four nodes about a texel and their weights.
    fn weights(&self) -> Vec<(usize, [f64; 4])> {
        (0..WIDE)
            .map(|k| {
                let low = (k / self.step).min(self.side - 4);
                let t = (k - low * self.step) as f64 / self.step as f64;
                let (t2, t3) = (t * t, t * t * t);
                let w = [
                    -0.5 * t3 + t2 - 0.5 * t,
                    1.5 * t3 - 2.5 * t2 + 1.0,
                    -1.5 * t3 + 2.0 * t2 + 0.5 * t,
                    0.5 * t3 - 0.5 * t2,
                ];
                (low, w)
            })
            .collect()
    }

    fn read(&self, nodes: &[f64]) -> Vec<f64> {
        let weights = self.weights();
        let mut lines = Vec::with_capacity(self.side * WIDE);
        for row in nodes.chunks_exact(self.side) {
            lines.extend(weights.iter().map(|(low, w)| {
                let four = &row[*low..*low + 4];
                four.iter().zip(w).map(|(v, w)| v * w).sum::<f64>()
            }));
        }
        let mut out = Vec::with_capacity(WIDE * WIDE);
        for (low, w) in &weights {
            for column in 0..WIDE {
                let four = (0..4).map(|k| lines[(low + k) * WIDE + column] * w[k]);
                out.push(four.sum::<f64>());
            }
        }
        out
    }
}

/// The sim's ground at every texel of the widened net.
struct Shape {
    /// Metres above the sea of the land the shading shows: its great slopes in
    /// full, and of its hummocks only a part, for ground.wesl cuts gullies.
    shaded: Vec<f64>,
    /// Metres the ground stands over the water that reaches here; below 0 it is
    /// under it.
    over: Vec<f64>,
    /// Metres above the sea of what is seen.
    surface: Vec<f64>,
}

/// How much of the sim's own small hills the shading shows.
const HUMMOCKS: f64 = 0.35;
/// Dry land where no water is anywhere near, metres.
const NO_WATER_M: f64 = 60.0;

/// Ground this near to the water's level, metres, may hide an islet or a pool.
const SHOAL_M: f64 = 8.0;

fn shape(terrain: &Round, key: Key) -> Shape {
    let valleys = key.level >= VALLEYS_FROM;
    let texel_km = key.side_km() / (TEXELS - 1) as f64;
    // The sim's finest waves are 200 m long.
    let mut net = Net::new(if texel_km > 0.06 { 2 } else { 4 });
    let mut bare = net.ask(key, |d| terrain.bare(d));
    let under = |b: &(f64, Option<f64>)| b.1.is_some_and(|l| b.0 < l);
    if net.step == 4 && bare.iter().any(under) && !bare.iter().all(under) {
        // A shore is followed more closely.
        net = Net::new(2);
        bare = net.ask(key, |d| terrain.bare(d));
    }
    let above: Vec<f64> = bare
        .iter()
        .map(|(h, level)| level.map_or(NO_WATER_M, |l| (h - l).min(NO_WATER_M)))
        .collect();
    let raw: Vec<f64> = bare.iter().map(|b| b.0).collect();
    let mut over = net.read(&above);
    // Close to the water's level the sim is asked itself, or the shore would move
    // a little with every level and islets would come and go.
    for row in 0..WIDE {
        for column in 0..WIDE {
            let four = [0, 1, net.side, net.side + 1]
                .map(|off| (row / net.step + 1) * net.side + column / net.step + 1 + off)
                .map(|n| above[n.min(above.len() - 1)]);
            let (low, high) = four
                .iter()
                .fold((f64::MAX, f64::MIN), |(l, h), m| (l.min(*m), h.max(*m)));
            if low < SHOAL_M && high > -SHOAL_M {
                let (h, level) = terrain.bare(key.dir(share(column), share(row)));
                over[row * WIDE + column] = level.map_or(NO_WATER_M, |l| (h - l).min(NO_WATER_M));
            }
        }
    }
    let ground = if valleys {
        let k = std::cell::Cell::new(0);
        let cut = net.ask(key, |d| {
            let i = k.replace(k.get() + 1);
            if terrain.by_a_river(d) && !under(&bare[i]) {
                terrain.spot(d, true).surface
            } else {
                raw[i]
            }
        });
        net.read(&cut)
    } else {
        net.read(&raw)
    };
    let surface: Vec<f64> = ground
        .iter()
        .zip(&over)
        .map(|(g, over)| if *over < 0.0 { g - over } else { *g })
        .collect();
    let wide = Net::new(4);
    let broad = wide.read(&wide.ask(key, |d| terrain.broad(d)));
    let shaded = surface
        .iter()
        .zip(&broad)
        .map(|(s, b)| b + HUMMOCKS * (s - b))
        .collect();
    Shape {
        shaded,
        over,
        surface,
    }
}

/// Where the texels of the widened net lie on the flat, kilometres from the
/// patch's middle.
struct Flat {
    middle: DVec3,
    right: DVec3,
    up: DVec3,
    at: Vec<DVec2>,
}

impl Flat {
    fn new(key: Key) -> Self {
        let middle = key.dir(0.5, 0.5);
        let right = (key.dir(1.0, 0.5) - key.dir(0.0, 0.5)).normalize();
        let mut flat = Self {
            middle,
            right,
            up: middle.cross(right),
            at: Vec::with_capacity(WIDE * WIDE),
        };
        for row in 0..WIDE {
            for column in 0..WIDE {
                let p = flat.of(key.dir(share(column), share(row)));
                flat.at.push(p);
            }
        }
        flat
    }

    fn of(&self, d: DVec3) -> DVec2 {
        let d = d / d.dot(self.middle);
        DVec2::new(d.dot(self.right), d.dot(self.up)) * RADIUS_KM
    }
}

fn to_piece(p: DVec2, [a, b]: [DVec2; 2]) -> f64 {
    let along = b - a;
    let t = (p - a).dot(along) / along.length_squared().max(1e-18);
    p.distance(a + along * t.clamp(0.0, 1.0))
}

/// Kilometres to the shore from every texel, below 0 on the water, at most the
/// spare's width: the line where the ground meets the water's level.
fn shore(over: &[f64], flat: &Flat, texel_km: f64) -> Vec<f64> {
    let most = SPARE as f64 * texel_km;
    let mut pieces: Vec<[DVec2; 2]> = Vec::new();
    let mut nearest = vec![u32::MAX; WIDE * WIDE];
    let mut far = vec![most; WIDE * WIDE];
    for row in 0..WIDE - 1 {
        for column in 0..WIDE - 1 {
            let k = row * WIDE + column;
            let corners = [k, k + 1, k + WIDE + 1, k + WIDE];
            let wet = corners.map(|c| over[c] < 0.0);
            if wet.iter().all(|w| *w == wet[0]) {
                continue;
            }
            // Where the line crosses the sides of this little square.
            let mut ends = Vec::with_capacity(4);
            for side in 0..4 {
                let (a, b) = (corners[side], corners[(side + 1) % 4]);
                if wet[side] != wet[(side + 1) % 4] {
                    ends.push(flat.at[a].lerp(flat.at[b], over[a] / (over[a] - over[b])));
                }
            }
            for pair in ends.as_chunks::<2>().0 {
                let piece = [pair[0], pair[1]];
                for c in corners {
                    let away = to_piece(flat.at[c], piece);
                    if away < far[c] {
                        (far[c], nearest[c]) = (away, pieces.len() as u32);
                    }
                }
                pieces.push(piece);
            }
        }
    }
    if !pieces.is_empty() {
        // Each asks the neighbours which piece is nearest to them.
        let mut ask = |k: usize, around: [isize; 4]| {
            for off in around {
                let m = nearest[(k as isize + off) as usize];
                if m != u32::MAX && m != nearest[k] {
                    let away = to_piece(flat.at[k], pieces[m as usize]);
                    if away < far[k] {
                        (far[k], nearest[k]) = (away, m);
                    }
                }
            }
        };
        let w = WIDE as isize;
        for row in 1..WIDE - 1 {
            for column in 1..WIDE - 1 {
                ask(row * WIDE + column, [-1, -w, -w - 1, 1 - w]);
            }
            for column in (1..WIDE - 1).rev() {
                ask(row * WIDE + column, [1, -w, -w - 1, 1 - w]);
            }
        }
        for row in (1..WIDE - 1).rev() {
            for column in (1..WIDE - 1).rev() {
                ask(row * WIDE + column, [1, w, w + 1, w - 1]);
            }
            for column in 1..WIDE - 1 {
                ask(row * WIDE + column, [-1, w, w + 1, w - 1]);
            }
        }
    }
    far.iter()
        .zip(over)
        .map(|(far, over)| if *over < 0.0 { -far } else { *far })
        .collect()
}

/// What rivers say about a texel.
#[derive(Clone, Copy)]
struct Bank {
    /// Kilometres to the nearest river's edge, below 0 on it.
    off: f64,
    /// Half its width.
    half: f64,
    /// 0 on the level floor beside it to 1 on the ground above.
    risen: f64,
    /// How much the ground is watered.
    green: f64,
    /// Where across the river: -1 on its right bank to 1 on its left.
    across: f64,
}

/// How far a river's level floor and the slope behind it reach, and how far it
/// waters the ground, kilometres.
fn valley(river: &River) -> (f64, f64, f64) {
    let half = river.width_km() / 2.0;
    match river.flow {
        Flow::GreatRiver => (0.25 + 2.0 * half, 0.7, 1.4),
        Flow::River => (0.16 + 2.0 * half, 0.55, 1.1),
        Flow::Stream => (0.06 + 2.0 * half, 0.4, 0.6),
        Flow::Brook | Flow::Wash => (0.02, 0.26, 0.3),
    }
}

/// Whether a river of this size is drawn at all on texels of this one.
fn shown(flow: Flow, texel_km: f64) -> bool {
    match flow {
        Flow::Brook | Flow::Wash => texel_km < 0.15,
        _ => true,
    }
}

/// Rounding a river's corners moves it no further than this, kilometres, and no
/// further than a quarter of its width.
const ROUNDED_KM: f64 = 0.02;

/// The river's way with its corners rounded: through all of the sim's points.
fn rounded(river: &River, parts: usize) -> Vec<DVec3> {
    let way = &river.way;
    let most = (0.25 * river.width_km()).min(ROUNDED_KM) / RADIUS_KM;
    let last = way.len() - 1;
    let mut out = Vec::with_capacity(last * parts + 1);
    for k in 0..last {
        let [a, b, c, d] = [k.saturating_sub(1), k, k + 1, (k + 2).min(last)].map(|i| way[i]);
        for part in 0..parts {
            let t = part as f64 / parts as f64;
            let curve = b * 2.0
                + (c - a) * t
                + (a * 2.0 - b * 5.0 + c * 4.0 - d) * (t * t)
                + (b * 3.0 - a - c * 3.0 + d) * (t * t * t);
            let straight = b.lerp(c, t);
            out.push(straight + (curve * 0.5 - straight).clamp_length_max(most));
        }
    }
    out.push(way[last]);
    out
}

fn banks(terrain: &Round, key: Key, flat: &Flat) -> Vec<Bank> {
    let texel_km = key.side_km() / (TEXELS - 1) as f64;
    let mut out = vec![
        Bank {
            off: HALO_KM,
            half: 0.0,
            risen: 1.0,
            green: 0.0,
            across: 0.0,
        };
        WIDE * WIDE
    ];
    let size = key.angle() * (WIDE as f64 / TEXELS as f64);
    let count = f64::from(1u32 << key.level);
    // A point's place in the net.
    let place = |d: DVec3| {
        cube::on_face(key.face, d).map(|[s, t]| {
            let at = |w: f64, first: u32| {
                (w * count - f64::from(first)) * (TEXELS - 1) as f64 + SPARE as f64
            };
            [at(s, key.x), at(t, key.y)]
        })
    };
    // Squares are narrower towards a face's corners.
    let reach = 1.5 * HALO_KM / texel_km + 2.0;
    let range = |a: f64, b: f64| {
        let low = (a.min(b) - reach).max(0.0);
        let high = (a.max(b) + reach).min((WIDE - 1) as f64);
        (low <= high).then_some(low as usize..=high as usize)
    };
    for river in &terrain.rivers(flat.middle, size) {
        let near = size + river.reach + (HALO_KM + river.width_km()) / RADIUS_KM;
        if !shown(river.flow, texel_km) || river.middle.distance_squared(flat.middle) > near * near
        {
            continue;
        }
        let half = river.width_km() / 2.0;
        let (floor, side, waters) = valley(river);
        let way = rounded(river, if texel_km < 0.06 { 3 } else { 1 });
        for pair in way.windows(2) {
            let (Some(a), Some(b)) = (place(pair[0]), place(pair[1])) else {
                continue;
            };
            let (Some(columns), Some(rows)) = (range(a[0], b[0]), range(a[1], b[1])) else {
                continue;
            };
            let piece = [flat.of(pair[0]), flat.of(pair[1])];
            for row in rows {
                for column in columns.clone() {
                    let k = row * WIDE + column;
                    let off = to_piece(flat.at[k], piece) - half;
                    if off >= HALO_KM {
                        continue;
                    }
                    let bank = &mut out[k];
                    if off < bank.off {
                        (bank.off, bank.half) = (off, half);
                        let side = (piece[1] - piece[0]).perp_dot(flat.at[k] - piece[0]);
                        let from_middle = (off + half) * side.signum();
                        bank.across = (from_middle / (half + 0.03)).clamp(-1.0, 1.0);
                    }
                    bank.risen = bank.risen.min(smooth(floor, floor + side, off));
                    bank.green = bank.green.max(1.0 - off.max(0.0) / waters);
                }
            }
        }
    }
    out
}

pub fn paint(terrain: &Round, key: Key) -> Pictures {
    let read = reading(key);
    let texel_km = read.texel_km;
    let shape = shape(terrain, key);
    let flat = Flat::new(key);
    let shore = shore(&shape.over, &flat, texel_km);
    let banks = banks(terrain, key, &flat);

    let nodes = (WIDE - 1) / APART + 1;
    let cells: Vec<Cells> = (0..nodes * nodes)
        .map(|k| {
            let d = key.dir(share(APART * (k % nodes)), share(APART * (k / nodes)));
            Cells::at(terrain, d, texel_km)
        })
        .collect();

    // The open ground's colour and the woods change over some hundred metres.
    let step = match texel_km {
        t if t < 0.06 => 4,
        t if t < 0.12 => 2,
        _ => 1,
    };
    let across = (TEXELS - 1) / step + 1;
    let ground: Vec<(DVec3, f64)> = (0..across * across)
        .map(|n| {
            let (column, row) = (SPARE + step * (n % across), SPARE + step * (n / across));
            let k = row * WIDE + column;
            let low = |v: usize| (v / APART).min(nodes - 2);
            let (i, j) = (low(column), low(row));
            let part = |v: usize, low: usize| (v - APART * low) as f64 / APART as f64;
            let (s, t) = (part(column, i), part(row, j));
            let line = |j: usize| cells[j * nodes + i].towards(&cells[j * nodes + i + 1], s);
            let here = line(j).towards(&line(j + 1), t);
            let dir = key.dir(share(column), share(row));
            let land = Land::plain(&here, dir, shape.surface[k], texel_km);
            colour::open(&land, banks[k].green.max(0.0))
        })
        .collect();
    let ground = |column: usize, row: usize| {
        let low = |v: usize| (v / step).min(across - 2);
        let (i, j) = (low(column), low(row));
        let part = |v: usize, low: usize| (v - step * low) as f64 / step as f64;
        let (s, t) = (part(column, i), part(row, j));
        let line = |j: usize| {
            let (a, b) = (ground[j * across + i], ground[j * across + i + 1]);
            (a.0.lerp(b.0, s), a.1 + (b.1 - a.1) * s)
        };
        let (a, b) = (line(j), line(j + 1));
        (a.0.lerp(b.0, t), a.1 + (b.1 - a.1) * t)
    };

    let risen = |k: usize| shape.shaded[k] + BLUFF_M * banks[k].risen;
    let count = TEXELS * TEXELS * 4;
    let mut out = Pictures {
        albedo: Vec::with_capacity(count),
        normal: Vec::with_capacity(count),
        climate: Vec::with_capacity(COARSE * COARSE * 4),
        fields: Vec::with_capacity(count),
        traits: Vec::with_capacity(COARSE * COARSE * 4),
    };
    let signed = |v: f64| byte(0.5 + 0.5 * v);
    for row in SPARE..SPARE + TEXELS {
        for column in SPARE..SPARE + TEXELS {
            let k = row * WIDE + column;
            let (colour, wood) = ground(column - SPARE, row - SPARE);
            out.albedo
                .extend([srgb(colour.x), srgb(colour.y), srgb(colour.z), signed(wood)]);

            // How it rises along the two sides of the net, which need not
            // stand square to each other.
            let (a, b) = (
                flat.at[k + 1] - flat.at[k - 1],
                flat.at[k + WIDE] - flat.at[k - WIDE],
            );
            let up = [
                (risen(k + 1) - risen(k - 1)) / 1_000.0,
                (risen(k + WIDE) - risen(k - WIDE)) / 1_000.0,
            ];
            let turn = a.perp_dot(b);
            let rise = DVec2::new(b.y * up[0] - a.y * up[1], a.x * up[1] - b.x * up[0]) / turn;
            let rise = if shape.over[k] < 0.0 {
                DVec2::ZERO
            } else {
                rise
            };
            let lean = cube::render(flat.right * rise.x + flat.up * rise.y);
            let lean = lean / (lean.length() + LEAN_HALF);
            let depth = (-shape.over[k]).max(0.0);
            out.normal.extend([
                signed(lean.x),
                signed(lean.y),
                signed(lean.z),
                byte((depth / 400.0).min(1.0).sqrt()),
            ]);

            let bank = &banks[k];
            out.fields.extend([
                signed(pressed(shore[k], read.shore_km)),
                signed(pressed(bank.off, read.river_km)),
                byte((bank.half / WIDEST_KM).min(1.0).sqrt()),
                signed(bank.across),
            ]);
        }
    }
    let inner = SPARE / APART;
    for j in 0..COARSE {
        for i in 0..COARSE {
            let here = &cells[(j + inner) * nodes + i + inner];
            let k = (j * APART + SPARE) * WIDE + i * APART + SPARE;
            let land = Land::plain(here, key.dir(0.0, 0.0), shape.surface[k], texel_km);
            out.climate
                .extend(land.warmth.map(|t| byte((t + 40.0) / 80.0)));
            out.traits.extend(here.traits().map(byte));
        }
    }
    out
}

/// A slope that is drawn half as far as there is room for; as in ground.wesl.
const LEAN_HALF: f64 = 0.25;
/// Half the width of the widest river that can be told, kilometres.
const WIDEST_KM: f64 = 0.4;

#[cfg(test)]
mod tests {
    use std::sync::{Arc, OnceLock};

    use kepler_sim::planet::{Planet, Wet};

    use super::super::data::Terrain;
    use super::*;

    fn key_middle(key: Key) -> DVec3 {
        key.dir(0.5, 0.5)
    }

    fn terrain() -> &'static Terrain {
        static MADE: OnceLock<Terrain> = OnceLock::new();
        MADE.get_or_init(|| Terrain::new(Arc::new(Planet::new(7))))
    }

    fn holding(d: DVec3, level: u8) -> Key {
        let on = |f: u8| cube::on_face(f, d).map(|at| (f, at));
        let inside = |(_, at): &(u8, [f64; 2])| at.iter().all(|v| (0.0..1.0).contains(v));
        let (face, [s, t]) = (0..6).filter_map(on).find(inside).expect("a face");
        let n = f64::from(1u32 << level);
        Key {
            face,
            level,
            x: (s * n) as u32,
            y: (t * n) as u32,
        }
    }

    fn home() -> DVec3 {
        DVec3::from(terrain().planet.first_sites().expect("sites")[0].place)
    }

    /// Kilometres a byte of `fields` stands for, as ground.wesl reads it.
    fn told(byte: u8, half: f64) -> f64 {
        let v = f64::from(byte) / 127.5 - 1.0;
        v * half / (1.0 - v.abs()).max(0.004)
    }

    #[test]
    fn a_shore_lies_where_the_sim_has_it() {
        let terrain = terrain();
        for level in NEAR_FROM..=9 {
            let mut wrong_by: f64 = 0.0;
            let key = holding(home(), level);
            let pictures = paint(&Round::new(terrain, Vec::new()), key);
            let read = reading(key);
            for (k, four) in pictures.fields.as_chunks::<4>().0.iter().enumerate() {
                let at = |v: usize| v as f64 / (TEXELS - 1) as f64;
                let d = key.dir(at(k % TEXELS), at(k / TEXELS));
                let wet = terrain.spot(d, false).wet != Wet::Dry;
                let shore = told(four[0], read.shore_km);
                if (shore < 0.0) != wet {
                    wrong_by = wrong_by.max(shore.abs());
                }
            }
            println!(
                "level {level}: the shore at most {:.1} m off",
                wrong_by * 1e3
            );
            assert!(wrong_by < 0.05 * read.texel_km, "level {level}: {wrong_by}");
        }
    }

    #[test]
    fn a_river_lies_where_the_sim_has_it() {
        let terrain = terrain();
        let mut most: f64 = 0.0;
        for river in terrain.rivers.iter().filter(|r| r.flow >= Flow::Stream) {
            let smooth = rounded(river, 3);
            for (k, p) in smooth.iter().enumerate() {
                let i = (k / 3).min(river.way.len() - 2);
                let (a, b) = (river.way[i], river.way[i + 1]);
                let t = ((*p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
                most = most.max(p.distance(a.lerp(b, t)) * RADIUS_KM);
            }
            let on = |w: &DVec3| smooth.iter().any(|p| p.distance(*w) < 1e-9);
            assert!(river.way.iter().all(on));
        }
        println!("rounding moves a river by {:.0} m at most", most * 1e3);
        assert!(most < 1.01 * ROUNDED_KM, "{most}");
    }

    #[test]
    fn two_squares_say_the_same_along_their_shared_edge() {
        let terrain = terrain();
        for level in [NEAR_FROM, 7, 9] {
            let left = holding(home(), level);
            let right = Key {
                x: left.x + 1,
                ..left
            };
            let of = |key| paint(&terrain.round(key_middle(key), 40.0), key);
            let (a, b) = (of(left), of(right));
            for (a, b, side) in [
                (&a.albedo, &b.albedo, TEXELS),
                (&a.normal, &b.normal, TEXELS),
                (&a.fields, &b.fields, TEXELS),
                (&a.climate, &b.climate, COARSE),
                (&a.traits, &b.traits, COARSE),
            ] {
                assert_eq!(a.len(), side * side * 4);
                for row in 0..side {
                    for c in 0..4 {
                        let here = a[(row * side + side - 1) * 4 + c];
                        let there = b[row * side * 4 + c];
                        assert!(
                            here.abs_diff(there) <= 3,
                            "level {level}, row {row}: {here} and {there}"
                        );
                    }
                }
            }
        }
    }
}
