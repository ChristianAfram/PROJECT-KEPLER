//! The name of a land across the picture for a moment, on arriving there.

use bevy::prelude::*;

use super::life::Life;
use super::look::{Solid, Vanish, capitals, on_picture};
use super::{label, theme};
use crate::bridge::{Phase, Timeline};
use crate::capture::Capture;
use crate::moving::{Moving, OfLand, Travel, on_arrival};
use crate::screen::{Bare, Screen};

/// Seconds until it shows, while it comes, while it stays and while it goes.
const WAIT_S: f32 = 0.7;
const COME_S: f32 = 1.1;
const STAY_S: f32 = 2.6;
const GO_S: f32 = 1.4;

#[derive(Component, Default)]
struct PlaceName {
    age: f32,
}

/// How solid the name is at this age, and `None` when it is over.
fn solid(age: f32) -> Option<f32> {
    let smooth = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let left = WAIT_S + COME_S + STAY_S + GO_S - age;
    (left > 0.0).then(|| smooth((age - WAIT_S) / COME_S).min(smooth(left / GO_S)))
}

fn spawn(
    mut commands: Commands,
    timeline: Res<Timeline>,
    screen: Option<Res<Screen>>,
    capture: Option<Res<Capture>>,
    life: Option<Res<Life>>,
) {
    // Pictures of an unattended run are of the world.
    let unattended = capture.is_none_or(|c| c.frames.is_some());
    let living = life.is_some_and(|l| l.on());
    if unattended || living || screen.is_some_and(|s| *s == Screen::Title) {
        return;
    }
    let world = timeline.world();
    let under = format!(
        "{}, year {}. {} people live here.",
        match timeline.date().season() {
            kepler_sim::clock::Season::Spring => "Spring",
            kepler_sim::clock::Season::Summer => "Summer",
            kepler_sim::clock::Season::Autumn => "Autumn",
            kepler_sim::clock::Season::Winter => "Winter",
        },
        timeline.date().year,
        world.residents.len()
    );
    commands.spawn((
        OfLand::of(&timeline),
        PlaceName::default(),
        Solid(0.0),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            top: percent(24),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(6),
            ..default()
        },
        GlobalZIndex(5),
        Pickable::IGNORE,
        children![
            (
                capitals(world.homeland.profile().place, 52.0, theme::INK),
                on_picture(),
                Pickable::IGNORE,
            ),
            (
                label(under, theme::TITLE, theme::INK),
                on_picture(),
                Pickable::IGNORE,
            ),
        ],
    ));
}

fn pass(
    mut commands: Commands,
    time: Res<Time<Real>>,
    moving: Res<Moving>,
    travel: Res<Travel>,
    screen: Option<Res<Screen>>,
    bare: Option<Res<Bare>>,
    veils: Query<(), With<Vanish>>,
    mut names: Query<(Entity, &mut PlaceName, &mut Solid)>,
) {
    let away = screen.is_some_and(|s| *s != Screen::Playing) || bare.is_some_and(|b| b.0);
    for (entity, mut name, mut shown) in &mut names {
        // First the panel of the move goes, which bears the same name.
        if veils.is_empty() && moving.settled(&travel) {
            name.age += time.delta_secs().min(0.1);
        }
        match solid(name.age).filter(|_| !away) {
            Some(now) => shown.0 = now,
            None => commands.entity(entity).despawn(),
        }
    }
}

pub(super) struct PlacePlugin;

impl Plugin for PlacePlugin {
    fn build(&self, app: &mut App) {
        on_arrival(app, spawn).add_systems(Update, pass.in_set(Phase::Show));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_comes_stays_and_goes() {
        assert_eq!(solid(0.0), Some(0.0));
        assert_eq!(solid(WAIT_S + COME_S + 0.1), Some(1.0));
        assert!(solid(WAIT_S + COME_S + STAY_S + GO_S * 0.5).unwrap() < 0.6);
        assert_eq!(solid(WAIT_S + COME_S + STAY_S + GO_S + 0.01), None);
    }
}
