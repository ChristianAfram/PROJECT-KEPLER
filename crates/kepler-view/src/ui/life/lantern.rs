//! A lantern on a post in the middle of an evening, once the light goes. It is the
//! viewer's (`approximate`): it lights faces without turning night into day.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::stage;
use crate::bridge::Timeline;
use crate::crowd::Gathering;
use crate::space;

/// Below this height of the sun, as the upward part of the way to it, it is lit.
const DUSK: f32 = 0.16;
const POST_M: f32 = 2.1;
const LUMENS: f32 = 95_000.0;
/// The light itself hangs higher and nearer the middle than the post, so that both
/// ends of the half circle are seen and nobody beside the post is burnt white.
const INWARD_M: f32 = 2.3;
const LIGHT_M: f32 = 3.2;
/// It stands off the open side of the half circle, where it is in front of nobody:
/// so far to the eye's right of whoever stands farthest that way, and so far nearer
/// the eye than the middle.
const BEYOND_M: f32 = 1.4;
/// Where the light hangs, from the middle, however far out the post is.
const LIGHT_ASIDE_M: f32 = 3.7;
const NEARER_M: f32 = 0.7;
const RANGE_M: f32 = 14.0;
/// The light of the flame behind its panes.
const FLAME: LinearRgba = LinearRgba::rgb(3.0, 1.35, 0.33);

#[derive(Component)]
pub(super) struct Lantern;

pub(super) fn light(
    mut commands: Commands,
    timeline: Res<Timeline>,
    gathering: Option<Res<Gathering>>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    standing: Query<Entity, With<Lantern>>,
) {
    let Some(gathering) = gathering.filter(|g| g.is_changed()) else {
        return;
    };
    for entity in &standing {
        commands.entity(entity).despawn();
    }
    let (Some(circle), Some(mut meshes), Some(mut materials)) =
        (gathering.0.as_ref(), meshes, materials)
    else {
        return;
    };
    let sun = crate::sky::sun_direction(timeline.world().tick as f64);
    if sun.y > DUSK {
        return;
    }
    let ahead = Vec2::from(circle.ahead);
    let right = Vec2::new(ahead.y, -ahead.x);
    let far = stage::reaches_right(circle.middle, circle.ahead, &circle.stands);
    let at = Vec2::from(circle.middle) + right * (far + BEYOND_M) - ahead * NEARER_M;
    let foot = space::ground(timeline.valley(), at.to_array());
    let wood = materials.add(StandardMaterial {
        base_color: Color::srgb(0.16, 0.11, 0.07),
        perceptual_roughness: 0.9,
        ..default()
    });
    let pane = materials.add(StandardMaterial {
        base_color: Color::srgb(0.9, 0.7, 0.4),
        emissive: FLAME,
        ..default()
    });
    let lit = Vec2::from(circle.middle) + right * (LIGHT_ASIDE_M - INWARD_M) - ahead * NEARER_M;
    let inward = space::ground(timeline.valley(), lit.to_array()) - foot;
    let lantern = commands
        .spawn((
            Lantern,
            Transform::from_translation(foot),
            Visibility::default(),
        ))
        .id();
    let mut part = |size: Vec3, height: f32, material: &Handle<StandardMaterial>| {
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::from_size(size))),
            MeshMaterial3d(material.clone()),
            Transform::from_xyz(0.0, height, 0.0),
            NotShadowCaster,
            ChildOf(lantern),
        ));
    };
    part(Vec3::new(0.09, POST_M, 0.09), POST_M / 2.0, &wood);
    part(Vec3::new(0.18, 0.26, 0.18), POST_M + 0.13, &pane);
    part(Vec3::new(0.26, 0.05, 0.26), POST_M + 0.29, &wood);
    commands.spawn((
        PointLight {
            color: Color::srgb(1.0, 0.68, 0.38),
            intensity: LUMENS,
            range: RANGE_M,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(inward.x, LIGHT_M, inward.z),
        ChildOf(lantern),
    ));
}
