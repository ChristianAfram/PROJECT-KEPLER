//! KEPLER's viewer: a replaceable client of `kepler-sim`.

// A Bevy query is a type and a system takes one argument per resource.
#![allow(clippy::type_complexity, clippy::too_many_arguments)]

use bevy::prelude::*;

pub mod animals;
pub mod bridge;
pub mod camera;
pub mod capture;
pub mod city;
pub mod companion;
pub mod crowd;
pub mod figures;
pub mod globe;
pub mod keys;
pub mod light;
pub mod made;
pub mod moving;
pub mod notebook;
mod pace;
pub mod quality;
pub mod road;
pub mod scans;
pub mod screen;
pub mod settings;
pub mod settlement;
pub mod sky;
pub mod sound;
pub mod space;
pub mod terrain;
pub mod ui;
pub mod worn;

/// Everything but the window, the [`bridge::Timeline`] and the [`camera::Rig`].
pub struct ViewPlugins;

impl Plugin for ViewPlugins {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            (
                bridge::BridgePlugin,
                screen::ScreenPlugin,
                settings::SettingsPlugin,
            ),
            moving::MovingPlugin,
            (camera::CameraPlugin, companion::CompanionPlugin),
            scans::ScansPlugin,
            terrain::TerrainPlugin,
            (settlement::SettlementPlugin, city::view::CityPlugin),
            figures::FiguresPlugin,
            (crowd::CrowdPlugin, road::RoadPlugin, animals::AnimalsPlugin),
            (sky::SkyPlugin, light::LightPlugin, sound::SoundPlugin),
            ui::UiPlugin,
            capture::CapturePlugin,
            (quality::QualityPlugin, pace::PacePlugin),
            (globe::GlobePlugin, globe::GlobePicturePlugin),
        ));
    }
}
