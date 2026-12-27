//! The buttons at the end of the top bar: chronicle, map, menu.

use bevy::prelude::*;
use bevy::ui_widgets::{Activate, observe};

use super::look::{Icon, Tip, icon_button};
use super::time::ToolRow;
use crate::keys::{Act, Clicked};
use crate::screen::Screen;

fn spawn(mut commands: Commands, rows: Query<Entity, With<ToolRow>>) {
    let Ok(row) = rows.single() else { return };
    for (icon, words, act) in [
        (Icon::Book, "The chronicle", Act::Chronicle),
        (Icon::Map, "The map", Act::Map),
        (Icon::List, "Stories", Act::Stories),
    ] {
        commands.spawn((
            icon_button(icon, 20.0),
            Tip(words, Some(act)),
            observe(move |_: On<Activate>, mut clicked: ResMut<Clicked>| {
                clicked.0 = Some(act);
            }),
            ChildOf(row),
        ));
    }
    commands.spawn((
        icon_button(Icon::Menu, 20.0),
        Tip("Menu   Esc", None),
        observe(|_: On<Activate>, mut screen: ResMut<Screen>| *screen = Screen::Paused),
        ChildOf(row),
    ));
}

pub(super) struct ToolsPlugin;

impl Plugin for ToolsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostStartup, spawn);
    }
}
