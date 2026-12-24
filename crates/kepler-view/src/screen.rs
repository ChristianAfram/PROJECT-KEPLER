//! Which screen is up, and whether the interface over the world is shown.

use bevy::prelude::*;

use crate::keys::{Act, Acts};
use crate::moving::Moving;
use crate::settings::Settings;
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
    mut roots: Query<&mut Node, With<SlotRoot>>,
) {
    let behind_title = *screen == Screen::Title || moving.is_some_and(|m| m.between_worlds());
    let display = if behind_title || bare.0 {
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

/// The world behind the title, drifting past.
fn drift(
    time: Res<Time<Real>>,
    settings: Option<Res<Settings>>,
    rig: Option<ResMut<crate::camera::Rig>>,
) {
    let Some(mut rig) = rig else { return };
    if settings.is_none_or(|s| !s.calm) {
        rig.goal.yaw += 0.012 * time.delta_secs().min(0.1);
    }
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
                    escape.in_set(crate::bridge::Phase::Input),
                    drift
                        .run_if(|screen: Res<Screen>| *screen == Screen::Title)
                        .before(crate::bridge::Phase::Show),
                    show_panels.after(crate::bridge::Phase::Show),
                ),
            );
    }
}
