//! The interface: where panels go, how they look, what is selected.
//!
//! Each panel is its own plugin and fills one [`Slot`]. Use the helpers here so
//! that everything reads as one system.

use bevy::asset::uuid_handle;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::ui_widgets::Button;
use kepler_sim::clock::{Date, Tick};
use kepler_sim::{EventId, HouseholdId, PersonId};

use crate::bridge::Phase;
use crate::moving::{Leave, forget};

pub mod actions;
pub mod chart;
pub mod chronicle;
pub mod feed;
pub mod hints;
pub mod inspector;
mod lands;
pub mod map;
pub mod menu;
pub mod time;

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

    pub const PANEL: Color = Color::srgba(0.055, 0.065, 0.08, 0.95);
    pub const EDGE: Color = Color::srgba(1.0, 0.95, 0.85, 0.10);
    pub const BUTTON: Color = Color::srgba(1.0, 0.95, 0.85, 0.07);
    pub const HOVER: Color = Color::srgba(1.0, 0.95, 0.85, 0.16);
    pub const PRESS: Color = Color::srgba(1.0, 0.95, 0.85, 0.28);
    /// The one accent: the active choice.
    pub const ACTIVE: Color = Color::srgb(0.93, 0.70, 0.32);
    pub const INK: Color = Color::srgb(0.93, 0.91, 0.87);
    pub const QUIET: Color = Color::srgb(0.62, 0.61, 0.58);
    pub const GOOD: Color = Color::srgb(0.56, 0.78, 0.50);
    pub const BAD: Color = Color::srgb(0.91, 0.45, 0.36);
    pub const RAIN: Color = Color::srgb(0.47, 0.68, 0.90);

    pub const SMALL: f32 = 12.0;
    pub const BODY: f32 = 13.5;
    pub const TITLE: f32 = 17.0;
    pub const GAP: f32 = 8.0;
}

/// For headings, and for what is large. Everything else is the default font,
/// which [`load_type`] replaces as well.
const STRONG: Handle<Font> = uuid_handle!("6f0c2a51-7a0e-4f0d-9d6e-0b5a4c1f7e21");
const LIGHT: Handle<Font> = uuid_handle!("6f0c2a51-7a0e-4f0d-9d6e-0b5a4c1f7e22");
/// From this size on, letters are light.
const LARGE: f32 = 24.0;

/// Part of the program and not an asset, so that there are words even when
/// nothing else can be found.
fn load_type(fonts: Option<ResMut<Assets<Font>>>) {
    let Some(mut fonts) = fonts else { return };
    for (id, bytes) in [
        (
            AssetId::default(),
            &include_bytes!("../../assets/fonts/OpenSans-Regular.ttf")[..],
        ),
        (
            STRONG.id(),
            &include_bytes!("../../assets/fonts/OpenSans-Semibold.ttf")[..],
        ),
        (
            LIGHT.id(),
            &include_bytes!("../../assets/fonts/OpenSans-Light.ttf")[..],
        ),
    ] {
        if let Err(why) = fonts.insert(id, Font::from_bytes(bytes.to_vec())) {
            warn!("a font could not be used: {why}");
        }
    }
}

/// A line of text.
pub fn label(text: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    let font = if size >= LARGE {
        LIGHT.into()
    } else if size >= theme::TITLE {
        STRONG.into()
    } else {
        FontSource::default()
    };
    (
        Text::new(text),
        TextFont {
            font,
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}

/// The look of a panel; put it on a child of a slot.
pub fn panel() -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::GAP),
            padding: UiRect::all(px(12)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        BackgroundColor(theme::PANEL),
        BorderColor::all(theme::EDGE),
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
            border_radius: BorderRadius::all(px(5)),
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(theme::BUTTON),
        children![label(text, theme::BODY, theme::INK)],
    )
}

fn paint_buttons(
    mut buttons: Query<
        (
            &Hovered,
            Has<Pressed>,
            Has<Active>,
            &mut BackgroundColor,
            &Children,
        ),
        With<Button>,
    >,
    mut texts: Query<&mut TextColor>,
) {
    for (hovered, pressed, active, mut fill, children) in &mut buttons {
        let color = match (active, pressed, hovered.get()) {
            (true, _, _) => theme::ACTIVE,
            (_, true, _) => theme::PRESS,
            (_, _, true) => theme::HOVER,
            _ => theme::BUTTON,
        };
        fill.set_if_neq(BackgroundColor(color));
        let ink = if active {
            Color::srgb(0.10, 0.08, 0.05)
        } else {
            theme::INK
        };
        for child in children {
            if let Ok(mut text) = texts.get_mut(*child) {
                text.set_if_neq(TextColor(ink));
            }
        }
    }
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
            slot(
                Slot::Top,
                Node {
                    top: px(10),
                    left: px(10),
                    right: px(10),
                    ..default()
                }
            ),
            slot(
                Slot::Left,
                Node {
                    top: px(66),
                    left: px(10),
                    width: px(340),
                    max_height: percent(62),
                    ..default()
                }
            ),
            slot(
                Slot::Right,
                Node {
                    top: px(66),
                    right: px(10),
                    width: px(360),
                    max_height: percent(78),
                    ..default()
                }
            ),
            (
                Node {
                    position_type: PositionType::Absolute,
                    bottom: px(10),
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
                    bottom: px(10),
                    left: px(10),
                    width: px(340),
                    ..default()
                }
            ),
        ],
    ));
}

fn watch_pointer(slots: Query<&Hovered, With<Slot>>, mut on_ui: ResMut<PointerOnUi>) {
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
            .add_systems(PreStartup, (load_type, spawn_slots))
            .add_systems(Leave, forget::<Selection>)
            .add_systems(
                Update,
                (
                    watch_pointer.before(Phase::Input),
                    paint_buttons.after(Phase::Show),
                ),
            )
            .add_plugins((
                time::TimePlugin,
                inspector::InspectorPlugin,
                feed::FeedPlugin,
                actions::ActionsPlugin,
                chronicle::ChroniclePlugin,
                map::MapPlugin,
                menu::MenuPlugin,
                hints::HintsPlugin,
            ));
    }
}
