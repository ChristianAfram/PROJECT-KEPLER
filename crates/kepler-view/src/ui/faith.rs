//! What the player is told of the gods: favour and believers under the lands in
//! the top bar, the prices of powers, the words for events of faith, and the
//! screens for a god that is forgotten. A world without gods shows none of it.
//!
//! Everything said is read from the sim. Where the sim has no sentence for "you"
//! the words are made here, from the same facts.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, observe};
use kepler_sim::clock::{Date, Tick, YEAR};
use kepler_sim::events::DeathReason;
use kepler_sim::gods::{Feeling, God, Gods, Verdict, price};
use kepler_sim::narrate::describe;
use kepler_sim::{Command, Event, EventId, EventKind, World};

use super::life::Life;
use super::look::{Tip, capitals, shade, thread};
use super::{Afloat, Slot, button, date_text, label, menu, theme};
use crate::bridge::worlds::{Here, Worlds};
use crate::bridge::{Phase, Timeline};
use crate::screen::Screen;

/// The rival's colour; yours is the accent.
pub const RIVAL: Color = Color::srgb(0.66, 0.72, 0.98);
/// News of faith in the feed.
pub const FAITH: Color = Color::srgb(0.96, 0.64, 0.80);
/// The note of a kept world that its player has been told of the rival's end.
const TOLD_WON: &str = "faith.won";
/// The note of when the end of the player that they have seen came about.
pub(crate) const TOLD_LOST: &str = "faith.lost";
/// Above the panels, below the menus.
const END_LAYER: i32 = 40;

pub fn color(god: God) -> Color {
    match god {
        God::You => theme::ACTIVE,
        God::Rival => RIVAL,
    }
}

/// How a god is spoken of to the player.
pub fn name(god: God) -> &'static str {
    match god {
        God::You => "you",
        God::Rival => God::Rival.title(),
    }
}

pub fn raised(words: &str) -> String {
    let mut chars = words.chars();
    let first = chars.next().into_iter().flat_map(char::to_uppercase);
    first.chain(chars).collect()
}

// ---- words of events ---------------------------------------------------------

/// Who an event is about: the village, somebody, or somebody and others.
pub fn who(world: &World, event: &Event) -> String {
    let first = event.people.first();
    let Some(first) = first.and_then(|p| world.people.get(p.index())) else {
        return if divided(world, event) {
            "most of the village".into()
        } else {
            "the village".into()
        };
    };
    let first = format!("{}, {},", first.name(), first.age(event.tick));
    match event.people.len() {
        1 => first,
        2 => format!("{first} and 1 other"),
        n => format!("{first} and {} others", n - 1),
    }
}

/// Whether others say otherwise of the same thing: they are told the same day,
/// by name. The chronicle words it the same way.
fn divided(world: &World, event: &Event) -> bool {
    let EventKind::Credited { what, .. } = event.kind else {
        return false;
    };
    let later = world.events.iter().skip(event.id.index() + 1);
    let mut today = later.take_while(|e| e.tick == event.tick);
    today.any(|e| matches!(e.kind, EventKind::Credited { what: other, .. } if other == what))
}

fn shrine(article: &str, god: God, built_of: Feeling) -> String {
    format!("{article} shrine of {} to {}", built_of.name(), name(god))
}

fn count(n: i64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The sentence of an event as the player reads it.
pub fn told(world: &World, event: &Event) -> String {
    raised(&clause(world, event))
}

/// The same, to stand in the middle of another sentence.
fn clause(world: &World, event: &Event) -> String {
    let subject = || who(world, event).trim_end_matches(',').to_string();
    match &event.kind {
        EventKind::Credited {
            what,
            god,
            verdict,
            right,
        } => {
            let rightly = if *right { "rightly" } else { "wrongly" };
            let did = match verdict {
                Verdict::Thanks => "thanked",
                Verdict::Blame => "blamed",
            };
            // Only ever something earlier, so this comes to an end.
            let earlier = world.events.get(*what).filter(|e| e.id < event.id);
            let what = earlier.map_or("something".into(), |e| clause(world, e));
            format!(
                "{} {rightly} {did} {} for this: {what}",
                who(world, event),
                name(*god)
            )
        }
        EventKind::GodCame { god, favour } => {
            format!("{} came with the founders and {favour} favour", name(*god))
        }
        EventKind::PowerPaid { god, favour } => format!("it cost {} {favour} favour", name(*god)),
        EventKind::PowerRefused {
            god, price, held, ..
        } => {
            let too_few = format!("only {held} of the {price} favour");
            match god {
                God::You => format!("a power was refused: you had {too_few} it takes"),
                God::Rival => format!("the rival god had {too_few} for a power"),
            }
        }
        EventKind::Prayed { god, heads, .. } => format!(
            "{} prayed to {}",
            count(i64::from(*heads), "person", "people"),
            name(*god)
        ),
        EventKind::Thanked { god, heads, .. } => format!(
            "{} gave thanks to {}",
            count(i64::from(*heads), "person", "people"),
            name(*god)
        ),
        EventKind::OfferingMade { god, grams, .. } => {
            let home = event.household;
            let home = home.and_then(|h| world.households.get(h.index()));
            let home = home.map_or("a household".into(), |h| {
                format!("the {} household", h.surname)
            });
            format!(
                "{home} offered {} kg of food to {}",
                grams / 1000,
                name(*god)
            )
        }
        EventKind::CameToBelieve { god, feeling } => format!(
            "{} came to believe in {} out of {}",
            subject(),
            name(*god),
            feeling.name()
        ),
        EventKind::LostFaith { god } => {
            // A name with an age or with others after it is closed by a comma.
            let subject = who(world, event);
            let comma = if subject.contains(", ") { "," } else { "" };
            let subject = subject.trim_end_matches(',');
            format!("{subject}{comma} turned away from {}", name(*god))
        }
        EventKind::VillageFaithTurned {
            god,
            trust,
            fear,
            believers,
        } => format!(
            "in the village, trust in {} now stands at {}% and fear at {}%, with {}",
            name(*god),
            trust / 10,
            fear / 10,
            count(i64::from(*believers), "believer", "believers")
        ),
        EventKind::ShrineBegun { god, built_of, .. } => {
            format!("the village began {}", shrine("a", *god, *built_of))
        }
        EventKind::ShrineFinished { god, built_of, .. } => {
            format!("{} was finished", shrine("the", *god, *built_of))
        }
        EventKind::ShrineWorn { god, built_of, .. } => {
            format!("{} fell into disrepair", shrine("the", *god, *built_of))
        }
        EventKind::ShrineRuined { god, built_of, .. } => {
            format!("{} fell to ruin", shrine("the", *god, *built_of))
        }
        EventKind::FeastHeld { god, heads, .. } => format!(
            "{} held a feast for {}",
            count(i64::from(*heads), "person", "people"),
            name(*god)
        ),
        EventKind::GodForgotten { god } => match god {
            God::You => "nobody had believed in you for a year, and you were forgotten".into(),
            God::Rival => {
                "nobody had believed in the rival god for a year, and it was forgotten".into()
            }
        },
        _ => {
            let words = describe(world, event);
            match words.strip_prefix("the player ") {
                Some(rest) => format!("you {rest}"),
                None => words,
            }
        }
    }
}

// ---- prices ------------------------------------------------------------------

/// Favour in hand for the shown land; `None` without gods.
pub fn held(world: &World) -> Option<i64> {
    world.gods.as_ref().map(|gods| gods.of(God::You).held())
}

/// Whether nobody believes in you any more, in any land: your powers are gone.
pub fn gone(world: &World) -> bool {
    let you = world.gods.as_ref().map(|gods| gods.of(God::You));
    you.is_some_and(|you| you.lost.is_some())
}

/// What is said where the powers were.
pub const GONE: &str = "Nobody believes in you any more: your powers are gone.";

/// Favour that is missing for a command; `None` if it can be had. Nothing can
/// be had by a god who is forgotten.
pub fn short(world: &World, command: &Command) -> Option<i64> {
    let held = held(world)?;
    let price = price(command);
    (gone(world) || price > held).then(|| (price - held).max(0))
}

/// What a power costs and whether that can be paid, and if so in which tone.
pub fn cost_line(world: &World, command: &Command) -> Option<(String, bool)> {
    let held = held(world)?;
    if gone(world) {
        return Some((GONE.into(), true));
    }
    let price = price(command);
    Some(match short(world, command) {
        None => (format!("Costs {price} favour. You have {held}."), false),
        Some(missing) => (
            format!("Costs {price} favour. You have {held}: {missing} short."),
            true,
        ),
    })
}

/// Why a power was refused, for who has never been refused.
pub fn refusal(world: &World, price: i64, held: i64) -> String {
    // Refused although it could be paid for: nobody is left to pay.
    if held >= price {
        return "You were forgotten, and nothing came of it. Nothing was spent.".into();
    }
    format!(
        "It takes {price} favour and you had {held} in {}. Nothing happened and nothing was \
         spent. Favour comes from people who believe in you: their prayers, their thanks and \
         their offerings.",
        world.homeland.profile().place
    )
}

/// On a button whose power cannot be paid for: its words stand pale.
#[derive(Component)]
pub struct Short;

fn pale_buttons(
    buttons: Query<&Children, With<Short>>,
    mut texts: Query<&mut TextColor>,
    mut icons: Query<&mut ImageNode>,
) {
    for child in buttons.iter().flatten() {
        if let Ok(mut text) = texts.get_mut(*child) {
            text.set_if_neq(TextColor(theme::QUIET));
        }
        if let Ok(mut icon) = icons.get_mut(*child)
            && icon.color != theme::QUIET
        {
            icon.color = theme::QUIET;
        }
    }
}

// ---- the top bar -------------------------------------------------------------

#[derive(Component)]
struct Strip;

/// The rounded ground of the strip.
#[derive(Component)]
struct Pill;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Figure {
    Favour(God),
    Believers(God),
    Favoured(God),
    Belief(God),
}

/// The number or the words under it for one figure of the strip.
fn figure(gods: &Gods, which: Figure) -> String {
    match which {
        // What a forgotten god still holds buys nothing.
        Figure::Favour(god) if gods.of(god).lost.is_some() => "no".into(),
        Figure::Favour(god) => gods.of(god).held().to_string(),
        Figure::Favoured(_) => "favour".into(),
        Figure::Believers(god) if gods.of(god).lost.is_some() => "none".into(),
        Figure::Believers(god) => gods.believers(god).to_string(),
        Figure::Belief(God::You) => "believe in you".into(),
        Figure::Belief(God::Rival) => "believe in it".into(),
    }
}

fn number(which: Figure, size: f32, tone: Color) -> impl Bundle {
    (which, label("", size, tone), TextLayout::no_wrap())
}

fn side(commands: &mut Commands, pill: Entity, god: God) {
    let (title, favour_tip, belief_tip) = match god {
        God::You => (
            "You",
            "Favour pays for your powers in this land. Prayer, thanks and offerings bring it.",
            "People here who trust or fear you. With none anywhere for a year, you are forgotten.",
        ),
        God::Rival => (
            "The rival god",
            "The rival's favour in this land. It pays the same prices for the same powers.",
            "People here who trust or fear the rival. Somebody may believe in you both.",
        ),
    };
    let half = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: px(8),
                ..default()
            },
            ChildOf(pill),
        ))
        .id();
    commands.spawn((
        label(title, theme::SMALL, color(god)),
        TextLayout::no_wrap(),
        ChildOf(half),
    ));
    for (which, under, tip) in [
        (Figure::Favour(god), Figure::Favoured(god), favour_tip),
        (Figure::Believers(god), Figure::Belief(god), belief_tip),
    ] {
        commands.spawn((
            Hovered::default(),
            Tip(tip, None),
            Node {
                align_items: AlignItems::Baseline,
                column_gap: px(4),
                ..default()
            },
            children![
                number(which, theme::BODY, theme::INK),
                number(under, theme::SMALL, theme::SOFT),
            ],
            ChildOf(half),
        ));
    }
}

fn spawn_strip(mut commands: Commands, slots: Query<(Entity, &Slot)>) {
    let Some((top, _)) = slots.iter().find(|(_, slot)| **slot == Slot::Top) else {
        return;
    };
    // Out of the row's flow, so that the bar above is as without gods.
    let holder = commands
        .spawn((
            Strip,
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                // Under both lines of the figures on the right, with air.
                top: px(46),
                left: px(0),
                right: px(0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(top),
        ))
        .id();
    let pill = commands
        .spawn((
            Pill,
            Node {
                align_items: AlignItems::Center,
                column_gap: px(10),
                padding: UiRect::axes(px(11), px(1)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(18)),
                ..default()
            },
            BackgroundColor(theme::PANEL),
            BorderColor::all(theme::EDGE),
            shade(),
            ChildOf(holder),
        ))
        .id();
    side(&mut commands, pill, God::You);
    commands.spawn((
        Node {
            width: px(1),
            height: px(18),
            ..default()
        },
        BackgroundColor(theme::SOFT.with_alpha(0.3)),
        ChildOf(pill),
    ));
    side(&mut commands, pill, God::Rival);
}

fn show_strip(
    timeline: Res<Timeline>,
    mut strips: Query<&mut Node, With<Strip>>,
    mut figures: Query<(&Figure, &mut Text)>,
) {
    let gods = timeline.world().gods.as_ref();
    for mut node in &mut strips {
        let display = match gods {
            Some(_) => Display::Flex,
            None => Display::None,
        };
        if node.display != display {
            node.display = display;
        }
    }
    let Some(gods) = gods else { return };
    for (which, mut text) in &mut figures {
        text.set_if_neq(Text(figure(gods, *which)));
    }
}

// ---- the end -----------------------------------------------------------------

/// How the player came to be forgotten.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    /// The last to believe, in one sentence.
    pub who: String,
    /// What ended it, in one or two.
    pub why: String,
    /// When that was.
    pub tick: Tick,
}

/// What there is to tell of the gods' ends.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct Ending {
    pub lost: Option<Lost>,
    /// The event with which the rival was forgotten, while you are not.
    pub won: Option<EventId>,
}

/// The loss that ended the belief in you in one land, if it tells of anybody.
fn last_loss(world: &World) -> Option<&Event> {
    let gods = world.gods.as_ref()?;
    let event = world.events.get(gods.of(God::You).last_loss)?;
    (!event.people.is_empty() && !matches!(event.kind, EventKind::GodCame { .. })).then_some(event)
}

fn lost(worlds: &[&World]) -> Lost {
    let last = worlds
        .iter()
        .filter_map(|world| Some((*world, last_loss(world)?)))
        .max_by_key(|(_, event)| event.tick);
    let Some((world, event)) = last else {
        return Lost {
            who: "Nobody ever came to believe in you.".into(),
            why: String::new(),
            tick: 0,
        };
    };
    let first = world.people.get(event.people[0].index());
    let first = first.map_or("somebody".into(), |p| p.name());
    let who = match event.people.len() {
        1 => format!("The last to believe in you was {first}."),
        2 => format!("The last to believe in you were {first} and 1 other."),
        n => format!(
            "The last to believe in you were {first} and {} others.",
            n - 1
        ),
    };
    let mut why = match event.kind {
        EventKind::Died { reason, age } => death(world, event, reason, age),
        _ => format!("{}.", told(world, event)),
    };
    if matches!(event.kind, EventKind::LostFaith { .. })
        && let Some(cause) = event.causes.first().and_then(|c| world.events.get(*c))
    {
        why = format!("{why} {}", came_after(world, cause));
    }
    Lost {
        who,
        why,
        tick: event.tick,
    }
}

/// What led to the last loss of faith, as a sentence of its own.
fn came_after(world: &World, cause: &Event) -> String {
    // "blamed you for this: somebody died" reads as two sentences run together.
    if let EventKind::Credited { what, .. } = cause.kind
        && let Some(what) = world.events.get(what).filter(|e| e.id < cause.id)
        && let EventKind::Died { reason, age } = what.kind
    {
        let loss = death(world, what, reason, age);
        return format!("It came after a death you were blamed for. {loss}");
    }
    format!("It came after this: {}.", clause(world, cause))
}

/// Who fired the fever that took somebody, if the log leads back to it.
fn fever_of(world: &World, event: &Event, steps: u32) -> Option<God> {
    match event.kind {
        EventKind::Command(Command::Fever { .. }) => Some(God::You),
        EventKind::RivalDeed(Command::Fever { .. }) => Some(God::Rival),
        _ => event
            .causes
            .iter()
            .take_while(|_| steps > 0)
            .find_map(|id| {
                let cause = world.events.get(*id).filter(|c| c.id < event.id)?;
                fever_of(world, cause, steps - 1)
            }),
    }
}

/// The end of a life in one sentence, from the cause the log has.
fn death(world: &World, event: &Event, reason: DeathReason, age: i32) -> String {
    let first = event.people.first();
    let name = first.and_then(|p| world.people.get(p.index()));
    let name = name.map_or("Somebody".into(), |p| p.name());
    let age = match age {
        ..1 => "not yet a year old".into(),
        1 => "one year old".into(),
        n => format!("{n} years old"),
    };
    let how: &str = match reason {
        DeathReason::Starvation => "starved for want of food",
        DeathReason::Weakness => "was too weak from hunger to live through what came next",
        DeathReason::OldAge => "died quietly of old age",
        DeathReason::Misfortune => {
            "was lost to one of those accidents and illnesses that spare no village"
        }
        DeathReason::Fever => match fever_of(world, event, 3) {
            Some(God::You) => "died of the fever that you sent",
            Some(God::Rival) => "died of the fever that the rival god sent",
            None => "was carried off by a fever",
        },
    };
    format!("{name}, {age}, {how}.")
}

/// `worlds` are all the lands held: you have lost when no land remembers you.
pub fn judge(worlds: &[&World]) -> Ending {
    let forgotten = |god: God| {
        let lost = |w: &&World| w.gods.as_ref().and_then(|g| g.of(god).lost);
        let all = worlds.iter().all(|w| lost(w).is_some());
        all.then(|| worlds.first().and_then(lost)).flatten()
    };
    match forgotten(God::You) {
        Some(_) => Ending {
            lost: Some(lost(worlds)),
            won: None,
        },
        None => Ending {
            lost: None,
            won: forgotten(God::Rival),
        },
    }
}

fn watch_ending(timeline: Res<Timeline>, mut ending: ResMut<Ending>) {
    let worlds: Vec<&World> = timeline
        .lands()
        .filter_map(|land| timeline.world_of(land))
        .collect();
    let now = judge(&worlds);
    // The words of a loss are settled once; the dead do not change them.
    if (ending.lost.is_some(), ending.won) != (now.lost.is_some(), now.won) {
        *ending = now;
    }
}

/// What the player has closed, in the visit in which it was closed, and the
/// speed to give back.
#[derive(Resource, Default)]
struct Closed {
    visit: u32,
    lost: bool,
    won: bool,
    speed: Option<u32>,
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Screenful {
    Lost,
    Won,
}

#[derive(Component)]
struct GoOn;
#[derive(Component)]
struct GoBack(Tick);
#[derive(Component)]
struct NewWorld;

/// The start of the year before the one of the loss.
fn back_to(lost: Tick) -> Tick {
    (lost.div_euclid(YEAR) - 1).max(0) * YEAR
}

fn close(
    click: On<Activate>,
    ends: Query<&Screenful>,
    go_on: Query<&ChildOf, With<GoOn>>,
    parents: Query<&ChildOf>,
    ending: Res<Ending>,
    here: Option<ResMut<Here>>,
    mut closed: ResMut<Closed>,
    mut timeline: ResMut<Timeline>,
) {
    let Ok(row) = go_on.get(click.entity) else {
        return;
    };
    let mut at = row.parent();
    let which = loop {
        if let Ok(which) = ends.get(at) {
            break *which;
        }
        let Ok(up) = parents.get(at) else { return };
        at = up.parent();
    };
    // Kept with the world, so that no change of land and no load brings it back.
    let note = match which {
        Screenful::Lost => {
            closed.lost = true;
            let lost = ending.lost.as_ref();
            lost.map(|lost| (TOLD_LOST, lost.tick.to_string()))
        }
        Screenful::Won => {
            closed.won = true;
            ending.won.map(|event| (TOLD_WON, event.0.to_string()))
        }
    };
    if let (Some(mut here), Some((key, value))) = (here, note) {
        here.notes.insert(key.into(), value);
    }
    if let Some(speed) = closed.speed.take() {
        timeline.set_speed(speed);
    }
}

fn text(commands: &mut Commands, parent: Entity, words: &str, size: f32, color: Color) {
    commands.spawn((
        label(words, size, color),
        TextLayout::justify(Justify::Center),
        ChildOf(parent),
    ));
}

/// A calm dark screen with its column in the middle.
fn backdrop(commands: &mut Commands, which: Screenful) -> Entity {
    let dark = if which == Screenful::Lost { 0.97 } else { 0.85 };
    let root = commands
        .spawn((
            which,
            Afloat,
            Hovered::default(),
            GlobalZIndex(END_LAYER),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.012, 0.014, 0.02, dark)),
        ))
        .id();
    commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(16),
                width: px(620),
                max_width: percent(92),
                ..default()
            },
            ChildOf(root),
        ))
        .id()
}

fn buttons(commands: &mut Commands, column: Entity) -> Entity {
    commands
        .spawn((
            Node {
                column_gap: px(10),
                margin: UiRect::top(px(18)),
                ..default()
            },
            ChildOf(column),
        ))
        .id()
}

fn spawn_lost(commands: &mut Commands, lost: &Lost, kept: bool) {
    let column = backdrop(commands, Screenful::Lost);
    commands.spawn((capitals("Forgotten", 48.0, theme::INK), ChildOf(column)));
    commands.spawn((thread(300.0, true), ChildOf(column)));
    text(commands, column, &lost.who, theme::TITLE, theme::INK);
    if !lost.why.is_empty() {
        let when = format!("That ended on {}.", date_text(lost.tick));
        text(commands, column, &when, theme::BODY, theme::SOFT);
        text(commands, column, &lost.why, theme::BODY, theme::SOFT);
    }
    let after = "A year went by with nobody believing in you. The villages live on without you.";
    text(commands, column, after, theme::BODY, theme::QUIET);
    let row = buttons(commands, column);
    commands.spawn((button("Go on watching"), GoOn, observe(close), ChildOf(row)));
    if kept && !lost.why.is_empty() {
        let tick = back_to(lost.tick);
        let words = format!("Go back to year {}", Date::at(tick).year);
        commands.spawn((
            button(words),
            GoBack(tick),
            observe(
                |click: On<Activate>,
                 to: Query<&GoBack>,
                 timeline: Res<Timeline>,
                 here: Res<Here>,
                 mut worlds: ResMut<Worlds>| {
                    if let Ok(&GoBack(tick)) = to.get(click.entity) {
                        worlds.go_back(&timeline, &here, tick);
                    }
                },
            ),
            ChildOf(row),
        ));
    }
    commands.spawn((
        button("New world"),
        NewWorld,
        observe(|_: On<Activate>, mut commands: Commands| menu::ask_new_world(&mut commands)),
        ChildOf(row),
    ));
}

fn spawn_won(commands: &mut Commands) {
    let column = backdrop(commands, Screenful::Won);
    commands.spawn((
        capitals("The rival is forgotten", 30.0, theme::INK),
        ChildOf(column),
    ));
    commands.spawn((thread(300.0, true), ChildOf(column)));
    let words = "For a year nobody in any land has believed in the rival god. \
                 These people's trust and fear are now yours alone to win or lose.";
    text(commands, column, words, theme::BODY, theme::SOFT);
    let row = buttons(commands, column);
    commands.spawn((button("Go on"), GoOn, observe(close), ChildOf(row)));
}

/// Put up or take down the screen that is due, and stop time under it.
fn show_end(
    mut commands: Commands,
    ending: Res<Ending>,
    screen: Option<Res<Screen>>,
    here: Option<Res<Here>>,
    mut timeline: ResMut<Timeline>,
    mut closed: ResMut<Closed>,
    shown: Query<(Entity, &Screenful)>,
    life: Option<Res<Life>>,
) {
    if closed.visit != timeline.visit() {
        *closed = Closed {
            visit: timeline.visit(),
            ..default()
        };
    }
    let playing = screen.is_none_or(|s| *s == Screen::Playing);
    let kept = here.as_ref().is_some_and(|h| h.is_kept());
    let told = |key: &str, value: String| {
        let note = here.as_ref().and_then(|h| h.notes.get(key));
        note.is_some_and(|n| *n == value)
    };
    let told_won = ending
        .won
        .is_some_and(|event| told(TOLD_WON, event.0.to_string()));
    let lost = ending.lost.as_ref();
    let told_lost = lost.is_some_and(|lost| told(TOLD_LOST, lost.tick.to_string()));
    let due = if !playing || life.is_some_and(|l| l.on()) {
        None
    } else if ending.lost.is_some() && !closed.lost && !told_lost {
        Some(Screenful::Lost)
    } else if ending.won.is_some() && !closed.won && !told_won {
        Some(Screenful::Won)
    } else {
        None
    };
    let mut there = false;
    for (entity, which) in &shown {
        if Some(*which) == due && !ending.is_changed() {
            there = true;
        } else {
            commands.entity(entity).despawn();
        }
    }
    let Some(due) = due else { return };
    if !there {
        match (due, &ending.lost) {
            (Screenful::Lost, Some(lost)) => spawn_lost(&mut commands, lost, kept),
            _ => spawn_won(&mut commands),
        }
    }
    if closed.speed.is_none() && timeline.speed() > 0 {
        closed.speed = Some(timeline.speed());
        timeline.set_speed(0);
    }
}

pub(super) struct FaithPlugin;

impl Plugin for FaithPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ending>()
            .init_resource::<Closed>()
            .add_systems(PostStartup, spawn_strip)
            .add_systems(
                Update,
                (
                    (show_strip, watch_ending).run_if(resource_changed::<Timeline>),
                    show_end,
                )
                    .chain()
                    .in_set(Phase::Show),
            )
            .add_systems(
                PostUpdate,
                pale_buttons.before(bevy::ui::UiSystems::Prepare),
            );
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::time::Duration;

    use bevy::ecs::system::RunSystemOnce;
    use bevy::time::TimeUpdateStrategy;
    use kepler_sim::{Homeland, Sim, Tradition, WithGods};

    use super::super::Selection;
    use super::*;
    use crate::bridge::{BridgePlugin, install};

    fn sim(gods: WithGods) -> Sim {
        Sim::found_among(Homeland::Valley, 7, Tradition::Living, gods)
    }

    fn app(gods: WithGods) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, BridgePlugin, FaithPlugin));
        install(&mut app, sim(gods), 1);
        // No time passes, however slow the machine: what a test sets stays set.
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.world_mut().spawn(Slot::Top);
        app.update();
        app.update();
        app
    }

    fn texts(app: &mut App) -> String {
        let world = app.world_mut();
        let mut all = world.query::<&Text>();
        let all: Vec<&str> = all.iter(world).map(|t| t.0.as_str()).collect();
        all.join(" | ")
    }

    fn strip_shown(app: &mut App) -> bool {
        let world = app.world_mut();
        let mut nodes = world.query_filtered::<&Node, With<Strip>>();
        nodes.single(world).expect("a strip").display == Display::Flex
    }

    #[test]
    fn favour_and_believers_stand_at_the_top_and_only_with_gods() {
        let mut without = app(WithGods::Off);
        assert!(!strip_shown(&mut without));

        let mut with = app(WithGods::On);
        assert!(strip_shown(&mut with));
        let timeline = with.world().resource::<Timeline>();
        let gods = timeline.world().gods.clone().expect("gods");
        let said = texts(&mut with);
        for god in God::ALL {
            let held = gods.of(god).held().to_string();
            assert!(said.contains(&held), "{said}");
            assert!(said.contains(&gods.believers(god).to_string()), "{said}");
        }
        for word in [
            "You",
            "The rival god",
            "favour",
            "believe in you",
            "believe in it",
        ] {
            assert!(said.contains(word), "{word}: {said}");
        }
    }

    #[test]
    fn a_price_says_how_much_is_missing() {
        let sim = sim(WithGods::On);
        let world = sim.world();
        let cheap = Command::Rain { mm: 20 };
        let dear = Command::Drought { years: 3 };
        assert_eq!(short(world, &cheap), None);
        assert_eq!(short(world, &dear), Some(450));
        let (words, missing) = cost_line(world, &dear).expect("gods");
        assert!(missing && words.contains("450 short"), "{words}");
        let free = super::tests::sim(WithGods::Off);
        assert_eq!(cost_line(free.world(), &dear), None);
        assert_eq!(short(free.world(), &dear), None);
    }

    #[test]
    fn a_refused_power_is_told_in_the_player_s_words() {
        let mut sim = sim(WithGods::On);
        let id = sim.apply(Command::Drought { years: 3 });
        let world = sim.world();
        let words = told(world, world.events.get(id).expect("logged"));
        assert!(words.contains("you had only 300 of the 750"), "{words}");
        assert!(refusal(world, 750, 300).contains("Nothing happened"));
        let late = refusal(world, 480, 500);
        assert!(
            late.contains("forgotten") && !late.contains("500"),
            "{late}"
        );
    }

    /// The bar as the program lays it out, in a window of so many logical pixels.
    fn laid_out(wide: u32, high: u32) -> App {
        let moment = crate::bridge::Moment {
            years: 0,
            date: [5, 1],
            hour: 7,
            rain: false,
        };
        let realm = crate::bridge::realm_among(Homeland::Valley, 7, moment, WithGods::On);
        laid_out_of(wide, high, realm, |_| {})
    }

    /// The interface of a window of this size over `realm`, with what `more`
    /// adds to it.
    pub(in crate::ui) fn laid_out_of(
        wide: u32,
        high: u32,
        realm: kepler_sim::Realm,
        more: impl FnOnce(&mut App),
    ) -> App {
        use bevy::input::InputPlugin;
        use bevy::picking::{backend::PointerHits, events::PointerState, hover::HoverMap};
        use bevy::window::{PrimaryWindow, WindowPlugin};

        // What layout and words need, without anything that draws.
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TransformPlugin,
            InputPlugin,
            WindowPlugin {
                primary_window: None,
                ..default()
            },
            bevy::image::ImagePlugin::default(),
            bevy::camera::CameraPlugin,
            bevy::text::TextPlugin,
            bevy::ui::UiPlugin,
        ))
        .init_asset::<Mesh>()
        .init_asset::<TextureAtlasLayout>()
        .init_asset::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>()
        .init_resource::<PointerState>()
        .init_resource::<HoverMap>()
        .add_message::<bevy::picking::pointer::PointerInput>()
        .add_message::<PointerHits>()
        .add_plugins((BridgePlugin, super::super::time::TimePlugin, FaithPlugin))
        .init_resource::<Selection>()
        .add_systems(
            PreStartup,
            (super::super::spawn_slots, super::super::look::load_type),
        );
        more(&mut app);
        crate::bridge::install_realm(&mut app, realm, Homeland::Valley, 0);
        let window = Window {
            resolution: (wide, high).into(),
            ..default()
        };
        app.world_mut().spawn((window, PrimaryWindow));
        // The renderer, which there is none of, would say how large the
        // camera's picture is.
        let camera = app.world_mut().spawn(Camera2d).id();
        let mut camera = app.world_mut().get_mut::<Camera>(camera).expect("camera");
        camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
            physical_size: UVec2::new(wide, high),
            scale_factor: 1.0,
        });
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        for _ in 0..3 {
            app.update();
        }
        app
    }

    /// Left, top, right and bottom.
    pub(in crate::ui) fn rect(node: &ComputedNode, at: &UiGlobalTransform) -> Rect {
        let scale = node.inverse_scale_factor;
        Rect::from_center_size(at.translation * scale, node.size * scale)
    }

    #[test]
    fn the_bar_of_the_gods_touches_nothing() {
        for (wide, high) in [(1280, 720), (1536, 864), (1920, 1080)] {
            let mut app = laid_out(wide, high);
            // Favour and believers in the thousands.
            let world = app.world_mut();
            let mut figures = world.query::<(&Figure, &mut Text)>();
            for (which, mut text) in figures.iter_mut(world) {
                if matches!(which, Figure::Favour(_) | Figure::Believers(_)) {
                    text.0 = "8888".into();
                }
            }
            app.update();
            app.update();
            let world = app.world_mut();
            let mut pills =
                world.query_filtered::<(&ComputedNode, &UiGlobalTransform), With<Pill>>();
            let (node, at) = pills.single(world).expect("the bar");
            let pill = rect(node, at);
            assert!(pill.width() > 300.0, "{wide}: laid out, {pill:?}");
            assert!(
                (pill.center().x - wide as f32 / 2.0).abs() < 8.0,
                "{pill:?}"
            );
            // Between the panels at the sides, which begin further down.
            assert!(
                pill.min.x >= 362.0 && pill.max.x <= wide as f32 - 362.0,
                "{pill:?}"
            );
            // Clear of every word of the bar above it.
            let mut words = world
                .query_filtered::<(&ComputedNode, &UiGlobalTransform, &Text), Without<Figure>>();
            let mut seen = 0;
            for (node, at, text) in words.iter(world) {
                let word = rect(node, at);
                if text.0.is_empty() || word.is_empty() || word.center().y > pill.min.y {
                    continue;
                }
                seen += 1;
                let apart = pill.inflate(4.0).intersect(word).is_empty();
                assert!(apart, "{wide}: {} {word:?} {pill:?}", text.0);
            }
            assert!(seen > 8, "{wide}: only {seen} words above");
        }
    }

    #[test]
    fn your_own_end_is_shown_once_in_all_four_lands_and_after_a_load() {
        use kepler_sim::{Realm, Roads};
        // Lived through by the sim alone: in this world you are forgotten in
        // year 21 if you never act.
        let mut realm = Realm::found_among(5, Tradition::Living, Roads::Open, WithGods::On);
        realm.advance_on(4, 22 * kepler_sim::clock::YEAR);
        let lands = Homeland::ALL.map(|land| realm.land(land));
        assert!(judge(&lands).lost.is_some(), "not forgotten");
        let open = |here: Here| {
            let mut app = App::new();
            crate::bridge::install_realm(&mut app, realm.clone(), Homeland::Valley, 1);
            app.add_plugins((MinimalPlugins, BridgePlugin, FaithPlugin))
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
                .insert_resource(here);
            app.update();
            app.update();
            app
        };
        let screens = |app: &mut App| {
            let world = app.world_mut();
            world.query::<&Screenful>().iter(world).count()
        };
        let mut app = open(Here::default());
        assert_eq!(screens(&mut app), 1);
        assert_eq!(app.world().resource::<Timeline>().speed(), 0);
        let world = app.world_mut();
        let mut go_on = world.query_filtered::<Entity, With<GoOn>>();
        let button = go_on.single(world).expect("go on watching");
        world.trigger(Activate { entity: button });
        app.update();
        app.update();
        for land in [Homeland::Desert, Homeland::Snow, Homeland::Valley] {
            assert!(app.world_mut().resource_mut::<Timeline>().show(land));
            app.update();
            app.update();
            assert_eq!(screens(&mut app), 0, "{land}");
            assert_eq!(app.world().resource::<Timeline>().speed(), 1, "{land}");
        }
        // The notes are what is kept with a world and read with it again.
        let here = app.world().resource::<Here>().clone();
        assert!(here.notes.contains_key(TOLD_LOST));
        let mut again = open(here);
        assert_eq!(screens(&mut again), 0);
        assert_eq!(screens(&mut open(Here::default())), 1);
    }

    /// A world in which the last who believed has died and you are forgotten.
    fn forgotten() -> World {
        let mut sim = sim(WithGods::On);
        sim.advance(3 * YEAR);
        let mut world = sim.world().clone();
        let death = world
            .events
            .iter()
            .find(|e| matches!(e.kind, EventKind::Died { .. }))
            .expect("somebody dies in three years")
            .id;
        let gods = world.gods.as_mut().expect("gods");
        gods.standing[God::You as usize].last_loss = death;
        gods.standing[God::You as usize].lost = Some(death);
        world
    }

    #[test]
    fn a_forgotten_player_is_told_who_when_and_why() {
        let world = forgotten();
        let end = judge(&[&world]);
        let lost = end.lost.expect("lost");
        let gods = world.gods.as_ref().expect("gods");
        let death = world
            .events
            .get(gods.of(God::You).last_loss)
            .expect("death");
        let name = world.person(death.people[0]).name();
        assert!(lost.who.contains(&name), "{}", lost.who);
        let how = [
            "starved",
            "weak",
            "old age",
            "accidents and illnesses",
            "fever",
        ];
        assert!(how.iter().any(|h| lost.why.contains(h)), "{}", lost.why);
        assert!(!lost.why.contains("misfortune"), "{}", lost.why);
        assert_eq!(lost.tick, death.tick);
        assert_eq!(end.won, None);
        // One land that still remembers you is enough.
        let other = sim(WithGods::On);
        assert_eq!(judge(&[&world, other.world()]), Ending::default());

        let mut won = sim(WithGods::On).world().clone();
        let gods = won.gods.as_mut().expect("gods");
        gods.standing[God::Rival as usize].lost = Some(EventId(2));
        assert_eq!(judge(&[&won]).won, Some(EventId(2)));
    }

    fn press(app: &mut App, words: &str) {
        let world = app.world_mut();
        let entity = world
            .query::<(Entity, &Children)>()
            .iter(world)
            .find(|(_, c)| {
                let mut c = c.iter();
                c.any(|c| world.get::<Text>(c).is_some_and(|t| t.0 == words))
            })
            .map(|(e, _)| e)
            .unwrap_or_else(|| panic!("no button {words}"));
        world.trigger(Activate { entity });
        app.update();
    }

    #[test]
    fn the_end_stops_time_until_the_player_goes_on() {
        let mut app = app(WithGods::On);
        let end = judge(&[&forgotten()]);
        let who = end.lost.clone().expect("lost").who;
        app.insert_resource(end);
        app.update();
        let said = texts(&mut app);
        assert!(said.contains(&who) && said.contains("New world"), "{said}");
        assert_eq!(app.world().resource::<Timeline>().speed(), 0);
        press(&mut app, "Go on watching");
        app.update();
        assert!(!texts(&mut app).contains(&who));
        assert_eq!(app.world().resource::<Timeline>().speed(), 1);

        // Winning is told too, once.
        app.insert_resource(Ending {
            lost: None,
            won: Some(EventId(2)),
        });
        app.update();
        assert!(texts(&mut app).contains("believed in the rival god"));
        press(&mut app, "Go on");
        app.update();
        assert!(!texts(&mut app).contains("believed in the rival god"));
        let shown = app
            .world_mut()
            .run_system_once(|q: Query<&Screenful>| q.iter().count());
        assert_eq!(shown.expect("runs"), 0);
    }

    #[test]
    fn a_forgotten_god_is_shown_with_nothing_to_spend() {
        let world = forgotten();
        let gods = world.gods.as_ref().expect("gods");
        assert_eq!(figure(gods, Figure::Favour(God::You)), "no");
        assert_eq!(figure(gods, Figure::Believers(God::You)), "none");
        assert_ne!(figure(gods, Figure::Favour(God::Rival)), "no");
    }

    #[test]
    fn a_divided_village_is_not_spoken_of_as_one() {
        let mut sim = sim(WithGods::On);
        let (mut whole, mut split) = (false, false);
        for _ in 0..30 {
            sim.advance(YEAR);
            let world = sim.world();
            for event in world.events.iter() {
                let credit = matches!(event.kind, EventKind::Credited { .. });
                if !credit || !event.people.is_empty() {
                    continue;
                }
                // The chronicle and the pages must agree on it.
                let said = describe(world, event).to_lowercase();
                let most = said.contains("most of the village");
                assert_eq!(who(world, event) == "most of the village", most);
                whole |= !most;
                split |= most;
            }
            if whole && split {
                break;
            }
        }
        assert!(whole && split, "{whole} {split}");
    }
}
