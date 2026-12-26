//! Which screen is up, and whether the interface over the world is shown.

use bevy::prelude::*;

use crate::bridge::Timeline;
use crate::camera::Rig;
use crate::camera::outlook::{self, Shot};
use crate::capture::Capture;
use crate::keys::{Act, Acts};
use crate::moving::{Moving, Visited};
use crate::settings::Settings;
use crate::ui::life::Life;
use crate::ui::{Selection, SlotRoot};

/// Without this resource, as in most tests, the world is being played.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    /// The title: a world lives behind it, nobody plays it and nobody keeps it.
    Title,
    #[default]
    Playing,
    /// A menu is open and time stands still.
    Paused,
}

/// Run condition: the player's keys and clicks go to the world.
pub fn playing(screen: Option<Res<Screen>>) -> bool {
    screen.is_none_or(|s| *s == Screen::Playing)
}

/// Run condition: time passes, played or behind the title.
pub fn time_passes(screen: Option<Res<Screen>>) -> bool {
    screen.is_none_or(|s| *s != Screen::Paused)
}

/// Panels put away, to look at the world alone.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bare(pub bool);

/// When Escape closes what is inspected, or opens the menu. Whatever it closes
/// first takes the press before this.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Leading;

/// Escape closes the innermost thing: bare view, then what is inspected, then
/// it opens the menu. The menus handle it themselves while they are up.
fn escape(
    acts: Acts,
    mut screen: ResMut<Screen>,
    mut bare: ResMut<Bare>,
    mut selection: ResMut<Selection>,
) {
    if acts.just(Act::Bare) {
        bare.0 = !bare.0;
    }
    if !acts.escape() {
        return;
    }
    if bare.0 {
        bare.0 = false;
    } else if *selection != Selection::None {
        *selection = Selection::None;
    } else {
        *screen = Screen::Paused;
    }
}

fn show_panels(
    screen: Res<Screen>,
    bare: Res<Bare>,
    moving: Option<Res<Moving>>,
    life: Option<Res<Life>>,
    mut roots: Query<&mut Node, With<SlotRoot>>,
) {
    let behind_title = *screen == Screen::Title || moving.is_some_and(|m| m.between_worlds());
    // Whoever lives a life sees nothing of the god's.
    let living = life.is_some_and(|l| l.on());
    let display = if behind_title || bare.0 || living {
        Display::None
    } else {
        Display::Flex
    };
    for mut node in &mut roots {
        if node.display != display {
            node.display = display;
        }
    }
}

/// The world behind the title: a few slow shots, one after the other. Those who
/// asked for less motion, and unattended runs, have the first of them standing.
fn drift(
    time: Res<Time<Real>>,
    timeline: Option<Res<Timeline>>,
    settings: Option<Res<Settings>>,
    plan: Option<Res<Capture>>,
    rig: Option<ResMut<Rig>>,
    mut shots: Local<Visited<Option<(Vec<Shot>, f32)>>>,
) {
    let (Some(mut rig), Some(timeline)) = (rig, timeline) else {
        return;
    };
    let (shots, spent) = shots
        .of(&timeline)
        .get_or_insert_with(|| (outlook::shots(timeline.valley()).into(), 0.0));
    let still = settings.is_some_and(|s| s.calm) || plan.is_some_and(|p| p.frames.is_some());
    if still {
        if let Some(first) = shots.first() {
            rig.show(first.from.towards(first.to, 0.5), 1.0);
        }
        return;
    }
    let (view, light) = outlook::title(shots, *spent);
    *spent += time.delta_secs().min(0.05);
    rig.show(view, light);
}

pub struct ScreenPlugin;

impl Plugin for ScreenPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Screen>()
            .init_resource::<Bare>()
            .configure_sets(Update, crate::bridge::Phase::Input.run_if(playing))
            .add_systems(
                Update,
                (
                    escape.in_set(crate::bridge::Phase::Input).in_set(Leading),
                    drift
                        .run_if(|screen: Res<Screen>| *screen == Screen::Title)
                        .before(crate::bridge::Phase::Show),
                    show_panels.after(crate::bridge::Phase::Show),
                ),
            );
    }
}
