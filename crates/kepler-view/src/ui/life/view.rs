//! The screens of a life, built from [`super::page::Page`]: a thin strip, the
//! names of those beside, what is open with one of them, and a quiet page for the
//! end. Thrown away and built again whenever the data differ.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button, observe};

use super::page::{self, Page, Panel, Sheet, Strip};
use super::{Do, Life};
use crate::bridge::Timeline;
use crate::camera::MainCamera;
use crate::crowd::{Gathering, PersonMark};
use crate::figures::Clip;
use crate::keys::{Act, Keys, key_name};
use crate::screen::{Bare as Away, Screen};
use crate::ui::look::{Appear, Bare, Icon, Tip, capitals, icon_button, on_picture, shade, thread};
use crate::ui::{Active, Afloat, label, theme};

const PANEL_WIDTH: f32 = 372.0;
const SHEET_WIDTH: f32 = 720.0;
/// Above the god's hidden panels, below the menus.
const LAYER: i32 = 20;
/// Names that fit on one line.
const MOST_IN_A_LINE: usize = 10;
/// Above the head of whom the name is for, metres at true size.
pub(super) const HEAD_M: f32 = 1.72;
/// The same of somebody sitting on a stool.
pub(super) const SEATED_M: f32 = 1.3;

/// Everything built here.
#[derive(Component)]
pub(crate) struct LifeRoot;

/// The name over somebody's head.
#[derive(Component)]
pub(super) struct Tag(kepler_sim::PersonId);

fn press(what: Do) -> impl Bundle {
    (
        what,
        observe(
            |on: On<Activate>, buttons: Query<&Do>, mut life: ResMut<Life>| {
                if let Ok(what) = buttons.get(on.entity) {
                    life.wanted.push(*what);
                }
            },
        ),
    )
}

fn face(padding: UiRect) -> impl Bundle {
    (
        Button,
        Hovered::default(),
        Node {
            padding,
            border_radius: BorderRadius::all(px(8)),
            align_items: AlignItems::Center,
            column_gap: px(14),
            ..default()
        },
        BackgroundColor(theme::BUTTON),
    )
}

fn marked(commands: &mut Commands, entity: Entity, is: bool) {
    if is {
        commands.entity(entity).insert(Active);
    }
}

/// A button of words, with the key that does the same beside them.
fn word_button(
    commands: &mut Commands,
    parent: Entity,
    words: &str,
    key: Option<&str>,
    what: Do,
) -> Entity {
    let button = commands
        .spawn((
            face(UiRect::axes(px(12), px(5))),
            press(what),
            ChildOf(parent),
        ))
        .id();
    commands.spawn((label(words, theme::BODY, theme::INK), ChildOf(button)));
    if let Some(key) = key {
        commands.spawn((label(key, theme::SMALL, theme::QUIET), ChildOf(button)));
    }
    button
}

fn row(gap: f32) -> Node {
    Node {
        column_gap: px(gap),
        row_gap: px(gap / 2.0),
        align_items: AlignItems::Center,
        ..default()
    }
}

fn column(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(gap),
        ..default()
    }
}

fn frame(width: Val) -> impl Bundle {
    (
        Node {
            width,
            flex_direction: FlexDirection::Column,
            row_gap: px(8),
            padding: UiRect::all(px(16)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(14)),
            ..default()
        },
        BackgroundColor(theme::PANEL),
        BorderColor::all(theme::EDGE),
        shade(),
        Afloat,
        Hovered::default(),
    )
}

fn keys_of(keys: Option<&Keys>, act: Act) -> &'static str {
    key_name(keys.map_or(act.usual(), |k| k.of(act)))
}

fn spawn_strip(commands: &mut Commands, root: Entity, strip: &Strip, keys: Option<&Keys>) {
    let dark = |alpha: f32| Color::srgba(0.015, 0.018, 0.024, alpha);
    let shade = LinearGradient::to_bottom(vec![
        ColorStop::new(dark(0.86), percent(0)),
        ColorStop::new(dark(0.6), percent(55)),
        ColorStop::new(dark(0.0), percent(100)),
    ]);
    let bar = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: px(0),
                left: px(0),
                right: px(0),
                height: px(84),
                padding: UiRect::axes(px(22), px(14)),
                align_items: AlignItems::FlexStart,
                column_gap: px(18),
                ..default()
            },
            BackgroundGradient::from(shade),
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    let line = |commands: &mut Commands, words: &str, size: f32, color: Color| {
        commands.spawn((
            label(words, size, color),
            TextLayout::no_wrap(),
            on_picture(),
            ChildOf(bar),
        ));
    };
    line(commands, &strip.name, 20.0, theme::INK);
    line(commands, &strip.about, theme::BODY, theme::SOFT);
    line(commands, &strip.when, theme::BODY, theme::SOFT);
    commands.spawn((
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(bar),
    ));
    if let Some(tonight) = &strip.tonight {
        line(commands, tonight, theme::BODY, theme::ACTIVE);
    }
    if let Some(larder) = &strip.larder {
        line(commands, larder, theme::BODY, theme::SOFT);
    }
    let buttons = commands
        .spawn((
            Node {
                margin: UiRect::top(px(-4)),
                ..row(4.0)
            },
            Afloat,
            Hovered::default(),
            ChildOf(bar),
        ))
        .id();
    if strip.may_pass {
        let key = keys_of(keys, Act::Pause);
        word_button(
            commands,
            buttons,
            "Let the season pass",
            Some(key),
            Do::Pass,
        );
    }
    let key = keys_of(keys, Act::LeaveLife);
    word_button(
        commands,
        buttons,
        "Leave this life",
        Some(key),
        Do::AskLeave,
    );
    commands.spawn((
        icon_button(Icon::Menu, 18.0),
        Tip("Menu   Esc", None),
        press(Do::Menu),
        ChildOf(buttons),
    ));
}

fn spawn_people(commands: &mut Commands, root: Entity, page: &Page) {
    if page.people.is_empty() {
        return;
    }
    let holder = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: px(18),
                left: px(0),
                right: px(0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    // One line of names, which wraps where there are many.
    let line = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                // Only a crowd needs a second line.
                flex_wrap: if page.people.len() > MOST_IN_A_LINE {
                    FlexWrap::Wrap
                } else {
                    FlexWrap::NoWrap
                },
                justify_content: JustifyContent::Center,
                max_width: percent(78),
                padding: UiRect::axes(px(8), px(6)),
                column_gap: px(2),
                row_gap: px(2),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(14)),
                ..default()
            },
            BackgroundColor(theme::PANEL),
            BorderColor::all(theme::EDGE),
            shade(),
            Afloat,
            Hovered::default(),
            ChildOf(holder),
        ))
        .id();
    for (at, (person, name)) in page.people.iter().enumerate() {
        let button = commands
            .spawn((
                face(UiRect::axes(px(11), px(5))),
                Bare,
                press(Do::Person(*person)),
                ChildOf(line),
                children![label(name.as_str(), theme::BODY, theme::INK)],
            ))
            .id();
        marked(commands, button, at == page.cursor);
    }
}

fn spawn_panel(commands: &mut Commands, root: Entity, panel: &Panel, chosen: usize) {
    let holder = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: px(96),
                right: px(18),
                ..default()
            },
            Appear::from(12.0, 0.0),
            ChildOf(root),
        ))
        .id();
    let body = commands
        .spawn((frame(px(PANEL_WIDTH)), ChildOf(holder)))
        .id();
    let head = commands.spawn((row(8.0), ChildOf(body))).id();
    commands.spawn((
        label(panel.name.as_str(), theme::TITLE, theme::INK),
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(head),
    ));
    commands.spawn((
        icon_button(Icon::Close, 14.0),
        press(Do::Close),
        ChildOf(head),
    ));
    commands.spawn((
        label(panel.about.as_str(), theme::BODY, theme::SOFT),
        ChildOf(body),
    ));
    for line in &panel.known {
        commands.spawn((label(line.as_str(), theme::BODY, theme::INK), ChildOf(body)));
    }
    commands.spawn((thread(PANEL_WIDTH - 40.0, false), ChildOf(body)));
    if panel.within && panel.said.is_none() {
        let line = commands.spawn((row(4.0), ChildOf(body))).id();
        word_button(commands, line, "Back", Some("Esc"), Do::Back);
    }
    if let (Some(told), Some(_)) = (&panel.recall, &panel.said) {
        commands.spawn((
            label(told.as_str(), theme::BODY, theme::SOFT),
            ChildOf(body),
        ));
    }
    if let Some(said) = &panel.said {
        commands.spawn((
            label(said.as_str(), theme::TITLE, theme::INK),
            ChildOf(body),
        ));
        let line = commands.spawn((row(4.0), ChildOf(body))).id();
        let button = word_button(commands, line, "Go on", None, Do::Close);
        commands.entity(button).insert(Active);
    }
    let sentence = |commands: &mut Commands, at: usize, words: &str, time: &str, what: Do| {
        let button = commands
            .spawn((
                face(UiRect::axes(px(10), px(7))),
                press(what),
                ChildOf(body),
                children![
                    label(format!("{}", at + 1), theme::SMALL, theme::QUIET),
                    (
                        label(words, theme::BODY, theme::INK),
                        Node {
                            flex_grow: 1.0,
                            flex_shrink: 1.0,
                            min_width: px(0),
                            ..default()
                        },
                    ),
                    (
                        label(time, theme::SMALL, theme::QUIET),
                        TextLayout::no_wrap(),
                    ),
                ],
            ))
            .id();
        marked(commands, button, at == chosen);
        button
    };
    for (at, row) in panel.rows.iter().enumerate() {
        let button = sentence(commands, at, &row.words, &row.time, row.what);
        if let Some(full) = &row.full {
            commands.entity(button).insert(Unfold {
                short: row.words.clone(),
                full: full.clone(),
            });
        }
    }
    if panel.more > 0 {
        let words = format!("Something else ({} more)", panel.more);
        sentence(commands, panel.rows.len(), &words, "", Do::More);
    }
}

fn backdrop(commands: &mut Commands, root: Entity, dark: f32) -> Entity {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: px(16),
                ..default()
            },
            BackgroundColor(Color::srgba(0.022, 0.025, 0.030, dark)),
            Afloat,
            Hovered::default(),
            ChildOf(root),
        ))
        .id()
}

fn spawn_sheet(commands: &mut Commands, over: Entity, sheet: &Sheet, chosen: usize) {
    let body = commands
        .spawn((
            Node {
                width: px(SHEET_WIDTH),
                max_width: percent(92),
                align_items: AlignItems::Center,
                ..column(14.0)
            },
            Appear::from(0.0, 10.0),
            ChildOf(over),
        ))
        .id();
    commands.spawn((capitals(&sheet.title, 30.0, theme::INK), ChildOf(body)));
    commands.spawn((thread(220.0, true), ChildOf(body)));
    for line in &sheet.lines {
        commands.spawn((
            label(line.as_str(), theme::TITLE, theme::SOFT),
            TextLayout::justify(Justify::Center),
            ChildOf(body),
        ));
    }
    let buttons = commands
        .spawn((
            Node {
                margin: UiRect::top(px(10)),
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::Center,
                ..row(12.0)
            },
            ChildOf(body),
        ))
        .id();
    for (at, (words, what)) in sheet.buttons.iter().enumerate() {
        let button = word_button(commands, buttons, words, None, *what);
        marked(commands, button, at == chosen);
    }
}

fn spawn_page(commands: &mut Commands, page: &Page, keys: Option<&Keys>) {
    let root = commands
        .spawn((
            LifeRoot,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            GlobalZIndex(LAYER),
            Pickable::IGNORE,
        ))
        .id();
    // Behind the veil the world is not seen: it races.
    if let Some(when) = &page.veil {
        let over = backdrop(commands, root, 1.0);
        commands.spawn((capitals(when, 34.0, theme::INK), ChildOf(over)));
        commands.spawn((thread(260.0, true), ChildOf(over)));
        if let Some(sheet) = &page.sheet {
            spawn_sheet(commands, over, sheet, page.row);
        }
    } else if let Some(sheet) = &page.sheet {
        let over = backdrop(commands, root, 0.88);
        spawn_sheet(commands, over, sheet, page.row);
    }
    if let Some(strip) = &page.strip {
        spawn_strip(commands, root, strip, keys);
    }
    // The name over a head goes under the panel, not over it.
    if let Some((person, name)) = page.people.get(page.cursor) {
        commands.spawn((
            Tag(*person),
            Node {
                position_type: PositionType::Absolute,
                padding: UiRect::axes(px(9), px(2)),
                border_radius: BorderRadius::all(px(7)),
                ..default()
            },
            Visibility::Hidden,
            BackgroundColor(theme::PANEL),
            Pickable::IGNORE,
            ChildOf(root),
            children![(
                label(name.as_str(), theme::SMALL, theme::ACTIVE),
                TextLayout::no_wrap()
            )],
        ));
    }
    spawn_people(commands, root, page);
    if let Some(panel) = &page.panel {
        spawn_panel(commands, root, panel, page.row);
    }
}

pub(super) fn build(
    mut commands: Commands,
    life: Res<Life>,
    timeline: Res<Timeline>,
    screen: Option<Res<Screen>>,
    away: Option<Res<Away>>,
    keys: Option<Res<Keys>>,
    roots: Query<Entity, With<LifeRoot>>,
    mut last: Local<Option<Page>>,
) {
    let seen = screen.is_none_or(|s| *s == Screen::Playing) && !away.is_some_and(|b| b.0);
    let now = (life.on() && seen).then(|| page::page(&life, timeline.world()));
    let standing = roots.iter().next().is_some();
    if *last == now && now.is_some() == standing {
        return;
    }
    for root in &roots {
        commands.entity(root).despawn();
    }
    if let Some(page) = &now {
        spawn_page(&mut commands, page, keys.as_deref());
    }
    *last = now;
}

/// A sentence that is cut short until the pointer rests on it.
#[derive(Component)]
pub(super) struct Unfold {
    short: String,
    full: String,
}

pub(super) fn unfold(
    rows: Query<(&Unfold, &Hovered, &Children), Changed<Hovered>>,
    mut texts: Query<&mut Text>,
) {
    for (row, hovered, children) in &rows {
        let words = if hovered.get() { &row.full } else { &row.short };
        // The number stands first, then the sentence.
        if let Some(mut text) = children.get(1).and_then(|c| texts.get_mut(*c).ok()) {
            text.0.clone_from(words);
        }
    }
}

/// Keep the name over the head it belongs to.
pub(super) fn tag(
    camera: Option<Single<(&Camera, &GlobalTransform), With<MainCamera>>>,
    people: Query<(&PersonMark, &Transform)>,
    gathering: Option<Res<Gathering>>,
    scale: Option<Res<UiScale>>,
    mut tags: Query<(&Tag, &mut Node, &mut Visibility, &ComputedNode)>,
) {
    let Some(camera) = camera else { return };
    let (camera, eye) = *camera;
    // Every length of a node is multiplied by this when it is laid out.
    let scale = scale.map_or(1.0, |s| s.0).max(0.1);
    let circle = gathering.as_ref().and_then(|g| g.0.as_ref());
    for (tag, mut node, mut visibility, own) in &mut tags {
        let at = people.iter().find(|(mark, _)| mark.0 == tag.0);
        let at = at.and_then(|(_, at)| {
            let sits = circle.and_then(|c| c.poses.get(&tag.0)) == Some(&Clip::Sit);
            let height = if sits { SEATED_M } else { HEAD_M };
            let head = at.translation + Vec3::Y * height * at.scale.y;
            camera.world_to_viewport(eye, head).ok()
        });
        let Some(at) = at else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let size = own.size() * own.inverse_scale_factor();
        let corner = at - Vec2::new(size.x / 2.0, size.y);
        (node.left, node.top) = (px(corner.x / scale), px(corner.y / scale));
        visibility.set_if_neq(Visibility::Inherited);
    }
}
