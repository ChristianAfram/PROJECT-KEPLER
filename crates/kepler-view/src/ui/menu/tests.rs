//! The menus without a window: real key events, real widgets and real worlds
//! on disk, in a folder of their own.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use bevy::asset::AssetPlugin;
use bevy::input::ButtonState;
use bevy::input::InputPlugin;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input_focus::{InputDispatchPlugin, InputFocusPlugin};
use bevy::text::TextPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::ui_widgets::{ButtonPlugin, TextInputPlugin};
use bevy::window::{Ime, PrimaryWindow};
use kepler_sim::Sim;

use super::*;
use crate::bridge::{BridgePlugin, install};
use crate::keys::key_name;
use crate::moving::{Moving, MovingPlugin};
use crate::screen::ScreenPlugin;
use kepler_sim::Bonds;

struct Game {
    app: App,
    window: Entity,
    folder: PathBuf,
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn folder() -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let at = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("kepler-menu-{}-{at}", std::process::id());
    std::env::temp_dir().join(name)
}

/// Nothing here works out what is visible, and the keys only step to what is.
fn show_all(mut all: Query<&mut InheritedVisibility>) {
    for mut visibility in &mut all {
        visibility.set_if_neq(InheritedVisibility::VISIBLE);
    }
}

fn window(wide: u32, high: u32) -> Window {
    Window {
        resolution: (wide, high).into(),
        ..default()
    }
}

impl Game {
    fn on(screen: Screen) -> Self {
        let folder = folder();
        let _ = fs::remove_dir_all(&folder);
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TextPlugin,
            InputPlugin,
            InputFocusPlugin,
            InputDispatchPlugin,
            ButtonPlugin,
            TextInputPlugin,
        ))
        .add_message::<Ime>()
        .add_message::<bevy::window::CursorMoved>()
        .add_message::<bevy::picking::events::PointerRelease>()
        .init_resource::<bevy::picking::events::PointerState>()
        .init_resource::<bevy::ui::UiScale>()
        .init_resource::<Selection>()
        .add_plugins((BridgePlugin, MovingPlugin, ScreenPlugin, MenuPlugin))
        .insert_resource(Worlds::at(folder.clone()))
        .insert_resource(screen)
        .add_systems(PostUpdate, show_all.before(view::redraw));
        install(&mut app, Sim::new(7), 1);
        let window = app
            .world_mut()
            .spawn((window(1920, 1080), PrimaryWindow))
            .id();
        app.update();
        app.update();
        Self {
            app,
            window,
            folder,
        }
    }

    fn update(&mut self) {
        self.app.update();
    }

    fn resize(&mut self, wide: u32, high: u32) {
        let mut entity = self.app.world_mut().entity_mut(self.window);
        *entity.get_mut::<Window>().unwrap() = window(wide, high);
        self.update();
    }

    fn send(&mut self, key_code: KeyCode, logical: Key, state: ButtonState) {
        let text = match (&logical, state) {
            (Key::Character(c), ButtonState::Pressed) => Some(c.clone()),
            (Key::Space, ButtonState::Pressed) => Some(" ".into()),
            _ => None,
        };
        self.app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key: logical,
            state,
            text,
            repeat: false,
            window: self.window,
        });
    }

    fn tap(&mut self, key_code: KeyCode, logical: Key) {
        self.send(key_code, logical.clone(), ButtonState::Pressed);
        self.update();
        self.send(key_code, logical, ButtonState::Released);
        self.update();
    }

    fn key(&mut self, key_code: KeyCode) {
        let logical = match key_code {
            KeyCode::Enter => Key::Enter,
            KeyCode::Escape => Key::Escape,
            KeyCode::Tab => Key::Tab,
            KeyCode::Space => Key::Space,
            KeyCode::ArrowUp => Key::ArrowUp,
            KeyCode::ArrowDown => Key::ArrowDown,
            KeyCode::Backspace => Key::Backspace,
            KeyCode::F2 => Key::F2,
            KeyCode::F6 => Key::F6,
            other => Key::Character(key_name(other).to_lowercase().into()),
        };
        self.tap(key_code, logical);
    }

    /// Let this much real time go by in one frame.
    fn pass(&mut self, seconds: u64) {
        let long = TimeUpdateStrategy::ManualDuration(Duration::from_secs(seconds));
        self.app.insert_resource(long);
        self.update();
        let short = TimeUpdateStrategy::ManualDuration(Duration::from_millis(5));
        self.app.insert_resource(short);
    }

    fn screen(&self) -> Screen {
        *self.app.world().resource::<Screen>()
    }

    fn page(&self) -> Option<Page> {
        self.app.world().resource::<Menu>().page(self.screen())
    }

    fn worlds(&self) -> &Worlds {
        self.app.world().resource::<Worlds>()
    }

    fn here(&self) -> &Here {
        self.app.world().resource::<Here>()
    }

    fn find(&mut self, what: Do) -> Option<Entity> {
        let world = self.app.world_mut();
        let mut buttons = world.query::<(Entity, &Do)>();
        buttons
            .iter(world)
            .find_map(|(e, d)| (*d == what).then_some(e))
    }

    /// Click a button that is on the screen.
    fn press(&mut self, what: Do) {
        let entity = self
            .find(what)
            .unwrap_or_else(|| panic!("no button {what:?}"));
        self.app.world_mut().trigger(Activate { entity });
        self.update();
        self.update();
    }

    fn focused(&self) -> Option<Do> {
        let focus = self.app.world().resource::<InputFocus>().get()?;
        self.app.world().get::<Do>(focus).copied()
    }

    /// Arrow down until the focus stands on `what`.
    fn walk_to(&mut self, what: Do) {
        for _ in 0..60 {
            if self.focused() == Some(what) {
                return;
            }
            self.key(KeyCode::Tab);
        }
        panic!("the keys never reach {what:?}");
    }

    fn texts(&mut self) -> String {
        let world = self.app.world_mut();
        let mut texts = world.query::<&Text>();
        let all: Vec<_> = texts.iter(world).map(|t| t.0.clone()).collect();
        all.join("\n")
    }

    /// Run until no world is on its way and none is being written.
    fn settle(&mut self) {
        for _ in 0..20_000 {
            self.update();
            let menu = self.app.world().resource::<Menu>();
            if !self.worlds().is_opening() && !self.worlds().is_saving() && menu.then.is_none() {
                self.update();
                if !self.worlds().is_saving() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("the worlds never came to rest");
    }

    /// Found a world from the title and wait until it is on disk.
    fn found(&mut self, name: &str) {
        self.press(Do::NewWorld);
        self.app.world_mut().resource_mut::<Menu>().draft.name = name.into();
        let world = self.app.world_mut();
        for (field, mut text) in world.query::<(&Field, &mut EditableText)>().iter_mut(world) {
            if *field == Field::Name {
                text.editor.set_text(name);
            }
        }
        self.update();
        self.press(Do::Found);
        self.settle();
        assert_eq!(self.here().name, name);
    }

    fn pause(&mut self) {
        self.key(KeyCode::Escape);
        assert_eq!(self.page(), Some(Page::Pause));
    }

    fn exits(&mut self) -> usize {
        let messages = self.app.world().resource::<Messages<AppExit>>();
        messages.len()
    }
}

#[test]
fn the_title_appears_and_continue_opens_the_latest_world() {
    let mut game = Game::on(Screen::Title);
    assert!(game.texts().contains("KEPLER"));
    assert!(game.texts().contains("Four lands that live without you"));
    assert_eq!(game.find(Do::Continue), None, "no world yet");
    assert_eq!(game.focused(), Some(Do::NewWorld));

    game.found("Older");
    game.pause();
    game.press(Do::ToTitle);
    game.settle();
    game.found("Newer");
    game.pause();
    game.press(Do::ToTitle);
    game.settle();
    // Both were saved within a second or two; make the order certain.
    let card = game.folder.join("world-older.card");
    let mut lines = crate::notebook::read(&card).unwrap();
    lines.insert("saved".into(), "1".into());
    crate::notebook::write(&card, &lines).unwrap();
    game.press(Do::Worlds);
    game.press(Do::Back);

    assert!(game.texts().contains("Continue: Newer"));
    game.press(Do::Continue);
    game.settle();
    assert_eq!(
        (game.screen(), game.here().name.as_str()),
        (Screen::Playing, "Newer")
    );
    assert_eq!(game.find(Do::Continue), None, "the menus are gone");
}

#[test]
fn a_world_is_founded_by_the_keyboard_alone() {
    let mut game = Game::on(Screen::Title);
    game.walk_to(Do::NewWorld);
    game.key(KeyCode::Enter);
    assert_eq!(game.page(), Some(Page::NewWorld));
    let name = game.app.world().resource::<Menu>().draft.name.clone();
    // Onto the name, which has the focus, more is typed.
    game.key(KeyCode::KeyX);
    game.walk_to(Do::Land(Homeland::Snow));
    game.key(KeyCode::Enter);
    assert_eq!(
        game.app.world().resource::<Menu>().draft.land,
        Homeland::Snow
    );
    assert_eq!(game.focused(), Some(Do::Land(Homeland::Snow)), "it stays");
    game.walk_to(Do::Found);
    game.key(KeyCode::Enter);
    game.settle();
    assert_eq!(game.screen(), Screen::Playing);
    assert!(game.here().is_kept());
    assert_eq!(game.here().name, format!("{name}x"));
    let timeline = game.app.world().resource::<Timeline>();
    assert_eq!(timeline.shown(), Homeland::Snow);
    assert_eq!(game.worlds().list().len(), 1);
}

#[test]
fn escape_walks_back_from_every_page_and_never_quits() {
    let mut game = Game::on(Screen::Title);
    for (what, page) in [
        (Do::NewWorld, Page::NewWorld),
        (Do::Worlds, Page::Worlds),
        (Do::Settings, Page::Settings),
        (Do::Help, Page::Help),
    ] {
        game.press(what);
        assert_eq!(game.page(), Some(page));
        game.key(KeyCode::Escape);
        assert_eq!(game.page(), Some(Page::Title), "from {page:?}");
        assert_eq!(game.focused(), Some(what), "back where it was");
    }
    game.press(Do::Settings);
    game.press(Do::KeysPage);
    game.key(KeyCode::Escape);
    assert_eq!(game.page(), Some(Page::Settings));
    game.key(KeyCode::Escape);
    for _ in 0..3 {
        game.key(KeyCode::Escape);
    }
    assert_eq!(
        (game.screen(), game.page()),
        (Screen::Title, Some(Page::Title))
    );

    let mut game = Game::on(Screen::Playing);
    game.pause();
    for (what, page) in [
        (Do::CopyAs, Page::Copy),
        (Do::Worlds, Page::Worlds),
        (Do::Settings, Page::Settings),
        (Do::Help, Page::Help),
    ] {
        game.press(what);
        assert_eq!(game.page(), Some(page));
        game.key(KeyCode::Escape);
        assert_eq!(game.page(), Some(Page::Pause), "from {page:?}");
    }
    game.key(KeyCode::Escape);
    assert_eq!(game.screen(), Screen::Playing);
    game.update();
    assert_eq!(
        game.screen(),
        Screen::Playing,
        "the press is not used twice"
    );
    assert_eq!(game.exits(), 0);
}

#[test]
fn what_is_typed_does_not_reach_the_world() {
    let mut game = Game::on(Screen::Title);
    game.press(Do::NewWorld);
    let before = game.app.world().resource::<Timeline>().speed();
    for key in [KeyCode::Space, KeyCode::KeyH, KeyCode::Digit4, KeyCode::F2] {
        let logical = match key {
            KeyCode::Space => Key::Space,
            KeyCode::F2 => Key::F2,
            other => Key::Character(key_name(other).to_lowercase().into()),
        };
        game.send(key, logical.clone(), ButtonState::Pressed);
        game.update();
        let input = game.app.world().resource::<ButtonInput<KeyCode>>();
        assert!(!input.just_pressed(key), "{key:?} was left for others");
        game.send(key, logical, ButtonState::Released);
        game.update();
    }
    assert_eq!(game.page(), Some(Page::NewWorld));
    let draft = &game.app.world().resource::<Menu>().draft;
    assert!(draft.name.ends_with(" h4"), "typed: {}", draft.name);
    let timeline = game.app.world().resource::<Timeline>();
    assert_eq!((timeline.speed(), timeline.visit()), (before, 0));
    // The seed takes digits only.
    let seed = game.app.world().resource::<Menu>().draft.seed.clone();
    game.key(KeyCode::Tab);
    game.key(KeyCode::KeyA);
    game.key(KeyCode::Digit5);
    assert_eq!(
        game.app.world().resource::<Menu>().draft.seed,
        format!("{seed}5")
    );
}

#[test]
fn a_key_that_is_taken_is_refused_by_name() {
    let mut game = Game::on(Screen::Title);
    game.press(Do::Settings);
    game.press(Do::KeysPage);
    // By the keyboard: Enter must not become the new key.
    game.walk_to(Do::Rebind(Act::Map));
    game.key(KeyCode::Enter);
    assert!(
        game.texts()
            .contains("Press a key for \"Map of the lands and roads\"")
    );
    game.key(KeyCode::KeyW);
    let map = |game: &Game| game.app.world().resource::<Keys>().of(Act::Map);
    assert_eq!(map(&game), KeyCode::KeyM);
    assert!(
        game.texts()
            .contains("W is already used for \"Move forward\"."),
        "{}",
        game.texts()
    );

    game.press(Do::Rebind(Act::Map));
    game.key(KeyCode::Escape);
    assert_eq!((map(&game), game.page()), (KeyCode::KeyM, Some(Page::Keys)));

    game.press(Do::Rebind(Act::Map));
    game.key(KeyCode::KeyN);
    assert_eq!(map(&game), KeyCode::KeyN);
    assert_eq!(game.focused(), Some(Do::Rebind(Act::Map)));
    game.press(Do::UsualKeys);
    assert_eq!(map(&game), KeyCode::KeyM);
}

#[test]
fn every_action_is_in_the_help_and_on_the_keys_page() {
    let mut game = Game::on(Screen::Title);
    let mut keys = Keys::default();
    keys.give(Act::Map, KeyCode::KeyN).unwrap();
    game.app.insert_resource(keys);
    game.press(Do::Help);
    let help = game.texts();
    for &act in Act::ALL {
        let lines: Vec<_> = help.lines().collect();
        let at = lines.iter().position(|l| *l == act.words());
        let at = at.unwrap_or_else(|| panic!("{act:?} is not in the help"));
        let key = game.app.world().resource::<Keys>().of(act);
        assert!(lines.contains(&key_name(key)), "{act:?} at {at}");
    }
    assert!(help.lines().any(|l| l == "N"), "the key it has now");
    game.press(Do::Back);
    game.press(Do::Settings);
    game.press(Do::KeysPage);
    let page = game.texts();
    for &act in Act::ALL {
        assert!(page.lines().any(|l| l == act.words()), "{act:?}");
        assert!(game.find(Do::Rebind(act)).is_some(), "{act:?}");
    }
}

#[test]
fn the_help_key_stops_time_and_gives_it_back() {
    let mut game = Game::on(Screen::Playing);
    game.key(KeyCode::KeyH);
    assert_eq!(
        (game.screen(), game.page()),
        (Screen::Paused, Some(Page::Help))
    );
    game.key(KeyCode::KeyH);
    assert_eq!(game.screen(), Screen::Playing);
    game.key(KeyCode::KeyH);
    game.key(KeyCode::Escape);
    assert_eq!(game.screen(), Screen::Playing);
}

#[test]
fn the_world_behind_the_title_is_never_saved() {
    let mut game = Game::on(Screen::Title);
    for _ in 0..5 {
        game.pass(400);
    }
    game.settle();
    assert_eq!(game.worlds().list(), []);

    game.found("Kept");
    let file = game.folder.join("world-kept.kepler");
    game.pause();
    // What happens after the last save is kept on the way to the title.
    game.app.world_mut().resource_mut::<Timeline>().skip(5_000);
    let tick = game.app.world().resource::<Timeline>().world().tick;
    game.press(Do::ToTitle);
    game.settle();
    assert_eq!(game.screen(), Screen::Title);
    assert!(!game.here().is_kept());
    let card = game.worlds().list().remove(0).card.unwrap();
    assert_eq!(card.tick, tick);

    let written = fs::read(&file).unwrap();
    let saves = game.worlds().saves;
    for _ in 0..5 {
        game.pass(400);
    }
    game.settle();
    assert_eq!(game.worlds().saves, saves);
    assert_eq!(fs::read(&file).unwrap(), written);
    assert_eq!(game.worlds().list().len(), 1);
}

#[test]
fn a_save_by_hand_is_told_and_one_by_itself_is_not() {
    let mut game = Game::on(Screen::Title);
    game.found("Told");
    let saves = game.worlds().saves;
    game.pass(400);
    game.settle();
    assert!(game.worlds().saves > saves, "it saved by itself");
    assert!(!game.texts().lines().any(|l| l == "Saved"));

    game.key(KeyCode::F6);
    game.settle();
    assert!(game.texts().lines().any(|l| l == "Saved"));
    assert_eq!(game.screen(), Screen::Playing);
}

#[test]
fn a_copy_is_kept_and_save_and_quit_writes_before_it_leaves() {
    let mut game = Game::on(Screen::Playing);
    game.pause();
    assert!(game.texts().contains("This world is not kept"));
    assert_eq!(game.find(Do::Save), None);
    game.press(Do::CopyAs);
    game.key(KeyCode::Enter);
    game.settle();
    assert_eq!(game.page(), Some(Page::Pause));
    assert_eq!(game.worlds().list()[0].name, "My world copy");

    game.press(Do::ToTitle);
    game.settle();
    game.found("Left");
    game.pause();
    assert!(game.find(Do::Save).is_some());
    let saves = game.worlds().saves;
    game.press(Do::SaveAndQuit);
    for _ in 0..2_000 {
        if game.exits() > 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
        game.update();
    }
    assert!(game.worlds().saves > saves);
    assert!(game.exits() > 0);
}

#[test]
fn removing_asks_once_more() {
    let mut game = Game::on(Screen::Title);
    game.found("Doomed");
    game.pause();
    game.press(Do::Worlds);
    assert_eq!(game.find(Do::Remove(0)), None, "it is being played");
    game.press(Do::Back);
    game.press(Do::ToTitle);
    game.settle();
    game.press(Do::Worlds);
    game.press(Do::Remove(0));
    assert_eq!(game.focused(), Some(Do::KeepIt), "the safe one");
    game.key(KeyCode::Escape);
    assert_eq!(game.worlds().list().len(), 1);
    game.press(Do::Remove(0));
    game.press(Do::RemoveNow(0));
    assert_eq!(game.worlds().list(), []);
    assert!(game.texts().contains("No world is kept yet"));
}

#[test]
fn a_failure_shows_and_offers_the_save_before() {
    let mut game = Game::on(Screen::Title);
    game.found("Broken");
    game.pause();
    game.press(Do::Save);
    game.settle();
    game.press(Do::ToTitle);
    game.settle();
    let file = game.folder.join("world-broken.kepler");
    fs::write(&file, b"not a world").unwrap();

    game.press(Do::Worlds);
    game.press(Do::Open(0));
    game.settle();
    assert!(game.texts().contains("That did not work"));
    assert_eq!(game.focused(), Some(Do::OpenBackup));
    assert_eq!(game.find(Do::Open(0)), None, "the page waits behind");
    game.press(Do::OpenBackup);
    game.settle();
    assert_eq!(game.screen(), Screen::Playing);
    assert_eq!(game.here().name, "Broken");
    // What `open_backup` leaves behind.
    assert!(game.folder.join("world-broken.kepler.damaged").exists());
}

#[test]
fn a_failure_while_playing_stops_time_until_it_is_closed() {
    let mut game = Game::on(Screen::Playing);
    let words = "The disk is full.".to_string();
    game.app.world_mut().resource_mut::<Worlds>().failure = Some(crate::bridge::worlds::Failure {
        words,
        backup_of: None,
    });
    game.update();
    game.update();
    assert_eq!(game.screen(), Screen::Paused);
    assert!(game.texts().contains("The disk is full."));
    assert_eq!(game.find(Do::OpenBackup), None);
    game.key(KeyCode::Escape);
    assert_eq!(game.screen(), Screen::Playing);
    assert!(game.worlds().failure.is_none());
}

#[test]
fn the_settings_page_changes_the_settings() {
    let mut game = Game::on(Screen::Title);
    game.press(Do::Settings);
    for &voice in &Voice::ALL {
        let was = game.app.world().resource::<Settings>().volume(voice);
        game.press(Do::Volume(voice, -1));
        let now = game.app.world().resource::<Settings>().volume(voice);
        assert_eq!(now, was - 10, "{voice:?}");
    }
    for what in [
        Do::Picture(Some(Quality::Low)),
        Do::Fullscreen,
        Do::Vsync,
        Do::Size(1),
        Do::Calm,
        Do::Hints,
        Do::Autosave(1),
    ] {
        game.press(what);
    }
    let s = game.app.world().resource::<Settings>();
    assert_eq!(s.quality, Some(Quality::Low));
    assert!(s.fullscreen && !s.vsync && s.calm && !s.hints);
    assert_eq!((s.scale, s.autosave_min), (110, 6));
    for _ in 0..12 {
        game.press(Do::Size(1));
    }
    // As far as the window has room, and further in a wider one.
    let scale = |game: &Game| game.app.world().resource::<Settings>().scale;
    assert_eq!(scale(&game), 120);
    game.resize(1240, 1400);
    game.press(Do::Size(-1));
    assert_eq!(scale(&game), 90, "from what is seen, not from the wish");
}

#[test]
fn the_focus_is_seen_and_every_button_is_reached_by_keys() {
    let mut game = Game::on(Screen::Title);
    for what in [Do::NewWorld, Do::Worlds, Do::Settings, Do::Help, Do::Quit] {
        game.walk_to(what);
        // The bar before the entry lights up, and before no other.
        game.pass(5);
        game.update();
        let world = game.app.world_mut();
        let mut entries = world.query::<(&Do, &Children)>();
        let lit: Vec<Do> = entries
            .iter(world)
            .filter(|(_, parts)| {
                let bar = world.get::<BackgroundColor>(parts[0]);
                bar.is_some_and(|bar| bar.0.alpha() > 0.9)
            })
            .map(|(what, _)| *what)
            .collect();
        assert_eq!(lit, [what]);
    }
    // On the pages it is a ring about the button.
    game.press(Do::Settings);
    game.walk_to(Do::Fullscreen);
    let entity = game.find(Do::Fullscreen).unwrap();
    let ring = game.app.world().get::<Outline>(entity).unwrap();
    assert_ne!(ring.color, Color::NONE);
    game.press(Do::Back);
    game.walk_to(Do::Quit);
    game.key(KeyCode::ArrowUp);
    assert_eq!(game.focused(), Some(Do::Help));
    game.key(KeyCode::ArrowDown);
    assert_eq!(game.focused(), Some(Do::Quit));
    // A click beside the buttons drops the focus; the keys find it again.
    game.app.world_mut().resource_mut::<InputFocus>().clear();
    game.key(KeyCode::Tab);
    assert!(game.focused().is_some());
    game.walk_to(Do::Quit);
    game.key(KeyCode::Enter);
    assert!(game.exits() > 0);
}

#[test]
fn keys_do_nothing_behind_the_panel() {
    for screen in [Screen::Title, Screen::Playing] {
        let mut game = Game::on(screen);
        let world = game.app.world_mut();
        world.init_resource::<crate::capture::Capture>();
        crate::moving::cover_first(world);
        let before = world.resource::<Timeline>().world().tick;
        let covered = |game: &Game| game.app.world().resource::<Moving>().covered();
        // Up from the first entry is Quit, and Enter would do it.
        for (key, logical) in [
            (KeyCode::ArrowUp, Key::ArrowUp),
            (KeyCode::Enter, Key::Enter),
            (KeyCode::Escape, Key::Escape),
        ] {
            assert!(covered(&game));
            game.send(key, logical, ButtonState::Pressed);
            game.update();
        }
        assert_eq!((game.exits(), game.screen()), (0, screen));
        assert!(!game.worlds().is_opening());
        while covered(&game) {
            game.update();
        }
        let after = game.app.world().resource::<Timeline>().world().tick;
        assert_eq!(before, after, "nobody saw time pass");
        for key in [KeyCode::ArrowUp, KeyCode::Enter, KeyCode::Escape] {
            game.send(
                key,
                Key::Unidentified(NativeKey::Unidentified),
                ButtonState::Released,
            );
        }
        game.update();
        if screen == Screen::Playing {
            game.pause();
            assert_eq!(game.screen(), Screen::Paused);
        }
    }
}

#[test]
fn a_pointer_that_lies_still_chooses_nothing() {
    let mut game = Game::on(Screen::Title);
    game.walk_to(Do::Settings);
    let help = game.find(Do::Help).unwrap();
    let hovered = bevy::picking::hover::Hovered(true);
    game.app.world_mut().entity_mut(help).insert(hovered);
    game.update();
    assert_eq!(game.focused(), Some(Do::Settings));
    let window = game.window;
    game.app
        .world_mut()
        .write_message(bevy::window::CursorMoved {
            window,
            position: Vec2::ONE,
            delta: None,
        });
    game.update();
    assert_eq!(game.focused(), Some(Do::Help));
}

#[test]
fn go_on_goes_on() {
    let mut game = Game::on(Screen::Playing);
    game.pause();
    game.press(Do::GoOn);
    assert_eq!((game.screen(), game.page()), (Screen::Playing, None));
}

/// Everything a button could have changed.
fn state(game: &mut Game) -> String {
    let (screen, page, exits) = (game.screen(), game.page(), game.exits());
    let world = game.app.world();
    let (menu, worlds) = (world.resource::<Menu>(), world.resource::<Worlds>());
    let list: Vec<_> = worlds.list().into_iter().map(|e| e.path).collect();
    format!(
        "{screen:?} {page:?} {exits} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {} {} {} {:?} {list:?}",
        world.resource::<Settings>(),
        world.resource::<Keys>(),
        menu.draft,
        menu.confirm,
        menu.waiting,
        menu.then,
        menu.notice,
        worlds.saves,
        worlds.is_opening(),
        worlds.is_saving(),
        worlds.failure,
    )
}

/// Make sure that `what` is not already the case.
fn unlike(game: &mut Game, what: Do) {
    let world = game.app.world_mut();
    match what {
        Do::Land(land) => {
            let other = Homeland::ALL.into_iter().find(|l| *l != land).unwrap();
            world.resource_mut::<Menu>().draft.land = other;
        }
        Do::Past(past) => world.resource_mut::<Menu>().draft.past = 1 - past.min(1),
        Do::Gods(gods) => {
            world.resource_mut::<Menu>().draft.gods = match gods {
                WithGods::On => WithGods::Off,
                WithGods::Off => WithGods::On,
            };
        }
        Do::Ties(ties) => {
            world.resource_mut::<Menu>().draft.ties = match ties {
                Bonds::On => Bonds::Off,
                Bonds::Off => Bonds::On,
            };
        }
        Do::Picture(quality) => {
            let other = [None, Some(Quality::Low)];
            let other = other.into_iter().find(|q| *q != quality).unwrap();
            world.resource_mut::<Settings>().quality = other;
        }
        Do::Volume(voice, _) => world.resource_mut::<Settings>().set_volume(voice, 50),
        Do::UsualKeys => {
            let mut keys = world.resource_mut::<Keys>();
            keys.give(Act::Map, KeyCode::KeyN).unwrap();
        }
        _ => {}
    }
}

#[test]
fn no_button_of_any_page_is_dead() {
    let failure = |game: &mut Game| {
        game.app.world_mut().resource_mut::<Worlds>().failure =
            Some(crate::bridge::worlds::Failure {
                words: "Torn".into(),
                backup_of: Some(game.folder.join("world-a.kepler")),
            });
        game.update();
        game.update();
    };
    // Where to start, whether the world is kept, and the way to the page.
    let pages: [(Screen, bool, &[Do]); 12] = [
        (Screen::Title, false, &[]),
        (Screen::Title, false, &[Do::NewWorld]),
        (Screen::Title, false, &[Do::Worlds]),
        (Screen::Title, false, &[Do::Worlds, Do::Remove(0)]),
        (Screen::Title, false, &[Do::Settings]),
        (Screen::Title, false, &[Do::Settings, Do::KeysPage]),
        (Screen::Title, false, &[Do::Help]),
        (Screen::Title, false, &[Do::OpenBackup]),
        (Screen::Playing, false, &[]),
        (Screen::Playing, false, &[Do::CopyAs]),
        (Screen::Title, true, &[]),
        (Screen::Title, true, &[Do::Worlds]),
    ];
    let mut pressed = std::collections::HashSet::new();
    for (screen, kept, way) in pages {
        let open = || {
            let mut game = Game::on(screen);
            if kept {
                game.found("Kept");
            } else {
                fs::create_dir_all(&game.folder).unwrap();
                fs::write(game.folder.join("world-a.kepler"), "not a world").unwrap();
                game.app.world_mut().resource_mut::<Menu>().edits += 1;
                game.update();
            }
            if game.screen() == Screen::Playing {
                game.pause();
            }
            for step in way {
                match step {
                    Do::OpenBackup => failure(&mut game),
                    step => game.press(*step),
                }
            }
            game
        };
        let mut game = open();
        let world = game.app.world_mut();
        let all: Vec<Do> = world.query::<&Do>().iter(world).copied().collect();
        assert!(!all.is_empty(), "{way:?}");
        for what in all {
            let mut game = open();
            unlike(&mut game, what);
            let before = state(&mut game);
            game.press(what);
            assert_ne!(state(&mut game), before, "{what:?} on {way:?} is dead");
            pressed.insert(format!("{what:?}"));
        }
    }
    for what in ["Continue", "GoOn", "Save", "RemoveNow(0)", "OpenBackup"] {
        assert!(pressed.contains(what), "{what} was on no page");
    }
}

#[test]
fn a_copy_is_no_save_of_the_played_world() {
    let mut game = Game::on(Screen::Title);
    game.found("Mine");
    game.pause();
    game.pass(130);
    game.update();
    assert!(game.texts().contains("Saved 2 minutes ago"));
    game.press(Do::CopyAs);
    // Even one of the same name.
    game.app.world_mut().resource_mut::<Menu>().draft.copy = "Mine".into();
    game.press(Do::CopyNow);
    game.settle();
    assert_eq!(game.worlds().list().len(), 2);
    assert!(
        game.texts().contains("Saved 2 minutes ago"),
        "{}",
        game.texts()
    );
    game.press(Do::Save);
    game.settle();
    assert!(game.texts().contains("Saved less than a minute ago"));
}

#[test]
fn nothing_is_played_on_once_the_world_is_being_left() {
    for by_key in [true, false] {
        let mut game = Game::on(Screen::Title);
        game.found("Left");
        game.app
            .world_mut()
            .resource_mut::<Timeline>()
            .skip(5 * kepler_sim::clock::YEAR);
        game.pause();
        let (leave, on) = (
            game.find(Do::ToTitle).unwrap(),
            game.find(Do::GoOn).unwrap(),
        );
        game.app.world_mut().trigger(Activate { entity: leave });
        game.update();
        if by_key {
            game.send(KeyCode::Escape, Key::Escape, ButtonState::Pressed);
        } else if game.app.world().get_entity(on).is_ok() {
            game.app.world_mut().trigger(Activate { entity: on });
        } else {
            game.app.world_mut().resource_mut::<Menu>().queue = vec![Do::GoOn];
        }
        for _ in 0..20_000 {
            game.update();
            assert_ne!(game.screen(), Screen::Playing, "by key: {by_key}");
            if game.screen() == Screen::Title {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(game.screen(), Screen::Title);
    }
}

#[test]
fn a_new_world_has_gods_unless_the_player_says_no() {
    for (wish, gods) in [(None, true), (Some(WithGods::Off), false)] {
        let mut game = Game::on(Screen::Title);
        game.press(Do::NewWorld);
        assert!(game.texts().contains("Powers cost favour"), "yes at first");
        if let Some(wish) = wish {
            game.press(Do::Gods(wish));
            assert!(game.texts().contains("your powers are free"));
        }
        game.press(Do::Found);
        game.settle();
        assert_eq!(game.screen(), Screen::Playing);
        let timeline = game.app.world().resource::<Timeline>();
        let realm = timeline.realm().expect("four lands");
        assert_eq!(realm.has_gods(), gods);
        assert_eq!(timeline.world().gods.is_some(), gods);
    }
}

#[test]
fn the_title_leads_to_the_planet_and_no_menu_answers_there() {
    let mut game = Game::on(Screen::Title);
    assert!(game.find(Do::Planet).is_some());
    game.walk_to(Do::Planet);
    game.key(KeyCode::Enter);
    assert_eq!(game.screen(), Screen::Planet);
    assert_eq!(game.page(), None);
    assert_eq!(game.find(Do::NewWorld), None, "the title is gone");
    // The planet's own keys are not the menu's to take.
    game.key(KeyCode::Escape);
    assert_eq!(game.screen(), Screen::Planet);
    game.app.insert_resource(Screen::Title);
    game.update();
    game.update();
    assert!(game.find(Do::Planet).is_some(), "and back");
}

#[test]
fn the_title_begins_a_world_of_many_apart_from_the_valley() {
    let mut game = Game::on(Screen::Title);
    game.walk_to(Do::Many);
    game.key(KeyCode::Enter);
    assert_eq!(game.screen(), Screen::Planet);
    assert_eq!(game.page(), None);
    assert!(
        game.app
            .world()
            .contains_resource::<crate::globe::many::Many>()
    );
    // Left before it stood, and yet the title offers to go on with it.
    game.app
        .world_mut()
        .remove_resource::<crate::globe::many::Many>();
    game.app.insert_resource(Screen::Title);
    let mut waited = 0;
    while !game.texts().contains("Continue: ") {
        waited += 1;
        assert!(waited < 12_000, "it is not on the title");
        std::thread::sleep(Duration::from_millis(10));
        game.update();
    }
    let entry = game.worlds().list().remove(0);
    let name = entry.name.clone();
    assert!(game.texts().contains(&format!("Continue: {name}")));
    assert_eq!(entry.card.and_then(|c| c.villages), Some(4));
    game.press(Do::Worlds);
    assert!(game.texts().contains("4 villages, "));
    game.key(KeyCode::Escape);
    game.press(Do::Continue);
    game.settle();
    assert_eq!(game.screen(), Screen::Planet);
    let many = game.app.world().resource::<crate::globe::many::Many>();
    assert!(many.planet.is_some(), "that of the file");
}

#[test]
fn a_new_world_has_friendships_and_feuds_unless_the_player_says_no() {
    for (wish, ties) in [(None, true), (Some(Bonds::Off), false)] {
        let mut game = Game::on(Screen::Title);
        game.press(Do::NewWorld);
        assert!(game.texts().contains("families feud"), "yes at first");
        if let Some(wish) = wish {
            game.press(Do::Ties(wish));
            assert!(game.texts().contains("nothing more to each other"));
        }
        game.press(Do::Found);
        game.settle();
        let timeline = game.app.world().resource::<Timeline>();
        assert_eq!(timeline.world().ties.is_some(), ties);
    }
}
