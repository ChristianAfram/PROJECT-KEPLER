//! Hints that lead a new player through a first world.
//!
//! One line at a time above the time controls, gone once the thing is done.
//! What was done is kept with the world under "hints".

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button};
use kepler_sim::events::EventKind;
use kepler_sim::{Command, Homeland};

use crate::bridge::worlds::Here;
use crate::bridge::{Phase, Timeline};
use crate::camera::{Rig, View};
use crate::keys::{Act, Keys, key_name};
use crate::screen::playing;
use crate::settings::Settings;
use crate::ui::{Selection, Slot, counsel, label, theme};

const NOTE: &str = "hints";
const WIDTH: f32 = 540.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hint {
    Look,
    Person,
    Faster,
    Why,
    Change,
    Visit,
    Point,
    Answer,
}

const ALL: [Hint; 8] = [
    Hint::Look,
    Hint::Person,
    Hint::Faster,
    Hint::Why,
    Hint::Change,
    Hint::Visit,
    // Last, so that the notes of worlds kept earlier still fit.
    Hint::Point,
    Hint::Answer,
];

impl Hint {
    fn words(self, keys: &Keys) -> String {
        let key = |act| key_name(keys.of(act));
        match self {
            Self::Look => format!(
                "Look around: {}, {}, {}, {} or drag with the right button.",
                key(Act::Forward),
                key(Act::Left),
                key(Act::Back),
                key(Act::Right)
            ),
            Self::Person => "Click a person to see who they are.".into(),
            Self::Faster => format!(
                "Let time run faster: press {} or {}.",
                key(Act::Speed2),
                key(Act::Speed3)
            ),
            Self::Why => "Click an event on the right to see why it happened.".into(),
            Self::Change => {
                "Open Powers, at the bottom left, change something and watch what follows.".into()
            }
            Self::Visit => format!("Visit another land: press {}.", key(Act::Land2)),
            Self::Point => {
                "A person's or a house's page has buttons to heal, whisper or strike. Try one."
                    .into()
            }
            Self::Answer => {
                "When they pray to you, answer what they ask within days to win their thanks. \
                 Years without a sign can end the game."
                    .into()
            }
        }
    }
}

/// Where the world stood when it came on screen, to tell what was done since.
struct Start {
    world: (String, u64),
    land: Homeland,
    view: Option<View>,
    /// How far the log of each land has been read.
    events: [usize; 4],
}

#[derive(Resource, Default)]
struct Watched(Option<Start>);

#[derive(Component)]
struct HintPanel;

#[derive(Component)]
struct HintText;

#[derive(Component)]
struct NoMore;

fn done_in(notes: &str) -> [bool; ALL.len()] {
    std::array::from_fn(|at| notes.as_bytes().get(at) == Some(&b'1'))
}

fn notes_of(done: [bool; ALL.len()]) -> String {
    done.iter().map(|d| if *d { '1' } else { '0' }).collect()
}

/// Mark what the player has done.
fn watch(
    timeline: Res<Timeline>,
    selection: Res<Selection>,
    rig: Option<Res<Rig>>,
    mut here: ResMut<Here>,
    mut settings: ResMut<Settings>,
    mut watched: ResMut<Watched>,
) {
    if !here.is_kept() || !settings.hints {
        watched.0 = None;
        return;
    }
    let before = here
        .notes
        .get(NOTE)
        .map_or([false; ALL.len()], |n| done_in(n));
    if before.iter().all(|d| *d) {
        return;
    }
    let lengths = || Homeland::ALL.map(|l| timeline.world_of(l).map_or(0, |w| w.events.len()));
    // Each land of a realm has a seed of its own; the realm's stays.
    let seed = timeline.realm().map_or(timeline.world().seed, |r| r.seed);
    let world = (here.name.clone(), seed);
    let start = match &mut watched.0 {
        Some(start) if start.world == world => start,
        other => other.insert(Start {
            world,
            land: timeline.shown(),
            view: rig.as_ref().map(|r| r.goal),
            events: lengths(),
        }),
    };
    // Only what was logged since the last look.
    let (mut changed, mut pointed, mut answered) = (false, false, false);
    for (land, read) in Homeland::ALL.into_iter().zip(&mut start.events) {
        let Some(world) = timeline.world_of(land) else {
            continue;
        };
        // Going back in time shortens a log.
        let new = world.events.iter().skip(*read);
        for event in new {
            if let EventKind::Command(command) = &event.kind {
                changed = true;
                pointed |= matches!(
                    command,
                    Command::Strike { .. } | Command::Heal { .. } | Command::Inspire { .. }
                );
            }
        }
        *read = world.events.len();
        answered |= counsel::open_prayer(world).is_some_and(|(.., acted)| acted);
    }
    let mut done = before;
    for (at, hint) in ALL.into_iter().enumerate() {
        done[at] |= match hint {
            Hint::Look => rig
                .as_ref()
                .zip(start.view)
                .is_some_and(|(rig, view)| rig.goal != view),
            Hint::Person => matches!(*selection, Selection::Person(_)),
            Hint::Faster => timeline.speed() > 1,
            Hint::Why => matches!(*selection, Selection::Event(_)),
            Hint::Change => changed,
            // A land by itself has no other to visit.
            Hint::Visit => timeline.shown() != start.land || timeline.lands().count() < 2,
            Hint::Point => pointed,
            Hint::Answer => answered,
        };
    }
    if done != before {
        here.notes.insert(NOTE.into(), notes_of(done));
        // Seen through once: later worlds do without.
        let godless = timeline.world().gods.is_none();
        let seen = ALL.into_iter().zip(done);
        if seen.into_iter().all(|(h, d)| d || unasked(h, godless)) {
            settings.hints = false;
        }
    }
}

/// Without gods there is nobody to answer, so it is not asked.
fn unasked(hint: Hint, godless: bool) -> bool {
    godless && hint == Hint::Answer
}

fn spawn(mut commands: Commands, slots: Query<(Entity, &Slot)>) {
    let Some((slot, _)) = slots.iter().find(|(_, slot)| **slot == Slot::Bottom) else {
        return;
    };
    // A child of the slot, so that the pointer over it counts as on the
    // interface.
    commands.spawn((
        HintPanel,
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            left: percent(50),
            margin: UiRect::left(px(-WIDTH / 2.0)),
            bottom: percent(100),
            width: px(WIDTH),
            justify_content: JustifyContent::Center,
            padding: UiRect::bottom(px(8)),
            ..default()
        },
        ChildOf(slot),
        children![(
            Node {
                align_items: AlignItems::Center,
                column_gap: px(10),
                padding: UiRect::axes(px(12), px(6)),
                border_radius: BorderRadius::all(px(12)),
                ..default()
            },
            BackgroundColor(theme::PANEL),
            super::look::shade(),
            children![
                (HintText, label("", theme::BODY, theme::INK)),
                (
                    NoMore,
                    Button,
                    Hovered::default(),
                    Node {
                        flex_shrink: 0.0,
                        padding: UiRect::axes(px(8), px(3)),
                        border_radius: BorderRadius::all(px(5)),
                        ..default()
                    },
                    BackgroundColor(theme::BUTTON),
                    children![label("No more hints", theme::SMALL, theme::QUIET)],
                ),
            ],
        )],
    ));
}

fn no_more(on: On<Activate>, buttons: Query<(), With<NoMore>>, mut settings: ResMut<Settings>) {
    if buttons.contains(on.entity) {
        settings.hints = false;
    }
}

fn show(
    here: Res<Here>,
    settings: Res<Settings>,
    keys: Res<Keys>,
    timeline: Option<Res<Timeline>>,
    mut panels: Query<&mut Node, With<HintPanel>>,
    mut texts: Query<&mut Text, With<HintText>>,
) {
    let done = here
        .notes
        .get(NOTE)
        .map_or([false; ALL.len()], |n| done_in(n));
    let next = ALL
        .into_iter()
        .zip(done)
        .find(|&(hint, done)| {
            let godless = timeline.as_ref().is_some_and(|t| t.world().gods.is_none());
            !done && !unasked(hint, godless)
        })
        .filter(|_| settings.hints && here.is_kept());
    for mut node in &mut panels {
        let display = if next.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    if let Some((hint, _)) = next {
        for mut text in &mut texts {
            text.set_if_neq(Text(hint.words(&keys)));
        }
    }
}

pub struct HintsPlugin;

impl Plugin for HintsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Watched>()
            .init_resource::<Here>()
            .init_resource::<Settings>()
            .init_resource::<Keys>()
            .add_observer(no_more)
            .add_systems(PostStartup, spawn)
            .add_systems(
                Update,
                (watch.run_if(playing), show).chain().in_set(Phase::Show),
            );
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use kepler_sim::clock::DAY;
    use kepler_sim::save::{Archives, Saved};
    use kepler_sim::{EventId, Realm, Roads, Sim, Tradition, WithGods};

    use super::*;
    use crate::bridge::worlds::install_file;

    /// A kept world with the hints over it.
    fn app(name: &str) -> App {
        let realm = Realm::found(7, Tradition::Living, Roads::Open);
        app_of(name, Saved::Realm(Archives::new(realm)))
    }

    fn app_of(name: &str, saved: Saved) -> App {
        let folder = std::env::temp_dir().join(format!("kepler-hints-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!("{name}.kepler"));
        saved.write(&path).unwrap();
        let mut app = App::new();
        install_file(&mut app, &path, 1).unwrap();
        fs::remove_file(&path).unwrap();
        app.init_resource::<Selection>()
            .insert_resource(Rig::at(View::VILLAGE))
            .add_plugins(HintsPlugin);
        app.world_mut().spawn(Slot::Bottom);
        app.update();
        app
    }

    fn line(app: &mut App) -> Option<String> {
        let world = app.world_mut();
        let mut panels = world.query_filtered::<&Node, With<HintPanel>>();
        let shown = panels.iter(world).any(|n| n.display != Display::None);
        let mut texts = world.query_filtered::<&Text, With<HintText>>();
        shown.then(|| texts.iter(world).map(|t| t.0.clone()).collect())
    }

    fn read(app: &App) -> [usize; 4] {
        let watched = app.world().resource::<Watched>();
        watched.0.as_ref().expect("watching").events
    }

    fn logged(app: &App) -> [usize; 4] {
        let timeline = app.world().resource::<Timeline>();
        Homeland::ALL.map(|l| timeline.world_of(l).map_or(0, |w| w.events.len()))
    }

    #[test]
    fn each_log_is_read_once_and_from_the_start_of_each_world() {
        let mut app = app("read");
        assert_eq!(read(&app), logged(&app));
        app.world_mut()
            .resource_mut::<Timeline>()
            .skip(kepler_sim::clock::YEAR);
        app.update();
        assert_eq!(read(&app), logged(&app));
        app.world_mut()
            .resource_mut::<Timeline>()
            .command(Command::GiftGrain { tons: 5 });
        app.update();
        assert_eq!(read(&app), logged(&app));
        assert_eq!(app.world().resource::<Here>().notes[NOTE], "00001000");
        // Another world is read from where it stands.
        app.world_mut().resource_mut::<Here>().name = "another".into();
        app.world_mut().resource_mut::<Here>().notes.clear();
        app.update();
        assert_eq!(read(&app), logged(&app));
        assert!(!app.world().resource::<Here>().notes.contains_key(NOTE));
    }

    fn starts(app: &mut App, with: &str) {
        app.update();
        let line = line(app).expect("a hint");
        assert!(line.starts_with(with), "{line}");
    }

    #[test]
    fn hints_go_on_only_when_the_thing_is_done() {
        let mut app = app("deeds");
        starts(&mut app, "Look around: W, A, S, D");
        for _ in 0..50 {
            app.update();
        }
        starts(&mut app, "Look around");
        app.world_mut().resource_mut::<Rig>().goal.yaw += 0.5;
        starts(&mut app, "Click a person");
        *app.world_mut().resource_mut::<Selection>() = Selection::Village;
        starts(&mut app, "Click a person");
        *app.world_mut().resource_mut::<Selection>() = Selection::Person(kepler_sim::PersonId(0));
        starts(&mut app, "Let time run faster: press 2 or 3");
        app.world_mut().resource_mut::<Timeline>().set_speed(5);
        starts(&mut app, "Click an event");
        *app.world_mut().resource_mut::<Selection>() = Selection::Event(EventId(0));
        starts(&mut app, "Open Powers");
        app.world_mut()
            .resource_mut::<Timeline>()
            .command(Command::GiftGrain { tons: 5 });
        starts(&mut app, "Visit another land: press F2");
        assert_eq!(app.world().resource::<Here>().notes[NOTE], "11111000");
        app.world_mut()
            .resource_mut::<Timeline>()
            .show(Homeland::Desert);
        starts(&mut app, "A person's or a house's page");
        let person = app.world().resource::<Timeline>().world().residents[0];
        app.world_mut()
            .resource_mut::<Timeline>()
            .command(Command::Heal { person });
        app.update();
        assert_eq!(line(&mut app), None);
        assert_eq!(app.world().resource::<Here>().notes[NOTE], "11111110");
        assert!(!app.world().resource::<Settings>().hints, "not again");
    }

    #[test]
    fn no_more_hints_is_one_press_and_a_world_not_kept_has_none() {
        let mut app = app("quiet");
        assert!(line(&mut app).is_some());
        let world = app.world_mut();
        let button = world
            .query_filtered::<Entity, With<NoMore>>()
            .single(world)
            .unwrap();
        world.trigger(Activate { entity: button });
        app.update();
        assert_eq!(line(&mut app), None);
        assert!(!app.world().resource::<Settings>().hints);

        app.world_mut().resource_mut::<Settings>().hints = true;
        app.insert_resource(Here::default());
        app.update();
        assert_eq!(line(&mut app), None);
    }

    #[test]
    fn a_land_by_itself_asks_for_no_visit() {
        let sim = Sim::new(7);
        let mut app = app_of("alone", Saved::Land(Archives::new(sim)));
        app.world_mut()
            .resource_mut::<Here>()
            .notes
            .insert(NOTE.into(), "111100".into());
        starts(&mut app, "Open Powers");
        app.world_mut()
            .resource_mut::<Timeline>()
            .command(Command::GiftGrain { tons: 5 });
        starts(&mut app, "A person's or a house's page");
        assert_eq!(app.world().resource::<Here>().notes[NOTE], "11111100");
    }

    #[test]
    fn with_gods_the_hint_to_answer_stays_until_a_prayer_is_answered() {
        let sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        let mut app = app_of("answer", Saved::Land(Archives::new(sim)));
        app.world_mut()
            .resource_mut::<Here>()
            .notes
            .insert(NOTE.into(), "1111111".into());
        starts(&mut app, "When they pray to you");
        for _ in 0..360 {
            let mut timeline = app.world_mut().resource_mut::<Timeline>();
            if counsel::open_prayer(timeline.world()).is_some() {
                break;
            }
            timeline.skip(DAY);
        }
        // A blow is no answer.
        app.world_mut()
            .resource_mut::<Timeline>()
            .command(Command::Fever { severity: 1 });
        starts(&mut app, "When they pray to you");
        app.world_mut()
            .resource_mut::<Timeline>()
            .command(Command::GiftGrain { tons: 5 });
        app.update();
        assert_eq!(line(&mut app), None);
    }
}
