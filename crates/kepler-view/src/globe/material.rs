//! The three materials of the planet and how their pictures are handed to the
//! graphics card.

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use bevy::shader::{ShaderRef, load_shader_library};

use super::cube::{Key, render_f32};
use super::near::{self, NEAR_FROM};
use super::noise::VOLUME;
use crate::sky::Seen;

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct Ground {
    /// Shares of the four seasons.
    #[uniform(0)]
    pub season: Vec4,
    /// Across, up, level, and 1 if it is drawn as near.rs has it.
    #[uniform(0)]
    pub square: UVec4,
    /// A texel's size and the distances that read one half; see `near::Reading`.
    #[uniform(0)]
    pub reading: Vec4,
    #[uniform(0)]
    pub right: Vec4,
    #[uniform(0)]
    pub above: Vec4,
    /// The land of a village that stands.
    #[uniform(0)]
    pub village: Likeness,
    #[texture(1)]
    #[sampler(2)]
    pub albedo: Handle<Image>,
    #[texture(3)]
    pub leans: Handle<Image>,
    #[texture(4)]
    pub climate: Handle<Image>,
    #[texture(5, dimension = "cube")]
    #[sampler(6)]
    pub clouds: Handle<Image>,
    #[texture(7)]
    pub fields: Handle<Image>,
    #[texture(8)]
    pub traits: Handle<Image>,
    #[texture(9, dimension = "3d")]
    #[sampler(10)]
    pub waves: Handle<Image>,
    /// How that land looks from above, see `terrain::likeness`.
    #[texture(11)]
    pub likeness: Handle<Image>,
}

/// Where the likeness of a village's land lies: its middle, and east and north there.
/// The fourth of the middle is how much it counts.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct Likeness {
    pub middle: Vec4,
    pub east: Vec4,
    pub north: Vec4,
    /// Light and air of its picture, see `sky::Seen`; the fourth of the sun is how much
    /// of that picture is shown, of the sky the saturation, of the haze its density a
    /// metre.
    pub sun: Vec4,
    pub sky: Vec4,
    pub haze: Vec4,
    /// Metres over which the haze thins, metres of the square above the sea.
    pub grade: Vec4,
    /// Power, gain and lift of its grade.
    pub curve: Vec4,
}

impl Likeness {
    pub fn seen(&mut self, seen: &Seen, share: f32, square_m: f32) {
        self.sun = seen.sun.extend(share);
        self.sky = seen.sky.extend(seen.saturation);
        self.haze = seen.haze;
        self.grade = Vec4::new(seen.haze_height, square_m, 0.0, 0.0);
        self.curve = seen.curve.extend(0.0);
    }

    /// Whether somebody could see that one was drawn for the other.
    pub fn differs(&self, other: &Self) -> bool {
        let near = |a: Vec4, b: Vec4| {
            let (a, b) = (a.truncate(), b.truncate());
            (a - b).abs().max_element() <= 0.012 * a.abs().max_element()
        };
        let same = near(self.sun, other.sun) && near(self.sky, other.sky);
        let ends = |v: f32| v == 0.0 || v == 1.0;
        let share = |a: f32, b: f32| (a - b).abs() < 0.015 && (a == b || !ends(b));
        !(same
            && near(self.haze, other.haze)
            && share(self.sun.w, other.sun.w)
            && share(self.middle.w, other.middle.w)
            && self.middle.truncate() == other.middle.truncate())
    }
}

/// What the ground's shader is told of a square besides its pictures.
pub struct Told {
    pub square: UVec4,
    pub reading: Vec4,
    pub right: Vec4,
    pub above: Vec4,
}

pub fn told(key: Key) -> Told {
    let read = near::reading(key);
    let near = u32::from(key.level >= NEAR_FROM);
    let km = [read.texel_km, read.shore_km, read.river_km, 0.0];
    Told {
        square: UVec4::new(key.x, key.y, u32::from(key.level), near),
        reading: Vec4::from_array(km.map(|v| v as f32)),
        right: render_f32(read.right).extend(0.0),
        above: render_f32(read.up).extend(0.0),
    }
}

impl Material for Ground {
    fn vertex_shader() -> ShaderRef {
        "embedded://kepler_view/globe/ground.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://kepler_view/globe/ground.wesl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct Cloud {
    #[texture(0, dimension = "cube")]
    #[sampler(1)]
    pub clouds: Handle<Image>,
}

impl Material for Cloud {
    fn vertex_shader() -> ShaderRef {
        "embedded://kepler_view/globe/cloud.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://kepler_view/globe/cloud.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct Sky {}

impl Material for Sky {
    fn vertex_shader() -> ShaderRef {
        "embedded://kepler_view/globe/sky.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://kepler_view/globe/sky.wesl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // It is looked at from inside.
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

fn linear(mips: bool) -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: if mips {
            ImageFilterMode::Linear
        } else {
            ImageFilterMode::Nearest
        },
        anisotropy_clamp: if mips { 8 } else { 1 },
        ..default()
    })
}

/// One of a patch's pictures, its smaller copies behind it.
pub fn picture(data: Vec<u8>, side: usize, levels: u32, srgb: bool) -> Image {
    let format = if srgb {
        TextureFormat::Rgba8UnormSrgb
    } else {
        TextureFormat::Rgba8Unorm
    };
    let mut image = Image::default();
    image.texture_descriptor.size = Extent3d {
        width: side as u32,
        height: side as u32,
        depth_or_array_layers: 1,
    };
    image.texture_descriptor.format = format;
    image.texture_descriptor.mip_level_count = levels;
    image.data = Some(data);
    image.sampler = linear(true);
    image.asset_usage = RenderAssetUsages::RENDER_WORLD;
    image
}

/// The block of noise all the near ground is drawn with.
pub fn waves(data: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: VOLUME as u32,
            height: VOLUME as u32,
            depth_or_array_layers: VOLUME as u32,
        },
        TextureDimension::D3,
        data,
        TextureFormat::Rgba8Snorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

pub fn cloud_cube(data: Vec<u8>, size: usize) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: size as u32,
            height: size as u32,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rg8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    image.sampler = linear(false);
    image
}

pub struct GlobeMaterialsPlugin;

impl Plugin for GlobeMaterialsPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "air.wesl");
        load_shader_library!(app, "near.wesl");
        load_shader_library!(app, "tone.wesl");
        embedded_asset!(app, "ground.wesl");
        embedded_asset!(app, "cloud.wesl");
        embedded_asset!(app, "sky.wesl");
        app.add_plugins((
            MaterialPlugin::<Ground>::default(),
            MaterialPlugin::<Cloud>::default(),
            MaterialPlugin::<Sky>::default(),
        ));
    }
}
