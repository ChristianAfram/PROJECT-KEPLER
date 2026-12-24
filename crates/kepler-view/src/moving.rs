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
//! directly; everything follows it.

use std::time::Instant;

use bevy::ecs::component::Mutable;
use bevy::ecs::schedule::{IntoScheduleConfigs, ScheduleLabel};
use bevy::ecs::system::ScheduleSystem;
use bevy::prelude::*;
use kepler_sim::Homeland;

use crate::bridge::{Phase, Timeline};
use crate::scans::Scans;
use crate::ui::{Selection, label, theme};

/// Builds what belongs to the shown land.
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Arrive;

/// Forgets what was about the land just left. Not run at startup.
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Leave;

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

struct Veil {
    panel: Entity,
    land: Homeland,
    frames: u8,
}

/// Where the move stands.
#[derive(Resource, Default)]
pub struct Moving {
    /// The visit whose things are standing.
    built: u32,
    veil: Option<Veil>,
    /// When the building of a move began, to report how long it stalled.
    since: Option<Instant>,
}

impl Moving {
    /// The picture is of a land, not of the panel or of the land being left.
    pub fn settled(&self, travel: &Travel) -> bool {
        self.veil.is_none() && travel.to.is_none()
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
    app.add_systems(Arrive, systems)
}

fn name(land: Homeland) -> String {
    let mut name = land.to_string();
    name[..1].make_ascii_uppercase();
    name
}

fn cover(world: &mut World, land: Homeland, frames: u8) {
    let old = world.resource_mut::<Moving>().veil.take();
    if let Some(old) = old {
        world.despawn(old.panel);
    }
    let panel = world
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(theme::PANEL.with_alpha(1.0)),
            GlobalZIndex(100),
            children![label(name(land), 28.0, theme::INK)],
        ))
        .id();
    world.resource_mut::<Moving>().veil = Some(Veil {
        panel,
        land,
        frames,
    });
}

fn go(world: &mut World) {
    if let Some(to) = world.resource::<Travel>().to {
        let timeline = world.resource::<Timeline>();
        let elsewhere = to != timeline.shown() && timeline.world_of(to).is_some();
        let up = world.resource::<Moving>().veil.as_ref();
        match up.filter(|veil| veil.land == to).map(|veil| veil.frames) {
            None if elsewhere => cover(world, to, BEFORE),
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
    moving.built = visit;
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
    cover(world, land, AFTER);
}

/// Take the panel away once the land behind it is dressed.
fn uncover(
    mut commands: Commands,
    timeline: Res<Timeline>,
    travel: Res<Travel>,
    scans: Option<Res<Scans>>,
    server: Option<Res<AssetServer>>,
    mut moving: ResMut<Moving>,
) {
    if let Some(since) = moving.since.take() {
        info!(
            "moved to the {}: building stalled for {:.0} ms",
            timeline.shown(),
            since.elapsed().as_secs_f64() * 1000.0
        );
    }
    if travel.to.is_some() {
        return;
    }
    let loading = scans
        .zip(server)
        .is_some_and(|(scans, server)| scans.loaded(&server) == Ok(false));
    let Some(veil) = &mut moving.veil else { return };
    if loading {
        return;
    }
    if veil.frames > 0 {
        veil.frames -= 1;
        return;
    }
    commands.entity(veil.panel).despawn();
    moving.veil = None;
}

pub struct MovingPlugin;

impl Plugin for MovingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Travel>()
            .init_resource::<Moving>()
            .configure_sets(Arrive, (ArriveSet::Scans, ArriveSet::Build).chain())
            .add_systems(PreStartup, |world: &mut World| {
                let _ = world.try_run_schedule(Arrive);
            })
            .add_systems(Update, go.after(Phase::Input).before(Phase::Time))
            .add_systems(Last, uncover);
    }
}
