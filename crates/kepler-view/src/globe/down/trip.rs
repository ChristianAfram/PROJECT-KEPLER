//! An unattended flight over one village, the first or that of `--place`: from height to
//! height, down and up again as a player would go, with a picture at each. It also
//! tells how long the frames were held up by their own work, leaving aside what drawing
//! costs where the processor draws.

use std::path::PathBuf;
use std::time::Instant;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use kepler_sim::clock::{DAY, Date, HOUR, Tick};

use super::super::camera::{GlobeView, Orbit, rest_tilt};
use super::super::many::{Ask, Many};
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
    /// The month the world must have come to before the flight begins, 1 to 12.
    pub month: Option<u8>,
    /// What the clock of the village must show at each height, the last for the rest.
    pub hours: Vec<u8>,
    /// Pictures go beside this path, numbered.
    pub shot: Option<PathBuf>,
}

#[derive(Default)]
pub(super) struct Leg {
    at: usize,
    rested: u32,
    since: Option<Instant>,
    in_month: bool,
    /// The height at which the village has lived on to its hour.
    in_hour: Option<usize>,
    asked: bool,
}

/// The longest work of a frame since it was last asked for, milliseconds.
#[derive(Resource, Default)]
pub(super) struct Work {
    begun: Option<Instant>,
    longest: f64,
    frames: u32,
    /// Milliseconds since its beginning after each part of the frame.
    parts: Vec<(&'static str, u32)>,
    threads: Vec<Thread>,
}

/// What a thread of this program has done and waited for a processor so far, ms.
#[derive(Clone, Debug, PartialEq)]
struct Thread {
    id: String,
    name: String,
    ran: u64,
    waited: u64,
}

/// All of them, where the system tells.
fn threads() -> Vec<Thread> {
    let all = std::fs::read_dir("/proc/self/task")
        .into_iter()
        .flatten()
        .flatten();
    all.filter_map(|task| {
        let read = |what: &str| std::fs::read_to_string(task.path().join(what)).ok();
        let times = read("schedstat")?;
        let mut times = times.split_whitespace().map(|v| v.parse::<u64>());
        Some(Thread {
            id: task.file_name().into_string().ok()?,
            name: read("comm")?.trim().to_string(),
            ran: times.next()?.ok()? / 1_000_000,
            waited: times.next()?.ok()? / 1_000_000,
        })
    })
    .collect()
}

/// The busiest since `before`: name, ms at work, ms in want of a processor.
fn busiest(before: &[Thread], now: Vec<Thread>) -> Vec<(String, u64, u64)> {
    let since = now.into_iter().map(|t| {
        let was = before.iter().find(|b| b.id == t.id);
        let (ran, waited) = was.map_or((0, 0), |b| (b.ran, b.waited));
        (
            t.name,
            t.ran.saturating_sub(ran),
            t.waited.saturating_sub(waited),
        )
    });
    let mut since: Vec<_> = since.collect();
    since.sort_by_key(|(_, ran, _)| std::cmp::Reverse(*ran));
    since.truncate(9);
    since
}

pub(super) fn flies(trip: Res<Trip>) -> bool {
    !trip.heights.is_empty()
}

pub(super) fn begin(mut work: ResMut<Work>) {
    work.threads = threads();
    work.begun = Some(Instant::now());
    work.parts.clear();
}

/// The frame has done so much.
pub(super) fn after(what: &'static str) -> impl Fn(ResMut<Work>) {
    move |mut work| {
        if let Some(begun) = work.begun {
            let ms = begun.elapsed().as_millis() as u32;
            work.parts.push((what, ms));
        }
    }
}

pub(super) fn end(mut work: ResMut<Work>) {
    if let Some(begun) = work.begun {
        let took = begun.elapsed().as_secs_f64() * 1_000.0;
        work.longest = work.longest.max(took);
        if took > 100.0 {
            let parts = std::mem::take(&mut work.parts);
            let busy = busiest(&work.threads, threads());
            info!("a frame with {took:.0} ms of work: {parts:?}; {busy:?}");
        }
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

/// The most this program has held at once, where the system tells. Where the processor
/// draws, what a graphics card would hold is part of it.
fn most_memory() -> Option<String> {
    let told = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = told.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
    Some(line.trim().to_string())
}

pub(super) fn go(
    trip: Res<Trip>,
    world: Option<Res<Atlas>>,
    many: Option<Res<Many>>,
    mut down: ResMut<Down>,
    settled: Res<Settled>,
    mut timeline: ResMut<Timeline>,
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
    // Its pictures are of one season and one hour.
    if let Some(month) = trip.month
        && !leg.in_month
    {
        let now = Date::at(many.snapshot.tick).month;
        leg.in_month = many.snapshot.ready && now == month;
        if many.snapshot.ready && !leg.in_month && !leg.asked {
            leg.asked = true;
            many.ask(Ask::Months(u32::from((month + 12 - now) % 12)));
        }
        return;
    }
    if timeline.speed() != 0 {
        timeline.set_speed(0);
    }
    let Some(&height) = trip.heights.get(leg.at) else {
        if let Some(most) = most_memory() {
            info!("the most memory held was {most}");
        }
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
    // Whoever stops just below that height has not fallen far enough to be sure.
    let wants_village = height < 0.5 * OPENS_KM;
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
    let hour = trip.hours.get(leg.at).or(trip.hours.last());
    if let Some(hour) = hour.filter(|_| down.here && leg.in_hour != Some(leg.at)) {
        leg.in_hour = Some(leg.at);
        let of_day = timeline.world().tick.rem_euclid(DAY);
        timeline.skip((Tick::from(*hour) * HOUR - of_day).rem_euclid(DAY));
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
