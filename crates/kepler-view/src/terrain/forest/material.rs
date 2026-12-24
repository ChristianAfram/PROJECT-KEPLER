//! The one material of everything that grows here, and its look through the year.

use bevy::asset::embedded_asset;
use bevy::image::{
    ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor,
};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

const SHADER: &str = "embedded://kepler_view/terrain/forest/leaves.wesl";
/// How much of the light on a leaf comes through it.
const TRANSMISSION: f32 = 0.32;

/// What the calendar and the weather do to the plants.
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct Foliage {
    /// Multiplies the leaves of broadleaves: the green of the month.
    pub tint: Vec4,
    /// 0 is green, 1 every tree has turned.
    pub autumn: f32,
    /// Share of broadleaf crowns without leaves.
    pub bare: f32,
    /// Share of fruit tree crowns in flower.
    pub blossom: f32,
    /// Snow lying, 0..=1.
    pub snow: f32,
    /// Metres from the eye at which far pictures begin to show.
    pub pictures_from: f32,
}

/// The look of a month, without snow.
pub fn season(month: u8) -> Foliage {
    let (tint, autumn, bare, blossom) = match month {
        3 => ((1.3, 1.25, 1.0), 0.0, 0.93, 0.0),
        4 => ((1.55, 1.45, 0.85), 0.0, 0.3, 0.75),
        5 => ((1.3, 1.3, 0.85), 0.0, 0.0, 0.3),
        6 => ((1.08, 1.1, 0.95), 0.0, 0.0, 0.0),
        7 | 8 => ((0.95, 0.98, 1.0), 0.0, 0.0, 0.0),
        9 => ((1.05, 0.95, 0.9), 0.3, 0.0, 0.0),
        10 => ((1.0, 0.9, 0.85), 0.85, 0.12, 0.0),
        11 => ((1.0, 0.85, 0.8), 1.0, 0.72, 0.0),
        _ => ((1.0, 0.9, 0.9), 1.0, 1.0, 0.0),
    };
    Foliage {
        tint: Vec3::from(tint).extend(1.0),
        autumn,
        bare,
        blossom,
        snow: 0.0,
        // Set from the land's levels of detail before anything is shown.
        pictures_from: 875.0,
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct Leaves {
    #[uniform(100)]
    pub season: Foliage,
    #[texture(101, dimension = "2d_array")]
    #[sampler(102)]
    pub scans: Handle<Image>,
    #[texture(103, dimension = "2d_array")]
    #[sampler(104)]
    pub pictures: Handle<Image>,
}

impl MaterialExtension for Leaves {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn prepass_fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

pub type Greenery = ExtendedMaterial<StandardMaterial, Leaves>;

/// The leaf scans of a land, packed by `scripts/foliage.py`.
pub fn load_scans(server: &AssetServer, path: &'static str) -> Handle<Image> {
    server
        .load_builder()
        .with_settings(|settings: &mut ImageLoaderSettings| {
            settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                mag_filter: ImageFilterMode::Linear,
                min_filter: ImageFilterMode::Linear,
                mipmap_filter: ImageFilterMode::Linear,
                anisotropy_clamp: 4,
                ..default()
            });
        })
        .load(path)
}

pub fn material(scans: Handle<Image>, pictures: Handle<Image>) -> Greenery {
    Greenery {
        base: StandardMaterial {
            reflectance: 0.2,
            alpha_mode: AlphaMode::Mask(0.5),
            double_sided: true,
            cull_mode: None,
            diffuse_transmission: TRANSMISSION,
            ..default()
        },
        extension: Leaves {
            season: season(6),
            scans,
            pictures,
        },
    }
}

pub(super) fn plugin(app: &mut App) {
    embedded_asset!(app, "leaves.wesl");
    app.add_plugins(MaterialPlugin::<Greenery>::default());
}
