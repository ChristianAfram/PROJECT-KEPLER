//! The row of lands in the top bar, and F1 to F4. Only when there is more than
//! one.

use bevy::prelude::*;
use bevy::ui_widgets::{Activate, observe};
use kepler_sim::Homeland;

use super::look::{Tip, tab};
use super::{Active, theme};
use crate::bridge::Timeline;
use crate::keys::{Act, Acts};
use crate::moving::{OfLand, Travel};

const KEYS: [Act; 4] = [Act::Land1, Act::Land2, Act::Land3, Act::Land4];
const NAMES: [(Homeland, &str); 4] = [
    (Homeland::Valley, "Valley"),
    (Homeland::Desert, "Desert"),
    (Homeland::Woods, "Woods"),
    (Homeland::Snow, "Snow"),
];

#[derive(Component)]
pub(super) struct LandButton(Homeland);

/// Where the row goes in the top bar.
#[derive(Component)]
pub(super) struct LandRow;

/// Built anew with every land, as another world may hold others.
pub(super) fn spawn(
    mut commands: Commands,
    timeline: Res<Timeline>,
    line: Query<Entity, With<LandRow>>,
) {
    let Ok(line) = line.single() else { return };
    if timeline.lands().count() < 2 {
        return;
    }
    let row = commands
        .spawn((
            OfLand::of(&timeline),
            Node {
                column_gap: px(theme::GAP / 2.0),
                ..default()
            },
            ChildOf(line),
        ))
        .id();
    for (key, land) in KEYS.into_iter().zip(timeline.lands()) {
        let Some((_, name)) = NAMES.iter().find(|n| n.0 == land) else {
            continue;
        };
        commands.spawn((
            tab(name),
            Tip("Go there", Some(key)),
            LandButton(land),
            observe(move |_: On<Activate>, mut travel: ResMut<Travel>| travel.to(land)),
            ChildOf(row),
        ));
    }
}

/// A key for each land in the order of their buttons.
pub(super) fn keys(acts: Acts, timeline: Res<Timeline>, mut travel: ResMut<Travel>) {
    if timeline.lands().count() < 2 {
        return;
    }
    for (key, land) in KEYS.iter().zip(timeline.lands()) {
        if acts.just(*key) {
            travel.to(land);
        }
    }
}

pub(super) fn mark(
    mut commands: Commands,
    timeline: Res<Timeline>,
    buttons: Query<(Entity, &LandButton, Has<Active>)>,
) {
    for (entity, button, active) in &buttons {
        match (button.0 == timeline.shown(), active) {
            (true, false) => {
                commands.entity(entity).insert(Active);
            }
            (false, true) => {
                commands.entity(entity).remove::<Active>();
            }
            _ => {}
        }
    }
}
