//! Settlement: homes, workshops, the square with its well and granary, lanes,
//! the footbridge, and the signs of life.
//!
//! A home plot that a household holds is a small house (four shapes, warm walls
//! and roofs picked from the plot index; a wing and a shed for large families)
//! whose door faces the square. A plot nobody ever held is plain grass. One
//! whose household left or died out stays grey and boarded up; who lived there
//! last is read back from the event log. Every such house carries
//! [`HouseholdMark`].
//!
//! Windows glow between dusk and dawn while somebody of the house is in and
//! awake. Chimneys smoke around the household's meals when there is food, and a
//! workshop's while a crafter works in it. The gold column beside the granary is
//! the common store against one year's need. Lanes and the look of buildings are
//! decoration.

use std::collections::BTreeMap;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::view::ColorGrading;
use kepler_sim::clock::Date;
use kepler_sim::ledger::Food;
use kepler_sim::people::{Activity, Place};
use kepler_sim::{HouseholdId, World};

use crate::bridge::{Phase, Timeline, day_passed, hour_passed};
use crate::camera::MainCamera;
use crate::space;

/// Which household lives, or last lived, in this home.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HouseholdMark(pub HouseholdId);

/// Household sizes from which a house gets a wing, and also a shed.
const WING_AT: usize = 5;
const SHED_AT: usize = 7;
/// The sim's meal hours; odd households run an hour late.
const MEAL_HOURS: [i64; 3] = [6, 12, 18];
/// A full granary column means food for this many days.
const FULL_DAYS: i64 = 360;
const PUFFS_PER_CHIMNEY: usize = 4;
const MAX_PUFFS: usize = 240;
/// Seconds a puff takes to rise and vanish.
const PUFF_LIFE_S: f32 = 5.0;
const PUFF_RISE_M: f32 = 8.0;
const LAMPS: usize = 4;
const LAMP_LUMENS: f32 = 150_000.0;

/// Linear colours of window glow, the light it throws and lamplight, as they are
/// and as they must be sent to come out amber through the sky's blue night grade,
/// which turns any green in a warm colour against it.
const WINDOW: [LinearRgba; 2] = [
    LinearRgba::rgb(2.6, 0.85, 0.08),
    LinearRgba::rgb(4.4, 0.17, 0.0),
];
const SPILL: [LinearRgba; 2] = [
    LinearRgba::rgb(1.0, 0.36, 0.03),
    LinearRgba::rgb(2.4, 0.07, 0.0),
];
const LAMPLIGHT: [LinearRgba; 2] = [
    LinearRgba::rgb(1.0, 0.45, 0.12),
    LinearRgba::rgb(1.0, 0.05, 0.0),
];
/// White balance temperature at which the night forms apply in full.
const NIGHT_GRADE: f32 = -0.3;

/// Sunset and sunrise by month, hours, near enough for lighting lamps.
const SUNSET: [f32; 12] = [
    16.4, 17.3, 18.1, 19.0, 19.7, 20.1, 20.0, 19.2, 18.1, 17.0, 16.2, 15.9,
];
const SUNRISE: [f32; 12] = [7.9, 7.2, 6.2, 5.2, 4.4, 4.1, 4.4, 5.1, 5.9, 6.7, 7.4, 7.9];

/// Where things stand. Positions are valley metres unless said otherwise.
mod plan {
    use std::collections::{BTreeMap, BTreeSet};

    use bevy::prelude::*;
    use kepler_sim::clock::Tick;
    use kepler_sim::people::HouseholdStatus;
    use kepler_sim::valley::{Field, Valley};
    use kepler_sim::{EventId, EventKind, HouseholdId, PersonId, World};

    use crate::space;

    pub const SQUARE_R: f32 = 27.0;
    pub const WORKSHOP_HALF: Vec2 = Vec2::new(5.0, 3.5);
    /// From a plot's centre to its doorstep on the lane, towards the square.
    const DOORSTEP_M: f32 = 8.0;
    /// The crowd only minds the river this near the square.
    const RIVER_REACH_M: f32 = 8_000.0;
    /// Half the length of the footbridge: water, shores and a little more.
    pub const BRIDGE_HALF_M: f32 = 55.0;

    /// The look of one house. `size` is `None` for an empty one.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub struct Shape {
        pub variant: usize,
        pub wall: usize,
        pub roof: usize,
        pub size: Option<u8>,
    }

    impl Shape {
        pub fn of(plot: usize, size: Option<u8>) -> Self {
            // Scramble, so that neighbours differ.
            let mix = (plot as u32).wrapping_mul(2_654_435_761) >> 8;
            let mix = mix as usize;
            // Empty houses are all grey, so they need no colours.
            let colour = |n: usize| if size.is_some() { n % 3 } else { 0 };
            Self {
                variant: mix % 4,
                wall: colour(mix / 4),
                roof: colour(mix / 13),
                size,
            }
        }

        pub fn lived(self) -> bool {
            self.size.is_some()
        }

        /// Width, depth, wall height and roof rise of the main body.
        pub fn measures(self) -> [f32; 4] {
            [
                [8.5, 6.0, 3.4, 3.0],
                [10.0, 6.0, 3.2, 2.8],
                [7.5, 6.4, 4.8, 3.0],
                [9.0, 6.2, 3.3, 3.8],
            ][self.variant]
        }

        pub fn half(self) -> Vec2 {
            let [w, d, ..] = self.measures();
            Vec2::new(w, d) * 0.5
        }

        /// Top of the chimney, in the house's own frame.
        pub fn chimney(self) -> Vec3 {
            let [w, d, wall, rise] = self.measures();
            Vec3::new(w * 0.5 - 1.3, wall + rise + 0.9, -d * 0.22)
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

    fn off_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
        let (p, a, b) = (Vec2::from(p), Vec2::from(a), Vec2::from(b));
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
        p.distance(a + ab * t)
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
            // The same knots of people as the crowd draws.
            let knots: Vec<_> = (0..14)
                .map(|k| polar(centre, 8.0 + (k % 3) as f32 * 7.0, k as f32 * 2.4))
                .collect();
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

    /// Lanes to the first `built` plots, tracks to the nearest fields and the
    /// path to the bridge and over it.
    pub fn tracks(valley: &Valley, built: usize) -> Vec<Track> {
        let tree = lane_tree(valley);
        let mut traffic = BTreeMap::new();
        for plot in 0..built {
            let mut at = Some(plot);
            while let Some(i) = at {
                *traffic.entry(i).or_insert(0u32) += 1;
                at = tree[i];
            }
        }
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

    fn nearest_in(field: &Field, p: [f32; 2]) -> [f32; 2] {
        let turn = Vec2::from_angle(field.angle);
        let centre = Vec2::from(field.centre);
        let local = Vec2::new(turn.x, -turn.y).rotate(Vec2::from(p) - centre);
        let half = Vec2::from(field.size) * 0.5;
        (centre + turn.rotate(local.clamp(-half, half))).to_array()
    }

    /// Who holds, or held last, each home plot that was ever taken, told from
    /// the event log. The sim gives the lowest free plot to every new or
    /// returning household, which is what makes this exact.
    pub fn tenancy(world: &World) -> Vec<Option<HouseholdId>> {
        let release = releases(world);
        let founded: BTreeMap<EventId, HouseholdId> =
            world.households.iter().map(|h| (h.founded, h.id)).collect();
        let mut plots: Vec<Option<HouseholdId>> = Vec::new();
        // Households holding a plot now.
        let mut holding: BTreeMap<HouseholdId, usize> = BTreeMap::new();
        let take = |plots: &mut Vec<_>, holding: &mut BTreeMap<_, usize>, id| {
            let taken: BTreeSet<usize> = holding.values().copied().collect();
            let free = (0..).find(|p| !taken.contains(p)).unwrap_or(0);
            plots.resize(plots.len().max(free + 1), None);
            plots[free] = Some(id);
            holding.insert(id, free);
        };
        if let Some(founding) = world.events.iter().next() {
            // Newcomers may cite the founding too, but they arrive later.
            let arrived: BTreeSet<_> = world
                .events
                .iter()
                .filter(|e| matches!(e.kind, EventKind::Arrived { .. }))
                .filter_map(|e| e.household)
                .collect();
            let founders = world
                .households
                .iter()
                .filter(|h| h.founded == founding.id && !arrived.contains(&h.id));
            for h in founders {
                take(&mut plots, &mut holding, h.id);
            }
        }
        for event in world.events.iter() {
            match (&event.kind, event.household) {
                (EventKind::Married, _) => {
                    if let Some(&home) = founded.get(&event.id) {
                        take(&mut plots, &mut holding, home);
                    }
                }
                (EventKind::Arrived { .. } | EventKind::Returned { .. }, Some(home)) => {
                    take(&mut plots, &mut holding, home);
                }
                (EventKind::Left { .. }, Some(home)) => {
                    holding.remove(&home);
                }
                _ => {}
            }
            for home in release.get(&event.id).into_iter().flatten() {
                holding.remove(home);
            }
        }
        plots
    }

    /// Emptied households have no event of their own: each gives up its plot
    /// after the last event of that moment that took somebody out of it.
    fn releases(world: &World) -> BTreeMap<EventId, Vec<HouseholdId>> {
        let ended: BTreeMap<HouseholdId, Tick> = world
            .households
            .iter()
            .filter_map(|h| match h.status {
                HouseholdStatus::Dissolved { at } => Some((h.id, at)),
                _ => None,
            })
            .collect();
        // Where each person lived before their first move.
        let mut lives: BTreeMap<PersonId, HouseholdId> = world
            .people
            .iter()
            .map(|p| {
                let first = world.events.history(p.id).iter().find_map(|id| {
                    let e = world.events.get(*id)?;
                    (e.kind != EventKind::TakenIn).then_some(e.household?)
                });
                (p.id, first.unwrap_or(p.household))
            })
            .collect();
        let founded: BTreeMap<EventId, HouseholdId> =
            world.households.iter().map(|h| (h.founded, h.id)).collect();
        let mut last: BTreeMap<HouseholdId, EventId> = BTreeMap::new();
        for event in world.events.iter() {
            let mut touch = |home: HouseholdId| {
                if ended.get(&home) == Some(&event.tick) {
                    last.insert(home, event.id);
                }
            };
            match event.kind {
                EventKind::Died { .. } => event.household.into_iter().for_each(&mut touch),
                EventKind::Married | EventKind::TakenIn => {
                    let to = event.household.or_else(|| founded.get(&event.id).copied());
                    for p in &event.people {
                        if let Some(from) = lives.get(p).copied() {
                            touch(from);
                        }
                        if let Some(to) = to {
                            lives.insert(*p, to);
                        }
                    }
                }
                EventKind::Born | EventKind::Left { .. } => {
                    if let Some(home) = event.household {
                        lives.extend(event.people.iter().map(|p| (*p, home)));
                    }
                }
                _ => {}
            }
        }
        let mut release: BTreeMap<EventId, Vec<HouseholdId>> = BTreeMap::new();
        for (&home, &at) in &ended {
            // Failing that, the last event of that moment.
            let event = last.get(&home).copied().or_else(|| {
                let after = world.events.iter().rev().find(|e| e.tick <= at);
                after.map(|e| e.id)
            });
            if let Some(event) = event {
                release.entry(event).or_default().push(home);
            }
        }
        release
    }
}

/// Every mesh, made from coloured boxes, roofs and drums.
mod build {
    use std::f32::consts::TAU;

    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{Indices, PrimitiveTopology};
    use bevy::prelude::*;
    use kepler_sim::valley::Valley;

    use super::plan::{self, Shape, Square};
    use crate::space;

    pub const STORE_HEIGHT: f32 = 12.0;
    /// How far the grain column floats above the ground, on its stone base.
    pub const STORE_BASE: f32 = 0.7;
    pub const LAMP_HEIGHT: f32 = 3.5;
    pub const WORKSHOP_CHIMNEY: Vec3 = Vec3::new(-3.4, 7.2, -1.4);
    /// How far foundations reach into the ground.
    const SINK_M: f32 = 1.8;

    const WALLS: [(f32, f32, f32); 3] =
        [(0.95, 0.85, 0.64), (0.91, 0.65, 0.38), (0.94, 0.92, 0.84)];
    const ROOFS: [(f32, f32, f32); 3] =
        [(0.74, 0.28, 0.15), (0.50, 0.23, 0.16), (0.78, 0.55, 0.20)];
    const GREY_WALL: (f32, f32, f32) = (0.48, 0.49, 0.50);
    const GREY_ROOF: (f32, f32, f32) = (0.27, 0.29, 0.32);
    const STONE: (f32, f32, f32) = (0.52, 0.47, 0.40);
    const TIMBER: (f32, f32, f32) = (0.36, 0.23, 0.13);
    const TRIM: (f32, f32, f32) = (0.97, 0.94, 0.86);
    const DIRT: (f32, f32, f32) = (0.63, 0.50, 0.32);

    #[derive(Clone)]
    pub struct HouseMeshes {
        pub body: Handle<Mesh>,
        pub glass: Handle<Mesh>,
    }

    pub struct House {
        pub body: Mesh,
        pub glass: Mesh,
    }

    impl House {
        pub fn add_to(self, meshes: &mut Assets<Mesh>) -> HouseMeshes {
            HouseMeshes {
                body: meshes.add(self.body),
                glass: meshes.add(self.glass),
            }
        }
    }

    fn linear((r, g, b): (f32, f32, f32)) -> [f32; 4] {
        Color::srgb(r, g, b).to_linear().to_f32_array()
    }

    fn shade((r, g, b): (f32, f32, f32), by: f32) -> (f32, f32, f32) {
        (r * by, g * by, b * by)
    }

    #[derive(Default)]
    struct Shell {
        at: Vec<[f32; 3]>,
        normal: Vec<[f32; 3]>,
        colour: Vec<[f32; 4]>,
        index: Vec<u32>,
    }

    impl Shell {
        /// A flat face, corners counter-clockwise seen from outside.
        fn face<const N: usize>(&mut self, corners: [Vec3; N], colour: (f32, f32, f32)) {
            let normal = (corners[1] - corners[0])
                .cross(corners[N - 1] - corners[0])
                .normalize_or(Vec3::Y);
            self.fan(corners.map(|c| (c, linear(colour))), normal);
        }

        fn fan<const N: usize>(&mut self, corners: [(Vec3, [f32; 4]); N], normal: Vec3) {
            let first = self.at.len() as u32;
            for (at, colour) in corners {
                self.at.push(at.to_array());
                self.normal.push(normal.to_array());
                self.colour.push(colour);
            }
            for k in 1..N as u32 - 1 {
                self.index.extend([first, first + k, first + k + 1]);
            }
        }

        /// An upright rectangle facing the horizontal direction `out`.
        fn pane(&mut self, centre: Vec3, out: Vec3, w: f32, h: f32, colour: (f32, f32, f32)) {
            let (x, y) = (Vec3::Y.cross(out) * w * 0.5, Vec3::Y * h * 0.5);
            self.face(
                [
                    centre - x - y,
                    centre + x - y,
                    centre + x + y,
                    centre - x + y,
                ],
                colour,
            );
        }

        /// A box without its bottom.
        fn block(&mut self, min: Vec3, max: Vec3, colour: (f32, f32, f32)) {
            let (mid, size) = ((min + max) * 0.5, max - min);
            for (out, deep, wide) in [
                (Vec3::Z, size.z, size.x),
                (Vec3::NEG_Z, size.z, size.x),
                (Vec3::X, size.x, size.z),
                (Vec3::NEG_X, size.x, size.z),
            ] {
                self.pane(mid + out * deep * 0.5, out, wide, size.y, colour);
            }
            self.face(
                [
                    Vec3::new(min.x, max.y, max.z),
                    max,
                    Vec3::new(max.x, max.y, min.z),
                    Vec3::new(min.x, max.y, min.z),
                ],
                colour,
            );
        }

        /// A box of `size` standing on `foot`.
        fn stand(&mut self, foot: Vec3, size: Vec3, colour: (f32, f32, f32)) {
            let half = Vec3::new(size.x, 0.0, size.z) * 0.5;
            self.block(foot - half, foot + half + Vec3::Y * size.y, colour);
        }

        /// A round or many-sided column, its radius going from `r0` to `r1`.
        fn drum(
            &mut self,
            foot: Vec3,
            r0: f32,
            r1: f32,
            h: f32,
            sides: u32,
            colour: (f32, f32, f32),
        ) {
            let ring = |k: u32, r: f32, y: f32| {
                let a = k as f32 / sides as f32 * TAU;
                foot + Vec3::new(a.cos() * r, y, -a.sin() * r)
            };
            for k in 0..sides {
                self.face(
                    [
                        ring(k, r0, 0.0),
                        ring(k + 1, r0, 0.0),
                        ring(k + 1, r1, h),
                        ring(k, r1, h),
                    ],
                    colour,
                );
                if r1 > 0.05 {
                    self.face(
                        [foot + Vec3::Y * h, ring(k, r1, h), ring(k + 1, r1, h)],
                        colour,
                    );
                }
            }
        }

        /// A pitched roof with its ridge along x over walls `w` by `d` that end
        /// at height `eave`, with the gable triangles.
        fn roof(
            &mut self,
            (w, d): (f32, f32),
            eave: f32,
            rise: f32,
            roof: (f32, f32, f32),
            wall: (f32, f32, f32),
        ) {
            const OVER: f32 = 0.5;
            let (x, z) = (w * 0.5 + OVER, d * 0.5 + OVER);
            let low = eave + 0.15 - OVER * rise / (d * 0.5);
            let top = eave + rise + 0.15;
            for side in [1.0, -1.0] {
                let corners = [
                    Vec3::new(-x * side, low, z * side),
                    Vec3::new(x * side, low, z * side),
                    Vec3::new(x * side, top, 0.0),
                    Vec3::new(-x * side, top, 0.0),
                ];
                self.face(corners, roof);
                let [a, b, c, e] = corners;
                self.face([e, c, b, a], shade(roof, 0.55));
                let end = w * 0.5 * side;
                self.face(
                    [
                        Vec3::new(end, eave, d * 0.5 * side),
                        Vec3::new(end, eave, -d * 0.5 * side),
                        Vec3::new(end, eave + rise, 0.0),
                    ],
                    wall,
                );
            }
            self.stand(
                Vec3::new(0.0, top - 0.12, 0.0),
                Vec3::new(x * 2.0, 0.28, 0.4),
                shade(roof, 0.75),
            );
        }

        fn mesh(self) -> Mesh {
            Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::default(),
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.at)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normal)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colour)
            .with_inserted_indices(Indices::U32(self.index))
        }
    }

    /// A window: frame on the body, pane on the glass mesh, boards if empty.
    fn window(body: &mut Shell, glass: &mut Shell, at: Vec3, out: Vec3, lived: bool) {
        let frame = if lived { TRIM } else { (0.36, 0.36, 0.36) };
        body.pane(at + out * 0.03, out, 1.6, 1.5, frame);
        glass.pane(at + out * 0.07, out, 1.3, 1.2, (1.0, 1.0, 1.0));
        if !lived {
            body.pane(at + out * 0.11, out, 1.3, 1.2, (0.24, 0.22, 0.20));
            for y in [-0.28, 0.28] {
                body.pane(
                    at + out * 0.14 + Vec3::Y * y,
                    out,
                    1.5,
                    0.17,
                    (0.42, 0.39, 0.35),
                );
            }
        }
    }

    pub fn house(shape: Shape) -> House {
        let (mut body, mut glass) = (Shell::default(), Shell::default());
        let [w, d, wall_h, rise] = shape.measures();
        let lived = shape.lived();
        let (wall, roof) = if lived {
            (WALLS[shape.wall], ROOFS[shape.roof])
        } else {
            (GREY_WALL, GREY_ROOF)
        };
        let base = if lived { STONE } else { shade(GREY_WALL, 0.7) };
        let timber = if lived { TIMBER } else { (0.28, 0.27, 0.26) };
        let (hw, hd) = (w * 0.5, d * 0.5);

        body.block(
            Vec3::new(-hw - 0.2, -SINK_M, -hd - 0.2),
            Vec3::new(hw + 0.2, 0.4, hd + 0.2),
            base,
        );
        body.block(Vec3::new(-hw, 0.4, -hd), Vec3::new(hw, wall_h, hd), wall);
        for x in [-hw, hw] {
            for z in [-hd, hd] {
                body.stand(
                    Vec3::new(x, 0.4, z),
                    Vec3::new(0.28, wall_h - 0.4, 0.28),
                    timber,
                );
            }
        }
        body.roof((w, d), wall_h, rise, roof, wall);

        // Door and doorstep, to the square.
        body.pane(Vec3::new(0.0, 1.55, hd + 0.04), Vec3::Z, 1.55, 2.4, timber);
        let door = if lived {
            (0.52, 0.30, 0.14)
        } else {
            (0.33, 0.31, 0.29)
        };
        body.pane(Vec3::new(0.0, 1.47, hd + 0.08), Vec3::Z, 1.2, 2.15, door);
        body.stand(
            Vec3::new(0.0, -SINK_M, hd + 0.45),
            Vec3::new(1.8, SINK_M + 0.22, 0.7),
            base,
        );

        let storeys: &[f32] = if wall_h > 4.0 { &[1.7, 3.7] } else { &[1.85] };
        for &y in storeys {
            for x in [-w * 0.3, w * 0.3] {
                window(&mut body, &mut glass, Vec3::new(x, y, hd), Vec3::Z, lived);
                window(
                    &mut body,
                    &mut glass,
                    Vec3::new(x, y, -hd),
                    Vec3::NEG_Z,
                    lived,
                );
            }
            window(
                &mut body,
                &mut glass,
                Vec3::new(-hw, y, 0.0),
                Vec3::NEG_X,
                lived,
            );
            if shape.size.unwrap_or(0) == 0 {
                window(&mut body, &mut glass, Vec3::new(hw, y, 0.0), Vec3::X, lived);
            }
        }

        let top = shape.chimney();
        let stack = if lived {
            (0.62, 0.34, 0.24)
        } else {
            shade(GREY_WALL, 0.75)
        };
        body.stand(
            Vec3::new(top.x, wall_h, top.z),
            Vec3::new(0.8, top.y - wall_h - 0.2, 0.8),
            stack,
        );
        body.stand(
            Vec3::new(top.x, top.y - 0.2, top.z),
            Vec3::new(1.0, 0.2, 1.0),
            STONE,
        );

        if shape.size.is_some_and(|s| s >= 1) {
            // A wing for a large family.
            let (long, deep, high) = (4.0, d - 1.4, 2.7);
            let mid = hw + long * 0.5;
            body.block(
                Vec3::new(hw, -SINK_M, -deep * 0.5),
                Vec3::new(hw + long, high, deep * 0.5),
                shade(wall, 0.95),
            );
            let mut top = Shell::default();
            top.roof((long, deep), high, 1.7, roof, wall);
            body.append(top, Vec3::X * mid);
            window(
                &mut body,
                &mut glass,
                Vec3::new(mid, 1.6, deep * 0.5),
                Vec3::Z,
                lived,
            );
            window(
                &mut body,
                &mut glass,
                Vec3::new(hw + long, 1.6, 0.0),
                Vec3::X,
                lived,
            );
        }
        if shape.size.is_some_and(|s| s >= 2) {
            // And a shed.
            let foot = Vec3::new(-hw - 2.3, 0.0, -1.4);
            body.block(
                foot + Vec3::new(-1.4, -SINK_M, -1.5),
                foot + Vec3::new(1.4, 2.1, 1.5),
                (0.55, 0.38, 0.22),
            );
            let mut top = Shell::default();
            top.roof((2.8, 3.0), 2.1, 0.9, shade(roof, 0.85), timber);
            body.append(top, foot);
            body.pane(foot + Vec3::new(0.0, 0.9, 1.54), Vec3::Z, 1.0, 1.7, timber);
        }
        House {
            body: body.mesh(),
            glass: glass.mesh(),
        }
    }

    impl Shell {
        fn append(&mut self, other: Shell, shift: Vec3) {
            let first = self.at.len() as u32;
            self.at
                .extend(other.at.iter().map(|p| (Vec3::from(*p) + shift).to_array()));
            self.normal.extend(other.normal);
            self.colour.extend(other.colour);
            self.index.extend(other.index.iter().map(|i| i + first));
        }

        fn place(&mut self, other: Shell, at: Transform) {
            let first = self.at.len() as u32;
            self.at.extend(
                other
                    .at
                    .iter()
                    .map(|p| at.transform_point((*p).into()).to_array()),
            );
            self.normal.extend(
                other
                    .normal
                    .iter()
                    .map(|n| (at.rotation * Vec3::from(*n)).to_array()),
            );
            self.colour.extend(other.colour);
            self.index.extend(other.index.iter().map(|i| i + first));
        }
    }

    /// Light falling on the ground round a house with lit windows.
    pub fn spill() -> Mesh {
        const SIDES: u32 = 20;
        let mut s = Shell::default();
        // White: the material gives the colour.
        let warm = |alpha: f32| [1.0, 1.0, 1.0, alpha];
        let ring = |k: u32, r: f32| {
            let a = k as f32 / SIDES as f32 * TAU;
            Vec3::new(a.cos() * r, 0.2, -a.sin() * r)
        };
        for k in 0..SIDES {
            for (r0, a0, r1, a1) in [(0.5, 0.55, 6.0, 0.42), (6.0, 0.42, 11.0, 0.0)] {
                s.fan(
                    [
                        (ring(k, r0), warm(a0)),
                        (ring(k, r1), warm(a1)),
                        (ring(k + 1, r1), warm(a1)),
                        (ring(k + 1, r0), warm(a0)),
                    ],
                    Vec3::Y,
                );
            }
        }
        s.mesh()
    }

    pub fn workshop(kind: usize) -> Mesh {
        let mut s = Shell::default();
        let half = plan::WORKSHOP_HALF;
        let wall = [(0.62, 0.45, 0.28), (0.66, 0.60, 0.50)][kind];
        let roof = [(0.30, 0.40, 0.52), (0.28, 0.43, 0.40)][kind];
        let (hw, hd) = (half.x, half.y);
        s.block(
            Vec3::new(-hw - 0.2, -SINK_M, -hd - 0.2),
            Vec3::new(hw + 0.2, 1.1, hd + 0.2),
            STONE,
        );
        s.block(Vec3::new(-hw, 1.1, -hd), Vec3::new(hw, 4.0, hd), wall);
        s.roof((hw * 2.0, hd * 2.0), 4.0, 2.2, roof, wall);
        // A raised vent along the ridge.
        s.block(Vec3::new(-2.0, 5.8, -0.7), Vec3::new(2.0, 6.7, 0.7), wall);
        s.block(
            Vec3::new(-2.4, 6.7, -1.0),
            Vec3::new(2.4, 7.0, 1.0),
            shade(roof, 0.8),
        );
        // Wide double doors.
        for x in [-0.75, 0.75] {
            s.pane(Vec3::new(x, 1.5, hd + 0.25), Vec3::Z, 1.4, 2.9, TIMBER);
        }
        for x in [-3.4, 3.4] {
            s.pane(
                Vec3::new(x, 2.5, hd + 0.05),
                Vec3::Z,
                1.6,
                1.0,
                (0.14, 0.17, 0.22),
            );
        }
        let chimney = WORKSHOP_CHIMNEY;
        s.stand(
            Vec3::new(chimney.x, 4.0, chimney.z),
            Vec3::new(1.0, chimney.y - 4.0, 1.0),
            STONE,
        );
        // The yard: a log pile, crates and a rail.
        for (row, n) in [3, 2, 1].into_iter().enumerate() {
            for k in 0..n {
                let x = hw + 1.0 + k as f32 * 0.7 + row as f32 * 0.35;
                s.stand(
                    Vec3::new(x, row as f32 * 0.55 - 0.1, 0.0),
                    Vec3::new(0.6, 0.6, 4.0),
                    shade((0.68, 0.48, 0.28), 1.0 - 0.1 * ((k + row) % 2) as f32),
                );
            }
        }
        for (x, z, size) in [(-6.3, 1.8, 1.2), (-6.0, 0.3, 0.9), (-6.6, -1.2, 1.0)] {
            s.stand(Vec3::new(x, -0.1, z), Vec3::splat(size), (0.62, 0.46, 0.24));
        }
        for k in 0..6 {
            let z = -hd + k as f32 * 1.4;
            s.stand(Vec3::new(-7.6, -0.4, z), Vec3::new(0.2, 1.4, 0.2), TIMBER);
        }
        s.block(
            Vec3::new(-7.65, 0.7, -hd),
            Vec3::new(-7.55, 0.85, hd),
            TIMBER,
        );
        s.mesh()
    }

    /// The paving, following the ground.
    pub fn square(valley: &Valley) -> Mesh {
        const SECTORS: u32 = 56;
        let rings = [
            0.0,
            3.5,
            7.5,
            11.5,
            15.5,
            19.5,
            23.5,
            plan::SQUARE_R - 1.0,
            plan::SQUARE_R,
        ];
        let at = |r: f32, k: u32| {
            let p = plan::polar(valley.square, r, k as f32 / SECTORS as f32 * TAU);
            space::ground(valley, p) + Vec3::Y * 0.16
        };
        let mut s = Shell::default();
        for (n, pair) in rings.windows(2).enumerate() {
            for k in 0..SECTORS {
                let vary = ((k * 7 + n as u32 * 13) % 5) as f32 * 0.025;
                let edge = if n == rings.len() - 2 {
                    0.72
                } else {
                    0.94 + vary
                };
                s.face(
                    [
                        at(pair[0], k),
                        at(pair[1], k),
                        at(pair[1], k + 1),
                        at(pair[0], k + 1),
                    ],
                    shade((0.74, 0.66, 0.52), edge),
                );
            }
        }
        s.mesh()
    }

    pub fn well() -> Mesh {
        let mut s = Shell::default();
        s.drum(Vec3::Y * -0.5, 1.9, 1.8, 1.6, 12, STONE);
        s.drum(Vec3::Y * 1.1, 1.3, 1.3, 0.03, 12, (0.10, 0.22, 0.34));
        for x in [-1.65, 1.65] {
            s.stand(Vec3::new(x, 0.0, 0.0), Vec3::new(0.25, 3.3, 0.25), TIMBER);
        }
        s.roof((3.4, 2.4), 3.2, 1.3, ROOFS[0], TIMBER);
        s.mesh()
    }

    /// The barn and the open frame that holds the grain column, in render space.
    pub fn granary(valley: &Valley, square: &Square) -> Mesh {
        let mut s = Shell::default();
        let mut barn = Shell::default();
        let (w, d, high) = (10.0, 7.5, 5.2);
        let red = (0.68, 0.26, 0.17);
        barn.block(
            Vec3::new(-w * 0.5 - 0.3, -SINK_M, -d * 0.5 - 0.3),
            Vec3::new(w * 0.5 + 0.3, 1.0, d * 0.5 + 0.3),
            STONE,
        );
        barn.block(
            Vec3::new(-w * 0.5, 1.0, -d * 0.5),
            Vec3::new(w * 0.5, high, d * 0.5),
            red,
        );
        barn.roof((w, d), high, 4.6, (0.88, 0.66, 0.24), red);
        barn.pane(Vec3::new(0.0, 2.6, d * 0.5 + 0.05), Vec3::Z, 3.4, 3.6, TRIM);
        for x in [-0.78, 0.78] {
            barn.pane(
                Vec3::new(x, 2.5, d * 0.5 + 0.09),
                Vec3::Z,
                1.45,
                3.3,
                TIMBER,
            );
        }
        barn.pane(
            Vec3::new(0.0, high + 1.3, d * 0.5 - 0.02),
            Vec3::Z,
            1.4,
            1.4,
            TIMBER,
        );
        s.place(
            barn,
            plan::facing_square(valley, square.barn, Vec2::new(w, d) * 0.5),
        );

        let foot = space::ground(valley, square.silo);
        s.drum(
            foot - Vec3::Y * SINK_M,
            4.1,
            4.1,
            SINK_M + STORE_BASE,
            16,
            STONE,
        );
        let post = |k: u32| {
            let a = k as f32 / 6.0 * TAU;
            foot + Vec3::new(a.cos() * 3.5, 0.0, -a.sin() * 3.5)
        };
        let top = STORE_BASE + STORE_HEIGHT;
        for k in 0..6 {
            s.stand(post(k), Vec3::new(0.35, top, 0.35), TIMBER);
            // Marks at each quarter of a year's food.
            for quarter in 1..=4 {
                let y = Vec3::Y * (STORE_BASE + STORE_HEIGHT * quarter as f32 / 4.0);
                let (a, b) = (post(k) + y, post(k + 1) + y);
                let lift = Vec3::Y * 0.22;
                s.face([a, b, b + lift, a + lift], TRIM);
                s.face([b, a, a + lift, b + lift], TRIM);
            }
        }
        s.drum(foot + Vec3::Y * (top + 0.2), 4.6, 0.0, 3.2, 12, ROOFS[0]);
        s.mesh()
    }

    /// The grain itself, one metre high; the viewer scales it to the store.
    pub fn store_column() -> Mesh {
        let mut s = Shell::default();
        s.drum(Vec3::ZERO, 3.1, 3.1, 1.0, 16, (1.0, 1.0, 1.0));
        s.mesh()
    }

    pub fn lamp_post() -> Mesh {
        let mut s = Shell::default();
        s.stand(
            Vec3::Y * -0.5,
            Vec3::new(0.22, LAMP_HEIGHT + 0.25, 0.22),
            TIMBER,
        );
        s.stand(
            Vec3::Y * (LAMP_HEIGHT + 0.35),
            Vec3::new(0.85, 0.15, 0.85),
            TIMBER,
        );
        s.mesh()
    }

    pub fn lamp_head() -> Mesh {
        let mut s = Shell::default();
        s.stand(
            Vec3::Y * (LAMP_HEIGHT - 0.25),
            Vec3::splat(0.6),
            (1.0, 1.0, 1.0),
        );
        s.mesh()
    }

    /// Height of the deck above the ground, `s` metres from mid-river: level
    /// with the banks at both ends and just clear of normal water between.
    pub fn deck_lift(s: f32) -> f32 {
        let t = ((plan::BRIDGE_HALF_M - s.abs()) / 14.0).clamp(0.0, 1.0);
        0.14 + 0.56 * t * t * (3.0 - 2.0 * t)
    }

    pub fn bridge(valley: &Valley, bridge: &plan::Bridge) -> Mesh {
        const STEP: f32 = 2.5;
        const HALF_WIDE: f32 = 3.0;
        let side = bridge.across.perp();
        let at = |s: f32, off: f32, lift: f32| {
            let p = Vec2::from(bridge.at(s)) + side * off;
            space::ground(valley, p.to_array()) + Vec3::Y * lift
        };
        let mut shell = Shell::default();
        let count = (2.0 * plan::BRIDGE_HALF_M / STEP) as i32;
        for i in 0..count {
            let s0 = -plan::BRIDGE_HALF_M + i as f32 * STEP;
            let s1 = s0 + STEP;
            let (y0, y1) = (deck_lift(s0), deck_lift(s1));
            let wood = shade((0.66, 0.46, 0.26), if i % 2 == 0 { 1.0 } else { 0.86 });
            // Seen from above, `side` is to the left of `across`.
            shell.face(
                [
                    at(s0, -HALF_WIDE, y0),
                    at(s1, -HALF_WIDE, y1),
                    at(s1, HALF_WIDE, y1),
                    at(s0, HALF_WIDE, y0),
                ],
                wood,
            );
            for edge in [-HALF_WIDE, HALF_WIDE] {
                let mut skirt = [
                    at(s0, edge, y0 - 0.35),
                    at(s1, edge, y1 - 0.35),
                    at(s1, edge, y1),
                    at(s0, edge, y0),
                ];
                if edge > 0.0 {
                    skirt.reverse();
                }
                shell.face(skirt, TIMBER);
                let rail = [
                    at(s0, edge, y0 + 1.0),
                    at(s1, edge, y1 + 1.0),
                    at(s1, edge, y1 + 1.2),
                    at(s0, edge, y0 + 1.2),
                ];
                shell.face(rail, TIMBER);
                shell.face([rail[1], rail[0], rail[3], rail[2]], TIMBER);
                if i % 2 == 0 {
                    shell.stand(
                        at(s0, edge, -1.0),
                        Vec3::new(0.35, 1.0 + y0 + 1.2, 0.35),
                        TIMBER,
                    );
                }
            }
        }
        shell.mesh()
    }

    /// Soft dirt strips draped over the ground.
    pub fn lanes(valley: &Valley, built: usize) -> Mesh {
        const STEP: f32 = 7.0;
        const LIFT: f32 = 0.11;
        let ground = |p: Vec2, lift: f32| space::ground(valley, p.to_array()) + Vec3::Y * lift;
        let mut s = Shell::default();
        for (n, track) in plan::tracks(valley, built).iter().enumerate() {
            let (from, to) = (Vec2::from(track.from), Vec2::from(track.to));
            let length = from.distance(to);
            if length < 0.5 {
                continue;
            }
            let side = (to - from).perp() / length;
            let steps = (length / STEP).ceil() as u32;
            // A gentle wander, none at the ends so that tracks meet.
            let sway = (length * 0.04).min(1.2) * if n % 2 == 0 { 1.0 } else { -1.0 };
            let point = |i: u32| {
                let t = i as f32 / steps as f32;
                from.lerp(to, t) + side * sway * (t * std::f32::consts::PI).sin()
            };
            // Tracks on top of one another must not fight for the same depth.
            let lift = LIFT + (n % 5) as f32 * 0.004;
            let half = side * track.width * 0.5;
            for i in 0..steps {
                let (a, b) = (point(i), point(i + 1));
                s.face(
                    [
                        ground(a - half, lift),
                        ground(b - half, lift),
                        ground(b + half, lift),
                        ground(a + half, lift),
                    ],
                    DIRT,
                );
            }
            // Round off the joint.
            let r = track.width * 0.55;
            let rim = |k: u32| {
                ground(
                    to + Vec2::from_angle(k as f32 / 8.0 * TAU) * r,
                    lift + 0.002,
                )
            };
            for k in 0..8 {
                s.face([ground(to, lift + 0.002), rim(k), rim(k + 1)], DIRT);
            }
        }
        s.mesh()
    }
}

#[derive(Resource)]
struct Kit {
    solid: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    lit: Handle<StandardMaterial>,
    spill: Handle<StandardMaterial>,
    spill_mesh: Handle<Mesh>,
    houses: BTreeMap<plan::Shape, build::HouseMeshes>,
}

impl Kit {
    fn house(&mut self, meshes: &mut Assets<Mesh>, shape: plan::Shape) -> build::HouseMeshes {
        self.houses
            .entry(shape)
            .or_insert_with(|| build::house(shape).add_to(meshes))
            .clone()
    }
}

/// What a house currently looks like, and whose it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Dwelling {
    household: Option<HouseholdId>,
    shape: plan::Shape,
}

#[derive(Component)]
struct Home {
    plot: usize,
    shown: Dwelling,
    body: Entity,
    glass: Entity,
    /// Light on the ground round the house.
    spill: Entity,
}

/// Chimney tops that smoke right now, in render space.
#[derive(Resource, Default)]
struct Smoking(Vec<Vec3>);

#[derive(Component)]
struct Puff(usize);

#[derive(Component)]
struct WorkshopChimney {
    shop: usize,
    top: Vec3,
}

/// The gold column that shows the common store.
#[derive(Component)]
struct StoreColumn;

#[derive(Component)]
struct LampHead;

#[derive(Component)]
struct LampLight;

fn setup(
    mut commands: Commands,
    timeline: Res<Timeline>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let valley = timeline.valley();
    let solid = materials.add(StandardMaterial {
        perceptual_roughness: 0.95,
        reflectance: 0.2,
        ..default()
    });
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.10, 0.15, 0.22),
        perceptual_roughness: 0.2,
        ..default()
    });
    // Emissive light ignores exposure, so it glows whatever the sky does.
    let lit = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: WINDOW[0],
        ..default()
    });
    let spill = materials.add(StandardMaterial {
        base_color: SPILL[0].into(),
        unlit: true,
        alpha_mode: AlphaMode::Add,
        ..default()
    });

    let square = plan::Square::new(valley);
    let bridge = plan::Bridge::new(valley);
    for mesh in [
        build::square(valley),
        build::well(),
        build::granary(valley, &square),
        build::bridge(valley, &bridge),
    ] {
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(solid.clone())));
    }
    commands.spawn((
        StoreColumn,
        Mesh3d(meshes.add(build::store_column())),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.98, 0.70, 0.16),
            emissive: LinearRgba::rgb(0.05, 0.028, 0.0),
            perceptual_roughness: 0.8,
            ..default()
        })),
        Transform::from_translation(
            space::ground(valley, square.silo) + Vec3::Y * build::STORE_BASE,
        ),
    ));

    let shops = [build::workshop(0), build::workshop(1)].map(|m| meshes.add(m));
    for (i, &at) in valley.workshops.iter().enumerate() {
        let here = plan::facing_square(valley, at, plan::WORKSHOP_HALF);
        commands.spawn((
            Mesh3d(shops[i % 2].clone()),
            MeshMaterial3d(solid.clone()),
            here,
        ));
        commands.spawn(WorkshopChimney {
            shop: i,
            top: here.transform_point(build::WORKSHOP_CHIMNEY),
        });
    }

    let lamp_post = meshes.add(build::lamp_post());
    let lamp_head = meshes.add(build::lamp_head());
    for i in 0..LAMPS {
        commands.spawn((
            Mesh3d(lamp_post.clone()),
            MeshMaterial3d(solid.clone()),
            Transform::from_translation(space::ground(valley, square.lamp(i))),
            children![
                (
                    LampHead,
                    Mesh3d(lamp_head.clone()),
                    MeshMaterial3d(glass.clone()),
                ),
                (
                    LampLight,
                    PointLight {
                        color: LAMPLIGHT[0].into(),
                        intensity: LAMP_LUMENS,
                        range: 32.0,
                        ..default()
                    },
                    Visibility::Hidden,
                    Transform::from_xyz(0.0, build::LAMP_HEIGHT, 0.0),
                )
            ],
        ));
    }

    let puff = meshes.add(Sphere::new(1.0).mesh().uv(8, 6));
    let smoke = materials.add(StandardMaterial {
        base_color: Color::srgba(0.88, 0.86, 0.85, 0.45),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 1.0,
        ..default()
    });
    for i in 0..MAX_PUFFS {
        commands.spawn((
            Puff(i),
            Mesh3d(puff.clone()),
            MeshMaterial3d(smoke.clone()),
            NotShadowCaster,
            Visibility::Hidden,
        ));
    }

    commands.insert_resource(Kit {
        solid,
        glass,
        lit,
        spill,
        spill_mesh: meshes.add(build::spill()),
        houses: BTreeMap::new(),
    });
}

/// Who holds, or last held, each plot that was ever built on.
fn occupants(world: &World) -> Vec<Option<HouseholdId>> {
    let mut plots = plan::tenancy(world);
    // Where somebody lives now, the sim's own word counts.
    for h in &world.households {
        if let Some(plot) = h.plot.map(|p| p as usize) {
            plots.resize(plots.len().max(plot + 1), None);
            plots[plot] = Some(h.id);
        }
    }
    plots
}

fn dwelling(world: &World, plot: usize, household: Option<HouseholdId>) -> Dwelling {
    let size = household
        .map(|id| world.household(id))
        .filter(|h| h.plot == Some(plot as u32))
        .map(|h| match h.members.len() {
            n if n >= SHED_AT => 2,
            n if n >= WING_AT => 1,
            _ => 0,
        });
    Dwelling {
        household,
        shape: plan::Shape::of(plot, size),
    }
}

/// Build, rebuild or re-mark houses so that they match the sim.
fn follow_homes(
    mut commands: Commands,
    timeline: Res<Timeline>,
    mut kit: ResMut<Kit>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut homes: Query<(Entity, &mut Home)>,
    mut lanes: Local<Option<(usize, Entity)>>,
) {
    let (world, valley) = (timeline.world(), timeline.valley());
    let mut plots = occupants(world);
    plots.truncate(valley.homes.len());
    let built = plots.len();

    let mut standing = vec![false; built];
    for (root, mut home) in &mut homes {
        let Some(&household) = plots.get(home.plot) else {
            continue;
        };
        standing[home.plot] = true;
        let now = dwelling(world, home.plot, household);
        if now == home.shown {
            continue;
        }
        let parts = kit.house(&mut meshes, now.shape);
        commands.entity(home.body).insert(Mesh3d(parts.body));
        commands.entity(home.glass).insert(Mesh3d(parts.glass));
        mark(&mut commands, root, now.household);
        home.shown = now;
    }
    for plot in (0..built).filter(|p| !standing[*p]) {
        let now = dwelling(world, plot, plots[plot]);
        let parts = kit.house(&mut meshes, now.shape);
        let here = plan::facing_square(valley, valley.homes[plot], now.shape.half());
        let body = commands
            .spawn((Mesh3d(parts.body), MeshMaterial3d(kit.solid.clone())))
            .id();
        let glass = commands
            .spawn((Mesh3d(parts.glass), MeshMaterial3d(kit.glass.clone())))
            .id();
        let spill = commands
            .spawn((
                Mesh3d(kit.spill_mesh.clone()),
                MeshMaterial3d(kit.spill.clone()),
                NotShadowCaster,
                Visibility::Hidden,
            ))
            .id();
        let home = Home {
            plot,
            shown: now,
            body,
            glass,
            spill,
        };
        let root = commands
            .spawn((home, here, Visibility::default()))
            .add_children(&[body, glass, spill])
            .id();
        mark(&mut commands, root, now.household);
    }

    // The lanes reach whatever has been built.
    if lanes.is_none_or(|(n, _)| n != built) {
        if let Some((_, old)) = *lanes {
            commands.entity(old).despawn();
        }
        let mesh = meshes.add(build::lanes(valley, built));
        let new = commands
            .spawn((Mesh3d(mesh), MeshMaterial3d(kit.solid.clone())))
            .id();
        *lanes = Some((built, new));
    }
}

fn mark(commands: &mut Commands, root: Entity, household: Option<HouseholdId>) {
    match household {
        Some(id) => commands.entity(root).insert(HouseholdMark(id)),
        None => commands.entity(root).remove::<HouseholdMark>(),
    };
}

fn dark(date: Date) -> bool {
    let month = usize::from(date.month - 1) % 12;
    let hour = f32::from(date.hour) + f32::from(date.minute) / 60.0;
    hour >= SUNSET[month] - 0.5 || hour < SUNRISE[month] + 0.4
}

/// Somebody of this house is in and awake.
fn up_at_home(world: &World, id: HouseholdId) -> bool {
    let h = world.household(id);
    h.is_resident()
        && h.members.iter().any(|p| {
            let p = world.person(*p);
            p.place == Place::Home && p.activity != Activity::Sleeping
        })
}

/// It is a mealtime of this house and there is something to eat.
fn cooking(world: &World, id: HouseholdId) -> bool {
    let h = world.household(id);
    if !h.is_resident() {
        return false;
    }
    let eating = h
        .members
        .iter()
        .any(|p| world.person(*p).activity == Activity::Eating);
    let local = (i64::from(Date::at(world.tick).hour) + 24 - i64::from(id.0 % 2)) % 24;
    eating || (MEAL_HOURS.contains(&local) && world.food.balance(Food::Pantry(id)) > 0)
}

/// Windows, lamps and the list of smoking chimneys.
fn follow_life(
    mut commands: Commands,
    timeline: Res<Timeline>,
    kit: Res<Kit>,
    homes: Query<(&Home, &Transform)>,
    shops: Query<&WorkshopChimney>,
    lamp_heads: Query<Entity, With<LampHead>>,
    mut lamp_lights: Query<&mut Visibility, With<LampLight>>,
    mut smoking: ResMut<Smoking>,
) {
    let world = timeline.world();
    let night = dark(Date::at(world.tick));
    smoking.0.clear();
    let mut homes: Vec<_> = homes.iter().collect();
    // The same chimneys every time, should the pool of puffs run short.
    homes.sort_by_key(|(h, _)| h.plot);
    for (home, here) in homes {
        let held = home.shown.household.filter(|_| home.shown.shape.lived());
        let lit = night && held.is_some_and(|id| up_at_home(world, id));
        let glass = if lit { &kit.lit } else { &kit.glass };
        commands
            .entity(home.glass)
            .insert(MeshMaterial3d(glass.clone()));
        commands.entity(home.spill).insert(shown(lit));
        if held.is_some_and(|id| cooking(world, id)) {
            smoking
                .0
                .push(here.transform_point(home.shown.shape.chimney()));
        }
    }

    // Crafters are spread over the workshops as the crowd draws them.
    let count = timeline.valley().workshops.len().max(1);
    for chimney in &shops {
        let working = world.residents.iter().any(|p| {
            let person = world.person(*p);
            person.place == Place::Workshop
                && person.activity == Activity::Working
                && p.index() % count == chimney.shop
        });
        if working {
            smoking.0.push(chimney.top);
        }
    }

    let awake = night
        && world
            .residents
            .iter()
            .any(|p| world.person(*p).activity != Activity::Sleeping);
    let glass = if awake { &kit.lit } else { &kit.glass };
    for head in &lamp_heads {
        commands.entity(head).insert(MeshMaterial3d(glass.clone()));
    }
    for mut light in &mut lamp_lights {
        light.set_if_neq(shown(awake));
    }
}

/// Keep the glow amber whatever white balance the sky has set on the camera.
fn follow_grade(
    camera: Query<&ColorGrading, With<MainCamera>>,
    kit: Res<Kit>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut lamps: Query<&mut PointLight, With<LampLight>>,
    mut applied: Local<Option<f32>>,
) {
    let temperature = camera.iter().next().map_or(0.0, |g| g.global.temperature);
    // In coarse steps, so that materials are not re-uploaded every frame.
    let night = ((temperature / NIGHT_GRADE).clamp(0.0, 1.0) * 20.0).round() / 20.0;
    if applied.replace(night) == Some(night) {
        return;
    }
    let pick = |[plain, graded]: [LinearRgba; 2]| plain.mix(&graded, night);
    if let Some(mut lit) = materials.get_mut(&kit.lit) {
        lit.emissive = pick(WINDOW);
    }
    if let Some(mut spill) = materials.get_mut(&kit.spill) {
        spill.base_color = pick(SPILL).into();
    }
    for mut lamp in &mut lamps {
        lamp.color = pick(LAMPLIGHT).into();
    }
}

fn shown(yes: bool) -> Visibility {
    if yes {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

/// Share of a year's need in store, 0..=1.
fn fill(grams: i64, daily_need: i64) -> f32 {
    let year = daily_need.saturating_mul(FULL_DAYS).max(1);
    (grams as f64 / year as f64).clamp(0.0, 1.0) as f32
}

fn follow_store(timeline: Res<Timeline>, mut column: Single<&mut Transform, With<StoreColumn>>) {
    let world = timeline.world();
    let fill = fill(world.food.balance(Food::Granary), world.daily_need());
    // Never quite flat, so that an empty store still shows its floor.
    column.scale.y = (fill * build::STORE_HEIGHT).max(0.05);
}

fn drift(
    time: Res<Time>,
    smoking: Res<Smoking>,
    mut puffs: Query<(&Puff, &mut Transform, &mut Visibility)>,
) {
    let t = time.elapsed_secs() / PUFF_LIFE_S;
    for (puff, mut at, mut visible) in &mut puffs {
        let chimney = puff.0 / PUFFS_PER_CHIMNEY;
        let Some(&top) = smoking.0.get(chimney) else {
            visible.set_if_neq(Visibility::Hidden);
            continue;
        };
        visible.set_if_neq(Visibility::Inherited);
        let step = (puff.0 % PUFFS_PER_CHIMNEY) as f32 / PUFFS_PER_CHIMNEY as f32;
        let age = (t + step + chimney as f32 * 0.37).fract();
        // Swells as it rises, then thins away to nothing.
        let size = (0.45 + 1.4 * age) * (1.0 - age.powi(4));
        at.translation = top + Vec3::new(3.5 * age * age, PUFF_RISE_M * age, 1.2 * age);
        at.scale = Vec3::splat(size);
    }
}

pub struct SettlementPlugin;

impl Plugin for SettlementPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Smoking>()
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    (follow_homes, follow_store).run_if(day_passed),
                    follow_life.run_if(hour_passed),
                    follow_grade,
                    drift,
                )
                    .chain()
                    .in_set(Phase::Show),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;
    use kepler_sim::Sim;
    use kepler_sim::clock::{DAY, HOUR, YEAR};
    use kepler_sim::valley::Valley;

    #[test]
    fn the_store_column_is_a_year_of_food() {
        assert_eq!(fill(0, 1000), 0.0);
        assert_eq!(fill(180_000, 1000), 0.5);
        assert_eq!(fill(900_000, 1000), 1.0);
        assert_eq!(fill(5, 0), 1.0);
    }

    #[test]
    fn lamps_wait_for_dusk() {
        let at = |month: i64, hour| dark(Date::at((month - 1) * 30 * DAY + hour * HOUR));
        assert!(!at(5, 12) && at(5, 21) && at(12, 16) && !at(6, 18));
    }

    /// The crowd stands five metres and more in front of a plot's centre.
    #[test]
    fn houses_leave_room_at_the_door() {
        for variant in 0..4 {
            for size in [None, Some(0), Some(2)] {
                let shape = plan::Shape {
                    variant,
                    wall: 0,
                    roof: 0,
                    size,
                };
                let mesh = build::house(shape).body;
                let Some(VertexAttributeValues::Float32x3(at)) =
                    mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                else {
                    panic!("no positions");
                };
                let front = at.iter().map(|p| p[2]).fold(f32::MIN, f32::max);
                assert!(front < 5.0, "{variant} {size:?}: {front}");
            }
        }
    }

    /// The tenancy read from the events is the one the sim went through.
    #[test]
    fn the_event_log_tells_who_lived_where() {
        for seed in [3, 7] {
            let mut sim = Sim::new(seed);
            let mut seen: Vec<Option<HouseholdId>> = Vec::new();
            for day in 1..=30 * YEAR / DAY {
                sim.advance(DAY);
                for h in &sim.world().households {
                    if let Some(plot) = h.plot.map(|p| p as usize) {
                        seen.resize(seen.len().max(plot + 1), None);
                        seen[plot] = Some(h.id);
                    }
                }
                if day % 1800 == 0 {
                    let told = plan::tenancy(sim.world());
                    let wrong = seen.iter().zip(&told).filter(|(a, b)| a != b).count();
                    assert_eq!(told.len(), seen.len(), "seed {seed} day {day}");
                    assert_eq!(wrong, 0, "seed {seed} day {day} of {}", seen.len());
                }
            }
        }
    }

    #[test]
    fn every_resident_household_has_a_house() {
        let mut sim = Sim::new(7);
        sim.advance(8 * YEAR + 21 * HOUR);
        let world = sim.world();
        let plots = occupants(world);
        for h in world.resident_households() {
            let plot = h.plot.expect("a resident has a plot") as usize;
            let d = dwelling(world, plot, plots[plot]);
            assert_eq!(d.household, Some(h.id));
            assert!(d.shape.lived());
        }
        let empty = (0..plots.len())
            .filter(|p| !dwelling(world, *p, plots[*p]).shape.lived())
            .count();
        assert_eq!(empty, plots.len() - world.resident_households().count());
        assert!(world.resident_households().any(|h| up_at_home(world, h.id)));
    }

    #[test]
    fn lanes_lead_to_the_square_and_the_deck_meets_the_banks() {
        let valley = Valley::generate(7);
        let tree = plan::lane_tree(&valley);
        for mut plot in 0..tree.len() {
            let mut steps = 0;
            while let Some(next) = tree[plot] {
                plot = next;
                steps += 1;
                assert!(steps <= tree.len(), "a lane goes round in circles");
            }
        }
        assert!(build::deck_lift(plan::BRIDGE_HALF_M) < 0.2);
        assert!(build::deck_lift(0.0) > 0.6);
    }
}
