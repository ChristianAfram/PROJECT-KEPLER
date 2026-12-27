//! The event feed: what is happening in the valley, and why.
//!
//! Fills `Slot::Right`. Newest first under a date line, one sentence each
//! (`narrate::describe`) with a dot by kind. It is curated: weather, sowing and
//! harvests, the granary and price moves, births, marriages, deaths, moves,
//! households going short and commands. What floods is grouped by kind and day
//! ("5 households went short of food"). Filters: All, People, Food, Weather,
//! Player.
//!
//! A click selects `Selection::Event` (a group selects its first event) and
//! unfolds the reason under the row: the shortest chain through the cause graph
//! back to weather or a command, else first causes back to an event that has
//! none. A second click folds it away.
//!
//! Only events newer than the last one seen are read, at most [`KEEP`] rows are
//! kept and [`PAGE`] built at a time. While the player is scrolled down or
//! reading a chain the list holds still and offers the newer entries instead.

use std::collections::{BTreeMap, VecDeque};

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button, ScrollArea, observe};
use kepler_sim::clock::{DAY, Tick};
use kepler_sim::events::{DeathReason, LeaveReason, StockBand};
use kepler_sim::gods::{God, Verdict};
use kepler_sim::{Command, Event, EventId, EventKind, Far, World};

use super::faith;
use super::look::{self, Bare, Icon, Tip, icon, on_picture};
use super::stories::{Fresh, Herald, Want, Wanted};
use super::{Active, Selection, Slot, button, date_text, label, theme};
use crate::bridge::{Phase, Timeline};
use crate::moving::Leave;
use crate::moving::Travel;

/// Rows remembered.
const KEEP: usize = 200;
/// Rows built at first, and added by each "show older".
const PAGE: usize = 40;
/// Rows shown while the list is folded.
const LATEST: usize = 4;
/// Causes shown under a row before the middle of the chain is left out.
const MAX_STEPS: usize = 6;
/// The village thanks and blames all the time, and the rival gives often: the
/// same thing is news again only after so long.
const NEWS_QUIET: Tick = 180 * DAY;
/// `HOLD_OUT` of `kepler_sim::systems::faith`, which is not public, percent.
const GOOD_PART: usize = 20;
/// Of those, how many come from the root end when the chain is cut.
const ROOT_STEPS: usize = 2;

const FOOD: Color = Color::srgb(0.85, 0.74, 0.40);
const MOVING: Color = Color::srgb(0.72, 0.58, 0.88);
const BUILT: Color = Color::srgb(0.45, 0.78, 0.76);
const FIRE: Color = Color::srgb(1.0, 0.55, 0.18);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    People,
    Food,
    Weather,
    Player,
}

const FILTERS: [(Filter, &str); 5] = [
    (Filter::All, "All"),
    (Filter::People, "People"),
    (Filter::Food, "Food"),
    (Filter::Weather, "Weather"),
    (Filter::Player, "Player"),
];

/// The dot of a story, unlike any event's.
const STORY: Color = Color::srgb(0.40, 0.87, 0.80);

/// The colour of the dot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    Weather,
    Food,
    Hardship,
    Life,
    Moving,
    /// Ideas and works.
    Built,
    Fire,
    Player,
    /// What people make of the gods.
    Faith,
    /// A story of people that went on.
    Story,
}

impl Tone {
    fn color(self) -> Color {
        match self {
            Self::Weather => theme::RAIN,
            Self::Food => FOOD,
            Self::Hardship => theme::BAD,
            Self::Life => theme::GOOD,
            Self::Moving => MOVING,
            Self::Built => BUILT,
            Self::Fire => FIRE,
            Self::Player => theme::INK,
            Self::Faith => faith::FAITH,
            Self::Story => STORY,
        }
    }
}

/// Events of one group on one day share a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Short,
    WorkScarce,
    Born,
    Married,
    TakenIn,
    Died(DeathReason),
    Left(LeaveReason),
    Arrived,
    Returned,
    Burned,
    Rebuilt,
    /// The village thanks or blames a god.
    Credited(God, Verdict),
    /// The rival's gifts, which it makes often.
    RivalGift(Gift),
    /// From beyond the map. A village hall draws more than one at a time.
    Caravans,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gift {
    Grain,
    Silver,
    Rain,
    Idea,
}

/// `None` for a deed that is news every time: it hurts somebody, or is rare.
fn gift(command: &Command) -> Option<Gift> {
    match command {
        Command::GiftGrain { .. } => Some(Gift::Grain),
        Command::GiftMoney { .. } => Some(Gift::Silver),
        Command::Rain { .. } => Some(Gift::Rain),
        Command::Inspire { .. } => Some(Gift::Idea),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Class {
    tone: Tone,
    /// The filter besides All that shows it.
    topic: Filter,
    group: Option<Group>,
}

/// `None` for what the feed leaves out.
fn classify(kind: &EventKind) -> Option<Class> {
    use EventKind as K;
    let class = |tone, topic, group| Some(Class { tone, topic, group });
    match kind {
        K::WeatherTurned { .. }
        | K::HeavyRain { .. }
        | K::WinterCame { .. }
        | K::WinterEnded { .. } => class(Tone::Weather, Filter::Weather, None),
        K::FieldsSown { .. }
        | K::HarvestDone { .. }
        | K::FoodWon { .. }
        | K::CaravanSent { .. }
        | K::CaravanSold { .. }
        | K::CaravanHome { .. }
        | K::StockTurned {
            band: StockBand::Plenty,
            ..
        }
        | K::GranaryRecovered { .. }
        | K::PriceRose { .. }
        | K::PriceFell { .. } => class(Tone::Food, Filter::Food, None),
        K::GranaryLow { .. }
        | K::GranaryEmpty
        | K::StockTurned {
            band: StockBand::Scarce,
            ..
        } => class(Tone::Hardship, Filter::Food, None),
        K::CaravanCame { .. } => class(Tone::Food, Filter::Food, Some(Group::Caravans)),
        K::HouseholdShort { .. } => class(Tone::Hardship, Filter::Food, Some(Group::Short)),
        K::WorkScarce => class(Tone::Hardship, Filter::Food, Some(Group::WorkScarce)),
        K::Born => class(Tone::Life, Filter::People, Some(Group::Born)),
        K::Married => class(Tone::Life, Filter::People, Some(Group::Married)),
        K::CustomChanged { .. } => class(Tone::Life, Filter::People, None),
        K::TakenIn => class(Tone::Life, Filter::People, Some(Group::TakenIn)),
        K::Died { reason, .. } => class(Tone::Hardship, Filter::People, Some(Group::Died(*reason))),
        K::Left { reason } => class(Tone::Moving, Filter::People, Some(Group::Left(*reason))),
        K::Arrived { .. } => class(Tone::Moving, Filter::People, Some(Group::Arrived)),
        K::Returned { .. } => class(Tone::Moving, Filter::People, Some(Group::Returned)),
        K::SetOut { .. } | K::Settled { .. } | K::TurnedAway { .. } | K::SettlersCame { .. } => {
            class(Tone::Moving, Filter::People, None)
        }
        K::IdeaCame { .. }
        | K::WorkBegun { .. }
        | K::WorkFinished { .. }
        | K::WorkMended { .. } => class(Tone::Built, Filter::People, None),
        K::WorkWorn { .. } | K::WorkRuined { .. } => class(Tone::Hardship, Filter::People, None),
        K::LightningStruck { .. } => class(Tone::Fire, Filter::Weather, None),
        K::HouseBurned => class(Tone::Fire, Filter::People, Some(Group::Burned)),
        K::HouseRebuilt => class(Tone::Built, Filter::People, Some(Group::Rebuilt)),
        K::StoreBurned { .. } => class(Tone::Fire, Filter::Food, None),
        K::Healed => class(Tone::Life, Filter::People, None),
        K::Command(_)
        | K::PowerRefused {
            god: God::You, ..
        }
        | K::CommandRefused { .. }
        | K::LifeTaken
        | K::LifeLeft
        | K::LifeHandedOn { .. }
        | K::LineEnded => class(Tone::Player, Filter::Player, None),
        K::Credited { god, verdict, .. } => class(
            Tone::Faith,
            Filter::People,
            Some(Group::Credited(*god, *verdict)),
        ),
        K::RivalDeed(command) => class(
            Tone::Faith,
            Filter::People,
            gift(command).map(Group::RivalGift),
        ),
        K::GodForgotten { .. }
        | K::VillageFaithTurned { .. }
        | K::FeastHeld { .. }
        | K::ShrineBegun { .. }
        | K::ShrineFinished { .. }
        | K::ShrineRuined { .. } => class(Tone::Faith, Filter::People, None),
        K::FoodShared { .. } | K::Sheltered | K::FellInLove { .. } | K::FeudEnded { .. } => {
            class(Tone::Life, Filter::People, None)
        }
        K::FoodRefused | K::FellOut | K::FeudBegan { .. } | K::FeudTakenUp { .. } => {
            class(Tone::Hardship, Filter::People, None)
        }
        K::TaleBorn { .. }
        | K::TaleMadeUp { .. }
        | K::TaleHeard { .. }
        | K::TaleChanged { .. }
        | K::TaleTaught { .. }
        | K::TeachingSplit { .. }
        | K::RuinFound { .. } => class(Tone::Life, Filter::People, None),
        // The start of the story, under no topic of its own.
        K::Founding => class(Tone::Player, Filter::All, None),
        K::SoilTurned { .. }
        | K::RiverTurned { .. }
        | K::HouseholdFed
        | K::WorkReturned
        | K::WentHungry
        | K::HungerEnded
        | K::Weakened
        | K::Regained
        | K::CameOfAge { .. }
        | K::Retired
        | K::WayShown { .. }
        | K::FellIll
        | K::Recovered
        | K::GodCame { .. }
        | K::PowerPaid { .. }
        | K::Prayed { .. }
        | K::Thanked { .. }
        | K::OfferingMade { .. }
        | K::CameToBelieve { .. }
        | K::LostFaith { .. }
        | K::TalesMerged { .. }
        | K::TeachingRenewed { .. }
        | K::TaleForgotten { .. }
        | K::DreamPassedOver { .. }
        | K::Chosen { .. }
        | K::KeptCompany
        | K::Answered { .. }
        | K::TradeTaken { .. }
        | K::CustomKept { .. }
        // Told by the shrine's ruin, if it comes to that.
        | K::ShrineWorn { .. }
        | K::PowerRefused { .. }
        | K::Befriended
        | K::IdeaPassedOver { .. } => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    /// The event the row opens.
    first: EventId,
    tick: Tick,
    class: Class,
    events: usize,
    people: usize,
    /// Told by a coarser model; never mixed with what was simulated.
    approximate: bool,
    /// What a camp of a divided village credits to a god.
    camp_of: Option<EventId>,
}

#[derive(Resource, Default)]
struct Feed {
    /// Oldest first, so also ascending by `first`.
    rows: VecDeque<Row>,
    /// Events of the log already read.
    seen: usize,
    filter: Filter,
    /// Rows to build.
    limit: usize,
    /// The row whose causes are unfolded.
    open: Option<EventId>,
    /// While held, the newest row on screen.
    anchor: Option<EventId>,
    built: Option<Built>,
    /// The rows that tell of a story, by their event.
    stories: BTreeMap<EventId, Fresh>,
    /// Only the latest news, until the player wants more or opens a row.
    folded: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct Built {
    rows: Vec<Row>,
    open: Option<EventId>,
    older: bool,
}

impl Feed {
    fn read<'a>(&mut self, events: impl Iterator<Item = &'a Event>, residents: usize) {
        // So many of the village are news; it is the sim's line for a good part.
        let good_part = (residents * GOOD_PART / 100).max(2);
        for event in events {
            self.seen += 1;
            if let EventKind::Credited { what, .. } = event.kind
                && !event.people.is_empty()
            {
                // What one house thinks is on its page.
                if event.people.len() >= good_part && !self.told_of(event, what) {
                    let camp = Class {
                        tone: Tone::Faith,
                        topic: Filter::People,
                        group: None,
                    };
                    self.add(event, camp, Some(what));
                }
                continue;
            }
            if let Some(class) = classify(&event.kind)
                && !self.said_lately(event, class)
            {
                self.add(event, class, None);
            }
        }
    }

    /// Whether the other camp already has the row on this.
    fn told_of(&self, event: &Event, what: EventId) -> bool {
        let day = event.tick.div_euclid(DAY);
        let recent = self.rows.iter().rev();
        let mut today = recent.take_while(|row| row.tick.div_euclid(DAY) == day);
        today.any(|row| row.camp_of == Some(what))
    }

    /// A credit or a gift that the feed told of on an earlier day, not long ago.
    fn said_lately(&self, event: &Event, class: Class) -> bool {
        let Some(group @ (Group::Credited(..) | Group::RivalGift(_))) = class.group else {
            return false;
        };
        let today = event.tick.div_euclid(DAY);
        let recent = self.rows.iter().rev();
        let mut recent = recent.take_while(|row| event.tick - row.tick < NEWS_QUIET);
        recent.any(|row| row.class.group == Some(group) && row.tick.div_euclid(DAY) != today)
    }

    fn add(&mut self, event: &Event, class: Class, camp_of: Option<EventId>) {
        let day = event.tick.div_euclid(DAY);
        if class.group.is_some()
            && let Some(row) = self
                .rows
                .iter_mut()
                .rev()
                .take_while(|row| row.tick.div_euclid(DAY) == day)
                .find(|row| row.class.group == class.group && row.approximate == event.approximate)
        {
            row.events += 1;
            row.people += event.people.len();
            return;
        }
        self.rows.push_back(Row {
            first: event.id,
            tick: event.tick,
            class,
            events: 1,
            people: event.people.len(),
            approximate: event.approximate,
            camp_of,
        });
        // Nothing is dropped under the reader's eyes.
        while self.anchor.is_none() && self.open.is_none() && self.rows.len() > KEEP {
            // What the player did is never crowded out by what followed.
            let oldest = self
                .rows
                .iter()
                .position(|row| row.class.tone != Tone::Player);
            self.rows.remove(oldest.unwrap_or(0));
        }
    }

    /// A row of its own for a story, at the newest event of the log that has
    /// none.
    fn tell(&mut self, world: &World, story: Fresh) {
        let free = |id: &EventId| self.rows.binary_search_by_key(id, |r| r.first).is_err();
        let newest = (0..world.events.len() as u32).rev().map(EventId);
        let Some(event) = newest.filter(free).find_map(|id| world.events.get(id)) else {
            return;
        };
        let at = self.rows.partition_point(|r| r.first < event.id);
        let class = Class {
            tone: Tone::Story,
            topic: Filter::People,
            group: None,
        };
        let row = Row {
            first: event.id,
            tick: event.tick,
            class,
            events: 1,
            people: 0,
            approximate: false,
            camp_of: None,
        };
        self.rows.insert(at, row);
        self.stories.insert(event.id, story);
    }

    /// Rows of the current filter, newest first.
    fn matching(&self) -> impl Iterator<Item = &Row> {
        let filter = self.filter;
        self.rows
            .iter()
            .rev()
            .filter(move |row| filter == Filter::All || row.class.topic == filter)
    }

    fn is_folded(&self) -> bool {
        self.folded && self.open.is_none()
    }

    /// What should be on screen.
    fn view(&self) -> Built {
        if self.is_folded() {
            return Built {
                rows: self.rows.iter().rev().take(LATEST).copied().collect(),
                open: None,
                older: false,
            };
        }
        let anchor = self.anchor;
        let mut from_anchor = self
            .matching()
            .filter(|row| anchor.is_none_or(|newest| row.first <= newest));
        let rows = from_anchor.by_ref().take(self.limit).copied().collect();
        Built {
            rows,
            open: self.open,
            older: from_anchor.next().is_some(),
        }
    }

    /// Entries that arrived while the list was held.
    fn newer(&self) -> usize {
        if self.is_folded() {
            return 0;
        }
        self.anchor.map_or(0, |newest| {
            self.matching().take_while(|row| row.first > newest).count()
        })
    }

    fn choose(&mut self, filter: Filter) {
        self.filter = filter;
        self.limit = PAGE;
        self.anchor = None;
        self.open = None;
    }

    /// Unfold the causes of a row, or fold them again. The latest rows show what
    /// the filter hides, so it must not hide the one that was asked about.
    fn turn(&mut self, id: EventId) -> bool {
        let opens = self.open != Some(id);
        if opens && !self.matching().any(|row| row.first == id) {
            self.choose(Filter::All);
        }
        self.open = opens.then_some(id);
        opens
    }

    /// Unfold the row of an event chosen elsewhere, if it has one.
    fn reveal(&mut self, id: EventId) {
        if !self.rows.iter().any(|row| row.first == id) {
            return;
        }
        if !self.matching().any(|row| row.first == id) {
            self.choose(Filter::All);
        }
        let newest = self.matching().next().map(|row| row.first);
        let at = self.matching().position(|row| row.first == id);
        if let Some(at) = at {
            self.open = Some(id);
            self.anchor = newest;
            self.limit = self.limit.max(at + 1);
        }
    }
}

// ---- words -----------------------------------------------------------------

fn people(n: usize) -> String {
    if n == 1 {
        "1 person".into()
    } else {
        format!("{n} people")
    }
}

/// The line for several events of one group. Says only what their kinds say.
fn group_text(group: Group, events: usize, heads: usize, place: &str) -> String {
    match group {
        Group::Short => format!("{events} households went short of food"),
        Group::WorkScarce => {
            format!("{events} households found that work no longer paid for their food")
        }
        Group::Born => format!("{events} children were born"),
        Group::Burned => format!("{events} houses burned down"),
        Group::Rebuilt => format!("{events} houses stood again"),
        Group::Caravans => format!("{events} caravans sold the village grain"),
        Group::Married => format!("{events} couples married"),
        Group::TakenIn => format!("{} moved in with other households", people(heads)),
        Group::Died(reason) => match reason {
            DeathReason::Starvation => format!("{events} people starved"),
            DeathReason::Weakness => format!("{events} people died weakened by hunger"),
            DeathReason::OldAge => format!("{events} people died of old age"),
            DeathReason::Misfortune => format!("{events} people died of misfortune"),
            DeathReason::Fever => format!("{events} people died of the fever"),
        },
        Group::Left(reason) => {
            let why = match reason {
                LeaveReason::Hunger => "because of hunger",
                LeaveReason::NoWork => "because there was no work",
                LeaveReason::OwnWill => "of their own will",
            };
            format!("{events} households, {}, left {place} {why}", people(heads))
        }
        Group::Arrived => format!("{events} households, {}, arrived in {place}", people(heads)),
        Group::Returned => format!(
            "{events} households, {}, returned to {place}",
            people(heads)
        ),
        Group::RivalGift(gift) => {
            let what = match gift {
                Gift::Grain => "grain",
                Gift::Silver => "silver",
                Gift::Rain => "rain",
                Gift::Idea => "ideas",
            };
            format!("the rival god sent {what} {events} times")
        }
        Group::Credited(god, verdict) => {
            let did = match verdict {
                Verdict::Thanks => "thanked",
                Verdict::Blame => "blamed",
            };
            format!("the village {did} {} for {events} things", faith::name(god))
        }
    }
}

fn sentence(world: &World, event: &Event) -> String {
    let mut words = faith::told(world, event);
    if event.approximate {
        words += " (approximate)";
    }
    words
}

/// Both camps of a divided village in one line, if there are two.
fn divided(world: &World, row: &Row) -> Option<String> {
    let what = row.camp_of?;
    let log = world.events.iter().skip(row.first.index());
    let camps: Vec<(usize, God, Verdict)> = log
        .take_while(|e| e.tick == row.tick)
        .filter_map(|e| match e.kind {
            EventKind::Credited {
                what: of,
                god,
                verdict,
                ..
            } if of == what && !e.people.is_empty() => Some((e.people.len(), god, verdict)),
            _ => None,
        })
        .collect();
    let what = sentence(world, world.events.get(what)?);
    (camps.len() > 1).then(|| divided_words(&camps, &what))
}

fn divided_words(camps: &[(usize, God, Verdict)], what: &str) -> String {
    let said: Vec<String> = camps
        .iter()
        .map(|&(heads, god, verdict)| {
            let did = match verdict {
                Verdict::Thanks => "thanked",
                Verdict::Blame => "blamed",
            };
            format!("{heads} {did} {}", faith::name(god))
        })
        .collect();
    format!(
        "The village was divided: {} for this: {what}",
        said.join(", ")
    )
}

fn row_text(world: &World, row: &Row) -> Option<String> {
    if let Some(words) = divided(world, row) {
        return Some(words);
    }
    let place = world.homeland.profile().place;
    match row.class.group {
        Some(group) if row.events > 1 => {
            let mut words = group_text(group, row.events, row.people, place);

            if row.approximate {
                words += &format!(", away from {place} (approximate)");
            }
            Some(words)
        }
        _ => world.events.get(row.first).map(|e| sentence(world, e)),
    }
}

/// The line of causes under an event of the shown land, nearest first, ending at
/// a root. It may lead through other lands. The event itself is not part of it.
fn causes(timeline: &Timeline, id: EventId) -> Vec<Far> {
    let here = |event| Far {
        land: timeline.shown(),
        event,
    };
    if let Some(realm) = timeline.realm() {
        if let Some(chain) = realm.chain_to_outside_force(here(id)) {
            return chain.into_iter().skip(1).collect();
        }
        let first_cause = |at: &Far| realm.causes(*at).first().copied();
        return std::iter::successors(first_cause(&here(id)), first_cause).collect();
    }
    let events = &timeline.world().events;
    if let Some(chain) = events.chain_to_outside_force(id) {
        return chain.into_iter().skip(1).map(here).collect();
    }
    let first_cause = |id: &EventId| events.get(*id)?.causes.first().copied();
    std::iter::successors(first_cause(&id), first_cause)
        .map(here)
        .collect()
}

/// A chain cut to fit: the nearest causes, how many were left out, the root end.
fn cut<T>(chain: &[T]) -> (&[T], usize, &[T]) {
    if chain.len() <= MAX_STEPS {
        return (chain, 0, &[]);
    }
    let (near, rest) = chain.split_at(MAX_STEPS - ROOT_STEPS);
    let (skipped, root) = rest.split_at(rest.len() - ROOT_STEPS);
    (near, skipped.len(), root)
}

// ---- building --------------------------------------------------------------

/// Everything of the feed.
#[derive(Component)]
struct Body;

/// Folds and unfolds.
#[derive(Component)]
struct Head;

#[derive(Component)]
struct FilterBar;

#[derive(Component)]
struct List;

#[derive(Component)]
struct FilterButton(Filter);

#[derive(Component)]
struct RowButton(EventId);

#[derive(Component)]
struct StepButton(Far);

/// The part of a row that lights up under the pointer.
#[derive(Component)]
struct Face;

/// The words of a step, which light up under the pointer.
#[derive(Component)]
struct StepWords;

#[derive(Component)]
struct NewerButton;

#[derive(Component)]
struct NewerText;

#[derive(Component)]
struct OlderButton;

fn column(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(gap),
        flex_shrink: 0.0,
        ..default()
    }
}

/// A column that takes the width left over and lets its text wrap.
fn wrapping() -> Node {
    Node {
        flex_grow: 1.0,
        flex_shrink: 1.0,
        min_width: px(0),
        ..column(1.0)
    }
}

fn scroll_to_top(lists: &mut Query<&mut ScrollPosition, With<List>>) {
    for mut at in lists {
        at.y = 0.0;
    }
}

fn spawn_filters(commands: &mut Commands, parent: Entity) {
    let bar = commands
        .spawn((
            FilterBar,
            Node {
                column_gap: px(4),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    for (filter, name) in FILTERS {
        commands.spawn((
            button(name),
            FilterButton(filter),
            observe(
                move |_: On<Activate>,
                      mut feed: ResMut<Feed>,
                      mut lists: Query<&mut ScrollPosition, With<List>>| {
                    feed.choose(filter);
                    scroll_to_top(&mut lists);
                },
            ),
            ChildOf(bar),
        ));
    }
}

fn spawn_newer(commands: &mut Commands, parent: Entity) {
    commands.spawn((
        Button,
        Hovered::default(),
        NewerButton,
        Node {
            display: Display::None,
            padding: UiRect::axes(px(10), px(5)),
            border_radius: BorderRadius::all(px(5)),
            justify_content: JustifyContent::Center,
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(theme::BUTTON),
        children![(NewerText, label("", theme::BODY, theme::INK))],
        observe(
            |_: On<Activate>,
             mut feed: ResMut<Feed>,
             mut selection: ResMut<Selection>,
             mut lists: Query<&mut ScrollPosition, With<List>>| {
                if feed.open.take().is_some() {
                    *selection = Selection::None;
                }
                feed.anchor = None;
                scroll_to_top(&mut lists);
            },
        ),
        ChildOf(parent),
    ));
}

fn spawn(mut commands: Commands, slots: Query<(Entity, &Slot)>) {
    let Some((slot, _)) = slots.iter().find(|(_, slot)| **slot == Slot::Right) else {
        return;
    };
    let body = commands
        .spawn((
            Body,
            Node {
                width: percent(100),
                min_height: px(0),
                flex_shrink: 1.0,
                padding: UiRect::all(px(14)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(12)),
                ..column(theme::GAP)
            },
            BackgroundColor(Color::NONE),
            BorderColor::all(Color::NONE),
            BoxShadow::default(),
            ChildOf(slot),
        ))
        .id();
    commands.spawn((
        Head,
        Button,
        Hovered::default(),
        Tip("All of it, or only the latest", None),
        Bare,
        Node {
            align_items: AlignItems::Center,
            align_self: AlignSelf::FlexStart,
            column_gap: px(8),
            padding: UiRect::axes(px(8), px(4)),
            margin: UiRect::horizontal(px(-8)),
            border_radius: BorderRadius::all(px(7)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(theme::BUTTON),
        children![
            icon(Icon::List, 18.0, theme::INK),
            (
                label("What happened", theme::TITLE, theme::INK),
                on_picture()
            ),
        ],
        observe(
            |_: On<Activate>,
             mut feed: ResMut<Feed>,
             mut selection: ResMut<Selection>,
             mut lists: Query<&mut ScrollPosition, With<List>>| {
                feed.folded = !feed.is_folded();
                if feed.folded {
                    feed.anchor = None;
                    scroll_to_top(&mut lists);
                    if feed.open.take().is_some() {
                        *selection = Selection::None;
                    }
                }
            },
        ),
        ChildOf(body),
    ));
    spawn_filters(&mut commands, body);
    spawn_newer(&mut commands, body);
    commands.spawn((
        List,
        ScrollArea,
        Node {
            overflow: Overflow::scroll_y(),
            flex_shrink: 1.0,
            min_height: px(0),
            ..column(3.0)
        },
        ChildOf(body),
    ));
}

type Look = (
    &'static mut BackgroundColor,
    &'static mut BorderColor,
    &'static mut BoxShadow,
);

/// Folded there are no filters, and the picture shows through.
fn fold(
    feed: Res<Feed>,
    mut was: Local<Option<bool>>,
    mut bodies: Query<Look, With<Body>>,
    mut filters: Query<&mut Node, With<FilterBar>>,
) {
    let folded = feed.is_folded();
    if was.replace(folded) == Some(folded) {
        return;
    }
    for (mut fill, mut edge, mut shade) in &mut bodies {
        (fill.0, *shade) = if folded {
            (theme::PANEL.with_alpha(0.78), BoxShadow::default())
        } else {
            (theme::PANEL, look::shade())
        };
        *edge = BorderColor::all(theme::EDGE);
    }
    for mut node in &mut filters {
        node.display = if folded { Display::None } else { Display::Flex };
    }
}

fn open_row(
    click: On<Activate>,
    rows: Query<&RowButton>,
    mut feed: ResMut<Feed>,
    mut selection: ResMut<Selection>,
    wanted: Option<ResMut<Wanted>>,
) {
    let Ok(&RowButton(id)) = rows.get(click.entity) else {
        return;
    };
    if let Some(story) = feed.stories.get(&id) {
        if let Some(mut wanted) = wanted {
            wanted.0.push(Want::Read(story.key));
        }
        return;
    }
    *selection = if feed.turn(id) {
        Selection::Event(id)
    } else {
        Selection::None
    };
}

fn open_step(
    click: On<Activate>,
    steps: Query<&StepButton>,
    timeline: Res<Timeline>,
    mut travel: ResMut<Travel>,
    mut selection: ResMut<Selection>,
) {
    let Ok(&StepButton(at)) = steps.get(click.entity) else {
        return;
    };
    if at.land == timeline.shown() {
        *selection = Selection::Event(at.event);
    } else {
        travel.see(at.land, Selection::Event(at.event));
    }
}

fn spawn_row(
    commands: &mut Commands,
    parent: Entity,
    world: &World,
    row: &Row,
    story: Option<&Fresh>,
) {
    let told = story.map(|s| format!("A story: {}", s.title));
    let Some(words) = told.or_else(|| row_text(world, row)) else {
        return;
    };
    let id = row.first;
    // No `Hovered` on the button itself: the shared paint would fill every row,
    // which makes a wall of cards. The face inside lights up instead.
    commands.spawn((
        Button,
        RowButton(id),
        Node {
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.0,
            ..default()
        },
        children![(
            Face,
            Hovered::default(),
            Node {
                column_gap: px(8),
                padding: UiRect::axes(px(6), px(3)),
                border_radius: BorderRadius::all(px(5)),
                ..default()
            },
            BackgroundColor(Color::NONE),
            children![
                (
                    Node {
                        width: px(8),
                        height: px(8),
                        flex_shrink: 0.0,
                        margin: UiRect::top(px(4)),
                        border_radius: BorderRadius::all(px(4)),
                        ..default()
                    },
                    BackgroundColor(row.class.tone.color()),
                ),
                (
                    wrapping(),
                    children![(label(words, theme::BODY, theme::INK), on_picture())]
                ),
            ]
        )],
        observe(open_row),
        ChildOf(parent),
    ));
}

fn spawn_note(commands: &mut Commands, parent: Entity, words: String) {
    commands.spawn((
        label(words, theme::SMALL, theme::QUIET),
        Node {
            flex_shrink: 0.0,
            ..default()
        },
        ChildOf(parent),
    ));
}

fn spawn_step(commands: &mut Commands, parent: Entity, timeline: &Timeline, at: Far) {
    let Some(world) = timeline.world_of(at.land) else {
        return;
    };
    let Some(event) = world.events.get(at.event) else {
        return;
    };
    let wherever = if at.land == timeline.shown() {
        String::new()
    } else {
        format!("in {} ", at.land.profile().place)
    };
    let lead = if event.causes.is_empty() && event.kind.far_cause().is_none() {
        format!("it began {wherever}on")
    } else if wherever.is_empty() {
        "because, on".to_string()
    } else {
        format!("because, {wherever}on")
    };
    commands.spawn((
        Button,
        StepButton(at),
        Node {
            flex_shrink: 0.0,
            ..default()
        },
        children![(
            Hovered::default(),
            wrapping(),
            children![
                label(
                    format!("{lead} {}", date_text(event.tick)),
                    theme::SMALL,
                    theme::QUIET
                ),
                (
                    StepWords,
                    label(sentence(world, event), theme::BODY, theme::INK)
                ),
            ]
        )],
        observe(open_step),
        ChildOf(parent),
    ));
}

/// The reason for a row, walked out of the cause graph.
fn spawn_why(commands: &mut Commands, parent: Entity, timeline: &Timeline, row: &Row) {
    let world = timeline.world();
    let block = commands
        .spawn((
            Node {
                margin: UiRect::left(px(11)),
                padding: UiRect::new(px(12), px(4), px(3), px(6)),
                border: UiRect::left(px(2)),
                ..column(6.0)
            },
            BorderColor::all(theme::ACTIVE),
            ChildOf(parent),
        ))
        .id();
    let Some(event) = world.events.get(row.first) else {
        return;
    };
    if row.events > 1 {
        let words = format!("The first of them: {}", sentence(world, event));
        spawn_note(commands, block, words);
    }
    let chain = causes(timeline, row.first);
    if chain.is_empty() {
        let words = "Nothing came before this.".to_string();
        spawn_note(commands, block, words);
        return;
    }
    let lines = event.causes.len() + usize::from(event.kind.far_cause().is_some());
    if lines > 1 {
        let words = format!("One of {lines} lines of causes:");
        spawn_note(commands, block, words);
    }
    let (near, skipped, root) = cut(&chain);
    for id in near {
        spawn_step(commands, block, timeline, *id);
    }
    if skipped > 0 {
        let words = format!("... {skipped} more steps in between ...");
        spawn_note(commands, block, words);
    }
    for id in root {
        spawn_step(commands, block, timeline, *id);
    }
}

fn spawn_list(
    commands: &mut Commands,
    list: Entity,
    timeline: &Timeline,
    built: &Built,
    stories: &BTreeMap<EventId, Fresh>,
) {
    let world = timeline.world();
    if built.rows.is_empty() {
        spawn_note(commands, list, "Nothing of this kind lately.".into());
    }
    let mut day = None;
    for row in &built.rows {
        let this = row.tick.div_euclid(DAY);
        if day.replace(this) != Some(this) {
            commands.spawn((
                label(date_text(row.tick), theme::SMALL, theme::SOFT),
                on_picture(),
                Node {
                    margin: UiRect::top(px(4)),
                    flex_shrink: 0.0,
                    ..default()
                },
                ChildOf(list),
            ));
        }
        spawn_row(commands, list, world, row, stories.get(&row.first));
        if built.open == Some(row.first) {
            spawn_why(commands, list, timeline, row);
        }
    }
    if built.older {
        commands.spawn((
            button("Show older"),
            OlderButton,
            observe(|_: On<Activate>, mut feed: ResMut<Feed>| feed.limit += PAGE),
            ChildOf(list),
        ));
    }
}

// ---- running ---------------------------------------------------------------

/// Another land has another log. The filter is the player's and stays.
fn leave(mut feed: ResMut<Feed>, mut lists: Query<&mut ScrollPosition, With<List>>) {
    let filter = feed.filter;
    feed.choose(filter);
    feed.rows.clear();
    feed.stories.clear();
    feed.seen = 0;
    feed.built = None;
    scroll_to_top(&mut lists);
}

/// Put the stories that the year's end brought into the news.
fn announce(timeline: Res<Timeline>, mut herald: ResMut<Herald>, mut feed: ResMut<Feed>) {
    if herald.0.is_empty() {
        return;
    }
    for story in herald.0.drain(..) {
        feed.tell(timeline.world(), story);
    }
}

fn read(timeline: Res<Timeline>, mut feed: ResMut<Feed>) {
    let events = &timeline.world().events;
    if events.len() < feed.seen {
        feed.rows.clear();
        feed.seen = 0;
    }
    if events.len() > feed.seen {
        let seen = feed.seen;
        feed.read(events.iter().skip(seen), timeline.world().residents.len());
    }
}

fn follow(
    timeline: Res<Timeline>,
    selection: Res<Selection>,
    mut feed: ResMut<Feed>,
    mut lists: Query<&mut ScrollPosition, With<List>>,
) {
    match *selection {
        Selection::Event(id) => {
            // A step of the open chain keeps that chain open.
            let at = Far {
                land: timeline.shown(),
                event: id,
            };
            let within = feed
                .open
                .is_some_and(|open| open == id || causes(&timeline, open).contains(&at));
            if !within {
                feed.reveal(id);
                if feed.anchor == Some(id) {
                    scroll_to_top(&mut lists);
                }
            }
        }
        _ => feed.open = None,
    }
}

fn refresh(
    mut commands: Commands,
    timeline: Res<Timeline>,
    mut feed: ResMut<Feed>,
    list: Query<(Entity, &ScrollPosition, Option<&Children>), With<List>>,
) {
    let Ok((list, scroll, children)) = list.single() else {
        return;
    };
    let held = scroll.y > 1.0 || feed.open.is_some();
    if !held {
        feed.anchor = None;
    } else if feed.anchor.is_none() {
        feed.anchor = feed
            .built
            .as_ref()
            .and_then(|built| built.rows.first())
            .map(|row| row.first);
    }
    let view = feed.view();
    if feed.built.as_ref() == Some(&view) {
        return;
    }
    for child in children.into_iter().flatten() {
        commands.entity(*child).despawn();
    }
    spawn_list(&mut commands, list, &timeline, &view, &feed.stories);
    feed.built = Some(view);
}

fn show_newer(
    feed: Res<Feed>,
    mut buttons: Query<&mut Node, With<NewerButton>>,
    mut texts: Query<&mut Text, With<NewerText>>,
) {
    let newer = feed.newer();
    let display = if newer > 0 {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut buttons {
        if node.display != display {
            node.display = display;
        }
    }
    for mut text in &mut texts {
        let entries = if newer == 1 { "entry" } else { "entries" };
        text.set_if_neq(Text(format!("Show {newer} newer {entries}")));
    }
}

fn mark_filter(
    mut commands: Commands,
    feed: Res<Feed>,
    buttons: Query<(Entity, &FilterButton, Has<Active>)>,
) {
    for (entity, button, active) in &buttons {
        match (button.0 == feed.filter, active) {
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

/// Hover feedback for rows and steps.
fn light(
    mut faces: Query<(&Hovered, &mut BackgroundColor), (With<Face>, Changed<Hovered>)>,
    steps: Query<(&Hovered, &Children), (Without<Face>, Changed<Hovered>)>,
    mut words: Query<&mut TextColor, With<StepWords>>,
) {
    for (hovered, mut fill) in &mut faces {
        let tone = if hovered.get() {
            theme::HOVER
        } else {
            Color::NONE
        };
        fill.set_if_neq(BackgroundColor(tone));
    }
    for (hovered, children) in &steps {
        let tone = if hovered.get() {
            theme::ACTIVE
        } else {
            theme::INK
        };
        for child in children {
            if let Ok(mut color) = words.get_mut(*child) {
                color.set_if_neq(TextColor(tone));
            }
        }
    }
}

pub struct FeedPlugin;

impl Plugin for FeedPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Feed {
            limit: PAGE,
            folded: true,
            ..default()
        })
        .init_resource::<Travel>()
        .add_systems(Startup, spawn)
        .add_systems(Leave, leave)
        .add_systems(
            Update,
            (
                read.run_if(resource_changed::<Timeline>),
                follow.run_if(resource_changed::<Selection>),
                announce.run_if(resource_exists::<Herald>),
                refresh,
                (show_newer, mark_filter, light, fold),
            )
                .chain()
                .in_set(Phase::Show),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::realm_in;
    use crate::bridge::world_at;
    use kepler_sim::Homeland;
    use kepler_sim::clock::YEAR;
    use kepler_sim::gods::Feeling;
    use kepler_sim::{Sim, Tradition, WithGods, WorkKind};

    fn fed(world: &World) -> Feed {
        let mut feed = Feed {
            limit: PAGE,
            ..default()
        };
        feed.read(world.events.iter(), world.residents.len());
        feed
    }

    fn crisis() -> Sim {
        world_at(7, 27, [5, 1], 7, false)
    }

    #[test]
    fn floods_become_one_line_and_noise_is_left_out() {
        let sim = crisis();
        let world = sim.world();
        let feed = fed(world);
        assert_eq!(feed.seen, world.events.len());
        assert!(feed.rows.len() <= KEEP);
        assert!(feed.rows.iter().any(|row| row.events > 1));
        let mut groups = std::collections::HashSet::new();
        for row in &feed.rows {
            let kind = &world.events.get(row.first).expect("event").kind;
            assert!(classify(kind).is_some());
            if let Some(group) = row.class.group {
                let day = row.tick.div_euclid(DAY);
                let key = format!("{day} {group:?} {}", row.approximate);
                assert!(groups.insert(key), "{group:?} twice");
            }
        }
        assert!(classify(&EventKind::WentHungry).is_none());
        assert_eq!(
            group_text(Group::Short, 5, 0, "the valley"),
            "5 households went short of food"
        );
    }

    #[test]
    fn filters_show_their_own_and_player_commands_are_kept() {
        let mut sim = Sim::new(7);
        let command = sim.apply(Command::GiftGrain { tons: 5 });
        sim.advance(30 * YEAR);
        let mut feed = fed(sim.world());
        assert_eq!(feed.rows.len(), KEEP);
        feed.choose(Filter::Player);
        assert!(feed.matching().any(|row| row.first == command));
        for (filter, _) in FILTERS.into_iter().skip(1) {
            feed.choose(filter);
            assert!(feed.matching().all(|row| row.class.topic == filter));
        }
    }

    #[test]
    fn a_folded_row_opens_whatever_the_filter_was() {
        let mut feed = fed(crisis().world());
        feed.folded = true;
        let latest = feed.view().rows;
        for (filter, _) in FILTERS {
            for row in &latest {
                feed.choose(filter);
                assert!(feed.turn(row.first));
                let view = feed.view();
                assert_eq!(view.open, Some(row.first));
                assert!(view.rows.iter().any(|r| r.first == row.first));
                assert!(!feed.turn(row.first));
            }
        }
    }

    #[test]
    fn every_chain_ends_at_a_root() {
        let sim = crisis();
        let timeline = Timeline::of(sim);
        let world = timeline.world();
        for row in &fed(world).rows {
            let chain = causes(&timeline, row.first);
            let last = chain.last().map_or(row.first, |at| at.event);
            assert!(world.events.get(last).expect("event").causes.is_empty());
        }
    }

    /// Families and caravans come because of what happened where they are from.
    #[test]
    fn chains_lead_through_other_lands() {
        let moment = crate::bridge::Moment {
            years: 8,
            date: [1, 1],
            hour: 0,
            rain: false,
        };
        let mut timeline = Timeline::of_realm(realm_in(Homeland::Valley, 5, moment));
        let mut over_a_border = 0;
        for land in Homeland::ALL {
            timeline.show(land);
            for row in &fed(timeline.world()).rows {
                let chain = causes(&timeline, row.first);
                let last = chain.last().copied().unwrap_or(Far {
                    land,
                    event: row.first,
                });
                let realm = timeline.realm().expect("four lands");
                assert!(realm.causes(last).is_empty(), "{land}: {last}");
                over_a_border += usize::from(chain.iter().any(|at| at.land != land));
            }
        }
        assert!(over_a_border > 10, "{over_a_border}");
    }

    #[test]
    fn long_chains_are_cut_in_the_middle() {
        let chain: Vec<_> = (0..50).rev().map(EventId).collect();
        let (near, skipped, root) = cut(&chain);
        assert_eq!(near.len() + root.len(), MAX_STEPS);
        assert_eq!(skipped, chain.len() - MAX_STEPS);
        assert_eq!(root.last(), Some(&EventId(0)));
        assert_eq!(cut(&chain[..MAX_STEPS]).1, 0);
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Timeline::of(crisis()))
            .init_resource::<Selection>()
            .add_plugins(FeedPlugin);
        app.world_mut().spawn(Slot::Right);
        app.update();
        app
    }

    fn unfolded() -> App {
        let mut app = app();
        click::<Head>(&mut app, |_| true);
        app
    }

    fn click<C: Component>(app: &mut App, wanted: impl Fn(&C) -> bool) {
        let world = app.world_mut();
        let entity = world
            .query::<(Entity, &C)>()
            .iter(world)
            .find(|(_, c)| wanted(c))
            .map(|(entity, _)| entity)
            .expect("button");
        world.trigger(Activate { entity });
        app.update();
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&C>().iter(world).count()
    }

    #[test]
    fn folded_it_shows_the_latest_until_more_is_asked_for() {
        let mut app = app();
        assert_eq!(count::<RowButton>(&mut app), LATEST);
        let newest = app.world().resource::<Feed>().rows.back().unwrap().first;
        click::<RowButton>(&mut app, |b| b.0 == newest);
        assert!(count::<RowButton>(&mut app) > LATEST, "with its causes");
        click::<RowButton>(&mut app, |b| b.0 == newest);
        assert_eq!(count::<RowButton>(&mut app), LATEST);
        // It keeps up by itself.
        app.world_mut().resource_mut::<Timeline>().skip(YEAR);
        app.update();
        let view = app.world().resource::<Feed>().view();
        assert!(view.rows[0].first > newest);
        click::<Head>(&mut app, |_| true);
        assert_eq!(count::<RowButton>(&mut app), PAGE);
        click::<Head>(&mut app, |_| true);
        assert_eq!(count::<RowButton>(&mut app), LATEST);
    }

    #[test]
    fn clicks_open_close_filter_and_page() {
        let mut app = unfolded();
        assert_eq!(count::<RowButton>(&mut app), PAGE);

        let row = app.world().resource::<Feed>().view().rows[3].first;
        click::<RowButton>(&mut app, |b| b.0 == row);
        assert_eq!(*app.world().resource::<Selection>(), Selection::Event(row));
        let steps = count::<StepButton>(&mut app);
        assert!((1..=MAX_STEPS).contains(&steps), "{steps}");

        let step = causes(app.world().resource::<Timeline>(), row)[0];
        click::<StepButton>(&mut app, |b| b.0 == step);
        assert_eq!(
            *app.world().resource::<Selection>(),
            Selection::Event(step.event)
        );
        assert_eq!(app.world().resource::<Feed>().open, Some(row));

        click::<RowButton>(&mut app, |b| b.0 == row);
        assert_eq!(*app.world().resource::<Selection>(), Selection::None);
        assert_eq!(count::<StepButton>(&mut app), 0);

        click::<OlderButton>(&mut app, |_| true);
        assert_eq!(count::<RowButton>(&mut app), 2 * PAGE);

        click::<FilterButton>(&mut app, |b| b.0 == Filter::Weather);
        let view = app.world().resource::<Feed>().view();
        assert!(view.rows.iter().all(|r| r.class.topic == Filter::Weather));
        assert_eq!(count::<RowButton>(&mut app), view.rows.len());
    }

    #[test]
    fn a_held_list_stays_put_and_offers_the_newer_entries() {
        let mut app = unfolded();
        let top = app.world().resource::<Feed>().view().rows[0].first;
        let world = app.world_mut();
        world
            .query_filtered::<&mut ScrollPosition, With<List>>()
            .single_mut(world)
            .expect("list")
            .y = 100.0;
        app.update();
        app.world_mut().resource_mut::<Timeline>().skip(YEAR);
        app.update();
        let feed = app.world().resource::<Feed>();
        assert_eq!(feed.view().rows[0].first, top);
        assert!(feed.newer() > 0);
        click::<NewerButton>(&mut app, |_| true);
        assert_eq!(app.world().resource::<Feed>().newer(), 0);
    }

    #[test]
    fn an_open_chain_survives_ten_years() {
        for filter in [Filter::All, Filter::Food] {
            let mut app = unfolded();
            click::<FilterButton>(&mut app, |b| b.0 == filter);
            let row = app.world().resource::<Feed>().view().rows[0].first;
            click::<RowButton>(&mut app, |b| b.0 == row);
            for _ in 0..10 {
                app.world_mut().resource_mut::<Timeline>().skip(YEAR);
                app.update();
            }
            let feed = app.world().resource::<Feed>();
            assert_eq!(feed.view().rows[0].first, row);
            assert!(feed.newer() > 0 && feed.rows.len() > KEEP);
            assert!(count::<StepButton>(&mut app) > 0);
            click::<NewerButton>(&mut app, |_| true);
            app.world_mut().resource_mut::<Timeline>().skip(YEAR);
            app.update();
            assert_eq!(app.world().resource::<Feed>().rows.len(), KEEP);
        }
    }

    #[test]
    fn works_fires_and_healings_are_told_and_fires_of_a_day_share_a_row() {
        let event = |n: u32, tick, kind| Event {
            id: EventId(n),
            tick,
            kind,
            causes: Vec::new(),
            people: Vec::new(),
            household: None,
            approximate: false,
        };
        let (work, nth) = (WorkKind::Mill, 0);
        let events = [
            event(0, 0, EventKind::HouseBurned),
            event(1, 1, EventKind::HouseBurned),
            event(2, 2, EventKind::StoreBurned { grams: 5 }),
            event(3, 3, EventKind::HouseBurned),
            event(4, DAY, EventKind::IdeaCame { work }),
            event(5, DAY, EventKind::WorkFinished { work, nth, days: 9 }),
            event(6, DAY, EventKind::Healed),
            event(7, DAY, EventKind::HouseRebuilt),
        ];
        let mut feed = Feed::default();
        feed.read(events.iter(), 200);
        let rows: Vec<_> = feed.rows.iter().map(|r| (r.events, r.class.tone)).collect();
        assert_eq!(
            rows,
            [
                (3, Tone::Fire),
                (1, Tone::Fire),
                (1, Tone::Built),
                (1, Tone::Built),
                (1, Tone::Life),
                (1, Tone::Built),
            ]
        );
        assert_eq!(group_text(Group::Burned, 3, 0, ""), "3 houses burned down");
        assert_eq!(
            group_text(Group::Caravans, 2, 0, ""),
            "2 caravans sold the village grain"
        );
    }

    #[test]
    fn a_command_shows_on_top_with_its_chain() {
        let mut app = app();
        let id = app
            .world_mut()
            .resource_mut::<Timeline>()
            .command(Command::Drought { years: 3 });
        *app.world_mut().resource_mut::<Selection>() = Selection::Event(id);
        app.update();
        let feed = app.world().resource::<Feed>();
        assert_eq!((feed.view().rows[0].first, feed.open), (id, Some(id)));
        assert_eq!(feed.newer(), 0);
    }

    #[test]
    fn deaths_far_away_have_their_own_marked_row() {
        let mut sim = Sim::new(7);
        sim.advance(60 * YEAR);
        let world = sim.world();
        let mut feed = Feed::default();
        let mut far = 0;
        // In parts, because a feed keeps only its last rows.
        for event in world.events.iter() {
            feed.read(std::iter::once(event), world.residents.len());
            let Some(row) = feed.rows.back() else {
                continue;
            };
            let first = world.events.get(row.first).expect("event");
            assert_eq!(first.approximate, row.approximate);
            if event.approximate && row.events > 1 && row.approximate {
                far += 1;
                let words = row_text(world, row).expect("words");
                assert!(words.ends_with("(approximate)"), "{words}");
            }
        }
        assert!(far > 0, "seed 7 has such days");
    }

    #[test]
    fn news_of_faith_has_its_own_colour_and_private_thoughts_are_left_out() {
        let sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        let mut event = sim
            .world()
            .events
            .get(EventId(0))
            .expect("founding")
            .clone();
        let credit = EventKind::Credited {
            what: EventId(0),
            god: God::You,
            verdict: Verdict::Thanks,
            right: true,
        };
        event.kind = credit.clone();
        let mut feed = Feed::default();
        feed.read([&event].into_iter(), 200);
        assert_eq!(feed.rows.len(), 1);
        assert_eq!(feed.rows[0].class.tone, Tone::Faith);
        assert_eq!(Tone::Faith.color(), faith::FAITH);
        // One person's thought is on their page only.
        let mut feed = Feed::default();
        event.people = vec![sim.world().residents[0]];
        feed.read([&event].into_iter(), 200);
        assert!(feed.rows.is_empty());
        assert_eq!(feed.seen, 1);

        let lost = EventKind::LostFaith { god: God::You };
        assert!(classify(&lost).is_none());
        let ruin = EventKind::ShrineRuined {
            shrine: 0,
            god: God::You,
            built_of: Feeling::Trust,
        };
        assert_eq!(classify(&ruin).map(|c| c.tone), Some(Tone::Faith));
        let group = Group::Credited(God::Rival, Verdict::Blame);
        let words = group_text(group, 3, 0, "");
        assert_eq!(words, "the village blamed the rival god for 3 things");
    }

    #[test]
    fn faith_is_news_but_not_most_of_the_news() {
        let mut sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        sim.advance(8 * YEAR);
        let mut feed = Feed::default();
        feed.read(sim.world().events.iter(), sim.world().residents.len());
        let faith = |row: &&Row| row.class.tone == Tone::Faith;
        let of_faith = feed.rows.iter().filter(faith).count();
        assert!(of_faith > 0, "silence");
        let all = feed.rows.len();
        assert!(of_faith * 3 <= all, "{of_faith} of {all}");
    }

    #[test]
    fn a_story_has_a_row_and_a_colour_of_its_own() {
        let mut sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        sim.advance(YEAR);
        let world = sim.world();
        let mut feed = Feed::default();
        feed.read(world.events.iter(), world.residents.len());
        let rows = feed.rows.len();
        let story = Fresh {
            title: "Ada and Bo".into(),
            key: EventId(0),
        };
        feed.tell(world, story.clone());
        assert_eq!(feed.rows.len(), rows + 1);
        let ascending = feed.rows.iter().map(|r| r.first).collect::<Vec<_>>();
        assert!(ascending.windows(2).all(|w| w[0] < w[1]));
        let row = feed
            .rows
            .iter()
            .find(|r| feed.stories.contains_key(&r.first));
        assert_eq!(row.expect("told").class.tone, Tone::Story);
        assert_ne!(Tone::Story.color(), Tone::Faith.color());
    }

    #[test]
    fn both_camps_of_a_divided_village_are_one_piece_of_news() {
        let sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        let founding = sim.world().events.get(EventId(0)).expect("founding");
        let camp = |n: u32, god, heads: usize| {
            let mut event = founding.clone();
            event.id = EventId(n);
            event.people = sim.world().residents[..heads].to_vec();
            event.kind = EventKind::Credited {
                what: EventId(0),
                god,
                verdict: Verdict::Thanks,
                right: true,
            };
            event
        };
        let split = [camp(1, God::You, 41), camp(2, God::Rival, 40)];
        let mut feed = Feed::default();
        feed.read(split.iter(), 200);
        assert_eq!(feed.rows.len(), 1, "one row for both");
        assert_eq!(feed.rows[0].class.tone, Tone::Faith);
        // A house's view is not the village's news.
        let mut feed = Feed::default();
        feed.read([camp(1, God::You, 39)].iter(), 200);
        assert!(feed.rows.is_empty());
        let both = [
            (41, God::You, Verdict::Thanks),
            (27, God::Rival, Verdict::Blame),
        ];
        assert_eq!(
            divided_words(&both, "Rain fell."),
            "The village was divided: 41 thanked you, 27 blamed the rival god for this: Rain fell."
        );
    }
}
