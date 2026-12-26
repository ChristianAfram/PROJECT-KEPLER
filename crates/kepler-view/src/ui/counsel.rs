//! One line under the gods' figures that says what there is to do about them
//! now: a prayer that can still be answered and the days left for it, years
//! without a sign, or favour that lies unused.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button, observe};
use kepler_sim::clock::{DAY, YEAR};
use kepler_sim::events::EventKind;
use kepler_sim::gods::God;
use kepler_sim::{Command, EventId, PersonId, World};

use super::{Selection, Slot, actions, faith, label, theme};
use crate::bridge::{Phase, Timeline};

/// For how long after a prayer the sim lets it weigh on whom people thank; it
/// is `PRAYER_LASTS` of `kepler_sim::systems::faith`, which is not public.
const ANSWER_DAYS: i64 = 12;
/// Years without a deed from which on the player is warned. In trials a god who
/// did nothing was forgotten in the sixth to thirteenth year.
const QUIET_YEARS: i64 = 3;
/// Favour in hand from which people give noticeably less.
const HOARD: i64 = 450;

/// What to say, and the event it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Counsel {
    pub words: String,
    pub about: Option<EventId>,
    /// Something can be won now.
    pub urgent: bool,
}

/// The player's latest prayer that is still fresh, and whether a deed of the
/// player's came after it.
pub(super) fn open_prayer(world: &World) -> Option<(EventId, i64, bool)> {
    let mut acted = false;
    for n in (0..world.events.len() as u32).rev() {
        let event = world.events.get(EventId(n))?;
        let age = world.tick - event.tick;
        if age >= ANSWER_DAYS * DAY {
            break;
        }
        match event.kind {
            // A blow is no answer.
            EventKind::PowerPaid { god: God::You, .. } => {
                let paid_for = event.causes.first().and_then(|c| world.events.get(*c));
                let deed = paid_for.and_then(|e| e.kind.deed());
                acted |= deed.is_some_and(|(_, command)| !harms(command));
            }
            EventKind::Prayed { god: God::You, .. } => {
                return Some((event.id, ANSWER_DAYS - age / DAY, acted));
            }
            _ => {}
        }
    }
    None
}

fn harms(command: Command) -> bool {
    matches!(
        command,
        Command::Drought { .. }
            | Command::Cold { .. }
            | Command::Fever { .. }
            | Command::Strike { .. }
    )
}

/// What the prayer is about, and what would answer it.
fn about(world: &World, prayer: EventId) -> (&'static str, &'static str) {
    let cause = world.events.get(prayer).and_then(|p| p.causes.first());
    let cause = cause.and_then(|c| world.events.get(*c));
    match cause.map(|e| &e.kind) {
        Some(EventKind::FellIll | EventKind::Weakened) => (" for the sick", "healing"),
        Some(EventKind::WentHungry) => (" for the hungry", "grain or healing"),
        Some(EventKind::GranaryLow { .. } | EventKind::GranaryEmpty) => {
            (" for the empty store", "grain")
        }
        Some(EventKind::SoilTurned { .. }) => (" for the dry fields", "rain"),
        Some(EventKind::HouseBurned) => (" for a burnt house", "silver"),
        Some(EventKind::WorkScarce) => (" for want of work", "silver"),
        _ => ("", "grain"),
    }
}

/// The powers that help and can be paid for.
fn within_reach(world: &World, held: i64) -> Vec<&'static str> {
    let mut can = actions::within_reach(held);
    let heal = Command::Heal {
        person: PersonId(0),
    };
    if faith::short(world, &heal).is_none() {
        can.push("healing");
    }
    can
}

fn listed(words: &[&str]) -> String {
    match words.split_last() {
        None => String::new(),
        Some((one, [])) => (*one).into(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
    }
}

pub(super) fn counsel(world: &World) -> Option<Counsel> {
    let gods = world.gods.as_ref()?;
    let you = gods.of(God::You);
    if faith::gone(world) {
        return None;
    }
    let says = |words: String, about, urgent| {
        Some(Counsel {
            words,
            about,
            urgent,
        })
    };
    if let Some((prayer, days, acted)) = open_prayer(world) {
        let left = if days == 1 {
            "1 day".into()
        } else {
            format!("{days} days")
        };
        if acted {
            let words = "You have answered their prayer. Watch whether they thank you.";
            return says(words.into(), Some(prayer), false);
        }
        let (trouble, remedy) = about(world, prayer);
        let reach = within_reach(world, you.held());
        let means = if remedy.split(" or ").any(|r| reach.contains(&r)) {
            "You have the favour for it.".into()
        } else if reach.is_empty() {
            "You have too little favour for any help yet.".into()
        } else {
            format!("You have favour only for {}.", listed(&reach))
        };
        let words = format!(
            "They are praying to you{trouble}. Send {remedy} within {left} to win their \
             thanks. {means}"
        );
        return says(words, Some(prayer), true);
    }
    if gods.believers(God::You) == 0 {
        let words = "Nobody here believes in you. After a year with no believer in any land \
                     you are forgotten.";
        return says(words.into(), None, true);
    }
    let since = you.last_deed.map_or(0, |(tick, _)| tick);
    let quiet = (world.tick - since) / YEAR;
    if quiet >= QUIET_YEARS {
        let words = format!(
            "No sign from you for {quiet} years. Do nothing and you can be forgotten \
             within ten."
        );
        return says(words, None, true);
    }
    if you.held() >= HOARD {
        let words = format!(
            "You hold {} favour. The more lies unused, the less people give you.",
            you.held()
        );
        return says(words, None, false);
    }
    None
}

#[derive(Component)]
struct Counselled;

#[derive(Component)]
struct Words;

/// The event a press shows.
#[derive(Component)]
struct About(Option<EventId>);

fn spawn(mut commands: Commands, slots: Query<(Entity, &Slot)>) {
    let Some((top, _)) = slots.iter().find(|(_, slot)| **slot == Slot::Top) else {
        return;
    };
    let holder = commands
        .spawn((
            Counselled,
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                // Under the gods' figures.
                top: px(74),
                left: px(0),
                right: px(0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(top),
        ))
        .id();
    commands.spawn((
        Button,
        Hovered::default(),
        About(None),
        Node {
            max_width: px(480),
            padding: UiRect::axes(px(11), px(3)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(12)),
            ..default()
        },
        BackgroundColor(theme::PANEL),
        BorderColor::all(theme::EDGE),
        children![(Words, label("", theme::SMALL, theme::INK))],
        observe(
            |click: On<Activate>, about: Query<&About>, mut selection: ResMut<Selection>| {
                if let Ok(&About(Some(event))) = about.get(click.entity) {
                    *selection = Selection::Event(event);
                }
            },
        ),
        ChildOf(holder),
    ));
}

fn show(
    timeline: Res<Timeline>,
    mut holders: Query<&mut Node, With<Counselled>>,
    mut abouts: Query<(&mut About, &mut BorderColor)>,
    mut texts: Query<(&mut Text, &mut TextColor), With<Words>>,
) {
    let counsel = counsel(timeline.world());
    for mut node in &mut holders {
        let display = match counsel {
            Some(_) => Display::Flex,
            None => Display::None,
        };
        if node.display != display {
            node.display = display;
        }
    }
    let Some(counsel) = counsel else { return };
    let edge = if counsel.urgent {
        theme::ACTIVE
    } else {
        theme::EDGE
    };
    for (mut about, mut border) in &mut abouts {
        about.0 = counsel.about;
        border.set_if_neq(BorderColor::all(edge));
    }
    for (mut text, mut color) in &mut texts {
        text.set_if_neq(Text(counsel.words.clone()));
        color.set_if_neq(TextColor(theme::INK));
    }
}

pub(super) struct CounselPlugin;

impl Plugin for CounselPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Selection>()
            .add_systems(PostStartup, spawn)
            .add_systems(
                Update,
                show.run_if(resource_exists_and_changed::<Timeline>)
                    .in_set(Phase::Show),
            );
    }
}

#[cfg(test)]
mod tests {
    use kepler_sim::{Homeland, Sim, Tradition, WithGods};

    use super::*;

    fn sim() -> Sim {
        Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On)
    }

    /// Run on until the sim has the village pray to the player.
    fn to_a_prayer(sim: &mut Sim) -> EventId {
        for _ in 0..3 * 360 {
            sim.advance(DAY);
            if let Some((prayer, _, false)) = open_prayer(sim.world()) {
                return prayer;
            }
        }
        panic!("no prayer in three years");
    }

    #[test]
    fn an_open_prayer_shows_the_days_left_until_it_is_answered_or_past() {
        let mut sim = sim();
        let prayer = to_a_prayer(&mut sim);
        let (_, days, _) = open_prayer(sim.world()).expect("open");
        let said = counsel(sim.world()).expect("counsel");
        assert_eq!(said.about, Some(prayer));
        assert!(said.urgent);
        assert!(
            said.words.contains(&format!("within {days} day")),
            "{}",
            said.words
        );
        assert!(said.words.contains("You have"), "{}", said.words);
        assert_eq!(
            listed(&["rain", "grain", "healing"]),
            "rain, grain or healing"
        );
        assert!(
            said.words.contains(about(sim.world(), prayer).1),
            "{}",
            said.words
        );

        let mut answered = sim.clone();
        answered.apply(Command::Rain { mm: 20 });
        answered.advance(DAY);
        let said = counsel(answered.world()).expect("counsel");
        assert!(
            said.words.contains("answered") && !said.urgent,
            "{}",
            said.words
        );

        let mut struck = sim.clone();
        struck.apply(Command::Fever { severity: 1 });
        assert_eq!(open_prayer(struck.world()).map(|p| p.2), Some(false));

        sim.advance(3 * DAY);
        assert_eq!(open_prayer(sim.world()).map(|p| p.1), Some(days - 3));
        sim.advance(ANSWER_DAYS * DAY);
        assert_eq!(open_prayer(sim.world()), None);
    }

    #[test]
    fn years_without_a_sign_are_warned_of_and_a_world_without_gods_says_nothing() {
        let mut sim = sim();
        let mut warned = false;
        for _ in 0..(QUIET_YEARS + 2) * 360 {
            sim.advance(DAY);
            let said = counsel(sim.world());
            warned |= said.is_some_and(|c| c.words.starts_with("No sign from you"));
            assert!(!warned || sim.world().tick >= QUIET_YEARS * YEAR);
        }
        assert!(warned);
        let plain = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::Off);
        assert_eq!(counsel(plain.world()), None);
    }
}
