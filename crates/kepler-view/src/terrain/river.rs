//! The river: a ribbon of running water between shores of gravel and earth. Its
//! width, depth, speed and muddiness follow the river level of the sim; ripples,
//! the look of the shore and the course between the sim's points are decoration.

use bevy::asset::embedded_asset;
use bevy::light::NotShadowCaster;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use kepler_sim::Homeland;
use kepler_sim::World;
use kepler_sim::valley::{GRID, SIZE_M, Valley};
use kepler_sim::world::RiverBand;

use super::ground::Snow;
use super::{Builder, apart, noise, smooth, srgb};
use crate::bridge::{Phase, Timeline, hour_passed};
use crate::made::Made;
use crate::moving::{ArriveSet, OfLand, Visited, on_arrival};
use crate::quality::Setting;
use crate::scans::biome::{Biome, Shore};
use crate::space;

/// Water width at the normal level, at the source and at the mouth, metres.
const WIDTH_M: (f32, f32) = (32.0, 72.0);
/// The level at which the width is [`WIDTH_M`].
const NORMAL_MM: f32 = 800.0;
/// Steps of the level that redraw the river, millimetres.
const STEP_MM: i32 = 50;
/// Within this of the village the ribbon is finest, metres.
const NEAR_M: f32 = 6_000.0;
/// How far the ribbon reaches over the land on either side: room for the shore.
const SHORE_M: f32 = 9.0;

pub(crate) type Water = ExtendedMaterial<StandardMaterial, Running>;

/// The mesh of the river itself, as against water led off it.
#[derive(Component)]
struct River;

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(crate) struct Running {
    #[uniform(100)]
    stream: Stream,
    #[texture(101, dimension = "2d_array")]
    #[sampler(102)]
    colour: Handle<Image>,
    #[texture(103, dimension = "2d_array")]
    normal: Handle<Image>,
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
    /// Snow lying on the shore, 0..=1.
    snow: f32,
    /// How far the edge strays into bays and spits and the water breaks over
    /// shallows: 1 for the river, next to nothing for a ditch.
    bays: f32,
    /// The land's shore: bare earth, stones and the edge of what grows.
    earth: Vec3,
    gravel: Vec3,
    lip: Vec3,
}

impl Stream {
    fn new(shore: &Shore, level_mm: i32, band: RiverBand, rain_um_h: i32, snow: u8) -> Self {
        let high = smooth(NORMAL_MM, 2.0 * NORMAL_MM, level_mm as f32);
        let [r, g, b] = shore.deep;
        let clear = srgb(r, g, b);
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
            snow: f32::from(snow) / 8.0,
            bays: 1.0,
            earth: Vec3::from(shore.earth),
            gravel: Vec3::from(shore.gravel),
            lip: Vec3::from(shore.lip),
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

/// A point of the course.
pub(super) struct Reach {
    pub at: [f32; 2],
    /// Half the width of the water here, metres.
    pub half: f32,
}

/// The course with its width at this level.
pub(super) fn reaches(valley: &Valley, level_mm: i32) -> Vec<Reach> {
    let line = course(valley);
    let last = line.len().saturating_sub(1).max(1) as f32;
    let swell = swell(level_mm);
    let wide = |(i, at): (usize, [f32; 2])| {
        let ragged = 1.0 + 0.18 * noise(at, 160.0, 41);
        let half = 0.5 * WIDTH_M.0.lerp(WIDTH_M.1, i as f32 / last) * swell * ragged;
        Reach { at, half }
    };
    line.into_iter().enumerate().map(wide).collect()
}

/// Depth in mid-stream, metres.
fn depth(level_mm: i32) -> f32 {
    (level_mm as f32 / 1_000.0 * 1.4).clamp(0.25, 4.0)
}

/// How far the river has come where it is nearest to the village, metres.
fn run_to_village(valley: &Valley, line: &[Reach]) -> f32 {
    let off = |r: &Reach| apart(r.at, valley.square);
    let nearest = (0..line.len()).min_by(|&a, &b| off(&line[a]).total_cmp(&off(&line[b])));
    let before = &line[..nearest.map_or(0, |i| i + 1)];
    before.windows(2).map(|w| apart(w[0].at, w[1].at)).sum()
}

/// The surface, a little higher in mid-stream than at the edge, and the shores.
fn water_mesh(valley: &Valley, level_mm: i32) -> Mesh {
    /// Shares of the half width at which there are vertices; the outermost lie
    /// beyond the shores.
    const RAILS: [f32; 7] = [-2.0, -1.0, -0.6, 0.0, 0.6, 1.0, 2.0];
    let depth = depth(level_mm);
    let line = reaches(valley, level_mm);
    let mut mesh = Builder::default();
    let (mut uvs, mut sizes) = (Vec::new(), Vec::new());
    let last = line.len().saturating_sub(1);
    // Metres along the river, 0 at the village: counted from the edge of the map
    // they would be too long for the shader to tell one pixel from the next.
    let mut run = -run_to_village(valley, &line);
    for (i, &Reach { at: p, half }) in line.iter().enumerate() {
        let (before, after) = (line[i.saturating_sub(1)].at, line[(i + 1).min(last)].at);
        run += apart(p, before);
        let across = (Vec2::from(after) - Vec2::from(before))
            .normalize_or(Vec2::X)
            .perp();
        let far = apart(p, valley.square) / NEAR_M;
        // A little wider and higher far off, where the ground is coarse and a
        // true river would vanish between pixels.
        let widen = far.clamp(1.0, 2.2);
        let half = half * widen;
        for rail in RAILS {
            let beyond = (rail.abs() - 1.0).max(0.0) * SHORE_M * widen;
            let share = rail.clamp(-1.0, 1.0) + rail.signum() * beyond / half;
            let q = Vec2::from(p) + across * (share * half);
            let lift =
                0.15 + 0.3 * (1.0 - share * share).max(0.0) + 2.0 * (far - 1.0).clamp(0.0, 1.0);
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

/// Deeper than any river, metres: by this the shader knows the sea and the lakes.
const SEA_DEEP_M: f32 = 20.0;
/// Standing water lies this much over the ground, which is drawn coarsely there.
const SEA_LIFT_M: f32 = 0.8;

/// The sea and the lakes of the land about a village of the planet, flat on their
/// levels, from the samples of the ground that lie under them. The valley itself has
/// none.
pub(crate) fn sea(valley: &Valley, waters: &[usize]) -> Option<Mesh> {
    let mut under = vec![false; GRID * GRID];
    waters.iter().for_each(|i| under[*i] = true);
    let cell = SIZE_M / (GRID - 1) as f32;
    let mut mesh = Builder::default();
    let (mut uvs, mut sizes) = (Vec::new(), Vec::new());
    for i in (0..GRID * (GRID - 1)).filter(|i| i % GRID < GRID - 1) {
        let corners = [i, i + 1, i + GRID + 1, i + GRID];
        let wet = corners.map(|c| under[c]);
        let levels = corners.iter().zip(wet).filter(|(_, wet)| *wet);
        let Some(level) = levels.map(|(c, _)| valley.heights[*c]).reduce(f32::min) else {
            continue;
        };
        let first = uvs.len() as u32;
        for (c, wet) in corners.into_iter().zip(wet) {
            let p = [(c % GRID) as f32 * cell, (c / GRID) as f32 * cell];
            let at = space::ground(valley, p);
            let up = if wet { 0.0 } else { level - valley.heights[c] };
            mesh.vertex(at + Vec3::Y * (up + SEA_LIFT_M), Vec3::Y, Vec3::ONE);
            // The shore runs between what is wet and what is not.
            uvs.push([at.x, if wet { 0.0 } else { 2.0 }]);
            sizes.push([0.5 * cell, SEA_DEEP_M]);
        }
        mesh.quad([first, first + 1, first + 2, first + 3]);
    }
    let mesh = mesh.build();
    (!uvs.is_empty()).then(|| {
        mesh.with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, sizes)
    })
}

/// The level in steps, so that the river is not rebuilt for a hair's breadth.
pub(super) fn level(timeline: &Timeline) -> i32 {
    level_of(timeline.world())
}

pub(super) fn level_of(world: &World) -> i32 {
    world.hydrology.river_level_mm / STEP_MM * STEP_MM
}

fn stream(timeline: &Timeline, snow: &Snow) -> Stream {
    let world = timeline.world();
    Stream::new(
        &Biome::of(world.homeland).shore,
        level(timeline),
        world.hydrology.river_band,
        world.weather.rain_um_h as i32,
        snow.0,
    )
}

/// Water in a ditch or a mill race of this land: the river's, shallow, slow
/// and brown-green.
pub(crate) fn led(server: &AssetServer, land: Homeland) -> Water {
    let shore = Biome::of(land).shore;
    let stream = Stream {
        deep: Vec3::new(0.045, 0.062, 0.028),
        murk: 3.0,
        speed: 0.45,
        bays: 0.06,
        ..Stream::new(&shore, NORMAL_MM as i32, RiverBand::Normal, 0, 0)
    };
    water(server, stream)
}

fn water(server: &AssetServer, stream: Stream) -> Water {
    Water {
        base: StandardMaterial {
            alpha_mode: AlphaMode::Blend,
            ..default()
        },
        extension: Running {
            stream,
            // Already loading with their sampler, see `scans`.
            colour: server.load("textures/ground_colour.ktx2"),
            normal: server.load("textures/ground_normal.ktx2"),
        },
    }
}

fn spawn(
    timeline: Res<Timeline>,
    snow: Res<Snow>,
    server: Res<AssetServer>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut waters: ResMut<Assets<Water>>,
    made: Option<ResMut<Made>>,
) {
    let valley = timeline.valley();
    let material = waters.add(water(&server, stream(&timeline, &snow)));
    if let Some(sea) = made.and_then(|mut m| m.sea.take()) {
        commands.spawn((
            Mesh3d(meshes.add(sea)),
            MeshMaterial3d(material.clone()),
            NotShadowCaster,
            OfLand::of(&timeline),
        ));
    }
    commands.spawn((
        Mesh3d(meshes.add(water_mesh(valley, level(&timeline)))),
        MeshMaterial3d(material),
        River,
        NotShadowCaster,
        OfLand::of(&timeline),
    ));
}

fn follow(
    timeline: Res<Timeline>,
    snow: Res<Snow>,
    mut shown: Local<Visited<Option<i32>>>,
    river: Single<(&Mesh3d, &MeshMaterial3d<Water>), With<River>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut waters: ResMut<Assets<Water>>,
) {
    let (mesh, water) = *river;
    let now = stream(&timeline, &snow);
    if waters
        .get(&water.0)
        .is_some_and(|w| w.extension.stream != now)
        && let Some(mut water) = waters.get_mut(&water.0)
    {
        water.extension.stream = now;
    }
    // Rain and snow fall on led water too.
    let led: Vec<_> = waters
        .iter()
        .filter(|(_, w)| w.extension.stream.bays < 0.5)
        .filter(|(_, w)| {
            let s = w.extension.stream;
            (s.rain, s.snow) != (now.rain, now.snow)
        })
        .map(|(id, _)| id)
        .collect();
    for id in led {
        if let Some(mut water) = waters.get_mut(id) {
            water.extension.stream.rain = now.rain;
            water.extension.stream.snow = now.snow;
        }
    }
    let level = level(&timeline);
    if shown.of(&timeline).replace(level) != Some(level)
        && let Some(mut mesh) = meshes.get_mut(&mesh.0)
    {
        let valley = timeline.valley();
        *mesh = water_mesh(valley, level);
    }
}

/// Bevy hands the picture so far only to what claims to let light through.
const READS_PICTURE: f32 = 0.01;

/// Whether water mirrors the land, which costs a copy of the picture.
fn mirror(setting: Res<Setting>, mut waters: ResMut<Assets<Water>>) {
    let wanted = if setting.levers().mirror_steps > 0 {
        READS_PICTURE
    } else {
        0.0
    };
    let other: Vec<_> = waters
        .iter()
        .filter(|(_, w)| w.base.specular_transmission != wanted)
        .map(|(id, _)| id)
        .collect();
    for id in other {
        if let Some(mut water) = waters.get_mut(id) {
            water.base.specular_transmission = wanted;
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    embedded_asset!(app, "river.wesl");
    on_arrival(app, spawn.in_set(ArriveSet::Build));
    app.add_plugins(MaterialPlugin::<Water>::default())
        .add_systems(
            Update,
            (follow.run_if(hour_passed), mirror).in_set(Phase::Show),
        );
}

#[cfg(test)]
mod tests {
    use bevy::mesh::VertexAttributeValues;

    use super::*;

    #[test]
    fn a_higher_river_is_wider() {
        assert!((swell(NORMAL_MM as i32) - 1.0).abs() < 1e-6);
        assert!(swell(300) < 1.0 && swell(1_800) > 2.0);
        assert!(depth(300) < depth(1_800));
    }

    #[test]
    fn a_flood_is_brown_fast_and_opaque() {
        let shore = Biome::of(kepler_sim::Homeland::Valley).shore;
        let calm = Stream::new(&shore, 700, RiverBand::Normal, 0, 0);
        let flood = Stream::new(&shore, 1_900, RiverBand::Flood, 2_000, 0);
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

    #[test]
    fn near_the_village_the_shader_can_tell_a_millimetre_of_river() {
        for land in Homeland::ALL {
            let valley = Valley::generate_in(land, 7);
            let mesh = water_mesh(&valley, NORMAL_MM as i32);
            let floats = |id| mesh.attribute(id).and_then(|a| a.as_float3());
            let places = floats(Mesh::ATTRIBUTE_POSITION).expect("places");
            let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
            else {
                panic!("no uvs");
            };
            let mut near = 0;
            for (at, [run, _]) in places.iter().zip(uvs) {
                if Vec3::from(*at).with_y(0.0).length() < 1_500.0 {
                    near += 1;
                    assert!(run.abs().next_up() - run.abs() < 0.001, "{land}: {run}");
                }
            }
            assert!(near > 20, "{land}: {near}");
        }
    }
}
