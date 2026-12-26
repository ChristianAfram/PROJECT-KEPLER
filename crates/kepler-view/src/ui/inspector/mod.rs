//! The inspector: who or what is selected, with history and causes.
//!
//! Fills `Slot::Left`; hidden when `Selection::None`.
//! - A left click in the world (pointer off the UI, hardly moved) picks the
//!   nearest person, else a home or a work, else the village if among its
//!   homes, else nothing. Escape closes. See `pick`.
//! - The powers pointed at one thing are buttons on its page; a strike asks
//!   once and a whisper offers what can be built. See `work`.
//!   Escape takes the question back and leaves the page, and a question about
//!   something that is gone is dropped.
//! - Pages for a person, a household, the village and an event are built as
//!   data in `pages`. An event page shows its direct causes and direct
//!   consequences, each clickable, so one can walk the graph both ways; the long
//!   chain back to an outside force is the feed's to unfold.
//! - "Back" returns to what was selected before, "Follow" keeps the camera on a
//!   person, and a ring on the ground marks the selected person or home.
//! - A page is looked at again when the selection, the sim hour or the event
//!   log changes, and rebuilt only if it then reads differently, and not while
//!   a mouse button is held over it, so that a press keeps its button. The
//!   scroll position survives such a refresh and resets with a new selection.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button, ScrollArea, observe};
use kepler_sim::Homeland;
use kepler_sim::clock::{HOUR, Tick};

use super::faith::{self, Short};
use super::life;
use super::look::{Icon, Tip, icon, icon_button};
use super::{Active, Selection, Slot, button, chart, label, panel, theme};
use crate::bridge::{Phase, Timeline};
use crate::camera::Rig;
use crate::keys::Act;
use crate::moving::{Leave, Travel};
use crate::screen::{Bare, Leading};
use crate::space;
use pages::{Block, Index, PAGE, Page, Section, Series, Tone};
use pick::Following;
use work::Deed;

mod bonds;
mod creed;
mod lines;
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
    unfolded: [bool; 2],
}

#[derive(Resource, Default)]
struct Shown {
    index: Index,
    /// History rows asked for.
    limit: usize,
    /// The button whose question is open on the page.
    asked: Option<Deed>,
    /// Which sections that start shut have been opened, by `Section`.
    unfolded: [bool; 2],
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
    let body = commands
        .spawn((Body, Hovered::default(), panel(), ChildOf(slot)))
        .id();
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
    rig: Option<ResMut<Rig>>,
    mut shown: ResMut<Shown>,
    mut timeline: ResMut<Timeline>,
    mut selection: ResMut<Selection>,
) {
    let Ok(&DeedButton(deed)) = deeds.get(click.entity) else {
        return;
    };
    if let Deed::Look(kind, nth) = deed {
        if let Some(mut rig) = rig {
            let valley = timeline.valley();
            let focus = space::ground(valley, valley.site(kind, nth)).with_y(0.0);
            rig.visit(focus, LOOK_M);
        }
        return;
    }
    match deed.command() {
        Some(_) if faith::gone(timeline.world()) => {}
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
    if !faith::gone(timeline.world()) {
        *selection = Selection::Event(timeline.command(command));
    }
}

fn deed_icon(deed: Deed) -> Option<Icon> {
    match deed {
        Deed::Strike(_) => Some(Icon::Strike),
        Deed::Heal(_) => Some(Icon::Heal),
        Deed::Whisper(_) => Some(Icon::Idea),
        Deed::Look(..) | Deed::Live(_) => None,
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
        Block::Bond {
            what,
            name,
            person,
            why,
            event,
        } => {
            let entry = commands.spawn((column(0.0), ChildOf(list))).id();
            let to = Selection::Person(*person);
            spawn_link(commands, entry, Some(what), name, None, to);
            let to = Selection::Event(*event);
            spawn_link(commands, entry, None, why, None, to);
        }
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
        Block::FaithChart {
            trust,
            fear,
            caption,
        } => {
            commands.spawn((
                label(caption.as_str(), theme::SMALL, theme::QUIET),
                fixed(),
                ChildOf(list),
            ));
            // Nothing to see, only to hold the scale at the whole.
            let lines = [
                chart::Series {
                    values: &[1000.0, 1000.0],
                    color: Color::NONE,
                },
                chart::Series {
                    values: trust,
                    color: theme::GOOD,
                },
                chart::Series {
                    values: fear,
                    color: theme::BAD,
                },
            ];
            commands
                .spawn((chart::line_chart(images, CHART, &lines), ChildOf(list)))
                .entry::<Node>()
                .and_modify(|mut node| node.flex_shrink = 0.0);
        }
        Block::Deeds(deeds) => {
            let line = commands.spawn((row(), ChildOf(list))).id();
            for &deed in deeds {
                commands.spawn((
                    page_button(deed_icon(deed), deed.words()),
                    Tip(deed.tip(), None),
                    DeedButton(deed),
                    observe(press_deed),
                    ChildOf(line),
                ));
            }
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
        Block::Begin(command) => {
            let line = commands.spawn((row(), ChildOf(list))).id();
            commands.spawn((
                page_button(None, "Start"),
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
        Block::FoldEnd => {}
        Block::Fold(section, title) => {
            let section: Section = *section;
            commands.spawn((
                button(title.as_str()),
                observe(move |_: On<Activate>, mut shown: ResMut<Shown>| {
                    let open = &mut shown.unfolded[section as usize];
                    *open = !*open;
                }),
                ChildOf(list),
            ));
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

/// Powers there is too little favour for stand pale; pressed, they explain
/// themselves.
fn price_buttons(
    mut commands: Commands,
    timeline: Res<Timeline>,
    deeds: Query<(Entity, Option<&DeedButton>, Option<&SendButton>, Has<Short>)>,
) {
    let world = timeline.world();
    for (entity, deed, send, was) in &deeds {
        let command = deed.and_then(|d| d.0.priced_as());
        let Some(command) = command.or(send.map(|s| s.0)) else {
            continue;
        };
        let short = faith::short(world, &command).is_some();
        if short && !was {
            commands.entity(entity).insert(Short);
        } else if !short && was {
            commands.entity(entity).remove::<Short>();
        }
    }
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

/// Whoever lives a life follows nobody and has asked for nothing.
fn leave_alone(
    life: Option<Res<life::Life>>,
    mut following: ResMut<Following>,
    mut shown: ResMut<Shown>,
) {
    if life.is_some_and(|l| l.on()) && (following.person.is_some() || shown.asked.is_some()) {
        *following = Following::default();
        shown.asked = None;
    }
}

/// Escape takes back an open question before it closes anything.
fn take_back(
    input: Option<ResMut<ButtonInput<KeyCode>>>,
    bare: Option<Res<Bare>>,
    mut shown: ResMut<Shown>,
) {
    let Some(mut input) = input else { return };
    // With the panels put away the question is out of sight.
    if shown.asked.is_some() && !bare.is_some_and(|b| b.0) && input.just_pressed(KeyCode::Escape) {
        shown.asked = None;
        input.clear_just_pressed(KeyCode::Escape);
    }
}

/// Drop what a shut section holds, and say which are open.
fn fold(blocks: &mut Vec<Block>, unfolded: [bool; 2]) {
    let mut shut = false;
    blocks.retain_mut(|block| match block {
        Block::Fold(section, title) => {
            let open = unfolded[*section as usize];
            shut = !open;
            *title = format!("{title}  {}", if open { "(hide)" } else { "(show)" });
            true
        }
        Block::FoldEnd => {
            shut = false;
            false
        }
        _ => !shut,
    });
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
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    body: Query<&Hovered, With<Body>>,
) {
    let held =
        mouse.is_some_and(|m| m.get_pressed().next().is_some()) && body.iter().any(Hovered::get);
    if held && shown.key.is_some_and(|k| k.selection == *selection) {
        return;
    }
    let world = timeline.world();
    let key = Key {
        selection: *selection,
        hour: world.tick.div_euclid(HOUR),
        events: world.events.len(),
        limit: shown.limit,
        asked: shown.asked,
        unfolded: shown.unfolded,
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
    if let Some(asked) = key.asked {
        let offered = |b: &Block| matches!(b, Block::Deeds(d) if d.contains(&asked));
        match &mut page {
            Some(page) if page.blocks.iter().any(offered) => work::ask(page, world, asked),
            // What it asked about is gone, and the question with it.
            _ => shown.asked = None,
        }
    }
    if let Some(page) = &mut page {
        fold(&mut page.blocks, shown.unfolded);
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
            (pick::spawn_ring, lines::prepare).run_if(resource_exists::<Assets<StandardMaterial>>),
        )
        .add_systems(
            Update,
            (pick::click
                .run_if(resource_exists::<ButtonInput<MouseButton>>)
                .run_if(life::as_god),)
                .in_set(Phase::Input),
        )
        .add_systems(Update, take_back.in_set(Phase::Input).before(Leading))
        .add_systems(Update, leave_alone.in_set(Phase::Show))
        .add_systems(
            Update,
            (
                (track, refresh, chrome, light, price_buttons).chain(),
                (pick::follow, pick::place_ring).run_if(resource_exists::<Rig>),
                lines::draw.run_if(resource_exists::<lines::Looks>),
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
        // Whatever this village has not built yet.
        let works = &app.world().resource::<Timeline>().world().works;
        let wanted = work::buildable(works)[0];
        click::<SendButton>(
            &mut app,
            |b| matches!(b.0, Command::Inspire { work, .. } if work == wanted),
        );
        let work = wanted;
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
    fn a_shut_section_opens_on_request() {
        let mut blocks = vec![
            Block::Fold(Section::Family, "Family".into()),
            Block::Note("a child".into()),
            Block::FoldEnd,
            Block::Note("after".into()),
        ];
        let mut open = blocks.clone();
        fold(&mut blocks, [false, false]);
        fold(&mut open, [true, false]);
        assert_eq!(blocks.len(), 2);
        assert_eq!(open.len(), 3);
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

    /// A grown person's household and its house.
    fn a_house(app: &App) -> (kepler_sim::HouseholdId, u32) {
        let world = app.world().resource::<Timeline>().world();
        let found = world
            .resident_households()
            .find_map(|h| Some((h.id, h.plot?)));
        found.expect("a house")
    }

    fn asks(app: &mut App) -> bool {
        let world = app.world_mut();
        let mut sends = world.query::<&SendButton>();
        sends.iter(world).next().is_some()
    }

    #[test]
    fn a_question_about_what_is_gone_does_not_come_back() {
        use kepler_sim::{Command, Mark};
        let mut app = app();
        let houses: Vec<_> = {
            let world = app.world().resource::<Timeline>().world();
            let lived = world.resident_households();
            lived.filter_map(|h| Some((h.id, h.plot?))).collect()
        };
        let burnt = |app: &App, plot| {
            let world = app.world().resource::<Timeline>().world();
            world.works.is_burnt(plot)
        };
        // Ask about one house after another until the lightning takes it.
        let plot = houses
            .into_iter()
            .find_map(|(home, plot)| {
                select(&mut app, Selection::Household(home));
                let at = Mark::Home(plot);
                click::<DeedButton>(&mut app, |b| b.0 == Deed::Strike(at));
                app.update();
                assert!(asks(&mut app));
                let mut timeline = app.world_mut().resource_mut::<Timeline>();
                timeline.command(Command::Strike { at });
                app.update();
                burnt(&app, plot).then_some(plot)
            })
            .expect("a house that burns");
        assert!(!asks(&mut app));
        for _ in 0..100 {
            if !burnt(&app, plot) {
                break;
            }
            app.world_mut()
                .resource_mut::<Timeline>()
                .skip(30 * kepler_sim::clock::DAY);
            app.update();
        }
        assert!(!burnt(&app, plot), "never rebuilt");
        app.update();
        assert!(!asks(&mut app), "the question came back");
    }

    #[test]
    fn escape_takes_back_a_question_and_then_closes_the_page() {
        use crate::screen::{Screen, ScreenPlugin};
        let mut app = app();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Time<Real>>()
            .init_resource::<crate::keys::Keys>()
            .insert_resource(Screen::Playing)
            .add_plugins(ScreenPlugin);
        let (home, plot) = a_house(&app);
        select(&mut app, Selection::Household(home));
        let at = kepler_sim::Mark::Home(plot);
        click::<DeedButton>(&mut app, |b| b.0 == Deed::Strike(at));
        app.update();
        assert!(asks(&mut app));
        let escape = |app: &mut App| {
            let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.reset_all();
            input.press(KeyCode::Escape);
            app.update();
        };
        escape(&mut app);
        assert!(!asks(&mut app));
        assert_eq!(selection(&app), Selection::Household(home));
        escape(&mut app);
        assert_eq!(selection(&app), Selection::None);
    }

    #[test]
    fn a_page_keeps_its_buttons_while_one_is_held() {
        let mut app = app();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<crate::ui::PointerOnUi>();
        select(&mut app, Selection::Village);
        let body = find::<Body>(&mut app, |_| true);
        app.world_mut().entity_mut(body).insert(Hovered(true));
        let button = find::<DeedButton>(&mut app, |_| true);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        // A day on, the village reads differently.
        app.world_mut()
            .resource_mut::<Timeline>()
            .skip(30 * kepler_sim::clock::DAY);
        app.update();
        assert!(
            app.world().get_entity(button).is_ok(),
            "taken from the hand"
        );
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
        app.update();
        assert!(
            app.world().get_entity(button).is_err(),
            "never brought up to date"
        );
    }
}
