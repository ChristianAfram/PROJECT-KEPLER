//! Where things stand. Positions are valley metres unless said otherwise.

use std::collections::BTreeMap;

use bevy::prelude::*;
use kepler_sim::valley::{Field, Valley};

use crate::space;

pub const SQUARE_R: f32 = 27.0;
pub const WORKSHOP_HALF: Vec2 = Vec2::new(5.0, 3.5);
/// From a plot's centre to its doorstep on the lane, towards the square.
const DOORSTEP_M: f32 = 8.0;
/// The crowd only minds the river this near the square.
const RIVER_REACH_M: f32 = 8_000.0;
/// Half the length of the footbridge: water, shores and a little more.
pub const BRIDGE_HALF_M: f32 = 55.0;

/// How many cottages differ in build, roof and size.
pub const VARIANTS: usize = 18;

/// The look of one house. `size` is `None` for an empty one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Shape {
    pub variant: usize,
    pub size: Option<u8>,
}

impl Shape {
    pub fn of(plot: usize, size: Option<u8>) -> Self {
        // Scramble, so that neighbours differ.
        let mix = (plot as u32).wrapping_mul(2_654_435_761) >> 8;
        Self {
            variant: mix as usize % VARIANTS,
            size,
        }
    }

    pub fn lived(self) -> bool {
        self.size.is_some()
    }

    /// Width, depth, wall height and roof rise of the main body.
    pub fn measures(self) -> [f32; 4] {
        let size = self.variant / 3 % 6;
        let w = [7.6, 9.0, 8.2, 9.6, 7.0, 8.8][size] + 0.25 * (self.variant % 3) as f32;
        let d = [5.2, 5.6, 5.0, 5.8, 4.8, 6.0][size];
        let wall = [2.3, 2.5, 2.2, 2.55, 2.35, 2.45][(self.variant * 5 + 1) % 6];
        let pitch = f32::to_radians(self.cover().pitch_degrees());
        [w, d, wall, d * 0.5 * pitch.tan()]
    }

    pub fn cover(self) -> Cover {
        use Cover::{Shingle, Thatch, Tile};
        [Thatch, Shingle, Tile, Thatch, Thatch, Shingle][self.variant / 3 % 6]
    }

    /// Whether the chimney stands outside the gable, with a broad breast.
    pub fn outer_chimney(self) -> bool {
        self.variant % 5 == 2
    }

    pub fn half(self) -> Vec2 {
        let [w, d, ..] = self.measures();
        Vec2::new(w, d) * 0.5
    }

    /// Top of the chimney, in the house's own frame.
    pub fn chimney(self) -> Vec3 {
        let [w, _, wall, rise] = self.measures();
        let inset = if self.outer_chimney() { -0.2 } else { 0.5 };
        Vec3::new(inset - w * 0.5, wall + rise + 1.2, 0.0)
    }
}

/// What a roof is covered with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    Thatch,
    Shingle,
    Tile,
}

impl Cover {
    pub fn pitch_degrees(self) -> f32 {
        match self {
            Self::Thatch => 50.0,
            Self::Shingle => 47.0,
            Self::Tile => 44.0,
        }
    }
}

/// A building at `at` with its front (local +z) to the square, standing on
/// the highest of its corners.
pub fn facing_square(valley: &Valley, at: [f32; 2], half: Vec2) -> Transform {
    let towards = -space::flat(valley, at);
    let turn = Quat::from_rotation_y(towards.x.atan2(towards.z));
    let centre = space::flat(valley, at);
    let top = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .map(|(x, z)| {
            let corner = centre + turn * Vec3::new(x * half.x, 0.0, z * half.y);
            space::height(valley, corner)
        })
        .into_iter()
        .fold(f32::MIN, f32::max);
    Transform::from_translation(centre.with_y(top)).with_rotation(turn)
}

pub fn polar(centre: [f32; 2], radius: f32, angle: f32) -> [f32; 2] {
    let (sin, cos) = angle.sin_cos();
    [centre[0] + radius * cos, centre[1] + radius * sin]
}

pub fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    Vec2::from(a).distance(b.into())
}

pub fn towards(from: [f32; 2], to: [f32; 2], metres: f32) -> [f32; 2] {
    let from = Vec2::from(from);
    (from + (Vec2::from(to) - from).normalize_or_zero() * metres).to_array()
}

pub fn off_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (p, a, b) = (Vec2::from(p), Vec2::from(a), Vec2::from(b));
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Where the crowd stands together on the square, see `crowd`.
pub fn knots(valley: &Valley) -> Vec<[f32; 2]> {
    (0..14)
        .map(|k| {
            let out = 8.0 + (k % 3) as f32 * 7.0;
            polar(valley.square, out, k as f32 * 2.4)
        })
        .collect()
}

/// Where the granary barn and the grain column beside it stand, and lamps.
pub struct Square {
    pub barn: [f32; 2],
    pub silo: [f32; 2],
    centre: [f32; 2],
}

impl Square {
    /// The roomiest place on the edge of the square, clear of houses,
    /// workshops and the spots where people gather.
    pub fn new(valley: &Valley) -> Self {
        let centre = valley.square;
        let knots = knots(valley);
        let room = |p: [f32; 2]| {
            let gap = |all: &[[f32; 2]], keep: f32| {
                all.iter()
                    .map(|o| distance(*o, p) - keep)
                    .fold(f32::MAX, f32::min)
            };
            gap(&valley.homes, 11.0)
                .min(gap(&valley.workshops, 12.0))
                .min(gap(&knots, 7.0))
        };
        let mut best = (f32::MIN, centre, centre);
        for r in [28.0, 32.0, 36.0] {
            for k in 0..48 {
                let angle = k as f32 / 48.0 * std::f32::consts::TAU;
                let around = 6.0 / r;
                let barn = polar(centre, r, angle + around);
                let silo = polar(centre, r - 2.0, angle - around);
                let score = room(barn).min(room(silo)) - 0.2 * r;
                if score > best.0 {
                    best = (score, barn, silo);
                }
            }
        }
        Self {
            barn: best.1,
            silo: best.2,
            centre,
        }
    }

    pub fn lamp(&self, i: usize) -> [f32; 2] {
        polar(
            self.centre,
            13.0,
            0.8 + i as f32 * std::f32::consts::FRAC_PI_2,
        )
    }
}

/// The footbridge, at the river point the crowd crosses by.
pub struct Bridge {
    pub mid: [f32; 2],
    /// Unit vector over the river towards the village side.
    pub across: Vec2,
}

impl Bridge {
    pub fn new(valley: &Valley) -> Self {
        let square = valley.square;
        let line: Vec<_> = valley
            .river
            .iter()
            .copied()
            .filter(|p| distance(*p, square) < RIVER_REACH_M)
            .collect();
        let near = (0..line.len())
            .min_by(|a, b| distance(line[*a], square).total_cmp(&distance(line[*b], square)));
        let (mut mid, mut across) = (square, Vec2::Y);
        if let Some(i) = near {
            mid = line[i];
            let a = Vec2::from(line[i.saturating_sub(1)]);
            let b = Vec2::from(line[(i + 1).min(line.len() - 1)]);
            across = (b - a).normalize_or(Vec2::X).perp();
            if across.dot(Vec2::from(square) - Vec2::from(mid)) < 0.0 {
                across = -across;
            }
        }
        Self { mid, across }
    }

    /// The point `s` metres from mid-river towards the village.
    pub fn at(&self, s: f32) -> [f32; 2] {
        (Vec2::from(self.mid) + self.across * s).to_array()
    }
}

/// A stretch of dirt track.
pub struct Track {
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub width: f32,
}

pub fn doorstep(valley: &Valley, plot: usize) -> [f32; 2] {
    towards(valley.homes[plot], valley.square, DOORSTEP_M)
}

fn hub(valley: &Valley, towards_point: [f32; 2]) -> [f32; 2] {
    towards(valley.square, towards_point, SQUARE_R - 1.0)
}

/// For each plot, the plot whose doorstep its lane leads to on the way to
/// the square; `None` leads straight there. A tree over all plots, so that
/// lanes stay put as the village grows.
pub fn lane_tree(valley: &Valley) -> Vec<Option<usize>> {
    let nodes: Vec<_> = (0..valley.homes.len())
        .map(|p| doorstep(valley, p))
        .collect();
    let mut order: Vec<usize> = (0..nodes.len()).collect();
    let far = |i: usize| distance(nodes[i], valley.square);
    order.sort_by(|a, b| far(*a).total_cmp(&far(*b)));
    let blocked = |a: [f32; 2], b: [f32; 2]| {
        valley.homes.iter().any(|h| off_segment(*h, a, b) < 5.5)
            || valley.workshops.iter().any(|w| off_segment(*w, a, b) < 7.0)
    };
    let mut parent = vec![None; nodes.len()];
    for (n, &i) in order.iter().enumerate() {
        let cost = |to: [f32; 2]| {
            let through = if blocked(nodes[i], to) { 500.0 } else { 0.0 };
            distance(nodes[i], to) + 0.4 * distance(to, valley.square) + through
        };
        let mut best = (cost(hub(valley, nodes[i])), None);
        for &j in &order[..n] {
            let c = cost(nodes[j]);
            if c < best.0 {
                best = (c, Some(j));
            }
        }
        parent[i] = best.1;
    }
    parent
}

/// How many of the first `built` plots pass each doorstep on the way to the
/// square, their own among them.
fn traffic(tree: &[Option<usize>], built: usize) -> BTreeMap<usize, u32> {
    let mut traffic = BTreeMap::new();
    for plot in 0..built {
        let mut at = Some(plot);
        while let Some(i) = at {
            *traffic.entry(i).or_insert(0u32) += 1;
            at = tree[i];
        }
    }
    traffic
}

/// Where a lane comes in at the edge of the square.
pub struct Spoke {
    pub edge: [f32; 2],
    /// The first doorstep along it.
    pub beyond: [f32; 2],
    /// How many houses it serves.
    pub traffic: u32,
}

pub fn spokes(valley: &Valley, built: usize) -> Vec<Spoke> {
    let tree = lane_tree(valley);
    traffic(&tree, built)
        .into_iter()
        .filter(|(i, _)| tree[*i].is_none())
        .map(|(i, traffic)| {
            let beyond = doorstep(valley, i);
            Spoke {
                edge: hub(valley, beyond),
                beyond,
                traffic,
            }
        })
        .collect()
}

/// Lanes to the first `built` plots, tracks to the nearest fields and the
/// path to the bridge and over it.
pub fn tracks(valley: &Valley, built: usize) -> Vec<Track> {
    let tree = lane_tree(valley);
    let traffic = traffic(&tree, built);
    let mut tracks = Vec::new();
    for (&i, &n) in &traffic {
        let from = doorstep(valley, i);
        let to = tree[i].map_or_else(|| hub(valley, from), |j| doorstep(valley, j));
        let width = 1.7 + (n as f32).sqrt().min(6.0) * 0.45;
        tracks.push(Track { from, to, width });
    }
    for plot in 0..built {
        let from = towards(valley.homes[plot], valley.square, 3.4);
        tracks.push(Track {
            from,
            to: doorstep(valley, plot),
            width: 1.3,
        });
    }

    let bridge = Bridge::new(valley);
    let start = |to: [f32; 2]| {
        traffic
            .keys()
            .map(|i| doorstep(valley, *i))
            .chain([hub(valley, to)])
            .min_by(|a, b| distance(*a, to).total_cmp(&distance(*b, to)))
            .unwrap_or(valley.square)
    };
    let mut fields: Vec<_> = valley
        .fields
        .iter()
        .map(|f| nearest_in(f, valley.square))
        .collect();
    fields.sort_by(|a, b| distance(*a, valley.square).total_cmp(&distance(*b, valley.square)));
    for to in fields.into_iter().take(5) {
        tracks.push(Track {
            from: start(to),
            to,
            width: 2.4,
        });
    }
    let near = bridge.at(BRIDGE_HALF_M);
    tracks.push(Track {
        from: start(near),
        to: near,
        width: 3.2,
    });
    tracks.push(Track {
        from: bridge.at(-BRIDGE_HALF_M),
        to: bridge.at(-BRIDGE_HALF_M - 70.0),
        width: 3.2,
    });
    tracks
}

/// The point of a field nearest to `p`.
pub fn nearest_in(field: &Field, p: [f32; 2]) -> [f32; 2] {
    let turn = Vec2::from_angle(field.angle);
    let centre = Vec2::from(field.centre);
    let local = Vec2::new(turn.x, -turn.y).rotate(Vec2::from(p) - centre);
    let half = Vec2::from(field.size) * 0.5;
    (centre + turn.rotate(local.clamp(-half, half))).to_array()
}
