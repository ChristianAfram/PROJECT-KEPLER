//! The inspector: who or what is selected, with history and causes.
//!
//! Fills `Slot::Left`; hidden when `Selection::None`.
//! - A left click in the world (pointer off the UI, hardly moved) picks the
//!   nearest person, else a home, else the village if among its homes, else
//!   nothing. Escape closes. See `pick`.
//! - Pages for a person, a household, the village and an event are built as
//!   data in `pages`. An event page shows its direct causes and direct
//!   consequences, each clickable, so one can walk the graph both ways; the long
//!   chain back to an outside force is the feed's to unfold.
//! - "Back" returns to what was selected before, "Follow" keeps the camera on a
//!   person, and a ring on the ground marks the selected person or home.
//! - A page is looked at again when the selection, the sim hour or the event
//!   log changes, and rebuilt only if it then reads differently. The scroll
//!   position survives such a refresh and resets with a new selection.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button, ScrollArea, observe};
use kepler_sim::Homeland;
use kepler_sim::clock::{HOUR, Tick};

use super::look::{Icon, Tip, icon, icon_button};
use super::{Active, Selection, Slot, button, chart, label, panel, theme};
use crate::bridge::{Phase, Timeline};
use crate::camera::Rig;
use crate::keys::Act;
use crate::moving::{Leave, Travel};
use crate::space;
use pages::{Block, Index, PAGE, Page, Series, Tone};
use pick::Following;
use work::Deed;

mod pages;
mod pick;
mod work;

/// Selections "back" remembers.
const REMEMBER: usize = 50;
/// How near "Look at it" comes, metres.
const LOOK_M: f32 = 120.0;
const CHART: UVec2 = UVec2::new(308, 54);
const GRAIN: Color = Color::srgb(0.85, 0.74, 0.40);

/// What was selected before.
#[derive(Resource, Default)]
struct History {
    current: Selection,
    past: Vec<Selection>,
}

impl History {
    fn note(&mut self, now: Selection) {
        if now == self.current {
            return;
        }
        if now == Selection::None {
            self.past.clear();
        } else if self.current != Selection::None {
            self.past.push(self.current);
            if self.past.len() > REMEMBER {
                self.past.remove(0);
            }
        }
        self.current = now;
    }

    fn back(&mut self) -> Option<Selection> {
        let to = self.past.pop()?;
        self.current = to;
        Some(to)
    }
}

/// Everything a page depends on; while it holds still nothing is looked at.
#[derive(Clone, Copy, PartialEq)]
struct Key {
    selection: Selection,
    hour: Tick,
    events: usize,
    limit: usize,
    asked: Option<Deed>,
}

#[derive(Resource, Default)]
struct Shown {
    index: Index,
    /// History rows asked for.
    limit: usize,
    /// The button whose question is open on the page.
    asked: Option<Deed>,
    key: Option<Key>,
    page: Option<Page>,
}

#[derive(Component)]
struct Body;
#[derive(Component)]
struct Title;
#[derive(Component)]
struct Subtitle;
#[derive(Component)]
struct List;
#[derive(Component)]
struct BackButton;
#[derive(Component)]
struct FollowButton;
#[derive(Component)]
struct CloseButton;
#[derive(Component)]
struct MoreButton;
/// A power pointed at what the page is of.
#[derive(Component)]
struct DeedButton(Deed);
/// Sends its command and shows what became of it.
#[derive(Component)]
struct SendButton(kepler_sim::Command);
#[derive(Component)]
struct CancelButton;
#[derive(Component)]
struct LookAtButton {
    kind: kepler_sim::WorkKind,
    nth: u32,
}
/// A line that selects something.
#[derive(Component)]
struct Link {
    /// Another land to go to first.
    land: Option<Homeland>,
    to: Selection,
}
/// The part of a link that lights up under the pointer.
#[derive(Component)]
struct Face;

fn ink(tone: Tone) -> Color {
    match tone {
        Tone::Ink => theme::INK,
        Tone::Good => theme::GOOD,
        Tone::Bad => theme::BAD,
    }
}

/// Keeps its height in a scrolling column.
fn fixed() -> Node {
    Node {
        flex_shrink: 0.0,
        ..default()
    }
}

fn column(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(gap),
        ..fixed()
    }
}

fn spawn(mut commands: Commands, slots: Query<(Entity, &Slot)>) {
    let Some((slot, _)) = slots.iter().find(|(_, slot)| **slot == Slot::Left) else {
        return;
    };
    let body = commands.spawn((Body, panel(), ChildOf(slot))).id();
    commands
        .entity(body)
        .entry::<Node>()
        .and_modify(|mut node| {
            node.width = percent(100);
            node.min_height = px(0);
            node.display = Display::None;
        });
    let bar = commands
        .spawn((
            Node {
                column_gap: px(8),
                ..fixed()
            },
            ChildOf(body),
        ))
        .id();
    commands.spawn((
        icon_button(Icon::Back, 16.0),
        Tip("Back to what was shown before", None),
        BackButton,
        observe(
            |_: On<Activate>, mut history: ResMut<History>, mut selection: ResMut<Selection>| {
                if let Some(to) = history.back() {
                    *selection = to;
                }
            },
        ),
        ChildOf(bar),
    ));
    commands.spawn((
        Node {
            flex_grow: 1.0,
            flex_shrink: 1.0,
            min_width: px(0),
            ..column(2.0)
        },
        children![
            (Title, label("", theme::TITLE, theme::INK)),
            (Subtitle, label("", theme::SMALL, theme::QUIET)),
        ],
        ChildOf(bar),
    ));
    commands.spawn((
        button("Follow"),
        Tip("The camera goes along", Some(Act::Follow)),
        FollowButton,
        observe(
            |_: On<Activate>, selection: Res<Selection>, mut following: ResMut<Following>| {
                if let Selection::Person(id) = *selection {
                    following.toggle(id);
                }
            },
        ),
        ChildOf(bar),
    ));
    commands.spawn((
        icon_button(Icon::Close, 16.0),
        Tip("Close", None),
        CloseButton,
        observe(|_: On<Activate>, mut selection: ResMut<Selection>| {
            *selection = Selection::None;
        }),
        ChildOf(bar),
    ));
    commands.spawn((
        List,
        ScrollArea,
        Node {
            overflow: Overflow::scroll_y(),
            flex_shrink: 1.0,
            min_height: px(0),
            ..column(5.0)
        },
        ChildOf(body),
    ));
}

fn spawn_link(
    commands: &mut Commands,
    list: Entity,
    lead: Option<&str>,
    words: &str,
    land: Option<Homeland>,
    to: Selection,
) {
    // No `Hovered` on the button itself: the shared paint would fill every line.
    let link = commands
        .spawn((
            Button,
            Link { land, to },
            fixed(),
            observe(
                |click: On<Activate>,
                 links: Query<&Link>,
                 mut travel: ResMut<Travel>,
                 mut selection: ResMut<Selection>| {
                    match links.get(click.entity) {
                        Ok(&Link { land: None, to }) => *selection = to,
                        Ok(&Link {
                            land: Some(land),
                            to,
                        }) => travel.see(land, to),
                        Err(_) => {}
                    }
                },
            ),
            ChildOf(list),
        ))
        .id();
    let face = commands
        .spawn((
            Face,
            Hovered::default(),
            // Takes the width there is, so that long sentences wrap.
            Node {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_width: px(0),
                padding: UiRect::axes(px(7), px(3)),
                border: UiRect::left(px(2)),
                ..column(1.0)
            },
            BorderColor::all(theme::EDGE),
            BackgroundColor(Color::NONE),
            ChildOf(link),
        ))
        .id();
    if let Some(lead) = lead {
        commands.spawn((label(lead, theme::SMALL, theme::QUIET), ChildOf(face)));
    }
    commands.spawn((label(words, theme::BODY, theme::INK), ChildOf(face)));
}

/// The buttons the page itself grows: what they do is in their component.
fn press_deed(
    click: On<Activate>,
    deeds: Query<&DeedButton>,
    mut shown: ResMut<Shown>,
    mut timeline: ResMut<Timeline>,
    mut selection: ResMut<Selection>,
) {
    let Ok(&DeedButton(deed)) = deeds.get(click.entity) else {
        return;
    };
    match deed.command() {
        Some(command) => *selection = Selection::Event(timeline.command(command)),
        None => shown.asked = Some(deed),
    }
}

fn press_send(
    click: On<Activate>,
    sends: Query<&SendButton>,
    mut shown: ResMut<Shown>,
    mut timeline: ResMut<Timeline>,
    mut selection: ResMut<Selection>,
) {
    let Ok(&SendButton(command)) = sends.get(click.entity) else {
        return;
    };
    shown.asked = None;
    *selection = Selection::Event(timeline.command(command));
}

fn deed_icon(deed: Deed) -> Icon {
    match deed {
        Deed::Strike(_) => Icon::Strike,
        Deed::Heal(_) => Icon::Heal,
        Deed::Whisper(_) => Icon::Idea,
    }
}

/// A button on a page: an icon, if it has one, and words.
fn page_button(picture: Option<Icon>, words: &str) -> impl Bundle {
    (
        Button,
        Hovered::default(),
        Node {
            align_items: AlignItems::Center,
            column_gap: px(6),
            padding: UiRect::axes(px(9), px(4)),
            border_radius: BorderRadius::all(px(7)),
            ..fixed()
        },
        BackgroundColor(theme::BUTTON),
        Children::spawn((
            SpawnIter(picture.map(|p| icon(p, 16.0, theme::INK)).into_iter()),
            Spawn(label(words.to_string(), theme::BODY, theme::INK)),
        )),
    )
}

fn row() -> Node {
    Node {
        column_gap: px(6),
        row_gap: px(6),
        flex_wrap: FlexWrap::Wrap,
        ..fixed()
    }
}

fn spawn_block(commands: &mut Commands, list: Entity, block: &Block, images: &mut Assets<Image>) {
    match block {
        Block::Heading(words) => {
            commands.spawn((
                label(words.as_str(), theme::SMALL, theme::ACTIVE),
                Node {
                    margin: UiRect::top(px(6)),
                    ..fixed()
                },
                ChildOf(list),
            ));
        }
        Block::Note(words) => {
            commands.spawn((
                label(words.as_str(), theme::SMALL, theme::QUIET),
                fixed(),
                ChildOf(list),
            ));
        }
        Block::Text(words, tone) => {
            commands.spawn((
                label(words.as_str(), theme::BODY, ink(*tone)),
                fixed(),
                ChildOf(list),
            ));
        }
        Block::Link { lead, words, to } => {
            spawn_link(commands, list, lead.as_deref(), words, None, *to);
        }
        Block::FarLink {
            lead,
            words,
            land,
            to,
        } => spawn_link(commands, list, Some(lead), words, Some(*land), *to),
        Block::Fact { name, value, tone } => {
            commands.spawn((
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: px(12),
                    ..fixed()
                },
                children![
                    (
                        label(*name, theme::BODY, theme::QUIET),
                        TextLayout::no_wrap()
                    ),
                    label(value.as_str(), theme::BODY, ink(*tone)),
                ],
                ChildOf(list),
            ));
        }
        Block::Bar {
            name,
            permille,
            tone,
        } => {
            let share = *permille as f32 / 10.0;
            commands.spawn((
                Node {
                    align_items: AlignItems::Center,
                    column_gap: px(8),
                    ..fixed()
                },
                children![
                    (
                        Node {
                            width: px(52),
                            ..fixed()
                        },
                        children![label(*name, theme::BODY, theme::QUIET)]
                    ),
                    (
                        Node {
                            flex_grow: 1.0,
                            height: px(7),
                            border_radius: BorderRadius::all(px(4)),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                        BackgroundColor(theme::BUTTON),
                        children![(
                            Node {
                                width: percent(share),
                                height: percent(100),
                                ..default()
                            },
                            BackgroundColor(ink(*tone)),
                        )]
                    ),
                    (
                        Node {
                            width: px(34),
                            justify_content: JustifyContent::FlexEnd,
                            ..fixed()
                        },
                        children![label(format!("{share:.0}%"), theme::SMALL, theme::INK)]
                    ),
                ],
                ChildOf(list),
            ));
        }
        Block::Chart {
            series,
            values,
            caption,
        } => {
            let color = match series {
                Series::Residents => theme::GOOD,
                Series::Granary => GRAIN,
            };
            commands.spawn((
                label(caption.as_str(), theme::SMALL, theme::QUIET),
                fixed(),
                ChildOf(list),
            ));
            let line = chart::Series { values, color };
            commands
                .spawn((chart::line_chart(images, CHART, &[line]), ChildOf(list)))
                .entry::<Node>()
                .and_modify(|mut node| node.flex_shrink = 0.0);
        }
        Block::Deeds(deeds) => {
            let line = commands.spawn((row(), ChildOf(list))).id();
            for &deed in deeds {
                commands.spawn((
                    page_button(Some(deed_icon(deed)), deed.words()),
                    Tip(deed.tip(), None),
                    DeedButton(deed),
                    observe(press_deed),
                    ChildOf(line),
                ));
            }
        }
        Block::LookAt { kind, nth } => {
            let line = commands.spawn((row(), ChildOf(list))).id();
            commands.spawn((
                page_button(None, "Look at it"),
                Tip("Take the view there", None),
                LookAtButton {
                    kind: *kind,
                    nth: *nth,
                },
                observe(
                    |click: On<Activate>,
                     works: Query<&LookAtButton>,
                     timeline: Res<Timeline>,
                     rig: Option<ResMut<Rig>>| {
                        if let (Ok(work), Some(mut rig)) = (works.get(click.entity), rig) {
                            let valley = timeline.valley();
                            let at = valley.site(work.kind, work.nth);
                            let focus = space::ground(valley, at).with_y(0.0);
                            rig.visit(focus, LOOK_M);
                        }
                    },
                ),
                ChildOf(line),
            ));
        }
        Block::Confirm(command) => {
            let line = commands.spawn((row(), ChildOf(list))).id();
            commands.spawn((
                page_button(Some(Icon::Strike), "Strike"),
                SendButton(*command),
                observe(press_send),
                ChildOf(line),
            ));
            spawn_cancel(commands, line);
        }
        Block::Choice {
            command,
            title,
            about,
        } => {
            commands.spawn((
                Button,
                Hovered::default(),
                SendButton(*command),
                Node {
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::axes(px(9), px(4)),
                    border_radius: BorderRadius::all(px(7)),
                    ..fixed()
                },
                BackgroundColor(theme::BUTTON),
                children![
                    label(title.as_str(), theme::BODY, theme::INK),
                    label(*about, theme::SMALL, theme::QUIET),
                ],
                observe(press_send),
                ChildOf(list),
            ));
        }
        Block::Cancel => {
            let line = commands.spawn((row(), ChildOf(list))).id();
            spawn_cancel(commands, line);
        }
        Block::More => {
            commands.spawn((
                button("Show older"),
                MoreButton,
                observe(|_: On<Activate>, mut shown: ResMut<Shown>| shown.limit += PAGE),
                ChildOf(list),
            ));
        }
    }
}

fn spawn_cancel(commands: &mut Commands, parent: Entity) {
    commands.spawn((
        page_button(None, "Not now"),
        CancelButton,
        observe(|_: On<Activate>, mut shown: ResMut<Shown>| shown.asked = None),
        ChildOf(parent),
    ));
}

/// The index is of the old land's log, and history leads into it.
fn leave(
    mut commands: Commands,
    mut shown: ResMut<Shown>,
    mut history: ResMut<History>,
    mut following: ResMut<Following>,
    list: Query<Entity, With<List>>,
) {
    *shown = Shown {
        limit: PAGE,
        ..default()
    };
    *history = History::default();
    *following = Following::default();
    for list in &list {
        commands.entity(list).despawn_related::<Children>();
    }
}

fn track(selection: Res<Selection>, mut history: ResMut<History>, mut shown: ResMut<Shown>) {
    history.note(*selection);
    if selection.is_changed() {
        shown.limit = PAGE;
        shown.asked = None;
    }
}

fn refresh(
    mut commands: Commands,
    timeline: Res<Timeline>,
    selection: Res<Selection>,
    mut shown: ResMut<Shown>,
    mut images: ResMut<Assets<Image>>,
    mut list: Query<(Entity, &mut ScrollPosition, Option<&Children>), With<List>>,
    mut title: Query<&mut Text, (With<Title>, Without<Subtitle>)>,
    mut subtitle: Query<&mut Text, (With<Subtitle>, Without<Title>)>,
) {
    let world = timeline.world();
    let key = Key {
        selection: *selection,
        hour: world.tick.div_euclid(HOUR),
        events: world.events.len(),
        limit: shown.limit,
        asked: shown.asked,
    };
    if shown.key == Some(key) {
        return;
    }
    let Ok((list, mut scroll, children)) = list.single_mut() else {
        return;
    };
    let elsewhere = shown.key.is_none_or(|k| k.selection != key.selection);
    shown.key = Some(key);
    shown.index.update(&world.events);
    if let Some(realm) = timeline.realm() {
        shown.index.update_afar(realm, world.homeland);
    }
    if elsewhere {
        scroll.y = 0.0;
    }
    let mut page = pages::page(
        world,
        timeline.realm(),
        &shown.index,
        key.selection,
        key.limit,
    );
    if let (Some(page), Some(asked)) = (&mut page, key.asked) {
        work::ask(page, world, asked);
    }
    if page == shown.page {
        return;
    }
    for child in children.into_iter().flatten() {
        commands.entity(*child).despawn();
    }
    if let Some(page) = &page {
        for mut text in &mut title {
            text.set_if_neq(Text(page.title.clone()));
        }
        for mut text in &mut subtitle {
            text.set_if_neq(Text(page.subtitle.clone()));
        }
        for block in &page.blocks {
            spawn_block(&mut commands, list, block, &mut images);
        }
    }
    shown.page = page;
}

/// Which of the fixed parts are on screen.
fn chrome(
    mut commands: Commands,
    history: Res<History>,
    shown: Res<Shown>,
    following: Res<Following>,
    mut parts: Query<
        (&mut Node, Has<Body>, Has<BackButton>, Has<FollowButton>),
        Or<(With<Body>, With<BackButton>, With<FollowButton>)>,
    >,
    follow: Query<(Entity, Has<Active>), With<FollowButton>>,
) {
    let page = shown.page.as_ref();
    for (mut node, body, back, follow) in &mut parts {
        let wanted = (body && page.is_some())
            || (back && !history.past.is_empty())
            || (follow && page.is_some_and(|p| p.follow));
        let display = if wanted { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
    for (entity, active) in &follow {
        match (following.person.is_some(), active) {
            (true, false) => {
                commands.entity(entity).insert(Active);
            }
            (false, true) => {
                commands.entity(entity).remove::<Active>();
            }
            _ => {}
        }
    }
}

fn light(mut faces: Query<(&Hovered, &mut BackgroundColor), (With<Face>, Changed<Hovered>)>) {
    for (hovered, mut fill) in &mut faces {
        let tone = if hovered.get() {
            theme::HOVER
        } else {
            Color::NONE
        };
        fill.set_if_neq(BackgroundColor(tone));
    }
}

pub struct InspectorPlugin;

impl Plugin for InspectorPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Shown {
            limit: PAGE,
            ..default()
        })
        .init_resource::<History>()
        .init_resource::<Travel>()
        .init_resource::<Following>()
        .add_systems(Leave, leave)
        .add_systems(Startup, spawn)
        // The world is only there with a window and a renderer, so that the
        // panel can be driven without either.
        .add_systems(
            Startup,
            pick::spawn_ring.run_if(resource_exists::<Assets<StandardMaterial>>),
        )
        .add_systems(
            Update,
            (pick::click.run_if(resource_exists::<ButtonInput<MouseButton>>),).in_set(Phase::Input),
        )
        .add_systems(
            Update,
            (
                (track, refresh, chrome, light).chain(),
                (pick::follow, pick::place_ring).run_if(resource_exists::<Rig>),
            )
                .in_set(Phase::Show),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::world_at;
    use kepler_sim::{EventId, PersonId};

    fn app() -> App {
        let mut app = App::new();
        app.insert_resource(Timeline::of(world_at(7, 27, [5, 1], 7, false)))
            .init_resource::<Selection>()
            .init_resource::<Assets<Image>>()
            .add_plugins(InspectorPlugin);
        app.world_mut().spawn(Slot::Left);
        app.update();
        app
    }

    fn select(app: &mut App, selection: Selection) {
        *app.world_mut().resource_mut::<Selection>() = selection;
        app.update();
    }

    fn find<C: Component>(app: &mut App, wanted: impl Fn(&C) -> bool) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &C)>()
            .iter(world)
            .find_map(|(e, c)| wanted(c).then_some(e))
            .expect("button")
    }

    fn click<C: Component>(app: &mut App, wanted: impl Fn(&C) -> bool) {
        let entity = find(app, wanted);
        app.world_mut().trigger(Activate { entity });
        app.update();
    }

    fn shown<C: Component>(app: &mut App) -> bool {
        let entity = find::<C>(app, |_| true);
        app.world().get::<Node>(entity).expect("node").display == Display::Flex
    }

    fn selection(app: &App) -> Selection {
        *app.world().resource::<Selection>()
    }

    #[test]
    fn links_walk_forward_and_back_walks_back() {
        let mut app = app();
        assert!(!shown::<Body>(&mut app));
        select(&mut app, Selection::Village);
        assert!(shown::<Body>(&mut app));
        assert!(!shown::<BackButton>(&mut app));
        assert!(!shown::<FollowButton>(&mut app));

        let person = app.world().resource::<Timeline>().world().residents[0];
        select(&mut app, Selection::Person(person));
        assert!(shown::<FollowButton>(&mut app));
        click::<Link>(&mut app, |l| matches!(l.to, Selection::Household(_)));
        let home = selection(&app);
        assert!(matches!(home, Selection::Household(_)));
        click::<Link>(&mut app, |l| matches!(l.to, Selection::Event(_)));

        click::<BackButton>(&mut app, |_| true);
        assert_eq!(selection(&app), home);
        click::<BackButton>(&mut app, |_| true);
        assert_eq!(selection(&app), Selection::Person(person));
        click::<FollowButton>(&mut app, |_| true);
        assert_eq!(app.world().resource::<Following>().person, Some(person));
        click::<BackButton>(&mut app, |_| true);
        assert_eq!(selection(&app), Selection::Village);
        assert!(!shown::<BackButton>(&mut app));

        click::<CloseButton>(&mut app, |_| true);
        assert_eq!(selection(&app), Selection::None);
        assert!(!shown::<Body>(&mut app));
    }

    fn last_command(app: &App) -> kepler_sim::Command {
        let world = app.world().resource::<Timeline>().world();
        world.commands.last().expect("a command").command
    }

    /// Through the buttons of the pages, in the world itself.
    #[test]
    fn the_pointed_powers_are_used_from_the_pages() {
        use kepler_sim::{Command, Mark};
        let mut app = app();
        let world = app.world().resource::<Timeline>().world();
        let grown = *world
            .residents
            .iter()
            .find(|p| world.person(**p).occupation != kepler_sim::people::Occupation::Child)
            .expect("a grown person");
        let home = world.person(grown).household;
        let plot = world.household(home).plot.expect("a house");
        let count = |app: &App| app.world().resource::<Timeline>().world().commands.len();
        let before = count(&app);

        select(&mut app, Selection::Person(grown));
        click::<DeedButton>(&mut app, |b| b.0 == Deed::Heal(grown));
        assert_eq!(last_command(&app), Command::Heal { person: grown });
        assert!(matches!(selection(&app), Selection::Event(_)));

        select(&mut app, Selection::Person(grown));
        click::<DeedButton>(&mut app, |b| b.0 == Deed::Whisper(grown));
        app.update();
        assert_eq!(count(&app), before + 1, "nothing is sent before the choice");
        click::<SendButton>(
            &mut app,
            |b| matches!(b.0, Command::Inspire { work, .. } if work == kepler_sim::WorkKind::Mill),
        );
        let work = kepler_sim::WorkKind::Mill;
        let person = grown;
        assert_eq!(last_command(&app), Command::Inspire { person, work });

        for (selected, at) in [
            (Selection::Household(home), Mark::Home(plot)),
            (Selection::Village, Mark::Store),
        ] {
            let before = count(&app);
            select(&mut app, selected);
            click::<DeedButton>(&mut app, |b| b.0 == Deed::Strike(at));
            app.update();
            click::<CancelButton>(&mut app, |_| true);
            app.update();
            assert_eq!(count(&app), before, "asked and not done");
            click::<DeedButton>(&mut app, |b| b.0 == Deed::Strike(at));
            app.update();
            click::<SendButton>(&mut app, |_| true);
            assert_eq!(last_command(&app), Command::Strike { at });
        }
    }

    #[test]
    fn a_refresh_keeps_the_scroll_and_a_new_selection_resets_it() {
        let mut app = app();
        let scroll = |app: &mut App| {
            let list = find::<List>(app, |_| true);
            app.world().get::<ScrollPosition>(list).expect("scroll").y
        };
        select(&mut app, Selection::Village);
        let list = find::<List>(&mut app, |_| true);
        app.world_mut()
            .get_mut::<ScrollPosition>(list)
            .expect("scroll")
            .y = 80.0;
        app.world_mut()
            .resource_mut::<Timeline>()
            .skip(kepler_sim::clock::DAY);
        app.update();
        assert_eq!(scroll(&mut app), 80.0);
        select(&mut app, Selection::Person(PersonId(0)));
        assert_eq!(scroll(&mut app), 0.0);
    }

    #[test]
    fn older_history_on_request() {
        let mut app = app();
        let world = app.world().resource::<Timeline>().world();
        let long = world
            .people
            .iter()
            .max_by_key(|p| world.events.history(p.id).len())
            .map(|p| p.id)
            .expect("people");
        assert!(world.events.history(long).len() > PAGE);
        select(&mut app, Selection::Person(long));
        let events = |app: &mut App| {
            let world = app.world_mut();
            let mut links = world.query::<&Link>();
            links
                .iter(world)
                .filter(|l| matches!(l.to, Selection::Event(EventId(_))))
                .count()
        };
        let before = events(&mut app);
        click::<MoreButton>(&mut app, |_| true);
        assert!(events(&mut app) > before);
    }
}
