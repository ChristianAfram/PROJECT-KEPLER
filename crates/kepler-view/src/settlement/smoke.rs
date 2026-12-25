//! Smoke: soft wisps that rise, lean with the wind, spread and thin. Which
//! chimneys smoke is the sim's matter, see [`Smoking`]. The kept fires of a
//! shrine send up a thinner thread of their own, which by night takes its
//! colour from the fire below and not from the lamps about it.

use bevy::asset::RenderAssetUsages;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};

use super::dark;
use super::mesh::{hash, noise};
use super::shrines::Fume;
use crate::bridge::Timeline;
use crate::camera::MainCamera;

const PER_CHIMNEY: usize = 11;
const MAX_WISPS: usize = 440;
/// Seconds a wisp takes to rise and thin away.
const LIFE_S: f32 = 9.0;
const RISE_M: f32 = 6.5;
/// How far the wind carries a wisp in its life, metres east and north.
const WIND: Vec3 = Vec3::new(6.5, 0.0, -2.2);
/// Opacity at each age; the wisp takes the material of its age.
const FADE: [f32; 6] = [0.30, 0.46, 0.36, 0.25, 0.15, 0.06];
const PUFF_PX: usize = 64;

/// A god has two shrines, and each may send up one thread.
const MAX_THREADS: usize = 4;
const PER_THREAD: usize = 26;
const THREAD_LIFE_S: f32 = 7.0;
const THREAD_RISE_M: f32 = 5.0;
/// Colour and cover by age. By night the foot is warm from the fire and the
/// rest goes out into the dark.
const BY_NIGHT: [[f32; 4]; 6] = [
    [0.80, 0.40, 0.18, 0.16],
    [0.55, 0.30, 0.19, 0.18],
    [0.30, 0.22, 0.19, 0.15],
    [0.18, 0.17, 0.18, 0.11],
    [0.14, 0.14, 0.16, 0.07],
    [0.12, 0.12, 0.14, 0.03],
];
const BY_DAY: [[f32; 4]; 6] = [
    [0.50, 0.49, 0.48, 0.20],
    [0.58, 0.58, 0.58, 0.26],
    [0.66, 0.66, 0.67, 0.21],
    [0.70, 0.70, 0.72, 0.15],
    [0.72, 0.72, 0.74, 0.09],
    [0.74, 0.74, 0.76, 0.04],
];

/// Chimney tops that smoke right now, in render space.
#[derive(Resource, Default)]
pub struct Smoking(pub Vec<Vec3>);

#[derive(Component)]
pub struct Wisp(usize);

/// A wisp of a shrine's fire.
#[derive(Component)]
pub struct Strand(usize);

/// By day and by night, each by age.
#[derive(Resource)]
pub struct Threads([Vec<Handle<StandardMaterial>>; 2]);

/// Bevy 0.20.1 lights see-through things by the normals of what is behind them
/// once a normal prepass runs, and nothing sound is there behind smoke: it came
/// out black. This keeps the smoke's own normals.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug, Default)]
pub struct Airy {}

pub type Smoke = ExtendedMaterial<StandardMaterial, Airy>;

impl MaterialExtension for Airy {
    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(fragment) = &mut descriptor.fragment {
            fragment
                .shader_defs
                .retain(|def| *def != "LOAD_PREPASS_NORMALS".into());
        }
        Ok(())
    }
}

pub fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<Smoke>::default());
}

#[derive(Resource)]
pub struct Ages(Vec<Handle<Smoke>>);

/// Four ragged soft puffs, two by two, in the alpha of a white picture.
pub fn puffs() -> Image {
    let side = PUFF_PX * 2;
    let data = (0..side * side)
        .flat_map(|i| {
            let (x, y) = (i % side, i / side);
            let kind = (x / PUFF_PX + 2 * (y / PUFF_PX)) as f32;
            let p = Vec2::new((x % PUFF_PX) as f32, (y % PUFF_PX) as f32) / PUFF_PX as f32 * 2.0
                - Vec2::ONE;
            let n = |scale: f32| noise(p.x * scale + kind * 17.0, p.y * scale + kind * 5.0);
            let billow = 0.55 * n(2.2) + 0.3 * n(4.7) + 0.15 * n(9.5);
            let edge = (1.0 - p.length() + 0.35 * billow).clamp(0.0, 1.0);
            let soft = edge * edge * (3.0 - 2.0 * edge);
            let alpha = soft * (0.75 + 0.45 * n(3.4)) * (1.0 - p.length()).clamp(0.0, 0.5) * 2.0;
            [255, 255, 255, (alpha.clamp(0.0, 1.0) * 255.0) as u8]
        })
        .collect();
    Image::new(
        Extent3d {
            width: side as u32,
            height: side as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// A unit square that shows one quarter of the picture.
pub fn card(kind: usize) -> Mesh {
    let cell = Vec2::new((kind % 2) as f32, (kind / 2) as f32) * 0.5;
    let mut mesh = Mesh::from(Rectangle::new(1.0, 1.0));
    let uv: Vec<[f32; 2]> = [[1.0, 0.0], [0.0, 0.0], [0.0, 1.0], [1.0, 1.0]]
        .iter()
        .map(|uv| (cell + Vec2::from(*uv) * 0.5).to_array())
        .collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    // Lit from above whichever way the card is turned.
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.8, 0.6]; 4]);
    mesh
}

pub fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<Smoke>>,
    mut plain: ResMut<Assets<StandardMaterial>>,
) {
    let picture = images.add(puffs());
    let ages = FADE.map(|alpha| {
        let base = StandardMaterial {
            base_color: Color::srgba(0.80, 0.80, 0.82, alpha),
            base_color_texture: Some(picture.clone()),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            double_sided: true,
            cull_mode: None,
            ..default()
        };
        materials.add(Smoke {
            base,
            extension: Airy {},
        })
    });
    let cards = [0, 1, 2, 3].map(|k| meshes.add(card(k)));
    for i in 0..MAX_WISPS {
        commands.spawn((
            Wisp(i),
            Mesh3d(cards[(i * 7 + i / 3) % 4].clone()),
            MeshMaterial3d(ages[0].clone()),
            NotShadowCaster,
            NotShadowReceiver,
            Visibility::Hidden,
        ));
    }
    commands.insert_resource(Ages(ages.to_vec()));
    let threads = [BY_DAY, BY_NIGHT].map(|colours| {
        let each = colours.map(|[r, g, b, a]| {
            plain.add(StandardMaterial {
                base_color: Color::srgba(r, g, b, a),
                base_color_texture: Some(picture.clone()),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        });
        each.to_vec()
    });
    for i in 0..MAX_THREADS * PER_THREAD {
        commands.spawn((
            Strand(i),
            Mesh3d(cards[(i * 7 + i / 3) % 4].clone()),
            MeshMaterial3d(threads[0][0].clone()),
            NotShadowCaster,
            NotShadowReceiver,
            Visibility::Hidden,
        ));
    }
    commands.insert_resource(Threads(threads));
}

/// Where a wisp is in its life: offset from the chimney top and width.
fn course(age: f32, own: f32, t: f32) -> (Vec3, f32) {
    // Slow out of the pot, then taken by the wind.
    let carried = WIND * age * (0.35 + 0.65 * age);
    let gust = Vec3::new(
        noise(t * 0.7 + own * 9.0, age * 3.0),
        0.5 * noise(age * 4.0, t * 0.6 + own * 5.0),
        noise(t * 0.5 - own * 7.0, age * 2.5),
    ) * (1.6 * age);
    let up = Vec3::Y * RISE_M * age.powf(0.8);
    (carried + up + gust, 0.45 + 3.1 * age * (0.8 + 0.4 * own))
}

pub fn drift(
    time: Res<Time>,
    smoking: Res<Smoking>,
    ages: Res<Ages>,
    camera: Single<&Transform, (With<MainCamera>, Without<Wisp>)>,
    mut wisps: Query<(
        &Wisp,
        &mut Transform,
        &mut Visibility,
        &mut MeshMaterial3d<Smoke>,
    )>,
) {
    let t = time.elapsed_secs();
    for (wisp, mut at, mut visible, mut material) in &mut wisps {
        let chimney = wisp.0 / PER_CHIMNEY;
        let Some(&top) = smoking.0.get(chimney) else {
            visible.set_if_neq(Visibility::Hidden);
            continue;
        };
        visible.set_if_neq(Visibility::Inherited);
        let step = (wisp.0 % PER_CHIMNEY) as f32 / PER_CHIMNEY as f32;
        let age = (t / LIFE_S + step + chimney as f32 * 0.37).fract();
        let own = hash(wisp.0 as i32, 3);
        let (offset, width) = course(age, own, t);
        at.translation = top + offset;
        let turn = own * std::f32::consts::TAU + (own - 0.5) * age * 2.0;
        at.rotation = camera.rotation * Quat::from_rotation_z(turn);
        at.scale = Vec3::new(width * 1.2, width * 0.85, 1.0);
        let wanted = &ages.0[((age * FADE.len() as f32) as usize).min(FADE.len() - 1)];
        if material.0 != *wanted {
            material.0 = wanted.clone();
        }
    }
}

/// Where a wisp of a thread is: offset from the fire, and width.
fn strand(age: f32, own: f32, t: f32) -> (Vec3, f32) {
    let sway = Vec3::new(
        noise(t * 0.5 + own * 2.0, age * 4.0),
        0.0,
        noise(age * 4.0, t * 0.45 + own * 3.0),
    ) * (0.9 * age);
    let lean = WIND * (0.35 * age * age);
    let up = Vec3::Y * (THREAD_RISE_M * age.powf(0.85));
    (up + lean + sway, 0.2 + 0.95 * age * (0.85 + 0.3 * own))
}

pub fn rise(
    time: Res<Time>,
    timeline: Res<Timeline>,
    threads: Res<Threads>,
    fumes: Query<&Fume>,
    camera: Single<&Transform, (With<MainCamera>, Without<Strand>)>,
    mut strands: Query<(
        &Strand,
        &mut Transform,
        &mut Visibility,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let t = time.elapsed_secs();
    let fires: Vec<Vec3> = fumes.iter().map(|fume| fume.0).collect();
    let by_age = &threads.0[usize::from(dark(timeline.date()))];
    for (wisp, mut at, mut visible, mut material) in &mut strands {
        let thread = wisp.0 / PER_THREAD;
        let Some(&foot) = fires.get(thread) else {
            visible.set_if_neq(Visibility::Hidden);
            continue;
        };
        visible.set_if_neq(Visibility::Inherited);
        let step = (wisp.0 % PER_THREAD) as f32 / PER_THREAD as f32;
        let age = (t / THREAD_LIFE_S + step + thread as f32 * 0.29).fract();
        let own = hash(wisp.0 as i32, 11);
        let (offset, width) = strand(age, own, t);
        at.translation = foot + offset;
        at.rotation = camera.rotation * Quat::from_rotation_z((own - 0.5) * 1.2);
        at.scale = Vec3::new(width, width * 1.8, 1.0);
        let wanted = &by_age[((age * by_age.len() as f32) as usize).min(by_age.len() - 1)];
        if material.0 != *wanted {
            material.0 = wanted.clone();
        }
    }
}
