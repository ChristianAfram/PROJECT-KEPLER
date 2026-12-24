//! The row of lands in the top bar, and F1 to F4. Only when there is more than
//! one.

use bevy::prelude::*;
use bevy::ui_widgets::{Activate, observe};
use kepler_sim::Homeland;

use super::{Active, button, theme};
use crate::bridge::Timeline;
use crate::moving::Travel;

const KEYS: [KeyCode; 4] = [KeyCode::F1, KeyCode::F2, KeyCode::F3, KeyCode::F4];
const NAMES: [(Homeland, &str); 4] = [
    (Homeland::Valley, "Valley"),
    (Homeland::Desert, "Desert"),
    (Homeland::Woods, "Woods"),
    (Homeland::Snow, "Snow"),
];

#[derive(Component)]
pub(super) struct LandButton(Homeland);

pub(super) fn spawn(commands: &mut Commands, line: Entity, timeline: &Timeline) {
    let row = commands
        .spawn((
            Node {
                column_gap: px(theme::GAP / 2.0),
                ..default()
            },
            ChildOf(line),
        ))
        .id();
    for land in timeline.lands() {
        let Some((_, name)) = NAMES.iter().find(|n| n.0 == land) else {
            continue;
        };
        commands.spawn((
            button(*name),
            LandButton(land),
            observe(move |_: On<Activate>, mut travel: ResMut<Travel>| travel.to(land)),
            ChildOf(row),
        ));
    }
}

/// F1 to F4 go to the lands in the order of their buttons.
pub(super) fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    timeline: Res<Timeline>,
    mut travel: ResMut<Travel>,
) {
    if timeline.lands().count() < 2 {
        return;
    }
    for (key, land) in KEYS.iter().zip(timeline.lands()) {
        if keys.just_pressed(*key) {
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
