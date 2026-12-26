//! What a page of the inspector says, as plain data: no entities here.
//!
//! Everything is read from the world or counted from its event log. Nothing is
//! inferred: where the sim records no reason or no state, the page says so.

use std::collections::{BTreeMap, HashMap};
use std::mem::{Discriminant, discriminant};

use kepler_sim::clock::{Date, MONTH, Tick, YEAR};
use kepler_sim::customs::CustomKind;
use kepler_sim::events::EventLog;
use kepler_sim::gods::{God, price};
use kepler_sim::ledger::{Food, Money};
use kepler_sim::life;
use kepler_sim::narrate::grouped;
use kepler_sim::people::{Activity, HouseholdStatus, MAX, Occupation, Person, Place, Status};
use kepler_sim::realm::Found;
use kepler_sim::road::{Journey, Load};
use kepler_sim::works::{Work, WorkKind};
use kepler_sim::world::{MonthRow, RiverBand, SoilBand};
use kepler_sim::{
    Command, Event, EventId, EventKind, Far, Homeland, HouseholdId, Mark, PersonId, Realm, World,
};

use super::super::{Selection, date_text, faith};
use super::work::{self, Deed};
use super::{bonds, creed};
use crate::settlement::projects;

/// Rows of a history built at first, and added by "show older".
pub const PAGE: usize = 30;
/// Up to this many consequences are listed one by one.
const LIST_ALL: usize = 8;
/// Beyond that they are grouped by kind, and at most this many groups shown.
const MAX_GROUPS: usize = 8;
/// People named on an event page.
const MAX_PEOPLE: usize = 10;
/// Caravans and families under way on the village page.
const MAX_JOURNEYS: usize = 8;
/// Months of history in the village charts.
const CHART_MONTHS: usize = (20 * YEAR / MONTH) as usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Ink,
    Good,
    Bad,
}

/// A part of a page that is shut until asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Family,
    Life,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Series {
    Residents,
    Granary,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(String),
    Note(String),
    Text(String, Tone),
    /// A line that selects something else.
    Link {
        /// Small print above, usually the date.
        lead: Option<String>,
        words: String,
        to: Selection,
    },
    /// One tie of a person: who, what they are to each other, and why.
    Bond {
        what: String,
        name: String,
        person: PersonId,
        why: String,
        event: EventId,
    },
    Fact {
        name: &'static str,
        value: String,
        tone: Tone,
    },
    /// A line that leads into another land.
    FarLink {
        lead: String,
        words: String,
        land: Homeland,
        to: Selection,
    },
    Bar {
        name: &'static str,
        permille: i32,
        tone: Tone,
    },
    Chart {
        series: Series,
        values: Vec<f32>,
        caption: String,
    },
    /// Trust and fear of one god over the months, permille.
    FaithChart {
        trust: Vec<f32>,
        fear: Vec<f32>,
        caption: String,
    },
    /// The "show older" button.
    More,
    /// A heading that opens and shuts what follows it, up to `FoldEnd`.
    Fold(Section, String),
    FoldEnd,
    /// A row of buttons for what the page is of.
    Deeds(Vec<Deed>),
    /// Take up a life, or not.
    Begin(Command),
    /// The second press that a strike asks for, or not.
    Confirm(Command),
    /// One thing that can be whispered.
    Choice {
        command: Command,
        title: String,
        about: &'static str,
    },
    /// Leaves a choice unmade.
    Cancel,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub title: String,
    pub subtitle: String,
    /// Whether there is a figure on the land to keep the camera on.
    pub follow: bool,
    pub blocks: Vec<Block>,
}

/// The event log turned round: what each event led to, and what happened to
/// each household. Only events not seen before are read.
#[derive(Default)]
pub struct Index {
    seen: usize,
    effects: HashMap<EventId, Vec<EventId>>,
    households: HashMap<HouseholdId, Vec<EventId>>,
    /// What happened to each work, by kind and number of its kind.
    works: BTreeMap<(WorkKind, u32), Vec<EventId>>,
    /// Lightning on a work, by its place in the list of works.
    struck: HashMap<u32, Vec<EventId>>,
    /// By land: how much of its log is read for what events here led to there.
    seen_afar: [usize; 4],
    afar: HashMap<EventId, Vec<Far>>,
    /// By god: when the village was told how its trust and fear had turned.
    turned: [Vec<(Tick, i32, i32)>; 2],
    /// What happened to each shrine, by its place in the list of shrines.
    shrines: HashMap<u32, Vec<EventId>>,
}

impl Index {
    pub fn update(&mut self, events: &EventLog) {
        if events.len() < self.seen {
            *self = Self::default();
        }
        for event in events.iter().skip(self.seen) {
            for cause in &event.causes {
                self.effects.entry(*cause).or_default().push(event.id);
            }
            if let Some(home) = event.household {
                self.households.entry(home).or_default().push(event.id);
            }
            if let Some(work) = work_of(&event.kind) {
                self.works.entry(work).or_default().push(event.id);
            }
            if let EventKind::LightningStruck {
                mark: Mark::Work(at),
            }
            | EventKind::Command(Command::Strike { at: Mark::Work(at) }) = event.kind
            {
                self.struck.entry(at).or_default().push(event.id);
            }
            match event.kind {
                EventKind::VillageFaithTurned {
                    god, trust, fear, ..
                } => self.turned[god as usize].push((event.tick, trust, fear)),
                EventKind::ShrineBegun { shrine, .. }
                | EventKind::ShrineFinished { shrine, .. }
                | EventKind::ShrineWorn { shrine, .. }
                | EventKind::ShrineRuined { shrine, .. }
                | EventKind::FeastHeld {
                    shrine: Some(shrine),
                    ..
                } => self.shrines.entry(shrine).or_default().push(event.id),
                _ => {}
            }
        }
        self.seen = events.len();
    }

    /// Read the logs of the other lands for effects of what happened in `shown`.
    pub fn update_afar(&mut self, realm: &Realm, shown: Homeland) {
        for world in realm.lands().iter().filter(|w| w.homeland != shown) {
            let seen = &mut self.seen_afar[world.homeland as usize];
            for event in world.events.iter().skip(*seen) {
                if let Some(cause) = event.kind.far_cause().filter(|c| c.land == shown) {
                    self.afar.entry(cause.event).or_default().push(Far {
                        land: world.homeland,
                        event: event.id,
                    });
                }
            }
            *seen = world.events.len();
        }
    }

    fn afar(&self, id: EventId) -> &[Far] {
        self.afar.get(&id).map_or(&[], Vec::as_slice)
    }

    /// Events that name this one as a cause, oldest first.
    pub fn effects(&self, id: EventId) -> &[EventId] {
        self.effects.get(&id).map_or(&[], Vec::as_slice)
    }

    /// The history of a work, oldest first; `at` is its place in the list.
    pub fn work(&self, work: &Work, at: u32) -> Vec<EventId> {
        let own = self.works.get(&(work.kind, work.nth));
        let struck = self.struck.get(&at);
        let mut all: Vec<EventId> = own.into_iter().chain(struck).flatten().copied().collect();
        all.sort_unstable();
        all
    }

    pub(super) fn turned(&self, god: God) -> &[(Tick, i32, i32)] {
        &self.turned[god as usize]
    }

    /// Oldest first.
    pub(super) fn shrine(&self, at: u32) -> &[EventId] {
        self.shrines.get(&at).map_or(&[], Vec::as_slice)
    }

    fn household(&self, id: HouseholdId) -> &[EventId] {
        self.households.get(&id).map_or(&[], Vec::as_slice)
    }
}

/// Which work an event is about, if it names one.
fn work_of(kind: &EventKind) -> Option<(WorkKind, u32)> {
    match *kind {
        EventKind::WorkBegun { work, nth, .. }
        | EventKind::WorkFinished { work, nth, .. }
        | EventKind::WorkWorn { work, nth }
        | EventKind::WorkMended { work, nth }
        | EventKind::WorkRuined { work, nth } => Some((work, nth)),
        _ => None,
    }
}

/// What the powers pointed at something cost, under their buttons. A world
/// without gods has no prices.
fn priced(world: &World, page: &mut Page) {
    let Some(held) = faith::held(world) else {
        return;
    };
    let mut at = 0;
    let mut told_of_choices = false;
    while at < page.blocks.len() {
        let line = match &page.blocks[at] {
            Block::Deeds(deeds) => {
                let costs: Vec<(&str, i64, bool)> = deeds
                    .iter()
                    .filter_map(|deed| {
                        let command = deed.priced_as()?;
                        let short = faith::short(world, &command).is_some();
                        Some((deed.words(), price(&command), short))
                    })
                    .collect();
                (!costs.is_empty()).then(|| {
                    if faith::gone(world) {
                        return (faith::GONE.to_string(), true);
                    }
                    let listed: Vec<String> = costs
                        .iter()
                        .map(|(words, price, _)| format!("{words} costs {price} favour"))
                        .collect();
                    let short = costs.iter().any(|c| c.2);
                    let enough = if short { ": not enough for all" } else { "" };
                    let words = format!("{}. You have {held}{enough}.", listed.join(". "));
                    (words, short)
                })
            }
            Block::Confirm(command) => faith::cost_line(world, command),
            Block::Choice { command, .. } if !told_of_choices => {
                told_of_choices = true;
                faith::cost_line(world, command)
            }
            _ => None,
        };
        at += 1;
        if let Some((words, short)) = line {
            let tone = if short { Tone::Bad } else { Tone::Ink };
            page.blocks.insert(at, Block::Text(words, tone));
            at += 1;
        }
    }
}

/// `None` if nothing is selected or the id is unknown. `realm` holds `world`, if
/// there are other lands.
pub fn page(
    world: &World,
    realm: Option<&Realm>,
    index: &Index,
    selection: Selection,
    limit: usize,
) -> Option<Page> {
    let mut page = plain_page(world, realm, index, selection, limit)?;
    priced(world, &mut page);
    Some(page)
}

fn plain_page(
    world: &World,
    realm: Option<&Realm>,
    index: &Index,
    selection: Selection,
    limit: usize,
) -> Option<Page> {
    match selection {
        Selection::None => None,
        Selection::Village => Some(village(world, realm, index)),
        Selection::Person(id) => {
            let person = world.people.get(id.index())?;
            Some(person_page(world, realm, person, limit))
        }
        Selection::Household(id) => {
            world.households.get(id.index())?;
            Some(household_page(world, index, id, limit))
        }
        Selection::Event(id) => {
            let event = world.events.get(id)?;
            Some(event_page(world, realm, index, event))
        }
        Selection::Work(at) => work::page(world, index, at, limit),
        Selection::Shrine(at) => creed::shrine_page(world, index, at),
    }
}

// ---- words -----------------------------------------------------------------

pub(super) fn count(n: usize, one: &str, many: &str) -> String {
    let word = if n == 1 { one } else { many };
    format!("{n} {word}")
}

fn tonnes(grams: i64) -> String {
    format!("{:.1} t", grams as f64 / 1e6)
}

fn trade(occupation: Occupation) -> &'static str {
    match occupation {
        Occupation::Child => "child",
        Occupation::Farmer => "farmer",
        Occupation::Woodcutter => "woodcutter",
        Occupation::Crafter => "crafter",
        Occupation::Elder => "elder",
        Occupation::Hunter => "hunter",
        Occupation::Fisher => "fisher",
        Occupation::Herder => "herder",
    }
}

fn doing(world: &World, activity: Activity, place: Place) -> String {
    if (activity, place) == (Activity::Working, Place::Site)
        && let Some(work) = projects::mended(&world.works)
    {
        return format!("mending the {}", work.kind.title());
    }
    let what = match activity {
        Activity::Sleeping => "asleep",
        Activity::Eating => "eating",
        Activity::Working => "working",
        Activity::Resting => "resting",
        Activity::Playing => "playing",
        Activity::Socialising => "talking",
        Activity::Praying => "praying",
    };
    let wherever = match place {
        Place::Home => "at home",
        Place::Fields => "in the fields",
        Place::Forest => "in the forest",
        Place::Workshop => "at the workshops",
        Place::Square => "on the square",
        Place::Shore => "at the river",
        Place::Pasture => "with the herds",
        Place::Site => "at the building site",
        Place::Shrine(_) => "at the shrine",
    };
    format!("{what} {wherever}")
}

/// What this land is called in a sentence.
fn place(world: &World) -> &'static str {
    world.homeland.profile().place
}

fn age_at_death(person: &Person, at: Tick) -> String {
    match person.age(at) {
        0 => "as a baby".to_string(),
        age => format!("aged {age}"),
    }
}

/// Age and fate in a few words, for lists of people.
fn standing(world: &World, person: &Person) -> String {
    match person.status {
        Status::Resident => {
            let state = match (person.weak, person.hungry) {
                (Some(_), _) => ", weak",
                (_, Some(_)) => ", hungry",
                _ => "",
            };
            format!(
                "{}, {}{state}",
                person.age(world.tick),
                trade(person.occupation)
            )
        }
        Status::Away { since } => format!(
            "{}, left {} in year {}",
            person.age(world.tick),
            place(world),
            Date::at(since).year
        ),
        Status::Moved { to, at } => format!(
            "moved to {} in year {}",
            to.profile().place,
            Date::at(at).year
        ),
        Status::Dead { at } => format!(
            "died {} in year {}",
            age_at_death(person, at),
            Date::at(at).year
        ),
    }
}

pub(super) fn person_link(world: &World, id: PersonId, lead: Option<&str>) -> Block {
    let person = world.person(id);
    Block::Link {
        lead: lead.map(str::to_string),
        words: format!("{} ({})", person.name(), standing(world, person)),
        to: Selection::Person(id),
    }
}

pub(super) fn event_link(world: &World, event: &Event) -> Block {
    let mut words = faith::told(world, event);
    if event.approximate {
        words += " (approximate)";
    }
    Block::Link {
        lead: Some(date_text(event.tick)),
        words,
        to: Selection::Event(event.id),
    }
}

/// An event of another land.
pub(super) fn far_link(realm: &Realm, at: Far) -> Option<Block> {
    let event = realm.event(at)?;
    Some(Block::FarLink {
        lead: format!("{}, in {}", date_text(event.tick), at.land.profile().place),
        words: faith::told(realm.land(at.land), event),
        land: at.land,
        to: Selection::Event(at.event),
    })
}

pub(super) fn link_to(world: &World, id: EventId) -> Option<Block> {
    world.events.get(id).map(|e| event_link(world, e))
}

/// The land a household set out for when it was dissolved at `at`.
fn went_to(world: &World, id: HouseholdId, at: Tick) -> Option<Homeland> {
    let events = &world.events;
    let (mut from, mut to) = (0, events.len() as u32);
    while from < to {
        let middle = from + (to - from) / 2;
        if events.get(EventId(middle))?.tick < at {
            from = middle + 1;
        } else {
            to = middle;
        }
    }
    let that_day = (from..events.len() as u32).map_while(|n| events.get(EventId(n)));
    that_day
        .take_while(|e| e.tick == at)
        .filter(|e| e.household == Some(id))
        .find_map(|e| match e.kind {
            EventKind::SetOut { to, .. } => Some(to),
            _ => None,
        })
}

pub(super) fn household_link(world: &World, id: HouseholdId, lead: Option<&str>) -> Block {
    let household = world.household(id);
    let state = match household.status {
        HouseholdStatus::Resident => count(household.members.len(), "person", "people"),
        HouseholdStatus::Away { .. } => "away".to_string(),
        HouseholdStatus::Dissolved { at } => match went_to(world, id, at) {
            Some(land) => format!("moved to {}", land.profile().place),
            None => "no longer exists".to_string(),
        },
    };
    Block::Link {
        lead: lead.map(str::to_string),
        words: format!("The {} household ({state})", household.surname),
        to: Selection::Household(id),
    }
}

/// Newest first, `limit` of them.
pub(super) fn history(world: &World, blocks: &mut Vec<Block>, events: &[EventId], limit: usize) {
    blocks.push(Block::Heading("History".into()));
    if events.is_empty() {
        blocks.push(Block::Note("Nothing recorded yet.".into()));
        return;
    }
    let newest = events.iter().rev().take(limit);
    blocks.extend(newest.filter_map(|id| link_to(world, *id)));
    if events.len() > limit {
        blocks.push(Block::More);
    }
}

// ---- person ----------------------------------------------------------------

#[derive(Debug, Default, PartialEq)]
pub struct Family {
    /// With what they are to this person.
    pub partner: Option<(&'static str, PersonId)>,
    pub mother: Option<PersonId>,
    pub father: Option<PersonId>,
    /// Eldest first, the dead and the departed too.
    pub children: Vec<PersonId>,
}

/// Whether two people are a couple now, wherever they live.
fn are_a_couple(world: &World, realm: Option<&Realm>, a: &Person, b: PersonId) -> bool {
    let here = !a.is_dead() && !world.person(b).is_dead();
    let Some(realm) = realm.filter(|_| matches!(a.status, Status::Moved { .. })) else {
        return here;
    };
    let other = realm.identity(world.homeland, b);
    match realm.find(realm.identity(world.homeland, a.id)) {
        Some(Found::In(land, now)) => {
            let bound = now.partner.map(|p| realm.identity(land, p));
            !now.is_dead() && bound == Some(other)
        }
        Some(Found::OnRoad(journey, now)) => {
            let known = journey.people().iter().find(|t| t.person.id == now.id);
            known.is_some_and(|t| t.partner == Some(other))
        }
        None => false,
    }
}

pub fn family(world: &World, realm: Option<&Realm>, id: PersonId) -> Family {
    let person = world.person(id);
    let partner = match person.partner {
        Some(other) if are_a_couple(world, realm, person, other) => Some(("Partner", other)),
        Some(other) => Some(("Was married to", other)),
        // The sim clears the survivor's partner; their marriage still names them.
        None => person
            .married
            .and_then(|event| world.events.get(event))
            .and_then(|event| event.people.iter().find(|p| **p != id))
            .map(|other| ("Widowed, was married to", *other)),
    };
    let mut children: Vec<&Person> = world
        .people
        .iter()
        .filter(|p| p.mother == Some(id) || p.father == Some(id))
        .collect();
    children.sort_by_key(|p| (p.born, p.id));
    Family {
        partner,
        mother: person.mother,
        father: person.father,
        children: children.into_iter().map(|p| p.id).collect(),
    }
}

fn condition(name: &'static str, permille: i32, bad: bool) -> Block {
    Block::Bar {
        name,
        permille: permille.clamp(0, MAX),
        tone: if bad { Tone::Bad } else { Tone::Good },
    }
}

fn person_page(world: &World, realm: Option<&Realm>, person: &Person, limit: usize) -> Page {
    let subtitle = match person.status {
        Status::Resident => format!(
            "{} years old, {}",
            person.age(world.tick),
            trade(person.occupation)
        ),
        Status::Away { since } => format!(
            "{} years old, left {} on {}",
            person.age(world.tick),
            place(world),
            date_text(since)
        ),
        Status::Moved { to, at } => {
            format!("Moved to {} on {}", to.profile().place, date_text(at))
        }
        Status::Dead { at } => {
            format!("Died {} on {}", age_at_death(person, at), date_text(at))
        }
    };
    let mut blocks = Vec::new();
    live_as(world, person.id, &mut blocks);
    match person.status {
        Status::Resident => {
            // The sim records an hour once it is over.
            let hour = doing(world, person.activity, person.place);
            blocks.push(Block::Text(format!("In the past hour: {hour}"), Tone::Ink));
            blocks.push(condition("Hunger", person.hunger, person.hungry.is_some()));
            blocks.push(condition("Health", person.health, person.weak.is_some()));
            for id in person.troubles() {
                blocks.extend(link_to(world, id));
            }
            blocks.extend(work::for_person(world, person));
        }
        Status::Away { .. } => blocks.push(Block::Note(
            "Lives beyond the map. What happens there is not simulated.".into(),
        )),
        Status::Moved { .. } => blocks.push(whereabouts(world, realm, person)),
        Status::Dead { .. } => {}
    }

    // With ties, who they are to others stands first and long lists are shut.
    let bound = world.ties.is_some();
    bonds::of_person(world, person, &mut blocks);
    creed::of_person(world, realm, person, &mut blocks);
    work::of_person(world, person, &mut blocks);

    blocks.push(Block::Heading("Household".into()));
    blocks.push(household_link(world, person.household, None));

    blocks.push(if bound {
        Block::Fold(Section::Family, "Family".into())
    } else {
        Block::Heading("Family".into())
    });
    let family = family(world, realm, person.id);
    let before = blocks.len();
    if let Some((what, id)) = family.partner {
        blocks.push(person_link(world, id, Some(what)));
    }
    for (what, parent) in [("Mother", family.mother), ("Father", family.father)] {
        blocks.extend(parent.map(|id| person_link(world, id, Some(what))));
    }
    for (n, id) in family.children.iter().enumerate() {
        let lead = (n == 0).then_some(if family.children.len() == 1 {
            "Child"
        } else {
            "Children"
        });
        blocks.push(person_link(world, *id, lead));
    }
    if blocks.len() == before {
        blocks.push(Block::Note(format!(
            "No relatives known in {}.",
            place(world)
        )));
    }

    if bound {
        blocks.push(Block::FoldEnd);
        bonds::their_life(world, person.id, limit, &mut blocks);
    } else {
        history(world, &mut blocks, world.events.history(person.id), limit);
    }
    Page {
        title: person.name(),
        subtitle,
        follow: person.is_resident(),
        blocks,
    }
}

/// The offer to live as this person, where the command would be obeyed, with
/// what it costs.
fn live_as(world: &World, id: PersonId, blocks: &mut Vec<Block>) {
    if life::refusal_to_live(world, id).is_some() {
        return;
    }
    blocks.push(Block::Deeds(vec![Deed::Live(id)]));
    let cost = match world.gods {
        Some(_) => {
            "While you live it, prayers to you go unheard, the rival god goes on, and using \
             a power ends the life for good."
        }
        None => "While you live it, you see only what they know.",
    };
    blocks.push(Block::Note(cost.into()));
}

/// Where somebody who moved away is now.
fn whereabouts(world: &World, realm: Option<&Realm>, person: &Person) -> Block {
    let found = realm.and_then(|realm| {
        let who = realm.identity(world.homeland, person.id);
        Some((realm, realm.find(who)?))
    });
    match found {
        Some((realm, Found::In(land, now))) => Block::FarLink {
            lead: format!("Now in {}", land.profile().place),
            words: format!("{} ({})", now.name(), standing(realm.land(land), now)),
            land,
            to: Selection::Person(now.id),
        },
        Some((_, Found::OnRoad(journey, _))) => Block::Note(format!(
            "On the road to {}, there on {}.",
            journey.to.profile().place,
            date_text(journey.arrives)
        )),
        None => Block::Note("Lives in another land.".into()),
    }
}

// ---- household -------------------------------------------------------------

fn fact(name: &'static str, value: String) -> Block {
    Block::Fact {
        name,
        value,
        tone: Tone::Ink,
    }
}

fn household_page(world: &World, index: &Index, id: HouseholdId, limit: usize) -> Page {
    let household = world.household(id);
    let subtitle = match household.status {
        HouseholdStatus::Resident => format!(
            "{} living in {}",
            count(household.members.len(), "person", "people"),
            place(world)
        ),
        HouseholdStatus::Away { since } => format!("Left {} on {}", place(world), date_text(since)),
        HouseholdStatus::Dissolved { at } => match went_to(world, id, at) {
            Some(land) => format!("Moved to {} on {}", land.profile().place, date_text(at)),
            None => format!("Ceased to exist on {}", date_text(at)),
        },
    };
    let mut blocks = Vec::new();
    let purse = world.money.balance(Money::Purse(id));
    match household.status {
        HouseholdStatus::Resident => {
            let need = world.household_need(id);
            let pantry = world.food.balance(Food::Pantry(id));
            let cost = need * world.economy.price / 1000;
            if need > 0 {
                blocks.push(fact(
                    "Pantry",
                    format!("{:.1} days of food", pantry as f64 / need as f64),
                ));
            }
            blocks.push(fact("Purse", format!("{} pence", grouped(purse))));
            blocks.push(Block::Fact {
                name: "Income a day",
                value: format!("{} pence", grouped(household.income)),
                tone: if household.income < cost {
                    Tone::Bad
                } else {
                    Tone::Ink
                },
            });
            blocks.push(fact("Food costs a day", format!("{} pence", grouped(cost))));
            work::of_household(world, id, &mut blocks);

            blocks.push(Block::Heading("Troubles".into()));
            let before = blocks.len();
            for open in [household.short, household.workless].into_iter().flatten() {
                blocks.extend(link_to(world, open));
            }
            let ill = household
                .members
                .iter()
                .filter(|m| !world.person(**m).troubles().is_empty())
                .count();
            if ill > 0 {
                let words = format!("{ill} of {} hungry or weak", household.members.len());
                blocks.push(Block::Text(words, Tone::Bad));
            }
            if blocks.len() == before {
                blocks.push(Block::Text("None.".into(), Tone::Good));
            }
        }
        HouseholdStatus::Away { .. } => {
            blocks.push(fact("Purse", format!("{} pence", grouped(purse))));
            blocks.push(Block::Note("Life beyond the map is not simulated.".into()));
        }
        HouseholdStatus::Dissolved { at } => {
            blocks.push(Block::Note(match went_to(world, id, at) {
                Some(_) => "They live on in another land. Its register has them now.".into(),
                None => "Everybody died or moved into another household.".into(),
            }))
        }
    }

    bonds::of_household(world, id, &mut blocks);

    if !household.members.is_empty() {
        blocks.push(Block::Heading("Members".into()));
        let members = household.members.iter();
        blocks.extend(members.map(|m| person_link(world, *m, None)));
    }
    blocks.push(Block::Heading("Began with".into()));
    blocks.extend(link_to(world, household.founded));
    history(world, &mut blocks, index.household(id), limit);
    Page {
        title: format!("The {} household", household.surname),
        subtitle,
        follow: false,
        blocks,
    }
}

// ---- village ---------------------------------------------------------------

fn chart(
    months: &[MonthRow],
    series: Series,
    value: impl Fn(&MonthRow) -> f32,
    say: impl Fn(f32) -> String,
) -> Block {
    let from = months.len().saturating_sub(CHART_MONTHS);
    let values: Vec<f32> = months[from..].iter().map(value).collect();
    let peak = values.iter().copied().fold(0.0, f32::max);
    let name = match series {
        Series::Residents => "Residents",
        Series::Granary => "Granary",
    };
    let years = months[from..].len().div_ceil((YEAR / MONTH) as usize);
    let caption = format!(
        "{name} over {}, top {}",
        count(years, "year", "years"),
        say(peak)
    );
    Block::Chart {
        series,
        values,
        caption,
    }
}

/// A custom in force; leads to what brought it about.
fn custom_link(world: &World, kind: CustomKind) -> Block {
    let custom = world.customs.get(kind);
    let since = match custom.since {
        0 => "since the founding".to_string(),
        tick => format!("since {}", date_text(tick)),
    };
    let mut words = custom.form.practice().to_string();
    if let Some(first) = words.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    Block::Link {
        lead: Some(since),
        words,
        to: Selection::Event(custom.event),
    }
}

/// What is under way to and from a land, soonest there first.
fn on_the_road(realm: &Realm, here: Homeland, blocks: &mut Vec<Block>) {
    blocks.push(Block::Heading("On the road".into()));
    let ours = |j: &&Journey| j.from == here || j.to == here;
    let mut journeys: Vec<_> = realm.road().under_way.iter().filter(ours).collect();
    journeys.sort_by_key(|j| (j.arrives, j.id));
    if journeys.is_empty() {
        blocks.push(Block::Note("Nobody at the moment.".into()));
    }
    for journey in journeys.iter().take(MAX_JOURNEYS) {
        let who = match &journey.load {
            Load::Caravan { .. } => format!("A caravan with {} of grain", tonnes(journey.food)),
            Load::CaravanHome => {
                format!("A caravan going home with {} pence", grouped(journey.money))
            }
            Load::Family(f) => format!(
                "The {} household, {}",
                f.surname,
                count(f.people.len(), "person", "people")
            ),
            Load::FamilyHome(f) => format!(
                "The {} household, {}, turned away and going home",
                f.surname,
                count(f.people.len(), "person", "people")
            ),
        };
        let way = if journey.to == here {
            format!("from {}", journey.from.profile().place)
        } else {
            format!("to {}", journey.to.profile().place)
        };
        let (lead, words) = (
            format!("There on {}", date_text(journey.arrives)),
            format!("{who}, {way}"),
        );
        let to = Selection::Event(journey.event);
        blocks.push(if journey.from == here {
            Block::Link {
                lead: Some(lead),
                words,
                to,
            }
        } else {
            Block::FarLink {
                lead,
                words,
                land: journey.from,
                to,
            }
        });
    }
    if journeys.len() > MAX_JOURNEYS {
        let more = journeys.len() - MAX_JOURNEYS;
        blocks.push(Block::Note(format!("and {more} more")));
    }
}

fn village(world: &World, realm: Option<&Realm>, index: &Index) -> Page {
    let economy = &world.economy;
    let water = &world.hydrology;
    let households = world.resident_households().count();
    let mut blocks = vec![
        fact("Residents", world.residents.len().to_string()),
        fact("Households", households.to_string()),
        Block::Heading("Who does what".into()),
    ];
    let trades: Vec<String> = [
        ("farmer", "farmers", Occupation::Farmer),
        ("woodcutter", "woodcutters", Occupation::Woodcutter),
        ("crafter", "crafters", Occupation::Crafter),
        ("child", "children", Occupation::Child),
        ("elder", "elders", Occupation::Elder),
        ("hunter", "hunters", Occupation::Hunter),
        ("fisher", "fishers", Occupation::Fisher),
        ("herder", "herders", Occupation::Herder),
    ]
    .into_iter()
    // Trades of other homelands are not worth a word.
    .filter(|(_, _, trade)| world.homeland.profile().has_trade(*trade))
    .map(|(one, many, occupation)| count(world.workers(occupation), one, many))
    .collect();
    blocks.push(Block::Text(trades.join(", "), Tone::Ink));

    blocks.push(Block::Heading("Food and land".into()));
    let grain = world.food.balance(Food::Granary);
    // Counted as the top bar counts it, for those living here now.
    let store = match world.daily_need() {
        0 => tonnes(grain),
        need => format!("{}, {} days", tonnes(grain), grain / need),
    };
    blocks.push(fact("Granary", store));
    blocks.push(fact(
        "Grain price",
        format!("{} pence per kg", economy.price),
    ));
    let soil = match water.soil_band {
        SoilBand::Parched => "parched",
        SoilBand::Dry => "dry",
        SoilBand::Good => "good",
        SoilBand::Waterlogged => "waterlogged",
    };
    blocks.push(fact(
        "Soil",
        format!("{soil}, {}% moisture", water.soil_permille / 10),
    ));
    let river = match water.river_band {
        RiverBand::Low => "low",
        RiverBand::Normal => "normal",
        RiverBand::Flood => "in flood",
    };
    blocks.push(fact(
        "River",
        format!("{river}, {} mm", water.river_level_mm),
    ));
    match world.agriculture.last_harvest {
        Some(event) => blocks.extend(link_to(world, event)),
        None => blocks.push(Block::Note("No harvest yet.".into())),
    }
    blocks.push(Block::Deeds(vec![Deed::Strike(Mark::Store)]));

    // What they believe is what the player plays for: above the long lists.
    creed::of_village(world, index, &mut blocks);
    work::in_the_village(world, &mut blocks);

    if let Some(realm) = realm {
        on_the_road(realm, world.homeland, &mut blocks);
    }

    blocks.push(Block::Heading("Their ways".into()));
    blocks.extend(CustomKind::ALL.map(|kind| custom_link(world, kind)));

    blocks.push(Block::Heading("Over the years".into()));
    if world.months.len() < 2 {
        blocks.push(Block::Note("Not enough months to draw yet.".into()));
    } else {
        blocks.push(chart(
            &world.months,
            Series::Residents,
            |m| m.residents as f32,
            |peak| format!("{peak:.0}"),
        ));
        blocks.push(chart(
            &world.months,
            Series::Granary,
            |m| (m.granary_grams as f64 / 1e6) as f32,
            |peak| format!("{peak:.0} t"),
        ));
    }
    Page {
        title: "The village".into(),
        subtitle: date_text(world.tick),
        follow: false,
        blocks,
    }
}

// ---- event -----------------------------------------------------------------

/// Consequences as lines: each one if there are few, else by kind.
fn consequences(world: &World, effects: &[EventId], blocks: &mut Vec<Block>) {
    if effects.len() <= LIST_ALL {
        blocks.extend(effects.iter().filter_map(|id| link_to(world, *id)));
        return;
    }
    // Kinds in the order they first appear.
    let mut groups: Vec<(Discriminant<EventKind>, Vec<&Event>)> = Vec::new();
    for event in effects.iter().filter_map(|id| world.events.get(*id)) {
        let kind = discriminant(&event.kind);
        match groups.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, events)) => events.push(event),
            None => groups.push((kind, vec![event])),
        }
    }
    for (_, events) in groups.iter().take(MAX_GROUPS) {
        blocks.push(event_link(world, events[0]));
        if let [_, .., last] = events.as_slice() {
            blocks.push(Block::Note(format!(
                "and {} more like this, up to {}",
                events.len() - 1,
                date_text(last.tick)
            )));
        }
    }
    let rest: usize = groups.iter().skip(MAX_GROUPS).map(|(_, e)| e.len()).sum();
    if rest > 0 {
        blocks.push(Block::Note(format!("and {rest} events of other kinds")));
    }
}

fn event_page(world: &World, realm: Option<&Realm>, index: &Index, event: &Event) -> Page {
    let far_cause = realm.zip(event.kind.far_cause());
    let mut subtitle = date_text(event.tick);
    if event.approximate {
        subtitle += " (approximate)";
    }
    let mut blocks = Vec::new();
    if let EventKind::PowerRefused {
        god: God::You,
        price,
        held,
        ..
    } = event.kind
    {
        blocks.push(Block::Text(faith::refusal(world, price, held), Tone::Bad));
    }
    if let Some(said) = creed::verdict(event, &faith::who(world, event)) {
        blocks.push(Block::Heading("What they think".into()));
        blocks.extend(said);
    }
    blocks.push(Block::Heading("Because".into()));
    if event.causes.is_empty() && far_cause.is_none() {
        let words = match event.kind {
            EventKind::Founding => "Nothing came before: this is where the story starts.",
            EventKind::Command(_) => "You did this.",
            EventKind::PowerRefused { .. } => "You asked for this.",
            _ => "Nothing anybody did caused this: it came from outside.",
        };
        blocks.push(Block::Note(words.into()));
    }
    blocks.extend(far_cause.and_then(|(realm, at)| far_link(realm, at)));
    blocks.extend(event.causes.iter().filter_map(|id| link_to(world, *id)));

    let effects = index.effects(event.id);
    let afar = index.afar(event.id);
    let led_to = effects.len() + afar.len();
    blocks.push(Block::Heading(if led_to > LIST_ALL {
        format!("This led to ({led_to} events)")
    } else {
        "This led to".into()
    }));
    if led_to == 0 {
        blocks.push(Block::Note("Nothing, as yet.".into()));
    }
    if let Some(realm) = realm {
        let shown = afar.iter().take(LIST_ALL);
        blocks.extend(shown.filter_map(|at| far_link(realm, *at)));
        if afar.len() > LIST_ALL {
            let more = afar.len() - LIST_ALL;
            blocks.push(Block::Note(format!("and {more} more in other lands")));
        }
    }
    consequences(world, effects, &mut blocks);

    let of = match event.kind {
        EventKind::LightningStruck {
            mark: Mark::Work(at),
        }
        | EventKind::Command(Command::Strike { at: Mark::Work(at) }) => Some(at as usize),
        _ => work_of(&event.kind).and_then(|(kind, nth)| {
            let mut built = world.works.built.iter();
            built.position(|w| w.kind == kind && w.nth == nth)
        }),
    };
    if let Some(link) = of.and_then(|at| work::link(world, at, None)) {
        blocks.push(Block::Heading("Work".into()));
        blocks.push(link);
    }
    if let Some(home) = event.household {
        blocks.push(Block::Heading("Household".into()));
        blocks.push(household_link(world, home, None));
    }
    if !event.people.is_empty() {
        blocks.push(Block::Heading("People".into()));
        let named = event.people.iter().take(MAX_PEOPLE);
        blocks.extend(named.map(|p| person_link(world, *p, None)));
        if event.people.len() > MAX_PEOPLE {
            let more = event.people.len() - MAX_PEOPLE;
            blocks.push(Block::Note(format!("and {more} more")));
        }
    }
    Page {
        title: faith::told(world, event),
        subtitle,
        follow: false,
        blocks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::world_at;
    use kepler_sim::Sim;

    fn crisis() -> Sim {
        world_at(7, 27, [5, 1], 7, false)
    }

    fn links(page: &Page) -> Vec<Selection> {
        let blocks = page.blocks.iter();
        blocks
            .filter_map(|b| match b {
                Block::Link { to, .. } => Some(*to),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn family_is_found_among_the_dead_and_the_departed() {
        let sim = crisis();
        let world = sim.world();
        let parent_of = |gone: fn(&Person) -> bool| {
            world
                .people
                .iter()
                .filter(|p| gone(p))
                .find_map(|child| Some((child.mother?, child.id)))
                .expect("a child who is gone")
        };
        for gone in [
            |p: &Person| matches!(p.status, Status::Dead { .. }),
            |p: &Person| matches!(p.status, Status::Away { .. }),
        ] {
            let (mother, child) = parent_of(gone);
            assert!(family(world, None, mother).children.contains(&child));
            assert_eq!(family(world, None, child).mother, Some(mother));
            let page = page(
                world,
                None,
                &Index::default(),
                Selection::Person(mother),
                PAGE,
            );
            assert!(links(&page.expect("page")).contains(&Selection::Person(child)));
        }
        let widowed = world
            .people
            .iter()
            .find(|p| p.is_alive() && p.partner.is_none() && p.married.is_some())
            .expect("a widow or widower");
        let (_, late) = family(world, None, widowed.id)
            .partner
            .expect("the late partner");
        assert!(!world.person(late).is_alive());
    }

    #[test]
    fn consequences_are_exactly_the_events_that_name_the_cause() {
        let mut sim = crisis();
        let mut index = Index::default();
        index.update(&sim.world().events);
        // Read in two goes: only what is new the second time.
        sim.advance(YEAR);
        index.update(&sim.world().events);
        let events = &sim.world().events;
        let busiest = events
            .iter()
            .map(|e| e.id)
            .max_by_key(|id| index.effects(*id).len())
            .expect("events");
        let scanned: Vec<_> = events
            .iter()
            .filter(|e| e.causes.contains(&busiest))
            .map(|e| e.id)
            .collect();
        assert_eq!(index.effects(busiest), scanned);
        assert!(scanned.len() > LIST_ALL);

        let page = page(sim.world(), None, &index, Selection::Event(busiest), PAGE).expect("page");
        assert!(page.blocks.len() < 60, "grouped: {}", page.blocks.len());
        assert!(
            page.blocks
                .iter()
                .any(|b| matches!(b, Block::Note(n) if n.contains("more like this")))
        );
    }

    #[test]
    fn an_event_page_names_every_direct_cause_and_everyone() {
        let sim = crisis();
        let world = sim.world();
        let event = world
            .events
            .iter()
            .filter(|e| e.household.is_some() && !e.people.is_empty())
            .max_by_key(|e| e.causes.len())
            .expect("event");
        let page = page(
            world,
            None,
            &Index::default(),
            Selection::Event(event.id),
            PAGE,
        );
        let to = links(&page.expect("page"));
        for cause in &event.causes {
            assert!(to.contains(&Selection::Event(*cause)));
        }
        let home = event.household.expect("household");
        assert!(to.contains(&Selection::Household(home)));
        assert!(to.contains(&Selection::Person(event.people[0])));
    }

    #[test]
    fn the_village_page_leads_to_the_reason_of_every_custom() {
        let sim = crisis();
        let world = sim.world();
        let mut index = Index::default();
        index.update(&world.events);
        let all = links(&page(world, None, &index, Selection::Village, PAGE).expect("page"));
        for kind in CustomKind::ALL {
            let custom = world.customs.get(kind);
            assert!(all.contains(&Selection::Event(custom.event)), "{kind:?}");
            if custom.since > 0 {
                let why = page(world, None, &index, Selection::Event(custom.event), PAGE);
                assert!(!links(&why.expect("page")).is_empty(), "{kind:?}");
            }
        }
        let changed = CustomKind::ALL.map(|k| world.customs.get(k).since > 0);
        assert!(changed.contains(&true), "nothing changed in 27 years");
    }

    #[test]
    fn every_selection_has_a_page_and_unknown_ids_do_not() {
        let sim = crisis();
        let world = sim.world();
        let mut index = Index::default();
        index.update(&world.events);
        let get = |s| page(world, None, &index, s, PAGE);
        for person in &world.people {
            assert!(get(Selection::Person(person.id)).is_some());
        }
        for household in &world.households {
            assert!(get(Selection::Household(household.id)).is_some());
        }
        assert!(get(Selection::Village).is_some());
        assert!(get(Selection::None).is_none());
        assert!(get(Selection::Person(PersonId(u32::MAX))).is_none());
        assert!(get(Selection::Event(EventId(u32::MAX))).is_none());
    }

    /// Every line that leads into another land leads to a page there, and what
    /// came over the road is linked from both ends.
    #[test]
    fn links_cross_the_borders_both_ways() {
        let mut realm = Realm::found(5, Default::default(), Default::default());
        realm.advance_on(4, 15 * YEAR);
        let index_of = |land| {
            let mut index = Index::default();
            index.update(&realm.land(land).events);
            index.update_afar(&realm, land);
            index
        };
        let indexes = Homeland::ALL.map(index_of);
        let open = |land: Homeland, to| {
            let index = &indexes[land as usize];
            page(realm.land(land), Some(&realm), index, to, PAGE)
        };
        let far = |page: &Page| -> Vec<_> {
            let links = page.blocks.iter().filter_map(|block| match block {
                Block::FarLink { land, to, .. } => Some((*land, *to)),
                _ => None,
            });
            links.collect()
        };
        let (mut crossed, mut couples) = (0, 0);
        for land in Homeland::ALL {
            let world = realm.land(land);
            for event in world.events.iter() {
                let Some(cause) = event.kind.far_cause() else {
                    continue;
                };
                crossed += 1;
                let here = open(land, Selection::Event(event.id)).expect("a page");
                assert!(far(&here).contains(&(cause.land, Selection::Event(cause.event))));
                let there = open(cause.land, Selection::Event(cause.event)).expect("a page");
                let known = indexes[cause.land as usize].afar(cause.event);
                assert!(known.contains(&Far {
                    land,
                    event: event.id
                }));
                assert!(known.len() > LIST_ALL || !far(&there).is_empty());
            }
            for home in &world.households {
                let page = open(land, Selection::Household(home.id)).expect("a page");
                let set_out = indexes[land as usize].household(home.id).iter().any(|e| {
                    let event = world.events.get(*e).expect("logged");
                    matches!(event.kind, EventKind::SetOut { .. })
                });
                let gone = matches!(home.status, HouseholdStatus::Dissolved { .. });
                assert_eq!(page.subtitle.starts_with("Moved to"), set_out && gone);
            }
            for person in &world.people {
                let Status::Moved { .. } = person.status else {
                    continue;
                };
                // The register of where they are now has the say on couples.
                if let Some(other) = person.partner {
                    let who = realm.identity(land, person.id);
                    let now = realm.find(who).expect("somewhere");
                    let bound = match now {
                        Found::In(there, p) => p.partner.map(|q| realm.identity(there, q)),
                        Found::OnRoad(..) => Some(realm.identity(land, other)),
                    };
                    let couple =
                        !now.person().is_dead() && bound == Some(realm.identity(land, other));
                    let shown = family(world, Some(&realm), person.id).partner;
                    let words = if couple { "Partner" } else { "Was married to" };
                    assert_eq!(shown, Some((words, other)), "{who}");
                    couples += usize::from(couple);
                }
                let page = open(land, Selection::Person(person.id)).expect("a page");
                for (land, to) in far(&page) {
                    let there = open(land, to).expect("a page");
                    assert_eq!(there.title, person.name());
                }
            }
            let village = open(land, Selection::Village).expect("a page");
            for (land, to) in far(&village) {
                assert!(open(land, to).is_some());
            }
        }
        assert!(crossed > 50 && couples > 0, "{crossed} {couples}");
    }

    #[test]
    fn whoever_mends_a_work_is_said_to() {
        use kepler_sim::works::{Stage, WHOLE};
        let mut world = crisis().world().clone();
        let at_site = |world: &World| doing(world, Activity::Working, Place::Site);
        world.works = Default::default();
        assert_eq!(at_site(&world), "working at the building site");
        world.works.built = vec![Work {
            kind: WorkKind::Mill,
            nth: 0,
            stage: Stage::Standing,
            since: 0,
            condition: WHOLE - 1,
            done: 0,
            wanted: 1,
            champion: None,
            begun: EventId(0),
            event: EventId(0),
        }];
        assert_eq!(at_site(&world), "mending the mill");
        world.works.built[0].stage = Stage::Building;
        assert_eq!(at_site(&world), "working at the building site");
    }
}
