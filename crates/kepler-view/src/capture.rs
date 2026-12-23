//! Unattended runs: take a picture after some frames, quit after some frames.
//! Used by the smoke test (V2) and the screenshots (V3).

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

#[derive(Resource, Clone, Debug, Default)]
pub struct Capture {
    /// Quit successfully after this many frames.
    pub frames: Option<u32>,
    /// Save a picture here, shortly before the end.
    pub shot: Option<PathBuf>,
}

/// Frames between asking for the picture and quitting, for it to reach disk.
const SHOT_MARGIN: u32 = 15;

fn capture(
    plan: Res<Capture>,
    time: Res<Time<Real>>,
    mut frame: Local<u32>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    *frame += 1;
    let Some(last) = plan.frames else { return };
    if let Some(path) = plan.shot.as_ref().filter(|_| *frame + SHOT_MARGIN == last) {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path.clone()));
    }
    if *frame >= last {
        info!("{last} frames in {:.1} s", time.elapsed_secs());
        exit.write(AppExit::Success);
    }
}

pub struct CapturePlugin;

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Capture>().add_systems(Last, capture);
    }
}
