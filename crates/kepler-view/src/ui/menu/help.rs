//! The help. The keys are written from the list of actions, with the keys the
//! player has now, so that it cannot be wrong.

use bevy::prelude::*;

use crate::keys::{Act, Keys, key_name};
use crate::ui::theme;

use super::view::{self, add, column, row, text};

const ABOUT: &str = "Four villages live their own lives: people work, marry, move and die \
    whether you watch or not. You can look at anyone, let time run faster, and send drought, \
    rain or grain to see what follows. Everything that happens has causes, and you can ask \
    for them.";
const GODS: &str = "In a world with gods you have no body: you have favour, which pays for \
    your powers, and people give it in prayer, thanks and offerings. When they pray to you, \
    send what they ask for within days and they thank you. Favour that lies unused makes them give \
    less. The line under the gods' figures says what you can pay for now, and a pale button \
    costs more than you hold. A rival god courts the same people. Do nothing and they can forget \
    you in about ten years; a year with no believer in any land ends the game.";
const MOUSE: [(&str, &str); 4] = [
    (
        "Left click",
        "look into a person, a home, a work or the village",
    ),
    ("Right drag", "turn the view"),
    ("Middle drag", "move over the land"),
    ("Wheel", "come closer, go further away"),
];
const LIFE: &str = "On the page of anybody of 14 or more you can live their life. You \
    then know what they know and nothing else. Once a season time stops for an evening: turn \
    to those beside you by clicking them or with the arrow keys and Enter, and choose with a \
    click or a number. Prayers to you go unheard meanwhile.";
const WHY: &str = "Click an event, in the list on the right or in what you have selected, \
    and its causes are shown one behind the other, back to where they began.";
const POINTED: &str = "Some powers are pointed at one thing, by the buttons on its page. \
    Lightning can strike a house, a work or the old store on the square: it asks once, and \
    people always live. Anybody living here can be healed. A grown person can be given \
    the idea of something to build, and whether the village follows is its own affair.";
const BUILT: &str = "Villages build works when somebody has the idea and there is money and \
    time. Click one to see what it is for, whose idea it was and why.";
const GROUPS: [&str; 4] = ["Looking about", "Time", "The four lands", "The rest"];

fn group_of(act: Act) -> usize {
    use Act::*;
    match act {
        Forward | Back | Left | Right | TurnLeft | TurnRight | Rise | Sink | Closer | Away
        | Village | Wide | Follow => 0,
        Pause | Speed1 | Speed2 | Speed3 | Speed4 => 1,
        Land1 | Land2 | Land3 | Land4 | Map => 2,
        Chronicle | Stories | Bare | Picture | Save | Quality | Help | LeaveLife => 3,
    }
}

fn heading(world: &mut World, parent: Entity, words: &str) {
    view::heading(world, parent, words);
}

fn pair(world: &mut World, parent: Entity, key: &str, does: &str) {
    let line = add(
        world,
        parent,
        Node {
            column_gap: px(8),
            ..default()
        },
    );
    let cell = add(
        world,
        line,
        Node {
            width: px(100),
            flex_shrink: 0.0,
            ..default()
        },
    );
    text(world, cell, key, theme::SMALL, theme::INK);
    text(world, line, does, theme::SMALL, theme::QUIET);
}

pub(super) fn page(world: &mut World) {
    let keys = world.resource::<Keys>().clone();
    let (body, _) = view::page(world, "Help");
    text(world, body, ABOUT, theme::BODY, theme::INK);
    heading(world, body, "You and the rival god");
    text(world, body, GODS, theme::BODY, theme::INK);
    heading(world, body, "Living one life");
    text(world, body, LIFE, theme::BODY, theme::INK);
    heading(world, body, "Why did it happen?");
    text(world, body, WHY, theme::BODY, theme::INK);
    heading(world, body, "What they build");
    text(world, body, BUILT, theme::BODY, theme::INK);
    heading(world, body, "Pointing at things");
    text(world, body, POINTED, theme::BODY, theme::INK);
    heading(world, body, "Mouse");
    let mouse = add(world, body, column(2.0));
    for (what, does) in MOUSE {
        pair(world, mouse, what, does);
    }
    heading(world, body, "Keys");
    let columns = add(world, body, row(16.0));
    world.entity_mut(columns).insert(Node {
        align_items: AlignItems::FlexStart,
        ..row(16.0)
    });
    for (at, name) in GROUPS.into_iter().enumerate() {
        let group = add(
            world,
            columns,
            Node {
                width: px(300),
                ..column(2.0)
            },
        );
        text(world, group, name, theme::BODY, theme::INK);
        for &act in Act::ALL.iter().filter(|act| group_of(**act) == at) {
            pair(world, group, key_name(keys.of(act)), act.words());
        }
    }
    let more = "The arrow keys move too, and the number pad sets the speed. \
        Escape leads back, and from the world to the pause menu. Letters are named by \
        their place on an American keyboard.";
    text(world, body, more, theme::SMALL, theme::QUIET);
}
