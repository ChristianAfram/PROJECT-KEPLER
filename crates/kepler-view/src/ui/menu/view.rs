//! Building the pages, and the pieces they are made of.

use bevy::input_focus::tab_navigation::{TabGroup, TabIndex};
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::{EditableText, EditableTextFilter, TextCursorStyle};
use bevy::ui_widgets::{Button, ScrollArea, TextInput};
use bevy::window::{CursorMoved, PrimaryWindow};

use crate::bridge::worlds::{Failure, Here, Worlds};
use crate::keys::Keys;
use crate::screen::Screen;
use crate::settings::{self as wishes, Settings};
use crate::ui::look::{Appear, OwnPaint, capitals, eased, shade, towards};
use crate::ui::{Active, SlotRoot, label, theme};

use super::{Do, Field, Menu, Page, bindings, help, settings, title, worlds};

/// Above the panels, below the dark panel of a move.
const MENU_LAYER: i32 = 50;
const FAILURE_LAYER: i32 = 60;
const NOTICE_LAYER: i32 = 61;
/// Widest a page gets, logical pixels.
const PAGE_WIDTH: f32 = 680.0;

/// Everything built here, to throw away before building again.
#[derive(Component)]
pub(super) struct MenuRoot;

/// A line that says that the body of the page goes on, shown while it does.
#[derive(Component)]
pub(super) struct MoreBelow(Entity);

pub(super) fn more_below(
    bodies: Query<(&ComputedNode, &ScrollPosition)>,
    mut lines: Query<(&MoreBelow, &mut Visibility)>,
) {
    for (line, mut visibility) in &mut lines {
        let goes_on = bodies.get(line.0).is_ok_and(|(node, at)| {
            let hidden = node.content_size().y - node.size().y;
            hidden * node.inverse_scale_factor() - at.y > 1.0
        });
        visibility.set_if_neq(if goes_on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// The panels give way to a menu, so that nothing shows through it.
pub(super) fn hide_panels(screen: Res<Screen>, mut panels: Query<&mut Visibility, With<SlotRoot>>) {
    let wanted = if *screen == Screen::Playing {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut visibility in &mut panels {
        visibility.set_if_neq(wanted);
    }
}

/// What the built pages showed.
#[derive(Clone, PartialEq, Default)]
pub(super) struct Shown {
    page: Option<Page>,
    edits: u32,
    failure: Option<Failure>,
    notice: Option<String>,
    settings: Option<Settings>,
    /// The largest interface the window has room for.
    most: u8,
    keys: Option<Keys>,
    kept: bool,
    /// Whole minutes since the played world was saved.
    saved_min: Option<u64>,
}

/// The largest interface the window has room for, in percent.
pub(super) fn most(world: &World) -> u8 {
    world
        .iter_entities()
        .find(|e| e.contains::<PrimaryWindow>())
        .and_then(|e| Some(wishes::most(e.get::<Window>()?.size())))
        .unwrap_or(wishes::SCALES.1)
}

fn now_shown(world: &World) -> Shown {
    let menu = world.resource::<Menu>();
    let screen = *world.resource::<Screen>();
    let failure = world
        .get_resource::<Worlds>()
        .and_then(|w| w.failure.clone());
    let here = world.get_resource::<Here>();
    let elapsed = world
        .get_resource::<Time<Real>>()
        .map_or(0.0, |t| t.elapsed_secs_f64());
    let saved_min = menu
        .saved
        .as_ref()
        .filter(|(name, _)| here.is_some_and(|h| h.name == *name))
        .map(|(_, at)| ((elapsed - at) / 60.0) as u64);
    Shown {
        // A failure stands alone; the page comes back when it is closed.
        page: menu.page(screen).filter(|_| failure.is_none()),
        edits: menu.edits,
        failure,
        notice: menu.notice.as_ref().map(|(words, _)| words.clone()),
        settings: Some(world.resource::<Settings>().clone()),
        most: most(world),
        keys: Some(world.resource::<Keys>().clone()),
        kept: here.is_some_and(Here::is_kept),
        saved_min,
    }
}

pub(super) fn redraw(world: &mut World, mut last: Local<Shown>) {
    let now = now_shown(world);
    // While playing, a change of the settings is no reason to build nothing.
    let nothing = |s: &Shown| s.page.is_none() && s.failure.is_none() && s.notice.is_none();
    if *last == now || (nothing(&now) && nothing(&last)) {
        *last = now;
        return;
    }
    let same_page = last.page == now.page && last.failure == now.failure;
    let had = world
        .resource::<InputFocus>()
        .get()
        .and_then(|e| focus_of(world, e));
    let scrolled = scroll_at(world);

    let mut roots = world.query_filtered::<Entity, With<MenuRoot>>();
    let roots: Vec<_> = roots.iter(world).collect();
    for root in roots {
        world.entity_mut(root).despawn();
    }

    if let Some(page) = now.page {
        build(world, page, now.saved_min);
    }
    if let Some(failure) = &now.failure {
        failure_panel(world, failure);
    }
    if let Some(words) = &now.notice {
        notice(world, words);
    }

    if !same_page {
        come_in(world);
    }
    if same_page && let Some(at) = scrolled {
        let mut areas = world.query_filtered::<&mut ScrollPosition, With<ScrollArea>>();
        for mut position in areas.iter_mut(world) {
            position.0 = at;
        }
    }
    let wanted = world.resource_mut::<Menu>().focus.take();
    let wanted = wanted.map(Marked::Button).or(had.filter(|_| same_page));
    let waiting = world.resource::<Menu>().waiting.is_some();
    if (now.page.is_some() || now.failure.is_some()) && !waiting {
        put_focus(world, wanted, now.failure.is_some());
    }
    *last = now;
}

/// What the focus stood on, to find it again on the page built anew.
#[derive(Clone, Copy, PartialEq)]
enum Marked {
    Button(Do),
    Line(Field),
}

fn focus_of(world: &World, entity: Entity) -> Option<Marked> {
    let entity = world.get_entity(entity).ok()?;
    let button = entity.get::<Do>().copied().map(Marked::Button);
    button.or_else(|| entity.get::<Field>().copied().map(Marked::Line))
}

fn scroll_at(world: &mut World) -> Option<Vec2> {
    let mut areas = world.query_filtered::<&ScrollPosition, With<ScrollArea>>();
    areas.iter(world).next().map(|p| p.0)
}

/// Stand on the wanted button, or else on the first thing of the page on top.
fn put_focus(world: &mut World, wanted: Option<Marked>, failed: bool) {
    let mut roots = world.query_filtered::<(Entity, &GlobalZIndex), With<MenuRoot>>();
    let top = if failed { FAILURE_LAYER } else { MENU_LAYER };
    let Some(root) = roots.iter(world).find(|(_, z)| z.0 == top).map(|r| r.0) else {
        return;
    };
    let mut open = vec![root];
    let mut first = None;
    let mut found = None;
    while let Some(entity) = open.pop() {
        if world.get::<TabIndex>(entity).is_some() {
            first.get_or_insert(entity);
            if wanted.is_some() && focus_of(world, entity) == wanted {
                found = Some(entity);
                break;
            }
        }
        if let Some(children) = world.get::<Children>(entity) {
            open.extend(children.iter().rev());
        }
    }
    if let Some(entity) = found.or(first) {
        world
            .resource_mut::<InputFocus>()
            .set(entity, FocusCause::Navigated);
    }
}

/// A choice of the title or the pause menu: words alone, no box about them. The
/// bar before it and the brighter tone say that it is the one.
#[derive(Component)]
pub(super) struct Entry;

const ENTRY: f32 = 20.0;
/// How far an entry steps out when it is the one, and its room for the bar.
const ENTRY_STEP: f32 = 10.0;
/// One after the other they come in, seconds.
const ENTRY_WAIT_S: f32 = 0.035;

pub(super) fn entry(world: &mut World, parent: Entity, what: Do, words: impl Into<String>) {
    let bar = (
        Node {
            width: px(2),
            height: px(20),
            ..default()
        },
        BackgroundColor(theme::ACTIVE.with_alpha(0.0)),
        Pickable::IGNORE,
    );
    let words = (label(words, ENTRY, theme::SOFT), Pickable::IGNORE);
    add(
        world,
        parent,
        (
            what,
            Entry,
            OwnPaint,
            Button,
            Hovered::default(),
            TabIndex(0),
            Node {
                align_items: AlignItems::Center,
                align_self: AlignSelf::FlexStart,
                column_gap: px(ENTRY_STEP),
                padding: UiRect::new(px(0), px(24), px(7), px(7)),
                margin: UiRect::left(px(-ENTRY_STEP - 2.0)),
                flex_shrink: 0.0,
                ..default()
            },
            children![bar, words],
        ),
    );
}

/// The keys go where the pointer goes, so that only one entry is ever lit. A
/// pointer that lies still is no choice, whatever is built beneath it.
pub(super) fn follow_pointer(
    mut moves: MessageReader<CursorMoved>,
    entries: Query<(Entity, &Hovered), With<Entry>>,
    mut focus: ResMut<InputFocus>,
) {
    if moves.read().count() == 0 {
        return;
    }
    for (entity, hovered) in &entries {
        if hovered.get() && focus.get() != Some(entity) {
            focus.set(entity, FocusCause::Pressed);
        }
    }
}

pub(super) fn light_entries(
    focus: Res<InputFocus>,
    time: Option<Res<Time<Real>>>,
    settings: Res<Settings>,
    mut entries: Query<(Entity, &Children, &mut Node), With<Entry>>,
    mut bars: Query<&mut BackgroundColor>,
    mut words: Query<&mut TextColor>,
) {
    let share = eased(time.as_deref(), Some(&settings));
    for (entity, children, mut node) in &mut entries {
        let lit = focus.get() == Some(entity);
        if let Some(mut bar) = children.first().and_then(|b| bars.get_mut(*b).ok()) {
            let goal = theme::ACTIVE.with_alpha(if lit { 1.0 } else { 0.0 });
            let tone = towards(bar.0, goal, share);
            bar.set_if_neq(BackgroundColor(tone));
        }
        for child in children {
            if let Ok(mut text) = words.get_mut(*child) {
                let goal = if lit { theme::INK } else { theme::SOFT };
                let tone = towards(text.0, goal, share);
                text.set_if_neq(TextColor(tone));
            }
        }
        let goal = if lit { ENTRY_STEP } else { 0.0 };
        let Val::Px(now) = node.padding.left else {
            continue;
        };
        let next = now + (goal - now) * share;
        let next = if (next - goal).abs() < 0.3 {
            goal
        } else {
            next
        };
        if next != now {
            node.padding.left = px(next);
        }
    }
}

/// What is new comes in softly; the same page built anew just stands there.
fn come_in(world: &mut World) {
    let mut roots = world.query_filtered::<&Children, With<MenuRoot>>();
    let frames: Vec<Entity> = roots.iter(world).flatten().copied().collect();
    let mut entries = world.query_filtered::<&ChildOf, With<Entry>>();
    let column = entries.iter(world).next().map(ChildOf::parent);
    let lines = column
        .and_then(|c| world.get::<Children>(c))
        .map(|c| c.to_vec());
    let Some(lines) = lines else {
        for frame in frames {
            world.entity_mut(frame).insert(Appear::from(0.0, 12.0));
        }
        return;
    };
    for (at, line) in lines.into_iter().enumerate() {
        let late = at as f32 * ENTRY_WAIT_S;
        world
            .entity_mut(line)
            .insert(Appear::from(-14.0, 0.0).after(late));
    }
}

/// Over a group of lines.
pub(super) fn heading(world: &mut World, parent: Entity, words: &str) {
    let line = add(world, parent, capitals(words, theme::SMALL, theme::ACTIVE));
    world.entity_mut(line).insert(Node {
        margin: UiRect::top(px(8)),
        ..default()
    });
}

/// The ring about what the keys would press.
pub(super) fn outline(
    focus: Res<InputFocus>,
    mut rings: Query<(Entity, &mut Outline), With<TabIndex>>,
) {
    for (entity, mut ring) in &mut rings {
        let color = if focus.get() == Some(entity) {
            theme::ACTIVE
        } else {
            Color::NONE
        };
        if ring.color != color {
            ring.color = color;
        }
    }
}

pub(super) fn add(world: &mut World, parent: Entity, bundle: impl Bundle) -> Entity {
    world.spawn((bundle, ChildOf(parent))).id()
}

pub(super) fn text(
    world: &mut World,
    parent: Entity,
    words: impl Into<String>,
    size: f32,
    color: Color,
) -> Entity {
    add(world, parent, label(words, size, color))
}

pub(super) fn column(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(gap),
        ..default()
    }
}

pub(super) fn row(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Row,
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        column_gap: px(gap),
        row_gap: px(gap),
        ..default()
    }
}

fn ring() -> Outline {
    Outline::new(px(2), px(1), Color::NONE)
}

/// A button that does `what`.
pub(super) fn button(
    world: &mut World,
    parent: Entity,
    what: Do,
    words: impl Into<String>,
) -> Entity {
    sized_button(world, parent, what, words, theme::BODY, Val::Auto)
}

pub(super) fn sized_button(
    world: &mut World,
    parent: Entity,
    what: Do,
    words: impl Into<String>,
    size: f32,
    width: Val,
) -> Entity {
    let node = Node {
        width,
        flex_shrink: 0.0,
        padding: UiRect::axes(px(13), px(6)),
        border_radius: BorderRadius::all(px(7)),
        justify_content: JustifyContent::Center,
        ..default()
    };
    add(
        world,
        parent,
        (
            what,
            Button,
            Hovered::default(),
            TabIndex(0),
            ring(),
            node,
            BackgroundColor(theme::BUTTON),
            children![label(words, size, theme::INK)],
        ),
    )
}

/// One among several, marked if it is the chosen one.
pub(super) fn choice(
    world: &mut World,
    parent: Entity,
    what: Do,
    words: impl Into<String>,
    chosen: bool,
) -> Entity {
    let entity = button(world, parent, what, words);
    if chosen {
        world.entity_mut(entity).insert(Active);
    }
    entity
}

/// A line to type into.
pub(super) fn input(
    world: &mut World,
    parent: Entity,
    field: Field,
    value: &str,
    longest: usize,
) -> Entity {
    let mut typed = EditableText::new(value);
    typed.max_characters = Some(longest);
    let entity = add(
        world,
        parent,
        (
            field,
            TextInput,
            typed,
            TextFont {
                font_size: FontSize::Px(theme::TITLE),
                ..default()
            },
            TextColor(theme::INK),
            TextCursorStyle {
                color: theme::ACTIVE,
                selection_color: theme::PRESS,
                ..default()
            },
            TabIndex(0),
            ring(),
            Node {
                width: px(320),
                max_width: percent(100),
                padding: UiRect::axes(px(10), px(6)),
                border_radius: BorderRadius::all(px(7)),
                ..default()
            },
            BackgroundColor(theme::BUTTON),
        ),
    );
    if field == Field::Seed {
        world
            .entity_mut(entity)
            .insert(EditableTextFilter::new(|c| c.is_ascii_digit()));
    }
    entity
}

/// The whole screen, darkened from the left so that text reads over the world.
pub(super) fn backdrop(world: &mut World, layer: i32, shade: f32) -> Entity {
    let dark = |alpha: f32| Color::srgba(0.02, 0.025, 0.035, alpha);
    world
        .spawn((
            MenuRoot,
            // Not modal, so that Tab finds its way back after a click beside
            // the buttons. Only one page is ever up.
            TabGroup::new(0),
            GlobalZIndex(layer),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            BackgroundColor(dark(shade)),
            BackgroundGradient::from(LinearGradient::to_right(vec![
                ColorStop::new(dark(0.9), percent(0)),
                ColorStop::new(dark(0.72), percent(30)),
                ColorStop::new(dark(0.0), percent(70)),
            ])),
        ))
        .id()
}

/// A part of a page that scrolls when it does not fit.
pub(super) fn scroll(gap: f32) -> impl Bundle {
    (
        ScrollArea,
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(gap),
            overflow: Overflow::scroll_y(),
            min_height: px(0),
            flex_shrink: 1.0,
            // Room for the ring about the focus.
            padding: UiRect::all(px(4)),
            ..default()
        },
    )
}

/// A page with a heading, a body that scrolls and a row of buttons below.
/// Returns the body and the row, which starts with "Back".
pub(super) fn page(world: &mut World, heading: &str) -> (Entity, Entity) {
    let root = backdrop(world, MENU_LAYER, 0.35);
    world.entity_mut(root).insert(Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        align_items: AlignItems::Center,
        padding: UiRect::axes(percent(3), percent(2)),
        ..default()
    });
    let frame = add(
        world,
        root,
        (
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(12),
                width: px(PAGE_WIDTH),
                max_width: percent(100),
                max_height: percent(100),
                padding: UiRect::axes(px(26), px(22)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(14)),
                ..default()
            },
            BackgroundColor(theme::PANEL.with_alpha(0.965)),
            BorderColor::all(theme::EDGE),
            shade(),
        ),
    );
    add(world, frame, capitals(heading, 26.0, theme::INK));
    let body = add(world, frame, scroll(10.0));
    let more = text(
        world,
        frame,
        "There is more below.",
        theme::SMALL,
        theme::QUIET,
    );
    world.entity_mut(more).insert(MoreBelow(body));
    let foot = add(world, frame, row(10.0));
    world.entity_mut(foot).insert(Node {
        flex_shrink: 0.0,
        ..row(10.0)
    });
    button(world, foot, Do::Back, "Back");
    (body, foot)
}

fn build(world: &mut World, page: Page, saved_min: Option<u64>) {
    match page {
        Page::Title => title::title(world),
        Page::Pause => title::pause(world, saved_min),
        Page::NewWorld => worlds::new_world(world),
        Page::Worlds => worlds::list(world),
        Page::Copy => worlds::copy(world),
        Page::Settings => settings::page(world),
        Page::Keys => bindings::page(world),
        Page::Help => help::page(world),
    }
}

fn failure_panel(world: &mut World, failure: &Failure) {
    let root = backdrop(world, FAILURE_LAYER, 0.55);
    world.entity_mut(root).insert(Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    });
    let frame = add(
        world,
        root,
        (
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(12),
                width: px(480),
                max_width: percent(94),
                max_height: percent(94),
                padding: UiRect::all(px(18)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(14)),
                ..default()
            },
            BackgroundColor(theme::PANEL.with_alpha(1.0)),
            BorderColor::all(theme::BAD),
        ),
    );
    text(world, frame, "That did not work", 20.0, theme::BAD);
    let body = add(world, frame, scroll(8.0));
    text(world, body, &failure.words, theme::BODY, theme::INK);
    let foot = add(world, frame, row(10.0));
    if failure.backup_of.is_some() {
        button(world, foot, Do::OpenBackup, "Open the save before");
    }
    button(world, foot, Do::Dismiss, "Close");
}

fn notice(world: &mut World, words: &str) {
    let root = world
        .spawn((
            MenuRoot,
            GlobalZIndex(NOTICE_LAYER),
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                top: percent(12),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .id();
    let frame = add(
        world,
        root,
        (
            Pickable::IGNORE,
            Node {
                padding: UiRect::axes(px(18), px(8)),
                border_radius: BorderRadius::all(px(12)),
                ..default()
            },
            BackgroundColor(theme::PANEL),
            shade(),
        ),
    );
    let line = text(world, frame, words, theme::TITLE, theme::INK);
    world.entity_mut(line).insert(Pickable::IGNORE);
}
