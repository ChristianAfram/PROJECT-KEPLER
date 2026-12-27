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
//! Nor does putting another world in its place. A system can only ask
//! [`worlds::Worlds`] to found one or to open a file; none can be handed in:
//!
//! ```compile_fail
//! fn swap(mut timeline: bevy::prelude::ResMut<kepler_view::bridge::Timeline>) {
//!     *timeline = kepler_view::bridge::Timeline::new(kepler_sim::Sim::new(1)); // private
//! }
//! ```

use std::sync::Arc;

use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use kepler_sim::clock::{DAY, Date, HOUR, MONTH, Tick, YEAR};
use kepler_sim::road::Identity;
use kepler_sim::save::{self, Archives, Diff, TRUNK};
use kepler_sim::valley::Valley;
use kepler_sim::{
    Bonds, Command, EventId, Homeland, PersonId, Realm, Roads, Sim, Tradition, WithGods, World,
};

use crate::moving::{Leave, time_is_seen};
use crate::screen::time_passes;

pub(crate) mod walk;
pub mod worlds;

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

/// Threads for the lands of a realm. Worth starting only for a long span.
const THREADS: usize = 4;

/// What the timeline holds: a land by itself, or four on one clock, joined by
/// roads.
#[derive(Clone)]
enum Held {
    Land(Box<Sim>),
    Realm(Box<Realm>),
}

impl Held {
    fn worlds(&self) -> &[World] {
        match self {
            Self::Land(sim) => std::slice::from_ref(sim.world()),
            Self::Realm(realm) => realm.lands(),
        }
    }

    fn advance(&mut self, ticks: Tick) {
        match self {
            Self::Land(sim) => sim.advance(ticks),
            Self::Realm(realm) if ticks >= DAY => realm.advance_on(THREADS, ticks),
            Self::Realm(realm) => realm.advance(ticks),
        }
    }

    fn apply(&mut self, land: Homeland, command: Command) -> EventId {
        match self {
            Self::Land(sim) => sim.apply(command),
            Self::Realm(realm) => realm.apply(land, command),
        }
    }
}

#[derive(Resource)]
pub struct Timeline {
    held: Held,
    /// Which of them is on screen, and how often that has changed.
    shown: usize,
    visit: u32,
    /// Of the shown land.
    valley: Valley,
    speed: u32,
    /// Speed to return to after a pause.
    resume: u32,
    /// Sim minutes owed but not yet run, 0..1.
    carry: f64,
    /// The file it was read from, if that holds other branches as well.
    kept: Option<Arc<save::Saved>>,
    /// Set if this is a village of a world of many.
    walk: Option<walk::Walk>,
}

impl Timeline {
    #[cfg(test)]
    pub(crate) fn of(sim: Sim) -> Self {
        Self::new(sim)
    }

    #[cfg(test)]
    pub(crate) fn of_realm(realm: Realm) -> Self {
        Self::holding(Held::Realm(Box::new(realm)), 0)
    }

    fn new(sim: Sim) -> Self {
        Self::holding(Held::Land(Box::new(sim)), 0)
    }

    fn holding(held: Held, shown: usize) -> Self {
        let world = &held.worlds()[shown];
        let valley = Valley::generate_in(world.homeland, world.seed);
        Self {
            held,
            shown,
            visit: 0,
            valley,
            speed: 1,
            resume: 1,
            carry: 0.0,
            kept: None,
            walk: None,
        }
    }

    /// The seed everything was founded from, lands and planet alike.
    pub fn seed(&self) -> u64 {
        match &self.held {
            Held::Land(sim) => sim.world().seed,
            Held::Realm(realm) => realm.seed,
        }
    }

    /// The shown land.
    pub fn world(&self) -> &World {
        &self.held.worlds()[self.shown]
    }

    /// The homelands held, one when there is only one.
    pub fn lands(&self) -> impl Iterator<Item = Homeland> {
        self.held.worlds().iter().map(|world| world.homeland)
    }

    pub fn shown(&self) -> Homeland {
        self.world().homeland
    }

    pub fn world_of(&self, land: Homeland) -> Option<&World> {
        let mut worlds = self.held.worlds().iter();
        worlds.find(|world| world.homeland == land)
    }

    /// Who stands behind a number of the shown land's register.
    pub fn identity(&self, id: PersonId) -> Identity {
        let land = self.shown();
        self.realm()
            .map_or(Identity { land, id }, |realm| realm.identity(land, id))
    }

    /// The four lands together with the roads between them; `None` for a land by
    /// itself.
    pub fn realm(&self) -> Option<&Realm> {
        match &self.held {
            Held::Land(_) => None,
            Held::Realm(realm) => Some(realm),
        }
    }

    /// Put another land on screen. False if it is not held or already shown.
    pub fn show(&mut self, land: Homeland) -> bool {
        let Some(at) = self.lands().position(|held| held == land) else {
            return false;
        };
        if at == self.shown {
            return false;
        }
        self.shown = at;
        self.visit += 1;
        self.valley = Valley::generate_in(land, self.world().seed);
        true
    }

    /// The scene stands: whatever looks at a land when it is new looks once more.
    pub(crate) fn look_again(&mut self) {
        self.visit += 1;
    }

    /// Changes with every successful [`Self::show`].
    pub fn visit(&self) -> u32 {
        self.visit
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

    /// An intervention in the shown land: logged by the sim, visible as an event.
    pub fn command(&mut self, command: Command) -> EventId {
        if let Some(event) = self.walk_command(command) {
            return event;
        }
        self.held.apply(self.shown(), command)
    }

    /// Run the same systems at once, without drawing the time in between.
    pub fn skip(&mut self, ticks: Tick) {
        let now = self.world().tick;
        if let Some(walk) = &mut self.walk {
            walk.skip(now + ticks);
        }
        self.pass(ticks);
    }

    fn pass(&mut self, ticks: Tick) {
        let now = self.world().tick;
        let ticks = self.walk.as_ref().map_or(ticks, |w| w.may(now, ticks));
        self.held.advance(ticks);
    }

    /// Let real time pass. Returns whether the world moved.
    pub fn flow(&mut self, real_seconds: f64) -> bool {
        self.carry += (real_seconds * f64::from(self.speed)).min(MAX_STEP);
        let whole = self.carry.floor();
        self.carry -= whole;
        let before = self.world().tick;
        self.pass(whole as Tick);
        self.world().tick > before
    }
}

/// Make `sim` the world this app shows.
pub fn install(app: &mut App, sim: Sim, speed: u32) {
    let mut timeline = Timeline::new(sim);
    timeline.set_speed(speed);
    app.insert_resource(timeline);
}

/// Make the lands of `realm` the ones this app can show, `shown` first.
pub fn install_realm(app: &mut App, realm: Realm, shown: Homeland, speed: u32) {
    let mut timeline = Timeline::holding(Held::Realm(Box::new(realm)), shown as usize);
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
pub fn hour_passed(timeline: Res<Timeline>, last: Local<Option<(u32, Tick)>>) -> bool {
    changed_unit(&timeline, HOUR, last)
}

/// Like [`hour_passed`], for things that change with the day.
pub fn day_passed(timeline: Res<Timeline>, last: Local<Option<(u32, Tick)>>) -> bool {
    changed_unit(&timeline, DAY, last)
}

fn changed_unit(timeline: &Timeline, unit: Tick, mut last: Local<Option<(u32, Tick)>>) -> bool {
    let now = Some((timeline.visit, timeline.world().tick.div_euclid(unit)));
    std::mem::replace(&mut *last, now) != now
}

/// The powers that come in an amount, and so can be tried on a copy. Those that
/// are pointed at something are not among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Drought,
    Rain,
    Grain,
    Cold,
    Fair,
    Stores,
    Silver,
    Settlers,
    Fever,
}

impl Power {
    pub fn command(self, amount: u32) -> Command {
        match self {
            Self::Drought => Command::Drought { years: amount },
            Self::Rain => Command::Rain { mm: amount },
            Self::Grain => Command::GiftGrain { tons: amount },
            Self::Cold => Command::Cold { years: amount },
            Self::Fair => Command::Fair { years: amount },
            Self::Stores => Command::OpenStores { months: amount },
            Self::Silver => Command::GiftMoney { pounds: amount },
            Self::Settlers => Command::Settlers { households: amount },
            Self::Fever => Command::Fever { severity: amount },
        }
    }
}

/// So much of one power.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trial {
    pub power: Power,
    pub amount: u32,
}

impl Trial {
    pub fn command(self) -> Command {
        self.power.command(self.amount)
    }
}

/// "What if": the live world is copied twice, one copy gets the command, both
/// run ahead headless. The live world is never touched.
#[derive(Resource, Default)]
pub struct WhatIf {
    running: Option<Running>,
    pub result: Option<WhatIfResult>,
}

struct Running {
    trial: Trial,
    years: i64,
    from: Tick,
    task: Task<Option<Diff>>,
}

pub struct WhatIfResult {
    pub trial: Trial,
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

    pub fn start(&mut self, timeline: &Timeline, trial: Trial, years: i64) {
        let command = trial.command();
        let (held, land) = (timeline.held.clone(), timeline.shown());
        let task =
            AsyncComputeTaskPool::get().spawn(async move { explore(held, land, command, years) });
        self.running = Some(Running {
            trial,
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

/// What the command would change in `land`, its neighbours living along. `None`
/// only if the archive refuses its own branch, which would be a bug.
fn explore(held: Held, land: Homeland, command: Command, years: i64) -> Option<Diff> {
    let ticks = years * YEAR;
    match held {
        Held::Land(sim) => {
            let told = |sim: &mut Sim| {
                sim.apply(command);
            };
            let both = compare::<World>(*sim, told, |sim| sim.advance(ticks))?;
            both.diff(TRUNK, WHAT_IF)
        }
        Held::Realm(realm) => {
            let told = |realm: &mut Realm| {
                realm.apply(land, command);
            };
            let run = |realm: &mut Realm| realm.advance_on(THREADS, ticks);
            compare::<Realm>(*realm, told, run)?.diff(TRUNK, WHAT_IF, land)
        }
    }
    .ok()
}

fn compare<W: save::Timeline>(
    start: W::Sim,
    tell: impl Fn(&mut W::Sim),
    run: impl Fn(&mut W::Sim),
) -> Option<Archives<W>> {
    let mut archive = Archives::<W>::new(start);
    archive.branch(TRUNK, WHAT_IF, None).ok()?;
    for name in [TRUNK, WHAT_IF] {
        let mut sim = archive.sim(name).ok()?;
        if name == WHAT_IF {
            tell(&mut sim);
        }
        run(&mut sim);
        archive.put(name, sim).ok()?;
    }
    Some(archive)
}

fn collect(mut what_if: ResMut<WhatIf>) {
    let Some(running) = &mut what_if.bypass_change_detection().running else {
        return;
    };
    let (trial, years, from) = (running.trial, running.years, running.from);
    if let Some(done) = block_on(poll_once(&mut running.task)) {
        what_if.running = None;
        what_if.result = done.map(|diff| WhatIfResult {
            trial,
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
            .add_plugins(worlds::plugin)
            .add_systems(Leave, |mut what_if: ResMut<WhatIf>| what_if.clear())
            .configure_sets(Update, (Phase::Input, Phase::Time, Phase::Show).chain())
            .add_systems(
                Update,
                (flow.run_if(time_passes).run_if(time_is_seen), collect).in_set(Phase::Time),
            );
    }
}

/// A moment worth looking at.
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    pub years: i64,
    /// Month and day, from 1.
    pub date: [i64; 2],
    pub hour: i64,
    /// Or the next day it rains at that hour.
    pub rain: bool,
}

impl Moment {
    fn reach<S>(self, sim: &mut S, run: impl Fn(&mut S, Tick), dry: impl Fn(&S) -> bool) {
        let [month, day] = self.date;
        let days = self.years * YEAR + (month - 1) * MONTH + (day - 1) * DAY;
        run(sim, days + self.hour * HOUR);
        let mut days = 0;
        while self.rain && dry(sim) && days < 360 {
            run(sim, DAY);
            days += 1;
        }
    }
}

fn is_dry(world: &World) -> bool {
    world.weather.rain_um_h == 0
}

/// `world_in` the valley.
pub fn world_at(seed: u64, years: i64, date: [i64; 2], hour: i64, rain: bool) -> Sim {
    let moment = Moment {
        years,
        date,
        hour,
        rain,
    };
    world_in(Homeland::Valley, seed, moment)
}

/// A land by itself, without gods, brought to a moment.
pub fn world_in(homeland: Homeland, seed: u64, moment: Moment) -> Sim {
    world_among(homeland, seed, moment, WithGods::Off)
}

/// The same, with or without gods.
pub fn world_among(homeland: Homeland, seed: u64, moment: Moment, gods: WithGods) -> Sim {
    world_bound(homeland, seed, moment, gods, Bonds::Off)
}

/// The land as a player founds it, where people make friends, love and feud.
pub fn new_world(homeland: Homeland, seed: u64, moment: Moment, gods: WithGods) -> Sim {
    world_bound(homeland, seed, moment, gods, Bonds::On)
}

fn world_bound(homeland: Homeland, seed: u64, moment: Moment, gods: WithGods, ties: Bonds) -> Sim {
    let mut sim = Sim::found_among(homeland, seed, Tradition::Living, gods).with_ties(ties);
    moment.reach(&mut sim, Sim::advance, |sim| is_dry(sim.world()));
    sim
}

/// The four lands and their roads, without gods, brought to a moment; the rain
/// is that of `homeland`.
pub fn realm_in(homeland: Homeland, seed: u64, moment: Moment) -> Realm {
    realm_among(homeland, seed, moment, WithGods::Off)
}

/// The same, with or without gods.
pub fn realm_among(homeland: Homeland, seed: u64, moment: Moment, gods: WithGods) -> Realm {
    realm_bound(homeland, seed, moment, gods, Bonds::Off)
}

/// The four lands as a player founds them, where people make friends, love and feud.
pub fn new_realm(homeland: Homeland, seed: u64, moment: Moment, gods: WithGods) -> Realm {
    realm_bound(homeland, seed, moment, gods, Bonds::On)
}

fn realm_bound(
    homeland: Homeland,
    seed: u64,
    moment: Moment,
    gods: WithGods,
    ties: Bonds,
) -> Realm {
    let realm = Realm::found_among(seed, Tradition::Living, Roads::Open, gods);
    let mut realm = realm.with_ties(ties);
    let run = |realm: &mut Realm, ticks| realm.advance_on(THREADS, ticks);
    moment.reach(&mut realm, run, |realm| is_dry(realm.land(homeland)));
    realm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_founded_to_be_played_always_has_ties() {
        let moment = || Moment {
            years: 0,
            date: [5, 1],
            hour: 7,
            rain: false,
        };
        for gods in [WithGods::On, WithGods::Off] {
            for land in Homeland::ALL {
                let sim = new_world(land, 1, moment(), gods);
                assert!(sim.world().ties.is_some(), "{land} alone");
            }
            let realm = new_realm(Homeland::Snow, 1, moment(), gods);
            assert!(realm.lands().iter().all(|w| w.ties.is_some()));
        }
    }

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
    fn only_a_held_land_can_be_shown() {
        let mut t = Timeline::new(Sim::new(1));
        assert_eq!(t.lands().collect::<Vec<_>>(), [Homeland::Valley]);
        assert!(!t.show(Homeland::Desert) && !t.show(Homeland::Valley));
        assert!(t.world_of(Homeland::Desert).is_none());
        assert_eq!((t.visit(), t.shown()), (0, Homeland::Valley));

        let realm = Realm::found(1, Tradition::Living, Roads::Open);
        let mut t = Timeline::holding(Held::Realm(Box::new(realm)), 0);
        assert!(t.show(Homeland::Snow) && !t.show(Homeland::Snow));
        assert_eq!((t.visit(), t.shown()), (1, Homeland::Snow));
        assert_eq!(t.valley().homeland, Homeland::Snow);
        t.command(Command::Drought { years: 1 });
        t.skip(DAY);
        let commands = |land| t.world_of(land).map(|w| w.events.len());
        assert!(commands(Homeland::Snow) > commands(Homeland::Desert));
        assert!(
            Homeland::ALL
                .iter()
                .all(|l| t.world_of(*l).is_some_and(|w| w.tick == DAY))
        );
    }

    #[test]
    fn what_if_leaves_the_live_world_alone() {
        let sim = world_at(7, 2, [1, 1], 0, false);
        let before = sim.hash();
        let held = Held::Land(Box::new(sim.clone()));
        let drought = Command::Drought { years: 2 };
        let diff = explore(held, Homeland::Valley, drought, 3).expect("a diff");
        assert_eq!(sim.hash(), before);
        assert_eq!(diff.rows.len(), 36);
        assert!(
            diff.rows
                .iter()
                .any(|r| r.a.granary_grams != r.b.granary_grams)
        );
    }

    /// A drought in one land is asked about there, and its neighbours feel it.
    #[test]
    fn what_if_knows_the_neighbours() {
        let realm = Realm::found(7, Tradition::Living, Roads::Open);
        let held = Held::Realm(Box::new(realm));
        let drought = Command::Drought { years: 2 };
        let of = |land| explore(held.clone(), land, drought, 3).expect("a diff");
        for land in [Homeland::Valley, Homeland::Woods] {
            let diff = of(land);
            assert_eq!(diff.rows.len(), 36, "{land}");
            assert!(diff.rows.iter().any(|r| r.a != r.b), "{land}");
        }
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
