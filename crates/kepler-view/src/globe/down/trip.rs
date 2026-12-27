//! An unattended flight over one village, the first or that of `--place`: from height to
//! height, down and up again as a player would go, with a picture at each. It also
//! tells how long the frames were held up by their own work, leaving aside what drawing
//! costs where the processor draws.

use std::path::PathBuf;
use std::time::Instant;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use super::super::camera::{GlobeView, Orbit, rest_tilt};
use super::super::many::Many;
use super::super::{Atlas, Settled, Start};
use super::{BLEND_KM, CLEARS_KM, Down, HANDS_KM, OPENS_KM};
use crate::bridge::Timeline;
use crate::camera::{LOOK_ABOVE, Rig, View, outlook};
use crate::moving::OfLand;

/// Frames to stand still before a picture, and after it.
const RESTS: u32 = 6;
/// Close enough to the height asked for, as a share of it.
const THERE: f64 = 0.02;
/// Lower than this the village is looked at as somebody who arrives does.
const STREET_KM: f64 = 0.06;

#[derive(Resource, Clone, Debug, Default)]
pub struct Trip {
    /// Kilometres above the village, one after another.
    pub heights: Vec<f64>,
    /// Pictures go beside this path, numbered.
    pub shot: Option<PathBuf>,
}

#[derive(Default)]
pub(super) struct Leg {
    at: usize,
    rested: u32,
    since: Option<Instant>,
}

/// The longest work of a frame since it was last asked for, milliseconds.
#[derive(Resource, Default)]
pub(super) struct Work {
    begun: Option<Instant>,
    longest: f64,
    frames: u32,
}

pub(super) fn begin(mut work: ResMut<Work>) {
    work.begun = Some(Instant::now());
}

pub(super) fn end(mut work: ResMut<Work>) {
    if let Some(begun) = work.begun {
        let took = begun.elapsed().as_secs_f64() * 1_000.0;
        work.longest = work.longest.max(took);
        work.frames += 1;
    }
}

/// The view of the village's own camera from a height.
fn low(shown: View, home: View, height_km: f64) -> View {
    if height_km <= STREET_KM {
        return home;
    }
    let pitch = std::f64::consts::FRAC_PI_2 - rest_tilt(height_km);
    View {
        focus: Vec3::ZERO,
        distance: (height_km * 1_000.0 / pitch.sin()) as f32,
        yaw: shown.yaw,
        pitch: pitch as f32,
    }
}

pub(super) fn go(
    trip: Res<Trip>,
    world: Option<Res<Atlas>>,
    many: Option<Res<Many>>,
    mut down: ResMut<Down>,
    settled: Res<Settled>,
    timeline: Res<Timeline>,
    orbit: Option<ResMut<Orbit>>,
    mut rig: ResMut<Rig>,
    of_land: Query<(), With<OfLand>>,
    (start, mut work, mut leg): (Res<Start>, ResMut<Work>, Local<Leg>),
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let (Some(_), Some(many), Some(mut orbit)) = (world, many, orbit) else {
        return;
    };
    let over = start.place.unwrap_or(0);
    let Some(village) = many.snapshot.villages.get(over) else {
        return;
    };
    let Some(&height) = trip.heights.get(leg.at) else {
        exit.write(AppExit::Success);
        return;
    };
    let since = *leg.since.get_or_insert_with(Instant::now);
    let [shown, _] = rig.views();
    if down.here {
        let goal = low(shown, outlook::home(timeline.valley()), height);
        rig.head_for(goal);
    } else {
        orbit.goal = GlobeView::over(village.at, height);
        orbit.soft = true;
    }
    let is_side = down.here == (height < HANDS_KM.0);
    let wants_village = height < OPENS_KM;
    let is_ready = if wants_village {
        down.stands()
    } else {
        height < CLEARS_KM || down.village.is_none()
    };
    let aim = if height <= STREET_KM {
        f64::from(outlook::home(timeline.valley()).eye().y - LOOK_ABOVE) / 1_000.0
    } else {
        height
    };
    let off = (orbit.shown.height_km / aim).ln().abs();
    if !(is_side && is_ready && settled.0 && off < THERE) {
        leg.rested = 0;
        return;
    }
    leg.rested += 1;
    let mut shoot = |what: &str| {
        if let Some(path) = &trip.shot {
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            let path = path.with_file_name(format!("{name}_{}{what}.png", leg.at));
            let mut shot = commands.spawn(Screenshot::primary_window());
            shot.observe(save_to_disk(path));
        }
    };
    if leg.rested == RESTS {
        info!(
            "{:.3} km after {:.1} s: the longest of {} frames had {:.0} ms of work; {} things of a village",
            orbit.shown.height_km,
            since.elapsed().as_secs_f64(),
            work.frames,
            work.longest,
            of_land.iter().count(),
        );
        (work.longest, work.frames) = (0.0, 0);
        shoot("");
    }
    // Where two pictures lie over each other, each by itself as well.
    let blends = height < BLEND_KM.1 && height > BLEND_KM.0;
    let rests = if blends { 4 * RESTS } else { 2 * RESTS };
    if blends && trip.shot.is_some() {
        down.only = match leg.rested / RESTS {
            0 => None,
            1 => (leg.rested > RESTS + 1).then_some(1.0),
            _ => Some(0.0),
        };
        match leg.rested {
            n if n == 2 * RESTS - 1 => shoot("_planet"),
            n if n == 3 * RESTS - 1 => shoot("_village"),
            _ => {}
        }
    }
    if leg.rested >= rests {
        down.only = None;
        (leg.at, leg.rested, leg.since) = (leg.at + 1, 0, None);
    }
}
