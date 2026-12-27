//! The settlement on screen: takes what [`super::picture`] made beside the frame,
//! and keeps up with the hour, the season and the camera.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::camera::visibility::VisibilityRange;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bevy::tasks::Task;
use kepler_sim::Homeland;
use kepler_sim::growth::Growth;
use kepler_sim::people::Activity;

use super::draw::{Cells, Drawn};
use super::geo::{P, number, off, p};
use super::picture::{Settlement, tile};
use super::pieces::{Cover, Detail, NOTHING, Piece, Shape, Use};
use super::plan::Site;
use super::raise::{self, Raising, Work};
use super::woods;
use super::{clutter, lights, passers, washing};
use crate::bridge::{Phase, Timeline};
use crate::camera::MainCamera;
use crate::crowd::Guests;
use crate::figures::Figures;
use crate::moving::{ArriveSet, Leave, OfLand, on_arrival};
use crate::scans::{Built, Land, Scans, Season};
use crate::settlement::plan::{self as village, Shape as Cottage};
use crate::settlement::{Home, ways};
use crate::sky::sun;

/// The growth to show, or none: then the village is all there is. Comes from the
/// books of the settlement that is walked in, see [`follow_books`].
#[derive(Resource, Clone, Default)]
pub struct Shown(pub Option<Arc<Growth>>);

/// Distances at which a cottage gives way to its plainer twin, as in `city.wesl`,
/// and how many there are at most.
const COTTAGES_M: (f32, f32) = (105.0, 125.0);
const MOST_COTTAGES: usize = 160;
/// Halls whose smoke is drawn, wisps of each, seconds a wisp lives.
pub(super) const SMOKING: usize = 48;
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

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug, Default)]
pub struct Rows {
    #[uniform(100)]
    season: Season,
    #[uniform(101)]
    hour: Hour,
    #[storage(102, read_only)]
    pub(super) rows: Handle<ShaderBuffer>,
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

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug, Default)]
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
    pub(super) land: Vec4,
    #[storage(107, read_only)]
    pub(super) looks: Handle<ShaderBuffer>,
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

pub(super) type Houses = ExtendedMaterial<StandardMaterial, Rows>;
pub(super) type Streets = ExtendedMaterial<StandardMaterial, Paved>;

/// Meshes and materials of every settlement of the shown land.
#[derive(Resource)]
pub(super) struct Stock {
    /// Patterns for those of each layout.
    pub(super) houses: Handle<Houses>,
    pub(super) streets: Handle<Streets>,
    meshes: BTreeMap<(u8, usize), Handle<Mesh>>,
    pub(super) glass: Handle<StandardMaterial>,
    pub(super) haze: Handle<StandardMaterial>,
    smoke: Handle<StandardMaterial>,
    /// What the materials were last told.
    pub(super) season: Season,
    pub(super) hour: Hour,
}

impl Stock {
    /// The mesh that so many rows are drawn with.
    pub(super) fn template(
        &mut self,
        meshes: &mut Assets<Mesh>,
        detail: Detail,
        size: usize,
    ) -> Handle<Mesh> {
        let made = self.meshes.entry((detail as u8, size));
        made.or_insert_with(|| meshes.add(detail.mesh(size)))
            .clone()
    }
}

/// What stands near the camera and is spawned anew with every layout.
#[derive(Component)]
pub(super) struct Part;

#[derive(Component)]
struct Wisp(usize);

/// The settlement being laid out, and what stands.
#[derive(Resource, Default)]
pub struct Works {
    pub(super) task: Option<Task<Work>>,
    pub(super) raising: Option<Raising>,
    pub(super) began: Option<Instant>,
    pub(super) kept: Settlement,
    /// What `kept` was made from.
    pub(super) of: Option<(Arc<Growth>, u32, usize)>,
    /// What is drawn of each square.
    pub(super) standing: BTreeMap<(i32, i32), Vec<Entity>>,
    pub(super) cottages: BTreeMap<(i32, i32), Vec<(u32, Piece)>>,
    pub(super) near: BTreeMap<u32, Entity>,
    /// Plots of the village whose house is one of the settlement's by now.
    pub(super) rebuilt: Vec<usize>,
    pub(super) parts: Vec<Arc<Drawn>>,
    /// Counts the layouts, for what stands by them.
    pub(super) revision: u32,
    pub(super) smoke: Vec<Vec3>,
}

impl Works {
    /// Nothing is being laid out, and what is wanted is on screen.
    pub fn is_done(&self, shown: &Shown) -> bool {
        self.task.is_none()
            && self.raising.is_none()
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
    closed: Cells,
    tilled: Cells,
    roads: Roads,
    pub(super) site: Arc<Site>,
    /// How far the land is farmed, metres, if the settlement has any but its village's.
    farmed: Option<f64>,
    square: [f32; 2],
}

/// Pieces of ways by the squares of [`ROADS_M`] metres that they touch.
#[derive(Default)]
pub(super) struct Roads(BTreeMap<(i32, i32), Vec<(P, P, f64)>>);

/// Side of those squares, and how far beside a way no tree stands, metres.
const ROADS_M: f64 = 64.0;
const VERGE_M: f64 = 1.5;

impl Roads {
    fn key(at: P) -> (i32, i32) {
        (
            (at.x / ROADS_M).floor() as i32,
            (at.y / ROADS_M).floor() as i32,
        )
    }

    pub(super) fn of(parts: &[Arc<Drawn>]) -> Self {
        let mut out = Self::default();
        for road in parts.iter().flat_map(|part| &part.streets) {
            let far = road.half + VERGE_M;
            for s in road.line.windows(2) {
                let low = Self::key(p(s[0].x.min(s[1].x) - far, s[0].y.min(s[1].y) - far));
                let high = Self::key(p(s[0].x.max(s[1].x) + far, s[0].y.max(s[1].y) + far));
                for x in low.0..=high.0 {
                    for y in low.1..=high.1 {
                        out.0.entry((x, y)).or_default().push((s[0], s[1], far));
                    }
                }
            }
        }
        out
    }

    fn holds(&self, at: P) -> bool {
        let near = self.0.get(&Self::key(at));
        near.is_some_and(|n| n.iter().any(|(a, b, far)| off(at, *a, *b) < *far))
    }
}

impl Cleared {
    pub(super) fn new(
        [cells, closed, tilled]: [Cells; 3],
        roads: Roads,
        site: Arc<Site>,
        farmed: Option<f64>,
        square: [f32; 2],
    ) -> Self {
        Self {
            cells,
            closed,
            tilled,
            roads,
            site,
            farmed,
            square,
        }
    }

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

    /// Nothing is left here of the village's own fields.
    pub fn is_taken(&self, at: [f32; 2]) -> bool {
        let here = self.off_square(at);
        self.cells.holds(here) || self.tilled.holds(here)
    }

    /// Yards with houses all round: trodden earth, and no blade of the meadow.
    pub fn is_closed(&self, at: [f32; 2]) -> bool {
        self.closed.holds(self.off_square(at))
    }

    /// No tree of the land stands here any more.
    pub fn is_open(&self, at: [f32; 2]) -> bool {
        let here = self.off_square(at);
        let is_farmed = |farmed| !self.site.is_wood(here, farmed);
        self.cells.holds(here) || self.roads.holds(here) || self.farmed.is_some_and(is_farmed)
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
pub(super) fn plots_shown(timeline: &Timeline) -> usize {
    let world = timeline.world();
    let held = (0..world.land.home_plots).rev();
    held.into_iter()
        .find(|plot| world.last_holder(*plot).is_some())
        .map_or(0, |last| last as usize + 1)
}

/// Shows how the settlement has grown that somebody walks in. What a run without a
/// planet was given to show is left alone.
fn follow_books(timeline: Res<Timeline>, mut shown: ResMut<Shown>, mut is_real: Local<bool>) {
    let growth = timeline.growth();
    if growth.is_none() && !*is_real {
        return;
    }
    *is_real = growth.is_some();
    if shown.0.as_ref() == growth {
        return;
    }
    if let Some(growth) = growth {
        info!(
            "by its books: {} people, {} houses, {} ways out",
            growth.heads(),
            growth.houses(),
            growth.arms.len()
        );
    }
    shown.0 = growth.cloned();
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
    for (_, material) in houses.iter_mut() {
        (material.extension.season, material.extension.hour) = (season, hour);
    }
    for (_, material) in streets.iter_mut() {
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

/// Takes the founders' houses out of sight that were rebuilt with the town.
fn make_room(works: Res<Works>, mut homes: Query<(&Home, &mut Visibility)>) {
    for (home, mut sight) in &mut homes {
        let is_rebuilt = works.rebuilt.binary_search(&home.plot).is_ok();
        sight.set_if_neq(if is_rebuilt {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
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
                follow_books,
                raise::plan,
                raise::raise,
                follow_time,
                make_room,
                stand_near,
                clutter::put_out,
                washing::hang,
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
                .after(raise::raise)
                .after(follow_time)
                .run_if(resource_exists::<Stock>.and_then(resource_exists::<Figures>))
                .in_set(Guests),
        );
    }
}
