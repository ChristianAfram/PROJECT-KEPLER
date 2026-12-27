//! Title, pause menu, worlds, settings, keys and help.
//!
//! The pages are thrown away and built again whenever what they show changes.
//! A button carries what it does as [`Do`]; the doing happens in one place,
//! which only ever asks [`Worlds`] and the settings, never the simulation.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::app::AppExit;
use bevy::input::InputSystems;
use bevy::input_focus::tab_navigation::{NavAction, TabNavigation};
use bevy::input_focus::{FocusCause, InputFocus, InputFocusSystems};
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui_widgets::{Activate, ScrollArea, ScrollIntoView};
use kepler_sim::{Bonds, Homeland, WithGods};

use crate::bridge::worlds::{Entry, Founding, Here, Worlds, with_end};
use crate::bridge::{Phase, Timeline};
use crate::globe::many::kept::{Keeping, is_many};
use crate::globe::many::{Many, let_go, save_now};
use crate::keys::{Act, Acts, Keys};
use crate::quality::Quality;
use crate::screen::{Bare, Screen};
use crate::settings::{AUTOSAVES, SCALES, Settings, Voice};
use crate::ui::Selection;

mod bindings;
mod help;
mod settings;
mod title;
mod view;
mod worlds;

#[cfg(test)]
mod tests;

/// How long a notice stays, seconds.
const NOTICE_S: f64 = 3.0;
/// How far a key moves a page that has nothing to step through, pixels.
const SCROLL_STEP: f32 = 90.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Title,
    Pause,
    NewWorld,
    Worlds,
    Settings,
    Keys,
    Help,
    Copy,
}

/// What a button does.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    Continue,
    Planet,
    /// A new world of many villages, watched from above.
    Many,
    NewWorld,
    Worlds,
    Settings,
    Help,
    Quit,
    GoOn,
    Save,
    CopyAs,
    ToTitle,
    SaveAndQuit,
    Back,
    Another,
    Land(Homeland),
    Past(i64),
    Gods(WithGods),
    Ties(Bonds),
    Found,
    Open(usize),
    Remove(usize),
    RemoveNow(usize),
    KeepIt,
    Volume(Voice, i8),
    Picture(Option<Quality>),
    Fullscreen,
    Vsync,
    Size(i8),
    Calm,
    Hints,
    Autosave(i8),
    KeysPage,
    Rebind(Act),
    UsualKeys,
    CopyNow,
    OpenBackup,
    Dismiss,
}

/// A line of text the player types into.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Name,
    Seed,
    CopyName,
}

/// The new world as it is being wished for.
#[derive(Clone, Debug, Default)]
struct Draft {
    name: String,
    seed: String,
    land: Homeland,
    past: i64,
    gods: WithGods,
    ties: Bonds,
    copy: String,
}

const NAMES: [&str; 12] = [
    "Alder Reach",
    "Long Summer",
    "Quiet Water",
    "Four Hearths",
    "Greenwold",
    "Stony Ford",
    "Larkfield",
    "Amber Roads",
    "Cold Spring",
    "Hollow Hill",
    "Rowan March",
    "Far Meadows",
];

fn name_for(seed: u64) -> &'static str {
    NAMES[(seed % NAMES.len() as u64) as usize]
}

/// A short number from the clock, so that it is easy to tell somebody.
fn clock_seed() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(1, |d| (d.as_nanos() / 1_000 % 1_000_000) as u64)
}

/// What waits until the running save is through.
#[derive(Clone, Debug)]
enum Then {
    Title,
    Open(PathBuf),
    Backup(PathBuf),
    Found(Founding),
    Copy(String),
}

#[derive(Resource, Default)]
struct Menu {
    /// Pages opened on top of the title or the pause menu, with the button that
    /// led to each, to come back to.
    stack: Vec<(Page, Do)>,
    /// The help was opened from the running world, and leads back there.
    over_play: bool,
    /// A failure stopped the running world.
    stopped_by_failure: bool,
    /// The world in the list that is asked about once more.
    confirm: Option<usize>,
    /// The action whose new key is awaited.
    waiting: Option<Act>,
    just_asked: bool,
    refused: Option<String>,
    draft: Draft,
    worlds: Vec<Entry>,
    queue: Vec<Do>,
    then: Option<Then>,
    /// A save the player asked for is on its way.
    manual: Option<u32>,
    notice: Option<(String, f64)>,
    /// The name of the played world and when it was last seen saved. Copies do
    /// not count.
    saved: Option<(String, f64)>,
    /// The file it was saved in.
    saved_in: Option<PathBuf>,
    saves_seen: u32,
    /// The button to stand on once the page is built.
    focus: Option<Do>,
    /// Counts changes that the settings and the screen do not show.
    edits: u32,
}

impl Menu {
    fn page(&self, screen: Screen) -> Option<Page> {
        let root = match screen {
            Screen::Title => Page::Title,
            Screen::Paused => Page::Pause,
            Screen::Playing | Screen::Planet => return None,
        };
        Some(self.stack.last().map_or(root, |(page, _)| *page))
    }

    fn open(&mut self, page: Page, from: Do) {
        self.stack.push((page, from));
        self.focus = None;
        self.edits += 1;
    }

    /// One step back; from the pause menu back to playing. Never leaves the
    /// program.
    fn back(&mut self, screen: &mut Screen) {
        self.edits += 1;
        self.waiting = None;
        if self.confirm.take().is_some() {
            return;
        }
        if let Some((_, from)) = self.stack.pop() {
            self.focus = Some(from);
            self.refused = None;
            if self.stack.is_empty() && std::mem::take(&mut self.over_play) {
                *screen = Screen::Playing;
            }
        } else if *screen == Screen::Paused {
            *screen = Screen::Playing;
        }
    }

    fn close_all(&mut self) {
        self.stack.clear();
        self.over_play = false;
        self.confirm = None;
        self.waiting = None;
        self.refused = None;
        self.focus = None;
    }
}

fn activated(on: On<Activate>, buttons: Query<&Do>, mut menu: ResMut<Menu>) {
    if let Ok(what) = buttons.get(on.entity) {
        menu.queue.push(*what);
    }
}

/// The keys of the menus. Runs after the widgets have had theirs, and then
/// takes the key presses away, so that nothing behind a menu answers them.
fn menu_keys(
    mut input: ResMut<ButtonInput<KeyCode>>,
    mut keys: ResMut<Keys>,
    mut screen: ResMut<Screen>,
    mut menu: ResMut<Menu>,
    worlds: Option<Res<Worlds>>,
    nav: TabNavigation,
    mut focus: ResMut<InputFocus>,
    fields: Query<&Field>,
    mut scrolled: Query<&mut ScrollPosition, With<ScrollArea>>,
    mut commands: Commands,
    mut was_up: Local<bool>,
) {
    let failed = worlds.as_ref().is_some_and(|w| w.failure.is_some());
    let leaving = menu.then.is_some() || worlds.is_some_and(|w| w.is_opening());
    let was = std::mem::replace(&mut *was_up, *screen != Screen::Playing);
    // The planet reads its own keys.
    if *screen == Screen::Planet {
        if was {
            input.clear();
        }
        return;
    }
    // Help has no second key.
    let asked = input.just_pressed(keys.of(Act::Help));
    if *screen == Screen::Playing {
        if asked {
            menu.over_play = true;
            menu.open(Page::Help, Do::Help);
            *screen = Screen::Paused;
            *was_up = true;
            input.clear();
        } else if was {
            // The press that closed the menu is not for the world.
            input.clear();
        }
        return;
    }

    if let Some(act) = menu.waiting {
        if std::mem::take(&mut menu.just_asked) {
            input.clear();
            return;
        }
        let pressed = input.get_just_pressed().next().copied();
        if let Some(key) = pressed {
            if key != KeyCode::Escape {
                let mut wanted = keys.clone();
                match wanted.give(act, key) {
                    Ok(()) => {
                        keys.set_if_neq(wanted);
                        menu.refused = None;
                    }
                    Err(Some(other)) => {
                        menu.refused = Some(format!(
                            "{} is already used for \"{}\".",
                            crate::keys::key_name(key),
                            other.words()
                        ));
                    }
                    Err(None) => menu.refused = Some("That key cannot be used.".into()),
                }
            }
            menu.waiting = None;
            menu.focus = Some(Do::Rebind(act));
            menu.edits += 1;
        }
        input.clear();
        return;
    }

    let page = menu.page(*screen);
    if input.just_pressed(KeyCode::Escape) {
        if failed {
            menu.queue.push(Do::Dismiss);
        } else if !leaving {
            menu.back(&mut screen);
        }
    } else if asked && page == Some(Page::Help) && !leaving {
        menu.back(&mut screen);
    } else {
        let field = focus.get().and_then(|e| fields.get(e).ok());
        let up = input.just_pressed(KeyCode::ArrowUp);
        let down = input.just_pressed(KeyCode::ArrowDown);
        let shift = input.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        let tab = input.just_pressed(KeyCode::Tab);
        // In a line of text left and right move within it.
        let left = field.is_none() && input.just_pressed(KeyCode::ArrowLeft);
        let right = field.is_none() && input.just_pressed(KeyCode::ArrowRight);
        let step = if up || left || (tab && shift) {
            Some(NavAction::Previous)
        } else if down || right || tab {
            Some(NavAction::Next)
        } else {
            None
        };
        if page == Some(Page::Help) && (up || down) {
            for mut at in &mut scrolled {
                let by = if down { SCROLL_STEP } else { -SCROLL_STEP };
                at.y = (at.y + by).max(0.0);
            }
        } else if let Some(step) = step
            && let Ok(next) = nav.navigate(&focus, step)
        {
            focus.set(next, FocusCause::Navigated);
            commands.trigger(ScrollIntoView { entity: next });
        }
        let enter = input.just_pressed(KeyCode::Enter) || input.just_pressed(KeyCode::NumpadEnter);
        match field {
            Some(Field::Name | Field::Seed) if enter => menu.queue.push(Do::Found),
            Some(Field::CopyName) if enter => menu.queue.push(Do::CopyNow),
            _ => {}
        }
    }
    input.clear();
}

/// What is typed is remembered, so that a page built anew still shows it.
fn remember(fields: Query<(&Field, &EditableText), Changed<EditableText>>, mut menu: ResMut<Menu>) {
    for (field, text) in &fields {
        let now = text.value().to_string();
        let kept = match field {
            Field::Name => &menu.bypass_change_detection().draft.name,
            Field::Seed => &menu.bypass_change_detection().draft.seed,
            Field::CopyName => &menu.bypass_change_detection().draft.copy,
        };
        if *kept == now {
            continue;
        }
        match field {
            Field::Name => menu.draft.name = now,
            Field::Seed => menu.draft.seed = now,
            Field::CopyName => menu.draft.copy = now,
        }
    }
}

fn kept(world: &World) -> bool {
    world.get_resource::<Here>().is_some_and(Here::is_kept)
}

/// Do what the pressed buttons ask.
fn act(world: &mut World) {
    let queue = std::mem::take(&mut world.resource_mut::<Menu>().queue);
    for what in queue {
        // Nothing is asked of a menu while another world is on its way.
        let opening = world
            .get_resource::<Worlds>()
            .is_some_and(Worlds::is_opening);
        if !opening {
            act_on(world, what);
        }
    }
    finish(world);
}

fn settings_change(world: &mut World, change: impl FnOnce(&mut Settings)) {
    let mut settings = world.resource::<Settings>().clone();
    change(&mut settings);
    world.resource_mut::<Settings>().set_if_neq(settings);
}

/// One step of ten, held within the limits.
fn stepped(now: u8, by: i8, step: u8, (low, high): (u8, u8)) -> u8 {
    let step = if by < 0 {
        now.saturating_sub(step)
    } else {
        now.saturating_add(step)
    };
    step.clamp(low, high)
}

fn act_on(world: &mut World, what: Do) {
    let screen = *world.resource::<Screen>();
    world.resource_mut::<Menu>().edits += 1;
    match what {
        Do::Continue => {
            let latest = world.get_resource::<Worlds>().map(Worlds::list);
            if let Some(entry) = latest.and_then(|list| list.into_iter().next()) {
                begin(world, Then::Open(entry.path));
            }
        }
        Do::Many => {
            let_go(world);
            let seed = clock_seed();
            let many = match world.get_resource::<Worlds>() {
                Some(worlds) => worlds.found_many(seed, name_for(seed)),
                None => Many::start(seed, 0),
            };
            world.insert_resource(many);
            world.resource_mut::<Menu>().close_all();
            world.resource_mut::<Screen>().set_if_neq(Screen::Planet);
        }
        Do::Planet => {
            world.resource_mut::<Menu>().close_all();
            world.resource_mut::<Screen>().set_if_neq(Screen::Planet);
        }
        Do::NewWorld => {
            let seed = clock_seed();
            let mut menu = world.resource_mut::<Menu>();
            menu.draft = Draft {
                name: name_for(seed).into(),
                seed: seed.to_string(),
                gods: WithGods::On,
                ties: Bonds::On,
                ..default()
            };
            menu.open(Page::NewWorld, what);
        }
        Do::Worlds => {
            list_worlds(world);
            world.resource_mut::<Menu>().open(Page::Worlds, what);
        }
        Do::Settings => world.resource_mut::<Menu>().open(Page::Settings, what),
        Do::Help => world.resource_mut::<Menu>().open(Page::Help, what),
        Do::KeysPage => world.resource_mut::<Menu>().open(Page::Keys, what),
        Do::CopyAs => {
            let name = world.get_resource::<Here>().map_or("", |h| &h.name);
            let name = if name.is_empty() { "My world" } else { name };
            let copy = with_end(name, " copy");
            let mut menu = world.resource_mut::<Menu>();
            menu.draft.copy = copy;
            menu.open(Page::Copy, what);
        }
        Do::Quit => {
            world.write_message(AppExit::Success);
        }
        // What is played while the world is being left would be lost.
        Do::GoOn | Do::Back if world.resource::<Menu>().then.is_some() => {}
        Do::GoOn => {
            world.resource_mut::<Menu>().close_all();
            world.resource_mut::<Screen>().set_if_neq(Screen::Playing);
        }
        Do::Back => {
            let mut screen = screen;
            world.resource_mut::<Menu>().back(&mut screen);
            world.resource_mut::<Screen>().set_if_neq(screen);
        }
        Do::Save if kept(world) => save_by_hand(world),
        Do::Save if walks(world) => {
            let before = world.get_resource::<Worlds>().map(|w| w.saves);
            world.resource_mut::<Menu>().manual = before;
            save_now(world);
        }
        Do::Save => notice(world, "This world is not kept".into()),
        Do::SaveAndQuit => {
            if kept(world) {
                world.resource_scope(|world, mut worlds: Mut<Worlds>| {
                    worlds.leave(world.resource::<Timeline>(), world.resource::<Here>());
                });
            } else {
                world.write_message(AppExit::Success);
            }
        }
        Do::ToTitle => begin(world, Then::Title),
        Do::Another => another_seed(world),
        Do::Land(land) => world.resource_mut::<Menu>().draft.land = land,
        Do::Past(past) => world.resource_mut::<Menu>().draft.past = past,
        Do::Gods(gods) => world.resource_mut::<Menu>().draft.gods = gods,
        Do::Ties(ties) => world.resource_mut::<Menu>().draft.ties = ties,
        Do::Found => {
            let draft = world.resource::<Menu>().draft.clone();
            let wish = Founding {
                name: draft.name,
                seed: draft.seed.parse().unwrap_or_else(|_| clock_seed()),
                first: draft.land,
                past: draft.past,
                gods: draft.gods,
                ties: draft.ties,
            };
            begin(world, Then::Found(wish));
        }
        Do::Open(at) => {
            if let Some(entry) = world.resource::<Menu>().worlds.get(at) {
                let path = entry.path.clone();
                begin(world, Then::Open(path));
            }
        }
        Do::Remove(at) => {
            let mut menu = world.resource_mut::<Menu>();
            menu.confirm = Some(at);
            menu.focus = Some(Do::KeepIt);
        }
        Do::KeepIt => {
            let mut menu = world.resource_mut::<Menu>();
            menu.focus = menu.confirm.take().map(Do::Remove);
        }
        Do::RemoveNow(at) => {
            let entry = world.resource::<Menu>().worlds.get(at).cloned();
            if let Some(entry) = entry
                && let Err(why) = world.resource_mut::<Worlds>().remove(&entry)
            {
                notice(world, format!("It could not be removed: {why}"));
            }
            world.resource_mut::<Menu>().confirm = None;
            list_worlds(world);
        }
        Do::Volume(voice, by) => settings_change(world, |s| {
            s.set_volume(voice, stepped(s.volume(voice), by, 10, (0, 100)));
        }),
        Do::Picture(quality) => settings_change(world, |s| s.quality = quality),
        Do::Fullscreen => settings_change(world, |s| s.fullscreen = !s.fullscreen),
        Do::Vsync => settings_change(world, |s| s.vsync = !s.vsync),
        Do::Size(by) => {
            // From what is seen, not from a wish this window has no room for.
            let most = view::most(world);
            settings_change(world, |s| {
                s.scale = stepped(s.scale.min(most), by, 10, (SCALES.0, most));
            });
        }
        Do::Calm => settings_change(world, |s| s.calm = !s.calm),
        Do::Hints => settings_change(world, |s| s.hints = !s.hints),
        Do::Autosave(by) => settings_change(world, |s| {
            s.autosave_min = stepped(s.autosave_min, by, 1, AUTOSAVES);
        }),
        Do::Rebind(act) => {
            let mut menu = world.resource_mut::<Menu>();
            menu.waiting = Some(act);
            menu.just_asked = true;
            menu.refused = None;
            // Enter and Space must reach the menu, not the button.
            world.resource_mut::<InputFocus>().clear();
        }
        Do::UsualKeys => {
            world.resource_mut::<Keys>().set_if_neq(Keys::default());
            world.resource_mut::<Menu>().refused = None;
        }
        Do::CopyNow => {
            let name = world.resource::<Menu>().draft.copy.clone();
            begin(world, Then::Copy(name));
        }
        Do::OpenBackup => {
            let failure = world.resource_mut::<Worlds>().failure.take();
            if let Some(path) = failure.and_then(|f| f.backup_of) {
                world.resource_mut::<Menu>().then = Some(Then::Backup(path));
            }
        }
        Do::Dismiss => {
            if let Some(mut worlds) = world.get_resource_mut::<Worlds>() {
                worlds.failure = None;
            }
        }
    }
}

/// Somebody is down in a village of a world of many that is kept.
pub(super) fn walks(world: &World) -> bool {
    let many = world.get_resource::<Many>();
    let walks = world.get_resource::<Timeline>();
    walks.is_some_and(|t| t.village().is_some())
        && many.is_some_and(|m| m.snapshot.keeping != Keeping::Not)
}

fn list_worlds(world: &mut World) {
    let list = world.get_resource::<Worlds>().map(Worlds::list);
    world.resource_mut::<Menu>().worlds = list.unwrap_or_default();
}

fn another_seed(world: &mut World) {
    let menu = world.resource::<Menu>();
    let old: Option<u64> = menu.draft.seed.parse().ok();
    let own_name = old.is_none_or(|old| menu.draft.name != name_for(old));
    let mut seed = clock_seed();
    if old == Some(seed) {
        seed += 1;
    }
    let mut menu = world.resource_mut::<Menu>();
    menu.draft.seed = seed.to_string();
    if !own_name {
        menu.draft.name = name_for(seed).into();
    }
    menu.focus = Some(Do::Another);
}

fn notice(world: &mut World, words: String) {
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    world.resource_mut::<Menu>().notice = Some((words, now + NOTICE_S));
}

fn save_by_hand(world: &mut World) {
    world.resource_scope(|world, mut worlds: Mut<Worlds>| {
        let before = worlds.saves;
        worlds.save(world.resource::<Timeline>(), world.resource::<Here>());
        world.resource_mut::<Menu>().manual = Some(before);
    });
}

/// Keep the played world, then go on to `then` once it is on disk.
fn begin(world: &mut World, then: Then) {
    // A copy leaves the played world as it is.
    if !matches!(then, Then::Copy(_)) && kept(world) {
        world.resource_scope(|world, mut worlds: Mut<Worlds>| {
            worlds.failure = None;
            worlds.save(world.resource::<Timeline>(), world.resource::<Here>());
        });
    }
    world.resource_mut::<Menu>().then = Some(then);
}

fn finish(world: &mut World) {
    let Some(worlds) = world.get_resource::<Worlds>() else {
        return;
    };
    if worlds.is_saving() || worlds.is_opening() {
        return;
    }
    let failed = worlds.failure.is_some();
    let Some(then) = world.resource_mut::<Menu>().then.take() else {
        return;
    };
    // Nothing is let go of that could not be saved.
    if failed {
        return;
    }
    world.resource_mut::<Menu>().edits += 1;
    match then {
        Then::Open(path) if is_many(&path) => watch_many(world, &path),
        Then::Backup(path) if is_many(&path) => {
            if world.resource_mut::<Worlds>().restore_many(&path) {
                watch_many(world, &path);
            }
        }
        Then::Title => to_title(world),
        Then::Open(path) => world.resource_mut::<Worlds>().open(&path),
        Then::Backup(path) => world.resource_mut::<Worlds>().open_backup(&path),
        Then::Found(wish) => world.resource_mut::<Worlds>().found(wish),
        Then::Copy(name) => {
            world.resource_scope(|world, mut worlds: Mut<Worlds>| {
                let before = worlds.saves;
                let here = world.resource::<Here>();
                worlds.save_copy(world.resource::<Timeline>(), here, &name);
                world.resource_mut::<Menu>().manual = Some(before);
            });
            let mut screen = *world.resource::<Screen>();
            world.resource_mut::<Menu>().back(&mut screen);
        }
    }
}

/// Nobody plays the valley any more.
fn to_title(world: &mut World) {
    // Nobody keeps the world behind the title.
    world.insert_resource(Here::default());
    world.insert_resource(Screen::Title);
    world.insert_resource(Selection::None);
    if let Some(mut bare) = world.get_resource_mut::<Bare>() {
        bare.0 = false;
    }
    let mut timeline = world.resource_mut::<Timeline>();
    if timeline.speed() == 0 {
        timeline.set_speed(1);
    }
    world.resource_mut::<Menu>().close_all();
}

/// Go on with a world of many that is on disk.
fn watch_many(world: &mut World, path: &Path) {
    to_title(world);
    let_go(world);
    let many = world.resource_mut::<Worlds>().open_many(path);
    world.insert_resource(many);
    world.insert_resource(Screen::Planet);
}

/// The save key while the world is played.
fn save_key(acts: Acts, mut menu: ResMut<Menu>) {
    if acts.just(Act::Save) {
        menu.queue.push(Do::Save);
    }
}

/// Stop on the page where a new world is wished for, as from the pause menu.
pub(super) fn ask_new_world(commands: &mut Commands) {
    commands.queue(|world: &mut World| {
        world.insert_resource(Screen::Paused);
        world.resource_mut::<Menu>().queue.push(Do::NewWorld);
    });
}

/// Watch the worlds: saves that came through, failures, the screen.
fn watch(
    time: Res<Time<Real>>,
    mut screen: ResMut<Screen>,
    mut menu: ResMut<Menu>,
    worlds: Option<Res<Worlds>>,
    here: Option<Res<Here>>,
) {
    let now = time.elapsed_secs_f64();
    if let Some(worlds) = &worlds {
        if worlds.saves != menu.saves_seen {
            menu.saves_seen = worlds.saves;
            menu.edits += 1;
            let file = worlds.last_saved().map(Path::to_path_buf);
            // A copy of the played world is no save of it.
            if let (Some(file), Some(here)) = (file, &here)
                && here.is_at(&file)
            {
                menu.saved = Some((here.name.clone(), now));
                menu.saved_in = Some(file);
            }
        }
        // Another world may have the same name.
        let same = here.is_some_and(|h| menu.saved_in.as_ref().is_some_and(|file| h.is_at(file)));
        if !same && menu.saved.is_some() {
            menu.saved = None;
        }
        if menu.manual.is_some_and(|before| worlds.saves > before) && !worlds.is_saving() {
            menu.manual = None;
            menu.notice = Some(("Saved".into(), now + NOTICE_S));
        }
        if worlds.failure.is_some() {
            menu.manual = None;
            if *screen == Screen::Playing {
                menu.stopped_by_failure = true;
                *screen = Screen::Paused;
            }
        } else if std::mem::take(&mut menu.stopped_by_failure) {
            *screen = Screen::Playing;
        }
    }
    if menu.notice.as_ref().is_some_and(|(_, until)| now >= *until) {
        menu.notice = None;
    }
    let gone = matches!(*screen, Screen::Playing | Screen::Planet);
    if gone && (!menu.stack.is_empty() || menu.waiting.is_some()) {
        menu.close_all();
    }
}

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Menu>()
            .init_resource::<Screen>()
            .init_resource::<Settings>()
            .init_resource::<Keys>()
            .init_resource::<InputFocus>()
            .add_observer(activated)
            .add_systems(
                PreUpdate,
                (menu_keys, remember, act, watch)
                    .chain()
                    .after(InputSystems)
                    .after(InputFocusSystems::Dispatch),
            )
            .add_systems(Update, save_key.in_set(Phase::Input))
            .add_systems(
                Update,
                (view::follow_pointer, view::light_entries)
                    .chain()
                    .in_set(Phase::Show),
            )
            .add_systems(
                PostUpdate,
                view::more_below.after(bevy::ui::UiSystems::Layout),
            )
            .add_systems(
                PostUpdate,
                (view::redraw, view::outline, view::hide_panels)
                    .chain()
                    .before(bevy::ui::UiSystems::Prepare),
            );
    }
}
