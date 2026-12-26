//! The interface: where panels go, how they look, what is selected.
//!
//! Each panel is its own plugin and fills one [`Slot`]. Use the helpers here so
//! that everything reads as one system.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::Button;
use kepler_sim::clock::{Date, Tick};
use kepler_sim::{EventId, HouseholdId, PersonId};

use crate::bridge::Phase;
use crate::moving::{Leave, forget};
pub use look::label;

pub mod actions;
pub mod chart;
pub mod chronicle;
mod counsel;
pub mod faith;
pub mod feed;
pub mod hints;
pub mod inspector;
mod lands;
pub mod life;
pub mod look;
pub mod map;
pub mod menu;
mod place;
mod stories;
pub mod time;
mod tools;

/// What the player is looking into. `None` hides the inspector.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Selection {
    #[default]
    None,
    Village,
    Person(PersonId),
    Household(HouseholdId),
    /// Shows the event and its cause chain.
    Event(EventId),
    /// Something the village built: its place in `Works::built`.
    Work(u32),
    /// A shrine: its place in `Gods::shrines`.
    Shrine(u32),
}

/// True while the pointer is over a panel, so the world must ignore it.
#[derive(Resource, Default)]
pub struct PointerOnUi(pub bool);

/// Regions of the screen, spawned before `Startup`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Across the top: date, weather and vital signs.
    Top,
    /// Left column: the inspector.
    Left,
    /// Right column: the event feed.
    Right,
    /// Bottom centre: time controls.
    Bottom,
    /// Bottom left: interventions and "what if".
    Corner,
}

/// The parent of all slots, hidden with the panels.
#[derive(Component)]
pub struct SlotRoot;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// A day in words: "14 March, year 12".
pub fn date_text(tick: Tick) -> String {
    let date = Date::at(tick);
    let month = MONTHS[usize::from(date.month.clamp(1, 12)) - 1];
    format!("{} {month}, year {}", date.day, date.year)
}

pub mod theme {
    use bevy::prelude::*;

    pub const PANEL: Color = Color::srgba(0.040, 0.045, 0.052, 0.90);
    pub const EDGE: Color = Color::srgba(1.0, 0.95, 0.85, 0.055);
    pub const BUTTON: Color = Color::srgba(1.0, 0.95, 0.85, 0.028);
    pub const HOVER: Color = Color::srgba(1.0, 0.95, 0.85, 0.085);
    pub const PRESS: Color = Color::srgba(1.0, 0.95, 0.85, 0.17);
    /// The one accent, for the active choice, and what lies under it.
    pub const ACTIVE: Color = Color::srgb(0.95, 0.77, 0.46);
    pub const CHOSEN: Color = Color::srgba(0.95, 0.77, 0.46, 0.11);
    pub const INK: Color = Color::srgb(0.93, 0.91, 0.87);
    pub const QUIET: Color = Color::srgb(0.62, 0.61, 0.58);
    /// Second in rank, but on the bare picture.
    pub const SOFT: Color = Color::srgb(0.82, 0.80, 0.76);
    pub const GOOD: Color = Color::srgb(0.56, 0.78, 0.50);
    pub const BAD: Color = Color::srgb(1.0, 0.56, 0.45);
    pub const RAIN: Color = Color::srgb(0.47, 0.68, 0.90);

    pub const SMALL: f32 = 12.0;
    pub const BODY: f32 = 13.5;
    pub const TITLE: f32 = 17.0;
    pub const GAP: f32 = 8.0;
}

/// The look of a panel; put it on a child of a slot.
pub fn panel() -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::GAP),
            padding: UiRect::all(px(14)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(12)),
            ..default()
        },
        BackgroundColor(theme::PANEL),
        BorderColor::all(theme::EDGE),
        look::shade(),
    )
}

/// Marks the chosen one among several buttons.
#[derive(Component)]
pub struct Active;

/// A text button. Attach `observe(|_: On<Activate>, ...| ...)` to react.
pub fn button(text: impl Into<String>) -> impl Bundle {
    (
        Button,
        Hovered::default(),
        Node {
            padding: UiRect::axes(px(10), px(5)),
            border_radius: BorderRadius::all(px(7)),
            justify_content: JustifyContent::Center,
            // A button made tall by its neighbours keeps its word in the middle.
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(theme::BUTTON),
        children![label(text, theme::BODY, theme::INK)],
    )
}

/// Shade that melts into the picture, so that words stand at the edge of the
/// screen without a box about them.
fn scrim(top: bool) -> impl Bundle {
    let dark = |alpha: f32| Color::srgba(0.015, 0.018, 0.024, alpha);
    let stops = vec![
        ColorStop::new(dark(if top { 0.82 } else { 0.5 }), percent(0)),
        ColorStop::new(dark(if top { 0.55 } else { 0.2 }), percent(48)),
        ColorStop::new(dark(0.0), percent(100)),
    ];
    let (from, to) = if top {
        (px(0), auto())
    } else {
        (auto(), px(0))
    };
    let along = if top {
        LinearGradient::to_bottom(stops)
    } else {
        LinearGradient::to_top(stops)
    };
    (
        Node {
            position_type: PositionType::Absolute,
            top: from,
            bottom: to,
            width: percent(100),
            height: px(if top { 136 } else { 110 }),
            ..default()
        },
        BackgroundGradient::from(along),
        Pickable::IGNORE,
    )
}

fn spawn_slots(mut commands: Commands) {
    let slot = |slot: Slot, node: Node| {
        (
            slot,
            Hovered::default(),
            Node {
                position_type: PositionType::Absolute,
                ..node
            },
        )
    };
    commands.spawn((
        SlotRoot,
        Node {
            width: percent(100),
            height: percent(100),
            ..default()
        },
        Pickable::IGNORE,
        children![
            scrim(true),
            scrim(false),
            slot(
                Slot::Top,
                Node {
                    top: px(12),
                    left: px(20),
                    right: px(16),
                    ..default()
                }
            ),
            slot(
                Slot::Left,
                Node {
                    top: px(80),
                    left: px(16),
                    width: px(340),
                    max_height: percent(62),
                    ..default()
                }
            ),
            slot(
                Slot::Right,
                Node {
                    top: px(80),
                    right: px(16),
                    width: px(360),
                    max_height: percent(78),
                    ..default()
                }
            ),
            (
                Node {
                    position_type: PositionType::Absolute,
                    bottom: px(16),
                    width: percent(100),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                Pickable::IGNORE,
                children![(Slot::Bottom, Hovered::default(), Node::default())]
            ),
            slot(
                Slot::Corner,
                Node {
                    bottom: px(16),
                    left: px(16),
                    width: px(340),
                    ..default()
                }
            ),
        ],
    ));
}

/// On what lies over the picture outside the slots and is clicked.
#[derive(Component)]
struct Afloat;

fn watch_pointer(
    slots: Query<&Hovered, Or<(With<Slot>, With<Afloat>)>>,
    mut on_ui: ResMut<PointerOnUi>,
) {
    on_ui.set_if_neq(PointerOnUi(slots.iter().any(Hovered::get)));
}

impl PartialEq for PointerOnUi {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Selection>()
            .init_resource::<PointerOnUi>()
            .add_systems(PreStartup, spawn_slots)
            .add_systems(Leave, forget::<Selection>)
            .add_systems(Update, watch_pointer.before(Phase::Input))
            .add_plugins((
                look::LookPlugin,
                time::TimePlugin,
                inspector::InspectorPlugin,
                feed::FeedPlugin,
                actions::ActionsPlugin,
                chronicle::ChroniclePlugin,
                map::MapPlugin,
                menu::MenuPlugin,
                hints::HintsPlugin,
                place::PlacePlugin,
                tools::ToolsPlugin,
                faith::FaithPlugin,
                counsel::CounselPlugin,
                stories::StoriesPlugin,
                life::LifePlugin,
            ));
    }
}
