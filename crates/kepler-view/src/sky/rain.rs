//! Rain and snow about the camera: one mesh of streaks, moved on the CPU.
//! It falls only while the sim says something is falling.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::Mood;
use super::sun::smooth;
use crate::camera::{MainCamera, Rig};

const MOST: usize = 2_000;
/// Fewest streaks of the lightest drizzle.
const FEWEST: f32 = 500.0;
/// Rate at which all streaks show, micrometres per hour.
const POURING: f32 = 6_000.0;
/// Below this it is snow, degrees C; blended over a degree.
const SNOW_BELOW_C: f32 = 0.5;
/// Streaks fill this share of the way from the eye to what it looks at.
const DEPTH: (f32, f32) = (0.12, 0.8);
/// Screen heights fallen per second.
const RAIN_FALL: f32 = 0.9;
const SNOW_FALL: f32 = 0.09;
/// Sizes as shares of half the screen height.
const RAIN_LENGTH: f32 = 0.06;
const RAIN_WIDTH: f32 = 0.0016;
const SNOW_SIZE: f32 = 0.006;

#[derive(Component)]
pub(super) struct Precipitation {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
    /// Screen heights fallen, wrapped to 0..1.
    fallen: f32,
}

/// Number of streaks for a rate.
fn streaks(rain_um_h: f32) -> usize {
    if rain_um_h < 1.0 {
        return 0;
    }
    let share = (rain_um_h / POURING).sqrt().min(1.0);
    (FEWEST + (MOST as f32 - FEWEST) * share) as usize
}

/// 1 when it is cold enough for snow.
pub(super) fn snowiness(temperature_c: f64) -> f32 {
    1.0 - smooth(SNOW_BELOW_C - 0.5, SNOW_BELOW_C + 0.5, temperature_c as f32)
}

/// Fixed scatter in 0..1 for streak `i`.
fn scatter(i: usize, axis: u32) -> f32 {
    let mut x = (i as u32).wrapping_mul(0x9E37_79B9) ^ axis.wrapping_mul(0x85EB_CA6B);
    x = (x ^ (x >> 16)).wrapping_mul(0x7FEB_352D);
    x = (x ^ (x >> 15)).wrapping_mul(0x846C_A68B);
    (x >> 8) as f32 / (1u32 << 24) as f32
}

pub(super) fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let indices = (0..MOST as u32)
        .flat_map(|i| [0, 1, 2, 2, 1, 3].map(|k| 4 * i + k))
        .collect();
    let mesh = meshes.add(
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 4 * MOST])
        .with_inserted_indices(Indices::U32(indices)),
    );
    let material = materials.add(StandardMaterial {
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        fog_enabled: false,
        ..default()
    });
    commands.spawn((
        Mesh3d(mesh.clone()),
        MeshMaterial3d(material.clone()),
        Visibility::Hidden,
        NoFrustumCulling,
        NotShadowCaster,
        NotShadowReceiver,
        Precipitation {
            mesh,
            material,
            fallen: 0.0,
        },
    ));
}

pub(super) fn fall(
    time: Res<Time<Real>>,
    mood: Res<Mood>,
    rig: Res<Rig>,
    camera: Single<(&Transform, &Projection), (With<MainCamera>, Without<Precipitation>)>,
    drops: Single<(&mut Precipitation, &mut Transform, &mut Visibility)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let (mut drops, mut transform, mut visibility) = drops.into_inner();
    let count = streaks(mood.rain_um_h);
    let wanted = if count == 0 {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    visibility.set_if_neq(wanted);
    if count == 0 {
        return;
    }
    let snow = mood.snow;
    let rate = RAIN_FALL.lerp(SNOW_FALL, snow);
    drops.fallen = (drops.fallen + time.delta_secs().min(0.1) * rate).fract();

    let (eye, projection) = *camera;
    let Projection::Perspective(lens) = projection else {
        return;
    };
    transform.translation = eye.translation;
    let half = (lens.fov * 0.5).tan();
    let (ahead, right, up) = (*eye.forward(), *eye.right(), *eye.up());
    let drift = time.elapsed_secs();

    let mut corners = vec![[0.0f32; 3]; 4 * MOST];
    for (i, quad) in corners
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .take(count)
        .enumerate()
    {
        let depth = rig.distance() * DEPTH.0.lerp(DEPTH.1, scatter(i, 0));
        let sway = snow * 0.03 * (drift + 7.0 * scatter(i, 3)).sin();
        let u = (scatter(i, 1) * 2.0 - 1.0) * 1.1 * lens.aspect_ratio + sway;
        let v = 1.2 - 2.4 * (scatter(i, 2) + drops.fallen).fract();
        let unit = depth * half;
        let centre = (ahead * depth) + (right * u + up * v) * unit;
        let width = right * unit * RAIN_WIDTH.lerp(SNOW_SIZE, snow);
        // Rain hangs from the world's vertical with a little wind; flakes are square.
        let long = Vec3::new(0.12, 1.0, 0.0) * unit * RAIN_LENGTH;
        let flake = up * unit * SNOW_SIZE;
        let length = long.lerp(flake, snow);
        quad[0] = (centre - width - length).to_array();
        quad[1] = (centre + width - length).to_array();
        quad[2] = (centre - width + length).to_array();
        quad[3] = (centre + width + length).to_array();
    }
    if let Some(mut mesh) = meshes.get_mut(&drops.mesh) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, corners);
    }
    if let Some(mut material) = materials.get_mut(&drops.material) {
        let bright = 0.12 + 0.6 * mood.daylight;
        let colour = Vec3::new(0.78, 0.86, 1.0).lerp(Vec3::splat(1.25), snow) * bright;
        material.base_color = LinearRgba::rgb(colour.x, colour.y, colour.z)
            .with_alpha(0.36f32.lerp(0.8, snow))
            .into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaks_follow_the_sim() {
        assert_eq!(streaks(0.0), 0);
        assert!(streaks(200.0) >= 500);
        assert!(streaks(1_500.0) < streaks(4_000.0));
        assert_eq!(streaks(50_000.0), MOST);
        assert!(snowiness(-3.0) == 1.0 && snowiness(4.0) == 0.0);
    }
}
