//! Making a world, finding the old ones, and naming a copy.

use std::time::{SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use kepler_sim::WithMyths;
use kepler_sim::{Bonds, Homeland, WithGods};

use crate::bridge::worlds::{Entry, Here, PASTS};
use crate::ui::{date_text, theme};

use super::view::{self, add, button, choice, column, row, text};
use super::{Do, Field, Menu};

const NAME_LENGTH: usize = 40;
/// Longer numbers would not fit a seed.
const SEED_LENGTH: usize = 18;

fn land_words(land: Homeland) -> (&'static str, &'static str) {
    match land {
        Homeland::Valley => ("Valley", "A river and broad fields. The gentlest start."),
        Homeland::Desert => (
            "Desert",
            "An oasis in dry country, where water is everything.",
        ),
        Homeland::Woods => ("Woods", "A clearing in deep forest, wet and green."),
        Homeland::Snow => ("Snow", "High fells with long winters and short summers."),
    }
}

fn past_words(years: i64) -> String {
    match years {
        0 => "in its first spring".into(),
        years => format!("{years} years old"),
    }
}

pub(super) fn new_world(world: &mut World) {
    let draft = world.resource::<Menu>().draft.clone();
    let (body, foot) = view::page(world, "New world");
    // Marked as what the page is for.
    choice(world, foot, Do::Found, "Found this world", true);

    text(world, body, "Name", theme::SMALL, theme::QUIET);
    view::input(world, body, Field::Name, &draft.name, NAME_LENGTH);

    text(
        world,
        body,
        "Seed: the same seed gives the same world",
        theme::SMALL,
        theme::QUIET,
    );
    let line = add(world, body, row(10.0));
    view::input(world, line, Field::Seed, &draft.seed, SEED_LENGTH);
    button(world, line, Do::Another, "Another");

    text(world, body, "Where to begin", theme::SMALL, theme::QUIET);
    for land in Homeland::ALL {
        let (name, about) = land_words(land);
        let line = add(world, body, row(10.0));
        let pick = choice(world, line, Do::Land(land), name, draft.land == land);
        if let Some(mut node) = world.get_mut::<Node>(pick) {
            node.width = px(90);
        }
        text(world, line, about, theme::SMALL, theme::QUIET);
    }

    text(
        world,
        body,
        "How much history it has",
        theme::SMALL,
        theme::QUIET,
    );
    let line = add(world, body, row(8.0));
    for past in PASTS {
        choice(
            world,
            line,
            Do::Past(past),
            past_words(past),
            draft.past == past,
        );
    }
    if draft.past > 0 {
        let wait = "A long history takes a while to live through.";
        text(world, body, wait, theme::SMALL, theme::QUIET);
    }

    text(world, body, "Gods", theme::SMALL, theme::QUIET);
    let line = add(world, body, row(8.0));
    for (words, gods) in [("Yes", WithGods::On), ("No", WithGods::Off)] {
        choice(world, line, Do::Gods(gods), words, draft.gods == gods);
    }
    let about = match draft.gods {
        WithGods::On => {
            "You and a rival live on what people believe. Powers cost favour, and a god \
             nobody believes in is lost."
        }
        WithGods::Off => "Nobody believes anything, and your powers are free.",
    };
    text(world, body, about, theme::SMALL, theme::QUIET);

    let heading = "Friendships and feuds";
    text(world, body, heading, theme::SMALL, theme::QUIET);
    let line = add(world, body, row(8.0));
    for (words, ties) in [("Yes", Bonds::On), ("No", Bonds::Off)] {
        choice(world, line, Do::Ties(ties), words, draft.ties == ties);
    }
    let about = match draft.ties {
        Bonds::On => {
            "People make friends, fall in love and fall out, families feud, and there \
             are stories to read."
        }
        Bonds::Off => "People are kin and neighbours, and nothing more to each other.",
    };
    text(world, body, about, theme::SMALL, theme::QUIET);

    text(world, body, "Lives and legends", theme::SMALL, theme::QUIET);
    let line = add(world, body, row(8.0));
    for (words, myths) in [("Yes", WithMyths::On), ("No", WithMyths::Off)] {
        choice(world, line, Do::Myths(myths), words, draft.myths == myths);
    }
    let about = match draft.myths {
        WithMyths::On => "Villagers tell stories, and you can live the life of one of them.",
        WithMyths::Off => "You only ever watch.",
    };
    text(world, body, about, theme::SMALL, theme::QUIET);
}

/// How long ago, in words.
pub(super) fn since(seconds: u64) -> String {
    let (count, unit) = match seconds {
        0..60 => return "just now".into(),
        60..3_600 => (seconds / 60, "minute"),
        3_600..86_400 => (seconds / 3_600, "hour"),
        _ => (seconds / 86_400, "day"),
    };
    let many = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{many} ago")
}

fn about(entry: &Entry, now: u64) -> String {
    match &entry.card {
        Some(card) => format!(
            "{}, {} people, saved {}",
            date_text(card.tick),
            card.people,
            since(now.saturating_sub(card.saved))
        ),
        None => {
            let file = entry.path.file_name().unwrap_or_default();
            format!("{}, from the command line", file.to_string_lossy())
        }
    }
}

pub(super) fn list(world: &mut World) {
    let menu = world.resource::<Menu>();
    let (entries, confirm) = (menu.worlds.clone(), menu.confirm);
    let here = world.get_resource::<Here>();
    let playing: Vec<bool> = entries
        .iter()
        .map(|entry| here.is_some_and(|here| here.is_at(&entry.path)))
        .collect();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (body, _) = view::page(world, "Worlds");
    if entries.is_empty() {
        let none = "No world is kept yet. Make one with \"New world\".";
        text(world, body, none, theme::BODY, theme::QUIET);
    }
    for (at, entry) in entries.iter().enumerate() {
        let line = add(
            world,
            body,
            (
                Node {
                    flex_shrink: 0.0,
                    padding: UiRect::all(px(8)),
                    border: UiRect::bottom(px(1)),
                    align_items: AlignItems::Center,
                    column_gap: px(8),
                    ..default()
                },
                BorderColor::all(theme::EDGE),
            ),
        );
        let words = add(
            world,
            line,
            Node {
                flex_grow: 1.0,
                min_width: px(0),
                ..column(2.0)
            },
        );
        text(world, words, &entry.name, theme::TITLE, theme::INK);
        text(world, words, about(entry, now), theme::SMALL, theme::QUIET);
        if confirm == Some(at) {
            text(world, line, "Really remove?", theme::BODY, theme::BAD);
            button(world, line, Do::RemoveNow(at), "Remove");
            button(world, line, Do::KeepIt, "Keep");
        } else {
            button(world, line, Do::Open(at), "Open");
            // The world being played would only be saved back again.
            if playing[at] {
                text(world, line, "being played", theme::SMALL, theme::QUIET);
            } else {
                button(world, line, Do::Remove(at), "Remove");
            }
        }
    }
}

pub(super) fn copy(world: &mut World) {
    let name = world.resource::<Menu>().draft.copy.clone();
    let (body, foot) = view::page(world, "Save a copy as");
    button(world, foot, Do::CopyNow, "Save the copy");
    view::input(world, body, Field::CopyName, &name, NAME_LENGTH);
    let words = "The copy is kept as a world of its own. You go on playing this one.";
    text(world, body, words, theme::SMALL, theme::QUIET);
}
