//! Interventions and the "what if" comparison.
//!
//! Fills `Slot::Corner`. Folded it is one button, "Powers". Unfolded it
//! has a button for every power, a line about the chosen one and a stepper for its
//! amount. "Do it" sends the command to the live world and selects its event.
//! "What if?" hands the same command to [`WhatIf`], which runs two copies of the
//! valley ahead by the chosen horizon and leaves the live one alone.
//!
//! The answer is a panel above the time bar, centred on the screen: both
//! branches as two line charts (residents, granary), a table of where they end
//! and what happened on the way, and one sentence made only from those numbers.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button, observe};
use kepler_sim::gods::price;
use kepler_sim::save::DiffRow;
use kepler_sim::world::MonthRow;

use super::chart::{Series, line_chart, scale};
use super::faith::{self, Short};
use super::look::{Bare, Icon, Tip, icon, icon_button};
use super::{Active, Selection, Slot, date_text, label, panel, theme};
use crate::bridge::{Phase, Power as Kind, Timeline, Trial, WhatIf, WhatIfResult};

const HORIZONS: [i64; 3] = [5, 10, 20];
const START_HORIZON: i64 = 10;
/// Width of the unfolded rows: a little wider than the corner slot, and still
/// clear of the time bar at 1280.
const ROWS_WIDTH: f32 = 354.0;
/// Fits between the inspector and the feed at 1280.
const RESULT_WIDTH: f32 = 520.0;
/// Height of the result's lower edge above the corner slot's, clearing the time bar.
const RESULT_BOTTOM: f32 = 130.0;
/// Where the corner slot starts, from the left of the screen.
const SLOT_LEFT: f32 = 16.0;
const CHART: UVec2 = UVec2::new(240, 80);
const LABEL_COLUMN: f32 = 194.0;
const NUMBER_COLUMN: f32 = 100.0;
/// The two branches: blue and amber stay apart for colour-blind eyes too.
const UNTOUCHED: Color = theme::RAIN;
const CHANGED: Color = theme::ACTIVE;

/// All powers, in the order of the enum.
const KINDS: [Kind; 9] = [
    Kind::Drought,
    Kind::Rain,
    Kind::Grain,
    Kind::Cold,
    Kind::Fair,
    Kind::Stores,
    Kind::Silver,
    Kind::Settlers,
    Kind::Fever,
];
/// How they lie on the panel: the sky, what comes, what is given.
const ROWS: [[Kind; 3]; 3] = [
    [Kind::Fair, Kind::Rain, Kind::Drought],
    [Kind::Cold, Kind::Fever, Kind::Settlers],
    [Kind::Grain, Kind::Silver, Kind::Stores],
];

/// Smallest, largest, step and starting amount.
struct Limits {
    min: u32,
    max: u32,
    step: u32,
    start: u32,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Drought => "Drought",
            Self::Rain => "Rain",
            Self::Grain => "Gift of grain",
            Self::Cold => "Cold",
            Self::Fair => "Fair weather",
            Self::Stores => "Open stores",
            Self::Silver => "Gift of silver",
            Self::Settlers => "Settlers",
            Self::Fever => "Fever",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Drought => Icon::Drought,
            Self::Rain => Icon::Rain,
            Self::Grain => Icon::Grain,
            Self::Cold => Icon::Snow,
            Self::Fair => Icon::Sun,
            Self::Stores => Icon::Stores,
            Self::Silver => Icon::Coin,
            Self::Settlers => Icon::Settlers,
            Self::Fever => Icon::Fever,
        }
    }

    /// What it does, for who has never tried it.
    fn about(self) -> &'static str {
        match self {
            Self::Drought => "Dry weather for years. Rivers sink and fields fail.",
            Self::Rain => "One great rain now. It can save a dry field or drown a wet one.",
            Self::Grain => "Grain for the common store, from nowhere and for nothing.",
            Self::Cold => "Cold years: long winters, wet and short summers.",
            Self::Fair => "The kindest weather this land knows, for years.",
            Self::Stores => "Who cannot pay is fed from the common store. It empties sooner.",
            Self::Silver => "Silver for every household alike. It buys food while there is some.",
            Self::Settlers => "Families from far away, as many as find an empty house.",
            Self::Fever => "Weeks of illness. The old, the small and the hungry die first.",
        }
    }

    /// The head of what a look ahead found.
    fn supposed(self) -> &'static str {
        match self {
            Self::Stores => "If the stores are opened",
            Self::Settlers => "If the settlers come",
            Self::Drought => "If the drought comes",
            Self::Rain => "If the rain comes",
            Self::Grain => "If the grain comes",
            Self::Cold => "If the cold comes",
            Self::Fair => "If the weather is fair",
            Self::Silver => "If the silver comes",
            Self::Fever => "If the fever comes",
        }
    }

    /// What it is called in a sentence.
    fn noun(self) -> &'static str {
        match self {
            Self::Drought => "drought",
            Self::Rain => "rain",
            Self::Grain => "grain",
            Self::Cold => "cold",
            Self::Fair => "fair weather",
            Self::Stores => "open stores",
            Self::Silver => "silver",
            Self::Settlers => "settlers",
            Self::Fever => "fever",
        }
    }

    fn limits(self) -> Limits {
        let (min, max, step, start) = match self {
            Self::Drought | Self::Cold | Self::Fair => (1, 5, 1, 3),
            Self::Rain => (20, 200, 20, 60),
            Self::Grain => (5, 100, 5, 20),
            Self::Stores => (1, 24, 1, 6),
            Self::Silver => (1_000, 20_000, 1_000, 5_000),
            Self::Settlers => (1, 10, 1, 4),
            Self::Fever => (1, 3, 1, 1),
        };
        Limits {
            min,
            max,
            step,
            start,
        }
    }

    fn amount_text(self, amount: u32) -> String {
        match self {
            Self::Drought | Self::Cold | Self::Fair if amount == 1 => "1 year".into(),
            Self::Drought | Self::Cold | Self::Fair => format!("{amount} years"),
            Self::Rain => format!("{amount} mm"),
            Self::Grain => format!("{amount} t"),
            Self::Stores if amount == 1 => "1 month".into(),
            Self::Stores => format!("{amount} months"),
            Self::Silver => format!("{amount} pounds"),
            Self::Settlers if amount == 1 => "1 household".into(),
            Self::Settlers => format!("{amount} households"),
            Self::Fever => format!("severity {amount}"),
        }
    }
}

/// One step up or down, held within the limits.
fn stepped(kind: Kind, amount: u32, up: bool) -> u32 {
    let limits = kind.limits();
    let next = if up {
        amount.saturating_add(limits.step)
    } else {
        amount.saturating_sub(limits.step)
    };
    next.clamp(limits.min, limits.max)
}

#[derive(Resource, Debug)]
struct Choices {
    chosen: Kind,
    /// In the order of [`KINDS`].
    amounts: [u32; KINDS.len()],
    horizon: i64,
    open: bool,
    /// Whether the amounts were cut down to the favour in hand.
    fitted: bool,
}

impl Choices {
    fn amount(&self) -> u32 {
        self.amounts[self.chosen as usize]
    }

    fn trial(&self) -> Trial {
        Trial {
            power: self.chosen,
            amount: self.amount(),
        }
    }

    fn step(&mut self, up: bool) {
        self.amounts[self.chosen as usize] = stepped(self.chosen, self.amount(), up);
    }
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            chosen: Kind::Drought,
            amounts: KINDS.map(|kind| kind.limits().start),
            horizon: START_HORIZON,
            open: false,
            fitted: false,
        }
    }
}

/// The powers that help a village and whose least amount `held` pays for.
pub(super) fn within_reach(held: i64) -> Vec<&'static str> {
    let helps = [
        Kind::Rain,
        Kind::Grain,
        Kind::Silver,
        Kind::Stores,
        Kind::Fair,
    ];
    let paid = |kind: &Kind| {
        let trial = Trial {
            power: *kind,
            amount: kind.limits().min,
        };
        price(&trial.command()) <= held
    };
    helps.into_iter().filter(paid).map(Kind::noun).collect()
}

/// The most of a power that `held` favour pays for, and no less than the
/// smallest there is to have.
fn affordable(kind: Kind, held: i64) -> u32 {
    let Limits { min, max, step, .. } = kind.limits();
    let paid = |amount: &u32| {
        let amount = *amount;
        let trial = Trial {
            power: kind,
            amount,
        };
        price(&trial.command()) <= held
    };
    let steps = (min..=max).step_by(step as usize).chain([max]);
    steps.filter(paid).max().unwrap_or(min)
}

/// When the powers are unfolded, or the player looks at another land, offer
/// what can be paid for. Without gods everything is offered as ever.
fn fit_amounts(
    timeline: Res<Timeline>,
    mut choices: ResMut<Choices>,
    mut before: Local<Option<u32>>,
) {
    let now = choices.open.then(|| timeline.visit());
    if std::mem::replace(&mut *before, now) == now || now.is_none() {
        return;
    }
    match faith::held(timeline.world()) {
        Some(held) => {
            choices.amounts = KINDS.map(|kind| affordable(kind, held));
            choices.fitted = true;
        }
        None if choices.fitted => {
            choices.amounts = KINDS.map(|kind| kind.limits().start);
            choices.fitted = false;
        }
        None => {}
    }
}

// ---- numbers and words ------------------------------------------------------

/// What one branch came to: the state at the end and the totals on the way.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Outcome {
    residents: i64,
    granary_t: i64,
    price: i64,
    starved: i64,
    left: i64,
    arrived: i64,
}

fn tonnes(grams: i64) -> f32 {
    grams as f32 / 1e6
}

fn outcome<'a>(months: impl Iterator<Item = &'a MonthRow>) -> Outcome {
    months.fold(Outcome::default(), |so_far, month| Outcome {
        residents: month.residents.into(),
        granary_t: tonnes(month.granary_grams).round() as i64,
        price: month.price,
        starved: so_far.starved + i64::from(month.starved),
        left: so_far.left + i64::from(month.left),
        arrived: so_far.arrived + i64::from(month.arrived),
    })
}

fn outcomes(rows: &[DiffRow]) -> (Outcome, Outcome) {
    (
        outcome(rows.iter().map(|row| &row.a)),
        outcome(rows.iter().map(|row| &row.b)),
    )
}

/// One line of the table.
#[derive(Debug, PartialEq)]
struct Line {
    name: &'static str,
    untouched: i64,
    changed: i64,
    /// Whether a larger number is good news for the valley.
    more_is_good: bool,
}

impl Line {
    fn difference(&self) -> String {
        match self.changed - self.untouched {
            0 => "=".into(),
            d => format!("{d:+}"),
        }
    }

    fn tone(&self) -> Color {
        match (self.changed - self.untouched).signum() {
            0 => theme::QUIET,
            d if (d > 0) == self.more_is_good => theme::GOOD,
            _ => theme::BAD,
        }
    }
}

/// Three lines for the end, then three for the totals.
fn table(a: Outcome, b: Outcome) -> [Line; 6] {
    let line = |name, untouched, changed, more_is_good| Line {
        name,
        untouched,
        changed,
        more_is_good,
    };
    [
        line("Residents", a.residents, b.residents, true),
        line("Grain in the granary, t", a.granary_t, b.granary_t, true),
        line("Price of grain, p a kg", a.price, b.price, false),
        line("Died of hunger", a.starved, b.starved, false),
        line("Moved away", a.left, b.left, false),
        line("Arrived", a.arrived, b.arrived, true),
    ]
}

/// "3 more deaths from hunger", or nothing when there is no difference.
fn more_or_fewer(difference: i64, one: &str, many: &str) -> Option<String> {
    let n = difference.abs();
    let way = if difference > 0 { "more" } else { "fewer" };
    let what = if n == 1 { one } else { many };
    (difference != 0).then(|| format!("{n} {way} {what}"))
}

fn listed(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [only] => only.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// One sentence on the difference, saying nothing the numbers do not.
fn verdict(years: i64, a: Outcome, b: Outcome) -> String {
    if a == b {
        return format!("After {years} years the sim shows no difference in any of these figures.");
    }
    let parts: Vec<String> = [
        more_or_fewer(
            b.starved - a.starved,
            "death from hunger",
            "deaths from hunger",
        ),
        more_or_fewer(b.left - a.left, "person leaving", "people leaving"),
        more_or_fewer(b.arrived - a.arrived, "person arriving", "people arriving"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let totals = if parts.is_empty() {
        "the same hunger deaths, departures and arrivals".into()
    } else {
        listed(&parts)
    };
    let residents = more_or_fewer(b.residents - a.residents, "resident", "residents").map_or_else(
        || "as many residents as".into(),
        |words| format!("{words} than"),
    );
    format!(
        "Over {years} years the sim counts {totals}; the village ends with {residents} if left alone."
    )
}

fn title(kind: Kind, years: i64) -> String {
    format!("{}, {years} years on", kind.supposed())
}

fn what_was_tried(Trial { power, amount }: Trial) -> String {
    match power {
        Kind::Drought => format!("A {amount} year drought"),
        Kind::Rain => format!("{amount} mm of extra rain"),
        Kind::Grain => format!("A gift of {amount} t of grain"),
        Kind::Cold => format!("A {amount} year cold"),
        Kind::Fair => format!("A {amount} year spell of fair weather"),
        Kind::Stores => format!("A {amount} month opening of the stores"),
        Kind::Silver => format!("A gift of {amount} pounds of silver"),
        Kind::Settlers => format!("A {amount} household party of settlers"),
        Kind::Fever => format!("A fever of severity {amount}"),
    }
}

// ---- building ---------------------------------------------------------------

#[derive(Component)]
struct Folded;

#[derive(Component)]
struct Unfolded;

#[derive(Component)]
struct AmountText;

#[derive(Component)]
struct AboutText;

#[derive(Component)]
struct KindButton(Kind);

/// The price under a power's name, and the line about the chosen one.
#[derive(Component)]
struct PriceText(Kind);

#[derive(Component)]
struct CostText;

#[derive(Component)]
struct DoButton;

#[derive(Component)]
struct TryButton;

#[derive(Component)]
struct HorizonButton(i64);

#[derive(Component)]
struct ResultHolder;

#[derive(Component)]
struct CloseResult;

#[derive(Component)]
struct Dots;

fn row(gap: f32) -> Node {
    Node {
        align_items: AlignItems::Center,
        column_gap: px(gap),
        ..default()
    }
}

fn sized(width: f32) -> Node {
    Node {
        width: px(width),
        flex_shrink: 0.0,
        ..default()
    }
}

/// Like [`super::button`], narrower so that a whole row fits the corner.
fn small_button(text: &str, width: f32) -> impl Bundle {
    (
        Button,
        Hovered::default(),
        Node {
            width: px(width),
            padding: UiRect::axes(px(0), px(3)),
            border_radius: BorderRadius::all(px(5)),
            justify_content: JustifyContent::Center,
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(theme::BUTTON),
        children![words(text, theme::BODY, theme::INK)],
    )
}

/// A [`label`] that stays on one line.
fn words(text: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (label(text, size, color), TextLayout::no_wrap())
}

fn fold(open: bool) -> impl FnMut(On<Activate>, ResMut<Choices>, ResMut<Selection>) {
    move |_, mut choices, mut selection| {
        choices.open = open;
        if open {
            selection.set_if_neq(Selection::None);
        }
    }
}

/// The powers and what is told of a selection stand at the same side: the one
/// asked for last has the room.
fn give_way(selection: Res<Selection>, mut choices: ResMut<Choices>) {
    if choices.open && *selection != Selection::None {
        choices.open = false;
    }
}

fn spawn_folded(commands: &mut Commands, slot: Entity) {
    let pill = commands.spawn((Folded, panel(), ChildOf(slot))).id();
    commands
        .entity(pill)
        .entry::<Node>()
        .and_modify(|mut node| {
            node.align_self = AlignSelf::FlexStart;
            node.padding = UiRect::all(px(6));
            node.border_radius = BorderRadius::all(px(14));
        });
    commands.spawn((
        Button,
        Hovered::default(),
        Bare,
        Tip("Nine ways to touch this land", None),
        Node {
            align_items: AlignItems::Center,
            column_gap: px(9),
            padding: UiRect::axes(px(10), px(4)),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        BackgroundColor(Color::NONE),
        children![
            icon(Icon::Powers, 20.0, theme::INK),
            words("Powers", theme::BODY, theme::INK),
        ],
        observe(fold(true)),
        ChildOf(pill),
    ));
}

fn spawn_kinds(commands: &mut Commands, body: Entity) {
    for kinds in ROWS {
        let line = commands.spawn((row(6.0), ChildOf(body))).id();
        for kind in kinds {
            let button = commands.spawn((
                Button,
                Hovered::default(),
                KindButton(kind),
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: px(3),
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    padding: UiRect::axes(px(2), px(7)),
                    border_radius: BorderRadius::all(px(8)),
                    ..default()
                },
                BackgroundColor(theme::BUTTON),
                children![
                    icon(kind.icon(), 22.0, theme::INK),
                    words(kind.name(), theme::SMALL, theme::INK),
                ],
                observe(move |_: On<Activate>, mut choices: ResMut<Choices>| {
                    choices.chosen = kind;
                }),
                ChildOf(line),
            ));
            let button = button.id();
            // One level down, so that the shared button paint leaves it alone.
            commands.spawn((
                Node {
                    display: Display::None,
                    ..default()
                },
                PriceText(kind),
                children![words("", theme::SMALL, theme::SOFT)],
                ChildOf(button),
            ));
        }
    }
}

/// The chosen power: how much of it, and the two things one can do with it.
fn spawn_chosen(commands: &mut Commands, body: Entity) {
    commands.spawn((
        Node {
            // Two lines, so that nothing jumps when another is chosen.
            min_height: px(34),
            ..default()
        },
        children![(AboutText, label("", theme::SMALL, theme::INK))],
        ChildOf(body),
    ));
    commands.spawn((
        CostText,
        label("", theme::SMALL, theme::QUIET),
        Node {
            display: Display::None,
            ..default()
        },
        ChildOf(body),
    ));
    let line = commands.spawn((row(6.0), ChildOf(body))).id();
    let stepper = commands.spawn((row(2.0), ChildOf(line))).id();
    let step =
        |up: bool| observe(move |_: On<Activate>, mut choices: ResMut<Choices>| choices.step(up));
    commands.spawn((small_button("-", 22.0), step(false), ChildOf(stepper)));
    commands.spawn((
        Node {
            justify_content: JustifyContent::Center,
            ..sized(112.0)
        },
        children![(AmountText, words("", theme::BODY, theme::INK))],
        ChildOf(stepper),
    ));
    commands.spawn((small_button("+", 22.0), step(true), ChildOf(stepper)));
    commands.spawn((
        small_button("Do it", 60.0),
        DoButton,
        observe(
            |_: On<Activate>,
             choices: Res<Choices>,
             mut timeline: ResMut<Timeline>,
             mut what_if: ResMut<WhatIf>,
             mut selection: ResMut<Selection>| {
                if faith::gone(timeline.world()) {
                    return;
                }
                what_if.clear();
                *selection = Selection::Event(timeline.command(choices.trial().command()));
            },
        ),
        ChildOf(line),
    ));
    commands.spawn((
        small_button("What if?", 74.0),
        TryButton,
        observe(
            |_: On<Activate>,
             choices: Res<Choices>,
             timeline: Res<Timeline>,
             mut what_if: ResMut<WhatIf>| {
                // A copy would refuse it too, and show no difference.
                let trial = choices.trial();
                if faith::short(timeline.world(), &trial.command()).is_none() {
                    what_if.start(&timeline, trial, choices.horizon);
                }
            },
        ),
        ChildOf(line),
    ));
}

fn spawn_unfolded(commands: &mut Commands, slot: Entity) {
    let body = commands.spawn((Unfolded, panel(), ChildOf(slot))).id();
    commands
        .entity(body)
        .entry::<Node>()
        .and_modify(|mut node| {
            node.display = Display::None;
            node.width = px(ROWS_WIDTH);
            node.padding = UiRect::all(px(12));
            node.row_gap = px(7);
        });
    let head = commands
        .spawn((
            Node {
                justify_content: JustifyContent::SpaceBetween,
                ..row(8.0)
            },
            children![label("Powers", theme::TITLE, theme::INK)],
            ChildOf(body),
        ))
        .id();
    commands.spawn((
        icon_button(Icon::Close, 16.0),
        observe(fold(false)),
        ChildOf(head),
    ));
    spawn_kinds(commands, body);
    spawn_chosen(commands, body);
    let ahead = commands.spawn((row(4.0), ChildOf(body))).id();
    commands.spawn((
        words("Look ahead", theme::SMALL, theme::QUIET),
        ChildOf(ahead),
    ));
    for years in HORIZONS {
        commands.spawn((
            small_button(&format!("{years} years"), 68.0),
            HorizonButton(years),
            observe(move |_: On<Activate>, mut choices: ResMut<Choices>| {
                choices.horizon = years;
            }),
            ChildOf(ahead),
        ));
    }
    commands.spawn((
        label(
            "\"Do it\" is real. \"What if?\" tries a copy.",
            theme::SMALL,
            theme::QUIET,
        ),
        ChildOf(body),
    ));
}

fn spawn(mut commands: Commands, slots: Query<(Entity, &Slot)>) {
    let Some((slot, _)) = slots.iter().find(|(_, slot)| **slot == Slot::Corner) else {
        return;
    };
    spawn_folded(&mut commands, slot);
    spawn_unfolded(&mut commands, slot);
    // A child of the slot, so that the pointer over it counts as on the
    // interface, but placed against the middle of the screen.
    commands.spawn((
        ResultHolder,
        Node {
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            left: vw(50),
            margin: UiRect::left(px(-(RESULT_WIDTH / 2.0 + SLOT_LEFT))),
            bottom: px(RESULT_BOTTOM),
            width: px(RESULT_WIDTH),
            ..default()
        },
        GlobalZIndex(1),
        ChildOf(slot),
    ));
}

fn spawn_key(commands: &mut Commands, parent: Entity, color: Color, name: String) {
    commands.spawn((
        row(6.0),
        children![
            (
                Node {
                    width: px(18),
                    height: px(4),
                    ..default()
                },
                BackgroundColor(color),
            ),
            label(name, theme::SMALL, theme::INK),
        ],
        ChildOf(parent),
    ));
}

fn spawn_chart(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    parent: Entity,
    name: &str,
    years: i64,
    values: [Vec<f32>; 2],
) {
    let [untouched, changed] = &values;
    let series = [
        Series {
            values: untouched,
            color: UNTOUCHED,
        },
        Series {
            values: changed,
            color: CHANGED,
        },
    ];
    let heading = format!("{name}, 0 to {:.0}", scale(&series));
    let chart = line_chart(images, CHART, &series);
    let column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(2),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    commands.spawn((label(heading, theme::SMALL, theme::INK), ChildOf(column)));
    commands.spawn((chart, ChildOf(column)));
    commands.spawn((
        Node {
            justify_content: JustifyContent::SpaceBetween,
            ..default()
        },
        children![
            label("start", theme::SMALL, theme::QUIET),
            label(format!("{years} years on"), theme::SMALL, theme::QUIET),
        ],
        ChildOf(column),
    ));
}

fn spawn_cells(commands: &mut Commands, parent: Entity, name: &str, cells: [(String, Color); 3]) {
    let line = commands.spawn((row(0.0), ChildOf(parent))).id();
    commands.spawn((
        sized(LABEL_COLUMN),
        children![label(name, theme::BODY, theme::INK)],
        ChildOf(line),
    ));
    for (text, color) in cells {
        commands.spawn((
            Node {
                justify_content: JustifyContent::FlexEnd,
                ..sized(NUMBER_COLUMN)
            },
            children![words(text, theme::BODY, color)],
            ChildOf(line),
        ));
    }
}

fn spawn_table(commands: &mut Commands, parent: Entity, result: &WhatIfResult) {
    let (a, b) = outcomes(&result.diff.rows);
    let body = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(2),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    spawn_cells(
        commands,
        body,
        "At the end",
        [
            ("As it is".into(), UNTOUCHED),
            ("If it comes".into(), CHANGED),
            ("Difference".into(), theme::QUIET),
        ],
    );
    for (index, line) in table(a, b).into_iter().enumerate() {
        if index == 3 {
            let heading = format!("In all {} years, people", result.years);
            commands.spawn((label(heading, theme::SMALL, theme::QUIET), ChildOf(body)));
        }
        let cells = [
            (line.untouched.to_string(), theme::INK),
            (line.changed.to_string(), theme::INK),
            (line.difference(), line.tone()),
        ];
        spawn_cells(commands, body, line.name, cells);
    }
    commands.spawn((
        label(verdict(result.years, a, b), theme::BODY, theme::INK),
        ChildOf(parent),
    ));
}

/// The panel with its title; returns where the rest goes.
fn spawn_result_panel(
    commands: &mut Commands,
    holder: Entity,
    heading: String,
) -> (Entity, Entity) {
    let body = commands.spawn((panel(), ChildOf(holder))).id();
    let head = commands
        .spawn((
            Node {
                justify_content: JustifyContent::SpaceBetween,
                ..row(8.0)
            },
            children![label(heading, theme::TITLE, theme::INK)],
            ChildOf(body),
        ))
        .id();
    (body, head)
}

fn spawn_running(commands: &mut Commands, holder: Entity) {
    let (body, _) = spawn_result_panel(commands, holder, "What if?".into());
    commands.spawn((
        Dots,
        label("Looking ahead on a copy", theme::BODY, CHANGED),
        ChildOf(body),
    ));
    commands.spawn((
        label("Your world is untouched.", theme::BODY, theme::QUIET),
        ChildOf(body),
    ));
}

fn spawn_result(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    holder: Entity,
    result: &WhatIfResult,
) {
    let kind = result.trial.power;
    let (body, head) = spawn_result_panel(commands, holder, title(kind, result.years));
    commands.spawn((
        icon_button(Icon::Close, 16.0),
        CloseResult,
        observe(|_: On<Activate>, mut what_if: ResMut<WhatIf>| what_if.result = None),
        ChildOf(head),
    ));
    let note = format!(
        "{}, tried on a copy of {}. Your world is untouched.",
        what_was_tried(result.trial),
        date_text(result.from)
    );
    commands.spawn((label(note, theme::BODY, theme::QUIET), ChildOf(body)));

    let legend = commands.spawn((row(18.0), ChildOf(body))).id();
    spawn_key(commands, legend, UNTOUCHED, "As it is".into());
    spawn_key(
        commands,
        legend,
        CHANGED,
        format!("With the {}", kind.noun()),
    );

    let charts = commands.spawn((row(14.0), ChildOf(body))).id();
    let rows = &result.diff.rows;
    let residents = [
        rows.iter().map(|r| r.a.residents as f32).collect(),
        rows.iter().map(|r| r.b.residents as f32).collect(),
    ];
    spawn_chart(
        commands,
        images,
        charts,
        "Residents",
        result.years,
        residents,
    );
    let granary = [
        rows.iter().map(|r| tonnes(r.a.granary_grams)).collect(),
        rows.iter().map(|r| tonnes(r.b.granary_grams)).collect(),
    ];
    spawn_chart(
        commands,
        images,
        charts,
        "Granary, t",
        result.years,
        granary,
    );
    spawn_table(commands, body, result);
}

// ---- running ----------------------------------------------------------------

/// The prices of the powers, and which of them there is too little favour for.
fn show_prices(
    mut commands: Commands,
    choices: Res<Choices>,
    timeline: Res<Timeline>,
    kinds: Query<(Entity, &KindButton)>,
    mut prices: Query<(&PriceText, &mut Node, &Children), Without<CostText>>,
    mut costs: Query<(&mut Node, &mut Text, &mut TextColor), With<CostText>>,
    mut texts: Query<(&mut Text, &mut TextColor), Without<CostText>>,
    buttons: Query<Entity, Or<(With<DoButton>, With<TryButton>)>>,
) {
    let world = timeline.world();
    let gods = world.gods.is_some();
    let shown = if gods { Display::Flex } else { Display::None };
    let command = |kind: Kind| {
        let amount = choices.amounts[kind as usize];
        Trial {
            power: kind,
            amount,
        }
        .command()
    };
    let mut pale = |entity: Entity, short: bool| {
        if short {
            commands.entity(entity).insert(Short);
        } else {
            commands.entity(entity).remove::<Short>();
        }
    };
    for (price_of, mut node, children) in &mut prices {
        node.display = shown;
        let short = faith::short(world, &command(price_of.0)).is_some();
        let mut lines = texts.iter_many_mut(children);
        while let Some(Ok((mut text, mut color))) = lines.fetch_next() {
            text.0 = match (gods, faith::gone(world)) {
                (true, false) => format!("{} favour", price(&command(price_of.0))),
                (true, true) => "gone".into(),
                (false, _) => String::new(),
            };
            color.0 = if short { theme::BAD } else { theme::SOFT };
        }
    }
    for (entity, button) in &kinds {
        pale(entity, faith::short(world, &command(button.0)).is_some());
    }
    let chosen = command(choices.chosen);
    for entity in &buttons {
        pale(entity, faith::short(world, &chosen).is_some());
    }
    for (mut node, mut text, mut color) in &mut costs {
        node.display = shown;
        let (words, short) = faith::cost_line(world, &chosen).unwrap_or_default();
        text.0 = words;
        color.0 = if short { theme::BAD } else { theme::QUIET };
    }
}

fn show_choices(
    mut commands: Commands,
    choices: Res<Choices>,
    mut folded: Query<&mut Node, (With<Folded>, Without<Unfolded>)>,
    mut unfolded: Query<&mut Node, With<Unfolded>>,
    mut amounts: Query<&mut Text, (With<AmountText>, Without<AboutText>)>,
    mut abouts: Query<&mut Text, With<AboutText>>,
    kinds: Query<(Entity, &KindButton)>,
    horizons: Query<(Entity, &HorizonButton)>,
) {
    let shown = |show: bool| if show { Display::Flex } else { Display::None };
    for mut node in &mut folded {
        node.display = shown(!choices.open);
    }
    for mut node in &mut unfolded {
        node.display = shown(choices.open);
    }
    for mut text in &mut amounts {
        text.0 = choices.chosen.amount_text(choices.amount());
    }
    for mut text in &mut abouts {
        text.0 = choices.chosen.about().into();
    }
    let horizons = horizons.iter().map(|(e, b)| (e, b.0 == choices.horizon));
    let kinds = kinds.iter().map(|(e, b)| (e, b.0 == choices.chosen));
    for (entity, active) in horizons.chain(kinds) {
        if active {
            commands.entity(entity).insert(Active);
        } else {
            commands.entity(entity).remove::<Active>();
        }
    }
}

fn show_result(
    mut commands: Commands,
    what_if: Res<WhatIf>,
    mut images: ResMut<Assets<Image>>,
    holders: Query<Entity, With<ResultHolder>>,
) {
    for holder in &holders {
        commands.entity(holder).despawn_related::<Children>();
        if what_if.is_running() {
            spawn_running(&mut commands, holder);
        } else if let Some(result) = &what_if.result {
            spawn_result(&mut commands, &mut images, holder, result);
        }
    }
}

/// Something moving, so that a long look ahead does not seem stuck.
fn tick_dots(time: Res<Time<Real>>, mut texts: Query<&mut Text, With<Dots>>) {
    for mut text in &mut texts {
        let dots = ".".repeat(1 + (time.elapsed_secs() * 3.0) as usize % 3);
        text.set_if_neq(Text(format!("Looking ahead on a copy{dots}")));
    }
}

pub struct ActionsPlugin;

impl Plugin for ActionsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Choices>()
            .add_systems(Startup, spawn)
            .add_systems(
                Update,
                (
                    (
                        give_way.run_if(resource_changed::<Selection>),
                        fit_amounts,
                        show_choices.run_if(resource_changed::<Choices>),
                        show_prices.run_if(
                            resource_changed::<Choices>.or_else(resource_changed::<Timeline>),
                        ),
                    )
                        .chain(),
                    show_result.run_if(resource_changed::<WhatIf>),
                    tick_dots,
                )
                    .in_set(Phase::Show),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::{BridgePlugin, world_at};
    use kepler_sim::{Command, EventKind, Homeland, WithGods};

    fn app() -> App {
        let mut app = App::new();
        let mut timeline = Timeline::of(world_at(7, 2, [1, 1], 0, false));
        timeline.set_speed(0);
        app.add_plugins((MinimalPlugins, BridgePlugin, ActionsPlugin))
            .init_resource::<Assets<Image>>()
            .init_resource::<Selection>()
            .insert_resource(timeline);
        app.world_mut().spawn(Slot::Corner);
        app.update();
        app
    }

    /// The buttons with these words, top to bottom.
    fn buttons(app: &mut App, words: &str) -> Vec<Entity> {
        let world = app.world_mut();
        let mut found: Vec<Entity> = world
            .query_filtered::<(Entity, &Children), With<Button>>()
            .iter(world)
            .filter(|(_, children)| {
                children
                    .iter()
                    .any(|child| world.get::<Text>(child).is_some_and(|t| t.0 == words))
            })
            .map(|(entity, _)| entity)
            .collect();
        found.sort_by_key(|entity| entity.index());
        found
    }

    fn click(app: &mut App, words: &str, nth: usize) {
        let entity = buttons(app, words)[nth];
        app.world_mut().trigger(Activate { entity });
        app.update();
    }

    fn hash(app: &App) -> impl PartialEq + std::fmt::Debug + use<> {
        app.world().resource::<Timeline>().world().hash()
    }

    #[test]
    fn steppers_stop_at_their_limits() {
        for kind in KINDS {
            let Limits { min, max, .. } = kind.limits();
            let mut amount = kind.limits().start;
            (0..40).for_each(|_| amount = stepped(kind, amount, true));
            assert_eq!(amount, max);
            (0..40).for_each(|_| amount = stepped(kind, amount, false));
            assert_eq!(amount, min);
        }
        let mut app = app();
        (0..9).for_each(|_| click(&mut app, "+", 0));
        assert_eq!(app.world().resource::<Choices>().amounts[0], 5);
    }

    #[test]
    fn every_power_has_a_button_that_sends_its_command_and_selects_it() {
        let laid = ROWS.concat();
        for (at, kind) in KINDS.into_iter().enumerate() {
            assert_eq!(kind as usize, at, "the amounts are found by this number");
            assert_eq!(laid.iter().filter(|k| **k == kind).count(), 1, "{kind:?}");
        }
        let mut app = app();
        for kind in KINDS {
            click(&mut app, kind.name(), 0);
            click(&mut app, "+", 0);
            let raised = stepped(kind, kind.limits().start, true);
            let command = kind.command(raised);
            assert_eq!(command.check(), Ok(()), "{kind:?}");
            click(&mut app, "Do it", 0);
            let commands = &app.world().resource::<Timeline>().world().commands;
            let logged = *commands.last().unwrap();
            assert_eq!(logged.command, command);
            assert_eq!(
                *app.world().resource::<Selection>(),
                Selection::Event(logged.event)
            );
        }
    }

    #[test]
    fn what_if_answers_and_leaves_the_live_world_alone() {
        let mut app = app();
        let before = hash(&app);
        click(&mut app, "5 years", 0);
        click(&mut app, "What if?", 0);
        for _ in 0..2000 {
            if !app.world().resource::<WhatIf>().is_running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            app.update();
        }
        let result = app.world().resource::<WhatIf>().result.as_ref();
        let result = result.expect("an answer");
        assert_eq!(result.trial.command(), Command::Drought { years: 3 });
        assert_eq!((result.years, result.diff.rows.len()), (5, 60));
        assert_eq!(hash(&app), before);
        // Once the live world is changed, "as it is" is no longer true.
        click(&mut app, "Do it", 0);
        assert!(app.world().resource::<WhatIf>().result.is_none());
        click(&mut app, "What if?", 0);
        click(&mut app, "Do it", 0);
        assert!(!app.world().resource::<WhatIf>().is_running());
    }

    fn month(residents: i32, starved: i32, left: i32) -> MonthRow {
        MonthRow {
            tick: 0,
            residents,
            households: 0,
            away: 0,
            granary_grams: i64::from(residents) * 100_000,
            price: 10,
            soil_permille: 0,
            rain_um: 0,
            hungry: 0,
            births: 0,
            deaths: starved,
            starved,
            left,
            arrived: 0,
        }
    }

    #[test]
    fn table_and_sentence_come_from_the_numbers() {
        let rows =
            [(200, 0, 0, 190, 1, 4), (210, 1, 0, 150, 3, 20)].map(|(ra, sa, la, rb, sb, lb)| {
                DiffRow {
                    tick: 0,
                    a: month(ra, sa, la),
                    b: month(rb, sb, lb),
                }
            });
        let (a, b) = outcomes(&rows);
        let lines = table(a, b);
        assert_eq!(lines.each_ref().map(|l| l.changed), [150, 15, 10, 4, 24, 0]);
        assert_eq!(
            lines.each_ref().map(Line::difference),
            ["-60", "-6", "=", "+3", "+24", "="]
        );
        assert_eq!(
            verdict(5, a, b),
            "Over 5 years the sim counts 3 more deaths from hunger and 24 more people leaving; \
             the village ends with 60 fewer residents than if left alone."
        );
        assert!(verdict(5, a, a).contains("no difference"));
        let fuller = Outcome {
            granary_t: a.granary_t + 1,
            ..a
        };
        assert!(verdict(5, a, fuller).contains("as many residents as if left alone"));
    }

    #[test]
    fn with_gods_the_powers_show_their_price_and_what_is_short() {
        let mut app = app();
        assert!(!says(&mut app, "favour"), "free without gods");
        let moment = crate::bridge::Moment {
            years: 0,
            date: [5, 1],
            hour: 7,
            rain: false,
        };
        let sim = crate::bridge::world_among(Homeland::Valley, 7, moment, WithGods::On);
        let held = faith::held(sim.world()).expect("gods");
        let mut timeline = Timeline::of(sim);
        timeline.set_speed(0);
        app.insert_resource(timeline);
        app.update();
        // Three years of drought cost 750, far more than is in hand.
        let drought = Kind::Drought as usize;
        app.world_mut().resource_mut::<Choices>().amounts[drought] = 3;
        app.update();
        assert!(says(&mut app, "750 favour"));
        let line = format!("Costs 750 favour. You have {held}: {} short.", 750 - held);
        assert!(says(&mut app, &line), "{line}");
        let drought = buttons(&mut app, "Drought")[0];
        assert!(app.world().get::<Short>(drought).is_some(), "stands pale");
        let rain = buttons(&mut app, "Rain")[0];
        assert!(app.world().get::<Short>(rain).is_none());

        click(&mut app, "What if?", 0);
        assert!(!app.world().resource::<WhatIf>().is_running());
        click(&mut app, "Do it", 0);
        let Selection::Event(id) = *app.world().resource::<Selection>() else {
            panic!("the refusal is shown");
        };
        let world = app.world().resource::<Timeline>().world();
        let kind = &world.events.get(id).expect("logged").kind;
        assert!(matches!(kind, EventKind::PowerRefused { .. }), "{kind:?}");
    }

    #[test]
    fn a_forgotten_god_has_no_powers_left_and_is_told_why() {
        let mut app = app();
        // Lived through by the sim alone: in this world you are forgotten in
        // year 21 if you never act.
        let mut realm = kepler_sim::Realm::found_among(
            5,
            kepler_sim::Tradition::Living,
            kepler_sim::Roads::Open,
            WithGods::On,
        );
        realm.advance_on(4, 22 * kepler_sim::clock::YEAR);
        crate::bridge::install_realm(&mut app, realm, Homeland::Valley, 1);
        app.update();
        let mut timeline = app.world_mut().resource_mut::<Timeline>();
        timeline.set_speed(0);
        assert!(faith::gone(timeline.world()), "not forgotten");
        app.update();
        assert!(says(&mut app, faith::GONE));
        assert!(says(&mut app, "gone"));
        for name in ["Rain", "Drought"] {
            let button = buttons(&mut app, name)[0];
            assert!(app.world().get::<Short>(button).is_some(), "{name}");
        }
        let before = hash(&app);
        click(&mut app, "Do it", 0);
        click(&mut app, "What if?", 0);
        assert!(!app.world().resource::<WhatIf>().is_running());
        assert_eq!(hash(&app), before);
    }

    #[test]
    fn with_gods_the_powers_open_at_what_can_be_paid() {
        let mut app = app();
        let open = |app: &mut App| {
            app.world_mut().resource_mut::<Choices>().open = false;
            app.update();
            app.world_mut().resource_mut::<Choices>().open = true;
            app.update();
            app.world().resource::<Choices>().amounts
        };
        let free = open(&mut app);
        assert_eq!(free, KINDS.map(|kind| kind.limits().start));
        let moment = crate::bridge::Moment {
            years: 0,
            date: [5, 1],
            hour: 7,
            rain: false,
        };
        let sim = crate::bridge::world_among(Homeland::Valley, 7, moment, WithGods::On);
        let held = faith::held(sim.world()).expect("gods");
        app.insert_resource(Timeline::of(sim));
        for (kind, amount) in KINDS.into_iter().zip(open(&mut app)) {
            let Limits { min, max, step, .. } = kind.limits();
            let dear = |amount| {
                price(
                    &Trial {
                        power: kind,
                        amount,
                    }
                    .command(),
                ) > held
            };
            assert!((min..=max).contains(&amount));
            assert!(amount == min || !dear(amount), "{kind:?} {amount}");
            assert!(
                amount + step > max || dear(amount + step),
                "{kind:?} {amount}"
            );
        }
    }

    fn says(app: &mut App, words: &str) -> bool {
        let world = app.world_mut();
        let mut texts = world.query::<&Text>();
        texts.iter(world).any(|t| t.0.contains(words))
    }
}
