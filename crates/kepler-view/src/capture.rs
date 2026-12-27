//! Unattended runs: take a picture after some frames, quit after some frames and
//! report how long they took. Used by the smoke test (V2), the screenshots (V3)
//! and the performance check (H1). Frames count once every scan has loaded.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};

use kepler_sim::Homeland;

use crate::globe::down::trip::Trip;
use crate::moving::{Moving, Travel};
use crate::scans::Scans;

#[derive(Resource, Clone, Debug, Default)]
pub struct Capture {
    /// Quit successfully after this many frames.
    pub frames: Option<u32>,
    /// Save a picture of the last frame here before quitting.
    pub shot: Option<PathBuf>,
}

/// Lands to visit during a run with a set number of frames, at even intervals;
/// the run ends in the last. Frames behind the panel of a move are not counted.
#[derive(Resource, Clone, Debug, Default)]
pub struct Tour(pub Vec<Homeland>);

/// Frames at the start that are not timed: uploads and first layouts.
const WARM_UP: usize = 60;

#[derive(Default)]
struct Run {
    /// Milliseconds per frame.
    frames: Vec<f32>,
    asked: bool,
}

fn capture(
    plan: Res<Capture>,
    scans: Res<Scans>,
    server: Res<AssetServer>,
    time: Res<Time<Real>>,
    tour: Res<Tour>,
    moving: Option<Res<Moving>>,
    mut travel: Option<ResMut<Travel>>,
    (globe, trip): (Option<Res<crate::globe::Settled>>, Option<Res<Trip>>),
    mut run: Local<Run>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(last) = plan.frames else { return };
    // A trip ends by itself.
    if trip.is_some_and(|t| !t.heights.is_empty()) {
        return;
    }
    let veiled = moving
        .zip(travel.as_ref())
        .is_some_and(|(m, t)| !m.settled(t))
        || globe.is_some_and(|g| !g.0);
    if run.asked || veiled {
        return;
    }
    match scans.loaded(&server) {
        Ok(true) => {}
        Ok(false) => return,
        Err(why) => {
            error!("a scan is missing: {why}");
            run.asked = true;
            exit.write(AppExit::error());
            return;
        }
    }
    run.frames.push(time.delta_secs() * 1000.0);
    let stops = tour.0.len() + 1;
    for (i, land) in tour.0.iter().enumerate() {
        // At least a frame in each land.
        if run.frames.len() == (last as usize * (i + 1) / stops).max(i + 1)
            && let Some(travel) = &mut travel
        {
            travel.to(*land);
        }
    }
    if run.frames.len() < last as usize {
        return;
    }
    run.asked = true;
    info!("{}", report(&run.frames));
    let Some(path) = plan.shot.clone() else {
        exit.write(AppExit::Success);
        return;
    };
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path))
        .observe(
            |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                exit.write(AppExit::Success);
            },
        );
}

fn report(frames: &[f32]) -> String {
    let mut timed = frames.get(WARM_UP..).unwrap_or_default().to_vec();
    if timed.is_empty() {
        return format!("{} frames", frames.len());
    }
    timed.sort_by(f32::total_cmp);
    let mean = timed.iter().sum::<f32>() / timed.len() as f32;
    let slow = timed[(timed.len() - 1) * 99 / 100];
    format!(
        "{} frames; after the first {WARM_UP}: {:.0} fps on average, 99 % within {slow:.1} ms",
        frames.len(),
        1000.0 / mean,
    )
}

pub struct CapturePlugin;

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Capture>()
            .init_resource::<Tour>()
            .add_systems(Last, capture);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_leaves_out_the_warm_up_and_shows_the_slow_frames() {
        let mut frames = vec![500.0; WARM_UP];
        frames.extend([10.0; 98]);
        frames.extend([20.0; 2]);
        let words = report(&frames);
        assert!(words.contains("98 fps"), "{words}");
        assert!(words.contains("20.0 ms"), "{words}");
        assert_eq!(report(&[1.0; 5]), "5 frames");
    }
}
