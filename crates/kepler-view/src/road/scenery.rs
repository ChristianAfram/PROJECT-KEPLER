//! What a track has besides travellers: a signpost where it leaves the village,
//! and, beyond the map of worn ground, a strip of bare earth laid on the land
//! until it is lost in the distance.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use kepler_sim::Homeland;
use kepler_sim::valley::Valley;

use super::track::{self, Track};
use crate::bridge::Timeline;
use crate::moving::OfLand;
use crate::scans::{Land, Scans};
use crate::settlement::signpost;
use crate::space;
use crate::worn::SPAN_M;

/// The strip comes in over this much before the worn map ends, metres.
const BLEND_M: f32 = 70.0;
/// And is lost over this much at the far end.
const FADE_M: f32 = 500.0;
const PIECE_M: f32 = 8.0;
/// Across the track: how far from the middle, and how bare.
const RAILS: [(f32, f32); 5] = [
    (-2.1, 0.0),
    (-1.0, 0.95),
    (0.0, 0.55),
    (1.0, 0.95),
    (2.1, 0.0),
];
/// The house, counted from the best, at whose distance the signposts stand.
const EDGE_PLOT: usize = 36;

/// The material of the far strips, whitened or muddied with the season.
#[derive(Resource)]
pub(super) struct FarEarth {
    material: Handle<StandardMaterial>,
    land: Homeland,
    snow: Option<bool>,
}

/// Bare earth as the land's lanes show it, linear.
fn earth(land: Homeland) -> Vec3 {
    match land {
        Homeland::Valley => Vec3::new(0.105, 0.078, 0.050),
        Homeland::Desert => Vec3::new(0.30, 0.215, 0.130),
        Homeland::Woods => Vec3::new(0.080, 0.058, 0.038),
        Homeland::Snow => Vec3::new(0.085, 0.070, 0.052),
    }
}

/// The colour of a trodden trail in snow, as the ground's shader has its lanes.
const SLUSH: Vec3 = Vec3::new(0.30, 0.29, 0.29);

/// Grain, so that the strip is not one flat colour when flown over.
fn grain() -> Image {
    const SIDE: usize = 128;
    let speck = |x: usize, y: usize| {
        let h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
        let h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
        ((h ^ (h >> 12)) >> 24) as f32 / 255.0
    };
    let data = (0..SIDE * SIDE)
        .flat_map(|i| {
            let (x, y) = (i % SIDE, i / SIDE);
            let v = 0.55 * speck(x, y) + 0.45 * speck(x / 9, y / 9);
            let byte = (175.0 + 80.0 * v) as u8;
            [byte, byte, byte, 255]
        })
        .collect();
    let mut image = Image::new(
        Extent3d {
            width: SIDE as u32,
            height: SIDE as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// How far from the square along the nearer axis, as the worn map measures.
fn out(valley: &Valley, p: Vec2) -> f32 {
    (p - Vec2::from(valley.square)).abs().max_element()
}

/// The strip of one track beyond the worn map.
fn strip(valley: &Valley, track: &Track) -> Option<Mesh> {
    let edge = SPAN_M * 0.5;
    let pieces = (track.length() / PIECE_M) as usize;
    let first =
        (0..pieces).find(|i| out(valley, track.at(*i as f32 * PIECE_M).0) > edge - BLEND_M)?;
    let (mut at, mut normal, mut uv, mut colour, mut index) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for i in first..=pieces {
        let s = i as f32 * PIECE_M;
        let (p, dir) = track.at(s);
        let here = ((out(valley, p) - edge + BLEND_M) / BLEND_M).clamp(0.0, 1.0);
        let far = ((track.length() - s) / FADE_M).clamp(0.0, 1.0);
        for (off, bare) in RAILS {
            let q = p + dir.perp() * off;
            let lifted = space::ground(valley, q.to_array()) + Vec3::Y * 0.06;
            at.push(lifted.to_array());
            normal.push(Vec3::Y.to_array());
            uv.push([off / 4.0, s / 4.0]);
            colour.push([1.0, 1.0, 1.0, bare * here * far]);
        }
    }
    let wide = RAILS.len() as u32;
    for i in 0..(pieces - first) as u32 {
        for k in 0..wide - 1 {
            let a = i * wide + k;
            // Counter-clockwise seen from above.
            index.extend([a, a + wide + 1, a + 1, a, a + wide, a + wide + 1]);
        }
    }
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, at)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normal)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colour)
    .with_inserted_indices(Indices::U32(index));
    Some(mesh)
}

/// Where the signpost of a track stands, and the way its board points.
pub(super) fn post(valley: &Valley, track: &Track) -> (Vec2, Vec2) {
    let square = Vec2::from(valley.square);
    let edge = valley
        .homes
        .get(EDGE_PLOT)
        .map_or(150.0, |home| square.distance(Vec2::from(*home)) + 12.0);
    let steps = (track.length() / track::STEP_M) as usize;
    let s = (0..steps)
        .map(|i| i as f32 * track::STEP_M)
        .find(|s| track.at(*s).0.distance(square) >= edge)
        .unwrap_or(edge);
    let (p, dir) = track.at(s);
    // On the left, out of the way of who keeps to the right going out.
    (p + dir.perp() * (track::WIDTH_M * 0.5 + 0.8), dir)
}

pub(super) fn spawn(
    timeline: Res<Timeline>,
    scans: Option<Res<Scans>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut images: Option<ResMut<Assets<Image>>>,
) {
    // Without pictures, as in tests of who travels, there is nothing to lay.
    let (Some(scans), Some(materials), Some(images)) = (scans, &mut materials, &mut images) else {
        return;
    };
    let valley = timeline.valley();
    let of = OfLand::of(&timeline);
    let material = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(grain())),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 0.95,
        reflectance: 0.12,
        depth_bias: 40.0,
        ..default()
    });
    let post_mesh = meshes.add(signpost().mesh());
    for track in track::tracks(valley).iter() {
        if let Some(mesh) = strip(valley, track) {
            commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(material.clone()),
                NotShadowCaster,
                of,
            ));
        }
        let (at, dir) = post(valley, track);
        let turn = Quat::from_rotation_y(dir.y.atan2(dir.x));
        commands.spawn((
            Mesh3d(post_mesh.clone()),
            MeshMaterial3d(scans.built.clone()),
            Transform::from_translation(space::ground(valley, at.to_array())).with_rotation(turn),
            of,
        ));
    }
    commands.insert_resource(FarEarth {
        material,
        land: valley.homeland,
        snow: None,
    });
}

/// Brown in the green months, a grey trail when snow lies.
pub(super) fn follow_season(
    far: Option<ResMut<FarEarth>>,
    scans: Option<Res<Scans>>,
    lands: Option<Res<Assets<Land>>>,
    mut materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    let (Some(mut far), Some(scans), Some(lands), Some(materials)) =
        (far, scans, lands, &mut materials)
    else {
        return;
    };
    let snow = lands
        .get(&scans.land)
        .is_some_and(|land| land.extension.season.snow > 0.2);
    if far.snow == Some(snow) {
        return;
    }
    far.snow = Some(snow);
    let colour = if snow { SLUSH } else { earth(far.land) };
    if let Some(mut material) = materials.get_mut(&far.material) {
        material.base_color = Color::linear_rgb(colour.x * 1.35, colour.y * 1.35, colour.z * 1.35);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settlement::plan;

    #[test]
    fn road_signposts_stand_at_the_edge_of_the_village_and_strips_take_over_the_map() {
        for land in Homeland::ALL {
            let valley = Valley::generate_in(land, 7);
            for track in track::tracks(&valley).iter() {
                let (at, _) = post(&valley, track);
                let square = Vec2::from(valley.square);
                let from_square = at.distance(square);
                assert!(
                    (60.0..600.0).contains(&from_square),
                    "{land}: {from_square}"
                );
                for home in &valley.homes {
                    assert!(plan::distance(at.to_array(), *home) > 5.0, "{land}");
                }
                let mesh = strip(&valley, track).expect("every track outruns the worn map");
                let at = mesh
                    .attribute(Mesh::ATTRIBUTE_POSITION)
                    .and_then(|a| a.as_float3())
                    .expect("positions");
                let index: Vec<usize> = mesh.indices().expect("indices").iter().collect();
                // Seen from above, or it is culled and there is no track.
                for t in index.chunks(3) {
                    let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(at[i]));
                    assert!((b - a).cross(c - a).y > 0.0, "{land} to {}", track.to);
                }
            }
        }
    }
}
