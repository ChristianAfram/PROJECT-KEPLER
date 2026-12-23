//! The river: a ribbon of water with a narrow shore, lying on the bed. Its width,
//! depth and muddiness follow the river level of the sim.

use bevy::prelude::*;
use kepler_sim::valley::Valley;
use kepler_sim::world::RiverBand;

use super::{Builder, apart, matte, noise, srgb};
use crate::bridge::{Phase, Timeline, day_passed};
use crate::space;

/// Water width at the normal level, at the source and at the mouth, metres.
const WIDTH_M: (f32, f32) = (32.0, 72.0);
/// The level at which the width is [`WIDTH_M`].
const NORMAL_MM: f32 = 800.0;
/// Width of the shore on each side, metres.
const SHORE_M: f32 = 9.0;
/// Steps of the level that redraw the river, millimetres.
const STEP_MM: i32 = 50;
/// Within this of the village the ribbon is finest, metres.
const NEAR_M: f32 = 6_000.0;

#[derive(Component)]
pub(super) struct Water;

#[derive(Component)]
pub(super) struct Shore;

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

/// One strip along the river. `rails` gives each vertex across it: metres from
/// the centre as a share of the half width, extra metres, lift and colour.
fn ribbon(valley: &Valley, line: &[[f32; 2]], swell: f32, rails: &[(f32, f32, f32, Vec3)]) -> Mesh {
    let mut mesh = Builder::default();
    let last = line.len().saturating_sub(1);
    for (i, &p) in line.iter().enumerate() {
        let along = Vec2::from(line[(i + 1).min(last)]) - Vec2::from(line[i.saturating_sub(1)]);
        let across = along.normalize_or(Vec2::X).perp();
        let t = i as f32 / last.max(1) as f32;
        let far = apart(p, valley.square) / NEAR_M;
        // A little wider and higher far off, where the ground is coarse and a
        // true river would vanish between pixels.
        let widen = far.clamp(1.0, 2.2);
        let ragged = 1.0 + 0.18 * noise(p, 160.0, 41);
        let half = 0.5 * WIDTH_M.0.lerp(WIDTH_M.1, t) * swell * ragged * widen;
        for &(share, extra, lift, colour) in rails {
            let q = Vec2::from(p) + across * (share * half + extra);
            let raise = lift
                + if far > 1.0 {
                    (far - 1.0).min(1.0) * 2.0
                } else {
                    0.0
                };
            let at = space::ground(valley, q.to_array()) + Vec3::Y * raise;
            let tone = 1.0 + 0.12 * noise(q.to_array(), 45.0, 43);
            mesh.vertex(at, Vec3::Y, colour * tone);
        }
    }
    let wide = rails.len() as u32;
    for i in 0..last as u32 {
        for k in 0..wide - 1 {
            let a = i * wide + k;
            // Rails run from right to left of the flow.
            mesh.quad([a, a + wide, a + wide + 1, a + 1]);
        }
    }
    mesh.build()
}

fn water_mesh(valley: &Valley, line: &[[f32; 2]], level_mm: i32) -> Mesh {
    // Never below the shore, which lies at most this low.
    let depth = 0.55 + (level_mm as f32 - NORMAL_MM).max(-300.0) / 2_000.0;
    let (shallow, deep) = (Vec3::splat(1.0), Vec3::splat(0.55));
    let rails = [
        (-1.0, 0.0, depth, shallow),
        (-0.55, 0.0, depth, deep),
        (0.55, 0.0, depth, deep),
        (1.0, 0.0, depth, shallow),
    ];
    ribbon(valley, line, swell(level_mm), &rails)
}

fn shore_mesh(valley: &Valley, line: &[[f32; 2]], level_mm: i32) -> Mesh {
    let (sand, grass) = (srgb(0.66, 0.57, 0.38), srgb(0.30, 0.43, 0.18));
    let rails = [
        (-1.0, -SHORE_M, 0.1, grass),
        (-1.0, -SHORE_M * 0.4, 0.25, sand),
        (1.0, SHORE_M * 0.4, 0.25, sand),
        (1.0, SHORE_M, 0.1, grass),
    ];
    ribbon(valley, line, swell(level_mm), &rails)
}

/// The water's colour: clear, or brown with silt in flood.
fn tone(flood: bool) -> Color {
    if flood {
        Color::srgb(0.48, 0.35, 0.20)
    } else {
        Color::srgb(0.16, 0.42, 0.52)
    }
}

pub(super) fn spawn(
    timeline: Res<Timeline>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let valley = timeline.valley();
    let line = course(valley);
    let level = timeline.world().hydrology.river_level_mm;
    commands.spawn((
        Water,
        Mesh3d(meshes.add(water_mesh(valley, &line, level))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: tone(false),
            perceptual_roughness: 0.12,
            reflectance: 0.5,
            ..default()
        })),
    ));
    commands.spawn((
        Shore,
        Mesh3d(meshes.add(shore_mesh(valley, &line, level))),
        MeshMaterial3d(materials.add(matte())),
    ));
}

pub(super) fn follow(
    timeline: Res<Timeline>,
    mut shown: Local<Option<(i32, bool)>>,
    water: Single<(&Mesh3d, &MeshMaterial3d<StandardMaterial>), With<Water>>,
    shore: Single<&Mesh3d, With<Shore>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let hydrology = &timeline.world().hydrology;
    let level = hydrology.river_level_mm / STEP_MM * STEP_MM;
    let flood = hydrology.river_band == RiverBand::Flood;
    if *shown == Some((level, flood)) {
        return;
    }
    *shown = Some((level, flood));
    let valley = timeline.valley();
    let line = course(valley);
    let (mesh, material) = *water;
    if let Some(mut mesh) = meshes.get_mut(&mesh.0) {
        *mesh = water_mesh(valley, &line, level);
    }
    if let Some(mut mesh) = meshes.get_mut(&shore.0) {
        *mesh = shore_mesh(valley, &line, level);
    }
    if let Some(mut material) = materials.get_mut(&material.0) {
        material.base_color = tone(flood);
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn)
        .add_systems(Update, follow.run_if(day_passed).in_set(Phase::Show));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_higher_river_is_wider() {
        assert!((swell(NORMAL_MM as i32) - 1.0).abs() < 1e-6);
        assert!(swell(300) < 1.0 && swell(1_800) > 2.0);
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
