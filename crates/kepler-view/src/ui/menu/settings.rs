//! The settings page. Each row writes one field of [`Settings`], which the
//! rest of the program applies and keeps.

use bevy::prelude::*;

use crate::quality::Quality;
use crate::settings::{Settings, Voice};
use crate::ui::theme;

use super::Do;
use super::view::{self, add, button, choice, row, text};

const NAME_WIDTH: f32 = 180.0;

fn line(world: &mut World, body: Entity, name: &str) -> Entity {
    let line = add(world, body, row(8.0));
    world.entity_mut(line).insert(Node {
        flex_shrink: 0.0,
        ..row(8.0)
    });
    let cell = add(
        world,
        line,
        Node {
            width: px(NAME_WIDTH),
            ..default()
        },
    );
    text(world, cell, name, theme::BODY, theme::INK);
    line
}

fn stepper(world: &mut World, body: Entity, name: &str, value: String, less: Do, more: Do) {
    let line = line(world, body, name);
    button(world, line, less, "-");
    let cell = add(
        world,
        line,
        Node {
            width: px(90),
            justify_content: JustifyContent::Center,
            ..default()
        },
    );
    text(world, cell, value, theme::BODY, theme::INK);
    button(world, line, more, "+");
}

fn switch(world: &mut World, body: Entity, name: &str, on: bool, what: Do) {
    let line = line(world, body, name);
    choice(world, line, what, if on { "On" } else { "Off" }, on);
}

fn heading(world: &mut World, body: Entity, words: &str) {
    text(world, body, words, theme::SMALL, theme::QUIET);
}

pub(super) fn page(world: &mut World) {
    let s = world.resource::<Settings>().clone();
    let (body, foot) = view::page(world, "Settings");
    button(world, foot, Do::KeysPage, "Keys...");

    heading(world, body, "Sound");
    for voice in Voice::ALL {
        let value = format!("{} %", s.volume(voice));
        let (less, more) = (Do::Volume(voice, -1), Do::Volume(voice, 1));
        stepper(world, body, voice.words(), value, less, more);
    }

    heading(world, body, "Picture");
    let quality = line(world, body, "Quality");
    let levels = std::iter::once(None).chain(Quality::ALL.into_iter().map(Some));
    for level in levels {
        let name = level.map_or("automatic", Quality::name);
        choice(world, quality, Do::Picture(level), name, s.quality == level);
    }
    switch(world, body, "Full screen", s.fullscreen, Do::Fullscreen);
    switch(world, body, "Wait for the screen", s.vsync, Do::Vsync);
    let size = format!("{} %", s.scale);
    stepper(
        world,
        body,
        "Interface size",
        size,
        Do::Size(-1),
        Do::Size(1),
    );
    switch(world, body, "Less motion", s.calm, Do::Calm);

    heading(world, body, "Play");
    switch(world, body, "Hints", s.hints, Do::Hints);
    let every = match s.autosave_min {
        1 => "1 minute".into(),
        more => format!("{more} minutes"),
    };
    let (less, more) = (Do::Autosave(-1), Do::Autosave(1));
    stepper(world, body, "Save every", every, less, more);
}
