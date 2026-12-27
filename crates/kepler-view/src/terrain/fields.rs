//! Fields: ploughed strips draped on the ground. Each strip is bare, sown, under
//! crop, ripe or cut, as the sim's totals say; stubble stays until winter, and
//! sheaves stand on what has been reaped while the harvest goes on. Which field
//! comes first is decoration: the nearest to the square.
//!
//! Its colours, and the earth banks of irrigated plots, are the land's row of
//! `scans/biome.rs`.
//!
//! A clearing the village has made is one more field, after the old ones; while
//! it is half made, half of it is turned earth.
//!
//! The surface is drawn by `fields.wesl`. Near the camera stalks stand on it, in
//! small shared patches; far off it is the surface alone.

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use kepler_sim::clock::Date;
use kepler_sim::valley::{Field, Valley};
use kepler_sim::world::{FieldStage, World};

use super::ground::{Snow, normal};
use super::{Builder, apart, hash, smooth, srgb};
use crate::bridge::{Phase, Timeline};
use crate::camera::MainCamera;
use crate::city::view::Cleared as Town;
use crate::moving::{ArriveSet, OfLand, Visited, on_arrival};
use crate::scans::biome::{self, Biome};
use crate::scans::{self, Land, Scans};
use crate::settlement::projects::{self, ReadVillage, Village};
use crate::space;

/// Width of one strip between furrows, metres.
const STRIP_M: f32 = 8.0;
/// Longest stretch of a strip that may ignore the ground, metres.
const SEGMENT_M: f32 = 10.0;
/// Height of the soil above the ground mesh, metres.
const LIFT_M: f32 = 0.16;
/// Grass left round each field; as in `fields.wesl` and the ground's shader.
const MARGIN_M: f32 = 2.0;
/// Height of a full crop and of stubble, metres.
const CROP_M: f32 = 0.95;
const STUBBLE_M: f32 = 0.16;
/// Side of one patch of stalks, metres.
const PATCH_M: f32 = 4.0;
/// Stalks are planted this far round the ground before the camera, metres.
const PATCH_REACH_M: f32 = 75.0;
/// They thin out between these distances from the eye, metres.
const PATCH_FADE: (f32, f32) = (95.0, 130.0);
/// Stooks stand this far apart along a strip, and are seen this far, metres.
const STOOK_EVERY_M: f32 = 15.0;
const STOOK_FADE: (f32, f32) = (1_600.0, 2_000.0);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Strip {
    Bare,
    Sown,
    /// Growth in steps of a fortieth.
    Crop(u8),
    Ripe(u8),
    Stubble,
}

/// What all the fields together show, as shares of 0..=1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Season {
    stage: FieldStage,
    sown: f32,
    cut: f32,
    growth: u8,
    /// Harvested this autumn: the stubble still stands.
    stubble: bool,
}

impl Season {
    fn of(world: &World, month: u8) -> Self {
        let farm = &world.agriculture;
        let arable = f64::from(world.land.arable_ha).max(1.0);
        let grain = farm.harvested_grams + farm.standing_grams;
        Self {
            stage: farm.stage,
            sown: (farm.sown_ha / arable).clamp(0.0, 1.0) as f32,
            cut: if grain > 0 {
                farm.harvested_grams as f32 / grain as f32
            } else {
                0.0
            },
            growth: (farm.growth.clamp(0.0, 1.0) * 40.0).round() as u8,
            stubble: farm.harvested_grams > 0 && (8..=11).contains(&month),
        }
    }

    /// What strip `strip` of `strips` in field `field` of `count` shows. Fields
    /// are filled one after another, each strip by strip.
    fn strip(&self, field: usize, count: usize, strip: usize, strips: usize) -> Strip {
        let place = (field as f32 + (strip as f32 + 0.5) / strips as f32) / count as f32;
        if place >= self.sown {
            return Strip::Bare;
        }
        match self.stage {
            FieldStage::Fallow if self.stubble => Strip::Stubble,
            FieldStage::Fallow => Strip::Bare,
            FieldStage::Sowing => Strip::Sown,
            FieldStage::Growing => Strip::Crop(self.growth),
            FieldStage::Harvesting if place < self.sown * self.cut => Strip::Stubble,
            FieldStage::Harvesting => Strip::Ripe(self.growth),
        }
    }
}

/// The strips of a field, their width, and how far they run either side.
fn strips(field: &Field) -> (usize, f32, f32) {
    let count = (field.size[0] / STRIP_M).round().max(1.0) as usize;
    (
        count,
        field.size[0] / count as f32,
        field.size[1] * 0.5 - MARGIN_M,
    )
}

/// Between its blades a crop has shade.
const STANDS: Vec3 = Vec3::new(0.92, 0.80, 0.78);

/// The mean colours, linear, of the strips of every field as `fields.wesl` has them
/// from far off; `dry` is how parched the soil is.
pub(super) fn colours<'a>(
    valley: &'a Valley,
    world: &World,
    dry: f32,
) -> impl Iterator<Item = (&'a Field, Vec<Vec3>)> {
    let season = Season::of(world, Date::at(world.tick).month);
    let plot = &Biome::of(valley.homeland).plot;
    let soil = Vec3::from(plot.soil_wet).lerp(plot.soil_dry.into(), dry);
    let count = valley.fields.len();
    // Ridge by ridge it is half in its own shade.
    let ploughed = soil * Vec3::new(0.70, 0.80, 0.94);
    let colour = move |strip: Strip| match strip {
        Strip::Bare => ploughed,
        Strip::Sown => ploughed * 0.82,
        Strip::Crop(growth) => {
            let grown = f32::from(growth) / 40.0;
            let green = Vec3::new(0.150, 0.215, 0.040);
            let leaf = green.lerp(Vec3::new(0.075, 0.130, 0.036), smooth(0.25, 0.75, grown));
            let leaf = leaf.lerp(Vec3::new(0.340, 0.250, 0.095), dry * 0.65);
            (soil * 0.85).lerp(leaf * STANDS, smooth(0.02, 0.45, grown))
        }
        Strip::Ripe(_) => Vec3::new(0.405, 0.255, 0.060).lerp(Vec3::new(0.480, 0.350, 0.130), dry),
        Strip::Stubble => soil.lerp(Vec3::new(0.390, 0.285, 0.115), 0.55),
    };
    valley.fields.iter().enumerate().map(move |(n, field)| {
        let many = strips(field).0;
        let of = |k| colour(season.strip(n, count, k, many));
        (field, (0..many).map(of).collect())
    })
}

/// A place in the field's own frame, on the ground.
fn place(valley: &Valley, field: &Field, local: Vec2) -> Vec3 {
    let p = Vec2::from(field.centre) + Vec2::from_angle(field.angle).rotate(local);
    space::ground(valley, p.to_array())
}

/// The number the shader knows a strip's state by, and how far it has grown.
fn code(strip: Strip) -> (f32, f32) {
    match strip {
        Strip::Bare => (0.0, 0.0),
        Strip::Sown => (1.0, 0.0),
        Strip::Crop(g) => (2.0, f32::from(g) / 40.0),
        Strip::Ripe(g) => (3.0, f32::from(g) / 40.0),
        Strip::Stubble => (4.0, 0.0),
    }
}

/// The surface of a field. Colour: state, growth, the field's tone and angle.
/// First uv: metres from the field's corner; second: the field's size. Nothing is
/// left of it where the town has come.
fn surface(
    valley: &Valley,
    field: &Field,
    (index, count): (usize, usize),
    season: Season,
    town: Option<&Town>,
) -> Mesh {
    let (strips, width, reach) = strips(field);
    let segments = (2.0 * reach / SEGMENT_M).ceil().max(1.0) as usize;
    let half = Vec2::from(field.size) * 0.5;
    let tone = hash(index as i32, 0, 51);
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut colours = Vec::new();
    let mut uvs = Vec::new();
    let mut sizes = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    for strip in 0..strips {
        let (state, grown) = code(season.strip(index, count, strip, strips));
        let x0 = -half.x + strip as f32 * width;
        let edges = [x0, x0 + width].map(|x| x.clamp(MARGIN_M - half.x, half.x - MARGIN_M));
        let first = positions.len() as u32;
        for k in 0..=segments {
            let y = -reach + 2.0 * reach * k as f32 / segments as f32;
            for x in edges {
                let at = place(valley, field, Vec2::new(x, y));
                let p = space::to_valley(valley, at);
                positions.push((at + Vec3::Y * LIFT_M).to_array());
                normals.push(normal(valley, p, 30.0).to_array());
                colours.push([state, grown, tone, field.angle]);
                uvs.push([x + half.x, y + half.y]);
                sizes.push(field.size);
            }
        }
        for k in 0..segments as u32 {
            let a = first + 2 * k;
            let [p, q] = [a, a + 3].map(|i| Vec3::from(positions[i as usize]));
            if is_taken(town, space::to_valley(valley, p.midpoint(q))) {
                continue;
            }
            indices.extend([a, a + 1, a + 3, a, a + 3, a + 2]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, sizes)
    .with_inserted_indices(Indices::U32(indices))
}

/// Whether the town has built over a place or ploughs it, in valley metres.
fn is_taken(town: Option<&Town>, at: [f32; 2]) -> bool {
    town.is_some_and(|town| town.is_taken(at))
}

/// What stands on a strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Blades {
    Green,
    Ripe,
    Stubble,
}

#[derive(Clone, Copy, Debug)]
struct Patch {
    /// Centre in the field's frame.
    local: Vec2,
    /// Size against [`PATCH_M`] across and along.
    stretch: Vec2,
    kind: Blades,
    height: f32,
}

/// Every patch of stalks a field would have, if all of it were near.
fn patches(field: &Field, season: Season, index: usize, count: usize) -> Vec<Patch> {
    let (strips, width, reach) = strips(field);
    let inner = field.size[0] - 2.0 * MARGIN_M;
    if inner <= 0.0 || reach <= 0.0 {
        return Vec::new();
    }
    let across = (inner / PATCH_M).round().max(1.0) as usize;
    let along = (2.0 * reach / PATCH_M).round().max(1.0) as usize;
    let size = Vec2::new(inner / across as f32, 2.0 * reach / along as f32);
    let mut out = Vec::new();
    for i in 0..across {
        let x = -inner * 0.5 + (i as f32 + 0.5) * size.x;
        let strip = (((x + field.size[0] * 0.5) / width) as usize).min(strips - 1);
        let (kind, height) = match season.strip(index, count, strip, strips) {
            Strip::Bare | Strip::Sown => continue,
            Strip::Crop(g) => (Blades::Green, CROP_M * f32::from(g) / 40.0),
            Strip::Ripe(g) => (Blades::Ripe, CROP_M * f32::from(g) / 40.0),
            Strip::Stubble => (Blades::Stubble, STUBBLE_M),
        };
        if height < 0.04 {
            continue;
        }
        out.extend((0..along).map(|j| Patch {
            local: Vec2::new(x, -reach + (j as f32 + 0.5) * size.y),
            stretch: size / PATCH_M,
            kind,
            height,
        }));
    }
    out
}

/// Where sheaves stand: on what has been reaped, while the harvest goes on.
fn stooks(field: &Field, season: Season, index: usize, count: usize) -> Vec<Vec2> {
    if season.stage != FieldStage::Harvesting {
        return Vec::new();
    }
    let (strips, width, reach) = strips(field);
    let along = (2.0 * reach / STOOK_EVERY_M).floor().max(0.0) as usize;
    let half = field.size[0] * 0.5;
    let mut out = Vec::new();
    for strip in 0..strips {
        if season.strip(index, count, strip, strips) != Strip::Stubble {
            continue;
        }
        let x = -half + (strip as f32 + 0.5) * width;
        out.extend((0..along).map(|j| {
            let shake = |salt| hash((index * 64 + strip) as i32, j as i32, salt) - 0.5;
            let y = -reach + (j as f32 + 0.5) * STOOK_EVERY_M;
            Vec2::new(x + 1.2 * shake(52), y + 3.0 * shake(53))
        }));
    }
    out
}

/// A patch of thin leaning stalks of height about 1, over [`PATCH_M`] square.
fn stalks(kind: Blades, variant: i32) -> Mesh {
    let (count, width, foot, tip) = match kind {
        Blades::Green => (190, 0.075, srgb(0.20, 0.29, 0.10), srgb(0.47, 0.57, 0.24)),
        Blades::Ripe => (190, 0.055, srgb(0.50, 0.39, 0.17), srgb(0.78, 0.63, 0.31)),
        Blades::Stubble => (170, 0.07, srgb(0.46, 0.36, 0.18), srgb(0.76, 0.65, 0.38)),
    };
    let side = (count as f32).sqrt().ceil() as i32;
    let cell = PATCH_M / side as f32;
    let mut mesh = Builder::default();
    for n in 0..count {
        let r = |salt| hash(n, variant, salt);
        let at = Vec3::new(
            (n % side) as f32 * cell + cell * r(81) - PATCH_M * 0.5,
            0.0,
            (n / side) as f32 * cell + cell * r(82) - PATCH_M * 0.5,
        );
        let turn = TAU * r(83);
        let across = Vec3::new(turn.cos(), 0.0, turn.sin()) * width * 0.5;
        let lean = Vec3::new(r(84) - 0.5, 0.0, r(85) - 0.5) * 0.45;
        let height = 0.7 + 0.4 * r(86);
        let top = at + lean + Vec3::Y * height;
        let tone = 0.8 + 0.4 * r(87);
        // Lit like the ground they stand on, whichever way they face.
        let up = (Vec3::Y + lean * 0.8).normalize();
        let a = mesh.vertex(at - across, up, foot * tone);
        let b = mesh.vertex(at + across, up, foot * tone);
        let c = mesh.vertex(top, up, tip * tone);
        mesh.indices.extend([a, b, c]);
        if kind == Blades::Ripe && n % 2 == 0 {
            // The ear, nodding.
            let neck = top - Vec3::Y * 0.02;
            let nod = lean.normalize_or_zero() * 0.07;
            let ear = [
                neck - Vec3::Y * 0.07,
                neck + across * 1.1,
                neck + nod + Vec3::Y * 0.09,
                neck - across * 1.1,
            ]
            .map(|p| mesh.vertex(p, up, tip * tone * 1.12));
            mesh.quad(ear);
        }
    }
    mesh.build()
}

/// Six sheaves leaning on one another.
fn stook() -> Mesh {
    const SIDES: usize = 5;
    let straw = srgb(0.70, 0.55, 0.26);
    let mut mesh = Builder::default();
    for sheaf in 0..6 {
        let side = if sheaf % 2 == 0 { -1.0 } else { 1.0 };
        let along = (sheaf / 2 - 1) as f32 * 0.42;
        let foot = Vec3::new(side * 0.42, -0.05, along);
        let head = Vec3::new(side * 0.04, 1.05, along * 0.9);
        let axis = (head - foot).normalize();
        let right = axis.cross(Vec3::Z).normalize();
        let back = axis.cross(right);
        // Butt, waist where it is bound, ears fanning out, and the point.
        let rings = [
            (0.0, 0.20, 0.75),
            (0.55, 0.11, 0.55),
            (0.82, 0.23, 1.0),
            (1.05, 0.02, 1.15),
        ];
        let first = mesh.positions.len() as u32;
        for (t, radius, shade) in rings {
            for k in 0..SIDES {
                let a = TAU * k as f32 / SIDES as f32;
                let out = right * a.cos() + back * a.sin();
                let rough = 1.0 + 0.35 * (hash(sheaf, k as i32, 54) - 0.5);
                mesh.vertex(
                    foot.lerp(head, t) + out * radius * rough,
                    (out + Vec3::Y * 0.3).normalize(),
                    straw * shade * (0.8 + 0.4 * hash(k as i32, sheaf, 55)),
                );
            }
        }
        for ring in 0..rings.len() as u32 - 1 {
            for k in 0..SIDES as u32 {
                let (a, b) = (k, (k + 1) % SIDES as u32);
                let low = first + ring * SIDES as u32;
                let high = low + SIDES as u32;
                mesh.quad([low + a, low + b, high + b, high + a]);
            }
        }
    }
    mesh.build()
}

/// The land's colours of a field, as `fields.wesl` reads them.
#[derive(Clone, Copy, Debug, ShaderType)]
struct Plots {
    soil_wet: Vec4,
    soil_dry: Vec4,
    margin: [Vec4; 3],
    /// 1 where little banks cut the strips into basins.
    basins: Vec4,
}

impl Plots {
    fn of(plot: &biome::Plot) -> Self {
        let colour = |c: [f32; 3]| Vec3::from(c).extend(0.0);
        Self {
            soil_wet: colour(plot.soil_wet),
            soil_dry: colour(plot.soil_dry),
            margin: plot.margin.map(colour),
            basins: Vec4::splat(f32::from(u8::from(plot.basins))),
        }
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(super) struct FieldScans {
    #[uniform(100)]
    season: scans::Season,
    #[texture(101, dimension = "2d_array")]
    #[sampler(102)]
    colour: Handle<Image>,
    #[texture(103, dimension = "2d_array")]
    normal: Handle<Image>,
    #[uniform(104)]
    plots: Plots,
}

impl MaterialExtension for FieldScans {
    fn fragment_shader() -> ShaderRef {
        "embedded://kepler_view/terrain/fields.wesl".into()
    }
}

type Soil = ExtendedMaterial<StandardMaterial, FieldScans>;

/// Variants of each patch of stalks.
const VARIANTS: usize = 3;

/// The meshes and materials everything on the fields shares.
#[derive(Resource)]
pub(super) struct Kit {
    soil: Handle<Soil>,
    stalks: BTreeMap<Blades, [Handle<Mesh>; VARIANTS]>,
    /// One per kind, so that drought and snow reach the stalks.
    leaves: BTreeMap<Blades, Handle<StandardMaterial>>,
    stook: Handle<Mesh>,
    straw: Handle<StandardMaterial>,
}

/// A field's place in the order of work, nearest the square first.
#[derive(Component)]
pub(super) struct Plot {
    field: Field,
    order: usize,
    /// Turned earth on which nothing is sown yet.
    bare: bool,
    /// What its mesh and sheaves show now, and among how many fields.
    shown: Option<(Season, usize)>,
}

impl Plot {
    fn season(&self, season: Season) -> Season {
        if self.bare {
            Season {
                sown: 0.0,
                ..season
            }
        } else {
            season
        }
    }
}

/// A field that was not there when the land was made: which clearing.
#[derive(Component)]
pub(super) struct Cleared(u32);

/// A stook of the field with this order.
#[derive(Component)]
pub(super) struct Stook(usize);

/// A patch of stalks: the field's order and its number among the patches.
#[derive(Component)]
pub(super) struct Stalks(usize, usize);

fn leaf() -> StandardMaterial {
    StandardMaterial {
        perceptual_roughness: 0.85,
        reflectance: 0.15,
        cull_mode: None,
        ..default()
    }
}

pub(super) fn spawn(
    timeline: Res<Timeline>,
    server: Res<AssetServer>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut soils: ResMut<Assets<Soil>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let valley = timeline.valley();
    let mut fields = valley.fields.clone();
    fields
        .sort_by(|a, b| apart(a.centre, valley.square).total_cmp(&apart(b.centre, valley.square)));
    let soil = soils.add(Soil {
        base: StandardMaterial {
            reflectance: 0.3,
            ..default()
        },
        extension: FieldScans {
            season: scans::Season {
                tint: Vec3::ONE,
                ..default()
            },
            // Loaded, with their sampler, by the scans.
            colour: server.load("textures/ground_colour.ktx2"),
            normal: server.load("textures/ground_normal.ktx2"),
            plots: Plots::of(&Biome::of(timeline.world().homeland).plot),
        },
    });
    let kinds = [Blades::Green, Blades::Ripe, Blades::Stubble];
    commands.insert_resource(Kit {
        soil: soil.clone(),
        stalks: kinds
            .map(|k| (k, [0, 1, 2].map(|v| meshes.add(stalks(k, v)))))
            .into(),
        leaves: kinds.map(|k| (k, materials.add(leaf()))).into(),
        stook: meshes.add(stook()),
        straw: materials.add(StandardMaterial {
            perceptual_roughness: 0.9,
            reflectance: 0.15,
            ..default()
        }),
    });
    for (order, field) in fields.into_iter().enumerate() {
        commands.spawn((
            Plot {
                field,
                order,
                bare: false,
                shown: None,
            },
            Mesh3d(meshes.add(Builder::default().build())),
            MeshMaterial3d(soil.clone()),
            OfLand::of(&timeline),
        ));
    }
}

/// Add the fields the village has cleared, and take away those it has lost
/// again.
pub(super) fn clear(
    timeline: Res<Timeline>,
    village: Res<Village>,
    kit: Res<Kit>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    cleared: Query<(Entity, &Cleared, &Plot)>,
    stooks: Query<(Entity, &Stook)>,
) {
    let valley = timeline.valley();
    let mut wanted: BTreeMap<u32, (Field, bool)> = village
        .works
        .built
        .iter()
        .filter_map(|w| projects::field_of(valley, w).map(|f| (w.nth, f)))
        .collect();
    for (entity, clearing, plot) in &cleared {
        if wanted.get(&clearing.0) == Some(&(plot.field, plot.bare)) {
            wanted.remove(&clearing.0);
            continue;
        }
        commands.entity(entity).despawn();
        for (entity, stook) in &stooks {
            if stook.0 == plot.order {
                commands.entity(entity).despawn();
            }
        }
    }
    for (nth, (field, bare)) in wanted {
        commands.spawn((
            Plot {
                field,
                order: valley.fields.len() + nth as usize,
                bare,
                shown: None,
            },
            Cleared(nth),
            Mesh3d(meshes.add(Builder::default().build())),
            MeshMaterial3d(kit.soil.clone()),
            OfLand::of(&timeline),
        ));
    }
}

/// Fields rebuilt per frame when their state changes.
const PER_FRAME: usize = 3;

fn range(fade: (f32, f32)) -> VisibilityRange {
    VisibilityRange {
        start_margin: 0.0..0.0,
        end_margin: fade.0..fade.1,
        use_aabb: false,
    }
}

pub(super) fn follow(
    timeline: Res<Timeline>,
    kit: Res<Kit>,
    mut commands: Commands,
    mut plots: Query<(&mut Plot, &Mesh3d)>,
    standing: Query<(Entity, &Stook)>,
    town: Option<Res<Town>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let season = Season::of(timeline.world(), timeline.date().month);
    let valley = timeline.valley();
    let count = plots.iter().count();
    // A few per frame, as with the ground; the first time all at once.
    let mut left = PER_FRAME;
    if town.as_ref().is_some_and(|town| town.is_changed()) {
        // Houses may stand on any of them by now.
        for (mut plot, _) in &mut plots {
            plot.shown = plot.shown.map(|(season, _)| (season, 0));
        }
    }
    let town = town.as_deref();
    for (mut plot, handle) in &mut plots {
        if plot.shown == Some((season, count)) {
            continue;
        }
        if plot.shown.is_some() {
            if left == 0 {
                break;
            }
            left -= 1;
        }
        plot.shown = Some((season, count));
        let (field, order) = (plot.field, plot.order);
        let season = plot.season(season);
        if let Some(mut old) = meshes.get_mut(&handle.0) {
            *old = surface(valley, &field, (order, count), season, town);
        }
        for (entity, stook) in &standing {
            if stook.0 == order {
                commands.entity(entity).despawn();
            }
        }
        for (n, local) in stooks(&field, season, order, count).iter().enumerate() {
            let p = Vec2::from(field.centre) + Vec2::from_angle(field.angle).rotate(*local);
            if is_taken(town, p.into()) {
                continue;
            }
            let at = place(valley, &field, *local) + Vec3::Y * LIFT_M;
            let turn = field.angle + 0.5 * (hash(order as i32, n as i32, 56) - 0.5);
            let size = 1.1 + 0.3 * hash(order as i32, n as i32, 57);
            commands.spawn((
                Stook(order),
                OfLand::of(&timeline),
                Mesh3d(kit.stook.clone()),
                MeshMaterial3d(kit.straw.clone()),
                Transform::from_translation(at)
                    .with_rotation(Quat::from_rotation_y(turn))
                    .with_scale(Vec3::splat(size)),
                range(STOOK_FADE),
            ));
        }
    }
}

/// The ground before the camera, where stalks are worth drawing.
fn before(camera: &Transform) -> Vec3 {
    let ahead = camera.forward().with_y(0.0).normalize_or_zero();
    camera.translation + ahead * PATCH_REACH_M * 0.6
}

#[derive(Default)]
pub(super) struct Planted {
    at: Option<Vec3>,
    season: Option<Season>,
    /// Order, place and bareness of the fields.
    plots: Vec<(usize, Field, bool)>,
}

/// Keep stalks standing on the ground before the camera.
pub(super) fn sow_near(
    timeline: Res<Timeline>,
    kit: Res<Kit>,
    camera: Query<&Transform, With<MainCamera>>,
    plots: Query<&Plot>,
    planted: Query<(Entity, &Stalks)>,
    town: Option<Res<Town>>,
    mut last: Local<Visited<Planted>>,
    mut commands: Commands,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let valley = timeline.valley();
    let season = Season::of(timeline.world(), timeline.date().month);
    let centre = before(camera);
    let last = last.of(&timeline);
    let moved = last.at.is_none_or(|at| at.distance(centre) > PATCH_M * 1.5);
    let mut fields: Vec<_> = plots.iter().map(|p| (p.order, p.field, p.bare)).collect();
    fields.sort_by_key(|f| f.0);
    let changed = last.season != Some(season)
        || last.plots != fields
        || town.as_ref().is_some_and(|town| town.is_changed());
    let town = town.as_deref();
    if !moved && !changed {
        return;
    }
    *last = Planted {
        at: Some(centre),
        season: Some(season),
        plots: fields,
    };
    let mut there: BTreeMap<(usize, usize), Entity> = BTreeMap::new();
    for (entity, key) in &planted {
        if changed {
            commands.entity(entity).despawn();
        } else {
            there.insert((key.0, key.1), entity);
        }
    }
    // Too high up to tell stalks from the surface.
    let high = camera.translation.y - space::height(valley, camera.translation) > PATCH_FADE.1;
    let near = Vec2::from(space::to_valley(valley, centre));
    let count = plots.iter().count();
    for plot in &plots {
        let field = &plot.field;
        let round = Vec2::from(field.size).length() * 0.5 + PATCH_REACH_M;
        if high || near.distance(field.centre.into()) > round {
            continue;
        }
        let turn = Vec2::from_angle(field.angle);
        let season = plot.season(season);
        for (n, patch) in patches(field, season, plot.order, count).iter().enumerate() {
            let p = Vec2::from(field.centre) + turn.rotate(patch.local);
            if is_taken(town, p.into()) || p.distance(near) > PATCH_REACH_M {
                continue;
            }
            if there.remove(&(plot.order, n)).is_some() {
                continue;
            }
            let pick = hash(plot.order as i32, n as i32, 58);
            let variant = (pick * VARIANTS as f32) as usize % VARIANTS;
            let flip = if hash(n as i32, plot.order as i32, 59) > 0.5 {
                std::f32::consts::PI
            } else {
                0.0
            };
            let at = place(valley, field, patch.local) + Vec3::Y * LIFT_M;
            commands.spawn((
                Stalks(plot.order, n),
                OfLand::of(&timeline),
                Mesh3d(kit.stalks[&patch.kind][variant].clone()),
                MeshMaterial3d(kit.leaves[&patch.kind].clone()),
                Transform::from_translation(at)
                    .with_rotation(Quat::from_rotation_y(field.angle + flip))
                    .with_scale(Vec3::new(patch.stretch.x, patch.height, patch.stretch.y)),
                range(PATCH_FADE),
                NotShadowCaster,
            ));
        }
    }
    for entity in there.into_values() {
        commands.entity(entity).despawn();
    }
}

/// Give the soil the sky the ground has, and the stalks its drought and snow.
pub(super) fn weather(
    kit: Res<Kit>,
    snow: Res<Snow>,
    scans: Res<Scans>,
    lands: Res<Assets<Land>>,
    mut soils: ResMut<Assets<Soil>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(season) = lands.get(&scans.land).map(|l| l.extension.season) else {
        return;
    };
    if soils
        .get(&kit.soil)
        .is_some_and(|s| s.extension.season != season)
        && let Some(mut soil) = soils.get_mut(&kit.soil)
    {
        soil.extension.season = season;
    }
    let parched = Vec3::ONE.lerp(Vec3::new(1.35, 1.05, 0.8), season.dry);
    for (kind, handle) in &kit.leaves {
        let tint = if *kind == Blades::Green {
            parched
        } else {
            Vec3::ONE
        };
        // The stalks' colour only multiplies, so snow on them is a strong gain.
        let tint = tint.lerp(Vec3::new(2.2, 2.6, 3.6), f32::from(snow.0) / 8.0);
        let colour = Color::linear_rgb(tint.x, tint.y, tint.z);
        if materials
            .get(handle)
            .is_some_and(|m| m.base_color != colour)
            && let Some(mut material) = materials.get_mut(handle)
        {
            material.base_color = colour;
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    embedded_asset!(app, "fields.wesl");
    on_arrival(app, spawn.in_set(ArriveSet::Build));
    app.add_plugins(MaterialPlugin::<Soil>::default())
        .init_resource::<Village>()
        .add_systems(
            Update,
            (
                clear.run_if(resource_changed::<Village>),
                follow,
                sow_near,
                weather,
            )
                .chain()
                .after(ReadVillage)
                .in_set(Phase::Show),
        );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn harvest(sown: f32, cut: f32) -> Season {
        Season {
            stage: FieldStage::Harvesting,
            sown,
            cut,
            growth: 40,
            stubble: false,
        }
    }

    #[test]
    fn strips_add_up_to_the_sims_shares() {
        let season = harvest(0.8, 0.5);
        let all: Vec<_> = (0..10)
            .flat_map(|f| (0..10).map(move |s| season.strip(f, 10, s, 10)))
            .collect();
        let share = |kind| all.iter().filter(|s| **s == kind).count();
        assert_eq!(share(Strip::Stubble), 40);
        assert_eq!(share(Strip::Ripe(40)), 40);
        assert_eq!(share(Strip::Bare), 20);
    }

    #[test]
    fn fallow_fields_are_bare() {
        let season = Season {
            stage: FieldStage::Fallow,
            ..harvest(1.0, 0.0)
        };
        assert_eq!(season.strip(0, 10, 0, 10), Strip::Bare);
        let autumn = Season {
            stubble: true,
            ..season
        };
        assert_eq!(autumn.strip(0, 10, 0, 10), Strip::Stubble);
    }

    fn field() -> Field {
        Field {
            centre: [1_000.0, 1_000.0],
            size: [80.0, 120.0],
            angle: 0.4,
        }
    }

    #[test]
    fn blades_and_stooks_stand_only_where_the_sim_says() {
        let season = harvest(1.0, 0.5);
        let patches = patches(&field(), season, 0, 1);
        assert!(!patches.is_empty());
        for p in &patches {
            let inner = field().size[0] * 0.5 - MARGIN_M;
            assert!(p.local.x.abs() < inner && p.local.y.abs() < field().size[1] * 0.5);
        }
        let cut = |k| patches.iter().filter(|p| p.kind == k).count();
        assert!(cut(Blades::Stubble) > 0 && cut(Blades::Ripe) > 0);
        let stooks = stooks(&field(), season, 0, 1);
        assert!(!stooks.is_empty());
        // Only the cut half, the western strips.
        assert!(stooks.iter().all(|at| at.x < 0.0));
        assert!(super::stooks(&field(), harvest(1.0, 0.0), 0, 1).is_empty());
        let fallow = Season {
            stage: FieldStage::Fallow,
            ..season
        };
        assert!(super::patches(&field(), fallow, 0, 1).is_empty());
    }

    #[test]
    fn stalks_are_sown_again_only_when_a_field_changes() {
        let timeline = Timeline::of(crate::bridge::world_at(7, 3, [7, 1], 9, false));
        let field = timeline.valley().fields[0];
        let at = space::ground(timeline.valley(), field.centre) + Vec3::Y * 20.0;
        let kinds = [Blades::Green, Blades::Ripe, Blades::Stubble];
        let mut app = App::new();
        app.insert_resource(timeline)
            .init_resource::<Village>()
            .insert_resource(Kit {
                soil: default(),
                stalks: kinds.map(|k| (k, default())).into(),
                leaves: kinds.map(|k| (k, default())).into(),
                stook: default(),
                straw: default(),
            })
            .add_systems(Update, sow_near);
        app.world_mut()
            .spawn((MainCamera, Transform::from_translation(at)));
        let plot = app
            .world_mut()
            .spawn(Plot {
                field,
                order: 0,
                bare: false,
                shown: None,
            })
            .id();
        app.update();
        let stalks = |app: &mut App| {
            let mut query = app.world_mut().query_filtered::<Entity, With<Stalks>>();
            let mut all: Vec<Entity> = query.iter(app.world()).collect();
            all.sort();
            all
        };
        let first = stalks(&mut app);
        assert!(!first.is_empty(), "nothing stands in July");
        // A day of building somewhere else.
        app.world_mut().resource_mut::<Village>().works.labour += 1;
        app.update();
        assert_eq!(stalks(&mut app), first);
        app.world_mut().get_mut::<Plot>(plot).expect("plot").bare = true;
        app.update();
        assert_ne!(stalks(&mut app), first);
    }
}
