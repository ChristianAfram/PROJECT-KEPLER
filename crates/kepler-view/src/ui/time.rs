//! Date, vital signs and time controls.
//!
//! Top bar: date and hour over season, weather and temperature; the lands; then
//! residents, days of food in the granary, grain price and hungry count, each
//! with its change since about a month ago and coloured only when something is
//! wrong. Clicking the residents figure selects the village.
//!
//! Bottom bar: pause and speeds, the rate in words, and jumps of a day, a month
//! and a year that run the same systems headless and then say for a few seconds
//! what happened. Space toggles pause, 1-4 choose speeds.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, observe};
use kepler_sim::clock::{DAY, MONTH, Season, Tick, YEAR};
use kepler_sim::ledger::Food;
use kepler_sim::world::{BASE_PRICE, MonthRow, Regime, StoreBand};
use kepler_sim::{Event, EventKind, World};

use super::look::{Bare, Icon, Tip, icon, icon_button, on_picture};
use super::{Active, Selection, Slot, button, date_text, label, lands, panel, theme};
use crate::bridge::{Phase, SPEEDS, Timeline};
use crate::keys::{Act, Acts};
use crate::moving::{Leave, Travel, forget, on_arrival};
use crate::sky::{snowiness, sun_direction};

/// Cloud cover above which the sky reads as cloudy.
const CLOUDY: f64 = 0.4;
/// A price this far above normal is a problem, percent of the base price.
const DEAR_PERCENT: i64 = 150;
/// Losing this share of the residents in a month is a problem, percent.
const EXODUS_PERCENT: i64 = 3;
/// Smaller losses than this are ordinary deaths, whatever the share.
const EXODUS_MIN: i64 = 3;
/// How long the outcome of a skip stays up, real seconds.
const REPORT_SECONDS: f64 = 9.0;

const SPEED_KEYS: [Act; 4] = [Act::Speed1, Act::Speed2, Act::Speed3, Act::Speed4];
const SKIPS: [(&str, &str, Tick); 3] = [
    ("Day", "1 day on", DAY),
    ("Month", "1 month on", MONTH),
    ("Year", "1 year on", YEAR),
];
const SPEED_ICONS: [Icon; 5] = [
    Icon::Pause,
    Icon::Speed1,
    Icon::Speed2,
    Icon::Speed3,
    Icon::Speed4,
];
/// Room for the rate, so that the bar does not change its width with it.
const RATE_WIDTH: f32 = 116.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Vital {
    Residents,
    Granary,
    Price,
    Hungry,
}

const VITALS: [Vital; 4] = [
    Vital::Residents,
    Vital::Granary,
    Vital::Price,
    Vital::Hungry,
];

/// Which piece of text an entity shows.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Date,
    Hour,
    Season,
    Sky,
    Temperature,
    Value(Vital),
    Unit(Vital),
    Trend(Vital),
    Rate,
}

/// The picture beside the words for the sky or a vital sign.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Emblem {
    Sky,
    Vital(Vital),
}

/// Where the buttons of [`super::tools`] go.
#[derive(Component)]
pub(super) struct ToolRow;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    Speed(u32),
    Skip(usize),
}

/// What the last skip brought, and when to take it down.
#[derive(Resource, Default)]
struct Report {
    text: String,
    until: f64,
}

#[derive(Component)]
struct ReportPanel;

#[derive(Component)]
struct ReportText;

// ---- words -----------------------------------------------------------------

fn season_text(season: Season) -> &'static str {
    match season {
        Season::Spring => "spring",
        Season::Summer => "summer",
        Season::Autumn => "autumn",
        Season::Winter => "winter",
    }
}

/// The words agree with what the sky shows: sun only while it is up, and snow
/// when what falls is drawn as snow.
fn sky_text(world: &World) -> (&'static str, Color) {
    let weather = &world.weather;
    let raining = weather.rain_um_h > 0;
    let snow = snowiness(world.homeland, weather.temperature_c) >= 0.5;
    let sun = sun_direction(world.tick as f64).y > 0.0;
    match (weather.regime == Regime::Drought, raining) {
        (true, true) if snow => ("snow in drought", theme::BAD),
        (true, true) => ("rain in drought", theme::BAD),
        (true, false) => ("drought", theme::BAD),
        (false, true) if snow => ("snow", theme::RAIN),
        (false, true) => ("rain", theme::RAIN),
        _ if weather.cloud > CLOUDY => ("cloud", theme::INK),
        _ if sun => ("sun", theme::INK),
        _ => ("clear", theme::INK),
    }
}

fn sky_icon(world: &World) -> Icon {
    let (words, _) = sky_text(world);
    match words {
        "drought" => Icon::Drought,
        "sun" => Icon::Sun,
        "clear" => Icon::Moon,
        "cloud" => Icon::Cloud,
        words if words.starts_with("snow") => Icon::Snow,
        _ => Icon::Rain,
    }
}

fn rate_text(speed: u32) -> String {
    if speed == 0 {
        return "Paused".into();
    }
    // At 1x one sim minute passes each real second: an hour a minute.
    let (amount, unit) = if speed < 24 {
        (speed, "hour")
    } else {
        ((speed + 12) / 24, "day")
    };
    let plural = if amount == 1 { "" } else { "s" };
    format!("{amount} {unit}{plural} a minute")
}

// ---- vital signs -----------------------------------------------------------

/// The month end closest to a month ago, if there is one near enough.
fn month_ago(months: &[MonthRow], now: Tick) -> Option<&MonthRow> {
    let then = now - MONTH;
    months
        .iter()
        .rev()
        .take(3)
        .min_by_key(|row| (row.tick - then).abs())
        .filter(|row| (row.tick - then).abs() < MONTH)
}

/// Change as a signed number; nothing when there is none.
fn trend_text(change: i64, suffix: &str) -> String {
    match change {
        0 => String::new(),
        _ => format!("{change:+}{suffix}"),
    }
}

fn exodus(now: i64, before: i64) -> bool {
    let lost = before - now;
    lost >= EXODUS_MIN && lost * 100 >= before * EXODUS_PERCENT
}

struct Sign {
    value: String,
    unit: &'static str,
    /// Empty while there is no month to compare with.
    trend: String,
    wrong: bool,
}

fn sign(world: &World, vital: Vital) -> Sign {
    let before = month_ago(&world.months, world.tick);
    let (value, unit, trend, wrong) = match vital {
        Vital::Residents => {
            let now = world.residents.len() as i64;
            let then = before.map(|row| i64::from(row.residents));
            (
                now.to_string(),
                "residents",
                then.map(|then| trend_text(now - then, "")),
                then.is_some_and(|then| exodus(now, then)),
            )
        }
        // Nobody to feed, so no number of days.
        Vital::Granary if world.residents.is_empty() => {
            let tons = world.food.balance(Food::Granary) as f64 / 1e6;
            (format!("{tons:.0} t"), "of food", None, false)
        }
        Vital::Granary => {
            let need = world.daily_need().max(1);
            let days = world.food.balance(Food::Granary) / need;
            (
                days.to_string(),
                "days of food",
                before.map(|row| trend_text(days - row.granary_grams / need, "")),
                // The sim's own judgement: will it last until the harvest?
                world.economy.store_band != StoreBand::Ample,
            )
        }
        Vital::Price => {
            let price = world.economy.price;
            (
                format!("{price}p"),
                "a kg of grain",
                before.map(|row| trend_text(price - row.price, "p")),
                price * 100 >= BASE_PRICE * DEAR_PERCENT,
            )
        }
        Vital::Hungry => {
            let now = world
                .residents
                .iter()
                .filter(|p| world.person(**p).hungry.is_some())
                .count() as i64;
            (
                now.to_string(),
                "hungry",
                before.map(|row| trend_text(now - i64::from(row.hungry), "")),
                now > 0,
            )
        }
    };
    Sign {
        value,
        unit,
        trend: trend.unwrap_or_default(),
        wrong,
    }
}

/// With a capital, as a word that stands alone.
fn raised(words: &str) -> String {
    let mut chars = words.chars();
    let first = chars.next().into_iter().flat_map(char::to_uppercase);
    first.chain(chars).collect()
}

/// The words and colour of one piece of the bars.
fn field(timeline: &Timeline, which: Field) -> (String, Color) {
    let world = timeline.world();
    let date = timeline.date();
    let tone = |wrong: bool, calm: Color| if wrong { theme::BAD } else { calm };
    match which {
        Field::Date => (date_text(world.tick), theme::INK),
        Field::Hour => (format!("{:02}:00", date.hour), theme::SOFT),
        Field::Season => (raised(season_text(date.season())), theme::SOFT),
        Field::Sky => {
            let (words, color) = sky_text(world);
            (raised(words), color)
        }
        Field::Temperature => (
            // Adding zero turns -0 into 0.
            format!("{:.0} \u{b0}C", world.weather.temperature_c.round() + 0.0),
            theme::SOFT,
        ),
        Field::Value(vital) => {
            let sign = sign(world, vital);
            (sign.value, tone(sign.wrong, theme::INK))
        }
        Field::Unit(vital) => {
            let sign = sign(world, vital);
            (sign.unit.into(), tone(sign.wrong, theme::SOFT))
        }
        Field::Trend(vital) => (sign(world, vital).trend, theme::SOFT),
        Field::Rate => (rate_text(timeline.speed()), theme::QUIET),
    }
}

/// What happened during a skip, counted from the events it logged.
fn summary<'a>(span: &str, events: impl Iterator<Item = &'a Event>) -> String {
    let (mut born, mut died, mut left, mut came) = (0, 0, 0, 0);
    let mut harvest = None;
    for event in events {
        let people = event.people.len();
        match event.kind {
            EventKind::Born => born += people,
            // Deaths far away are not the valley's.
            EventKind::Died { .. } if !event.approximate => died += people,
            EventKind::Left { .. } => left += people,
            EventKind::Arrived { .. } | EventKind::Returned { .. } | EventKind::Settled { .. } => {
                came += people;
            }
            EventKind::HarvestDone { grams, .. } => *harvest.get_or_insert(0) += grams,
            _ => {}
        }
    }
    let mut words = format!("{span}: {born} born, {died} died, {left} left");
    if came > 0 {
        words += &format!(", {came} arrived");
    }
    if let Some(grams) = harvest {
        words += &format!(", harvest {:.0} t", grams as f64 / 1e6);
    }
    words
}

// ---- building --------------------------------------------------------------

fn text(which: Field, size: f32) -> impl Bundle {
    (
        which,
        label("", size, theme::INK),
        TextLayout::no_wrap(),
        on_picture(),
    )
}

fn row(gap: f32) -> Node {
    Node {
        align_items: AlignItems::Center,
        column_gap: px(gap),
        ..default()
    }
}

fn column() -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        ..default()
    }
}

/// A figure with its picture before it and what it counts below.
fn words_of(vital: Vital) -> impl Bundle {
    let picture = match vital {
        Vital::Residents => Icon::People,
        Vital::Granary => Icon::Grain,
        Vital::Price => Icon::Coin,
        Vital::Hungry => Icon::Bowl,
    };
    (
        row(9.0),
        children![
            (Emblem::Vital(vital), icon(picture, 22.0, theme::SOFT)),
            (
                column(),
                children![
                    (
                        row(6.0),
                        children![
                            text(Field::Value(vital), theme::TITLE),
                            text(Field::Trend(vital), theme::SMALL),
                        ],
                    ),
                    text(Field::Unit(vital), theme::SMALL),
                ],
            ),
        ],
    )
}

fn spawn_vital(commands: &mut Commands, parent: Entity, vital: Vital) {
    if vital != Vital::Residents {
        commands.spawn((words_of(vital), ChildOf(parent)));
        return;
    }
    // A button whose words are one level down, so that the shared button paint
    // leaves their warning colour alone.
    commands.spawn((
        bevy::ui_widgets::Button,
        Hovered::default(),
        Tip("The village", None),
        Bare,
        Node {
            padding: UiRect::axes(px(10), px(2)),
            margin: UiRect::horizontal(px(-10)),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        BackgroundColor(theme::BUTTON),
        children![words_of(vital)],
        observe(|_: On<Activate>, mut selection: ResMut<Selection>| {
            *selection = Selection::Village;
        }),
        ChildOf(parent),
    ));
}

/// Three parts of equal room, so that the lands stand in the middle whatever
/// the figures say.
fn spawn_top(commands: &mut Commands, slot: Entity) {
    let part = |justify_content: JustifyContent, grow: f32| Node {
        justify_content,
        flex_grow: grow,
        flex_basis: if grow > 0.0 { px(0) } else { auto() },
        ..row(22.0)
    };
    let line = commands
        .spawn((
            Node {
                width: percent(100),
                ..row(20.0)
            },
            ChildOf(slot),
        ))
        .id();
    let when = commands
        .spawn((part(JustifyContent::FlexStart, 1.0), ChildOf(line)))
        .id();
    spawn_when(commands, when);
    commands.spawn((
        lands::LandRow,
        part(JustifyContent::Center, 0.0),
        ChildOf(line),
    ));
    let vitals = commands
        .spawn((part(JustifyContent::FlexEnd, 1.0), ChildOf(line)))
        .id();
    for vital in VITALS {
        spawn_vital(commands, vitals, vital);
    }
    commands.spawn((ToolRow, row(4.0), ChildOf(vitals)));
}

fn spawn_when(commands: &mut Commands, parent: Entity) {
    commands.spawn((
        column(),
        children![
            (
                row(14.0),
                children![text(Field::Date, 24.0), text(Field::Hour, 24.0)]
            ),
            (
                row(7.0),
                children![
                    (Emblem::Sky, icon(Icon::Sun, 16.0, theme::SOFT)),
                    text(Field::Sky, theme::BODY),
                    text(Field::Temperature, theme::BODY),
                    text(Field::Season, theme::BODY),
                ]
            ),
        ],
        ChildOf(parent),
    ));
}

fn spawn_speed(commands: &mut Commands, parent: Entity, index: usize) {
    let speed = SPEEDS[index];
    let (words, act) = match index {
        0 => ("Stop time", Act::Pause),
        1 => ("An hour a minute", SPEED_KEYS[0]),
        2 => ("Five hours a minute", SPEED_KEYS[1]),
        3 => ("A day a minute", SPEED_KEYS[2]),
        _ => ("Four days a minute", SPEED_KEYS[3]),
    };
    commands.spawn((
        icon_button(SPEED_ICONS[index], 20.0),
        Tip(words, Some(act)),
        Control::Speed(speed),
        observe(move |_: On<Activate>, mut timeline: ResMut<Timeline>| {
            timeline.set_speed(speed);
        }),
        ChildOf(parent),
    ));
}

fn spawn_skip(commands: &mut Commands, parent: Entity, index: usize) {
    let (name, span, ticks) = SKIPS[index];
    let words = ["Let a day pass", "Let a month pass", "Let a year pass"][index];
    commands.spawn((
        button(name),
        Tip(words, None),
        Control::Skip(index),
        observe(
            move |_: On<Activate>,
                  mut timeline: ResMut<Timeline>,
                  mut report: ResMut<Report>,
                  time: Res<Time<Real>>| {
                let before = timeline.world().events.len();
                timeline.skip(ticks);
                report.text = summary(span, timeline.world().events.iter().skip(before));
                report.until = time.elapsed_secs_f64() + REPORT_SECONDS;
            },
        ),
        ChildOf(parent),
    ));
}

fn spawn_bottom(commands: &mut Commands, slot: Entity) {
    let stack = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                row_gap: px(8),
                ..column()
            },
            ChildOf(slot),
        ))
        .id();
    commands.spawn((
        ReportPanel,
        Node {
            display: Display::None,
            ..default()
        },
        children![(
            panel(),
            children![(
                ReportText,
                label("", theme::BODY, theme::INK),
                TextLayout::no_wrap()
            )]
        )],
        ChildOf(stack),
    ));
    let bar = commands.spawn((panel(), ChildOf(stack))).id();
    commands.entity(bar).entry::<Node>().and_modify(|mut node| {
        node.padding = UiRect::axes(px(8), px(6));
        node.border_radius = BorderRadius::all(px(14));
    });
    let line = commands.spawn((row(6.0), ChildOf(bar))).id();
    let speeds = commands.spawn((row(2.0), ChildOf(line))).id();
    for index in 0..SPEEDS.len() {
        spawn_speed(commands, speeds, index);
    }
    commands.spawn((
        Node {
            width: px(RATE_WIDTH),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![text(Field::Rate, theme::SMALL)],
        ChildOf(line),
    ));
    commands.spawn((
        Node {
            margin: UiRect::right(px(2)),
            ..default()
        },
        children![icon(Icon::Skip, 16.0, theme::QUIET)],
        ChildOf(line),
    ));
    let skips = commands.spawn((row(4.0), ChildOf(line))).id();
    for index in 0..SKIPS.len() {
        spawn_skip(commands, skips, index);
    }
}

fn spawn(mut commands: Commands, slots: Query<(Entity, &Slot)>) {
    for (entity, slot) in &slots {
        match slot {
            Slot::Top => spawn_top(&mut commands, entity),
            Slot::Bottom => spawn_bottom(&mut commands, entity),
            _ => {}
        }
    }
}

// ---- running ---------------------------------------------------------------

fn keys(acts: Acts, mut timeline: ResMut<Timeline>) {
    if acts.just(Act::Pause) {
        timeline.toggle_pause();
    }
    for (act, speed) in SPEED_KEYS.iter().zip(&SPEEDS[1..]) {
        if acts.just(*act) {
            timeline.set_speed(*speed);
        }
    }
}

fn write(timeline: Res<Timeline>, mut texts: Query<(&Field, &mut Text, &mut TextColor)>) {
    for (which, mut text, mut color) in &mut texts {
        let (words, tone) = field(&timeline, *which);
        text.set_if_neq(Text(words));
        color.set_if_neq(TextColor(tone));
    }
}

fn picture(timeline: Res<Timeline>, mut emblems: Query<(&Emblem, &mut ImageNode)>) {
    let world = timeline.world();
    for (which, mut image) in &mut emblems {
        let (picture, tone) = match which {
            Emblem::Sky => {
                let (_, tone) = sky_text(world);
                (Some(sky_icon(world).image()), tone)
            }
            Emblem::Vital(vital) if sign(world, *vital).wrong => (None, theme::BAD),
            Emblem::Vital(_) => (None, theme::SOFT),
        };
        if image.color != tone {
            image.color = tone;
        }
        if let Some(picture) = picture.filter(|p| *p != image.image) {
            image.image = picture;
        }
    }
}

fn mark_speed(
    mut commands: Commands,
    timeline: Res<Timeline>,
    buttons: Query<(Entity, &Control, Has<Active>)>,
) {
    for (entity, control, active) in &buttons {
        let Control::Speed(speed) = *control else {
            continue;
        };
        match (speed == timeline.speed(), active) {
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

fn show_report(
    time: Res<Time<Real>>,
    report: Res<Report>,
    mut panels: Query<&mut Node, With<ReportPanel>>,
    mut texts: Query<&mut Text, With<ReportText>>,
) {
    let up = !report.text.is_empty() && time.elapsed_secs_f64() < report.until;
    let display = if up { Display::Flex } else { Display::None };
    for mut node in &mut panels {
        if node.display != display {
            node.display = display;
        }
    }
    if report.is_changed() {
        for mut text in &mut texts {
            text.set_if_neq(Text(report.text.clone()));
        }
    }
}

pub struct TimePlugin;

impl Plugin for TimePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Report>()
            .init_resource::<Travel>()
            .add_systems(Leave, forget::<Report>);
        on_arrival(app, lands::spawn)
            .add_systems(
                Update,
                (
                    lands::keys.in_set(Phase::Input),
                    lands::mark.in_set(Phase::Show),
                ),
            )
            .add_systems(Startup, (spawn, lands::spawn).chain())
            .add_systems(Update, keys.in_set(Phase::Input))
            .add_systems(
                Update,
                (
                    (write, picture, mark_speed).run_if(resource_changed::<Timeline>),
                    show_report,
                )
                    .in_set(Phase::Show),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kepler_sim::Sim;
    use kepler_sim::clock::HOUR;
    use kepler_sim::{Homeland, Realm};

    #[test]
    fn dates_read_as_words() {
        let at = |tick| date_text(tick);
        assert_eq!(at(0), "1 January, year 1");
        assert_eq!(at(11 * YEAR + 2 * MONTH + 13 * DAY), "14 March, year 12");
        assert_eq!(at(YEAR - 1), "30 December, year 1");
    }

    #[test]
    fn every_speed_has_its_rate_in_words() {
        assert_eq!(
            SPEEDS.map(rate_text),
            [
                "Paused",
                "1 hour a minute",
                "5 hours a minute",
                "1 day a minute",
                "4 days a minute",
            ]
        );
    }

    #[test]
    fn trends_and_warnings() {
        assert_eq!(trend_text(0, "p"), "");
        assert_eq!(trend_text(12, "p"), "+12p");
        assert_eq!(trend_text(-3, ""), "-3");
        assert!(exodus(190, 200));
        assert!(!exodus(198, 200), "two deaths are not an exodus");
        assert!(!exodus(297, 300), "one percent is not an exodus");
        assert!(!exodus(210, 200));

        let mut sim = Sim::new(7);
        let founding = sign(sim.world(), Vital::Residents);
        assert_eq!(founding.trend, "", "no month to compare with yet");
        for vital in VITALS {
            assert!(!sign(sim.world(), vital).wrong, "{vital:?} at the founding");
        }
        sim.advance(3 * MONTH + 10 * DAY);
        let world = sim.world();
        let then = month_ago(&world.months, world.tick).expect("a row");
        assert_eq!(then.tick, 2 * MONTH);
        let change = world.residents.len() as i64 - i64::from(then.residents);
        assert_eq!(sign(world, Vital::Residents).trend, trend_text(change, ""));
    }

    fn app() -> App {
        let mut app = App::new();
        app.insert_resource(Timeline::of(Sim::new(7)))
            .init_resource::<Selection>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Time<Real>>()
            .add_plugins(TimePlugin);
        app.world_mut().spawn(Slot::Top);
        app.world_mut().spawn(Slot::Bottom);
        app.update();
        app
    }

    fn press(app: &mut App, entity: Entity) {
        app.world_mut().trigger(Activate { entity });
        app.update();
    }

    fn control(app: &mut App, wanted: Control) -> Entity {
        app.world_mut()
            .query::<(Entity, &Control)>()
            .iter(app.world())
            .find_map(|(e, c)| (*c == wanted).then_some(e))
            .expect("the button")
    }

    fn timeline(app: &App) -> &Timeline {
        app.world().resource::<Timeline>()
    }

    fn shown(app: &mut App, wanted: Field) -> String {
        app.world_mut()
            .query::<(&Field, &Text)>()
            .iter(app.world())
            .find_map(|(f, t)| (*f == wanted).then(|| t.0.clone()))
            .expect("the field")
    }

    #[test]
    fn buttons_and_keys_drive_the_clock() {
        let mut app = app();
        for speed in SPEEDS {
            let button = control(&mut app, Control::Speed(speed));
            press(&mut app, button);
            assert_eq!(timeline(&app).speed(), speed);
            assert_eq!(shown(&mut app, Field::Rate), rate_text(speed));
            assert!(app.world().entity(button).contains::<Active>());
            let mut active = app.world_mut().query::<&Active>();
            assert_eq!(active.iter(app.world()).count(), 1);
        }
        for (index, (_, span, ticks)) in SKIPS.into_iter().enumerate() {
            let before = timeline(&app).world().tick;
            let button = control(&mut app, Control::Skip(index));
            press(&mut app, button);
            assert_eq!(timeline(&app).world().tick, before + ticks);
            let report = &app.world().resource::<Report>().text;
            assert!(report.starts_with(span), "{report}");
        }
        let key = |app: &mut App, code| {
            let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.reset_all();
            input.press(code);
            app.update();
        };
        key(&mut app, KeyCode::Digit2);
        assert_eq!(timeline(&app).speed(), 5);
        key(&mut app, KeyCode::Space);
        assert_eq!(timeline(&app).speed(), 0);
        key(&mut app, KeyCode::Space);
        assert_eq!(timeline(&app).speed(), 5);
    }

    #[test]
    fn residents_figure_selects_the_village() {
        let mut app = app();
        let button = app
            .world_mut()
            .query_filtered::<Entity, (With<bevy::ui_widgets::Button>, Without<Control>)>()
            .single(app.world())
            .expect("one other button");
        press(&mut app, button);
        assert_eq!(*app.world().resource::<Selection>(), Selection::Village);
        assert_eq!(shown(&mut app, Field::Date), "1 January, year 1");
    }

    #[test]
    fn a_year_summary_counts_what_happened() {
        let mut sim = Sim::new(7);
        sim.advance(YEAR);
        let words = summary("1 year on", sim.world().events.iter());
        assert!(words.starts_with("1 year on: "), "{words}");
        assert!(words.contains("harvest"), "{words}");
    }

    #[test]
    fn a_skip_reports_what_became_of_the_residents() {
        let mut realm = Realm::found(7, Default::default(), Default::default());
        for _ in 0..40 {
            let before = realm.clone();
            realm.advance_on(4, YEAR);
            for (world, before) in realm.lands().iter().zip(before.lands()) {
                let seen = before.events.len();
                let words = summary("1 year on", world.events.iter().skip(seen));
                let number = |of: &str| -> i64 {
                    let mut before = words.split([' ', ',']).filter(|w| !w.is_empty());
                    let mut last = "0";
                    before
                        .find_map(|w| {
                            let found = (w == of).then_some(last);
                            last = w;
                            found
                        })
                        .map_or(0, |n| n.parse().expect("a number"))
                };
                let change = number("born") - number("died") - number("left") + number("arrived");
                let grown = world.residents.len() as i64 - before.residents.len() as i64;
                assert_eq!(grown, change, "{}: {words}", world.homeland);
            }
        }
    }

    #[test]
    fn the_words_for_the_sky_agree_with_the_picture() {
        for land in Homeland::ALL {
            let mut sim = Sim::found(land, 7);
            let mut seen = std::collections::BTreeSet::new();
            for _ in 0..(3 * YEAR / HOUR) {
                sim.advance(HOUR);
                let world = sim.world();
                let (words, _) = sky_text(world);
                seen.insert(words);
                let up = sun_direction(world.tick as f64).y > 0.0;
                assert!(words != "sun" || up, "{}", date_text(world.tick));
                let snowy = snowiness(land, world.weather.temperature_c) >= 0.5;
                assert!(words != "rain" || !snowy);
            }
            assert!(["sun", "clear", "rain"].iter().all(|w| seen.contains(w)));
            assert_eq!(seen.contains("snow"), land != Homeland::Desert, "{land}");
        }
    }

    #[test]
    fn an_empty_valley_counts_no_days() {
        let mut sim = Sim::new(7);
        for _ in 0..40 {
            sim.apply(kepler_sim::Command::Drought { years: 5 });
            sim.advance(YEAR);
            if sim.world().residents.is_empty() {
                break;
            }
        }
        sim.apply(kepler_sim::Command::GiftGrain { tons: 20 });
        assert!(sim.world().residents.is_empty());
        let sign = sign(sim.world(), Vital::Granary);
        assert_eq!((sign.value.as_str(), sign.unit), ("20 t", "of food"));
    }
}
