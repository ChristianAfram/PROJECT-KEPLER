//! The title over the living world, and the pause menu.

use bevy::prelude::*;

use crate::bridge::worlds::{Here, Worlds};
use crate::globe::many::{Many, kept_words};
use crate::ui::look::{capitals, thread};
use crate::ui::theme;

use super::Do;
use super::view::{self, add, column, scroll, text};

const COLUMN: f32 = 460.0;

/// A column of choices at the left, over the shade, no box about it.
fn side(world: &mut World) -> (Entity, Entity) {
    let root = view::backdrop(world, 50, 0.0);
    world.entity_mut(root).insert(Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        flex_direction: FlexDirection::Column,
        padding: UiRect::axes(percent(7), px(14)),
        ..default()
    });
    let area = add(world, root, scroll(4.0));
    world.entity_mut(area).insert(Node {
        flex_direction: FlexDirection::Column,
        overflow: Overflow::scroll_y(),
        width: px(COLUMN + 40.0),
        max_width: percent(100),
        height: percent(100),
        padding: UiRect::all(px(4)),
        ..default()
    });
    // Automatic margins centre it, and give way when it must scroll.
    let inner = add(
        world,
        area,
        Node {
            margin: UiRect::vertical(Val::Auto),
            flex_shrink: 0.0,
            ..column(2.0)
        },
    );
    (root, inner)
}

fn entry(world: &mut World, parent: Entity, what: Do, words: impl Into<String>) {
    view::entry(world, parent, what, words);
}

pub(super) fn title(world: &mut World) {
    let (root, inner) = side(world);
    add(world, inner, capitals("KEPLER", 68.0, theme::INK));
    add(world, inner, thread(330.0, false));
    let line = text(
        world,
        inner,
        "Four lands that live without you",
        15.0,
        theme::SOFT,
    );
    world.entity_mut(line).insert(Node {
        margin: UiRect::new(px(0), px(0), px(6), px(30)),
        ..default()
    });
    let latest = world.get_resource::<Worlds>().map(Worlds::list);
    if let Some(latest) = latest.and_then(|list| list.into_iter().next()) {
        entry(
            world,
            inner,
            Do::Continue,
            format!("Continue: {}", latest.name),
        );
    }
    for (what, words) in [
        (Do::NewWorld, "New world"),
        (Do::Planet, "Planet"),
        (Do::Many, "A world of many"),
        (Do::Worlds, "Worlds"),
        (Do::Settings, "Settings"),
        (Do::Help, "Help"),
        (Do::Quit, "Quit"),
    ] {
        entry(world, inner, what, words);
    }
    let corner = add(
        world,
        root,
        Node {
            position_type: PositionType::Absolute,
            right: px(12),
            bottom: px(8),
            ..default()
        },
    );
    let version = concat!("version ", env!("CARGO_PKG_VERSION"));
    let line = text(world, corner, version, theme::SMALL, theme::INK);
    // The ground under this corner is often bright.
    world.entity_mut(line).insert(TextShadow::default());
}

fn ago(minutes: u64) -> String {
    match minutes {
        0 => "Saved less than a minute ago".into(),
        1 => "Saved a minute ago".into(),
        more => format!("Saved {more} minutes ago"),
    }
}

pub(super) fn pause(world: &mut World, saved_min: Option<u64>) {
    let (_, inner) = side(world);
    let here = world.get_resource::<Here>();
    let kept = here.is_some_and(Here::is_kept);
    let name = here.map(|h| h.name.clone()).unwrap_or_default();
    let walks = super::walks(world);
    add(world, inner, capitals("Paused", 36.0, theme::INK));
    add(world, inner, thread(240.0, false));
    let under = if kept {
        let saved = saved_min.map_or("Not saved since you came".into(), ago);
        format!("{name}. {saved}.")
    } else if walks {
        let many = world.get_resource::<Many>();
        let saved = many.map_or(String::new(), |m| kept_words(&m.snapshot.keeping));
        format!("In a village of a world of many. {saved}.")
    } else {
        "This world is not kept".into()
    };
    let line = text(world, inner, under, theme::BODY, theme::SOFT);
    world.entity_mut(line).insert((Node {
        max_width: px(COLUMN),
        margin: UiRect::new(px(0), px(0), px(4), px(20)),
        ..default()
    },));
    entry(world, inner, Do::GoOn, "Go on");
    if kept || walks {
        entry(world, inner, Do::Save, "Save");
    }
    if !walks {
        entry(world, inner, Do::CopyAs, "Save a copy as...");
    }
    entry(world, inner, Do::Worlds, "Worlds");
    entry(world, inner, Do::Settings, "Settings");
    entry(world, inner, Do::Help, "Help");
    entry(world, inner, Do::ToTitle, "To the title");
    let quit = if kept || walks {
        "Save and quit"
    } else {
        "Quit"
    };
    entry(world, inner, Do::SaveAndQuit, quit);
}
