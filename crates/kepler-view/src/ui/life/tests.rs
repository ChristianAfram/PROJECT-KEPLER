//! A life without a window: the whole interface of the game, real key events and
//! real buttons.

use bevy::asset::AssetPlugin;
use bevy::input::ButtonState;
use bevy::input::InputPlugin;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input_focus::{InputDispatchPlugin, InputFocusPlugin};
use bevy::text::TextPlugin;
use bevy::ui_widgets::{Activate, Button, ButtonPlugin, TextInputPlugin};
use bevy::window::{Ime, PrimaryWindow, WindowPlugin};
use kepler_sim::clock::{DAY, YEAR};
use kepler_sim::events::Reason;
use kepler_sim::life::{Choice, Evening, Met, OfHouse, Open, Relation, Standing};
use kepler_sim::people::{Occupation, Sex};
use kepler_sim::{Bonds, Sim, WithMyths};

use super::view::LifeRoot;
use super::words::Names;
use super::*;
use crate::bridge::worlds::Worlds;
use crate::bridge::{BridgePlugin, install};
use crate::moving::MovingPlugin;
use crate::screen::ScreenPlugin;
use crate::ui::SlotRoot;

/// What saving says of a world that is not kept.
const SAVE_NOTICE: &str = "This world is not kept";

fn village() -> Sim {
    let sim = Sim::new(7).with_ties(Bonds::On).with_myths(WithMyths::On);
    let mut sim = sim;
    sim.advance(2 * YEAR);
    sim
}

fn game(sim: Sim) -> App {
    let folder = std::env::temp_dir().join(format!("kepler-life-{}", std::process::id()));
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        TransformPlugin,
        InputPlugin,
        InputFocusPlugin,
        InputDispatchPlugin,
        ButtonPlugin,
        TextInputPlugin,
        WindowPlugin {
            primary_window: None,
            ..default()
        },
        bevy::image::ImagePlugin::default(),
        bevy::camera::CameraPlugin,
        TextPlugin,
        bevy::ui::UiPlugin,
    ))
    .init_asset::<Mesh>()
    .init_asset::<TextureAtlasLayout>()
    .init_asset::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>()
    .init_resource::<bevy::picking::events::PointerState>()
    .init_resource::<bevy::picking::hover::HoverMap>()
    .add_message::<bevy::picking::pointer::PointerInput>()
    .add_message::<bevy::picking::backend::PointerHits>()
    .add_message::<bevy::picking::events::PointerRelease>()
    .add_message::<bevy::window::CursorMoved>()
    .add_message::<Ime>()
    .add_plugins((
        BridgePlugin,
        MovingPlugin,
        ScreenPlugin,
        crate::ui::UiPlugin,
    ))
    .insert_resource(Worlds::at(folder))
    .insert_resource(Screen::Playing);
    install(&mut app, sim, 1);
    app.world_mut().spawn((
        Window {
            resolution: (1600, 900).into(),
            ..default()
        },
        PrimaryWindow,
    ));
    app.update();
    app.update();
    app
}

fn steps(app: &mut App, frames: usize) {
    for _ in 0..frames {
        app.update();
    }
}

fn tap(app: &mut App, key_code: KeyCode) {
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .expect("a window");
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key: match key_code {
                KeyCode::Enter => Key::Enter,
                KeyCode::Escape => Key::Escape,
                KeyCode::Tab => Key::Tab,
                KeyCode::Space => Key::Space,
                _ => Key::Unidentified(NativeKey::Unidentified),
            },
            state,
            text: None,
            repeat: false,
            window,
        });
        steps(app, 2);
    }
}

fn life(app: &App) -> &Life {
    app.world().resource::<Life>()
}

fn world(app: &App) -> &World {
    app.world().resource::<Timeline>().world()
}

/// Whether nothing above an entity keeps it off the screen, and whether it hangs
/// under a life's own root.
fn seen(app: &App, mut at: Entity) -> (bool, bool) {
    let (mut shown, mut own) = (true, false);
    loop {
        let entity = app.world().entity(at);
        shown &= entity
            .get::<Node>()
            .is_none_or(|n| n.display != Display::None);
        shown &= entity.get::<Visibility>() != Some(&Visibility::Hidden);
        own |= entity.contains::<LifeRoot>();
        match entity.get::<ChildOf>() {
            Some(parent) => at = parent.parent(),
            None => return (shown, own),
        }
    }
}

/// The words on screen that are not the life's own, and the buttons of the life.
fn on_screen(app: &mut App) -> (Vec<String>, Vec<Entity>) {
    let mut texts = app.world_mut().query::<(Entity, &Text)>();
    let texts: Vec<(Entity, String)> = texts
        .iter(app.world())
        .map(|(e, t)| (e, t.0.clone()))
        .collect();
    let foreign = texts
        .into_iter()
        .filter(|(e, words)| !words.is_empty() && seen(app, *e) == (true, false))
        // Saving stays the player's, and so does what it says.
        .filter(|(_, words)| words != SAVE_NOTICE)
        .map(|t| t.1)
        .collect();
    let mut buttons = app.world_mut().query_filtered::<Entity, With<Button>>();
    let buttons: Vec<Entity> = buttons.iter(app.world()).collect();
    let buttons = buttons
        .into_iter()
        .filter(|e| seen(app, *e) == (true, true));
    (foreign, buttons.collect())
}

fn nothing_of_the_gods(app: &mut App, after: &str) {
    assert!(life(app).on(), "{after}: the life is gone");
    let selection = *app.world().resource::<Selection>();
    assert_eq!(selection, Selection::None, "{after}");
    let mut slots = app.world_mut().query_filtered::<&Node, With<SlotRoot>>();
    for node in slots.iter(app.world()) {
        assert_eq!(node.display, Display::None, "{after}: the panels are up");
    }
    assert_eq!(on_screen(app).0, Vec::<String>::new(), "{after}");
}

/// Back to the world after a key that opened a menu.
fn back(app: &mut App) {
    app.world_mut()
        .resource_mut::<Screen>()
        .set_if_neq(Screen::Playing);
    steps(app, 3);
}

fn take_up(app: &mut App, who: PersonId) {
    app.world_mut()
        .resource_mut::<Timeline>()
        .command(Command::Live { person: who });
    // Until the evening has come and the veil is gone.
    for _ in 0..600 {
        app.world_mut().resource_mut::<Life>().veiled += 0.1;
        app.update();
        if life(app).on() && life(app).stage() == Stage::Evening {
            break;
        }
    }
    steps(app, 3);
}

fn somebody(world: &World) -> PersonId {
    let may = |p: &PersonId| life::refusal_to_live(world, *p).is_none();
    *world.residents.iter().find(|p| may(p)).expect("somebody")
}

#[test]
fn no_key_and_no_button_shows_anything_of_the_gods_in_a_life() {
    let mut app = game(village());
    // The god has things open when the life begins.
    *app.world_mut().resource_mut::<Selection>() = Selection::Village;
    steps(&mut app, 3);
    assert!(!on_screen(&mut app).0.is_empty(), "the god sees panels");
    for act in [Act::Chronicle, Act::Stories] {
        tap(&mut app, act.usual());
    }
    back(&mut app);
    let who = somebody(world(&app));
    take_up(&mut app, who);
    nothing_of_the_gods(&mut app, "at the start");

    let mut keys: Vec<KeyCode> = Act::ALL.iter().map(|a| a.usual()).collect();
    use KeyCode::*;
    keys.extend([
        Enter, Escape, Tab, Backspace, ArrowUp, ArrowDown, ArrowLeft, ArrowRight, Space, Digit1,
        Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0, F1, F2, F3, F4, F5,
        F6, F7, F8, F9, F10, F11, F12, KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ,
        KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY,
        KeyZ,
    ]);
    let events = world(&app).events.len();
    let tick = world(&app).tick;
    // With nothing open, and with oneself open.
    for open in [false, true] {
        for &key in &keys {
            // Space lets the season pass and has its own test.
            if key == Act::Pause.usual() {
                continue;
            }
            if open && life(&app).open.is_none() {
                app.world_mut()
                    .resource_mut::<Life>()
                    .wanted
                    .push(Do::Person(who));
                steps(&mut app, 3);
            }
            // Not Enter or a number: those choose, which is the player's to do.
            let chooses = matches!(key, Enter | NumpadEnter)
                || (open && format!("{key:?}").starts_with("Digit"));
            if chooses {
                continue;
            }
            tap(&mut app, key);
            if *app.world().resource::<Screen>() != Screen::Playing {
                back(&mut app);
            }
            nothing_of_the_gods(&mut app, &format!("{key:?}"));
            if life(&app).leaving {
                tap(&mut app, Escape);
                assert!(!life(&app).leaving, "Escape stays");
            }
        }
    }
    assert_eq!(world(&app).events.len(), events, "no key did a thing");
    assert_eq!(world(&app).tick, tick, "time stood still");

    // Every button there is, on every page: a person, then what it opens.
    let people = page::roster(world(&app), who);
    for person in people {
        app.world_mut()
            .resource_mut::<Life>()
            .wanted
            .push(Do::Person(person));
        steps(&mut app, 3);
        nothing_of_the_gods(&mut app, "a person's page");
        for button in on_screen(&mut app).1 {
            let what = app.world().get::<Do>(button);
            // All of the life's buttons say what they ask for, or are none of
            // the god's: the menu button among them.
            assert!(what.is_some(), "a button that does something else");
        }
    }
}

#[test]
fn a_sentence_is_chosen_answered_and_left_behind_by_keys() {
    let mut app = game(village());
    let who = somebody(world(&app));
    take_up(&mut app, who);
    // Oneself comes first: Enter opens, a number chooses.
    tap(&mut app, KeyCode::Enter);
    assert_eq!(life(&app).open, Some(who));
    let before = world(&app).events.len();
    tap(&mut app, KeyCode::Digit1);
    assert!(world(&app).events.len() > before, "the command was given");
    assert!(life(&app).said.is_some(), "and answered");
    nothing_of_the_gods(&mut app, "the answer");
    tap(&mut app, KeyCode::Escape);
    assert_eq!(life(&app).open, None);
    assert_eq!(*app.world().resource::<Screen>(), Screen::Playing);

    // The season passes on the key that pauses, up to another evening.
    let tick = world(&app).tick;
    tap(&mut app, KeyCode::Space);
    for _ in 0..400 {
        app.world_mut().resource_mut::<Life>().veiled += 0.1;
        app.update();
        if life(&app).stage() == Stage::Evening {
            break;
        }
    }
    assert!(world(&app).tick > tick + 30 * DAY);

    // Leaving takes a second press, and gives the god's world back.
    tap(&mut app, Act::LeaveLife.usual());
    assert!(life(&app).leaving);
    tap(&mut app, KeyCode::Enter);
    steps(&mut app, 3);
    assert!(!life(&app).on());
    assert_eq!(life::standing(world(&app)), Standing::God);
    let mut slots = app.world_mut().query_filtered::<&Node, With<SlotRoot>>();
    assert!(slots.iter(app.world()).all(|n| n.display != Display::None));
}

#[test]
fn death_is_told_quietly_and_the_heir_goes_on_by_mouse() {
    let mut app = game(village());
    let now = world(&app).tick;
    let residents = world(&app).residents.clone();
    let old = residents
        .into_iter()
        .max_by_key(|p| world(&app).person(*p).age(now))
        .expect("somebody");
    take_up(&mut app, old);
    while !world(&app).person(old).is_dead() {
        assert!(world(&app).tick < now + 80 * YEAR);
        app.world_mut().resource_mut::<Timeline>().skip(30 * DAY);
        app.update();
    }
    steps(&mut app, 3);
    assert_eq!(life(&app).stage(), Stage::Over);
    let shown = page::page(life(&app), world(&app));
    let sheet = shown.sheet.expect("a page");
    assert_eq!(sheet.title, world(&app).person(old).name());
    assert!(sheet.lines[0].contains("at "), "{:?}", sheet.lines);
    assert!(shown.strip.is_none() && shown.people.is_empty());
    nothing_of_the_gods(&mut app, "after the death");
    // Whatever it offers can be pressed, and leads somewhere.
    let first = on_screen(&mut app).1;
    assert!(!first.is_empty());
    let (_, what) = sheet.buttons[0].clone();
    let button = first
        .into_iter()
        .find(|b| app.world().get::<Do>(*b) == Some(&what))
        .expect("the first button");
    app.world_mut().trigger(Activate { entity: button });
    steps(&mut app, 3);
    assert!(life(&app).stage() != Stage::Over || what == Do::Leave);
}

#[test]
fn a_story_is_put_in_its_own_words_and_answered() {
    let mut app = game(village());
    let who = somebody(world(&app));
    take_up(&mut app, who);
    for _ in 0..12 {
        let evening = life::evening(world(&app)).expect("an evening");
        let story = evening.open.iter().find_map(|o| match o.choice {
            Choice::Tell { .. } => Some((o.choice, o.to)),
            _ => None,
        });
        if let Some((choice, to)) = story {
            let names = words::Names { world: world(&app) };
            let sentence = names.choice(choice, to);
            assert!(sentence.contains('\u{201c}'), "{sentence}");
            assert!(!sentence.contains("your doing"), "{sentence}");
            app.world_mut()
                .resource_mut::<Life>()
                .wanted
                .extend([Do::Person(to.expect("a listener")), Do::Choose(choice, to)]);
            steps(&mut app, 3);
            let said = life(&app).said.clone().expect("an answer");
            assert!(!said.starts_with("Nothing came of it"), "{said}");
            return;
        }
        tap(&mut app, KeyCode::Space);
        for _ in 0..400 {
            app.world_mut().resource_mut::<Life>().veiled += 0.1;
            app.update();
            if life(&app).stage() == Stage::Evening {
                break;
            }
        }
    }
    panic!("no story to tell in three years");
}

#[test]
fn what_is_personal_comes_first_on_at_most_five_lines() {
    let mut app = game(village());
    let who = somebody(world(&app));
    take_up(&mut app, who);
    for person in page::roster(world(&app), who) {
        app.world_mut()
            .resource_mut::<Life>()
            .wanted
            .push(Do::Person(person));
        steps(&mut app, 3);
        let panel = page::page(life(&app), world(&app)).panel.expect("open");
        let lines = panel.rows.len() + usize::from(panel.more > 0);
        assert!(lines <= AT_ONCE, "{:?}", panel.rows);
        // The lines that open a list come last, and none of their own kind
        // stands beside them.
        let mut groups = 0;
        for row in &panel.rows {
            match row.what {
                Do::Group(_) => groups += 1,
                Do::Choose(choice, _) if words::Group::of(choice).is_none() => {
                    assert_eq!(groups, 0, "{:?}", panel.rows);
                }
                _ => {}
            }
        }
        let group = panel.rows.iter().find_map(|r| match r.what {
            Do::Group(g) => Some(g),
            _ => None,
        });
        if let Some(group) = group {
            app.world_mut()
                .resource_mut::<Life>()
                .wanted
                .push(Do::Group(group));
            steps(&mut app, 3);
            tap(&mut app, KeyCode::Escape);
            assert_eq!(life(&app).open, Some(person), "Escape leads back");
            let back = page::page(life(&app), world(&app)).panel.expect("open");
            assert!(!back.within);
        }
    }
    let long =
        "in year 3 at the river, many went hungry; Ada Holm died of it; the rival god sent it";
    let short = words::cut(long).expect("cut");
    assert!(
        short.chars().count() <= 75 && short.ends_with('\u{2026}'),
        "{short}"
    );
    assert_eq!(words::cut("Ask Ada to marry you"), None);
}

#[test]
fn courting_is_never_offered_to_or_by_anybody_under_18() {
    let sim = village();
    let world = sim.world();
    let age = |p: &PersonId| world.person(*p).age(world.tick);
    let child = *world
        .residents
        .iter()
        .find(|p| age(p) < 18)
        .expect("a child");
    let grown = *world
        .residents
        .iter()
        .find(|p| age(p) >= 18)
        .expect("grown");
    let offered = |me: PersonId, other: PersonId| {
        let open = |choice| Open {
            choice,
            to: Some(other),
            minutes: 60,
        };
        let evening = Evening {
            free_at: 0,
            until: 180,
            beside: Vec::new(),
            standing: None,
            open: vec![open(Choice::Court(other)), open(Choice::Refuse(other))],
        };
        words::open_with(world, &evening, me, other).len()
    };
    assert_eq!(offered(grown, child), 0);
    assert_eq!(offered(child, grown), 0);
    let other = world
        .residents
        .iter()
        .find(|p| age(p) >= 18 && **p != grown);
    assert_eq!(offered(grown, *other.expect("another")), 2);
}

#[test]
fn a_long_sentence_breaks_in_even_lines() {
    let long = "He leaves his wife Beatrix and four children, Alvin\u{a0}(41), \
                Inga\u{a0}(32), Oda\u{a0}(23) and Helga\u{a0}(19).";
    let lines: Vec<usize> = words::balanced(long)
        .lines()
        .map(|l| l.chars().count())
        .collect();
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|l| *l > 30 && *l <= 64), "{lines:?}");
    assert_eq!(words::balanced(long).replace('\n', " "), long);
    assert_eq!(words::balanced("She died."), "She died.");
}

/// What must not be said of anybody young, nor to them.
const AS_OF_COURTING: [&str; 10] = [
    "like", "fond", "love", "heart", "marr", "promised", "court", "warm", "distance", "care for",
];

#[test]
fn whoever_is_under_18_is_named_as_what_they_are() {
    use Reason::*;
    let sim = village();
    let mut world = sim.world().clone();
    for person in &mut world.people {
        person.born = world.tick - 15 * YEAR;
    }
    let relations = [
        Relation::Partner,
        Relation::Parent,
        Relation::Child,
        Relation::Sibling,
        Relation::Kin,
        Relation::Love,
        Relation::Friend,
        Relation::Grudge,
        Relation::Liked,
        Relation::Disliked,
        Relation::Known,
        Relation::Stranger,
    ];
    let reasons = [
        Unmoved,
        Stranger,
        LarderLow,
        LarderFull,
        Gain,
        TakesWork,
        Grief,
        Newborn,
        Helped,
        TurnedThemAway,
        Old,
        Young,
        Feud,
        Likes,
        Dislikes,
        LovesAnother,
        Proud,
        Generous,
        NoRoom,
        Regarded,
        LittleRegard,
        AskedAgain,
        Restless,
        Trouble,
        Refused,
        Promised,
        TooStubborn,
        HouseStays,
    ];
    let clean = |words: &str| {
        let lower = words.to_lowercase();
        for no in AS_OF_COURTING {
            assert!(!lower.contains(no), "{words}");
        }
    };
    let names = Names { world: &world };
    let trades = [Occupation::Farmer, Occupation::Child, Occupation::Crafter];
    for &person in &world.residents {
        for is in relations {
            for trade in trades {
                let house = OfHouse {
                    parent: Some((Sex::Male, Occupation::Farmer)),
                    next_door: trade == Occupation::Child,
                };
                for child in [Some(house), None] {
                    let met = Met {
                        id: person,
                        name: world.person(person).name(),
                        age: 15,
                        trade,
                        married: true,
                        is,
                        feud: false,
                        in_need: false,
                        lately: Vec::new(),
                        toward: None,
                        child,
                    };
                    let (line, known) = words::about(&world, &met, 30);
                    assert!(line.starts_with("15, "), "{line}");
                    clean(&line);
                    known.iter().for_each(|k| clean(k));
                }
            }
        }
        for reason in reasons {
            clean(&names.why(person, Choice::Trade(Occupation::Farmer), reason));
        }
    }
    // As it is said of a farmer's child who learns the trade at home.
    let person = world.residents[0];
    let met = |trade| Met {
        id: person,
        name: "Ada Holm".into(),
        age: 15,
        trade,
        married: false,
        is: Relation::Liked,
        feud: false,
        in_need: false,
        lately: Vec::new(),
        toward: None,
        child: Some(OfHouse {
            parent: Some((Sex::Male, Occupation::Farmer)),
            next_door: true,
        }),
    };
    let learns = words::about(&world, &met(Occupation::Farmer), 30).0;
    assert!(learns.contains("learns to farm with"), "{learns}");
    let home = words::about(&world, &met(Occupation::Child), 30).0;
    assert!(
        home.contains("farmer's") && home.contains("from next door"),
        "{home}"
    );
}

#[test]
fn everybody_beside_opens_something_and_stories_tell_themselves_apart() {
    // Old enough a village to have stories to tell apart.
    let mut sim = village();
    sim.advance(8 * YEAR);
    let mut app = game(sim);
    let who = somebody(world(&app));
    take_up(&mut app, who);
    let mut stories = 0;
    let evening = kepler_sim::life::evening(world(&app)).expect("an evening");
    // Everybody a click or a key can reach, shown in the bar or not.
    let all: Vec<PersonId> = [who]
        .into_iter()
        .chain(evening.beside.iter().map(|m| m.id))
        .collect();
    for person in all {
        app.world_mut()
            .resource_mut::<Life>()
            .wanted
            .push(Do::Person(person));
        steps(&mut app, 3);
        let panel = page::page(life(&app), world(&app)).panel.expect("opens");
        assert!(!panel.rows.is_empty() || panel.said.is_some(), "{panel:?}");
        // One story alone stands among the rest, and says whom it is told.
        for row in &panel.rows {
            if matches!(row.what, Do::Choose(Choice::Tell { .. }, _)) {
                told_apart(row.words.split_once(": ").expect("whom").1);
                stories += 1;
            }
        }
        if !panel
            .rows
            .iter()
            .any(|r| r.what == Do::Group(words::Group::Tales))
        {
            continue;
        }
        app.world_mut()
            .resource_mut::<Life>()
            .wanted
            .push(Do::Group(words::Group::Tales));
        steps(&mut app, 3);
        let mut lines = std::collections::BTreeSet::new();
        loop {
            let panel = page::page(life(&app), world(&app)).panel.expect("open");
            for row in &panel.rows {
                assert!(!row.words.starts_with("Tell "), "{}", row.words);
                told_apart(&row.words);
                stories += 1;
            }
            let new = panel.rows.iter().filter(|r| lines.insert(r.words.clone()));
            let new = new.count();
            if new == 0 || panel.more == 0 {
                break;
            }
            assert_eq!(new, panel.rows.len(), "two alike: {:?}", panel.rows);
            app.world_mut().resource_mut::<Life>().wanted.push(Do::More);
            steps(&mut app, 3);
        }
    }
    assert!(stories > 0, "no story was to be told");
}

/// A line of the list of stories: never cut, and when it was stands last.
fn told_apart(line: &str) {
    assert!(!line.contains('\u{2026}'), "{line}");
    let when = line.rsplit(", ").next().expect("a when");
    let dated = when.starts_with("year ") || when == "long ago" || when.ends_with("time");
    assert!(dated, "{line}");
}

#[test]
fn a_click_anywhere_on_somebody_is_on_them() {
    let (feet, head) = (Vec2::new(600.0, 580.0), Vec2::new(604.0, 430.0));
    for at in [feet, head, feet.lerp(head, 0.5), Vec2::new(625.0, 560.0)] {
        assert!(from_body(at, feet, head) <= CLICK_PX, "{at}");
    }
    // Their neighbour, and the sky above them.
    assert!(from_body(Vec2::new(700.0, 500.0), feet, head) > CLICK_PX);
    assert!(from_body(Vec2::new(604.0, 360.0), feet, head) > CLICK_PX);
}
