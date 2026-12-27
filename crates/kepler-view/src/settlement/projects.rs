//! What the village builds, drawn on its site: staked ground, foundations,
//! walls in their scaffolding, half a roof, the finished work, the worn one and
//! the ruin. Which of these it is comes from the sim; how each looks in each
//! land is in [`buildings`], the water in [`water`].
//!
//! Every work has one entity that carries [`Project`], and keeps it while its
//! looks change. A clearing is its field (drawn with the fields) and the stumps
//! and stones heaped at its edge; where the land is grazed and not ploughed it
//! is a walled pasture. Where stacks, stumps and builders are is decoration.

mod buildings;
mod water;

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use kepler_sim::Homeland;
use kepler_sim::valley::{Field, Valley};
use kepler_sim::works::{SOUND, Stage, WHOLE, Work, WorkKind, Works};

use super::cottage::{RUBBLE, SILVERED};
use super::green::{self, Green, Way};
use super::mesh::{Shell, Surf, hash};
use super::plan::{self, Shape};
use super::props::{self, Prop};
use super::yard::Lot;
use super::{snow, woods};
use crate::bridge::{Phase, Timeline};
use crate::moving::{ArriveSet, Leave, OfLand, Visited, forget, on_arrival};
use crate::scans::{Built, Scan, Scans};
use crate::space;
use crate::terrain::river::{self, Water};

/// Where a full-detail work gives way to its simple shape, metres.
const FAR_M: (f32, f32) = (260.0, 295.0);
const EDGE_END_M: (f32, f32) = (600.0, 680.0);
/// The wheel's middle above the ground and behind the mill, and its radius.
const AXLE_M: f32 = 1.85;
const WHEEL_M: f32 = 2.3;
const LEAT_HALF_M: f32 = 0.7;
/// The river at this level or lower turns no wheel, millimetres.
const STILL_MM: i32 = 200;

/// On the entity of a work: its place in [`Works::built`].
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Project {
    pub index: u32,
}

/// The works and burnt houses of the land on screen, as last read from the sim.
/// Everything that draws them reads this.
#[derive(Resource, Default)]
pub struct Village {
    pub works: Works,
}

/// When the works have their entities.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Dressed;

/// When [`Village`] is brought up to date.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReadVillage;

fn read_village(
    timeline: Res<Timeline>,
    mut village: ResMut<Village>,
    mut last: Local<Visited<Option<Works>>>,
) {
    let works = &timeline.world().works;
    let last = last.of(&timeline);
    // Labour alone changes nothing anybody sees.
    let same = |l: &Works| l.built == works.built && l.burnt == works.burnt;
    if !last.as_ref().is_some_and(same) {
        *last = Some(works.clone());
        village.works = works.clone();
    }
}

/// How a work looks today.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Being built: 0 staked out, 1 founded, 2 walled, 3 half roofed.
    Site(u8),
    Whole,
    Worn,
    Ruined,
}

impl Look {
    pub fn of(work: &Work) -> Self {
        match work.stage {
            Stage::Building => Self::Site((work.progress() / 250).clamp(0, 3) as u8),
            Stage::Standing if work.condition < SOUND => Self::Worn,
            Stage::Standing => Self::Whole,
            Stage::Ruined => Self::Ruined,
        }
    }
}

/// Where the land is grazed and not ploughed, so is a clearing.
pub fn grazed(land: Homeland) -> bool {
    land == Homeland::Snow
}

/// Where a work stands and how it is turned: its front to the square, the mill
/// with its back to the river, the sluice astride the channel.
pub fn site_transform(valley: &Valley, kind: WorkKind, nth: u32) -> Transform {
    let at = valley.site(kind, nth);
    let turned = |way: Vec2| {
        // Valley north is render -z.
        let turn = Quat::from_rotation_y(way.x.atan2(-way.y));
        Transform::from_translation(space::ground(valley, at)).with_rotation(turn)
    };
    match kind {
        WorkKind::Mill => turned(Vec2::from(at) - water::river_point(valley, at)),
        WorkKind::Channel => turned(Vec2::from(at) - water::river_point(valley, at)),
        WorkKind::Clearing => Transform::from_translation(space::ground(valley, at)),
        _ => {
            let half = buildings::plan(kind, valley.homeland)
                .iter()
                .map(|b| b.half)
                .fold(Vec2::ZERO, Vec2::max);
            plan::facing_square(valley, at, half)
        }
    }
}

/// The ground round a building where people work at it.
#[derive(Clone, Copy, Debug)]
pub struct Yard {
    frame: Transform,
    /// Of the outline they stand on, about the frame's origin.
    half: Vec2,
}

impl Yard {
    /// The ground round `half` of `frame`.
    pub(super) fn round(frame: Transform, half: Vec2) -> Self {
        Self { frame, half }
    }

    /// A place along the front and sides, `t` in 0..1, and the way to the
    /// building from it, east and north.
    pub fn spot(&self, valley: &Valley, t: f32) -> ([f32; 2], [f32; 2]) {
        let Vec2 { x, y: z } = self.half;
        let run = t.clamp(0.0, 1.0) * (4.0 * z + 2.0 * x);
        let p = if run < 2.0 * z {
            Vec2::new(-x, run - z)
        } else if run < 2.0 * z + 2.0 * x {
            Vec2::new(run - 2.0 * z - x, z)
        } else {
            Vec2::new(x, z - (run - 2.0 * z - 2.0 * x))
        };
        let at = self.frame.transform_point(Vec3::new(p.x, 0.0, p.y));
        let at = space::to_valley(valley, at);
        let centre = space::to_valley(valley, self.frame.translation);
        (at, [centre[0] - at[0], centre[1] - at[1]])
    }
}

/// Where the hands of the village are needed.
#[derive(Clone, Copy, Debug)]
pub enum Task {
    Build(Yard),
    Clear(Field),
}

/// The line of the water channel, whether it is dug or not.
pub fn channel(valley: &Valley) -> Vec<Vec2> {
    water::route(valley)
}

/// The standing work that is mended: with nothing to rebuild or build the hands
/// go to upkeep, which the sim gives to the works in list order.
pub fn mended(works: &Works) -> Option<&Work> {
    if !works.burnt.is_empty() || works.under_way().is_some() {
        return None;
    }
    works.standing().find(|w| w.condition < WHOLE)
}

/// What is worked at now: burnt houses first, as in the sim, then the work
/// under way, then upkeep.
pub fn task(valley: &Valley, works: &Works) -> Option<Task> {
    if let Some(burnt) = works.burnt.first()
        && let Some(&home) = valley.homes.get(burnt.plot as usize)
    {
        let half = Shape::of(burnt.plot as usize, Some(0)).half();
        let frame = plan::facing_square(valley, home, half);
        let half = half + Vec2::splat(1.0);
        return Some(Task::Build(Yard { frame, half }));
    }
    let work = works.under_way().or_else(|| mended(works))?;
    if work.kind == WorkKind::Clearing {
        let field = valley.clearings.get(work.nth as usize)?;
        return Some(Task::Clear(*field));
    }
    let mut frame = site_transform(valley, work.kind, work.nth);
    let bay = *buildings::plan(work.kind, valley.homeland).first()?;
    frame.translation = frame.transform_point(Vec3::new(bay.at.x, 0.0, bay.at.y));
    let half = bay.half + Vec2::splat(1.8);
    Some(Task::Build(Yard { frame, half }))
}

/// Which of `shops` workshops the `index`th crafter works in; with a smithy
/// standing some go there instead, which is `None`.
pub fn workshop_of(index: usize, shops: usize, smithy: bool) -> Option<usize> {
    let shops = shops.max(1);
    let at = index % (shops + usize::from(smithy));
    (at < shops).then_some(at)
}

/// The ground about the anvil of a smithy that stands.
pub fn forge(valley: &Valley, works: &Works) -> Option<Yard> {
    let work = works
        .built
        .iter()
        .find(|w| w.kind == WorkKind::Smithy && w.stands())?;
    let bay = *buildings::plan(work.kind, valley.homeland).first()?;
    let mut frame = site_transform(valley, work.kind, work.nth);
    let front = bay.at.y + bay.half.y;
    frame.translation = frame.transform_point(Vec3::new(bay.at.x - 1.4, 0.0, front + 1.5));
    let half = Vec2::new(1.5, 1.2);
    Some(Yard { frame, half })
}

/// What people do to the ground: the trodden yards, paths, ditches and new
/// fields of the works, the square, and the yards of the houses.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    pub yards: Vec<([f32; 2], f32)>,
    pub paths: Vec<Vec<Vec2>>,
    pub ditches: Vec<Vec<Vec2>>,
    pub fields: Vec<Field>,
    /// What people have made of the middle of the village.
    pub green: Green,
    /// The yards in plot order, see [`Lot::marks`]; where they are not told, some
    /// household like any other is taken to live there.
    pub lots: Vec<Lot>,
}

impl Marks {
    /// The ways over the square: whatever else begins at its edge goes on to the
    /// well.
    pub fn over_square(&self, valley: &Valley, built: usize) -> Vec<Way> {
        let well = Vec2::from(valley.square);
        let at_edge = |p: &&Vec2| (p.distance(well) - plan::SQUARE_R + 1.0).abs() < 0.5;
        let ends: Vec<[f32; 2]> = self
            .paths
            .iter()
            .filter_map(|line| line.iter().find(at_edge))
            .map(|p| p.to_array())
            .collect();
        green::ways(valley, built, &ends)
    }
}

pub fn marks(valley: &Valley, works: &Works, built: usize) -> Marks {
    let mut out = Marks::default();
    for work in &works.built {
        let look = Look::of(work);
        match work.kind {
            WorkKind::Clearing => {
                if let Some((field, bare)) = field_of(valley, work)
                    && !bare
                {
                    out.fields.push(field);
                }
                continue;
            }
            WorkKind::Channel if look != Look::Site(0) => out.ditches.push(water::route(valley)),
            WorkKind::Mill if !matches!(look, Look::Site(0) | Look::Ruined) => {
                let frame = site_transform(valley, work.kind, work.nth);
                out.ditches.push(water::race(valley, &frame));
            }
            _ => {}
        }
        let frame = site_transform(valley, work.kind, work.nth);
        let Some(bay) = buildings::plan(work.kind, valley.homeland).first().copied() else {
            continue;
        };
        if look == Look::Ruined {
            continue;
        }
        let point = |z: f32| {
            let at = frame.transform_point(Vec3::new(bay.at.x, 0.0, z));
            space::to_valley(valley, at)
        };
        out.yards.push((point(bay.at.y), bay.half.length() + 0.5));
        let door = Vec2::from(point(bay.at.y + bay.half.y + 1.5));
        // From the nearest doorstep, or from the square.
        let hub = Vec2::from(plan::towards(
            valley.square,
            door.to_array(),
            plan::SQUARE_R - 1.0,
        ));
        let from = (0..built.min(valley.homes.len()))
            .map(|p| Vec2::from(plan::doorstep(valley, p)))
            .chain([hub])
            .min_by(|a, b| a.distance(door).total_cmp(&b.distance(door)))
            .unwrap_or(hub);
        out.paths.push(vec![from, door]);
    }
    out
}

/// The field a clearing gives so far, and whether it is only turned earth.
pub fn field_of(valley: &Valley, work: &Work) -> Option<(Field, bool)> {
    if work.kind != WorkKind::Clearing || grazed(valley.homeland) {
        return None;
    }
    let field = *valley.clearings.get(work.nth as usize)?;
    match Look::of(work) {
        Look::Whole | Look::Worn => Some((field, false)),
        Look::Site(3) => {
            // Half of it has been broken up.
            let along = Vec2::from_angle(field.angle) * field.size[0] * 0.25;
            let half = Field {
                centre: (Vec2::from(field.centre) - along).to_array(),
                size: [field.size[0] * 0.5, field.size[1]],
                ..field
            };
            Some((half, true))
        }
        _ => None,
    }
}

/// Ground on which no tree stands any more.
#[derive(Clone, Debug, PartialEq)]
pub enum Felled {
    Field(Field),
    Disc([f32; 2], f32),
    Line(Vec<Vec2>, f32),
}

impl Felled {
    pub fn holds(&self, p: [f32; 2]) -> bool {
        match self {
            Self::Field(f) => {
                let at = Vec2::from_angle(-f.angle).rotate(Vec2::from(p) - Vec2::from(f.centre));
                at.abs().cmple(Vec2::from(f.size) * 0.5 + 7.0).all()
            }
            Self::Disc(centre, r) => plan::distance(*centre, p) < *r,
            Self::Line(line, r) => line
                .windows(2)
                .any(|s| plan::off_segment(p, s[0].into(), s[1].into()) < *r),
        }
    }
}

pub fn felled(valley: &Valley, works: &Works) -> Vec<Felled> {
    let mut out = Vec::new();
    for work in &works.built {
        let at = valley.site(work.kind, work.nth);
        match work.kind {
            WorkKind::Clearing => {
                if Look::of(work) != Look::Site(0)
                    && let Some(field) = valley.clearings.get(work.nth as usize)
                {
                    out.push(Felled::Field(*field));
                }
            }
            WorkKind::Channel => {
                out.push(Felled::Disc(at, 16.0));
                out.push(Felled::Line(water::route(valley), 6.0));
            }
            _ => out.push(Felled::Disc(at, 17.0)),
        }
    }
    out
}

/// Stumps, stones and brush heaped round a cleared field, or what the clearing
/// of it has got to; about its middle.
fn edge(valley: &Valley, field: &Field, look: Look) -> Shell {
    let mut s = Shell::default();
    let land = valley.homeland;
    let origin = space::ground(valley, field.centre);
    let turn = Vec2::from_angle(field.angle);
    let at = |local: Vec2| {
        let p = Vec2::from(field.centre) + turn.rotate(local);
        space::ground(valley, p.to_array()) - origin
    };
    let set = |s: &mut Shell, shell: &Shell, p: Vec3, yaw: f32, size: f32| {
        let to = Transform::from_translation(p)
            .with_rotation(Quat::from_rotation_y(yaw))
            .with_scale(Vec3::splat(size));
        s.place(shell, to);
    };
    let mut stump = Shell::default();
    woods::stump(&mut stump);
    let weeds = Prop::Weeds.shell();
    let stone = Surf::new(Scan::OldStone, 1.6, [0.9, 0.95, 1.0]);
    let heap = |s: &mut Shell, p: Vec3, seed: i32| {
        for k in 0..9 {
            let r = |m| hash(seed * 31 + k, m);
            let a = r(1) * TAU;
            let out = 1.3 * r(2).sqrt();
            let lift = 0.15 + (1.3 - out) * 0.5 * r(3);
            let off = Vec3::new(a.cos() * out, lift, a.sin() * out);
            let tilt = Quat::from_euler(EulerRot::YXZ, r(4) * TAU, r(5) - 0.5, r(6) - 0.5);
            let size = Vec3::new(0.8, 0.55, 0.65) * (0.6 + 0.7 * r(7));
            snow::rock(s, p + off, size, tilt, stone, seed + k);
        }
    };
    let logs = |s: &mut Shell, p: Vec3, seed: i32| {
        let a = hash(seed, 5) * TAU;
        let along = Vec3::new(a.cos(), 0.0, a.sin()) * 2.2;
        for k in 0..3 {
            let off = Vec3::new(-along.z, 0.0, along.x) * 0.16 * (k % 2) as f32;
            let up = Vec3::Y * (0.2 + 0.3 * (k / 2) as f32);
            props::log(s, p - along + off + up, p + along + off + up, 0.17);
        }
    };
    let half = Vec2::from(field.size) * 0.5 + 3.0;
    let corners =
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| half * Vec2::new(x, y));
    let mut n = 0;
    for side in 0..4 {
        let (a, b) = (corners[side], corners[(side + 1) % 4]);
        let along = (a.distance(b) / 11.0).round() as i32;
        for k in 0..along {
            n += 1;
            let r = |m| hash(n, m);
            let local = a.lerp(b, (k as f32 + 0.3 + 0.4 * r(1)) / along as f32);
            let p = at(local * (1.0 + 0.02 * (r(2) - 0.5)));
            if look == Look::Site(0) {
                let top = p + Vec3::Y * 1.3;
                s.beam(p - Vec3::Y * 0.3, top, 0.14, 0.14, Vec3::Z, SILVERED);
                continue;
            }
            if look == Look::Ruined {
                set(&mut s, &weeds, p, r(3) * TAU, 1.4 + r(4));
                continue;
            }
            match (n + i32::from(land == Homeland::Desert)) % 4 {
                0 => heap(&mut s, p, n),
                1 if land != Homeland::Desert => set(&mut s, &stump, p, r(3) * TAU, 1.0),
                2 => logs(&mut s, p, n),
                _ => heap(&mut s, p, n + 500),
            }
        }
        if grazed(land) && matches!(look, Look::Whole | Look::Worn | Look::Site(3)) {
            // A dry wall round the grazing, broken where nobody mends it.
            let panels = (a.distance(b) / 3.0).round() as i32;
            for k in 0..panels {
                n += 1;
                let r = |m| hash(n, m);
                if look == Look::Worn && r(9) < 0.25 {
                    continue;
                }
                let from = at(a.lerp(b, k as f32 / panels as f32));
                let to = at(a.lerp(b, (k + 1) as f32 / panels as f32));
                let y = Vec3::Y * (0.25 + 0.12 * r(10));
                s.beam(
                    from + y,
                    to + y,
                    0.55,
                    0.85,
                    Vec3::Y,
                    stone.shade(0.8 + 0.4 * r(11)),
                );
                let cap = Vec3::Y * 0.5;
                s.beam(
                    from.lerp(to, 0.1) + y + cap,
                    from.lerp(to, 0.45 + 0.4 * r(12)) + y + cap,
                    0.4,
                    0.25,
                    Vec3::Y,
                    stone.shade(1.1),
                );
            }
        }
    }
    // What is still being grubbed out, or has grown back.
    let inside = match look {
        Look::Site(1) => 90,
        Look::Site(2) => 45,
        Look::Ruined => 160,
        _ => 0,
    };
    for k in 0..inside {
        let r = |m| hash(k + 900, m);
        let local = (half - 8.0) * Vec2::new(2.0 * r(1) - 1.0, 2.0 * r(2) - 1.0);
        let p = at(local);
        match (look, k % 5) {
            (Look::Ruined, _) => set(&mut s, &weeds, p, r(3) * TAU, 1.0 + 1.2 * r(4)),
            (_, 0) => logs(&mut s, p, k),
            (_, 1) => heap(&mut s, p, k),
            _ => set(&mut s, &stump, p, r(3) * TAU, 0.9),
        }
    }
    s
}

/// What a work's entity shows.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub kind: WorkKind,
    pub nth: u32,
    pub look: Look,
}

/// A wheel that the river turns, and which way it goes round.
#[derive(Component)]
struct Wheel {
    way: f32,
}

/// The stack of the smithy, and the fire under it that shows while somebody
/// works there.
#[derive(Component)]
pub(super) struct Forge {
    pub top: Vec3,
    pub embers: Entity,
}

#[derive(Resource)]
struct Looks {
    built: Handle<Built>,
    glass: Handle<StandardMaterial>,
    water: Handle<Water>,
    embers: Handle<StandardMaterial>,
}

fn setup(
    mut commands: Commands,
    timeline: Res<Timeline>,
    server: Res<AssetServer>,
    scans: Res<Scans>,
    mut waters: ResMut<Assets<Water>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(Looks {
        built: scans.built.clone(),
        glass: materials.add(StandardMaterial {
            base_color: Color::srgb(0.07, 0.085, 0.10),
            perceptual_roughness: 0.12,
            reflectance: 0.6,
            ..default()
        }),
        water: waters.add(river::led(&server, timeline.world().homeland)),
        embers: materials.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: LinearRgba::rgb(9.0, 2.2, 0.25),
            ..default()
        }),
    });
}

pub(super) fn range(end: (f32, f32)) -> VisibilityRange {
    VisibilityRange {
        start_margin: 0.0..0.0,
        end_margin: end.0..end.1,
        use_aabb: false,
    }
}

pub(super) fn beyond(start: (f32, f32)) -> VisibilityRange {
    VisibilityRange {
        start_margin: start.0..start.1,
        end_margin: 1e6..1e6,
        use_aabb: false,
    }
}

/// The parts of one work as children of `root`.
fn dress(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    looks: &Looks,
    valley: &Valley,
    root: Entity,
    frame: &Transform,
    shown: Shown,
) {
    let (land, kind, look) = (valley.homeland, shown.kind, shown.look);
    let mut add = |commands: &mut Commands, shell: Shell, material: &Handle<Built>| {
        let mesh = meshes.add(shell.mesh());
        commands
            .spawn((
                Mesh3d(mesh),
                MeshMaterial3d(material.clone()),
                ChildOf(root),
            ))
            .id()
    };
    let built = &looks.built;
    if kind == WorkKind::Clearing {
        if let Some(field) = valley.clearings.get(shown.nth as usize) {
            let part = add(commands, edge(valley, field, look), built);
            commands.entity(part).insert(range(EDGE_END_M));
        }
        return;
    }
    let finished = matches!(look, Look::Whole | Look::Worn);
    let mut earth = Shell::default();
    let mut wet = water::Flow::default();
    if kind == WorkKind::Channel {
        let line = water::route(valley);
        let (dug, flows) = match look {
            Look::Site(step) => (f32::from(step) / 3.0, false),
            Look::Ruined => (1.0, false),
            _ => (1.0, true),
        };
        let ditch = water::Ditch {
            half: 0.65,
            bank: 0.32,
            dug,
            broken: look == Look::Ruined,
        };
        water::ditch(&mut earth, &mut wet, valley, frame, &line, &ditch, flows);
        earth.place(&water::sluice(land, look), Transform::IDENTITY);
        let part = add(commands, earth, built);
        commands.entity(part).insert(range(EDGE_END_M));
    } else if finished {
        let work = buildings::finished(kind, land, look == Look::Worn);
        let near = add(commands, work.body, built);
        commands.entity(near).insert(range(FAR_M));
        let far = add(commands, work.far, built);
        commands.entity(far).insert(beyond(FAR_M));
        if !work.glass.is_empty() {
            let glass = meshes.add(work.glass.mesh());
            commands.spawn((
                Mesh3d(glass),
                MeshMaterial3d(looks.glass.clone()),
                NotShadowCaster,
                range(FAR_M),
                ChildOf(root),
            ));
        }
        if let Some(top) = work.smoke {
            let embers = commands
                .spawn((
                    Mesh3d(meshes.add(work.embers.mesh())),
                    MeshMaterial3d(looks.embers.clone()),
                    NotShadowCaster,
                    Visibility::Hidden,
                    range(FAR_M),
                    ChildOf(root),
                ))
                .id();
            commands.entity(root).insert(Forge {
                top: frame.transform_point(top),
                embers,
            });
        }
    } else {
        let shell = match look {
            Look::Site(step) => buildings::rising(kind, land, step),
            _ => buildings::ruin(kind, land),
        };
        add(commands, shell, built);
    }
    if kind == WorkKind::Mill && look != Look::Site(0) {
        mill_water(commands, meshes, looks, valley, root, frame, look);
    }
    if !wet.is_empty() {
        commands.spawn((
            Mesh3d(meshes.add(wet.mesh())),
            MeshMaterial3d(looks.water.clone()),
            NotShadowCaster,
            range(EDGE_END_M),
            ChildOf(root),
        ));
    }
}

/// The race behind the mill, out of the river and back, and the wheel in it.
fn mill_water(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    looks: &Looks,
    valley: &Valley,
    root: Entity,
    frame: &Transform,
    look: Look,
) {
    let land = valley.homeland;
    let (Some(bay), Some(z)) = (
        buildings::plan(WorkKind::Mill, land).first().copied(),
        water::wheel_z(land),
    ) else {
        return;
    };
    let local = |x: f32, z: f32| {
        let at = frame.transform_point(Vec3::new(x, 0.0, z));
        Vec2::from(space::to_valley(valley, at))
    };
    let line = water::race(valley, frame);
    let (dug, wet) = match look {
        Look::Site(step) => (f32::from(step) / 3.0, false),
        Look::Ruined => (1.0, false),
        _ => (1.0, true),
    };
    let ditch = water::Ditch {
        half: LEAT_HALF_M,
        bank: 0.26,
        dug,
        broken: look == Look::Ruined,
    };
    let (mut earth, mut flow) = (Shell::default(), water::Flow::default());
    water::ditch(&mut earth, &mut flow, valley, frame, &line, &ditch, wet);
    commands.spawn((
        Mesh3d(meshes.add(earth.mesh())),
        MeshMaterial3d(looks.built.clone()),
        range(EDGE_END_M),
        ChildOf(root),
    ));
    if !wet {
        return;
    }
    commands.spawn((
        Mesh3d(meshes.add(flow.mesh())),
        MeshMaterial3d(looks.water.clone()),
        NotShadowCaster,
        range(EDGE_END_M),
        ChildOf(root),
    ));
    let r = if land == Homeland::Desert {
        WHEEL_M + 0.3
    } else {
        WHEEL_M
    };
    // Its foot goes the way the river does.
    let nearest = water::river_point(valley, local(0.0, z).to_array());
    let downstream = valley
        .river
        .windows(2)
        .min_by(|a, b| {
            let off = |s: &[[f32; 2]]| plan::off_segment(nearest.to_array(), s[0], s[1]);
            off(a).total_cmp(&off(b))
        })
        .map_or(Vec2::X, |s| Vec2::from(s[1]) - Vec2::from(s[0]));
    let along = local(1.0, z) - local(0.0, z);
    let way = if along.dot(downstream) < 0.0 {
        -1.0
    } else {
        1.0
    };
    let wheel = water::wheel(land, r, look == Look::Worn);
    commands.spawn((
        Wheel { way },
        Mesh3d(meshes.add(wheel.mesh())),
        MeshMaterial3d(looks.built.clone()),
        Transform::from_xyz(bay.at.x, AXLE_M + r - WHEEL_M, z),
        range(EDGE_END_M),
        ChildOf(root),
    ));
    // The outer bearing of the axle.
    let mut post = Shell::default();
    let out = z - 1.0;
    post.block(
        Vec3::new(bay.at.x - 0.3, -0.8, out - 0.25),
        Vec3::new(bay.at.x + 0.3, AXLE_M + r - WHEEL_M - 0.15, out + 0.2),
        RUBBLE,
    );
    commands.spawn((
        Mesh3d(meshes.add(post.mesh())),
        MeshMaterial3d(looks.built.clone()),
        range(FAR_M),
        ChildOf(root),
    ));
}

/// Give every work its entity and build again only what has changed.
fn follow_projects(
    mut commands: Commands,
    timeline: Res<Timeline>,
    village: Res<Village>,
    looks: Res<Looks>,
    mut meshes: ResMut<Assets<Mesh>>,
    projects: Query<(Entity, &Project, &Shown)>,
) {
    let valley = timeline.valley();
    let mut there: BTreeMap<u32, (Entity, Shown)> = projects
        .iter()
        .map(|(entity, p, shown)| (p.index, (entity, *shown)))
        .collect();
    for (index, work) in (0u32..).zip(&village.works.built) {
        let now = Shown {
            kind: work.kind,
            nth: work.nth,
            look: Look::of(work),
        };
        let frame = site_transform(valley, work.kind, work.nth);
        let root = match there.remove(&index) {
            Some((_, before)) if before == now => continue,
            Some((root, _)) => {
                commands
                    .entity(root)
                    .despawn_related::<Children>()
                    .remove::<Forge>()
                    .insert((now, frame));
                root
            }
            None => commands
                .spawn((
                    Project { index },
                    now,
                    frame,
                    Visibility::default(),
                    OfLand::of(&timeline),
                ))
                .id(),
        };
        dress(
            &mut commands,
            &mut meshes,
            &looks,
            valley,
            root,
            &frame,
            now,
        );
    }
    // Gone back to before it was begun.
    for (entity, _) in there.into_values() {
        commands.entity(entity).despawn();
    }
}

/// How fast a wheel goes round at this level of the river, radians a second.
fn wheel_speed(level_mm: i32) -> f32 {
    ((level_mm - STILL_MM) as f32 / 800.0).clamp(0.0, 2.2) * 0.75
}

fn turn_wheels(
    timeline: Res<Timeline>,
    time: Res<Time<Real>>,
    mut wheels: Query<(&Wheel, &mut Transform)>,
) {
    if timeline.speed() == 0 {
        return;
    }
    let step = wheel_speed(timeline.world().hydrology.river_level_mm) * time.delta_secs().min(0.1);
    for (wheel, mut transform) in &mut wheels {
        transform.rotate_local_z(wheel.way * step);
    }
}

pub fn plugin(app: &mut App) {
    on_arrival(app, setup.in_set(ArriveSet::Build));
    app.init_resource::<Village>()
        .add_systems(Leave, forget::<Village>)
        .add_systems(Update, read_village.in_set(ReadVillage).in_set(Phase::Show))
        .add_systems(
            Update,
            (
                follow_projects
                    .in_set(Dressed)
                    .run_if(resource_changed::<Village>),
                turn_wheels,
            )
                .chain()
                .after(ReadVillage)
                .in_set(Phase::Show),
        );
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use bevy::asset::AssetPlugin;
    use bevy::mesh::VertexAttributeValues;
    use kepler_sim::works::{Burnt, WHOLE};
    use kepler_sim::{EventId, Sim};

    use super::super::cottage::SINK_M;

    pub fn work(kind: WorkKind, nth: u32, stage: Stage, progress: i64) -> Work {
        Work {
            kind,
            nth,
            stage,
            since: 0,
            condition: WHOLE,
            done: progress,
            wanted: 1000,
            champion: None,
            begun: EventId(0),
            event: EventId(0),
        }
    }

    /// The middle and half size of each building of a work, in its own frame.
    pub fn floors(kind: WorkKind, land: Homeland) -> Vec<(Vec2, Vec2)> {
        let bays = buildings::plan(kind, land);
        bays.iter().map(|b| (b.at, b.half)).collect()
    }

    /// Every work there can be, all standing.
    pub fn everything() -> Works {
        let built = WorkKind::ALL
            .into_iter()
            .flat_map(|kind| (0..kind.most()).map(move |nth| (kind, nth)))
            .map(|(kind, nth)| work(kind, nth, Stage::Standing, 1000))
            .collect();
        Works {
            built,
            ..Works::default()
        }
    }

    const LOOKS: [Look; 7] = [
        Look::Site(0),
        Look::Site(1),
        Look::Site(2),
        Look::Site(3),
        Look::Whole,
        Look::Worn,
        Look::Ruined,
    ];

    /// What a building of this kind and look is made of, walls and all.
    fn shell(kind: WorkKind, land: Homeland, look: Look) -> Shell {
        match look {
            Look::Site(step) => buildings::rising(kind, land, step),
            Look::Whole | Look::Worn => buildings::finished(kind, land, look == Look::Worn).body,
            Look::Ruined => buildings::ruin(kind, land),
        }
    }

    fn buildings_of() -> impl Iterator<Item = WorkKind> {
        WorkKind::ALL
            .into_iter()
            .filter(|k| !matches!(k, WorkKind::Clearing | WorkKind::Channel))
    }

    #[test]
    fn every_building_stage_and_land_stays_in_its_plot() {
        let half = buildings::PLOT_HALF_M;
        for land in Homeland::ALL {
            for kind in buildings_of() {
                for look in LOOKS {
                    let shell = shell(kind, land, look);
                    assert!(shell.triangles() > 100, "{land} {kind:?} {look:?}");
                    let (low, high) = shell.bounds();
                    let inside = low.x >= -half && low.z >= -half && high.x <= half;
                    assert!(
                        inside && high.z <= half,
                        "{land} {kind:?} {look:?}: {low} {high}"
                    );
                    assert!(
                        low.y > -SINK_M - 0.4 && low.y < 0.05 && high.y < 20.0,
                        "{land} {kind:?} {look:?}: {} to {}",
                        low.y,
                        high.y
                    );
                }
                let whole = buildings::finished(kind, land, false);
                assert!(whole.body.bounds().1.y > 3.5, "{land} {kind:?} is low");
                assert!((8..900).contains(&whole.far.triangles()), "{land} {kind:?}");
                assert_eq!(whole.smoke.is_some(), kind == WorkKind::Smithy);
            }
            for look in LOOKS {
                let (low, high) = water::sluice(land, look).bounds();
                assert!(low.min_element() > -5.0 && high.x < 5.5 && high.z < 5.0);
            }
        }
    }

    #[test]
    fn steps_follow_progress_and_every_look_is_its_own() {
        let at = |done| Look::of(&work(WorkKind::Mill, 0, Stage::Building, done));
        assert_eq!(
            [at(0), at(249), at(250), at(500), at(750), at(1000)],
            [0, 0, 1, 2, 3, 3].map(Look::Site)
        );
        let mut worn = work(WorkKind::Mill, 0, Stage::Standing, 1000);
        assert_eq!(Look::of(&worn), Look::Whole);
        worn.condition = SOUND - 1;
        assert_eq!(Look::of(&worn), Look::Worn);
        worn.stage = Stage::Ruined;
        assert_eq!(Look::of(&worn), Look::Ruined);

        for land in Homeland::ALL {
            for kind in buildings_of() {
                let mut seen: Vec<(usize, Vec3, Vec3)> = Vec::new();
                for look in LOOKS {
                    let shell = shell(kind, land, look);
                    let (low, high) = shell.bounds();
                    let this = (shell.triangles(), low, high);
                    assert!(
                        !seen.contains(&this),
                        "{land} {kind:?} {look:?}: {this:?} {seen:?}"
                    );
                    seen.push(this);
                }
                // Walls go up, and a ruin is low.
                assert!(seen[1].2.y < seen[2].2.y, "{land} {kind:?}");
                assert!(seen[6].2.y < seen[4].2.y - 1.0, "{land} {kind:?}");
            }
        }
    }

    fn app(timeline: Timeline) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .insert_resource(timeline)
            .insert_resource(Looks {
                built: Handle::default(),
                glass: Handle::default(),
                water: Handle::default(),
                embers: Handle::default(),
            })
            .init_resource::<Village>()
            .add_systems(
                Update,
                (
                    read_village,
                    follow_projects.run_if(resource_changed::<Village>),
                )
                    .chain(),
            );
        app
    }

    fn projects(app: &mut App) -> BTreeMap<u32, (Entity, Shown, Transform)> {
        app.world_mut()
            .query::<(Entity, &Project, &Shown, &Transform)>()
            .iter(app.world())
            .map(|(e, p, s, t)| (p.index, (e, *s, *t)))
            .collect()
    }

    fn meshes_of(app: &App, root: Entity) -> Vec<AssetId<Mesh>> {
        let world = app.world();
        world
            .get::<Children>(root)
            .into_iter()
            .flat_map(|c| c.iter())
            .filter_map(|child| world.get::<Mesh3d>(child).map(|m| m.0.id()))
            .collect()
    }

    fn put(app: &mut App, works: Works) {
        app.world_mut().resource_mut::<Village>().works = works;
        app.update();
    }

    #[test]
    fn every_work_has_one_entity_on_its_site_and_only_what_changed_is_rebuilt() {
        for land in Homeland::ALL {
            let mut app = app(Timeline::of(Sim::found(land, 7)));
            app.update();
            assert!(projects(&mut app).is_empty());
            let mut works = everything();
            works.built[2] = work(works.built[2].kind, 0, Stage::Building, 100);
            put(&mut app, works.clone());
            let first = projects(&mut app);
            assert_eq!(first.len(), works.built.len(), "{land}");
            let valley = app.world().resource::<Timeline>().valley().clone();
            for (index, (root, shown, at)) in &first {
                let work = &works.built[*index as usize];
                assert_eq!((shown.kind, shown.nth), (work.kind, work.nth));
                let site = space::ground(&valley, valley.site(work.kind, work.nth));
                assert!(at.translation.distance(site) < 6.0, "{land} {shown:?}");
                assert!(!meshes_of(&app, *root).is_empty(), "{land} {shown:?}");
            }

            // All of a land's works together.
            let meshes = app.world().resource::<Assets<Mesh>>();
            let triangles: usize = first
                .values()
                .flat_map(|(root, ..)| meshes_of(&app, *root))
                .filter_map(|id| {
                    meshes
                        .get(id)
                        .and_then(|m| m.indices().map(|i| i.len() / 3))
                })
                .sum();
            let draws: usize = first
                .values()
                .map(|(root, ..)| meshes_of(&app, *root).len())
                .sum();
            println!("{land}: {triangles} triangles, {draws} draws");
            assert!(triangles < 150_000, "{land}: {triangles}");
            assert!(draws < 60, "{land}: {draws}");

            let before: Vec<_> = first.values().map(|p| meshes_of(&app, p.0)).collect();
            works.built[2].done = 600;
            put(&mut app, works.clone());
            let after = projects(&mut app);
            for (k, (index, (root, ..))) in after.iter().enumerate() {
                assert_eq!(*root, first[index].0);
                assert_eq!(meshes_of(&app, *root) == before[k], *index != 2, "{land}");
            }

            // Gone back to before the last were begun.
            works.built.truncate(3);
            put(&mut app, works);
            assert_eq!(projects(&mut app).len(), 3);
        }
    }

    #[test]
    fn the_works_of_a_land_left_are_gone() {
        use kepler_sim::{Realm, Roads, Tradition};
        let realm = Realm::found(3, Tradition::Living, Roads::Open);
        let mut app = app(Timeline::of_realm(realm));
        app.add_plugins(crate::moving::MovingPlugin)
            .add_systems(Leave, forget::<Village>);
        app.update();
        put(&mut app, everything());
        assert!(!projects(&mut app).is_empty());
        assert!(
            app.world_mut()
                .resource_mut::<Timeline>()
                .show(Homeland::Desert)
        );
        for _ in 0..3 {
            app.update();
        }
        assert!(projects(&mut app).is_empty());
        assert!(app.world().resource::<Village>().works.built.is_empty());
    }

    #[test]
    fn a_work_and_a_burnt_house_are_worked_at_the_burnt_first() {
        for land in Homeland::ALL {
            let valley = Valley::generate_in(land, 7);
            let mut works = Works {
                built: vec![work(WorkKind::Barn, 0, Stage::Building, 100)],
                ..Works::default()
            };
            let near = |works: &Works, centre: [f32; 2]| {
                let Some(Task::Build(yard)) = task(&valley, works) else {
                    panic!("{land}: no building to work at");
                };
                for k in 0..12 {
                    let (at, facing) = yard.spot(&valley, k as f32 / 11.0);
                    let away = plan::distance(at, centre);
                    assert!((3.0..16.0).contains(&away), "{land}: {away}");
                    let ahead = [at[0] + facing[0] * 0.5, at[1] + facing[1] * 0.5];
                    assert!(plan::distance(ahead, centre) < away, "{land}: back turned");
                }
            };
            near(&works, valley.site(WorkKind::Barn, 0));
            works.burnt.push(Burnt {
                plot: 4,
                left: 1,
                event: EventId(0),
            });
            near(&works, valley.homes[4]);
            works.burnt.clear();
            works.built[0] = work(WorkKind::Clearing, 1, Stage::Building, 100);
            assert!(matches!(
                task(&valley, &works),
                Some(Task::Clear(f)) if f == valley.clearings[1]
            ));
            works.built[0].stage = Stage::Standing;
            assert!(task(&valley, &works).is_none());
        }
    }

    #[test]
    fn with_nothing_to_build_the_first_worn_work_is_mended() {
        let valley = Valley::generate(7);
        let mut works = everything();
        assert!(mended(&works).is_none() && task(&valley, &works).is_none());
        for index in [2, 5] {
            works.built[index].condition = WHOLE - 1;
        }
        works.built[0].stage = Stage::Ruined;
        works.built[0].condition = 0;
        let first = works.built[2];
        assert_eq!(mended(&works), Some(&first));
        let Some(Task::Build(yard)) = task(&valley, &works) else {
            panic!("nobody mends the {}", first.kind.title());
        };
        let (at, _) = yard.spot(&valley, 0.5);
        assert!(plan::distance(at, valley.site(first.kind, first.nth)) < 16.0);
        // Building and burnt houses come first.
        works.burnt.push(Burnt {
            plot: 4,
            left: 1,
            event: EventId(0),
        });
        assert!(mended(&works).is_none());
        works.burnt.clear();
        works.built[0].stage = Stage::Building;
        assert!(mended(&works).is_none());
    }

    #[test]
    fn a_clearing_becomes_a_field_and_its_trees_are_gone() {
        let works = |stage, done| Works {
            built: vec![work(WorkKind::Clearing, 0, stage, done)],
            ..Works::default()
        };
        for land in Homeland::ALL {
            let valley = Valley::generate_in(land, 7);
            let field = valley.clearings[0];
            let middle = field.centre;
            let gone = |w: &Works| felled(&valley, w).iter().any(|f| f.holds(middle));
            assert!(!gone(&works(Stage::Building, 100)), "{land}: only staked");
            assert!(gone(&works(Stage::Building, 300)), "{land}");
            assert!(gone(&works(Stage::Standing, 1000)), "{land}");
            let fields = |w: &Works| marks(&valley, w, 0).fields;
            let done = fields(&works(Stage::Standing, 1000));
            if grazed(land) {
                assert!(done.is_empty(), "{land} is grazed");
            } else {
                assert_eq!(done, vec![field]);
                let half = field_of(&valley, &works(Stage::Building, 800).built[0]);
                assert!(half.is_some_and(|(f, bare)| bare && f.size[0] < field.size[0]));
                assert!(fields(&works(Stage::Ruined, 1000)).is_empty());
            }
            // The heaps lie at its edge, not on it.
            let stumps = edge(&valley, &field, Look::Whole);
            let (low, high) = stumps.bounds();
            assert!(high.x - low.x > field.size[0].min(field.size[1]), "{land}");
        }
    }

    #[test]
    fn paths_lead_to_what_stands_and_water_runs_from_the_river() {
        for land in Homeland::ALL {
            let valley = Valley::generate_in(land, 7);
            let marks = marks(&valley, &everything(), 40);
            let buildings = everything().built.len() - 3;
            assert_eq!(marks.yards.len(), buildings, "{land}");
            assert_eq!(marks.paths.len(), buildings, "{land}");
            for path in &marks.paths {
                let home = path[0].distance(valley.square.into());
                assert!(home < 400.0, "{land}: a path from nowhere, {home}");
            }
            let route = water::route(&valley);
            let from = water::river_point(&valley, route[0].to_array());
            assert!(route[0].distance(from) < 20.0, "{land}: intake is dry");
            let end = route[route.len() - 1];
            let near = valley
                .fields
                .iter()
                .map(|f| end.distance(plan::nearest_in(f, end.to_array()).into()))
                .fold(f32::MAX, f32::min);
            assert!(near < 1.0, "{land}: ends {near} m short");
        }
    }

    #[test]
    fn a_ditch_goes_round_houses_and_the_square_in_soft_bends() {
        for land in Homeland::ALL {
            for seed in [1, 7, 23] {
                let valley = Valley::generate_in(land, seed);
                let route = water::route(&valley);
                let clear = |at: [f32; 2], room: f32| {
                    route
                        .windows(2)
                        .all(|s| plan::off_segment(at, s[0].into(), s[1].into()) >= room)
                };
                for &home in &valley.homes {
                    assert!(clear(home, 9.0), "{land} {seed}: through a house");
                }
                assert!(
                    clear(valley.square, plan::SQUARE_R),
                    "{land} {seed}: over the square"
                );
                let sharpest = route
                    .windows(3)
                    .filter(|w| w[0].distance(w[1]) > 0.5 && w[1].distance(w[2]) > 0.5)
                    .map(|w| (w[1] - w[0]).angle_to(w[2] - w[1]).abs())
                    .fold(0.0, f32::max);
                assert!(
                    sharpest.to_degrees() < 40.0,
                    "{land} {seed}: a kink of {}",
                    sharpest.to_degrees()
                );
            }
        }
    }

    #[test]
    fn the_wheel_waits_for_water() {
        assert_eq!(wheel_speed(100), 0.0);
        assert!(wheel_speed(800) > 0.0 && wheel_speed(1_600) > wheel_speed(800));
    }

    /// The colours of a mesh, for tests of what has been blackened.
    pub fn colours(mesh: &Mesh) -> Vec<[f32; 4]> {
        match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
            Some(VertexAttributeValues::Float32x4(c)) => c.clone(),
            _ => Vec::new(),
        }
    }
}
