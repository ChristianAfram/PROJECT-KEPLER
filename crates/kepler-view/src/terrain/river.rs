//! The river: a ribbon of running water lying in its bed. Its width, depth, speed
//! and muddiness follow the river level of the sim; ripples and the course between
//! the sim's points are decoration. The banks are the ground's, see `ground`.

use bevy::asset::embedded_asset;
use bevy::light::NotShadowCaster;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use kepler_sim::valley::Valley;
use kepler_sim::world::RiverBand;

use super::{Builder, apart, noise, smooth, srgb};
use crate::bridge::{Phase, Timeline, hour_passed};
use crate::space;

/// Water width at the normal level, at the source and at the mouth, metres.
pub(super) const WIDTH_M: (f32, f32) = (32.0, 72.0);
/// The level at which the width is [`WIDTH_M`].
pub(super) const NORMAL_MM: f32 = 800.0;
/// Steps of the level that redraw the river, millimetres.
const STEP_MM: i32 = 50;
/// Within this of the village the ribbon is finest, metres.
const NEAR_M: f32 = 6_000.0;

type Water = ExtendedMaterial<StandardMaterial, Running>;

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
struct Running {
    #[uniform(100)]
    stream: Stream,
}

/// As in `river.wesl`.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
struct Stream {
    deep: Vec3,
    /// How fast the water swallows what lies below, per metre.
    murk: f32,
    /// Metres per second.
    speed: f32,
    rain: f32,
}

impl Stream {
    fn new(level_mm: i32, band: RiverBand, rain_um_h: i32) -> Self {
        let high = smooth(NORMAL_MM, 2.0 * NORMAL_MM, level_mm as f32);
        let clear = srgb(0.17, 0.22, 0.18);
        let silt = srgb(0.40, 0.32, 0.22);
        let muddy = if band == RiverBand::Flood {
            1.0
        } else {
            0.4 * high
        };
        Self {
            deep: clear.lerp(silt, muddy),
            murk: 0.9_f32.lerp(6.0, muddy),
            speed: 0.7 + 1.6 * high,
            rain: smooth(0.0, 1_500.0, rain_um_h as f32),
        }
    }
}

impl MaterialExtension for Running {
    fn fragment_shader() -> ShaderRef {
        "embedded://kepler_view/terrain/river.wesl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// The centre line, smoothed through the sim's points.
fn course(valley: &Valley) -> Vec<[f32; 2]> {
    let points = &valley.river;
    let at = |i: isize| Vec2::from(points[i.clamp(0, points.len() as isize - 1) as usize]);
    let mut out = Vec::new();
    for i in 0..points.len().saturating_sub(1) as isize {
        let [a, b, c, d] = [i - 1, i, i + 1, i + 2].map(at);
        let near = apart(b.to_array(), valley.square) < NEAR_M;
        let steps = if near { 6 } else { 2 };
        for k in 0..steps {
            let t = k as f32 / steps as f32;
            // Catmull-Rom.
            let p = 0.5
                * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                    + (3.0 * b - a - 3.0 * c + d) * t * t * t);
            out.push(p.to_array());
        }
    }
    out.extend(points.last());
    out
}

/// How much wider than normal the water is at this level.
fn swell(level_mm: i32) -> f32 {
    (level_mm.max(0) as f32 / NORMAL_MM)
        .powf(1.3)
        .clamp(0.45, 3.5)
}

/// Depth in mid-stream, metres.
fn depth(level_mm: i32) -> f32 {
    (level_mm as f32 / 1_000.0 * 1.4).clamp(0.25, 4.0)
}

/// The surface: a little higher in mid-stream than at the banks, where it fades out.
fn water_mesh(valley: &Valley, line: &[[f32; 2]], level_mm: i32) -> Mesh {
    /// Shares of the half width at which there are vertices.
    const RAILS: [f32; 5] = [-1.0, -0.6, 0.0, 0.6, 1.0];
    let (swell, depth) = (swell(level_mm), depth(level_mm));
    let mut mesh = Builder::default();
    let (mut uvs, mut sizes) = (Vec::new(), Vec::new());
    let last = line.len().saturating_sub(1);
    let mut run = 0.0;
    for (i, &p) in line.iter().enumerate() {
        run += apart(p, line[i.saturating_sub(1)]);
        let along = Vec2::from(line[(i + 1).min(last)]) - Vec2::from(line[i.saturating_sub(1)]);
        let across = along.normalize_or(Vec2::X).perp();
        let t = i as f32 / last.max(1) as f32;
        let far = apart(p, valley.square) / NEAR_M;
        // A little wider and higher far off, where the ground is coarse and a
        // true river would vanish between pixels.
        let widen = far.clamp(1.0, 2.2);
        let ragged = 1.0 + 0.18 * noise(p, 160.0, 41);
        let half = 0.5 * WIDTH_M.0.lerp(WIDTH_M.1, t) * swell * ragged * widen;
        for share in RAILS {
            let q = Vec2::from(p) + across * (share * half);
            let lift = 0.15 + 0.3 * (1.0 - share * share) + 2.0 * (far - 1.0).clamp(0.0, 1.0);
            mesh.vertex(
                space::ground(valley, q.to_array()) + Vec3::Y * lift,
                Vec3::Y,
                Vec3::ONE,
            );
            uvs.push([run, share]);
            sizes.push([half, depth]);
        }
    }
    let wide = RAILS.len() as u32;
    for i in 0..last as u32 {
        for k in 0..wide - 1 {
            let a = i * wide + k;
            // Rails run from right to left of the flow.
            mesh.quad([a, a + wide, a + wide + 1, a + 1]);
        }
    }
    mesh.build()
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, sizes)
}

/// The level in steps, so that the river is not rebuilt for a hair's breadth.
fn level(timeline: &Timeline) -> i32 {
    timeline.world().hydrology.river_level_mm / STEP_MM * STEP_MM
}

fn stream(timeline: &Timeline) -> Stream {
    let world = timeline.world();
    Stream::new(
        level(timeline),
        world.hydrology.river_band,
        world.weather.rain_um_h as i32,
    )
}

fn spawn(
    timeline: Res<Timeline>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut waters: ResMut<Assets<Water>>,
) {
    let valley = timeline.valley();
    commands.spawn((
        Mesh3d(meshes.add(water_mesh(valley, &course(valley), level(&timeline)))),
        MeshMaterial3d(waters.add(Water {
            base: StandardMaterial {
                alpha_mode: AlphaMode::Blend,
                ..default()
            },
            extension: Running {
                stream: stream(&timeline),
            },
        })),
        NotShadowCaster,
    ));
}

fn follow(
    timeline: Res<Timeline>,
    mut shown: Local<Option<i32>>,
    river: Single<(&Mesh3d, &MeshMaterial3d<Water>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut waters: ResMut<Assets<Water>>,
) {
    let (mesh, water) = *river;
    let now = stream(&timeline);
    if waters
        .get(&water.0)
        .is_some_and(|w| w.extension.stream != now)
        && let Some(mut water) = waters.get_mut(&water.0)
    {
        water.extension.stream = now;
    }
    let level = level(&timeline);
    if shown.replace(level) != Some(level)
        && let Some(mut mesh) = meshes.get_mut(&mesh.0)
    {
        let valley = timeline.valley();
        *mesh = water_mesh(valley, &course(valley), level);
    }
}

pub(super) fn plugin(app: &mut App) {
    embedded_asset!(app, "river.wesl");
    app.add_plugins(MaterialPlugin::<Water>::default())
        .add_systems(Startup, spawn)
        .add_systems(Update, follow.run_if(hour_passed).in_set(Phase::Show));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_higher_river_is_wider() {
        assert!((swell(NORMAL_MM as i32) - 1.0).abs() < 1e-6);
        assert!(swell(300) < 1.0 && swell(1_800) > 2.0);
        assert!(depth(300) < depth(1_800));
    }

    #[test]
    fn a_flood_is_brown_fast_and_opaque() {
        let calm = Stream::new(700, RiverBand::Normal, 0);
        let flood = Stream::new(1_900, RiverBand::Flood, 2_000);
        assert!(flood.murk > 3.0 * calm.murk && flood.speed > calm.speed);
        assert!(flood.deep.x > flood.deep.z && calm.deep.y > calm.deep.x);
        assert!(flood.rain > 0.9 && calm.rain == 0.0);
    }

    #[test]
    fn the_course_passes_through_the_sims_points() {
        let valley = Valley::generate(7);
        let line = course(&valley);
        for p in &valley.river {
            assert!(line.iter().any(|q| apart(*p, *q) < 0.1));
        }
    }
}
