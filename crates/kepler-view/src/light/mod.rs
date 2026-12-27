//! Light that bounces: what reaches the shade from the sky, from the lit ground
//! and from lit walls, and what shiny things mirror where the screen does not
//! show it.
//!
//! The village changes slowly, so this is worked out beside the frame, on spare
//! threads of the processor, and kept: a graphics card only looks it up (Bevy's
//! irradiance volumes, three texture reads a volume for each pixel).
//!
//! - [`dome`]: the sky as numbers, from the sun, the moon and the clouds that
//!   `sky` shows.
//! - [`stage`]: ground, houses and trees about the camera as blocks.
//! - [`probes`]: rays from the corners of a grid through that stage.
//! - [`mirror`]: what shiny things show of the picture itself.
//! - [`grade`]: exposure, contrast and colour.
//! - Two grids go with the camera, a fine one and one four times as wide; beyond
//!   them the ground counts as open.
//!
//! They are gone over again whenever the sun has moved on, the weather changed,
//! something was built or the camera went elsewhere, a round of light at a time,
//! each taking up what the last one found, so that light bounces on. Between two
//! rounds the whole keeps step with the brightness of the sky.
//!
//! Decoration only: reads the picture's own things and the shown weather.

pub mod dome;
mod gather;
pub mod grade;
mod mirror;
pub mod probes;
pub mod shafts;
pub mod stage;

use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{GeneratedEnvironmentMapLight, IrradianceVolume, LightProbe};
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
    WgpuFeatures,
};
use bevy::render::renderer::RenderDevice;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};

use crate::bridge::{Phase, Timeline};
use crate::camera::MainCamera;
use crate::capture::Capture;
use crate::moving::{Leave, Moving, Travel};
use crate::quality::Setting;
use crate::scans::Scans;
use crate::space;

use dome::{Dome, Shine};
use gather::{Gathered, Known, Plan};
use probes::{Cube, Field, Grid, Lamp, Scene};
use stage::Stage;

/// Probes of a grid upwards; how many lie below the ground it stands on.
const LAYERS: u32 = 14;
const BELOW: f32 = 2.0;
/// Metres between the probes of the fine grid, by how high the eye is over the
/// ground: up to so many metres, so much.
const STEPS_M: [(f32, f32); 3] = [(16.0, 1.2), (90.0, 2.4), (f32::MAX, 4.8)];
/// How much wider the second grid is.
const WIDER: f32 = 4.0;
/// Blocks of the stage to a step between probes, and beyond the outer probes.
const FINENESS: f32 = 2.5;
const MARGIN: f32 = 20.0;
/// Over which share of its edges a grid gives way to the next, and how little
/// the next counts where the first is whole: Bevy mixes them by weight.
const GIVES_WAY: f32 = 0.10;
const WIDE_FALLOFF: f32 = 8.0;
const OPEN_FALLOFF: f32 = 400.0;
/// Edge of the box over which the ground counts as open, metres.
const OPEN_M: f32 = 400_000.0;
/// Rounds of light when a grid is new to a place, and when only the hour moved.
const ROUNDS_NEW: u8 = 3;
/// What is asked of a sun before the light is gone over again: degrees moved, or
/// share of its strength.
const MOVED_DEG: f32 = 1.2;
const CHANGED: f32 = 0.03;
/// Seconds between two looks at what stands about.
const LOOK_S: f32 = 1.0;
/// Pieces a round is cut into, for as many threads.
const SLICES: u32 = 8;
/// Edge of a side of the mirrored sky, texels.
const MIRROR: u32 = 128;
/// Runs with no more frames than this wait for the light, and any with a picture
/// before its end.
const WAITED_FOR: u32 = 60;

/// What lights the land now; `sky` fills it in every frame.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Daylight {
    pub sun: Option<Shine>,
    pub moon: Option<Shine>,
    /// Mean light of clouds or night sky over the whole dome, cd/m2.
    pub cover: Vec3,
    /// How far clouds close the day's sky, 0..=1.
    pub closed: f32,
}

impl Daylight {
    fn dome(&self) -> Dome {
        let sun = self.sun.map_or(Vec3::ZERO, |s| s.towards);
        Dome::new(&self.bodies(), self.cover).leaning(sun, self.closed)
    }

    fn bodies(&self) -> Vec<Shine> {
        self.sun.iter().chain(&self.moon).copied().collect()
    }

    /// Whether the shade would look different by now.
    fn is_past(&self, other: &Self) -> bool {
        let differs = |a: Option<Shine>, b: Option<Shine>| match (a, b) {
            (None, None) => false,
            (Some(a), Some(b)) => {
                a.towards.angle_between(b.towards).to_degrees() > MOVED_DEG
                    || a.lux.distance(b.lux) > CHANGED * a.lux.length().max(b.lux.length())
            }
            _ => true,
        };
        differs(self.sun, other.sun)
            || differs(self.moon, other.moon)
            || (self.closed - other.closed).abs() > 2.0 * CHANGED
            || self.cover.distance(other.cover)
                > CHANGED * self.cover.length().max(other.cover.length())
    }

    /// Roughly how bright a clear or closed sky is, to keep step between rounds.
    fn strength(&self) -> f32 {
        let of = |shine: &Shine| {
            let height = shine.towards.y.asin().to_degrees();
            // Measured from [`Dome::level`], as a share of the lux.
            let share = curve(
                &[
                    (-12.0, 2.4e-7),
                    (-9.0, 5.0e-6),
                    (-6.0, 9.5e-5),
                    (-4.0, 4.4e-4),
                    (-2.0, 1.4e-3),
                    (0.0, 3.2e-3),
                    (5.0, 1.0e-2),
                    (15.0, 2.2e-2),
                    (40.0, 4.0e-2),
                    (90.0, 5.5e-2),
                ],
                height,
            );
            share * shine.lux.y
        };
        self.sun.iter().chain(&self.moon).map(of).sum::<f32>() + self.cover.y
    }
}

fn curve(points: &[(f32, f32)], x: f32) -> f32 {
    let next = points.iter().position(|p| p.0 > x);
    match next {
        Some(0) => points[0].1,
        None => points[points.len() - 1].1,
        Some(i) => {
            let (a, b) = (points[i - 1], points[i]);
            a.1.lerp(b.1, (x - a.0) / (b.0 - a.0))
        }
    }
}

/// How many probes a level asks for, see `quality`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    /// Along a side of the fine grid; 0 is none.
    pub fine: u32,
    pub wide: u32,
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum Volume {
    Fine,
    Wide,
    Open,
}

/// Everything a round of light needs, made once and shared by its pieces.
struct Lit {
    stage: Arc<Stage>,
    dome: Arc<Dome>,
    lamps: Vec<Lamp>,
    beyond: Vec3,
    open: Cube,
    before: Option<Arc<Field>>,
}

type Found = Vec<[Option<Vec3>; 6]>;

enum Work {
    Staging(Task<Lit>),
    Tracing(Arc<Lit>, Vec<Task<Found>>, u8),
}

struct Job {
    of: usize,
    grid: Grid,
    daylight: Daylight,
    /// Which look at what stands about it was made from.
    census: u64,
    work: Work,
}

/// What a finished job left.
#[derive(Default)]
struct Kept {
    field: Option<Arc<Field>>,
    stage: Option<Arc<Stage>>,
    /// The day and census it holds for.
    daylight: Daylight,
    census: u64,
}

#[derive(Resource, Default)]
struct Bounce {
    known: Known,
    kept: [Kept; 2],
    job: Option<Job>,
    /// The grid that was gone over last.
    last: usize,
    /// Count of what stands about, and when it was last looked at.
    census: u64,
    looked_s: f32,
    /// The day that the open ground and the mirrored sky show.
    shown: Option<Daylight>,
    horizon: Horizon,
    voxels: [Handle<Image>; 3],
    mirror: Handle<Image>,
    /// Frames since everything had loaded.
    frames: u32,
    /// How long the last round took, for the log.
    since: Option<std::time::Instant>,
}

fn voxels(size: UVec3, texels: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: size.x,
            height: size.y * 2,
            depth_or_array_layers: size.z * 3,
        },
        TextureDimension::D3,
        texels,
        TextureFormat::Rgb9e5Ufloat,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

fn dark(size: UVec3) -> Image {
    voxels(size, vec![0; (size.x * size.y * size.z * 24) as usize])
}

/// Where the ray through a texel of a side of a cube picture goes. Cube pictures
/// are left-handed, so z is turned round.
fn through(side: usize, u: f32, v: f32) -> Vec3 {
    let (a, b) = (2.0 * u - 1.0, 2.0 * v - 1.0);
    let at = match side {
        0 => Vec3::new(1.0, -b, -a),
        1 => Vec3::new(-1.0, -b, a),
        2 => Vec3::new(a, 1.0, b),
        3 => Vec3::new(a, -1.0, -b),
        4 => Vec3::new(a, -b, 1.0),
        _ => Vec3::new(-a, -b, -1.0),
    };
    Vec3::new(at.x, at.y, -at.z).normalize()
}

/// The sky over open ground, as shiny things see it.
fn mirrored(dome: &Dome, ground: Vec3) -> Vec<u8> {
    let mut texels = Vec::with_capacity((MIRROR * MIRROR * 48) as usize);
    for side in 0..6 {
        for y in 0..MIRROR {
            for x in 0..MIRROR {
                let at = |i: u32| (i as f32 + 0.5) / MIRROR as f32;
                let ray = through(side, at(x), at(y));
                let light = if ray.y >= 0.0 {
                    dome.towards(ray)
                } else {
                    // The far ground lies under haze.
                    let near = (-ray.y * 6.0).min(1.0);
                    dome.towards(ray).lerp(ground, 0.35 + 0.65 * near)
                };
                for part in [light.x, light.y, light.z, 1.0] {
                    texels.extend(half::from(part.min(60_000.0)));
                }
            }
        }
    }
    texels
}

mod half {
    /// A number in sixteen bits. Bright enough or nothing: no denormals.
    pub fn from(v: f32) -> [u8; 2] {
        let bits = v.max(0.0).to_bits();
        let exponent = (bits >> 23) as i32 - 112;
        let packed = if exponent <= 0 {
            0
        } else {
            (exponent.min(30) as u32) << 10 | (bits >> 13 & 0x3ff)
        };
        (packed as u16).to_le_bytes()
    }
}

fn mirror_image(texels: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: MIRROR,
            height: MIRROR,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        texels,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::all(),
    );
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    image
}

fn spawn(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut bounce: ResMut<Bounce>,
    mut sky: ResMut<mirror::Sky>,
    camera: Single<Entity, With<MainCamera>>,
) {
    let one = UVec3::ONE;
    bounce.voxels = [0; 3].map(|_| images.add(dark(one)));
    bounce.mirror = images.add(mirror_image(vec![0; (MIRROR * MIRROR * 48) as usize]));
    sky.cube = bounce.mirror.clone();
    let kinds = [Volume::Fine, Volume::Wide, Volume::Open];
    for (kind, voxels) in kinds.into_iter().zip(bounce.voxels.clone()) {
        let falloff = match kind {
            Volume::Fine => GIVES_WAY,
            Volume::Wide => WIDE_FALLOFF,
            Volume::Open => OPEN_FALLOFF,
        };
        commands.spawn((
            kind,
            LightProbe {
                falloff: Vec3::splat(falloff),
            },
            IrradianceVolume {
                voxels,
                intensity: 1.0,
                ..default()
            },
            Transform::from_scale(Vec3::splat(OPEN_M)),
            // The fine ones wait until there is something in them.
            if kind == Volume::Open {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
        ));
    }
    commands
        .entity(*camera)
        .insert(GeneratedEnvironmentMapLight {
            environment_map: bounce.mirror.clone(),
            intensity: 1.0,
            ..default()
        });
}

/// Without lists of textures a card takes one volume only, the nearest; then
/// nothing may be mixed and only the open sky lights the shade.
fn takes_several(device: Option<&RenderDevice>) -> bool {
    device.is_none_or(|device| {
        device.features().contains(
            WgpuFeatures::TEXTURE_BINDING_ARRAY
                | WgpuFeatures::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING,
        )
    })
}

/// Where the fine grid should stand for this eye, `was` metres apart so far.
fn middle(eye: &Transform, ground: f32, was: f32, across: u32) -> (Vec3, f32) {
    let high = (eye.translation.y - ground).max(0.0);
    // Not to and fro about a limit.
    let fits = |(most, step): &(f32, f32)| {
        let slack = if *step == was { 1.15 } else { 1.0 };
        high <= most * slack
    };
    let step = STEPS_M.iter().find(|s| fits(s)).map_or(4.8, |s| s.1);
    let half = 0.5 * across as f32 * step;
    let ahead = (2.5 * high).clamp(0.3 * half, 0.8 * half);
    let forward = eye.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
    (eye.translation + forward * ahead, step)
}

/// What a round of light looks at: a new stage, or the one of last time.
enum Set {
    New(Plan),
    Kept(Arc<Stage>),
}

/// Make a stage and all that lights it.
fn set_up(
    set: Set,
    daylight: &Daylight,
    lamps: Vec<Lamp>,
    ground: Vec3,
    before: Option<Arc<Field>>,
) -> Lit {
    let stage = match set {
        Set::New(plan) => Arc::new(plan.build()),
        Set::Kept(stage) => stage,
    };
    let dome = daylight.dome();
    let beyond = dome.ground(ground);
    let open = probes::open(&dome, beyond);
    Lit {
        stage,
        dome: Arc::new(dome),
        lamps,
        beyond,
        open,
        before,
    }
}

fn trace(lit: &Arc<Lit>, grid: Grid) -> Vec<Task<Found>> {
    let deep = grid.size.z.div_ceil(SLICES).max(1);
    let pool = AsyncComputeTaskPool::get();
    (0..grid.size.z)
        .step_by(deep as usize)
        .map(|z| {
            let lit = lit.clone();
            pool.spawn(async move {
                Scene {
                    stage: &lit.stage,
                    dome: &lit.dome,
                    lamps: &lit.lamps,
                    beyond: lit.beyond,
                    before: lit.before.as_deref(),
                    open: &lit.open,
                }
                .slice(grid, z, deep)
            })
        })
        .collect()
}

impl Job {
    /// Go on as far as the threads have come, or to the end if `wait`. The light
    /// that was found, once the last round is through.
    fn go_on(&mut self, wait: bool) -> Option<(Arc<Lit>, Field)> {
        loop {
            self.work = match &mut self.work {
                Work::Staging(task) => {
                    let done = if wait {
                        Some(block_on(&mut *task))
                    } else {
                        block_on(poll_once(&mut *task))
                    };
                    let lit = Arc::new(done?);
                    let rounds = if lit.before.is_some() { 1 } else { ROUNDS_NEW };
                    let tasks = trace(&lit, self.grid);
                    Work::Tracing(lit, tasks, rounds)
                }
                Work::Tracing(lit, tasks, rounds) => {
                    if !wait && !tasks.iter().all(Task::is_finished) {
                        return None;
                    }
                    let found = tasks.drain(..).flat_map(block_on).collect();
                    let field = probes::close(self.grid, found);
                    if *rounds <= 1 {
                        return Some((lit.clone(), field));
                    }
                    let lit = Arc::new(Lit {
                        stage: lit.stage.clone(),
                        dome: lit.dome.clone(),
                        lamps: lit.lamps.clone(),
                        beyond: lit.beyond,
                        open: lit.open,
                        before: Some(Arc::new(field)),
                    });
                    let tasks = trace(&lit, self.grid);
                    Work::Tracing(lit, tasks, *rounds - 1)
                }
            };
        }
    }
}

type Volumes<'w, 's> = Query<
    'w,
    's,
    (
        &'static Volume,
        &'static mut IrradianceVolume,
        &'static mut Transform,
        &'static mut Visibility,
    ),
    Without<MainCamera>,
>;

/// Keep the light in step with the day, the village and the camera.
fn relight(
    time: Res<Time<Real>>,
    timeline: Res<Timeline>,
    daylight: Res<Daylight>,
    setting: Res<Setting>,
    device: Option<Res<RenderDevice>>,
    (scans, server, plan): (Res<Scans>, Res<AssetServer>, Option<Res<Capture>>),
    (moving, travel): (Option<Res<Moving>>, Option<Res<Travel>>),
    camera: Single<(&Transform, Option<&mut EnvironmentMapLight>), With<MainCamera>>,
    standing: Gathered,
    mut images: ResMut<Assets<Image>>,
    mut volumes: Volumes,
    mut bounce: ResMut<Bounce>,
    (mut sky, mut horizon): (ResMut<mirror::Sky>, ResMut<Horizon>),
) {
    let bounce = &mut *bounce;
    let (eye, mirror) = camera.into_inner();
    let ground = gather::mean_ground(&timeline, &standing);
    show_open(bounce, &daylight, ground, &mut images);

    // Brighter or darker as a whole until the next round is through.
    let now = daylight.strength().max(1e-3);
    let since = |of: &Daylight| (now / of.strength().max(1e-3)).clamp(0.02, 4.0);
    if let (Some(mut mirror), Some(shown)) = (mirror, &bounce.shown) {
        mirror.intensity = since(shown);
        sky.strength = mirror.intensity;
    }
    sky.wet = standing.season().wet;
    let share = bounce.shown.as_ref().map_or(1.0, since);
    *horizon = Horizon {
        towards: bounce.horizon.towards * share,
        aside: bounce.horizon.aside * share,
        level: bounce.horizon.level * share,
    };
    for (kind, mut volume, ..) in &mut volumes {
        let of = match kind {
            Volume::Open => bounce.shown.as_ref(),
            Volume::Fine => Some(&bounce.kept[0].daylight),
            Volume::Wide => Some(&bounce.kept[1].daylight),
        };
        volume.intensity = of.map_or(1.0, since);
    }

    let veiled = moving.zip(travel).is_some_and(|(m, t)| !m.settled(&t));
    if veiled || !matches!(scans.loaded(&server), Ok(true)) {
        return;
    }
    bounce.frames += 1;
    let several = takes_several(device.as_deref());
    let reach = setting.levers().bounce;
    let asked = if several {
        [reach.fine, reach.wide]
    } else {
        [0; 2]
    };
    let height = |at: Vec3| space::height(timeline.valley(), at);
    let was = bounce.kept[0].field.as_ref().map_or(0.0, |f| f.grid.step);
    let (centre, step) = middle(eye, height(eye.translation), was, asked[0].max(48));
    let grids = [(asked[0], step), (asked[1], step * WIDER)].map(|(across, step)| {
        let size = UVec3::new(across, LAYERS, across);
        let focus = centre.with_y(height(centre));
        (across > 0).then(|| Grid::about(focus, step, size, BELOW * step))
    });
    for (kind, _, _, mut shown) in &mut volumes {
        let has = match kind {
            Volume::Open => true,
            Volume::Fine => grids[0].is_some() && bounce.kept[0].field.is_some(),
            Volume::Wide => grids[1].is_some() && bounce.kept[1].field.is_some(),
        };
        let wanted = if has {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        shown.set_if_neq(wanted);
    }

    // A picture waits for its light, a game never does.
    let last = plan.as_ref().and_then(|p| p.frames);
    let shot = plan.as_ref().is_some_and(|p| p.shot.is_some());
    let wait = last.is_some_and(|last| {
        (shot || last <= WAITED_FOR) && bounce.frames == last.saturating_sub(3).max(1)
    });
    bounce.looked_s -= time.delta_secs();
    if bounce.looked_s <= 0.0 || wait {
        bounce.looked_s = LOOK_S;
        bounce.census = standing.census(&grids, &timeline);
    }

    loop {
        if let Some(mut job) = bounce.job.take() {
            match job.go_on(wait) {
                None => bounce.job = Some(job),
                Some((lit, field)) => finish(bounce, job, lit, field, &mut images, &mut volumes),
            }
        }
        if bounce.job.is_some() {
            return;
        }
        // By turns, or a racing sun would keep the wide grid waiting for ever.
        let turns = [1 - bounce.last, bounce.last];
        let stale = turns.into_iter().find(|&k| {
            let kept = &bounce.kept[k];
            grids[k].is_some_and(|grid| {
                kept.field.as_ref().is_none_or(|f| f.grid != grid)
                    || kept.census != bounce.census
                    || kept.daylight.is_past(&daylight)
            })
        });
        let Some((of, grid)) = stale.and_then(|k| Some((k, grids[k]?))) else {
            return;
        };
        let (kept, census) = (&bounce.kept[of], bounce.census);
        let same_place = kept.field.as_ref().is_some_and(|f| f.grid == grid);
        let same = same_place && kept.census == census;
        // What was found before serves wherever the grids overlap.
        let before = kept.field.clone().filter(|f| f.grid.step == grid.step);
        let set = match kept.stage.clone().filter(|_| same) {
            Some(stage) => Set::Kept(stage),
            None => match standing.plan(&grid, &timeline, &mut bounce.known, wait) {
                Some(plan) => Set::New(plan),
                // Meshes are still being looked over; go on next frame.
                None => return,
            },
        };
        let lamps = standing.lamps(&grid);
        let today = daylight.clone();
        let task = AsyncComputeTaskPool::get()
            .spawn(async move { set_up(set, &today, lamps, ground, before) });
        bounce.since = Some(std::time::Instant::now());
        bounce.job = Some(Job {
            of,
            grid,
            daylight: daylight.clone(),
            census,
            work: Work::Staging(task),
        });
        if !wait {
            return;
        }
    }
}

fn finish(
    bounce: &mut Bounce,
    job: Job,
    lit: Arc<Lit>,
    field: Field,
    images: &mut Assets<Image>,
    volumes: &mut Volumes,
) {
    let kind = [Volume::Fine, Volume::Wide][job.of];
    let image = voxels(field.grid.size, probes::texels(&field));
    // The handle is ours, so there is always something to replace.
    let _ = images.insert(&bounce.voxels[job.of], image);
    let (middle, edges) = field.grid.bounds();
    for (volume, _, mut at, _) in volumes {
        if *volume == kind {
            *at = Transform::from_translation(middle).with_scale(edges);
        }
    }
    let took = bounce
        .since
        .take()
        .map_or(0.0, |s| s.elapsed().as_secs_f32());
    debug!(
        "{kind:?} light: {} probes {} m apart, {:.0} % of the stage full, {took:.2} s",
        field.grid.len(),
        field.grid.step,
        100.0 * lit.stage.filled(),
    );
    bounce.last = job.of;
    bounce.kept[job.of] = Kept {
        field: Some(Arc::new(field)),
        stage: Some(lit.stage.clone()),
        daylight: job.daylight,
        census: job.census,
    };
}

/// The light over open ground and the mirrored sky; quick enough to be done at
/// once.
fn show_open(bounce: &mut Bounce, daylight: &Daylight, ground: Vec3, images: &mut Assets<Image>) {
    if bounce.shown.as_ref().is_some_and(|s| !s.is_past(daylight)) {
        return;
    }
    let dome = daylight.dome();
    let beyond = dome.ground(ground);
    let cube = probes::open(&dome, beyond);
    let grid = Grid {
        low: Vec3::ZERO,
        step: 1.0,
        size: UVec3::ONE,
    };
    let field = Field {
        grid,
        cubes: vec![cube],
    };
    let _ = images.insert(
        &bounce.voxels[2],
        voxels(UVec3::ONE, probes::texels(&field)),
    );
    let _ = images.insert(&bounce.mirror, mirror_image(mirrored(&dome, beyond)));
    bounce.horizon = Horizon::of(&dome, daylight);
    bounce.shown = Some(daylight.clone());
}

/// Another land: what was found and seen there is of no use.
fn leave(mut bounce: ResMut<Bounce>) {
    bounce.kept = default();
    bounce.job = None;
    bounce.known = Known::default();
    bounce.shown = None;
    bounce.frames = 0;
}

/// The clear sky low over the land, cd/m2, which is the colour far air takes:
/// towards the sun, and to its side. And what level ground receives of the whole sky,
/// over pi.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Horizon {
    pub towards: Vec3,
    pub aside: Vec3,
    pub level: Vec3,
}

impl Horizon {
    /// How high above the horizon it is read, as the sine: at the very edge the
    /// air is endless and brighter than any a valley holds.
    const HIGH: f32 = 0.05;

    fn of(dome: &Dome, daylight: &Daylight) -> Self {
        let light = daylight.sun.or(daylight.moon);
        let flat = light.map_or(Vec3::X, |s| s.towards.with_y(0.0).normalize_or(Vec3::X));
        let low = |way: Vec3| dome.towards(way.with_y(Self::HIGH).normalize());
        let side = flat.cross(Vec3::Y);
        Self {
            towards: low(flat),
            aside: 0.5 * (low(side) + low(-side)),
            level: dome.level(),
        }
    }
}

/// After `sky` has set the sun.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Relight;

pub struct LightPlugin;

impl Plugin for LightPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Daylight>()
            .init_resource::<Bounce>()
            .init_resource::<Horizon>()
            .add_plugins((
                grade::GradePlugin,
                mirror::MirrorPlugin,
                shafts::ShaftsPlugin,
            ))
            .add_systems(PostStartup, spawn)
            .add_systems(Leave, leave)
            .add_systems(Update, relight.in_set(Relight).in_set(Phase::Show));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ray_through_the_middle_of_a_side_goes_that_way() {
        // Sides of a cube picture: +x, -x, +y, -y, and z the other way round.
        let ways = [
            Vec3::X,
            Vec3::NEG_X,
            Vec3::Y,
            Vec3::NEG_Y,
            Vec3::NEG_Z,
            Vec3::Z,
        ];
        for (side, way) in ways.into_iter().enumerate() {
            assert!(through(side, 0.5, 0.5).distance(way) < 1e-6);
        }
        // The upper edge of a side is up.
        assert!(through(0, 0.5, 0.1).y > 0.5 && through(4, 0.5, 0.1).y > 0.5);
    }

    #[test]
    fn far_air_is_blue_by_day_and_warm_towards_a_low_sun_only() {
        let at = |deg: f32| {
            let sun = Shine {
                towards: dome::at_height(deg),
                lux: Vec3::splat(1e5),
            };
            let day = Daylight {
                sun: Some(sun),
                ..default()
            };
            Horizon::of(&Dome::new(&day.bodies(), Vec3::ZERO), &day)
        };
        let warmth = |v: Vec3| v.x / v.z;
        let (noon, eve) = (at(60.0), at(2.0));
        assert!(noon.aside.z > noon.aside.x);
        assert!(warmth(eve.towards) > 1.5 * warmth(eve.aside));
        assert!(eve.towards.y > eve.aside.y);
        assert!(noon.aside.y > 5.0 * eve.aside.y);
    }

    #[test]
    fn halves_are_read_back() {
        let read = |[a, b]: [u8; 2]| {
            let bits = u16::from_le_bytes([a, b]) as u32;
            ((bits >> 10) as f32 - 15.0).exp2() * (1.0 + (bits & 1023) as f32 / 1024.0)
        };
        for v in [0.01, 1.0, 3.7, 900.0, 25_000.0] {
            assert!((read(half::from(v)) / v - 1.0).abs() < 0.002, "{v}");
        }
        assert_eq!(half::from(0.0), [0, 0]);
    }

    #[test]
    fn the_grid_goes_where_the_eye_looks_and_grows_with_its_height() {
        let look = |high: f32| {
            Transform::from_xyz(0.0, high, 0.0).looking_at(Vec3::new(0.0, 0.0, -90.0), Vec3::Y)
        };
        let (low, fine) = middle(&look(1.8), 0.0, 0.0, 64);
        assert_eq!(fine, 1.2);
        assert!(low.z < -10.0 && low.z > -38.0, "{low}");
        assert_eq!(middle(&look(60.0), 0.0, 0.0, 64).1, 2.4);
        assert_eq!(middle(&look(900.0), 0.0, 0.0, 64).1, 4.8);
        // It stays as it is about a limit.
        assert_eq!(middle(&look(17.0), 0.0, 1.2, 64).1, 1.2);
        assert_eq!(middle(&look(17.0), 0.0, 2.4, 64).1, 2.4);
    }

    #[test]
    fn small_changes_of_the_day_ask_for_nothing() {
        let day = |deg: f32, lux: f32| Daylight {
            sun: Some(Shine {
                towards: dome::at_height(deg),
                lux: Vec3::splat(lux),
            }),
            moon: None,
            cover: Vec3::splat(300.0),
            closed: 0.0,
        };
        let now = day(30.0, 1e5);
        assert!(!now.is_past(&day(30.3, 1.01e5)));
        assert!(now.is_past(&day(31.5, 1e5)));
        assert!(now.is_past(&day(30.0, 0.9e5)));
        assert!(now.is_past(&Daylight::default()));
        assert!(day(50.0, 1e5).strength() > day(5.0, 1e5).strength());
    }

    #[test]
    fn the_strength_follows_the_sky_that_is_worked_out() {
        for deg in [-6.0, -2.0, 0.0, 5.0, 15.0, 40.0, 65.0] {
            let sun = Shine {
                towards: dome::at_height(deg),
                lux: Vec3::splat(1e5),
            };
            let day = Daylight {
                sun: Some(sun),
                ..default()
            };
            let level = Dome::new(&[sun], Vec3::ZERO).level();
            println!("{deg}: {:.2e} of the lux", level.y / 1e5);
            let ratio = day.strength() / level.y;
            assert!((0.8..1.25).contains(&ratio), "{deg}: {ratio}");
        }
    }
}
