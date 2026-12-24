//! KEPLER's viewer: a replaceable client of `kepler-sim`.

// A Bevy query is a type and a system takes one argument per resource.
#![allow(clippy::type_complexity, clippy::too_many_arguments)]

use bevy::prelude::*;

pub mod bridge;
pub mod camera;
pub mod capture;
pub mod crowd;
pub mod figures;
pub mod moving;
pub mod quality;
pub mod scans;
pub mod settlement;
pub mod sky;
pub mod space;
pub mod terrain;
pub mod ui;
pub mod worn;

/// Everything but the window, the [`bridge::Timeline`] and the [`camera::Rig`].
pub struct ViewPlugins;

impl Plugin for ViewPlugins {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            bridge::BridgePlugin,
            moving::MovingPlugin,
            camera::CameraPlugin,
            scans::ScansPlugin,
            terrain::TerrainPlugin,
            settlement::SettlementPlugin,
            figures::FiguresPlugin,
            crowd::CrowdPlugin,
            sky::SkyPlugin,
            ui::UiPlugin,
            capture::CapturePlugin,
            quality::QualityPlugin,
        ));
    }
}
