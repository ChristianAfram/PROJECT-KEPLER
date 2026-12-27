//! Scanned materials: photographed surfaces with their relief, packed in texture
//! arrays by `scripts/textures.py`, and the two materials that show them.
//!
//! - [`Land`] blends the ground scans by what the valley is made of at a point.
//!   Weights come with the vertices, see [`land_weights`]; season, dryness and
//!   snow are one uniform, so a change of weather costs nothing.
//! - [`Built`] shows one scan of the building set per face. Its meshes need uv in
//!   metres (u along, v up the surface), and [`face`] as the second uv: the
//!   layer and metres per repeat. The vertex colour multiplies the scan.
//!
//! Neither needs tangents.
//!
//! What differs between the homelands is one table, [`biome::Biome`].

use std::path::PathBuf;

use bevy::asset::{AssetPlugin, LoadState, embedded_asset};
use bevy::image::{
    ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor,
};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::render::renderer::RenderAdapterInfo;
use bevy::shader::{ShaderRef, load_shader_library};

use crate::bridge::Timeline;
use crate::moving::{ArriveSet, on_arrival};
use crate::worn::Worn;

pub mod biome;

use biome::{Biome, Ground};

/// Layers of the building set, in the order of `scripts/textures.py`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Scan {
    Clay,
    BrokenPlaster,
    OldStone,
    DryStone,
    Planks,
    StuddedWood,
    Reed,
    Thatch,
    Shingles,
    Tiles,
    Bark,
    Chips,
    Turf,
    Mud,
}

/// The second uv of a [`Built`] vertex.
pub fn face(scan: Scan, metres_per_repeat: f32) -> [f32; 2] {
    [f32::from(scan as u8), metres_per_repeat]
}

/// The vertex colour of [`Land`], each 0..=1: forest floor, rock, damp river
/// gravel, and how well snow lies.
pub fn land_weights(forest: f32, rock: f32, damp: f32, snow_lies: f32) -> [f32; 4] {
    [forest, rock, damp, snow_lies]
}

#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct Season {
    /// Multiplies grass: the green of the month.
    pub tint: Vec3,
    /// 0 is moist, 1 parched.
    pub dry: f32,
    /// Snow cover, 0..=1.
    pub snow: f32,
    /// Rain on every surface, 0..=1.
    pub wet: f32,
    /// 1 at the lowest quality, where the ground goes without its finer shapes.
    pub plain: f32,
    /// How bare the broadleaves of the far woods stand.
    pub leafless: f32,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct LandScans {
    #[uniform(100)]
    pub season: Season,
    #[texture(101, dimension = "2d_array")]
    #[sampler(102)]
    colour: Handle<Image>,
    #[texture(103, dimension = "2d_array")]
    normal: Handle<Image>,
    #[texture(104, dimension = "2d_array")]
    arm: Handle<Image>,
    /// See [`crate::worn`].
    #[texture(105)]
    #[sampler(106)]
    worn: Handle<Image>,
    #[uniform(107)]
    ground: Ground,
    /// The land's own scans; the ground set again where it has none.
    #[texture(108, dimension = "2d_array")]
    own_colour: Handle<Image>,
    #[texture(109, dimension = "2d_array")]
    own_normal: Handle<Image>,
    #[texture(110, dimension = "2d_array")]
    own_arm: Handle<Image>,
    /// What stands on the ground, see [`crate::settlement::contact`].
    #[texture(111)]
    contact: Handle<Image>,
}

impl MaterialExtension for LandScans {
    fn fragment_shader() -> ShaderRef {
        "embedded://kepler_view/scans/land.wesl".into()
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct BuiltScans {
    #[uniform(100)]
    pub season: Season,
    #[texture(101, dimension = "2d_array")]
    #[sampler(102)]
    colour: Handle<Image>,
    #[texture(103, dimension = "2d_array")]
    normal: Handle<Image>,
    #[texture(104, dimension = "2d_array")]
    arm: Handle<Image>,
}

impl MaterialExtension for BuiltScans {
    fn fragment_shader() -> ShaderRef {
        "embedded://kepler_view/scans/built.wesl".into()
    }
}

pub type Land = ExtendedMaterial<StandardMaterial, LandScans>;
pub type Built = ExtendedMaterial<StandardMaterial, BuiltScans>;

/// The one material of each kind of the shown land, ready before any `Startup`
/// system.
#[derive(Resource)]
pub struct Scans {
    pub land: Handle<Land>,
    pub built: Handle<Built>,
    images: Vec<Handle<Image>>,
}

impl Scans {
    /// Have a picture wait until this image has loaded.
    pub fn await_image(&mut self, image: &Handle<Image>) {
        self.images.push(image.clone());
    }

    /// Whether everything is loaded, or the first failure.
    pub fn loaded(&self, server: &AssetServer) -> Result<bool, String> {
        let mut all = true;
        for image in &self.images {
            match server.load_state(image) {
                LoadState::Loaded => {}
                LoadState::Failed(why) => return Err(why.to_string()),
                LoadState::NotLoaded | LoadState::Loading => all = false,
            }
        }
        Ok(all)
    }
}

fn load(
    server: Res<AssetServer>,
    worn: Res<Worn>,
    timeline: Option<Res<Timeline>>,
    adapter: Option<Res<RenderAdapterInfo>>,
    mut commands: Commands,
    mut lands: ResMut<Assets<Land>>,
    mut builts: ResMut<Assets<Built>>,
) {
    // Sharp ground at flat angles costs a graphics card next to nothing, but half
    // the frame where the processor draws. Bevy does not export the type to compare.
    let software = adapter.is_some_and(|a| format!("{:?}", a.device_type) == "Cpu");
    let anisotropy = if software { 1 } else { 8 };
    let mut images = Vec::new();
    let mut array = |name: &str| -> Handle<Image> {
        let is_srgb = is_colour(name);
        let image = server
            .load_builder()
            .with_settings(move |settings: &mut ImageLoaderSettings| {
                settings.is_srgb = is_srgb;
                settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                    address_mode_u: ImageAddressMode::Repeat,
                    address_mode_v: ImageAddressMode::Repeat,
                    mag_filter: ImageFilterMode::Linear,
                    min_filter: ImageFilterMode::Linear,
                    mipmap_filter: ImageFilterMode::Linear,
                    anisotropy_clamp: anisotropy,
                    ..default()
                });
            })
            .load(format!("textures/{name}.ktx2"));
        images.push(image.clone());
        image
    };
    let season = Season {
        tint: Vec3::ONE,
        ..default()
    };
    let base = StandardMaterial {
        reflectance: 0.35,
        ..default()
    };
    let biome = Biome::of(timeline.map_or_else(Default::default, |t| t.world().homeland));
    let ground = [
        array("ground_colour"),
        array("ground_normal"),
        array("ground_arm"),
    ];
    let own = match biome.own {
        Some(name) => ["colour", "normal", "arm"].map(|map| array(&format!("{name}_{map}"))),
        None => ground.clone(),
    };
    let [colour, normal, arm] = ground;
    let [own_colour, own_normal, own_arm] = own;
    let land = lands.add(Land {
        base: base.clone(),
        extension: LandScans {
            season,
            colour,
            normal,
            arm,
            worn: worn.image.clone(),
            ground: biome.ground(),
            own_colour,
            own_normal,
            own_arm,
            contact: worn.contact.clone(),
        },
    });
    let built = builts.add(Built {
        base,
        extension: BuiltScans {
            season,
            colour: array("building_colour"),
            normal: array("building_normal"),
            arm: array("building_arm"),
        },
    });
    commands.insert_resource(Scans {
        land,
        built,
        images,
    });
}

/// Whether a scan holds colours. The others hold numbers: read as colours, level
/// ground would lean to one side and every hollow be too dark.
pub fn is_colour(name: &str) -> bool {
    name.ends_with("_colour")
}

/// Where the scans are: next to the program when it was shipped, or in the
/// source tree it was built from.
pub fn asset_plugin() -> AssetPlugin {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("assets")))
        .filter(|dir| dir.is_dir());
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
    AssetPlugin {
        file_path: beside.unwrap_or(source).to_string_lossy().into_owned(),
        ..default()
    }
}

pub struct ScansPlugin;

impl Plugin for ScansPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "meadow.wesl");
        embedded_asset!(app, "land.wesl");
        embedded_asset!(app, "built.wesl");
        app.add_plugins((
            MaterialPlugin::<Land>::default(),
            MaterialPlugin::<Built>::default(),
        ));
        on_arrival(
            app,
            (crate::worn::load, load).chain().in_set(ArriveSet::Scans),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scan_is_read_as_what_its_file_says_it_holds() {
        /// VK_FORMAT_BC7_SRGB_BLOCK.
        const COLOURS: u32 = 146;
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/textures");
        let mut seen = 0;
        for file in std::fs::read_dir(folder).unwrap() {
            let path = file.unwrap().path();
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            let bytes = std::fs::read(&path).unwrap();
            let format = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
            assert_eq!(is_colour(&name), format == COLOURS, "{name}");
            seen += 1;
        }
        assert!(seen >= 15);
    }
}
