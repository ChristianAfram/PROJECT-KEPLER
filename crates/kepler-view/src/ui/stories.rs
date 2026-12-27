//! The stories of the land in view, on a page of their own.
//!
//! [`Act::Stories`] or its button opens them, the most remarkable first; a
//! title opens one in full, with its events, its people and the way to them.
//! Every word is `kepler_sim::stories`. That walks the whole log, so it is
//! asked only when the page is opened and when a year ends, of a copy and
//! beside the frames. The copy is kept and takes over what is new in the log, a
//! piece in each frame. Until the page has its answer it says that it looks. When
//! a year has ended the news is told of at most [`A_YEAR`] stories that went on
//! in it.

use std::collections::BTreeSet;
use std::sync::Arc;

use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use bevy::ui_widgets::{Activate, Button, ScrollArea, observe};
use kepler_sim::clock::{Date, Tick, YEAR};
use kepler_sim::stories::{Story, StoryKind, stories};
use kepler_sim::{EventId, PersonId, World};

use super::look::{Appear, Icon, Tip, capitals, icon_button};
use super::{PointerOnUi, Selection, button, chronicle, faith, label, theme};
use crate::bridge::{Phase, Timeline};
use crate::camera::Rig;
use crate::crowd::PersonMark;
use crate::keys::{Act, CAMERA, Clicked, Keys};
use crate::screen::playing;
use crate::space;

/// Most stories that the news tells of when a year ends.
pub const A_YEAR: usize = 2;
/// Stories listed at first, and added with each step down.
const PAGE: usize = 12;
/// Events copied in one frame, which takes well under a millisecond.
const A_PIECE: usize = 1_000;
/// How near "Go there" comes, metres.
const GO_M: f32 = 40.0;

/// What a click or a key asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Want {
    Open,
    Close,
    /// The story that has this event.
    Read(EventId),
    List,
    Older,
    See(Selection),
    GoTo(PersonId),
}

#[derive(Resource, Default)]
pub(super) struct Wanted(pub(super) Vec<Want>);

/// The world as it is read beside the frames.
#[derive(Resource, Default)]
struct Copied {
    visit: u32,
    world: Option<Arc<World>>,
}

impl Copied {
    /// The copy, once it is up to date. Each call brings it a piece further, unless
    /// somebody still reads it.
    fn get(&mut self, timeline: &Timeline) -> Option<Arc<World>> {
        let world = timeline.world();
        if self.visit != timeline.visit() {
            *self = Self {
                visit: timeline.visit(),
                world: None,
            };
        }
        let copy = self
            .world
            .get_or_insert_with(|| Arc::new(world.without_log()));
        let is_all = world.bring_up_to_date(Arc::get_mut(copy)?, A_PIECE);
        is_all.then(|| copy.clone())
    }
}

/// Something asked of the log.
enum Looking<T> {
    /// It waits for the copy.
    Copying,
    Reading(Task<T>),
}

/// Go on with what is asked, and give the answer when there is one.
fn go_on<T: Send + 'static>(
    looking: &mut Option<Looking<T>>,
    copied: &mut Copied,
    timeline: &Timeline,
    read: impl FnOnce(&World) -> T + Send + 'static,
) -> Option<T> {
    match looking.as_mut()? {
        Looking::Copying => {
            let world = copied.get(timeline)?;
            let task = AsyncComputeTaskPool::get().spawn(async move { read(&world) });
            *looking = Some(Looking::Reading(task));
            None
        }
        Looking::Reading(task) => {
            let answer = block_on(poll_once(task))?;
            *looking = None;
            Some(answer)
        }
    }
}

/// The page as it stands.
#[derive(Resource, Default)]
struct Tales {
    open: bool,
    /// Asked of the log when the page was opened.
    stories: Vec<Story>,
    /// The answer, while it is being looked for.
    looking: Option<Looking<Vec<Story>>>,
    reading: Option<EventId>,
    limit: usize,
}

impl Tales {
    /// Open at the list, and ask for it.
    fn ask(&mut self) {
        self.stories.clear();
        self.reading = None;
        self.limit = PAGE;
        self.open = true;
        self.looking = Some(Looking::Copying);
    }
}

/// A story the news has yet to tell of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Fresh {
    pub title: String,
    /// The first of its events, by which the page finds it again.
    pub key: EventId,
}

#[derive(Resource, Default)]
pub(super) struct Herald(pub(super) Vec<Fresh>);

/// The year last seen of a visit, and the stories already told of.
#[derive(Resource, Default)]
struct Watched {
    at: Option<(u32, i64)>,
    told: BTreeSet<EventId>,
    /// Until when the log was read for news, and until when before that.
    read: [Tick; 2],
    /// What went on between the two, while it is being looked for.
    looking: Option<Looking<Vec<Fresh>>>,
}

#[derive(Component)]
struct Page;

#[derive(Component)]
struct List;

#[derive(Component, Clone, Copy)]
struct Asks(Want);

/// "The valley, year 15 to year 23, still going".
fn span(world: &World, story: &Story) -> String {
    let land = faith::raised(world.homeland.profile().place);
    let (from, until) = (Date::at(story.from).year, Date::at(story.until).year);
    let ended = if story.ended { "ended" } else { "still going" };
    format!("{land}, year {from} to year {until}, {ended}")
}

/// What is still going stands out from what is over.
fn standing(story: &Story) -> Color {
    if story.ended {
        theme::QUIET
    } else {
        theme::ACTIVE
    }
}

/// A sentence without the words that date it from the one before.
fn undated(text: &str) -> Option<&str> {
    let fixed = [
        "And ",
        "That same day ",
        "Within the month ",
        "Soon after ",
        "That winter ",
        "That spring ",
        "That summer ",
        "That autumn ",
        "Later that winter ",
        "Later that spring ",
        "Later that summer ",
        "Later that autumn ",
        "The next winter ",
        "The next spring ",
        "The next summer ",
        "The next autumn ",
    ];
    if let Some(rest) = fixed.iter().find_map(|opener| text.strip_prefix(opener)) {
        return Some(rest);
    }
    if let Some(rest) = text.strip_prefix("In the ") {
        return rest.split_once(", ").map(|(_, rest)| rest);
    }
    let (count, rest) = text.split_once(" later ")?;
    // "Four years later", but not somebody's name further on.
    let years = count.ends_with(" years") && count.split(' ').count() == 2;
    years.then_some(rest)
}

/// How a story began, its turn and where it stands, in the sim's sentences. A
/// sentence that follows one left out is dated by its year instead.
fn preview(world: &World, story: &Story) -> String {
    let at = |wanted: &dyn Fn(EventId) -> bool| story.told.iter().position(|s| wanted(s.event));
    let turn = at(&|id| id == story.turn);
    // Where the title is what somebody did about the turn.
    let answer = match story.kind {
        StoryKind::Rival => at(&|id| {
            let event = world.events.get(id);
            event.is_some_and(|e| e.causes.contains(&story.turn))
        }),
        _ => None,
    };
    let last = story.told.len().checked_sub(1);
    let beats: BTreeSet<usize> = [Some(0), turn, answer, last]
        .into_iter()
        .flatten()
        .collect();
    let mut before = None;
    let mut lines = Vec::new();
    for n in beats {
        let Some(sentence) = story.told.get(n) else {
            continue;
        };
        let follows = before.map_or(n == 0, |b| b + 1 == n);
        before = Some(n);
        let text = &sentence.text;
        let dated = (!follows).then(|| undated(text)).flatten();
        lines.push(match (dated, world.events.get(sentence.event)) {
            (Some(rest), Some(event)) => {
                format!("In year {}, {rest}", Date::at(event.tick).year)
            }
            _ => text.clone(),
        });
    }
    lines.join(" ")
}

/// The stories that went on since then, the most remarkable first.
fn went_on(world: &World, since: Tick) -> Vec<Fresh> {
    let went_on = stories(world).into_iter().filter(|s| s.until >= since);
    let fresh = went_on.filter_map(|s| {
        let key = *s.events.first()?;
        Some(Fresh {
            title: s.title,
            key,
        })
    });
    fresh.collect()
}

/// Of these the first that were not told of.
fn fresh(went_on: Vec<Fresh>, told: &mut BTreeSet<EventId>) -> Vec<Fresh> {
    let new = went_on.into_iter().filter(|f| !told.contains(&f.key));
    let new: Vec<Fresh> = new.take(A_YEAR).collect();
    told.extend(new.iter().map(|f| f.key));
    new
}

fn herald(
    timeline: Res<Timeline>,
    mut copied: ResMut<Copied>,
    mut watched: ResMut<Watched>,
    mut herald: ResMut<Herald>,
) {
    let world = timeline.world();
    if world.ties.is_none() {
        return;
    }
    let at = (timeline.visit(), world.tick / YEAR);
    let watched = &mut *watched;
    let year = match watched.at {
        Some((visit, year)) if visit == at.0 && year <= at.1 => year,
        // Another land or world: nothing of it is news yet.
        _ => {
            *watched = Watched {
                at: Some(at),
                read: [world.tick; 2],
                ..default()
            };
            herald.0.clear();
            return;
        }
    };
    if watched.looking.is_some() {
        let since = watched.read[1];
        let look = move |world: &World| went_on(world, since);
        let Some(news) = go_on(&mut watched.looking, &mut copied, &timeline, look) else {
            return;
        };
        herald.0.extend(fresh(news, &mut watched.told));
    }
    if at.1 > year {
        watched.at = Some(at);
        watched.read = [world.tick, watched.read[0]];
        watched.looking = Some(Looking::Copying);
    }
}

fn keys(
    input: Option<ResMut<ButtonInput<KeyCode>>>,
    keys: Option<Res<Keys>>,
    clicked: Option<Res<Clicked>>,
    tales: Res<Tales>,
    mut wanted: ResMut<Wanted>,
    mut on_ui: ResMut<PointerOnUi>,
) {
    if tales.open {
        on_ui.0 = true;
    }
    let Some(mut input) = input else { return };
    let key = keys
        .as_ref()
        .map_or(Act::Stories.usual(), |k| k.of(Act::Stories));
    let toggle = input.just_pressed(key) || clicked.is_some_and(|c| c.0 == Some(Act::Stories));
    if !tales.open {
        if toggle {
            wanted.0.push(Want::Open);
        }
        return;
    }
    if toggle {
        wanted.0.push(Want::Close);
    } else if input.just_pressed(KeyCode::Escape) {
        wanted.0.push(match tales.reading {
            Some(_) => Want::List,
            None => Want::Close,
        });
    }
    // The page's own keys do not move the world behind it, and the other
    // pages do not open over it.
    let moved = CAMERA.map(|act| keys.as_ref().map_or(act.usual(), |k| k.of(act)));
    for key in moved {
        input.reset(key);
    }
    for act in [Act::Follow, Act::Chronicle, Act::Map] {
        input.clear_just_pressed(keys.as_ref().map_or(act.usual(), |k| k.of(act)));
    }
    input.clear_just_pressed(KeyCode::Escape);
}

fn act(
    mut commands: Commands,
    mut wanted: ResMut<Wanted>,
    mut tales: ResMut<Tales>,
    timeline: Res<Timeline>,
    mut selection: ResMut<Selection>,
    mut rig: Option<ResMut<Rig>>,
    people: Query<(&PersonMark, &Transform)>,
    pages: Query<Entity, With<Page>>,
    mut visit: Local<u32>,
) {
    let elsewhere = std::mem::replace(&mut *visit, timeline.visit()) != timeline.visit();
    if elsewhere && tales.open {
        wanted.0.push(Want::Close);
    }
    for want in std::mem::take(&mut wanted.0) {
        let mut close = false;
        match want {
            Want::Open => {
                if !tales.open {
                    spawn_page(&mut commands);
                }
                tales.ask();
            }
            Want::Close => close = true,
            Want::Read(key) => {
                if !tales.open {
                    spawn_page(&mut commands);
                    tales.ask();
                }
                tales.reading = Some(key);
            }
            Want::List => tales.reading = None,
            Want::Older => tales.limit += PAGE,
            Want::See(what) => {
                *selection = what;
                close = true;
            }
            Want::GoTo(person) => {
                *selection = Selection::Person(person);
                if let (Some(rig), Some(at)) =
                    (rig.as_mut(), whereabouts(&timeline, &people, person))
                {
                    rig.visit(at, GO_M);
                }
                close = true;
            }
        }
        if close && tales.open {
            tales.open = false;
            tales.stories.clear();
            tales.looking = None;
            for page in &pages {
                commands.entity(page).despawn();
            }
        }
    }
}

/// Take the stories as soon as they are found.
fn found(mut tales: ResMut<Tales>, mut copied: ResMut<Copied>, timeline: Res<Timeline>) {
    // To wait is no change that the page would have to show.
    let looking = &mut tales.bypass_change_detection().looking;
    if let Some(stories) = go_on(looking, &mut copied, &timeline, stories) {
        tales.stories = stories;
    }
}

/// Where somebody is to be seen: their figure, or else the home of their house.
fn whereabouts(
    timeline: &Timeline,
    people: &Query<(&PersonMark, &Transform)>,
    person: PersonId,
) -> Option<Vec3> {
    if let Some((_, at)) = people.iter().find(|(mark, _)| mark.0 == person) {
        return Some(at.translation);
    }
    let world = timeline.world();
    let home = world.household(world.people.get(person.index())?.household);
    let valley = timeline.valley();
    let home = valley.homes.get(home.plot? as usize)?;
    Some(space::ground(valley, *home))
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

fn column(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(gap),
        flex_shrink: 0.0,
        ..default()
    }
}

fn row() -> Node {
    Node {
        column_gap: px(8),
        row_gap: px(8),
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    }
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
            BackgroundColor(Color::srgb(0.030, 0.033, 0.038)),
            // As the chronicle, and over it.
            GlobalZIndex(41),
        ))
        .id();
    let leaf = commands
        .spawn((
            Appear::from(0.0, 14.0),
            Node {
                width: percent(92),
                max_width: px(760),
                height: percent(92),
                ..column(14.0)
            },
            ChildOf(root),
        ))
        .id();
    let head = commands.spawn((row(), ChildOf(leaf))).id();
    commands.spawn((
        capitals("Stories", 28.0, theme::INK),
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(head),
    ));
    commands.spawn((
        icon_button(Icon::Close, 18.0),
        Tip("Close   Esc", None),
        asks(Want::Close),
        ChildOf(head),
    ));
    commands.spawn((
        List,
        ScrollArea,
        Node {
            overflow: Overflow::scroll_y(),
            flex_grow: 1.0,
            flex_shrink: 1.0,
            min_height: px(0),
            padding: UiRect::right(px(6)),
            ..column(18.0)
        },
        ChildOf(leaf),
    ));
}

/// A line that can be pressed.
fn line(commands: &mut Commands, parent: Entity, words: &str, size: f32, color: Color, want: Want) {
    commands.spawn((
        Button,
        asks(want),
        Node {
            align_self: AlignSelf::FlexStart,
            flex_shrink: 0.0,
            ..default()
        },
        children![label(words, size, color)],
        ChildOf(parent),
    ));
}

fn words(commands: &mut Commands, parent: Entity, words: &str, size: f32, color: Color) {
    let node = Node {
        flex_shrink: 0.0,
        ..default()
    };
    commands.spawn((label(words, size, color), node, ChildOf(parent)));
}

/// Build the list, or the one story that is read, when that changes.
fn refresh(
    mut commands: Commands,
    tales: Res<Tales>,
    timeline: Res<Timeline>,
    mut lists: Query<(Entity, &mut ScrollPosition, Option<&Children>), With<List>>,
    mut shown: Local<Option<(Entity, Option<EventId>, usize)>>,
) {
    let Ok((list, mut scroll, old)) = lists.single_mut() else {
        return;
    };
    let now = (list, tales.reading, tales.limit);
    if *shown == Some(now) && !tales.is_changed() {
        return;
    }
    if shown.is_none_or(|s| s.1 != now.1) {
        scroll.y = 0.0;
    }
    *shown = Some(now);
    for child in old.into_iter().flatten() {
        commands.entity(*child).despawn();
    }
    let world = timeline.world();
    let read = tales
        .reading
        .and_then(|key| tales.stories.iter().find(|s| s.events.contains(&key)));
    if let Some(story) = read {
        spawn_story(&mut commands, list, world, story);
        return;
    }
    if tales.stories.is_empty() {
        let none = if tales.looking.is_some() {
            "Looking through what happened here."
        } else if world.ties.is_some() {
            "Nothing has grown into a story yet. It takes some years."
        } else {
            "This world was made without friendships and feuds, so it has no stories."
        };
        words(&mut commands, list, none, theme::BODY, theme::QUIET);
    }
    for story in tales.stories.iter().take(tales.limit) {
        let Some(&key) = story.events.first() else {
            continue;
        };
        let block = commands.spawn((column(3.0), ChildOf(list))).id();
        let title = &story.title;
        line(
            &mut commands,
            block,
            title,
            theme::TITLE,
            theme::INK,
            Want::Read(key),
        );
        words(
            &mut commands,
            block,
            &span(world, story),
            theme::SMALL,
            standing(story),
        );
        let told = preview(world, story);
        words(&mut commands, block, &told, theme::BODY, theme::SOFT);
    }
    if tales.stories.len() > tales.limit {
        commands.spawn((button("Show more"), asks(Want::Older), ChildOf(list)));
    }
}

fn spawn_story(commands: &mut Commands, list: Entity, world: &World, story: &Story) {
    let back = commands.spawn((row(), ChildOf(list))).id();
    commands.spawn((button("All stories"), asks(Want::List), ChildOf(back)));
    let block = commands.spawn((column(4.0), ChildOf(list))).id();
    words(commands, block, &story.title, 24.0, theme::INK);
    words(
        commands,
        block,
        &span(world, story),
        theme::SMALL,
        standing(story),
    );
    // Each sentence leads to the event it tells of.
    let told = commands.spawn((column(8.0), ChildOf(list))).id();
    for sentence in &story.told {
        let want = Want::See(Selection::Event(sentence.event));
        line(
            commands,
            told,
            &sentence.text,
            theme::BODY,
            theme::INK,
            want,
        );
    }
    let people = commands.spawn((column(6.0), ChildOf(list))).id();
    words(
        commands,
        people,
        "Who it is about",
        theme::SMALL,
        theme::ACTIVE,
    );
    for &id in &story.people {
        let Some(person) = world.people.get(id.index()) else {
            continue;
        };
        let line = commands.spawn((row(), ChildOf(people))).id();
        let want = Want::See(Selection::Person(id));
        commands.spawn((button(person.name()), asks(want), ChildOf(line)));
        if person.is_resident() {
            commands.spawn((button("Go there"), asks(Want::GoTo(id)), ChildOf(line)));
        } else {
            let gone = if person.is_dead() { "dead" } else { "gone" };
            words(commands, line, gone, theme::SMALL, theme::QUIET);
        }
    }
}

pub(super) struct StoriesPlugin;

impl Plugin for StoriesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tales>()
            .init_resource::<Wanted>()
            .init_resource::<Herald>()
            .init_resource::<Watched>()
            .init_resource::<Copied>()
            .init_resource::<Selection>()
            .init_resource::<PointerOnUi>()
            .add_systems(
                Update,
                (
                    keys.after(super::watch_pointer)
                        .before(chronicle::Keyed)
                        .before(Phase::Input)
                        .run_if(playing),
                    (found, act).chain().in_set(Phase::Input),
                    (herald, refresh).chain().in_set(Phase::Show),
                )
                    .run_if(resource_exists::<Timeline>),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::faith::tests::{laid_out_of, rect};
    use kepler_sim::clock::MONTH;
    use kepler_sim::{Bonds, Homeland, Realm, Roads, Tradition, WithGods};
    use std::sync::OnceLock;

    fn lived() -> Realm {
        static REALM: OnceLock<Realm> = OnceLock::new();
        REALM
            .get_or_init(|| {
                let realm = Realm::found_among(7, Tradition::Living, Roads::Open, WithGods::Off);
                let mut realm = realm.with_ties(Bonds::On);
                realm.advance_on(4, 30 * YEAR);
                realm
            })
            .clone()
    }

    fn app(wide: u32, high: u32) -> App {
        laid_out_of(wide, high, lived(), |app| {
            app.add_plugins(StoriesPlugin);
        })
    }

    fn want(app: &mut App, want: Want) {
        app.world_mut().resource_mut::<Wanted>().0.push(want);
        app.update();
        while app.world().resource::<Tales>().looking.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.update();
        }
        for _ in 0..2 {
            app.update();
        }
    }

    fn texts(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let mut texts = world.query::<&Text>();
        texts.iter(world).map(|t| t.0.clone()).collect()
    }

    #[test]
    fn the_page_lists_the_stories_and_one_opens_in_full_with_its_people() {
        let mut app = app(1280, 720);
        want(&mut app, Want::Open);
        let all = stories(app.world().resource::<Timeline>().world());
        assert!(all.len() > 2, "{}", all.len());
        let shown = texts(&mut app);
        let first = &all[0];
        assert!(shown.contains(&first.title));
        let world = app.world().resource::<Timeline>().world();
        assert!(shown.contains(&span(world, first)));
        assert!(shown.contains(&preview(world, first)));
        want(&mut app, Want::Read(first.events[0]));
        let shown = texts(&mut app);
        for sentence in &first.told {
            assert!(shown.contains(&sentence.text), "{}", sentence.text);
        }
        let world = app.world().resource::<Timeline>().world();
        let name = world.person(first.people[0]).name();
        assert!(shown.contains(&name));
        want(&mut app, Want::See(Selection::Person(first.people[0])));
        assert!(!app.world().resource::<Tales>().open);
        assert_eq!(
            *app.world().resource::<Selection>(),
            Selection::Person(first.people[0])
        );
    }

    #[test]
    fn a_preview_tells_how_it_began_its_turn_and_where_it_stands() {
        let realm = lived();
        let of_land = |world| stories(world).into_iter().map(move |s| (world, s));
        let all: Vec<(&World, Story)> = realm.lands().iter().flat_map(of_land).collect();
        let mut answered = false;
        for (world, story) in &all {
            let told = preview(world, story);
            let has = |n: usize| {
                let text = story.told[n].text.as_str();
                told.contains(undated(text).unwrap_or(text))
            };
            assert!(has(0) && has(story.told.len() - 1), "{told}");
            let turn = story.told.iter().position(|s| s.event == story.turn);
            assert!(turn.is_none_or(has), "{}: {told}", story.title);
            if story.kind == StoryKind::Rival {
                assert!(
                    told.contains("forgive")
                        || told.contains("cast out")
                        || told.contains("blame")
                        || told.contains("feud"),
                    "{}: {told}",
                    story.title
                );
                answered = true;
            }
            let span = span(world, story);
            let land = faith::raised(world.homeland.profile().place);
            assert!(span.starts_with(&format!("{land}, year ")), "{span}");
            if world.homeland == Homeland::Valley {
                assert!(span.starts_with("The valley, year "), "{span}");
            }
            assert_eq!(span.ends_with("still going"), !story.ended);
        }
        assert!(answered, "nothing a rival would not forgive");
    }

    #[test]
    fn a_sentence_that_leans_on_a_skipped_one_loses_its_opener() {
        for (text, rest) in [
            (
                "Four years later Aldo and Beatrix fell in love.",
                "Aldo and Beatrix fell in love.",
            ),
            (
                "That same day Beatrix would not forgive Rosa.",
                "Beatrix would not forgive Rosa.",
            ),
            ("In the winter of year 12, Aldo built.", "Aldo built."),
            ("Later that spring Aldo left.", "Aldo left."),
        ] {
            assert_eq!(undated(text), Some(rest));
        }
        assert_eq!(
            undated("The two houses have not made peace to this day."),
            None
        );
    }

    #[test]
    fn the_page_fits_the_window_at_every_size() {
        for (wide, high) in [(1280, 720), (1536, 864), (1920, 1080)] {
            let mut app = app(wide, high);
            want(&mut app, Want::Open);
            let world = app.world_mut();
            let mut lists =
                world.query_filtered::<(&ComputedNode, &UiGlobalTransform), With<List>>();
            let (node, at) = lists.single(world).expect("the list");
            let list = rect(node, at);
            assert!(list.width() > 500.0, "{wide}: {list:?}");
            assert!(list.min.x >= 0.0 && list.max.x <= wide as f32, "{list:?}");
            assert!(list.min.y > 0.0 && list.max.y <= high as f32, "{list:?}");
        }
    }

    #[test]
    fn a_year_brings_at_most_two_stories_to_the_news_and_none_twice() {
        let mut realm = lived();
        let mut told = BTreeSet::new();
        let mut news = 0;
        let mut keys = BTreeSet::new();
        for _ in 0..8 {
            realm.advance_on(4, YEAR);
            let world = realm.land(Homeland::Valley);
            let new = fresh(went_on(world, world.tick - YEAR), &mut told);
            assert!(new.len() <= A_YEAR);
            news += new.len();
            for story in new {
                assert!(keys.insert(story.key), "told twice: {}", story.title);
            }
        }
        assert!(news > 0, "silence");
    }

    /// The frame in which the page opens reads nothing either. It says that it looks,
    /// and what it is asked for in the meantime is not forgotten.
    #[test]
    fn the_page_looks_for_its_stories_beside_the_frames() {
        const LOOKS: &str = "Looking through what happened here.";
        let mut app = app(1280, 720);
        let first = stories(app.world().resource::<Timeline>().world()).remove(0);
        let asked = Want::Read(first.events[0]);
        app.world_mut().resource_mut::<Wanted>().0.push(asked);
        app.update();
        let tales = app.world().resource::<Tales>();
        assert!(tales.open && tales.looking.is_some() && tales.stories.is_empty());
        while app.world().resource::<Tales>().looking.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.update();
        }
        app.update();
        app.update();
        let shown = texts(&mut app);
        assert!(!shown.iter().any(|t| t == LOOKS), "{shown:?}");
        assert!(shown.contains(&first.told[0].text), "{shown:?}");
        // Closed before there is an answer, there is nobody to give it to.
        app.world_mut().resource_mut::<Wanted>().0.push(Want::Close);
        app.update();
        let both = [Want::Open, Want::Close];
        app.world_mut().resource_mut::<Wanted>().0.extend(both);
        app.update();
        let tales = app.world().resource::<Tales>();
        assert!(!tales.open && tales.looking.is_none() && tales.stories.is_empty());
    }

    /// The copy that is read grows by a piece in each frame, and what it has of the log
    /// it keeps. In the end it is the world.
    #[test]
    fn no_frame_copies_more_than_a_piece_of_the_log() {
        let mut timeline = Timeline::of_realm(lived());
        let mut copied = Copied::default();
        let mut frames = 0;
        let log = |copied: &Copied| copied.world.as_ref().map_or(0, |w| w.events.len());
        for wait in [0, YEAR] {
            timeline.skip(wait);
            loop {
                let before = log(&copied);
                let copy = copied.get(&timeline);
                frames += 1;
                assert!(log(&copied) - before <= A_PIECE);
                if let Some(copy) = copy {
                    assert_eq!(*copy, *timeline.world());
                    break;
                }
            }
        }
        assert!(frames > 2, "{frames}");
        // While it is read it stays as it is.
        let read = copied.get(&timeline).expect("up to date");
        timeline.skip(MONTH);
        assert!(copied.get(&timeline).is_none());
        drop(read);
        while copied.get(&timeline).is_none() {}
        // Another land is copied anew.
        timeline.show(Homeland::Snow);
        while copied.get(&timeline).is_none() {}
        assert_eq!(copied.world.as_deref(), Some(timeline.world()));
    }

    /// The frame in which a year ends reads nothing: it hands on a copy.
    #[test]
    fn news_of_stories_is_looked_for_beside_the_frames() {
        let mut app = app(1280, 720);
        app.update();
        let looking = |app: &App| app.world().resource::<Watched>().looking.is_some();
        assert!(!looking(&app));
        let mut told = 0;
        for _ in 0..8 {
            app.world_mut().resource_mut::<Timeline>().skip(YEAR);
            app.update();
            assert!(looking(&app));
            assert!(app.world().resource::<Herald>().0.is_empty());
            while looking(&app) {
                std::thread::sleep(std::time::Duration::from_millis(5));
                app.update();
            }
            let news = std::mem::take(&mut app.world_mut().resource_mut::<Herald>().0);
            assert!(news.len() <= A_YEAR);
            told += news.len();
        }
        assert!(told > 0, "silence");
    }
}
