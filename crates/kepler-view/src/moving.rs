//! Going from one land to another.
//!
//! Whatever belongs to the land on screen is built by systems in [`Arrive`],
//! which runs at startup and after every change, and is let go in between:
//! entities carry [`OfLand`] and are despawned, resources are reset by systems
//! in [`Leave`], and a system's own memory is kept in [`Visited`]. A dark panel
//! with the land's name covers the picture until what it needs has loaded.
//!
//! The interface asks for a land with [`Travel`], so that the panel is up before
//! the building stalls the frame. [`Timeline::show`] may also be called
//! directly; everything follows it. Another world comes the same way, once
//! [`Worlds`] has it ready.
//!
//! A village of a world of many is put together behind the planet's picture instead,
//! with no panel: what stands of the last one goes a little at a time, and then each
//! frame takes one step of [`Arrive`], see [`Moving::slowly`].

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use bevy::ecs::component::Mutable;
use bevy::ecs::schedule::{IntoScheduleConfigs, ScheduleLabel};
use bevy::ecs::system::ScheduleSystem;
use bevy::input::InputSystems;
use bevy::input::keyboard::KeyboardInput;
use bevy::input_focus::InputFocusSystems;
use bevy::prelude::*;
use bevy::render::render_resource::PipelineCache;
use bevy::render::{Render, RenderApp, RenderSystems};
use kepler_sim::Homeland;

use crate::bridge::worlds::{Worlds, step_in};
use crate::bridge::{Phase, Timeline};
use crate::capture::Capture;
use crate::keys::{Act, Keys};
use crate::scans::Scans;
use crate::screen::Screen;
use crate::settings::Settings;
use crate::ui::look::{Vanish, capitals, thread};
use crate::ui::{Selection, label, theme};

/// Seconds the panel of a move takes to fade.
const VANISH_S: f32 = 0.9;

/// Builds what belongs to the shown land.
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Arrive;

/// Forgets what was about the land just left. Not run at startup.
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Leave;

/// How many steps [`Arrive`] has, and which of them is to run alone: on the way down
/// to a village they are taken one in a frame. `None` runs them all.
#[derive(Resource, Default)]
struct Steps {
    many: usize,
    only: Option<usize>,
}

/// Order within [`Arrive`].
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ArriveSet {
    Scans,
    Build,
}

/// Frames the panel is on screen before the building starts: the renderer runs
/// one frame behind.
const BEFORE: u8 = 2;
/// Frames drawn behind the panel once everything has loaded.
const AFTER: u8 = 3;
/// Longest the panel waits for the graphics card to prepare its programs, for
/// one that can never be prepared must not lock the player out.
const PATIENCE: Duration = Duration::from_secs(30);

/// On every entity that goes with its land, by the visit it was made in.
/// Children go with their parents and need none.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OfLand(pub u32);

impl OfLand {
    pub fn of(timeline: &Timeline) -> Self {
        Self(timeline.visit())
    }
}

/// A system's memory of the shown land, empty again after a change.
#[derive(Default)]
pub struct Visited<T> {
    visit: u32,
    value: T,
}

impl<T: Default> Visited<T> {
    pub fn of(&mut self, timeline: &Timeline) -> &mut T {
        if self.visit != timeline.visit() {
            self.visit = timeline.visit();
            self.value = T::default();
        }
        &mut self.value
    }
}

/// The land the player asked for, and what to look into there.
#[derive(Resource, Default)]
pub struct Travel {
    to: Option<Homeland>,
    then: Selection,
}

impl Travel {
    pub fn to(&mut self, land: Homeland) {
        self.see(land, Selection::None);
    }

    /// Follow a link into another land.
    pub fn see(&mut self, land: Homeland, then: Selection) {
        self.to = Some(land);
        self.then = then;
    }
}

/// What the panel covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Under {
    Land(Homeland),
    /// Another world is on its way.
    World,
}

struct Veil {
    panel: Entity,
    under: Under,
    frames: u8,
    since: Instant,
}

/// How many programs of the graphics card are still being prepared, told by the
/// renderer. Until then things are missing from the picture.
#[derive(Resource, Clone, Default)]
pub(crate) struct Unprepared(Arc<AtomicUsize>);

impl Unprepared {
    pub fn is_ready(&self) -> bool {
        self.0.load(Ordering::Relaxed) == 0
    }
}

fn tell_unprepared(cache: Option<Res<PipelineCache>>, told: Res<Unprepared>) {
    let waiting = cache.map_or(0, |c| c.waiting_pipelines().count());
    told.0.store(waiting, Ordering::Relaxed);
}

/// The second line on the panel, about how far another world has come.
#[derive(Component)]
struct Progress;

/// Where the move stands.
#[derive(Resource, Default)]
pub struct Moving {
    /// The visit whose things are standing.
    built: u32,
    veil: Option<Veil>,
    /// When the building of a move began, to report how long it stalled.
    since: Option<Instant>,
    /// The panel is up for a world that is not here yet.
    waiting: bool,
    slow: Option<Slow>,
    /// All was taken down, and nothing is to be put up until somebody comes again.
    empty: bool,
}

/// A land that is changed behind another picture.
#[derive(Default)]
struct Slow {
    left: bool,
    /// Entities of the old one that still stand.
    old: Vec<Entity>,
    step: usize,
    /// Only take down, and build nothing.
    clears: bool,
    /// The longest that one frame was held up by it, milliseconds.
    longest: f64,
}

/// There is a land, and it is not half built.
pub(crate) fn stands(moving: Option<Res<Moving>>) -> bool {
    moving.is_none_or(|m| !m.is_slow() && !m.empty)
}

/// What a frame may spend on taking the old land down.
const TAKING_DOWN: Duration = Duration::from_millis(2);

impl Moving {
    /// The picture is of a land, not of the panel or of the land being left.
    pub fn settled(&self, travel: &Travel) -> bool {
        self.veil.is_none() && travel.to.is_none() && self.slow.is_none()
    }

    /// Build the land now shown behind the picture of the planet, a step in a frame.
    pub(crate) fn slowly(&mut self) {
        (self.slow, self.empty) = (Some(Slow::default()), false);
    }

    /// Take down what stands and build nothing in its place.
    pub(crate) fn clear(&mut self) {
        self.slow = Some(Slow {
            clears: true,
            ..default()
        });
    }

    pub(crate) fn is_slow(&self) -> bool {
        self.slow.is_some()
    }

    /// Have the shown land built again behind the panel, as when it is new.
    pub(crate) fn again(&mut self) {
        (self.built, self.slow) = (u32::MAX, None);
    }

    /// The panel is up: nobody sees what a key would do.
    pub fn covered(&self) -> bool {
        self.veil.is_some()
    }

    /// Another world is on its way or being dressed.
    pub fn between_worlds(&self) -> bool {
        matches!(&self.veil, Some(veil) if veil.under == Under::World)
    }
}

/// Reset a resource that is about the land just left.
pub fn forget<T: Resource<Mutability = Mutable> + Default>(mut about: ResMut<T>) {
    *about = T::default();
}

/// Add systems that build things of the shown land.
pub fn on_arrival<M>(
    app: &mut App,
    systems: impl IntoScheduleConfigs<ScheduleSystem, M>,
) -> &mut App {
    if !app.is_plugin_added::<MovingPlugin>() {
        app.add_plugins(MovingPlugin);
    }
    let mut steps = app.world_mut().resource_mut::<Steps>();
    let step = steps.many;
    steps.many += 1;
    let its_turn = move |steps: Res<Steps>| steps.only.is_none_or(|only| only == step);
    app.add_systems(Arrive, systems.run_if(its_turn))
}

/// Take one step of [`Arrive`]. Whether there was one left to take.
fn step(world: &mut World, n: usize) -> bool {
    if n >= world.resource::<Steps>().many {
        return false;
    }
    let since = Instant::now();
    world.resource_mut::<Steps>().only = Some(n);
    let _ = world.try_run_schedule(Arrive);
    world.resource_mut::<Steps>().only = None;
    let took = since.elapsed().as_secs_f64() * 1000.0;
    debug!("step {n} of arriving took {took:.1} ms");
    true
}

fn cover(world: &mut World, under: Under, frames: u8) {
    let old = world.resource_mut::<Moving>().veil.take();
    if let Some(old) = old {
        world.despawn(old.panel);
    }
    let title = match under {
        Under::Land(land) => land.profile().place.to_string(),
        Under::World => "KEPLER".into(),
    };
    let panel = world
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                row_gap: px(14),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgb(0.022, 0.025, 0.030)),
            GlobalZIndex(100),
            children![
                capitals(&title, 40.0, theme::INK),
                thread(260.0, true),
                (Progress, label("", theme::BODY, theme::QUIET)),
            ],
        ))
        .id();
    world.resource_mut::<Moving>().veil = Some(Veil {
        panel,
        under,
        frames,
        since: Instant::now(),
    });
}

/// Cover the picture while another world is on its way, and put it on screen
/// once it is here.
fn change_worlds(world: &mut World) {
    let Some(worlds) = world.get_resource::<Worlds>() else {
        return;
    };
    let (coming, ready) = (worlds.is_opening(), worlds.is_ready());
    let up = world.resource::<Moving>().veil.as_ref();
    match up.map(|veil| (veil.under, veil.frames)) {
        _ if !coming => {
            // It could not be opened: back to where the player was.
            let built = world.resource::<Moving>().built == world.resource::<Timeline>().visit();
            let mut moving = world.resource_mut::<Moving>();
            if built && moving.waiting {
                moving.waiting = false;
                if let Some(veil) = &mut moving.veil {
                    veil.frames = 0;
                }
            }
        }
        Some((Under::World, frames)) if world.resource::<Moving>().waiting => {
            if frames > 0 {
                if let Some(veil) = &mut world.resource_mut::<Moving>().veil {
                    veil.frames -= 1;
                }
            } else if ready {
                world.resource_mut::<Moving>().waiting = false;
                world.resource_mut::<Moving>().since = Some(Instant::now());
                *world.resource_mut::<Travel>() = Travel::default();
                step_in(world);
            }
        }
        _ => {
            world.resource_mut::<Moving>().waiting = true;
            cover(world, Under::World, BEFORE);
        }
    }
}

/// Keys pressed at the panel are for nothing behind it, but for those that ask
/// for another land.
fn hold_keys(
    moving: Res<Moving>,
    keys: Option<Res<Keys>>,
    pressed: Option<ResMut<ButtonInput<KeyCode>>>,
    typed: Option<ResMut<Messages<KeyboardInput>>>,
) {
    if !moving.covered() {
        return;
    }
    if let Some(mut typed) = typed {
        typed.clear();
    }
    let Some(mut pressed) = pressed else { return };
    let lands = [Act::Land1, Act::Land2, Act::Land3, Act::Land4];
    let asks = |key| {
        keys.as_ref()
            .is_some_and(|keys| lands.iter().any(|act| keys.of(*act) == key))
    };
    let others: Vec<_> = pressed.get_just_pressed().copied().collect();
    for key in others.into_iter().filter(|key| !asks(*key)) {
        pressed.clear_just_pressed(key);
    }
}

/// Run condition: no time passes that a player cannot see.
pub fn time_is_seen(moving: Option<Res<Moving>>, capture: Option<Res<Capture>>) -> bool {
    let watched = capture.is_some_and(|c| c.frames.is_none());
    !(watched && moving.is_some_and(|m| m.covered()))
}

/// Someone is watching, who should not see the first land being put together.
pub(crate) fn cover_first(world: &mut World) {
    let watched = world.get_resource::<Capture>();
    if watched.is_none_or(|c| c.frames.is_some()) || world.resource::<Moving>().veil.is_some() {
        return;
    }
    let screen = world.get_resource::<Screen>();
    let under = if matches!(screen, Some(Screen::Title | Screen::Planet)) {
        Under::World
    } else {
        Under::Land(world.resource::<Timeline>().shown())
    };
    cover(world, under, AFTER);
}

fn tell_progress(
    worlds: Option<Res<Worlds>>,
    unprepared: Res<Unprepared>,
    mut texts: Query<&mut Text, With<Progress>>,
) {
    let Some((words, done)) = worlds.as_ref().and_then(|w| w.opening()) else {
        if unprepared.0.load(Ordering::Relaxed) > 0 {
            for mut text in &mut texts {
                text.set_if_neq(Text("Preparing the picture".into()));
            }
        }
        return;
    };
    let words = match (done * 100.0).round() {
        0.0 => words.to_string(),
        percent => format!("{words}, {percent} %"),
    };
    for mut text in &mut texts {
        text.set_if_neq(Text(words.clone()));
    }
}

/// One frame's share of a change that nobody is to see.
fn go_slowly(world: &mut World, mut slow: Slow) {
    let since = Instant::now();
    let mut done = false;
    if !slow.left {
        slow.left = true;
        let _ = world.try_run_schedule(Leave);
        let mut old = world.query_filtered::<Entity, With<OfLand>>();
        slow.old = old.iter(world).collect();
    } else if !slow.old.is_empty() {
        while since.elapsed() < TAKING_DOWN
            && let Some(entity) = slow.old.pop()
        {
            // A parent may have taken it along already.
            if let Ok(entity) = world.get_entity_mut(entity) {
                entity.despawn();
            }
        }
    } else if slow.clears {
        done = true;
    } else {
        done = !step(world, slow.step);
        slow.step += 1;
    }
    slow.longest = slow.longest.max(since.elapsed().as_secs_f64() * 1000.0);
    if done {
        if !slow.clears {
            world.resource_mut::<Timeline>().look_again();
        }
        info!(
            "{} steps behind the planet's picture, the longest {:.0} ms",
            slow.step.saturating_sub(1),
            slow.longest
        );
        let visit = world.resource::<Timeline>().visit();
        let mut moving = world.resource_mut::<Moving>();
        (moving.built, moving.empty) = (visit, slow.clears);
    } else {
        world.resource_mut::<Moving>().slow = Some(slow);
    }
}

fn go(world: &mut World) {
    if let Some(slow) = world.resource_mut::<Moving>().slow.take() {
        go_slowly(world, slow);
        return;
    }
    change_worlds(world);
    if world.resource::<Moving>().waiting {
        return;
    }
    if let Some(to) = world.resource::<Travel>().to {
        let timeline = world.resource::<Timeline>();
        let elsewhere = to != timeline.shown() && timeline.world_of(to).is_some();
        let up = world.resource::<Moving>().veil.as_ref();
        match up
            .filter(|veil| veil.under == Under::Land(to))
            .map(|veil| veil.frames)
        {
            None if elsewhere => cover(world, Under::Land(to), BEFORE),
            Some(frames) if frames > 0 && elsewhere => {
                if let Some(veil) = &mut world.resource_mut::<Moving>().veil {
                    veil.frames -= 1;
                }
            }
            _ => {
                world.resource_mut::<Travel>().to = None;
                let since = Instant::now();
                if world.resource_mut::<Timeline>().show(to) {
                    world.resource_mut::<Moving>().since = Some(since);
                }
            }
        }
    }

    let (visit, land) = {
        let timeline = world.resource::<Timeline>();
        (timeline.visit(), timeline.shown())
    };
    if world.resource::<Moving>().built == visit {
        return;
    }
    let mut moving = world.resource_mut::<Moving>();
    (moving.built, moving.empty) = (visit, false);
    moving.since.get_or_insert_with(Instant::now);
    let _ = world.try_run_schedule(Leave);
    let mut old = world.query_filtered::<Entity, With<OfLand>>();
    let old: Vec<_> = old.iter(world).collect();
    for entity in old {
        // A parent may have taken it along already.
        if let Ok(entity) = world.get_entity_mut(entity) {
            entity.despawn();
        }
    }
    let _ = world.try_run_schedule(Arrive);
    // After `Leave`, which clears what was selected in the old land.
    let then = std::mem::take(&mut world.resource_mut::<Travel>().then);
    if then != Selection::None {
        world.insert_resource(then);
    }
    let title = world.get_resource::<Screen>() == Some(&Screen::Title);
    let under = match &world.resource::<Moving>().veil {
        Some(veil) if veil.under == Under::World => Under::World,
        // The game itself comes up.
        None if title => Under::World,
        _ => Under::Land(land),
    };
    cover(world, under, AFTER);
}

/// Take the panel away once the land behind it is dressed.
fn uncover(
    mut commands: Commands,
    timeline: Res<Timeline>,
    travel: Res<Travel>,
    scans: Option<Res<Scans>>,
    server: Option<Res<AssetServer>>,
    settings: Option<Res<Settings>>,
    capture: Option<Res<Capture>>,
    unprepared: Res<Unprepared>,
    mut moving: ResMut<Moving>,
) {
    if let Some(since) = moving.since.take() {
        info!(
            "moved to the {}: building stalled for {:.0} ms",
            timeline.shown(),
            since.elapsed().as_secs_f64() * 1000.0
        );
    }
    if travel.to.is_some() || moving.waiting {
        return;
    }
    let loading = scans
        .zip(server)
        .is_some_and(|(scans, server)| scans.loaded(&server) == Ok(false));
    let Some(veil) = &mut moving.veil else { return };
    let unprepared = unprepared.0.load(Ordering::Relaxed) > 0;
    if loading || (unprepared && veil.since.elapsed() < PATIENCE) {
        return;
    }
    if veil.frames > 0 {
        veil.frames -= 1;
        return;
    }
    let took = veil.since.elapsed().as_secs_f64();
    if unprepared {
        warn!("shown after {took:.1} s, although not all of the picture is ready");
    } else {
        info!("the picture was ready after {took:.1} s");
    }
    let mut panel = commands.entity(veil.panel);
    // The pictures of an unattended run are of the world alone.
    let softly = settings.is_some_and(|s| !s.calm) && capture.is_some_and(|c| c.frames.is_none());
    if softly {
        panel.insert((Vanish::within(VANISH_S), Pickable::IGNORE));
    } else {
        panel.despawn();
    }
    moving.veil = None;
}

pub struct MovingPlugin;

impl Plugin for MovingPlugin {
    fn build(&self, app: &mut App) {
        let unprepared = Unprepared::default();
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .insert_resource(unprepared.clone())
                .add_systems(Render, tell_unprepared.in_set(RenderSystems::Cleanup));
        }
        app.insert_resource(unprepared)
            .init_resource::<Travel>()
            .init_resource::<Steps>()
            .init_resource::<Moving>()
            .configure_sets(Arrive, (ArriveSet::Scans, ArriveSet::Build).chain())
            .add_systems(PostStartup, cover_first)
            .add_systems(
                PreUpdate,
                hold_keys
                    .after(InputSystems)
                    .before(InputFocusSystems::Dispatch),
            )
            // What draws a land rests while that land is changed a step at a time.
            .configure_sets(Update, Phase::Show.run_if(stands))
            .add_systems(PreStartup, |world: &mut World| {
                let _ = world.try_run_schedule(Arrive);
            })
            .add_systems(
                Update,
                (go, tell_progress)
                    .chain()
                    .after(Phase::Input)
                    .before(Phase::Time),
            )
            .add_systems(Last, uncover);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_stays_until_the_graphics_card_is_ready() {
        let mut app = App::new();
        app.insert_resource(Timeline::of(kepler_sim::Sim::new(7)))
            .init_resource::<Selection>()
            .init_resource::<Capture>()
            .add_plugins(MovingPlugin);
        let told = app.world().resource::<Unprepared>().clone();
        let up = |app: &App| app.world().resource::<Moving>().veil.is_some();
        told.0.store(3, Ordering::Relaxed);
        for _ in 0..20 {
            app.update();
            assert!(up(&app));
        }
        told.0.store(0, Ordering::Relaxed);
        for _ in 0..=AFTER {
            app.update();
        }
        assert!(!up(&app));
    }
}
