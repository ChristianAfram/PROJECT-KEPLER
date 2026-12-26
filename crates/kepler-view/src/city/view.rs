//! The settlement on screen: takes what [`super::picture`] made beside the frame,
//! and keeps up with the hour, the season and the camera.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::{NoAutoAabb, VisibilityRange};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::MeshTag;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use kepler_sim::Homeland;
use kepler_sim::growth::{Era, Growth};
use kepler_sim::people::Activity;
use kepler_sim::valley::Valley;

use super::draw::{Cells, Drawn};
use super::geo::{P, number, p};
use super::picture::{Picture, Settlement, tile};
use super::pieces::{Cover, NOTHING, Piece, Shape, Use};
use super::plan::Site;
use super::woods;
use super::{clutter, lights, passers};
use crate::bridge::{Phase, Timeline};
use crate::camera::MainCamera;
use crate::capture::Capture;
use crate::crowd::Guests;
use crate::figures::Figures;
use crate::moving::{ArriveSet, Leave, OfLand, on_arrival};
use crate::scans::{Built, Land, Scans, Season};
use crate::settlement::plan::{self as village, Shape as Cottage};
use crate::settlement::ways;
use crate::sky::sun;
use crate::worn::Worn;

/// The growth to show, or none: then the village is all there is. The simulation
/// does not fill it yet.
#[derive(Resource, Clone, Default)]
pub struct Shown(pub Option<Arc<Growth>>);

/// Distances at which a cottage gives way to its plainer twin, as in `city.wesl`,
/// and how many there are at most.
const COTTAGES_M: (f32, f32) = (105.0, 125.0);
const MOST_COTTAGES: usize = 160;
/// Halls whose smoke is drawn, wisps of each, seconds a wisp lives.
const SMOKING: usize = 48;
const WISPS: usize = 7;
const WISP_S: f32 = 26.0;
/// Light behind a cottage window, as in the village.
const WINDOW: LinearRgba = LinearRgba::rgb(2.0, 0.9, 0.21);
/// Share of the leaves turned, and of the crowns bare, by month.
const AUTUMN: [f32; 12] = [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3, 0.85, 1.0, 1.0];
const BARE: [f32; 12] = [
    1.0, 1.0, 0.93, 0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.12, 0.72, 1.0,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct Hour {
    /// How dark it is, and the share of people in and awake, 0 to 1.
    pub(super) dark: f32,
    pub(super) awake: f32,
    autumn: f32,
    bare: f32,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct Rows {
    #[uniform(100)]
    season: Season,
    #[uniform(101)]
    hour: Hour,
    #[storage(102, read_only)]
    rows: Handle<ShaderBuffer>,
    #[texture(103, dimension = "2d_array")]
    #[sampler(104)]
    colour: Handle<Image>,
    #[texture(105, dimension = "2d_array")]
    normal: Handle<Image>,
}

const CITY: &str = "embedded://kepler_view/city/city.wesl";
const PAVING: &str = "embedded://kepler_view/city/paving.wesl";

impl MaterialExtension for Rows {
    fn vertex_shader() -> ShaderRef {
        CITY.into()
    }
    fn fragment_shader() -> ShaderRef {
        CITY.into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        CITY.into()
    }
    fn prepass_fragment_shader() -> ShaderRef {
        CITY.into()
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct Paved {
    #[uniform(100)]
    season: Season,
    #[uniform(101)]
    hour: Hour,
    #[texture(103, dimension = "2d_array")]
    #[sampler(104)]
    colour: Handle<Image>,
    #[texture(105, dimension = "2d_array")]
    normal: Handle<Image>,
    /// The homeland, and whether fields are worked with machines.
    #[uniform(106)]
    land: Vec4,
    #[storage(107, read_only)]
    looks: Handle<ShaderBuffer>,
}

impl MaterialExtension for Paved {
    fn vertex_shader() -> ShaderRef {
        PAVING.into()
    }
    fn fragment_shader() -> ShaderRef {
        PAVING.into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        PAVING.into()
    }
}

type Houses = ExtendedMaterial<StandardMaterial, Rows>;
type Streets = ExtendedMaterial<StandardMaterial, Paved>;

/// Meshes and materials of every settlement of the shown land.
#[derive(Resource)]
pub(super) struct Stock {
    houses: Handle<Houses>,
    streets: Handle<Streets>,
    meshes: BTreeMap<(u8, usize), Handle<Mesh>>,
    pub(super) glass: Handle<StandardMaterial>,
    pub(super) haze: Handle<StandardMaterial>,
    smoke: Handle<StandardMaterial>,
    /// What the materials were last told.
    season: Season,
    pub(super) hour: Hour,
}

/// Everything of the settlement that is spawned anew with it.
#[derive(Component)]
pub(super) struct Part;

#[derive(Component)]
struct Wisp(usize);

struct Work {
    settlement: Settlement,
    picture: Picture,
    growth: Arc<Growth>,
    visit: u32,
}

/// The settlement being laid out, and what stands.
#[derive(Resource, Default)]
pub struct Works {
    task: Option<Task<Work>>,
    began: Option<Instant>,
    kept: Settlement,
    /// What `kept` was made from.
    of: Option<(Arc<Growth>, u32, usize)>,
    cottages: BTreeMap<(i32, i32), Vec<(u32, Piece)>>,
    near: BTreeMap<u32, Entity>,
    pub(super) parts: Vec<Arc<Drawn>>,
    /// Counts the layouts, for what stands by them.
    pub(super) revision: u32,
    smoke: Vec<Vec3>,
    machines: bool,
}

impl Works {
    /// Nothing is being laid out, and what is wanted is on screen.
    pub fn is_done(&self, shown: &Shown) -> bool {
        self.task.is_none()
            && match (&self.of, &shown.0) {
                (Some((of, ..)), Some(wanted)) => Arc::ptr_eq(of, wanted),
                (None, None) => true,
                _ => false,
            }
    }
}

/// Where nature has made room for the settlement.
#[derive(Resource)]
pub struct Cleared {
    cells: Cells,
    pub(super) site: Arc<Site>,
    farmed: f64,
    square: [f32; 2],
}

impl Cleared {
    fn off_square(&self, at: [f32; 2]) -> P {
        p(
            f64::from(at[0] - self.square[0]),
            f64::from(at[1] - self.square[1]),
        )
    }

    /// Houses, streets or yards are here, in valley metres.
    pub fn is_built(&self, at: [f32; 2]) -> bool {
        self.cells.holds(self.off_square(at))
    }

    /// No tree of the land stands here any more.
    pub fn is_open(&self, at: [f32; 2]) -> bool {
        let here = self.off_square(at);
        self.cells.holds(here) || !self.site.is_wood(here, self.farmed)
    }
}

fn setup(
    mut commands: Commands,
    timeline: Res<Timeline>,
    server: Res<AssetServer>,
    scans: Res<Scans>,
    builts: Res<Assets<Built>>,
    mut houses: ResMut<Assets<Houses>>,
    mut streets: ResMut<Assets<Streets>>,
    mut plain: ResMut<Assets<StandardMaterial>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut images: ResMut<Assets<Image>>,
) {
    // The scans are loaded already, with their settings; this is the same picture.
    let scan = |name: &str| server.load(format!("textures/{name}.ktx2"));
    let season = builts
        .get(&scans.built)
        .map_or_else(Season::default, |b| b.extension.season);
    let base = StandardMaterial {
        reflectance: 0.3,
        ..default()
    };
    let rows = ShaderBuffer::new(NOTHING.to_vec(), RenderAssetUsages::RENDER_WORLD);
    let houses = houses.add(Houses {
        base: base.clone(),
        extension: Rows {
            season,
            hour: Hour::default(),
            rows: buffers.add(rows),
            colour: scan("building_colour"),
            normal: scan("building_normal"),
        },
    });
    let land = match timeline.shown() {
        Homeland::Valley => 0.0,
        Homeland::Desert => 1.0,
        Homeland::Woods => 2.0,
        Homeland::Snow => 3.0,
    };
    let streets = streets.add(Streets {
        base,
        extension: Paved {
            season,
            hour: Hour::default(),
            colour: scan("ground_colour"),
            normal: scan("ground_normal"),
            land: Vec4::new(land, 0.0, 0.0, 0.0),
            looks: buffers.add(ShaderBuffer::new(
                vec![[0.0f32; 4]],
                RenderAssetUsages::RENDER_WORLD,
            )),
        },
    });
    let glass = plain.add(StandardMaterial {
        base_color: Color::srgb(0.07, 0.085, 0.10),
        perceptual_roughness: 0.12,
        reflectance: 0.6,
        ..default()
    });
    let haze = plain.add(StandardMaterial {
        base_color: Color::BLACK,
        alpha_mode: AlphaMode::Add,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let smoke = plain.add(StandardMaterial {
        base_color: Color::NONE,
        base_color_texture: Some(images.add(puff())),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    commands.insert_resource(Stock {
        houses,
        streets,
        meshes: BTreeMap::new(),
        glass,
        haze,
        smoke,
        season,
        hour: Hour::default(),
    });
}

/// A soft ragged ball.
fn puff() -> Image {
    const SIDE: u32 = 64;
    let data = (0..SIDE * SIDE)
        .flat_map(|i| {
            let at = [i % SIDE, i / SIDE].map(|v| f64::from(v) / f64::from(SIDE) * 2.0 - 1.0);
            let far = p(at[0], at[1]).len();
            let rag = woods::noise(3, p(at[0], at[1]), 0.35, 1);
            let dense = (1.0 - far + 0.3 * rag).clamp(0.0, 1.0) * (1.0 - far).clamp(0.0, 0.4) * 2.5;
            [255, 255, 255, (dense * dense * 255.0) as u8]
        })
        .collect();
    Image::new(
        Extent3d {
            width: SIDE,
            height: SIDE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// The first houses of the founders' village that the village itself draws: every
/// plot anybody ever held.
fn plots_shown(timeline: &Timeline) -> usize {
    let world = timeline.world();
    let held = (0..world.land.home_plots).rev();
    held.into_iter()
        .find(|plot| world.last_holder(*plot).is_some())
        .map_or(0, |last| last as usize + 1)
}

/// Sends what has changed to be laid out, one change at a time.
fn plan(timeline: Res<Timeline>, shown: Res<Shown>, mut works: ResMut<Works>) {
    if works.task.is_some() {
        return;
    }
    let Some(growth) = shown.0.clone() else {
        return;
    };
    let (visit, plots) = (timeline.visit(), plots_shown(&timeline));
    let is_same = |of: &(Arc<Growth>, u32, usize)| {
        Arc::ptr_eq(&of.0, &growth) && (of.1, of.2) == (visit, plots)
    };
    if works.of.as_ref().is_some_and(is_same) {
        return;
    }
    works.of = Some((growth.clone(), visit, plots));
    works.began = Some(Instant::now());
    let valley: Valley = timeline.valley().clone();
    let mut settlement = std::mem::take(&mut works.kept);
    works.task = Some(AsyncComputeTaskPool::get().spawn(async move {
        settlement.follow(&valley, &growth, plots);
        let picture = settlement.picture();
        Work {
            settlement,
            picture,
            growth,
            visit,
        }
    }));
}

/// Puts on screen what has been laid out.
fn build(
    mut commands: Commands,
    timeline: Res<Timeline>,
    capture: Option<Res<Capture>>,
    mut works: ResMut<Works>,
    mut stock: ResMut<Stock>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut houses: ResMut<Assets<Houses>>,
    mut streets: ResMut<Assets<Streets>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut images: ResMut<Assets<Image>>,
    mut worn: ResMut<Worn>,
    old: Query<Entity, With<Part>>,
) {
    let Some(task) = &mut works.task else { return };
    // A picture taken unattended is of the finished settlement.
    let waits = capture.is_some_and(|c| c.frames.is_some());
    let done = if waits {
        works.task.take().map(block_on)
    } else {
        block_on(poll_once(task))
    };
    let Some(work) = done else { return };
    works.task = None;
    if work.visit != timeline.visit() {
        // Of a land that was left in the meantime.
        works.of = None;
        return;
    }
    let began = Instant::now();
    for part in &old {
        commands.entity(part).despawn();
    }
    works.near.clear();
    works.cottages.clear();
    works.smoke.clear();
    let of = OfLand::of(&timeline);
    let picture = work.picture;
    let bytes = picture.bytes();
    let (batches, sheets) = (picture.batches.len(), picture.sheets.len());
    for batch in &picture.batches {
        let mesh = stock
            .meshes
            .entry((batch.detail as u8, batch.size))
            .or_insert_with(|| meshes.add(batch.detail.mesh(batch.size)))
            .clone();
        commands.spawn((
            Part,
            of,
            Mesh3d(mesh),
            MeshMaterial3d(stock.houses.clone()),
            MeshTag::new(batch.first),
            Transform::from_translation(batch.at),
            Aabb::from_min_max(batch.low, batch.high),
            NoAutoAabb,
            VisibilityRange {
                start_margin: batch.from.0..batch.from.1,
                end_margin: batch.to.0..batch.to.1,
                use_aabb: false,
            },
        ));
    }
    for (sheet, until, first) in &picture.sheets {
        let [low, high] = sheet.bounds();
        commands.spawn((
            Part,
            of,
            Mesh3d(meshes.add(sheet.mesh())),
            MeshMaterial3d(stock.streets.clone()),
            MeshTag::new(*first),
            Aabb::from_min_max(low, high),
            NoAutoAabb,
            NotShadowCaster,
            VisibilityRange {
                start_margin: 0.0..0.0,
                end_margin: *until..*until,
                use_aabb: true,
            },
        ));
    }
    if let Some(mut material) = houses.get_mut(&stock.houses) {
        let rows = ShaderBuffer::new(picture.rows, RenderAssetUsages::RENDER_WORLD);
        material.extension.rows = buffers.add(rows);
    }

    let mut cells = Cells::default();
    let (mut lines, mut feet) = (Vec::new(), Vec::new());
    let square = timeline.valley().square;
    let on_map = |at: P| Vec2::new(at.x as f32 + square[0], at.y as f32 + square[1]);
    let mut nth = 0;
    for part in &picture.parts {
        cells.join(&part.cells);
        works.smoke.extend(&part.smoke);
        for road in &part.streets {
            let line = road.line.iter().map(|at| on_map(*at)).collect();
            lines.push((line, road.half as f32));
        }
        feet.extend(part.feet.iter().map(|(at, r)| (on_map(*at), *r as f32)));
        for piece in part.near.iter().filter(|piece| piece.is_cottage) {
            nth += 1;
            let near = works.cottages.entry(tile(piece.at)).or_default();
            near.push((nth, *piece));
        }
    }
    works.smoke.truncate(SMOKING);
    let site = work.settlement.site();
    if let Some(mesh) = site.and_then(|site| lights::haze(&picture.parts, site)) {
        commands.spawn((
            Part,
            of,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(stock.haze.clone()),
            NotShadowCaster,
            NotShadowReceiver,
        ));
    }
    works.parts = picture.parts;
    works.revision += 1;
    worn.set_city(lines, feet);
    let plots = works.of.as_ref().map_or(0, |of| of.2);
    worn.follow(timeline.valley(), plots, &mut images);
    works.machines = work.growth.quarters.iter().any(|q| q.era >= Era::Wires);
    if let Some(mut material) = streets.get_mut(&stock.streets) {
        material.extension.land.y = f32::from(u8::from(works.machines));
        if !picture.looks.is_empty() {
            let looks = ShaderBuffer::new(picture.looks, RenderAssetUsages::RENDER_WORLD);
            material.extension.looks = buffers.add(looks);
        }
    }
    if let Some(site) = work.settlement.site() {
        commands.insert_resource(Cleared {
            cells,
            site: site.clone(),
            farmed: woods::farmed(&work.growth),
            square,
        });
    }
    works.kept = work.settlement;
    let laid_out = works
        .began
        .take()
        .map_or(0.0, |t| t.elapsed().as_secs_f32());
    info!(
        "settlement laid out in {laid_out:.2} s and handed over in {:.3} s: {batches} batches, {sheets} sheets, {:.1} MB",
        began.elapsed().as_secs_f32(),
        bytes as f32 / 1e6,
    );
}

/// The hour and the season, for whatever looks different by them.
fn follow_time(
    timeline: Res<Timeline>,
    mut stock: ResMut<Stock>,
    scans: Res<Scans>,
    lands: Res<Assets<Land>>,
    mut houses: ResMut<Assets<Houses>>,
    mut streets: ResMut<Assets<Streets>>,
    mut plain: ResMut<Assets<StandardMaterial>>,
) {
    let world = timeline.world();
    let season = lands
        .get(&scans.land)
        .map_or_else(Season::default, |l| l.extension.season);
    let day = sun::look(sun::sun_direction(timeline.now()), 0.0, 0.0).day;
    let month = usize::from(timeline.date().month.clamp(1, 12)) - 1;
    // People who are only counted keep the hours of those who are known.
    let up = world.residents.iter().filter(|id| {
        let person = world.person(**id);
        person.activity != Activity::Sleeping
    });
    let awake = up.count() as f32 / world.residents.len().max(1) as f32;
    let hour = Hour {
        dark: ((1.0 - sun::smooth(0.05, 0.5, day)) * 32.0).round() / 32.0,
        awake: (awake * 64.0).round() / 64.0,
        autumn: AUTUMN[month],
        bare: BARE[month],
    };
    if (stock.season, stock.hour) == (season, hour) {
        return;
    }
    (stock.season, stock.hour) = (season, hour);
    if let Some(mut material) = houses.get_mut(&stock.houses) {
        (material.extension.season, material.extension.hour) = (season, hour);
    }
    if let Some(mut material) = streets.get_mut(&stock.streets) {
        (material.extension.season, material.extension.hour) = (season, hour);
    }
    if let Some(mut glass) = plain.get_mut(&stock.glass) {
        let lit = if hour.awake > 0.1 { hour.dark } else { 0.0 };
        glass.emissive = (WINDOW * lit).with_alpha(0.0);
    }
    if let Some(mut smoke) = plain.get_mut(&stock.smoke) {
        let grey = 0.015 + 0.20 * (1.0 - hour.dark);
        smoke.base_color = LinearRgba::new(grey, grey, grey * 1.04, 0.42).into();
    }
}

/// The cottage that looks most like this piece.
fn cottage(piece: &Piece) -> Cottage {
    let size = (piece.used == Use::Home).then_some(0);
    let long = piece.half.max_element() / piece.half.min_element().max(0.1);
    let of = |variant| Cottage { variant, size };
    let wanted = match piece.cover {
        Cover::Thatch => village::Cover::Thatch,
        Cover::Tiles => village::Cover::Tile,
        _ => village::Cover::Shingle,
    };
    let off = |shape: Cottage| {
        let half = shape.half();
        let other = if shape.cover() == wanted { 0.0 } else { 2.0 };
        // Neighbours of one shape should still differ.
        let own = number(&[u64::from(piece.seed), shape.variant as u64]) % 64;
        other + (half.x / half.y - long).abs() + own as f32 / 128.0
    };
    (0..village::VARIANTS)
        .map(of)
        .min_by(|a, b| off(*a).total_cmp(&off(*b)))
        .unwrap_or(of(0))
}

/// How a cottage has to stand and stretch to fill the place of a piece.
fn fitted(piece: &Piece, shape: Cottage) -> Transform {
    let is_gable = piece.shape == Shape::Gable || piece.half.y > piece.half.x;
    let quarter = if is_gable {
        std::f32::consts::FRAC_PI_2
    } else {
        0.0
    };
    // Local z is the front; angles of the plan run from east by north.
    let turn = Quat::from_rotation_y(piece.facing + std::f32::consts::FRAC_PI_2 + quarter);
    let room = if is_gable {
        piece.half.yx()
    } else {
        piece.half
    };
    let scale = room / shape.half();
    let [_, _, wall, _] = shape.measures();
    Transform {
        translation: piece.at,
        rotation: turn,
        scale: Vec3::new(scale.x, (piece.wall / wall).clamp(0.9, 1.35), scale.y),
    }
}

/// Close by, the houses of the first era are those of the village.
fn stand_near(
    mut commands: Commands,
    timeline: Res<Timeline>,
    scans: Res<Scans>,
    camera: Single<&Transform, With<MainCamera>>,
    mut works: ResMut<Works>,
    stock: Res<Stock>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut known: Local<BTreeMap<(u8, Cottage), [Handle<Mesh>; 2]>>,
) {
    let eye = camera.translation;
    let land = timeline.shown();
    let (i, j) = tile(eye);
    let mut wanted: Vec<(f32, u32, Piece)> = Vec::new();
    for di in -1..=1 {
        for dj in -1..=1 {
            let here = works.cottages.get(&(i + di, j + dj)).into_iter().flatten();
            wanted.extend(here.filter_map(|(n, piece)| {
                let away = eye.distance(piece.at);
                (away < COTTAGES_M.1 + 5.0).then_some((away, *n, *piece))
            }));
        }
    }
    wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
    wanted.truncate(MOST_COTTAGES);
    let stays: Vec<u32> = wanted.iter().map(|w| w.1).collect();
    works.near.retain(|n, entity| {
        let is_near = stays.contains(n);
        if !is_near {
            commands.entity(*entity).despawn();
        }
        is_near
    });
    for (_, n, piece) in wanted {
        if works.near.contains_key(&n) {
            continue;
        }
        let shape = cottage(&piece);
        let [body, glass] = known
            .entry((land as u8, shape))
            .or_insert_with(|| {
                let house = (ways(land).house)(shape);
                [house.near, house.glass].map(|shell| meshes.add(shell.mesh()))
            })
            .clone();
        let range = VisibilityRange {
            start_margin: 0.0..0.0,
            end_margin: COTTAGES_M.0..COTTAGES_M.1,
            use_aabb: false,
        };
        let entity = commands
            .spawn((
                Part,
                OfLand::of(&timeline),
                Mesh3d(body),
                MeshMaterial3d(scans.built.clone()),
                fitted(&piece, shape),
                range.clone(),
                children![(
                    Mesh3d(glass),
                    MeshMaterial3d(stock.glass.clone()),
                    NotShadowCaster,
                    range,
                )],
            ))
            .id();
        works.near.insert(n, entity);
    }
}

/// Smoke of the mill halls, by day while people work.
fn smoke(
    mut commands: Commands,
    time: Res<Time>,
    works: Res<Works>,
    stock: Res<Stock>,
    timeline: Res<Timeline>,
    mut meshes: ResMut<Assets<Mesh>>,
    camera: Single<&Transform, (With<MainCamera>, Without<Wisp>)>,
    mut wisps: Query<(Entity, &Wisp, &mut Transform)>,
    mut card: Local<Option<Handle<Mesh>>>,
) {
    let at_work = (6..19).contains(&timeline.date().hour);
    let wanted = if at_work {
        works.smoke.len() * WISPS
    } else {
        0
    };
    let there = wisps.iter().count();
    if there < wanted {
        let mesh = card.get_or_insert_with(|| meshes.add(Rectangle::new(1.0, 1.0)));
        for i in there..wanted {
            commands.spawn((
                Wisp(i),
                OfLand::of(&timeline),
                Mesh3d(mesh.clone()),
                MeshMaterial3d(stock.smoke.clone()),
                NotShadowCaster,
                NotShadowReceiver,
            ));
        }
    }
    for (entity, wisp, mut at) in &mut wisps {
        let Some(top) = works.smoke.get(wisp.0 / WISPS).filter(|_| at_work) else {
            commands.entity(entity).despawn();
            continue;
        };
        let own = (wisp.0 as f32 * 0.618).fract();
        let step = (wisp.0 % WISPS) as f32 / WISPS as f32;
        let age = (time.elapsed_secs() / WISP_S + step + own * 0.1).fract();
        let wind = Vec3::new(0.86, 0.0, 0.42) * (75.0 * age * (0.3 + 0.7 * age));
        at.translation = *top + wind + Vec3::Y * (30.0 * age.powf(0.7));
        at.rotation = camera.rotation * Quat::from_rotation_z(own * std::f32::consts::TAU + age);
        // Thins out as it spreads: a card of nothing at either end.
        let wide = 2.5 + 26.0 * age * (1.0 - age.powi(6));
        at.scale = Vec3::new(wide, wide * 0.8, 1.0);
    }
}

fn leave(mut commands: Commands, mut works: ResMut<Works>) {
    *works = Works {
        revision: works.revision + 1,
        ..default()
    };
    commands.remove_resource::<Cleared>();
}

pub struct CityPlugin;

impl Plugin for CityPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "city.wesl");
        embedded_asset!(app, "paving.wesl");
        app.add_plugins((
            MaterialPlugin::<Houses>::default(),
            MaterialPlugin::<Streets>::default(),
        ))
        .init_resource::<Shown>()
        .init_resource::<Works>()
        .add_systems(Leave, leave);
        on_arrival(app, setup.in_set(ArriveSet::Build));
        app.add_systems(
            Update,
            (
                plan,
                build,
                follow_time,
                stand_near,
                clutter::put_out,
                lights::stand,
                smoke,
            )
                .chain()
                .run_if(resource_exists::<Stock>)
                .in_set(Phase::Show),
        );
        app.add_systems(
            Update,
            (passers::come, ApplyDeferred, passers::walk)
                .chain()
                .after(build)
                .after(follow_time)
                .run_if(resource_exists::<Stock>.and_then(resource_exists::<Figures>))
                .in_set(Guests),
        );
    }
}
