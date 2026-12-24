//! The farthest level of detail: each plant seen once from a little above, drawn
//! here in software into one small picture per variant and season state, and
//! shown on a card that faces the camera. A picture holds no colours, only
//! (light, share of leaves, unused, coverage); `leaves.wesl` colours it like the
//! tree it stands for.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};

use super::tree::{self, BROADLEAF, EVERGREEN, FRUIT, Skeleton, VARIANTS, Variant, Wood, layer};

/// Texels per side of a picture, and samples per texel along each side.
const SIZE: usize = 128;
const SAMPLES: usize = 2;
/// The height from which the pictures are taken, radians above the horizon.
const ELEVATION: f32 = 0.45;
/// Share of a card that its leaves cover, in leaf and bare.
const COVER: f32 = 0.62;
const COVER_BARE: f32 = 0.22;
/// Coverage kept by the card on screen, as in the shader.
const CUTOFF: f32 = 0.4;

/// The quad of one variant: where its middle is and how far it reaches.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub middle: f32,
    pub radius: f32,
}

/// Which pair of layers (in leaf, bare) belongs to a variant; none for stumps.
pub fn layer_of(variant: Variant) -> Option<u8> {
    let stump = matches!(variant, Variant::StumpA | Variant::StumpB);
    (!stump).then(|| 2 * variant as u8)
}

fn pictured() -> impl Iterator<Item = Variant> {
    VARIANTS.into_iter().filter(|&v| layer_of(v).is_some())
}

/// Camera-plane coordinates in -1..1 and nearness of a point.
fn project(p: Vec3, frame: Frame) -> Vec3 {
    let (s, c) = ELEVATION.sin_cos();
    let q = p - Vec3::Y * frame.middle;
    let up = q.dot(Vec3::new(0.0, c, -s));
    let near = q.dot(Vec3::new(0.0, s, c));
    Vec3::new(q.x / frame.radius, up / frame.radius, near)
}

fn frame_of(mesh: &Wood) -> Frame {
    let top = mesh.positions.iter().map(|p| p[1]).fold(0.5, f32::max);
    let mut frame = Frame {
        middle: top * 0.5,
        radius: 1.0,
    };
    frame.radius = mesh
        .positions
        .iter()
        .map(|&p| project(Vec3::from(p), frame).truncate().abs().max_element())
        .fold(1.0, f32::max)
        * 1.02;
    frame
}

/// Whether the ragged leaves of a card cover this point of it.
fn speckle(uv: Vec2, card: f32, cover: f32) -> bool {
    let from_middle = (uv - 0.5).length() * 2.0;
    let cell = (uv * 9.0).as_ivec2();
    let n = super::super::hash(cell.x, cell.y, (card * 8_191.0) as u32);
    n < cover * (1.35 - from_middle * from_middle).clamp(0.0, 1.0)
}

struct Canvas {
    depth: Vec<f32>,
    /// Light and leafness of what is nearest, if anything.
    texel: Vec<Option<(f32, f32)>>,
}

const WIDE: usize = SIZE * SAMPLES;

impl Canvas {
    fn triangle(&mut self, mesh: &Wood, tri: [usize; 3], frame: Frame, bare: bool) {
        let p = tri.map(|i| {
            let q = project(Vec3::from(mesh.positions[i]), frame);
            let at = Vec2::new(q.x + 1.0, 1.0 - q.y) * 0.5 * WIDE as f32;
            (at, q.z)
        });
        let area = (p[1].0 - p[0].0).perp_dot(p[2].0 - p[0].0);
        if area.abs() < 1e-3 {
            return;
        }
        let low = p[0].0.min(p[1].0).min(p[2].0).max(Vec2::ZERO).as_uvec2();
        let high = p[0].0.max(p[1].0).max(p[2].0).ceil().max(Vec2::ZERO);
        let high = high.as_uvec2().min(UVec2::splat(WIDE as u32));
        let data = mesh.data[tri[0]];
        let leaf = data[0] as u8 != layer::BARK;
        let card = data[1].fract();
        let evergreen = data[1].floor() == EVERGREEN;
        let cover = if bare && !evergreen {
            COVER_BARE
        } else {
            COVER
        };
        for y in low.y..high.y {
            for x in low.x..high.x {
                let at = Vec2::new(x as f32, y as f32) + 0.5;
                let w1 = (at - p[0].0).perp_dot(p[2].0 - p[0].0) / area;
                let w2 = (p[1].0 - p[0].0).perp_dot(at - p[0].0) / area;
                let w = [1.0 - w1 - w2, w1, w2];
                if w.iter().any(|&w| w < 0.0) {
                    continue;
                }
                let depth: f32 = (0..3).map(|k| w[k] * p[k].1).sum();
                let i = y as usize * WIDE + x as usize;
                if depth <= self.depth[i] {
                    continue;
                }
                let uv: Vec2 = (0..3).map(|k| Vec2::from(mesh.uv[tri[k]]) * w[k]).sum();
                if leaf && !speckle(uv, card, cover) {
                    continue;
                }
                let up: f32 = (0..3).map(|k| w[k] * mesh.normals[tri[k]][1]).sum();
                let light = if leaf {
                    mesh.colours[tri[0]][0]
                } else {
                    mesh.colours[tri[0]][0].min(1.0) * 0.8
                };
                let light = light * (0.78 + 0.22 * up.clamp(-1.0, 1.0));
                self.depth[i] = depth;
                self.texel[i] = Some((light, if leaf { 1.0 } else { 0.0 }));
            }
        }
    }

    /// Average the samples into texels of (light, leafness, coverage).
    fn shrink(&self) -> Vec<Vec4> {
        (0..SIZE * SIZE)
            .map(|i| {
                let (x, y) = (i % SIZE * SAMPLES, i / SIZE * SAMPLES);
                let mut sum = Vec3::ZERO;
                for (dx, dy) in (0..SAMPLES).flat_map(|d| (0..SAMPLES).map(move |e| (d, e))) {
                    if let Some((light, leaf)) = self.texel[(y + dy) * WIDE + x + dx] {
                        sum += Vec3::new(light, leaf, 1.0);
                    }
                }
                let n = sum.z.max(1.0);
                Vec4::new(
                    sum.x / n,
                    sum.y / n,
                    0.0,
                    sum.z / (SAMPLES * SAMPLES) as f32,
                )
            })
            .collect()
    }
}

fn picture(mesh: &Wood, frame: Frame, bare: bool) -> Vec<Vec4> {
    let mut canvas = Canvas {
        depth: vec![f32::MIN; WIDE * WIDE],
        texel: vec![None; WIDE * WIDE],
    };
    for tri in mesh.indices.as_chunks::<3>().0 {
        let tri = tri.map(|i| i as usize);
        canvas.triangle(mesh, tri, frame, bare);
    }
    canvas.shrink()
}

fn covered(level: &[Vec4], scale: f32) -> f32 {
    let n = level.iter().filter(|t| t.w * scale >= CUTOFF).count();
    n as f32 / level.len() as f32
}

/// Append all mip levels of a picture, each as covered as the first.
fn append_mips(out: &mut Vec<u8>, mut level: Vec<Vec4>) {
    let cover = covered(&level, 1.0);
    let mut size = SIZE;
    loop {
        let (mut lo, mut hi) = (0.2f32, 6.0f32);
        if size < SIZE {
            for _ in 0..16 {
                let mid = 0.5 * (lo + hi);
                if covered(&level, mid) > cover {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
        } else {
            lo = 1.0;
        }
        for t in &level {
            let t = Vec4::new(t.x, t.y, t.z, t.w * lo).clamp(Vec4::ZERO, Vec4::ONE);
            out.extend(t.to_array().map(|c| (c * 255.0 + 0.5) as u8));
        }
        if size == 1 {
            return;
        }
        size /= 2;
        level = (0..size * size)
            .map(|i| {
                let (x, y) = (i % size * 2, i / size * 2);
                let four = [(0, 0), (1, 0), (0, 1), (1, 1)]
                    .map(|(dx, dy)| level[(y + dy) * size * 2 + x + dx]);
                // Colours are weighted by coverage, so empty texels do not darken.
                let cover: f32 = four.iter().map(|t| t.w).sum();
                let sum: Vec4 = four.iter().map(|&t| t * t.w.max(1e-4)).sum();
                let weight: f32 = four.iter().map(|t| t.w.max(1e-4)).sum();
                (sum / weight).with_w(cover / 4.0)
            })
            .collect();
    }
}

/// The picture array and the quad of every variant, indexed like `VARIANTS`.
pub fn bake(skeletons: &[Skeleton]) -> (Image, Vec<Frame>) {
    let mut data = Vec::new();
    let mut frames = vec![
        Frame {
            middle: 0.0,
            radius: 1.0
        };
        VARIANTS.len()
    ];
    let mut layers = 0;
    for variant in pictured() {
        let skeleton = &skeletons[variant as usize];
        debug_assert!([BROADLEAF, EVERGREEN, FRUIT].contains(&skeleton.kind));
        let mesh = tree::mesh(skeleton, 0);
        let frame = frame_of(&mesh);
        frames[variant as usize] = frame;
        for bare in [false, true] {
            append_mips(&mut data, picture(&mesh, frame, bare));
            layers += 1;
        }
    }
    let mut image = Image::default();
    image.texture_descriptor.size = Extent3d {
        width: SIZE as u32,
        height: SIZE as u32,
        depth_or_array_layers: layers,
    };
    image.texture_descriptor.dimension = TextureDimension::D2;
    image.texture_descriptor.format = TextureFormat::Rgba8Unorm;
    image.texture_descriptor.mip_level_count = SIZE.ilog2() + 1;
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::D2Array),
        ..default()
    });
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image.asset_usage = RenderAssetUsages::RENDER_WORLD;
    image.data = Some(data);
    (image, frames)
}

/// Add the card of one plant to a mesh of many. All four corners are at its
/// middle, `root` being where it stands; the shader spreads them by half the
/// side, which goes with the colour. Returns that half, if the plant has a picture.
pub fn picture_at(
    out: &mut Wood,
    skeleton: &Skeleton,
    variant: Variant,
    frame: Frame,
    root: Vec3,
    scale: Vec3,
) -> Option<f32> {
    let pair = layer_of(variant)?;
    let kind = if skeleton.kind == EVERGREEN { 4.0 } else { 3.0 };
    let half = frame.radius * scale.x;
    let first = out.positions.len() as u32;
    for (u, v) in [(0.0f32, 0.0f32), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        out.positions
            .push((root + Vec3::Y * frame.middle * scale.y).to_array());
        out.normals.push([0.0, 1.0, 0.0]);
        out.uv.push([u, v]);
        out.data.push([f32::from(pair), kind]);
        out.colours.push([
            half,
            f32::from(skeleton.species as u8),
            skeleton.retain,
            0.0,
        ]);
    }
    out.indices
        .extend([0, 2, 3, 0, 3, 1].map(|corner| first + corner));
    Some(half)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_keep_their_cover_down_the_mips() {
        let skeletons: Vec<_> = VARIANTS.into_iter().map(tree::grow).collect();
        let (image, frames) = bake(&skeletons);
        assert_eq!(image.texture_descriptor.size.depth_or_array_layers, 32);
        assert!(frames[Variant::OakA as usize].radius > 5.0);
        let data = image.data.unwrap();
        let share = |texels: &[u8]| {
            let n = texels.chunks(4).filter(|t| t[3] >= 102).count();
            n as f32 / (texels.len() / 4) as f32
        };
        let (top, second) = (SIZE * SIZE * 4, SIZE * SIZE);
        let third = second / 4;
        let base = share(&data[..top]);
        let small = share(&data[top + second..top + second + third]);
        assert!(base > 0.2 && (small - base).abs() < 0.08, "{base} {small}");
    }
}
