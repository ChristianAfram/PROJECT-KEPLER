//! The chronicle of the world and the aims the player has chosen.
//!
//! [`Act::Chronicle`] opens a page over the world, which goes on unless paused:
//! on the left the aims, on the right the chronicle of all lands, newest first.
//! A title leads to its event. An entry can also take the world back to the day
//! before it began, after asking once more. All words and numbers come from
//! `kepler_sim::chronicle`; aims and the day the player last looked are kept in
//! the world's notes.
//!
//! While playing, a reached aim, a grave or great new story and a finished work
//! give a quiet notice under the top bar. Nothing older than the opening of the world, or than a skip of a
//! month, is ever announced.

use std::collections::{BTreeSet, VecDeque};

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button, ScrollArea, observe};
use kepler_sim::chronicle::{Aim, Chronicler, Entry, EntryKind, Progress};
use kepler_sim::clock::{DAY, Date, MONTH, Tick};
use kepler_sim::narrate::describe;
use kepler_sim::{Event, EventId, EventKind, Homeland, World};

use super::life::Life;
use super::look::{Appear, Icon, Tip, capitals, icon_button, thread};
use super::map::Map;
use super::{Active, Afloat, PointerOnUi, Selection, button, date_text, label, theme};
use crate::bridge::worlds::{Here, Worlds};
use crate::bridge::{Phase, Timeline};
use crate::keys::{Act, CAMERA, Clicked, Keys};
use crate::moving::Travel;
use crate::notebook::Lines;
use crate::screen::{Screen, playing};

/// Room between two entries, logical pixels.
const ENTRY_GAP: f32 = 16.0;
/// Entries built at first, and added with each step down.
const PAGE: usize = 24;
/// How long a notice stays, and how long after a world is opened the first may
/// come, real seconds.
const NOTICE_S: f64 = 8.0;
const SETTLE_S: f64 = 8.0;
const AIM: &str = "aim.";
const READ: &str = "read";

/// The keys of the chronicle, so that a page over it can hear them first.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Keyed;

/// What a click or a key asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Want {
    Open,
    Close,
    Filter(Option<Homeland>),
    Older,
    See(Homeland, EventId),
    Choose(Aim),
    Drop(Aim),
    Ask(Homeland, EventId),
    Stay,
    GoBack(Tick),
}

#[derive(Resource, Default)]
struct Wanted(Vec<Want>);

/// The chronicle as last read.
#[derive(Resource, Default)]
struct Annals {
    chronicler: Chronicler,
    entries: Vec<Entry>,
    /// The visit, day and number of commands it was read at.
    at: Option<(u32, Tick, usize)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Column {
    #[default]
    Entries,
    Aims,
}

#[derive(Resource)]
struct Book {
    open: bool,
    filter: Option<Homeland>,
    limit: usize,
    column: Column,
    /// The entry or aim the keys are on.
    cursor: Option<usize>,
    /// The entry that was asked to take the world back.
    asking: Option<(Homeland, EventId)>,
    /// When the player looked before this time.
    read: Option<Tick>,
    /// Frames until the list is scrolled to the cursor.
    seek: u8,
    /// Just closed: the click that did it is not for the world.
    shield: bool,
}

impl Default for Book {
    fn default() -> Self {
        Self {
            open: false,
            filter: None,
            limit: PAGE,
            column: Column::default(),
            cursor: None,
            asking: None,
            read: None,
            seek: 0,
            shield: false,
        }
    }
}

#[derive(Component)]
struct Page;

#[derive(Component)]
struct AimList;

#[derive(Component)]
struct EntryList;

#[derive(Component, Clone, Copy)]
struct FilterButton(Option<Homeland>);

/// Which of the shown entries or aims this is.
#[derive(Component)]
struct Place(usize);

/// A button and what it asks for.
#[derive(Component, Clone, Copy)]
struct Asks(Want);

/// The part of a title that lights up.
#[derive(Component)]
struct Face;

#[derive(Component)]
struct NoticeBox;

#[derive(Clone, Debug, PartialEq)]
struct Notice {
    words: String,
    then: Want,
}

/// What may be announced.
#[derive(Resource, Default)]
struct Watch {
    /// The world being watched and the latest tick seen of it.
    world: Option<(String, u64, Tick)>,
    since: Tick,
    opened_s: f64,
    /// Stories and aims already announced, or too old to be.
    stories: BTreeSet<(Homeland, String)>,
    aims: BTreeSet<&'static str>,
    /// How much of each land's log has been looked through for finished works.
    log: [usize; 4],
    waiting: VecDeque<Notice>,
    /// When the notice on screen goes.
    until_s: Option<f64>,
}

fn lands(timeline: &Timeline) -> &[World] {
    match timeline.realm() {
        Some(realm) => realm.lands(),
        None => std::slice::from_ref(timeline.world()),
    }
}

/// Works finished that no great story tells of: a second field cleared, or a
/// ruin built up again.
fn finished_again<'a>(
    events: impl Iterator<Item = &'a Event>,
    land: Homeland,
    entries: &[Entry],
) -> Vec<&'a Event> {
    let told = |id| {
        let mut great = entries.iter().filter(|e| e.weighty && e.land == land);
        great.any(|e| e.events.contains(&id))
    };
    events
        .filter(|e| matches!(e.kind, EventKind::WorkFinished { .. }) && !told(e.id))
        .collect()
}

fn chosen(here: &Here, aim: Aim) -> Option<Tick> {
    here.notes
        .get(&format!("{AIM}{}", aim.name()))?
        .parse()
        .ok()
}

/// The world was taken back to `now`: nothing can have been read or chosen later.
pub(crate) fn forget_after(notes: &mut Lines, now: Tick) {
    for (key, value) in notes.iter_mut() {
        let told = key == super::faith::TOLD_LOST;
        let dated = told || key == READ || key.starts_with(AIM);
        if dated && value.parse::<Tick>().is_ok_and(|at| at > now) {
            *value = now.to_string();
        }
    }
}

/// The morning of the day before.
fn day_before(tick: Tick) -> Tick {
    ((tick.div_euclid(DAY) - 1) * DAY).max(0)
}

fn land_name(land: Homeland) -> String {
    let mut name = land.profile().place.to_string();
    name[..1].make_ascii_uppercase();
    name
}

/// New since the player last looked.
fn unread(entry: &Entry, read: Option<Tick>) -> bool {
    read.is_some_and(|read| entry.tick > read || (!entry.going && entry.until > read))
}

/// The entries of the chosen land, newest first.
fn listed(annals: &Annals, filter: Option<Homeland>) -> impl Iterator<Item = &Entry> {
    annals
        .entries
        .iter()
        .rev()
        .filter(move |e| filter.is_none_or(|land| e.land == land))
}

// ---- reading ---------------------------------------------------------------

fn consult(screen: Option<Res<Screen>>, timeline: Res<Timeline>, mut annals: ResMut<Annals>) {
    if screen.is_some_and(|s| *s == Screen::Title) {
        return;
    }
    let lands = lands(&timeline);
    let orders = lands.iter().map(|w| w.commands.len()).sum();
    let at = Some((
        timeline.visit(),
        timeline.world().tick.div_euclid(DAY),
        orders,
    ));
    if annals.at == at {
        return;
    }
    let annals = &mut *annals;
    annals.chronicler.read(lands);
    annals.entries = annals.chronicler.entries(lands, timeline.realm());
    annals.at = at;
}

// ---- keys and wishes -------------------------------------------------------

/// Runs before the other keys, and keeps for itself those it uses: Escape shuts
/// the page before it does anything else.
fn keys(
    input: Option<Res<ButtonInput<KeyCode>>>,
    keys: Option<Res<Keys>>,
    clicked: Option<Res<Clicked>>,
    book: ResMut<Book>,
    annals: Res<Annals>,
    here: Res<Here>,
    mut wanted: ResMut<Wanted>,
) {
    let Some(input) = input else { return };
    let key = keys.map_or(Act::Chronicle.usual(), |k| k.of(Act::Chronicle));
    let toggle = input.just_pressed(key) || clicked.is_some_and(|c| c.0 == Some(Act::Chronicle));
    let book = book.into_inner();
    if !book.open {
        if toggle {
            wanted.0.push(Want::Open);
        }
        return;
    }
    if toggle || input.just_pressed(KeyCode::Escape) {
        wanted.0.push(Want::Close);
        return;
    }
    let shown: Vec<&Entry> = listed(&annals, book.filter).collect();
    let count = match book.column {
        Column::Entries => shown.len(),
        Column::Aims => Aim::ALL.len(),
    };
    let step = i32::from(input.just_pressed(KeyCode::ArrowDown))
        - i32::from(input.just_pressed(KeyCode::ArrowUp))
        + 8 * (i32::from(input.just_pressed(KeyCode::PageDown))
            - i32::from(input.just_pressed(KeyCode::PageUp)));
    if step != 0 && count > 0 {
        let next = book.cursor.map_or(0, |c| {
            (c as i64 + i64::from(step)).clamp(0, count as i64 - 1) as usize
        });
        book.cursor = Some(next);
        book.asking = None;
        book.seek = 2;
        if book.column == Column::Entries {
            while next >= book.limit {
                book.limit += PAGE;
            }
        }
    }
    if input.just_pressed(KeyCode::Tab) {
        book.column = match book.column {
            Column::Entries => Column::Aims,
            Column::Aims => Column::Entries,
        };
        book.cursor = Some(0);
        book.asking = None;
    }
    let side = i32::from(input.just_pressed(KeyCode::ArrowRight))
        - i32::from(input.just_pressed(KeyCode::ArrowLeft));
    if side != 0 {
        let all: Vec<_> = [None].into_iter().chain(Homeland::ALL.map(Some)).collect();
        let at = all.iter().position(|f| *f == book.filter).unwrap_or(0);
        let next = (at as i32 + side).rem_euclid(all.len() as i32);
        wanted.0.push(Want::Filter(all[next as usize]));
    }
    let entry = (book.column == Column::Entries)
        .then(|| book.cursor.and_then(|c| shown.get(c)))
        .flatten();
    if input.just_pressed(KeyCode::Enter) {
        match book.column {
            Column::Entries => {
                if let Some(e) = entry {
                    wanted.0.push(Want::See(e.land, e.events[0]));
                }
            }
            Column::Aims => {
                if let Some(aim) = book.cursor.and_then(|c| Aim::ALL.get(c)) {
                    wanted.0.push(match chosen(&here, *aim) {
                        Some(_) => Want::Drop(*aim),
                        None => Want::Choose(*aim),
                    });
                }
            }
        }
    }
    // Once asks, twice goes.
    if input.just_pressed(KeyCode::Backspace)
        && here.is_kept()
        && let Some(e) = entry.filter(|e| e.tick >= DAY)
    {
        wanted
            .0
            .push(if book.asking == Some((e.land, e.events[0])) {
                Want::GoBack(day_before(e.tick))
            } else {
                Want::Ask(e.land, e.events[0])
            });
    }
}

/// The page's own keys do not move the world behind it.
fn shield(
    mut input: Option<ResMut<ButtonInput<KeyCode>>>,
    keys: Option<Res<Keys>>,
    buttons: Option<Res<ButtonInput<MouseButton>>>,
    mut book: ResMut<Book>,
    mut on_ui: ResMut<PointerOnUi>,
) {
    if book.open || book.shield {
        on_ui.0 = true;
        book.shield = buttons.is_some_and(|b| b.get_pressed().next().is_some());
    }
    let Some(input) = &mut input else { return };
    if !book.open {
        return;
    }
    let moved = CAMERA.map(|act| keys.as_ref().map_or(act.usual(), |k| k.of(act)));
    let follow = keys
        .as_ref()
        .map_or(Act::Follow.usual(), |k| k.of(Act::Follow));
    use KeyCode::*;
    // Heard once however long they are held, here and by whoever comes after.
    let once = [Escape, Enter, Backspace, Tab, follow];
    for key in once {
        input.clear_just_pressed(key);
    }
    // The camera asks whether its keys are held, so it must not see them at all.
    // Forgotten each frame, a held one also steps on down the list.
    let steps = [ArrowUp, ArrowDown, ArrowLeft, ArrowRight, PageUp, PageDown];
    for key in steps.into_iter().chain(moved) {
        if !once.contains(&key) {
            input.reset(key);
        }
    }
}

fn act(
    mut commands: Commands,
    mut wanted: ResMut<Wanted>,
    mut book: ResMut<Book>,
    mut map: ResMut<Map>,
    timeline: Res<Timeline>,
    mut here: ResMut<Here>,
    mut worlds: Option<ResMut<Worlds>>,
    mut travel: ResMut<Travel>,
    mut selection: ResMut<Selection>,
    pages: Query<Entity, With<Page>>,
    life: Option<Res<Life>>,
) {
    // The map was opened over the page: one gives way to the other. And no page
    // of the god's stays in a life.
    if book.open && (map.open || life.is_some_and(|l| l.on())) {
        wanted.0.push(Want::Close);
    }
    for want in std::mem::take(&mut wanted.0) {
        let mut close = false;
        match want {
            Want::Open => {
                if book.open {
                    continue;
                }
                map.close();
                book.open = true;
                book.limit = PAGE;
                book.cursor = None;
                book.column = Column::Entries;
                book.asking = None;
                book.read = here.notes.get(READ).and_then(|t| t.parse().ok());
                spawn_page(&mut commands);
            }
            Want::Close => close = true,
            Want::Filter(filter) => {
                book.filter = filter;
                book.limit = PAGE;
                book.cursor = None;
                book.asking = None;
                book.seek = 2;
            }
            Want::Older => book.limit += PAGE,
            Want::See(land, event) => {
                if land == timeline.shown() {
                    *selection = Selection::Event(event);
                } else {
                    travel.see(land, Selection::Event(event));
                }
                close = true;
            }
            Want::Choose(aim) => {
                let now = timeline.world().tick;
                here.notes
                    .insert(format!("{AIM}{}", aim.name()), now.to_string());
            }
            Want::Drop(aim) => {
                here.notes.remove(&format!("{AIM}{}", aim.name()));
            }
            Want::Ask(land, event) => book.asking = Some((land, event)),
            Want::Stay => book.asking = None,
            Want::GoBack(tick) => {
                if let Some(worlds) = worlds.as_mut().filter(|_| here.is_kept()) {
                    worlds.go_back(&timeline, &here, tick);
                    close = true;
                }
            }
        }
        if close && book.open {
            book.open = false;
            book.shield = true;
            let now = timeline.world().tick;
            here.notes.insert(READ.into(), now.to_string());
            for page in &pages {
                commands.entity(page).despawn();
            }
        }
    }
}

// ---- the page --------------------------------------------------------------

fn column(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(gap),
        flex_shrink: 0.0,
        ..default()
    }
}

fn scrolling(gap: f32) -> Node {
    Node {
        overflow: Overflow::scroll_y(),
        flex_shrink: 1.0,
        flex_grow: 1.0,
        min_height: px(0),
        padding: UiRect::right(px(6)),
        ..column(gap)
    }
}

fn fixed() -> Node {
    Node {
        flex_shrink: 0.0,
        ..default()
    }
}

fn asks(want: Want) -> impl Bundle {
    (
        Asks(want),
        observe(
            |click: On<Activate>, asks: Query<&Asks>, mut wanted: ResMut<Wanted>| {
                if let Ok(Asks(want)) = asks.get(click.entity) {
                    wanted.0.push(*want);
                }
            },
        ),
    )
}

fn spawn_page(commands: &mut Commands) {
    let root = commands
        .spawn((
            Page,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            // Opaque: the panels of the world would show through the text.
            BackgroundColor(Color::srgb(0.030, 0.033, 0.038)),
            // Below the menus.
            GlobalZIndex(40),
        ))
        .id();
    let leaf = commands
        .spawn((
            Appear::from(0.0, 14.0),
            Node {
                width: percent(92),
                max_width: px(1120),
                height: percent(92),
                ..column(18.0)
            },
            ChildOf(root),
        ))
        .id();
    let head = commands
        .spawn((
            Node {
                column_gap: px(6),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(leaf),
        ))
        .id();
    commands.spawn((
        capitals("The chronicle", 28.0, theme::INK),
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(head),
    ));
    let all = [(None, "All lands".to_string())];
    let each = Homeland::ALL.map(|l| (Some(l), land_name(l)));
    for (filter, name) in all.into_iter().chain(each) {
        commands.spawn((
            button(name),
            FilterButton(filter),
            asks(Want::Filter(filter)),
            ChildOf(head),
        ));
    }
    commands.spawn((
        icon_button(Icon::Close, 18.0),
        Tip("Close   Esc", None),
        asks(Want::Close),
        ChildOf(head),
    ));
    let body = commands
        .spawn((
            Node {
                column_gap: px(48),
                flex_shrink: 1.0,
                flex_grow: 1.0,
                min_height: px(0),
                ..default()
            },
            ChildOf(leaf),
        ))
        .id();
    let left = commands
        .spawn((
            Node {
                width: px(310),
                min_height: px(0),
                ..column(8.0)
            },
            ChildOf(body),
        ))
        .id();
    commands.spawn((
        capitals("Aims, if you want one", theme::SMALL, theme::ACTIVE),
        fixed(),
        ChildOf(left),
    ));
    commands.spawn((AimList, ScrollArea, scrolling(14.0), ChildOf(left)));
    let right = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_width: px(0),
                min_height: px(0),
                ..column(8.0)
            },
            ChildOf(body),
        ))
        .id();
    commands.spawn((EntryList, ScrollArea, scrolling(ENTRY_GAP), ChildOf(right)));
    commands.spawn((
        label(
            "Arrows choose, Enter opens, Tab changes side, Backspace goes back to a day, \
             Escape closes.",
            theme::SMALL,
            theme::QUIET,
        ),
        fixed(),
        ChildOf(leaf),
    ));
}

#[derive(Clone, PartialEq)]
struct AimView {
    since: Option<Tick>,
    progress: Option<Progress>,
    under_cursor: bool,
}

#[derive(Clone, PartialEq)]
struct EntryView {
    entry: Entry,
    unread: bool,
    under_cursor: bool,
    asking: bool,
}

#[derive(Default, PartialEq)]
struct View {
    page: Option<Entity>,
    aims: Vec<AimView>,
    entries: Vec<EntryView>,
    older: bool,
    kept: bool,
}

/// Build the two lists again when what they would show has changed.
fn refresh(
    mut commands: Commands,
    book: Res<Book>,
    annals: Res<Annals>,
    here: Res<Here>,
    timeline: Res<Timeline>,
    pages: Query<Entity, With<Page>>,
    aim_list: Query<(Entity, Option<&Children>), With<AimList>>,
    entry_list: Query<(Entity, Option<&Children>), With<EntryList>>,
    mut shown: Local<View>,
    mut measured: Local<(Option<(u32, Tick, usize)>, Vec<Option<Progress>>)>,
) {
    let (Ok(page), Ok((aims, old_aims)), Ok((list, old_entries))) =
        (pages.single(), aim_list.single(), entry_list.single())
    else {
        return;
    };
    if measured.0 != annals.at || here.is_changed() || shown.page != Some(page) {
        measured.0 = annals.at;
        measured.1 = Aim::ALL
            .iter()
            .map(|aim| chosen(&here, *aim).map(|at| aim.progress_in(lands(&timeline), at)))
            .collect();
    }
    let cursor = |column: Column, n: usize| book.column == column && book.cursor == Some(n);
    let mut rows = listed(&annals, book.filter);
    let view = View {
        page: Some(page),
        aims: Aim::ALL
            .iter()
            .zip(&measured.1)
            .enumerate()
            .map(|(n, (aim, progress))| AimView {
                since: chosen(&here, *aim),
                progress: progress.clone(),
                under_cursor: cursor(Column::Aims, n),
            })
            .collect(),
        entries: rows
            .by_ref()
            .take(book.limit)
            .enumerate()
            .map(|(n, entry)| EntryView {
                unread: unread(entry, book.read),
                under_cursor: cursor(Column::Entries, n),
                asking: book.asking == Some((entry.land, entry.events[0])),
                entry: entry.clone(),
            })
            .collect(),
        older: rows.next().is_some(),
        kept: here.is_kept(),
    };
    if *shown == view {
        return;
    }
    for child in old_aims.into_iter().flatten() {
        commands.entity(*child).despawn();
    }
    for child in old_entries.into_iter().flatten() {
        commands.entity(*child).despawn();
    }
    for (n, (aim, state)) in Aim::ALL.iter().zip(&view.aims).enumerate() {
        spawn_aim(&mut commands, aims, n, *aim, state);
    }
    if view.entries.is_empty() {
        commands.spawn((
            label("Nothing to tell yet.", theme::BODY, theme::QUIET),
            fixed(),
            ChildOf(list),
        ));
    }
    let mut year = None;
    for (n, row) in view.entries.iter().enumerate() {
        let this = Date::at(row.entry.tick).year;
        if year.replace(this) != Some(this) {
            commands.spawn((
                Node {
                    margin: UiRect::top(px(if n == 0 { 0 } else { 14 })),
                    ..column(6.0)
                },
                children![
                    label(format!("Year {this}"), 26.0, theme::ACTIVE),
                    thread(220.0, false),
                ],
                ChildOf(list),
            ));
        }
        spawn_entry(&mut commands, list, n, row, view.kept);
    }
    if view.older {
        commands.spawn((button("Show older"), asks(Want::Older), ChildOf(list)));
    }
    *shown = view;
}

fn marked(under_cursor: bool) -> (Node, BorderColor) {
    let colour = if under_cursor {
        theme::ACTIVE
    } else {
        Color::NONE
    };
    (
        Node {
            padding: UiRect::left(px(8)),
            border: UiRect::left(px(2)),
            ..column(4.0)
        },
        BorderColor::all(colour),
    )
}

fn spawn_aim(commands: &mut Commands, list: Entity, n: usize, aim: Aim, state: &AimView) {
    let block = commands
        .spawn((Place(n), marked(state.under_cursor), ChildOf(list)))
        .id();
    let (does, asked) = if state.since.is_some() {
        ("Let it go", Want::Drop(aim))
    } else {
        ("Choose", Want::Choose(aim))
    };
    commands.spawn((
        Node {
            align_items: AlignItems::Center,
            column_gap: px(10),
            ..default()
        },
        children![
            (
                Node {
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_width: px(0),
                    ..column(2.0)
                },
                children![
                    label(aim.title(), theme::BODY, theme::INK),
                    label(aim.about(), theme::SMALL, theme::QUIET),
                ],
            ),
            (
                Node {
                    flex_shrink: 0.0,
                    ..default()
                },
                children![(button(does), asks(asked))],
            ),
        ],
        ChildOf(block),
    ));
    let (Some(since), Some(progress)) = (state.since, &state.progress) else {
        return;
    };
    let mut line = |words: String, size: f32, color: Color| {
        commands.spawn((label(words, size, color), ChildOf(block)));
    };
    match progress.reached {
        Some(at) => line(
            format!("Reached on {}", date_text(at)),
            theme::SMALL,
            theme::GOOD,
        ),
        None => {
            line(
                format!("Chosen on {}", date_text(since)),
                theme::SMALL,
                theme::QUIET,
            );
            line(progress.words.clone(), theme::SMALL, theme::INK);
        }
    }
    let filled = if progress.reached.is_some() {
        theme::GOOD
    } else {
        theme::ACTIVE
    };
    commands.spawn((
        Node {
            height: px(3),
            width: percent(100),
            border_radius: BorderRadius::all(px(2)),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(theme::HOVER),
        children![(
            Node {
                width: percent(progress.part * 100.0),
                height: percent(100),
                ..default()
            },
            BackgroundColor(filled),
        )],
        ChildOf(block),
    ));
}

fn spawn_entry(commands: &mut Commands, list: Entity, n: usize, row: &EntryView, kept: bool) {
    let entry = &row.entry;
    let block = commands
        .spawn((Place(n), marked(row.under_cursor), ChildOf(list)))
        .id();
    let event = entry.events[0];
    let head = commands
        .spawn((
            Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: px(12),
                ..default()
            },
            ChildOf(block),
        ))
        .id();
    // No `Hovered` on the button itself: the shared paint would box every title.
    commands.spawn((
        Button,
        asks(Want::See(entry.land, event)),
        Node {
            align_self: AlignSelf::FlexStart,
            ..default()
        },
        children![(
            Face,
            Hovered::default(),
            Node::default(),
            children![label(entry.title.clone(), theme::TITLE, theme::INK)],
        )],
        ChildOf(head),
    ));
    let mut about = land_name(entry.land);
    // What was counted over a year or more belongs to no one day.
    if !matches!(
        entry.kind,
        EntryKind::Decade | EntryKind::Births | EntryKind::Deaths | EntryKind::Departures
    ) {
        about += &format!(", {}", date_text(entry.tick));
    }
    if entry.going {
        about += ", still going on";
    }
    if row.unread {
        about += ", new";
    }
    let tone = if row.unread {
        theme::ACTIVE
    } else {
        theme::QUIET
    };
    commands.spawn((label(about, theme::SMALL, tone), ChildOf(block)));
    commands.spawn((
        label(entry.text.clone(), theme::BODY, theme::INK),
        ChildOf(block),
    ));
    if !kept || entry.tick < DAY {
        return;
    }
    let then = day_before(entry.tick);
    if !row.asking {
        commands.spawn((
            Button,
            asks(Want::Ask(entry.land, event)),
            fixed(),
            children![(
                Face,
                Hovered::default(),
                Node {
                    padding: UiRect::axes(px(6), px(2)),
                    border_radius: BorderRadius::all(px(6)),
                    ..default()
                },
                children![label("Go back to this day", theme::SMALL, theme::QUIET)],
            )],
            ChildOf(head),
        ));
        return;
    }
    let bar = commands
        .spawn((
            Node {
                column_gap: px(8),
                align_items: AlignItems::Center,
                flex_wrap: FlexWrap::Wrap,
                ..default()
            },
            ChildOf(block),
        ))
        .id();
    commands.spawn((
        label(
            "What came since stays as a world of its own.",
            theme::SMALL,
            theme::QUIET,
        ),
        ChildOf(bar),
    ));
    commands.spawn((
        button(format!("Yes, go back to {}", date_text(then))),
        asks(Want::GoBack(then)),
        ChildOf(bar),
    ));
    commands.spawn((button("Stay"), asks(Want::Stay), ChildOf(bar)));
}

/// Mark the chosen land, light what the pointer is on, bring the cursor into
/// view and build more when the end is near.
fn tend(
    mut commands: Commands,
    mut book: ResMut<Book>,
    filters: Query<(Entity, &FilterButton, Has<Active>)>,
    mut faces: Query<(&Hovered, &mut BackgroundColor), (With<Face>, Changed<Hovered>)>,
    mut lists: Query<
        (
            &ComputedNode,
            &mut ScrollPosition,
            &Children,
            Has<EntryList>,
        ),
        Or<(With<EntryList>, With<AimList>)>,
    >,
    items: Query<(&ComputedNode, Option<&Place>)>,
) {
    for (entity, filter, active) in &filters {
        match (filter.0 == book.filter, active) {
            (true, false) => {
                commands.entity(entity).insert(Active);
            }
            (false, true) => {
                commands.entity(entity).remove::<Active>();
            }
            _ => {}
        }
    }
    for (hovered, mut fill) in &mut faces {
        let tone = if hovered.get() {
            theme::HOVER
        } else {
            Color::NONE
        };
        fill.set_if_neq(BackgroundColor(tone));
    }
    let seeking = book.seek == 1;
    book.seek = book.seek.saturating_sub(1);
    for (node, mut scroll, children, entries) in &mut lists {
        let scale = node.inverse_scale_factor;
        let height = node.size.y * scale;
        if height <= 0.0 {
            continue;
        }
        if seeking && entries == (book.column == Column::Entries) {
            let mut above = 0.0;
            for child in children {
                let Ok((item, place)) = items.get(*child) else {
                    continue;
                };
                if place.map(|p| p.0) == book.cursor {
                    break;
                }
                above += item.size.y * scale + ENTRY_GAP;
            }
            scroll.y = (above - height * 0.3).max(0.0);
        }
        let below = node.content_size.y * scale - height - scroll.y;
        // Only after the last step has been laid out.
        let more = entries && scroll.y > 0.0 && below < 100.0;
        if more && children.len() > book.limit {
            book.limit += PAGE;
        }
    }
}

// ---- notices ---------------------------------------------------------------

fn watch(
    time: Res<Time<Real>>,
    screen: Option<Res<Screen>>,
    worlds: Option<Res<Worlds>>,
    timeline: Res<Timeline>,
    here: Res<Here>,
    annals: Res<Annals>,
    mut watch: ResMut<Watch>,
    mut measured: Local<Option<(u32, Tick, usize)>>,
) {
    let title = screen.is_some_and(|s| *s == Screen::Title);
    if title || worlds.is_some_and(|w| w.is_opening()) {
        watch.world = None;
        watch.waiting.clear();
        return;
    }
    let now = timeline.world().tick;
    let seed = lands(&timeline)[0].seed;
    let fresh = watch.world.as_ref().is_none_or(|(name, s, seen)| {
        *name != here.name || *s != seed || now < *seen || now - *seen >= MONTH
    });
    if !fresh && *measured == annals.at && !here.is_changed() {
        return;
    }
    *measured = annals.at;
    let watch = &mut *watch;
    watch.world = Some((here.name.clone(), seed, now));
    if fresh {
        watch.since = now;
        watch.opened_s = time.elapsed_secs_f64();
        watch.stories.clear();
        watch.aims.clear();
        watch.waiting.clear();
    }
    let settled = time.elapsed_secs_f64() >= watch.opened_s + SETTLE_S;
    for world in lands(&timeline) {
        let land = world.homeland;
        let seen = &mut watch.log[land as usize];
        let new = world.events.iter().skip(*seen);
        *seen = world.events.len();
        if fresh || !settled {
            continue;
        }
        for event in finished_again(new, land, &annals.entries) {
            let mut words = format!("{} in {}", describe(world, event), land.profile().place);
            if let Some(first) = words.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            watch.waiting.push_back(Notice {
                words,
                then: Want::See(land, event.id),
            });
        }
    }
    for entry in annals.entries.iter().filter(|e| e.weighty) {
        let new = watch.stories.insert((entry.land, entry.title.clone()));
        if new && !fresh && settled && entry.tick >= watch.since {
            watch.waiting.push_back(Notice {
                words: format!("{} in {}", entry.title, entry.land.profile().place),
                then: Want::See(entry.land, entry.events[0]),
            });
        }
    }
    for aim in Aim::ALL {
        let Some(at) = chosen(&here, aim) else {
            watch.aims.remove(aim.name());
            continue;
        };
        if watch.aims.contains(aim.name()) {
            continue;
        }
        let Some(reached) = aim.progress_in(lands(&timeline), at).reached else {
            continue;
        };
        watch.aims.insert(aim.name());
        if !fresh && settled && reached >= watch.since {
            watch.waiting.push_back(Notice {
                words: format!("Aim reached: {}", aim.title()),
                then: Want::Open,
            });
        }
    }
}

/// One notice at a time, for some seconds.
fn announce(
    mut commands: Commands,
    time: Res<Time<Real>>,
    screen: Option<Res<Screen>>,
    book: Res<Book>,
    mut watch: ResMut<Watch>,
    boxes: Query<Entity, With<NoticeBox>>,
) {
    let now = time.elapsed_secs_f64();
    let done = watch.until_s.is_some_and(|until| now >= until);
    if done || !playing(screen) || book.open || watch.world.is_none() {
        for entity in &boxes {
            commands.entity(entity).despawn();
        }
        watch.until_s = None;
        return;
    }
    if watch.until_s.is_some() {
        return;
    }
    let Some(notice) = watch.waiting.pop_front() else {
        return;
    };
    watch.until_s = Some(now + NOTICE_S);
    commands.spawn((
        NoticeBox,
        Node {
            position_type: PositionType::Absolute,
            top: px(66),
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Pickable::IGNORE,
        GlobalZIndex(30),
        children![(
            button(notice.words),
            Afloat,
            BorderColor::all(theme::ACTIVE),
            asks(notice.then),
        )],
    ));
}

pub struct ChroniclePlugin;

impl Plugin for ChroniclePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Annals>()
            .init_resource::<Book>()
            .init_resource::<Wanted>()
            .init_resource::<Watch>()
            .init_resource::<Here>()
            .init_resource::<Travel>()
            .init_resource::<Map>()
            .init_resource::<Selection>()
            .init_resource::<PointerOnUi>()
            .add_systems(
                Update,
                (
                    (keys, shield)
                        .chain()
                        .in_set(Keyed)
                        .after(super::watch_pointer)
                        .before(Phase::Input)
                        .run_if(playing),
                    (consult, act).chain().in_set(Phase::Input),
                    (consult, watch, refresh, tend, announce)
                        .chain()
                        .in_set(Phase::Show),
                )
                    .run_if(resource_exists::<Timeline>),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::worlds::install_file;
    use crate::moving::MovingPlugin;
    use crate::screen::ScreenPlugin;
    use kepler_sim::chronicle::of_realm;
    use kepler_sim::clock::YEAR;
    use kepler_sim::save::RealmArchive;
    use kepler_sim::{Realm, Roads, Tradition};
    use std::sync::OnceLock;
    use std::time::Duration;

    fn realm() -> Realm {
        static REALM: OnceLock<Realm> = OnceLock::new();
        REALM
            .get_or_init(|| {
                let mut realm = Realm::found(7, Tradition::Living, Roads::Open);
                realm.advance_on(4, 30 * YEAR);
                realm
            })
            .clone()
    }

    fn finish(mut app: App) -> App {
        app.init_resource::<ButtonInput<KeyCode>>()
            // As the bridge orders them.
            .configure_sets(Update, (Phase::Input, Phase::Time, Phase::Show).chain())
            .add_plugins((ScreenPlugin, MovingPlugin, ChroniclePlugin));
        app.update();
        app
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Timeline::of_realm(realm()));
        finish(app)
    }

    /// With a world that is kept in a folder of its own.
    fn kept_app(name: &str) -> (App, std::path::PathBuf) {
        let folder =
            std::env::temp_dir().join(format!("kepler-chronicle-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let path = folder.join("then.kepler");
        std::fs::write(&path, RealmArchive::new(realm()).to_bytes()).expect("written");
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Worlds::at(folder.clone()));
        install_file(&mut app, &path, 0).expect("opens");
        (finish(app), folder)
    }

    /// The way back keeps the world as it is first, and writes that behind the
    /// scenes: only then is the folder done with.
    fn gone_back(mut app: App, folder: &std::path::Path) {
        let mut worlds = app.world_mut().resource_mut::<Worlds>();
        assert!(worlds.is_opening());
        worlds.wait_until_opened();
        assert_eq!(worlds.list().len(), 2, "the world as it was is kept");
        std::fs::remove_dir_all(folder).expect("removed");
    }

    /// Press a key for one frame.
    fn press(app: &mut App, key: KeyCode) {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.press(key);
        app.update();
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.reset_all();
        app.update();
    }

    fn click(app: &mut App, wanted: impl Fn(Want) -> bool) {
        let world = app.world_mut();
        let entity = world
            .query::<(Entity, &Asks)>()
            .iter(world)
            .find(|(_, asks)| wanted(asks.0))
            .map(|(entity, _)| entity)
            .expect("a button");
        world.trigger(Activate { entity });
        app.update();
    }

    fn texts(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let mut query = world.query::<&Text>();
        query.iter(world).map(|t| t.0.clone()).collect()
    }

    fn says(app: &mut App, words: &str) -> bool {
        texts(app).iter().any(|t| t.contains(words))
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&C>().iter(world).count()
    }

    fn open(app: &App) -> bool {
        app.world().resource::<Book>().open
    }

    fn screen(app: &App) -> Screen {
        *app.world().resource::<Screen>()
    }

    #[test]
    fn the_page_lists_newest_first_a_screenful_at_a_time() {
        let mut app = app();
        assert_eq!(count::<Page>(&mut app), 0);
        press(&mut app, KeyCode::KeyC);
        assert!(open(&app));
        let all = of_realm(&realm());
        assert!(all.len() > 3 * PAGE);
        assert_eq!(count::<Place>(&mut app), PAGE + Aim::ALL.len());
        let newest = all.last().expect("entries");
        assert!(says(&mut app, &newest.title) && says(&mut app, &newest.text));
        let year = Date::at(newest.tick).year;
        assert!(says(&mut app, &format!("Year {year}")));
        assert!(!says(&mut app, &all[0].text));
        click(&mut app, |w| w == Want::Older);
        assert_eq!(count::<Place>(&mut app), 2 * PAGE + Aim::ALL.len());
        press(&mut app, KeyCode::KeyC);
        assert!(!open(&app));
        assert_eq!(count::<Page>(&mut app), 0);
    }

    #[test]
    fn a_filter_shows_one_land() {
        let mut app = app();
        press(&mut app, KeyCode::KeyC);
        click(&mut app, |w| w == Want::Filter(Some(Homeland::Snow)));
        let lines = texts(&mut app);
        assert!(lines.iter().any(|t| t.starts_with("The fells, ")));
        assert!(!lines.iter().any(|t| t.starts_with("The valley, ")));
        press(&mut app, KeyCode::ArrowRight);
        assert_eq!(app.world().resource::<Book>().filter, None);
    }

    #[test]
    fn a_title_leads_to_its_event_here_or_in_another_land() {
        let mut app = app();
        press(&mut app, KeyCode::KeyC);
        click(
            &mut app,
            |w| matches!(w, Want::See(land, _) if land == Homeland::Valley),
        );
        assert!(!open(&app));
        let selection = *app.world().resource::<Selection>();
        assert!(matches!(selection, Selection::Event(_)));

        press(&mut app, KeyCode::KeyC);
        click(&mut app, |w| w == Want::Filter(Some(Homeland::Desert)));
        press(&mut app, KeyCode::ArrowDown);
        press(&mut app, KeyCode::Enter);
        assert!(!open(&app));
        for _ in 0..8 {
            app.update();
        }
        let timeline = app.world().resource::<Timeline>();
        assert_eq!(timeline.shown(), Homeland::Desert);
    }

    #[test]
    fn an_aim_is_kept_with_the_world_and_measured() {
        let mut app = app();
        press(&mut app, KeyCode::KeyC);
        click(&mut app, |w| w == Want::Choose(Aim::Crowded));
        let now = app.world().resource::<Timeline>().world().tick;
        let notes = &app.world().resource::<Here>().notes;
        assert_eq!(notes.get("aim.crowded"), Some(&now.to_string()));
        app.update();
        assert!(says(&mut app, "Chosen on") || says(&mut app, "Reached on"));
        click(&mut app, |w| w == Want::Drop(Aim::Crowded));
        assert!(
            !app.world()
                .resource::<Here>()
                .notes
                .contains_key("aim.crowded")
        );
        // By keyboard too.
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::ArrowDown);
        press(&mut app, KeyCode::Enter);
        let notes = &app.world().resource::<Here>().notes;
        assert!(notes.contains_key("aim.crowded"), "{notes:?}");
    }

    #[test]
    fn escape_shuts_the_page_before_anything_else() {
        let mut app = app();
        *app.world_mut().resource_mut::<Selection>() = Selection::Village;
        press(&mut app, KeyCode::KeyC);
        press(&mut app, KeyCode::Escape);
        assert!(!open(&app));
        assert_eq!(*app.world().resource::<Selection>(), Selection::Village);
        press(&mut app, KeyCode::Escape);
        assert_eq!(*app.world().resource::<Selection>(), Selection::None);
        assert_eq!(screen(&app), Screen::Playing);
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::Paused);
    }

    #[test]
    fn what_came_since_the_last_look_is_marked() {
        let mut app = app();
        press(&mut app, KeyCode::KeyC);
        assert!(!says(&mut app, ", new"));
        press(&mut app, KeyCode::Escape);
        app.world_mut().resource_mut::<Timeline>().skip(8 * YEAR);
        app.world_mut().resource_mut::<Timeline>().set_changed();
        press(&mut app, KeyCode::KeyC);
        assert!(says(&mut app, ", new"));
        assert_eq!(count::<NoticeBox>(&mut app), 0, "a skip announces nothing");
    }

    /// Without a node of its own a button cannot be laid out, seen or clicked.
    #[test]
    fn every_part_of_the_page_has_a_place_on_it() {
        let (mut app, folder) = kept_app("parts");
        press(&mut app, KeyCode::KeyC);
        let world = app.world_mut();
        let mut parts = world.query_filtered::<&ChildOf, With<Node>>();
        let lost = parts
            .iter(world)
            .filter(|part| !world.entity(part.parent()).contains::<Node>())
            .count();
        assert_eq!(lost, 0);
        std::fs::remove_dir_all(&folder).expect("removed");
        assert!(world.query::<&Button>().iter(world).len() > 20);
    }

    #[test]
    fn going_back_asks_once_more() {
        let (mut app, folder) = kept_app("back");

        press(&mut app, KeyCode::KeyC);
        click(&mut app, |w| matches!(w, Want::Ask(..)));
        assert!(!app.world().resource::<Worlds>().is_opening());
        click(&mut app, |w| w == Want::Stay);
        click(&mut app, |w| matches!(w, Want::Ask(..)));
        let newest = of_realm(&realm()).pop().expect("entries");
        click(&mut app, |w| w == Want::GoBack(day_before(newest.tick)));
        assert!(!open(&app));
        gone_back(app, &folder);
    }

    #[test]
    fn a_world_that_is_not_kept_cannot_be_taken_back() {
        let mut app = app();
        press(&mut app, KeyCode::KeyC);
        assert!(!says(&mut app, "go back to this day"));
    }

    fn pass(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs_f32(seconds));
        // The frame's own clock is not wanted here.
        let _ = app.world_mut().try_run_schedule(Update);
    }

    #[test]
    fn a_work_finished_again_is_announced_and_a_first_one_only_as_a_story() {
        let finished = |n| Event {
            id: EventId(n),
            tick: 0,
            kind: EventKind::WorkFinished {
                work: kepler_sim::WorkKind::Clearing,
                nth: n,
                days: 3,
            },
            causes: Vec::new(),
            people: Vec::new(),
            household: None,
            approximate: false,
        };
        let events = [finished(0), finished(1)];
        let mut first = of_realm(&realm()).remove(0);
        (first.land, first.weighty, first.events) = (Homeland::Valley, true, vec![EventId(0)]);
        let again = finished_again(events.iter(), Homeland::Valley, &[first]);
        assert_eq!(again, [&events[1]]);
    }

    #[test]
    fn a_reached_aim_is_announced_once_and_only_when_new() {
        let mut app = app();
        // Reached in the past of this world: nothing to say.
        app.world_mut()
            .resource_mut::<Here>()
            .notes
            .insert("aim.crowded".into(), "0".into());
        pass(&mut app, 2.0 * SETTLE_S as f32);
        assert_eq!(count::<NoticeBox>(&mut app), 0);
        // Chosen now and reached while playing.
        app.world_mut()
            .resource_mut::<Here>()
            .notes
            .insert("aim.no-hunger".into(), "0".into());
        app.world_mut()
            .resource_mut::<Watch>()
            .waiting
            .push_back(Notice {
                words: "Aim reached: a trial".into(),
                then: Want::Open,
            });
        pass(&mut app, 1.0);
        assert_eq!(count::<NoticeBox>(&mut app), 1);
        assert!(says(&mut app, "Aim reached: a trial"));
        click(&mut app, |w| w == Want::Open);
        assert!(open(&app));
        pass(&mut app, 0.1);
        assert_eq!(count::<NoticeBox>(&mut app), 0);
    }

    #[test]
    fn a_grave_story_that_begins_while_playing_is_announced() {
        let mut app = app();
        pass(&mut app, 2.0 * SETTLE_S as f32);
        let stories = app.world().resource::<Watch>().stories.len();
        assert!(stories > 0, "old stories are known and not told");
        assert_eq!(count::<NoticeBox>(&mut app), 0);
        // Day by day, as when playing, until something grave happens.
        for _ in 0..30 * 360 {
            app.world_mut().resource_mut::<Timeline>().skip(DAY);
            pass(&mut app, 0.01);
            if count::<NoticeBox>(&mut app) > 0 {
                break;
            }
        }
        assert_eq!(count::<NoticeBox>(&mut app), 1);
        let since = app.world().resource::<Watch>().since;
        let Some(Asks(Want::See(land, event))) = ({
            let world = app.world_mut();
            world.query::<&Asks>().iter(world).next().copied()
        }) else {
            panic!("the notice leads nowhere");
        };
        let timeline = app.world().resource::<Timeline>();
        let world = timeline.world_of(land).expect("a land");
        assert!(world.events.get(event).expect("an event").tick >= since);
        pass(&mut app, NOTICE_S as f32 + 1.0);
        assert!(
            app.world()
                .resource::<Watch>()
                .until_s
                .is_none_or(|u| u > 0.0)
        );
    }

    /// The system says again and again that a held key goes down.
    fn hold(app: &mut App, key: KeyCode, frames: usize) {
        for _ in 0..frames {
            let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.clear();
            input.press(key);
            app.update();
        }
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.reset_all();
        app.update();
    }

    #[test]
    fn a_held_key_is_one_press() {
        let (mut app, folder) = kept_app("held");
        *app.world_mut().resource_mut::<Selection>() = Selection::Village;
        press(&mut app, KeyCode::KeyC);
        press(&mut app, KeyCode::ArrowDown);
        hold(&mut app, KeyCode::Backspace, 6);
        assert!(app.world().resource::<Book>().asking.is_some());
        assert!(!app.world().resource::<Worlds>().is_opening());
        assert!(open(&app));
        hold(&mut app, KeyCode::Escape, 6);
        assert!(!open(&app));
        assert_eq!(*app.world().resource::<Selection>(), Selection::Village);
        assert_eq!(screen(&app), Screen::Playing);

        // Down the list a held key goes on, and never moves the camera.
        press(&mut app, KeyCode::KeyC);
        hold(&mut app, KeyCode::ArrowDown, 4);
        assert_eq!(app.world().resource::<Book>().cursor, Some(3));
        press(&mut app, KeyCode::Backspace);
        press(&mut app, KeyCode::Backspace);
        gone_back(app, &folder);
    }

    #[test]
    fn the_chronicle_and_the_map_give_way_to_each_other() {
        use crate::ui::map::{Map, MapPlugin};
        let mut app = app();
        app.init_resource::<Assets<Image>>().add_plugins(MapPlugin);
        app.update();
        let up = |app: &App| (open(app), app.world().resource::<Map>().open);
        for (key, wanted) in [
            (KeyCode::KeyC, (true, false)),
            (KeyCode::KeyM, (false, true)),
            (KeyCode::KeyC, (true, false)),
            (KeyCode::KeyM, (false, true)),
            (KeyCode::KeyM, (false, false)),
        ] {
            press(&mut app, key);
            assert_eq!(up(&app), wanted, "after {key:?}");
            assert_eq!(count::<Page>(&mut app), usize::from(wanted.0));
        }
        assert!(app.world().resource::<Here>().notes.contains_key(READ));
    }

    #[test]
    fn under_a_menu_the_pages_lie_below_and_hear_nothing() {
        use crate::ui::map::{Map, MapPlugin};
        /// The layer of the menus, `ui/menu/view.rs`.
        const MENUS: i32 = 50;
        let mut app = app();
        app.init_resource::<Assets<Image>>().add_plugins(MapPlugin);
        app.update();
        for page in [KeyCode::KeyC, KeyCode::KeyM] {
            press(&mut app, page);
            let world = app.world_mut();
            let mut layers = world.query::<&GlobalZIndex>();
            let layers: Vec<_> = layers.iter(world).map(|z| z.0).collect();
            assert!(!layers.is_empty() && layers.iter().all(|z| *z < MENUS));
            *app.world_mut().resource_mut::<Screen>() = Screen::Paused;
            for key in [
                KeyCode::ArrowDown,
                KeyCode::Tab,
                KeyCode::Escape,
                KeyCode::KeyC,
                KeyCode::KeyM,
            ] {
                press(&mut app, key);
            }
            *app.world_mut().resource_mut::<Screen>() = Screen::Playing;
            app.update();
            let map_up = app.world().resource::<Map>().open;
            assert_eq!(
                (open(&app), map_up),
                (page == KeyCode::KeyC, page == KeyCode::KeyM)
            );
            assert_eq!(app.world().resource::<Book>().cursor, None);
        }
    }

    #[test]
    fn its_button_in_the_top_bar_opens_it() {
        use crate::keys::Clicked;
        let mut app = app();
        app.insert_resource(Clicked(Some(Act::Chronicle)));
        app.update();
        app.insert_resource(Clicked(None));
        app.update();
        assert!(open(&app));
    }
}
