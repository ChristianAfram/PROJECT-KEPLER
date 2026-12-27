//! What is said over the world of many: the date and the numbers, the controls
//! of time, the news, the page of a village and a small legend.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, ScrollArea, observe};
use kepler_sim::clock::{Date, Tick, YEAR};
use kepler_sim::homeland::Homeland;

use super::draw::colour;
use super::kept::Keeping;
use super::living::{Pace, Page, Snapshot, Village};
use super::runner::{Ask, Many};
use super::{Night, Watched, visit};
use crate::bridge::Phase;
use crate::globe::camera::{GlobeView, NEAREST_KM, Orbit};
use crate::globe::hud::Solid;
use crate::globe::{Atlas, OfGlobe, up};
use crate::keys::{Act, Acts};
use crate::ui::chart::{Series, line_chart};
use crate::ui::look::{Tip, capitals};
use crate::ui::{Active, button, date_text, label, panel, theme};

/// Entries of the news on screen.
const NEWS_SHOWN: usize = 6;
/// Daughters named on a page before the rest are only counted.
const DAUGHTERS_SHOWN: usize = 8;
/// Causes or events told on a page under one heading.
const LINES_SHOWN: usize = 6;
const PAGE_WIDTH: f32 = 340.0;

/// The words of the controls of time, their pace, key and what they do.
pub const PACES: [(&str, Pace, Act, &str); 5] = [
    ("Pause", Pace::Paused, Act::Pause, "Stop time, let it run"),
    ("Year", Pace::Year, Act::Speed1, "A year in four seconds"),
    (
        "Decade",
        Pace::Decade,
        Act::Speed2,
        "Ten years in five seconds",
    ),
    (
        "Century",
        Pace::Century,
        Act::Speed3,
        "A hundred years as fast as the machine can",
    ),
    (
        "Until something happens",
        Pace::Until,
        Act::Speed4,
        "Stop at the next village founded or left empty",
    ),
];

#[derive(Component)]
struct Head;

/// In the place of the head while the villages are being read.
#[derive(Component)]
struct Reading;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Line {
    Date,
    Numbers,
    Kept,
}

#[derive(Component, Clone, Copy)]
pub struct Control(pub Pace);

#[derive(Component)]
struct Light;

#[derive(Component)]
struct Feed;

/// The open page, and what was built into it.
#[derive(Component, Clone, PartialEq)]
pub struct Card {
    pub village: u32,
    daughters: usize,
    causes: usize,
    over: bool,
    /// The latest of the great events.
    great: Option<Tick>,
    has_left: bool,
}

#[derive(Component)]
struct Heads;

#[derive(Component)]
struct Curve(i64);

#[derive(Component)]
struct Span;

/// Who left for where.
#[derive(Component)]
struct Left;

/// The pace to take up again after a pause.
#[derive(Resource)]
struct Resume(Pace);

fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (k, c) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn year(tick: Tick) -> i64 {
    Date::at(tick).year
}

fn many_of(n: u64, one: &str, several: &str) -> String {
    format!("{} {}", thousands(n), if n == 1 { one } else { several })
}

pub fn numbers(snapshot: &Snapshot) -> String {
    let empty = snapshot.villages.len() as u64 - u64::from(snapshot.living);
    let mut words = format!(
        "{}, {}",
        many_of(snapshot.living.into(), "village", "villages"),
        many_of(snapshot.people, "person", "people"),
    );
    if empty > 0 {
        words += &format!(", {} left empty", thousands(empty));
    }
    words
}

/// How it stands with the file, in the words of the menu.
pub fn kept_words(keeping: &Keeping) -> String {
    match keeping {
        Keeping::Not => "This world is not kept".into(),
        Keeping::Until(None) => "Not saved yet".into(),
        Keeping::Until(Some(tick)) => format!("Saved in year {}", year(*tick)),
        Keeping::Failed => "It could not be saved".into(),
    }
}

pub fn people_of(origin: Homeland) -> String {
    // The profile's word comes with its article: "the valley".
    format!("People of {}", origin.profile().place)
}

fn dot(tint: Color, size: f32) -> impl Bundle {
    (
        Node {
            width: px(size),
            height: px(size),
            flex_shrink: 0.0,
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(tint),
        BorderColor::all(Color::srgb(0.03, 0.03, 0.03)),
    )
}

fn corner(node: Node) -> Node {
    Node {
        position_type: PositionType::Absolute,
        ..node
    }
}

fn set_up(
    mut commands: Commands,
    many: Option<Res<Many>>,
    world: Option<Res<Atlas>>,
    head: Query<(), With<Head>>,
    reading: Query<Entity, With<Reading>>,
) {
    let ready = many.as_ref().is_some_and(|m| m.snapshot.ready);
    // Its planet is there first.
    if many.is_some_and(|m| m.is_being_read()) && world.is_some() && reading.is_empty() {
        commands.spawn((
            OfGlobe,
            Reading,
            corner(Node {
                left: px(16),
                top: px(14),
                flex_direction: FlexDirection::Column,
                row_gap: px(2),
                padding: UiRect::axes(px(14), px(8)),
                border_radius: BorderRadius::all(px(10)),
                ..default()
            }),
            BackgroundColor(theme::PANEL.with_alpha(0.72)),
            GlobalZIndex(25),
            children![
                capitals("A world of many", theme::TITLE, theme::INK),
                label("Bringing back its villages", theme::BODY, theme::SOFT),
            ],
        ));
    }
    if ready {
        for entity in &reading {
            commands.entity(entity).despawn();
        }
    }
    if !ready || world.is_none() || !head.is_empty() {
        return;
    }
    commands.spawn((
        OfGlobe,
        Head,
        Solid,
        Hovered::default(),
        corner(Node {
            left: px(16),
            top: px(14),
            flex_direction: FlexDirection::Column,
            row_gap: px(2),
            padding: UiRect::axes(px(14), px(8)),
            border_radius: BorderRadius::all(px(10)),
            ..default()
        }),
        BackgroundColor(theme::PANEL.with_alpha(0.72)),
        GlobalZIndex(25),
        children![
            capitals("A world of many", theme::TITLE, theme::INK),
            (Line::Date, label("", theme::BODY, theme::ACTIVE)),
            (Line::Numbers, label("", theme::SMALL, theme::SOFT)),
            (Line::Kept, label("", theme::SMALL, theme::QUIET)),
        ],
    ));

    let bar = commands
        .spawn((
            OfGlobe,
            corner(Node {
                bottom: px(14),
                width: percent(100),
                justify_content: JustifyContent::Center,
                ..default()
            }),
            GlobalZIndex(26),
            Pickable::IGNORE,
        ))
        .id();
    let row = commands
        .spawn((
            Solid,
            Hovered::default(),
            Node {
                column_gap: px(6),
                padding: UiRect::all(px(5)),
                border_radius: BorderRadius::all(px(10)),
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(theme::PANEL),
            ChildOf(bar),
        ))
        .id();
    for (words, pace, act, tip) in PACES {
        commands.spawn((
            button(words),
            Control(pace),
            Tip(tip, Some(act)),
            observe(move |_: On<Activate>, many: Res<Many>| many.ask(Ask::Pace(pace))),
            ChildOf(row),
        ));
    }
    commands.spawn((
        Node {
            width: px(1),
            height: px(18),
            margin: UiRect::horizontal(px(4)),
            ..default()
        },
        BackgroundColor(theme::INK.with_alpha(0.16)),
        ChildOf(row),
    ));
    commands.spawn((
        button("Night"),
        Light,
        Tip(
            "The light is the viewer's own: look by day or by night",
            None,
        ),
        observe(|_: On<Activate>, mut night: ResMut<Night>| night.0 = !night.0),
        ChildOf(row),
    ));

    let legend = commands
        .spawn((
            OfGlobe,
            Solid,
            Hovered::default(),
            corner(Node {
                right: px(16),
                bottom: px(14),
                flex_direction: FlexDirection::Column,
                row_gap: px(4),
                padding: UiRect::axes(px(12), px(9)),
                border_radius: BorderRadius::all(px(10)),
                ..default()
            }),
            BackgroundColor(theme::PANEL.with_alpha(0.72)),
            GlobalZIndex(24),
        ))
        .id();
    let key = |mark: Entity, words: &str, commands: &mut Commands| {
        let row = commands
            .spawn((
                Node {
                    column_gap: px(8),
                    align_items: AlignItems::Center,
                    ..default()
                },
                ChildOf(legend),
            ))
            .id();
        let slot = commands
            .spawn((
                Node {
                    width: px(14),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                ChildOf(row),
            ))
            .id();
        commands.entity(mark).insert(ChildOf(slot));
        commands.spawn((label(words, theme::SMALL, theme::SOFT), ChildOf(row)));
    };
    for land in Homeland::ALL {
        let mark = commands.spawn(dot(colour(land), 10.0)).id();
        key(mark, &people_of(land), &mut commands);
    }
    let ring = commands
        .spawn((
            Node {
                width: px(9),
                height: px(9),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BorderColor::all(theme::QUIET),
        ))
        .id();
    key(ring, "Left empty", &mut commands);
    let line = commands
        .spawn((
            Node {
                width: px(14),
                height: px(2),
                ..default()
            },
            BackgroundColor(theme::INK),
        ))
        .id();
    key(line, "A founding, a way", &mut commands);

    commands.spawn((
        OfGlobe,
        Feed,
        Solid,
        Hovered::default(),
        corner(Node {
            right: px(16),
            top: px(64),
            width: px(320),
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(6)),
            border_radius: BorderRadius::all(px(10)),
            display: Display::None,
            ..default()
        }),
        BackgroundColor(theme::PANEL.with_alpha(0.8)),
        GlobalZIndex(24),
    ));
}

fn keys(acts: Acts, many: Option<Res<Many>>, mut resume: ResMut<Resume>) {
    let Some(many) = many else { return };
    let pace = many.snapshot.pace;
    if pace != Pace::Paused && pace != Pace::Until {
        resume.0 = pace;
    }
    for (_, wanted, act, _) in PACES {
        if !acts.just(act) {
            continue;
        }
        let wanted = match (wanted, pace) {
            (Pace::Paused, Pace::Paused) => resume.0,
            _ => wanted,
        };
        many.ask(Ask::Pace(wanted));
    }
}

fn tell(
    mut commands: Commands,
    many: Option<Res<Many>>,
    night: Res<Night>,
    controls: Query<(Entity, &Control, Has<Active>)>,
    light: Query<(Entity, Has<Active>), With<Light>>,
    mut lines: Query<(&Line, &mut Text)>,
) {
    let Some(many) = many else { return };
    let snapshot = &many.snapshot;
    let mut mark = |entity: Entity, on: bool, is: bool| match (on, is) {
        (true, false) => {
            commands.entity(entity).insert(Active);
        }
        (false, true) => {
            commands.entity(entity).remove::<Active>();
        }
        _ => {}
    };
    for (entity, control, is) in &controls {
        mark(entity, control.0 == snapshot.pace, is);
    }
    for (entity, is) in &light {
        mark(entity, night.0, is);
    }
    for (line, mut text) in &mut lines {
        let words = match line {
            Line::Date => date_text(snapshot.tick),
            Line::Numbers => numbers(snapshot),
            Line::Kept => kept_words(&snapshot.keeping),
        };
        if text.0 != words {
            text.0 = words;
        }
    }
}

/// The news, the latest first; a click goes to the place.
fn feed(
    mut commands: Commands,
    time: Res<Time<Real>>,
    many: Option<Res<Many>>,
    boxes: Query<(Entity, Option<&Children>), With<Feed>>,
    mut nodes: Query<&mut Node, With<Feed>>,
    mut told: Local<(Option<Tick>, usize, f32)>,
) {
    let (Some(many), Ok((feed, children))) = (many, boxes.single()) else {
        *told = (None, 0, 0.0);
        return;
    };
    let news = &many.snapshot.news;
    let latest = (news.last().map(|n| n.tick), news.len());
    let empty = children.is_none_or(|c| c.is_empty());
    told.2 += time.delta_secs();
    // Not faster than it can be read.
    if latest.0.is_none() || (!empty && ((told.0, told.1) == latest || told.2 < 1.0)) {
        return;
    }
    *told = (latest.0, latest.1, 0.0);
    if let Ok(mut node) = nodes.single_mut() {
        node.display = Display::Flex;
    }
    commands.entity(feed).despawn_children();
    for entry in news.iter().rev().take(NEWS_SHOWN) {
        let village = entry.village;
        let Some(of) = many.snapshot.villages.get(village as usize) else {
            continue;
        };
        let row = commands
            .spawn((
                button(""),
                crate::ui::look::Bare,
                observe(
                    move |_: On<Activate>,
                          many: Res<Many>,
                          mut watched: ResMut<Watched>,
                          mut orbit: ResMut<Orbit>| {
                        watched.0 = Some(village);
                        if let Some(v) = many.snapshot.villages.get(village as usize) {
                            visit(&mut orbit, v.at);
                        }
                    },
                ),
                ChildOf(feed),
            ))
            .insert(Node {
                column_gap: px(8),
                padding: UiRect::axes(px(8), px(4)),
                border_radius: BorderRadius::all(px(7)),
                align_items: AlignItems::FlexStart,
                ..default()
            })
            .despawn_children()
            .id();
        commands.spawn((
            dot(colour(of.origin), 9.0),
            UiTransform::from_translation(Val2::px(0.0, 4.0)),
            ChildOf(row),
        ));
        commands.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                // Fixed, or a line is measured at one width and set at another.
                width: px(270),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(row),
            children![
                label(entry.words.clone(), theme::BODY, theme::INK),
                label(
                    format!("Year {}", year(entry.tick)),
                    theme::SMALL,
                    theme::QUIET
                ),
            ],
        ));
    }
}

/// A button that goes to another village's page.
fn link(n: u32, village: &Village) -> impl Bundle {
    (
        button(village.name.to_string()),
        observe(
            move |_: On<Activate>,
                  many: Res<Many>,
                  mut watched: ResMut<Watched>,
                  mut orbit: ResMut<Orbit>| {
                watched.0 = Some(n);
                if let Some(v) = many.snapshot.villages.get(n as usize) {
                    visit(&mut orbit, v.at);
                }
            },
        ),
    )
}

pub fn heads_words(village: &Village) -> String {
    match village.over {
        Some(tick) => format!("Empty since year {}", year(tick)),
        None => many_of(village.people.into(), "person", "people"),
    }
}

pub fn founding_words(page: &Page) -> Option<String> {
    let why = page.why?;
    Some(format!(
        "{}{} left {}, with {:.1} t of food and {} pounds. From:",
        many_of(page.founders.into(), "person", "people"),
        page.leaders.as_ref().map_or(String::new(), |name| format!(
            ", among them the family {name},"
        )),
        why.because(),
        page.food_g as f64 / 1e6,
        thousands(page.money.max(0) as u64 / 100),
    ))
}

fn span_words(page: &Page, village: &Village, now: Tick) -> String {
    let span = format!(
        "Year {} to {}",
        year(village.founded),
        year(village.over.unwrap_or(now))
    );
    match page.most {
        Some((tick, most)) => format!(
            "{span}, most of them in year {}: {}",
            year(tick),
            thousands(most.into())
        ),
        None => span,
    }
}

fn heading(words: &str) -> impl Bundle {
    (
        label(words, theme::BODY, theme::ACTIVE),
        Node {
            margin: UiRect::top(px(6)),
            ..default()
        },
    )
}

fn build(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    snapshot: &Snapshot,
    page: &Page,
    key: Card,
) {
    let n = page.village;
    let Some(village) = snapshot.villages.get(n as usize) else {
        return;
    };
    let card = commands
        .spawn((
            OfGlobe,
            key,
            Solid,
            Hovered::default(),
            panel(),
            GlobalZIndex(30),
        ))
        .insert(Node {
            position_type: PositionType::Absolute,
            left: px(16),
            top: px(114),
            // Down to the foot of the smallest window; what is longer is scrolled.
            max_height: vh(82),
            width: px(PAGE_WIDTH),
            flex_direction: FlexDirection::Column,
            row_gap: px(5),
            padding: UiRect::all(px(14)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(12)),
            ..default()
        })
        .id();
    commands.spawn((
        Node {
            column_gap: px(10),
            align_items: AlignItems::Center,
            ..default()
        },
        ChildOf(card),
        children![
            dot(colour(village.origin), 13.0),
            label(village.name.to_string(), 22.0, theme::INK),
        ],
    ));
    commands.spawn((
        label(people_of(village.origin), theme::SMALL, theme::QUIET),
        ChildOf(card),
    ));
    for (name, until) in &page.once {
        let words = format!("Called {name} until year {}", year(*until));
        commands.spawn((label(words, theme::SMALL, theme::QUIET), ChildOf(card)));
    }
    commands.spawn((
        Heads,
        label(heads_words(village), theme::TITLE, theme::INK),
        ChildOf(card),
    ));
    let body = commands
        .spawn((
            ScrollArea,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(5),
                overflow: Overflow::scroll_y(),
                flex_shrink: 1.0,
                min_height: px(0),
                ..default()
            },
            ChildOf(card),
        ))
        .id();
    match (founding_words(page), village.mother) {
        (Some(words), Some(mother)) => {
            commands.spawn((
                label(
                    format!("Founded {}", date_text(village.founded)),
                    theme::BODY,
                    theme::SOFT,
                ),
                ChildOf(body),
            ));
            commands.spawn((label(words, theme::BODY, theme::INK), ChildOf(body)));
            if let Some(of) = snapshot.villages.get(mother as usize) {
                commands.spawn((Node::default(), ChildOf(body), children![link(mother, of)]));
            }
        }
        _ => {
            commands.spawn((
                label(
                    "One of the four first villages, here when the story begins.",
                    theme::BODY,
                    theme::SOFT,
                ),
                ChildOf(body),
            ));
        }
    }
    if !page.daughters.is_empty() {
        commands.spawn((heading("Daughter villages"), ChildOf(body)));
        let row = commands
            .spawn((
                Node {
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: px(4),
                    row_gap: px(4),
                    align_items: AlignItems::Center,
                    ..default()
                },
                ChildOf(body),
            ))
            .id();
        for daughter in page.daughters.iter().take(DAUGHTERS_SHOWN) {
            if let Some(of) = snapshot.villages.get(*daughter as usize) {
                commands.spawn((link(*daughter, of), ChildOf(row)));
            }
        }
        let more = page.daughters.len().saturating_sub(DAUGHTERS_SHOWN);
        if more > 0 {
            commands.spawn((
                label(format!("and {more} more"), theme::SMALL, theme::QUIET),
                ChildOf(row),
            ));
        }
    }
    commands.spawn((heading("People"), ChildOf(body)));
    let curve = commands
        .spawn((Curve(snapshot.tick / YEAR), Node::default(), ChildOf(body)))
        .id();
    draw_curve(commands, images, curve, village, page);
    commands.spawn((
        Span,
        label(
            span_words(page, village, snapshot.tick),
            theme::SMALL,
            theme::QUIET,
        ),
        ChildOf(body),
    ));
    for (words, chain) in [
        ("How it came to be", &page.causes),
        ("What it remembers", &page.great),
        ("Why it was left", &page.end),
    ] {
        // A first village's founding says no more than stands above.
        if chain.is_empty() || (village.mother.is_none() && words.starts_with("How")) {
            continue;
        }
        commands.spawn((heading(words), ChildOf(body)));
        for (tick, sentence) in chain.iter().take(LINES_SHOWN) {
            commands.spawn((
                Node {
                    column_gap: px(8),
                    ..default()
                },
                ChildOf(body),
                children![
                    (
                        label(format!("Year {}", year(*tick)), theme::SMALL, theme::QUIET),
                        Node {
                            width: px(58),
                            flex_shrink: 0.0,
                            ..default()
                        },
                    ),
                    (
                        label(sentence.clone(), theme::SMALL, theme::SOFT),
                        Node {
                            flex_shrink: 1.0,
                            ..default()
                        },
                    ),
                ],
            ));
        }
    }
    if let Some(left) = &page.left {
        commands.spawn((
            Left,
            label(left.clone(), theme::SMALL, theme::QUIET),
            ChildOf(body),
        ));
    }
    let at = village.at;
    commands.spawn((
        Node {
            column_gap: px(8),
            margin: UiRect::top(px(8)),
            ..default()
        },
        ChildOf(card),
        children![
            (
                button("Go there"),
                observe(move |_: On<Activate>, mut orbit: ResMut<Orbit>| {
                    orbit.goal = GlobeView::over(at, NEAREST_KM);
                    orbit.soft = true;
                }),
            ),
            (
                button("Close"),
                observe(|_: On<Activate>, mut watched: ResMut<Watched>| watched.0 = None),
            ),
        ],
    ));
}

fn draw_curve(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    holder: Entity,
    village: &Village,
    page: &Page,
) {
    let values: Vec<f32> = page.history.iter().map(|p| *p as f32).collect();
    let series = [Series {
        values: &values,
        color: colour(village.origin),
    }];
    commands.entity(holder).despawn_children();
    let size = UVec2::new(PAGE_WIDTH as u32 - 30, 54);
    commands.spawn((line_chart(images, size, &series), ChildOf(holder)));
}

/// Put up the page of the village watched, and keep its numbers current.
fn page(
    mut commands: Commands,
    many: Option<Res<Many>>,
    watched: Res<Watched>,
    head: Query<(), With<Head>>,
    cards: Query<(Entity, &Card)>,
    mut heads: Query<&mut Text, (With<Heads>, Without<Span>)>,
    mut spans: Query<&mut Text, (With<Span>, Without<Heads>)>,
    mut left: Query<&mut Text, (With<Left>, Without<Heads>, Without<Span>)>,
    mut curves: Query<(Entity, &mut Curve)>,
    images: Option<ResMut<Assets<Image>>>,
) {
    let (Some(many), Some(mut images)) = (many, images) else {
        return;
    };
    let snapshot = &many.snapshot;
    let page = snapshot
        .page
        .as_ref()
        .filter(|p| Some(p.village) == watched.0 && !head.is_empty());
    let Some(page) = page else {
        // The page of another goes at once; this one's may still be on its way.
        for (entity, card) in &cards {
            if Some(card.village) != watched.0 {
                commands.entity(entity).despawn();
            }
        }
        return;
    };
    let Some(village) = snapshot.villages.get(page.village as usize) else {
        return;
    };
    let key = Card {
        village: page.village,
        daughters: page.daughters.len(),
        causes: page.causes.len() + page.end.len(),
        over: village.over.is_some(),
        great: page.great.iter().map(|g| g.0).max(),
        has_left: page.left.is_some(),
    };
    if cards.iter().all(|(_, card)| *card != key) {
        for (entity, _) in &cards {
            commands.entity(entity).despawn();
        }
        build(&mut commands, &mut images, snapshot, page, key);
        return;
    }
    for mut text in &mut heads {
        let words = heads_words(village);
        if text.0 != words {
            text.0 = words;
        }
    }
    for mut text in &mut spans {
        let words = span_words(page, village, snapshot.tick);
        if text.0 != words {
            text.0 = words;
        }
    }
    for mut text in &mut left {
        if let Some(words) = page.left.as_ref().filter(|w| **w != text.0) {
            text.0 = words.clone();
        }
    }
    for (entity, mut curve) in &mut curves {
        // Long ago there is not a point for every year.
        let years = snapshot.tick / YEAR;
        if curve.0 != years {
            curve.0 = years;
            draw_curve(&mut commands, &mut images, entity, village, page);
        }
    }
}

/// Whether a box, logical pixels, lies under one of the panels.
pub fn inside_panels(panels: &[Rect], at: Rect) -> bool {
    panels.iter().any(|p| !p.intersect(at).is_empty())
}

pub(super) struct PanelsPlugin;

impl Plugin for PanelsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Resume(Pace::Year)).add_systems(
            Update,
            (
                keys.in_set(Phase::Time),
                (set_up, tell, feed, page).chain().after(Phase::Show),
            )
                .run_if(|screen: Option<Res<crate::screen::Screen>>| up(screen)),
        );
    }
}

/// Only the page, as in a world on screen.
#[cfg(test)]
pub fn page_for_test(app: &mut App) {
    app.world_mut().spawn(Head);
    app.add_systems(Update, page);
}
