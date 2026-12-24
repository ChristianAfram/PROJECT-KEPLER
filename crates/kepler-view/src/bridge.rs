//! The only place the viewer touches the simulation.
//!
//! [`Timeline`] keeps its [`Sim`] private and hands out `&World`. The sim crate
//! offers no mutable access but time and commands, so no viewer system can
//! change the world in any other way (gate V4). Reading compiles:
//!
//! ```
//! fn look(timeline: bevy::prelude::ResMut<kepler_view::bridge::Timeline>) -> i64 {
//!     timeline.world().economy.price
//! }
//! ```
//!
//! Writing does not:
//!
//! ```compile_fail
//! fn cheat(timeline: bevy::prelude::ResMut<kepler_view::bridge::Timeline>) {
//!     timeline.world().economy.price = 1; // cannot assign through a reference
//! }
//! ```
//!
//! Nor does putting another world in its place; only [`install`] makes one, and
//! that needs the whole `App`, which no system has:
//!
//! ```compile_fail
//! fn swap(mut timeline: bevy::prelude::ResMut<kepler_view::bridge::Timeline>) {
//!     *timeline = kepler_view::bridge::Timeline::new(kepler_sim::Sim::new(1)); // private
//! }
//! ```

use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use kepler_sim::clock::{DAY, Date, HOUR, MONTH, Tick, YEAR};
use kepler_sim::save::{Archive, Diff, TRUNK};
use kepler_sim::valley::Valley;
use kepler_sim::{Command, EventId, Homeland, Sim, World};

/// Multiples of the base rate: 1x is one sim minute per real second, which is
/// one sim hour per real minute.
pub const SPEEDS: [u32; 5] = [0, 1, 5, 25, 100];
/// Most sim time one frame may catch up on after a hitch.
const MAX_STEP: f64 = 6.0 * HOUR as f64;
const WHAT_IF: &str = "what if";

/// Run order within `Update`. Everything that draws or lists the world goes in
/// `Show`, after time has moved.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Phase {
    Input,
    Time,
    Show,
}

#[derive(Resource)]
pub struct Timeline {
    sim: Sim,
    valley: Valley,
    speed: u32,
    /// Speed to return to after a pause.
    resume: u32,
    /// Sim minutes owed but not yet run, 0..1.
    carry: f64,
}

impl Timeline {
    #[cfg(test)]
    pub(crate) fn of(sim: Sim) -> Self {
        Self::new(sim)
    }

    fn new(sim: Sim) -> Self {
        let valley = Valley::generate_in(sim.world().homeland, sim.world().seed);
        Self {
            sim,
            valley,
            speed: 1,
            resume: 1,
            carry: 0.0,
        }
    }

    pub fn world(&self) -> &World {
        self.sim.world()
    }

    pub fn valley(&self) -> &Valley {
        &self.valley
    }

    /// Sim time in minutes including the fraction of the current one, for
    /// anything that must move smoothly.
    pub fn now(&self) -> f64 {
        self.world().tick as f64 + self.carry
    }

    pub fn date(&self) -> Date {
        Date::at(self.world().tick)
    }

    /// Multiplier in use; 0 is paused.
    pub fn speed(&self) -> u32 {
        self.speed
    }

    pub fn set_speed(&mut self, speed: u32) {
        self.speed = speed;
        if speed > 0 {
            self.resume = speed;
        }
    }

    pub fn toggle_pause(&mut self) {
        self.speed = if self.speed == 0 { self.resume } else { 0 };
    }

    /// An intervention: logged by the sim, visible as an event.
    pub fn command(&mut self, command: Command) -> EventId {
        self.sim.apply(command)
    }

    /// Run the same systems at once, without drawing the time in between.
    pub fn skip(&mut self, ticks: Tick) {
        self.sim.advance(ticks);
    }

    /// Let real time pass. Returns whether the world moved.
    pub fn flow(&mut self, real_seconds: f64) -> bool {
        self.carry += (real_seconds * f64::from(self.speed)).min(MAX_STEP);
        let whole = self.carry.floor();
        self.carry -= whole;
        self.sim.advance(whole as Tick);
        whole > 0.0
    }
}

/// Make `sim` the world this app shows.
pub fn install(app: &mut App, sim: Sim, speed: u32) {
    let mut timeline = Timeline::new(sim);
    timeline.set_speed(speed);
    app.insert_resource(timeline);
}

fn flow(time: Res<Time<Real>>, mut timeline: ResMut<Timeline>) {
    // Marked as changed only when a sim minute actually passed.
    if timeline
        .bypass_change_detection()
        .flow(time.delta_secs_f64())
    {
        timeline.set_changed();
    }
}

/// Run condition: true once at the start and whenever the sim hour differs from
/// last time, which is when people and weather can have changed.
pub fn hour_passed(timeline: Res<Timeline>, last: Local<Option<Tick>>) -> bool {
    changed_unit(&timeline, HOUR, last)
}

/// Like [`hour_passed`], for things that change with the day.
pub fn day_passed(timeline: Res<Timeline>, last: Local<Option<Tick>>) -> bool {
    changed_unit(&timeline, DAY, last)
}

fn changed_unit(timeline: &Timeline, unit: Tick, mut last: Local<Option<Tick>>) -> bool {
    let now = Some(timeline.world().tick.div_euclid(unit));
    std::mem::replace(&mut *last, now) != now
}

/// "What if": the live world is copied twice, one copy gets the command, both
/// run ahead headless. The live world is never touched.
#[derive(Resource, Default)]
pub struct WhatIf {
    running: Option<Running>,
    pub result: Option<WhatIfResult>,
}

struct Running {
    command: Command,
    years: i64,
    from: Tick,
    task: Task<Option<Diff>>,
}

pub struct WhatIfResult {
    pub command: Command,
    /// When the copies were taken.
    pub from: Tick,
    pub years: i64,
    /// `a` is the world left alone, `b` the one with the command.
    pub diff: Diff,
}

impl WhatIf {
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    pub fn start(&mut self, timeline: &Timeline, command: Command, years: i64) {
        let sim = timeline.sim.clone();
        let task = AsyncComputeTaskPool::get().spawn(async move { explore(sim, command, years) });
        self.running = Some(Running {
            command,
            years,
            from: timeline.world().tick,
            task,
        });
        self.result = None;
    }

    /// Drop the comparison, finished or not. An intervention in the live world
    /// calls for this: "as it is" would no longer be how it is.
    pub fn clear(&mut self) {
        self.running = None;
        self.result = None;
    }
}

/// `None` only if the archive refuses its own branch, which would be a bug.
fn explore(sim: Sim, command: Command, years: i64) -> Option<Diff> {
    let mut archive = Archive::new(sim);
    archive.branch(TRUNK, WHAT_IF, None).ok()?;
    for name in [TRUNK, WHAT_IF] {
        let mut sim = archive.sim(name).ok()?;
        if name == WHAT_IF {
            sim.apply(command);
        }
        sim.advance_years(years);
        archive.put(name, sim).ok()?;
    }
    archive.diff(TRUNK, WHAT_IF).ok()
}

fn collect(mut what_if: ResMut<WhatIf>) {
    let Some(running) = &mut what_if.bypass_change_detection().running else {
        return;
    };
    let (command, years, from) = (running.command, running.years, running.from);
    if let Some(done) = block_on(poll_once(&mut running.task)) {
        what_if.running = None;
        what_if.result = done.map(|diff| WhatIfResult {
            command,
            from,
            years,
            diff,
        });
        if what_if.result.is_none() {
            error!("the what-if branch could not be compared");
        }
    }
}

pub struct BridgePlugin;

impl Plugin for BridgePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WhatIf>()
            .configure_sets(Update, (Phase::Input, Phase::Time, Phase::Show).chain())
            .add_systems(Update, (flow, collect).in_set(Phase::Time));
    }
}

/// `world_in` the valley.
pub fn world_at(seed: u64, years: i64, date: [i64; 2], hour: i64, rain: bool) -> Sim {
    world_in(Homeland::Valley, seed, years, date, hour, rain)
}

/// Bring a fresh world to a moment worth looking at: `years` in, on a day and at
/// an hour, and if asked, on the next day it rains at that hour.
pub fn world_in(
    homeland: Homeland,
    seed: u64,
    years: i64,
    [month, day]: [i64; 2],
    hour: i64,
    rain: bool,
) -> Sim {
    let mut sim = Sim::found(homeland, seed);
    sim.advance(years * YEAR + (month - 1) * MONTH + (day - 1) * DAY + hour * HOUR);
    let mut days = 0;
    while rain && sim.world().weather.rain_um_h == 0 && days < 360 {
        sim.advance(DAY);
        days += 1;
    }
    sim
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_time_maps_to_sim_time() {
        let mut t = Timeline::new(Sim::new(1));
        for _ in 0..600 {
            t.flow(0.1);
        }
        assert!((t.now() - HOUR as f64).abs() < 1e-6, "{}", t.now());
        t.set_speed(100);
        t.toggle_pause();
        assert!(!t.flow(10.0));
        t.toggle_pause();
        assert_eq!(t.speed(), 100);
    }

    #[test]
    fn what_if_leaves_the_live_world_alone() {
        let sim = world_at(7, 2, [1, 1], 0, false);
        let before = sim.hash();
        let diff = explore(sim.clone(), Command::Drought { years: 2 }, 3).expect("a diff");
        assert_eq!(sim.hash(), before);
        assert_eq!(diff.rows.len(), 36);
        assert!(
            diff.rows
                .iter()
                .any(|r| r.a.granary_grams != r.b.granary_grams)
        );
    }

    /// The viewer's stop-and-go clock gives the same history as a headless run.
    /// `tests/watching.rs` says the same of the whole viewer.
    #[test]
    fn the_clock_loses_and_adds_nothing() {
        let mut t = Timeline::new(Sim::new(3));
        t.set_speed(100);
        while t.world().tick < 5 * DAY {
            t.flow(0.0163);
        }
        let mut headless = Sim::new(3);
        headless.advance(t.world().tick);
        assert_eq!(headless.hash(), t.world().hash());
    }
}
