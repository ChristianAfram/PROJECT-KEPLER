//! The history of a world in words, read from its event log, and the aims a
//! player may set themselves.
//!
//! Everything here is a function of the state. Nothing is stored in the world, so
//! no hash and no save knows of it.
//!
//! An [`Entry`] makes one story of many events. Each cites events of its land
//! that lie between its first and last tick, and every number in its text is
//! counted from the log or taken from the month rows. A story that has ended is
//! told the same way for ever after, because it is read from its past only. A
//! [`Chronicler`] remembers how far it has read, and tells what a reading of the
//! whole log would.

mod faith;

use std::collections::{BTreeMap, BTreeSet};

use crate::clock::{DAY, Date, MONTH, Season, Tick, YEAR};
use crate::commands::{Command, LoggedCommand};
use crate::customs::{CustomKind, Form};
use crate::events::{
    ArriveReason, DeathReason, Event, EventKind, Far, FoodSource, LeaveReason, StockBand,
};
use crate::gods::God;
use crate::homeland::Homeland;
use crate::ids::{EventId, PersonId};
use crate::narrate::describe;
use crate::people::Status;
use crate::realm::{Found, Realm};
use crate::road::Identity;
use crate::works::WorkKind;
use crate::world::{MonthRow, Regime, World};

/// Hunger has ended when nobody has gone hungry again for this long.
const HUNGER_OVER: Tick = 6 * MONTH;
/// A hunger is worth telling from so many deaths, so many gone, or so large a
/// share of the village hungry at once, percent.
const HUNGER_DEATHS: usize = 1;
const HUNGER_LEFT: usize = 5;
const HUNGER_SHARE: usize = 10;
/// What came in ends a hunger within this long, or something else did.
const RELIEF_FELT: Tick = 2 * MONTH;
/// A drought or cold this long is a hard one.
const LONG_SPELL: Tick = 6 * MONTH;
/// Deaths by hunger that make a winter a killing one.
const WINTER_DEATHS: usize = 2;
/// A fever strikes within this long, so only after it can one be over.
const FEVER_SPREAD: Tick = 31 * DAY;
/// How long after a command its outcome is counted.
pub const AFTERMATH: Tick = 3 * YEAR;
/// Harvests before one can be called the best or worst.
const HARVESTS_KNOWN: usize = 5;
const HARVEST_GAP: Tick = 4 * YEAR;
const RAIN_GAP: Tick = 5 * YEAR;
const CARAVAN_GAP: Tick = 5 * YEAR;
const HOMECOMING_GAP: Tick = 3 * YEAR;
const LARGE_FAMILY: usize = 6;
const LARGE_GAP: Tick = 5 * YEAR;
/// Years counted before one can be called the fullest of cradles or graves.
const YEARS_KNOWN: i64 = 4;
const YEAR_GAP: Tick = 4 * YEAR;
/// Fewer in a year are not many, whatever came before.
const MANY: i32 = 3;
const SCARCE_GAP: Tick = 8 * YEAR;
/// How often the chronicle stops to count.
const AGE_OF: Tick = 10 * YEAR;
/// Away at least this long to make a homecoming.
const LONG_AWAY: Tick = 6 * YEAR;
const OLD_AGE: i32 = 85;
/// A work that stood so long is missed.
const OLD_WORK: Tick = 20 * YEAR;
const HOUSE_AGE: Tick = 50 * YEAR;
/// Going back to the old way within so long of leaving it is one story with that. The
/// entry stays open until then, since only what is open may still change.
const ONLY_TRIED: Tick = 10 * YEAR;
const MORE_THAN: [i32; 8] = [150, 250, 300, 400, 500, 600, 800, 1000];
const FEWER_THAN: [i32; 4] = [150, 100, 50, 25];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EntryKind {
    Founding,
    Hunger,
    Fever,
    Drought,
    Cold,
    Winter,
    Rain,
    GreatHarvest,
    ThinHarvest,
    Custom,
    Family,
    Caravan,
    Grown,
    Shrunk,
    Founders,
    Oldest,
    Homecoming,
    Household,
    Births,
    Deaths,
    Departures,
    Decade,
    Traders,
    Scarcity,
    Command,
    /// The first work of its kind.
    FirstWork,
    /// An old work fallen to ruin.
    Ruin,
    /// What burned on one day.
    Fire,
    /// A village going over to a god, or away from it. This and what follows only
    /// in a world with gods.
    Faith,
    /// A shrine raised or fallen.
    Shrine,
    /// The first feast for a god.
    Feast,
    /// The rival answering the player.
    Answer,
    /// Thanks or blame that went to the wrong god.
    Mistake,
    /// A god nobody believes in any more.
    Forgotten,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub land: Homeland,
    /// Where the story begins.
    pub tick: Tick,
    /// Where it ended, or how far it has got.
    pub until: Tick,
    pub going: bool,
    pub kind: EntryKind,
    pub title: String,
    pub text: String,
    /// Events of `land` between `tick` and `until`, the one to look at first.
    pub events: Vec<EventId>,
    /// What brought it about, here or in another land, at any time.
    pub causes: Vec<Far>,
    /// Those the text names.
    pub people: Vec<PersonId>,
    /// Worth telling the player as it happens.
    pub weighty: bool,
}

impl Entry {
    /// Tell one thing more of the same story.
    fn go_on(&mut self, world: &World, event: &Event, words: &str) {
        self.text += &format!(" {words}");
        self.until = event.tick;
        self.events.push(event.id);
        for cause in event.causes.iter().map(|c| here(world, *c)) {
            if !self.causes.contains(&cause) {
                self.causes.push(cause);
            }
        }
    }
}

/// The whole chronicle of a land by itself, in time order.
pub fn of_world(world: &World) -> Vec<Entry> {
    let lands = std::slice::from_ref(world);
    let mut chronicler = Chronicler::default();
    chronicler.read(lands);
    chronicler.entries(lands, None)
}

/// The same of the four lands, ties in the order of the lands.
pub fn of_realm(realm: &Realm) -> Vec<Entry> {
    let mut chronicler = Chronicler::default();
    chronicler.read(realm.lands());
    chronicler.entries(realm.lands(), Some(realm))
}

/// Reads the logs as they grow. Give it the same lands each time; if they are not
/// those it has read, it starts again.
#[derive(Clone, Debug, Default)]
pub struct Chronicler {
    lands: BTreeMap<Homeland, Reading>,
}

impl Chronicler {
    /// Read what is new.
    pub fn read(&mut self, lands: &[World]) {
        // Lands joined by roads share one history: another in one is another in all.
        let goes_on = |w: &World| {
            let known = self.lands.get(&w.homeland);
            known.is_none_or(|reading| reading.goes_on_in(w))
        };
        if !lands.iter().all(goes_on) {
            self.lands.clear();
        }
        for world in lands {
            self.lands.entry(world.homeland).or_default().read(world);
        }
    }

    /// Everything that can be told now, in time order. `realm` knows where those
    /// are who have gone to another land.
    pub fn entries(&self, lands: &[World], realm: Option<&Realm>) -> Vec<Entry> {
        let mut entries = Vec::new();
        for world in lands {
            if let Some(reading) = self.lands.get(&world.homeland) {
                let from = entries.len();
                entries.extend(reading.done.iter().cloned());
                reading.open(world, &mut entries);
                if world.gods.is_some() {
                    faith::keep_the_telling(&mut entries, from);
                }
                entries.extend(founders_gone(world, lands, realm));
            }
        }
        entries.sort_by_key(|e| (e.tick, e.land, e.kind));
        entries
    }
}

/// A hunger that may still go on.
#[derive(Clone, Debug)]
struct Hunger {
    first: EventId,
    since: Tick,
    /// When the last of the hungry stopped being so, and what did it; or, if
    /// hunger had worn somebody down too far by then, their death.
    over: Option<(Tick, EventId)>,
    /// Whether it was over with such a death.
    too_late: bool,
    deaths: Vec<(Tick, EventId)>,
    left: Vec<(Tick, EventId, usize)>,
    peak: usize,
    title: Option<String>,
}

/// From the first to fall ill to the last to be over it.
#[derive(Clone, Debug)]
struct Sickness {
    first: EventId,
    since: Tick,
    /// The orders that sent it, and when the latest of them was given.
    sent: Vec<EventId>,
    latest: Tick,
    fell: usize,
    deaths: Vec<EventId>,
    /// When the last of the ill got over it or died, and that event.
    over: Option<(Tick, EventId)>,
    title: String,
}

#[derive(Clone, Debug)]
struct Spell {
    turn: EventId,
    since: Tick,
    regime: Regime,
    title: Option<String>,
    /// A god who held on to weather that had come by itself, and by what deed.
    held: Option<(God, EventId)>,
}

#[derive(Clone, Debug)]
struct Winter {
    /// Whose cold it was, if a god's.
    sent: Option<God>,
    came: EventId,
    since: Tick,
    deaths: Vec<EventId>,
    title: Option<String>,
}

/// A change of custom and each going back on it.
#[derive(Clone, Debug)]
struct Trial {
    kind: CustomKind,
    /// The way they had, and the one they took up.
    ways: [Form; 2],
    entry: Entry,
}

#[derive(Clone, Debug)]
struct Order {
    event: EventId,
    since: Tick,
    title: String,
}

/// What burned on one day.
#[derive(Clone, Debug)]
struct Blaze {
    since: Tick,
    events: Vec<EventId>,
    title: String,
}

/// What an entry says, before it has a title of its own.
struct Told {
    kind: EntryKind,
    span: (Tick, Tick),
    title: String,
    text: String,
    events: Vec<EventId>,
    causes: Vec<Far>,
    people: Vec<PersonId>,
}

impl Told {
    /// Something of one moment, told of the event it cites.
    fn of(world: &World, kind: EntryKind, event: &Event, title: String, text: String) -> Self {
        Self {
            kind,
            span: (event.tick, event.tick),
            title,
            text,
            events: vec![event.id],
            causes: event.causes.iter().map(|c| here(world, *c)).collect(),
            people: Vec::new(),
        }
    }

    fn entry(self, world: &World) -> Entry {
        Entry {
            land: world.homeland,
            tick: self.span.0,
            until: self.span.1,
            going: false,
            kind: self.kind,
            title: self.title,
            text: self.text,
            events: self.events,
            causes: self.causes,
            people: self.people,
            weighty: matches!(self.kind, EntryKind::Custom | EntryKind::FirstWork),
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Reading {
    seed: u64,
    /// How far time, the log and the month rows have been read.
    tick: Tick,
    events: usize,
    months: usize,
    /// The last event and row read and all the commands, to see that this is still
    /// the same history and has not gone back.
    last: Option<Event>,
    row: Option<MonthRow>,
    commands: Vec<LoggedCommand>,
    done: Vec<Entry>,
    titles: BTreeSet<String>,
    hungry: BTreeSet<PersonId>,
    hunger: Option<Hunger>,
    ill: BTreeSet<PersonId>,
    sickness: Option<Sickness>,
    spell: Option<Spell>,
    winter: Option<Winter>,
    orders: Vec<Order>,
    /// The new ways that may yet be given up again.
    trials: Vec<Trial>,
    /// Who is away, and since which event.
    gone: BTreeMap<PersonId, EventId>,
    residents: i32,
    /// The latest event that brought somebody into the village.
    newcomer: Option<EventId>,
    /// The latest heavy rain.
    downpour: Option<EventId>,
    harvests: usize,
    best: i64,
    worst: i64,
    best_told: Option<Tick>,
    worst_told: Option<Tick>,
    wettest: i64,
    rain_told: Option<Tick>,
    caravan_told: Option<Tick>,
    home_told: Option<Tick>,
    large_told: Option<Tick>,
    from: BTreeSet<Homeland>,
    above: BTreeSet<i32>,
    below: BTreeSet<i32>,
    has_been_below: bool,
    oldest: i32,
    fifty: bool,
    /// Births, deaths and departures of the year so far, the most of any year,
    /// and when such a year was last told.
    year: [i32; 3],
    most: [i32; 3],
    year_told: [Option<Tick>; 3],
    /// Births and deaths since the last count.
    age: (i32, i32),
    /// Lands whose traders have been here.
    traders: BTreeSet<Homeland>,
    /// When a thing last grew scarce and was told, by its ledger account.
    scarce_told: BTreeMap<&'static str, Tick>,
    /// The kinds of work whose first has been told.
    built: BTreeSet<WorkKind>,
    /// Since when each work that was finished has stood, and the event.
    stood: BTreeMap<(WorkKind, u32), (Tick, EventId)>,
    /// Works finished and fallen since the last count.
    works: (usize, usize),
    fire: Option<Blaze>,
    faith: faith::Faith,
}

impl Reading {
    /// Whether `world` is what was read, at the same moment or later.
    fn goes_on_in(&self, world: &World) -> bool {
        let row = self.months.checked_sub(1).and_then(|n| world.months.get(n));
        let last = self.events.checked_sub(1).map(|n| EventId(n as u32));
        self.seed == world.seed
            && self.tick <= world.tick
            && world.commands.starts_with(&self.commands)
            && self.row.as_ref() == row
            && self.last.as_ref() == last.and_then(|id| world.events.get(id))
    }

    fn read(&mut self, world: &World) {
        self.seed = world.seed;
        while let Some(event) = world.events.get(EventId(self.events as u32)) {
            // A month is closed once all the systems have run, and a command given
            // at that very moment comes after it, with all it brings.
            let ordered = matches!(
                event.kind,
                EventKind::Command(_) | EventKind::PowerRefused { god: God::You, .. }
            );
            while let Some(row) = world.months.get(self.months) {
                if row.tick > event.tick || (row.tick == event.tick && !ordered) {
                    break;
                }
                self.month(world, row);
                self.months += 1;
            }
            self.pass(world, event.tick);
            self.event(world, event);
            self.events += 1;
        }
        while let Some(row) = world.months.get(self.months) {
            self.month(world, row);
            self.months += 1;
        }
        self.pass(world, world.tick);
        self.tick = world.tick;
        let last = self.events.checked_sub(1).map(|n| EventId(n as u32));
        self.last = last.and_then(|id| world.events.get(id).cloned());
        self.row = world.months.last().copied();
        let known = self.commands.len();
        self.commands.extend_from_slice(&world.commands[known..]);
    }

    /// The latest event of a kind among those read.
    fn latest<'w>(&self, world: &'w World, is: impl Fn(&Event) -> bool) -> Option<&'w Event> {
        let read = (0..self.events).rev();
        read.filter_map(|n| world.events.get(EventId(n as u32)))
            .find(|e| is(e))
    }

    fn claim(&mut self, wanted: String) -> String {
        let mut title = wanted.clone();
        let mut n = 2;
        while !self.titles.insert(title.clone()) {
            title = format!("{wanted} ({n})");
            n += 1;
        }
        title
    }

    fn tell(&mut self, world: &World, mut told: Told) {
        told.title = self.claim(told.title);
        self.done.push(told.entry(world));
    }

    /// They changed a custom. Going back on a change is told with it.
    fn new_way(&mut self, world: &World, event: &Event, kind: CustomKind, ways: [Form; 2]) {
        if let Some(known) = self.trials.iter().position(|t| t.kind == kind) {
            let trial = &mut self.trials[known];
            let entry = &mut trial.entry;
            // The first, third and so on took up the new way, those between gave it up.
            let back = entry.events.len() % 2 == 1;
            let [old, new] = trial.ways;
            let (expected, what) = if back {
                ([new, old], "went back to that")
            } else {
                ([old, new], "took up the new way again")
            };
            if ways == expected {
                let after = span_words(event.tick - entry.until);
                entry.go_on(world, event, &format!("After {after} it {what}."));
                return;
            }
            self.done.push(self.trials.remove(known).entry);
        }
        let title = format!("{}, year {}", custom_name(kind), year(event.tick));
        let text = format!(
            "{}. Until then it {}.",
            describe(world, event),
            ways[0].practised()
        );
        let mut told = Told::of(world, EntryKind::Custom, event, title, text);
        told.title = self.claim(told.title);
        let entry = told.entry(world);
        self.trials.push(Trial { kind, ways, entry });
    }

    /// Time has come to `now`: end what has run out.
    fn pass(&mut self, world: &World, now: Tick) {
        let over = |h: &Hunger| h.over.is_some_and(|(at, _)| now > at + HUNGER_OVER);
        if self.hunger.as_ref().is_some_and(over)
            && let Some(hunger) = self.hunger.take()
            && let Some((until, _)) = hunger.over
            && hunger.title.is_some()
            && !(world.gods.is_some() && faith::slight(&hunger))
        {
            self.done.push(hunger_entry(world, &hunger, until, false));
        }
        let past = |s: &Sickness| s.over.is_some() && now > s.latest + FEVER_SPREAD;
        if self.sickness.as_ref().is_some_and(past)
            && let Some(sickness) = self.sickness.take()
            && let Some((until, _)) = sickness.over
        {
            let sent = faith::sent_by(world, &sickness.sent).is_some();
            let deaths = sickness.deaths.len();
            if self.fever_due(sent, sickness.since, deaths) {
                if sent {
                    self.fever_told(sickness.since, deaths);
                }
                self.done.push(fever_entry(world, &sickness, until, false));
            }
        }
        let long = self
            .spell
            .as_ref()
            .filter(|s| s.title.is_none() && now >= s.since + LONG_SPELL)
            .map(|s| (s.regime, s.since));
        if let Some((regime, since)) = long {
            let what = if regime == Regime::Cold {
                "cold"
            } else {
                "drought"
            };
            let title = self.claim(format!("The long {what} of year {}", year(since)));
            if let Some(spell) = &mut self.spell {
                spell.title = Some(title);
            }
        }
        let burnt_out = |f: &Blaze| now.div_euclid(DAY) > f.since.div_euclid(DAY);
        if self.fire.as_ref().is_some_and(burnt_out)
            && let Some(fire) = self.fire.take()
        {
            self.done.push(fire_entry(world, &fire, false));
        }
        let settled = |t: &Trial| now >= t.entry.tick + ONLY_TRIED;
        while let Some(at) = self.trials.iter().position(settled) {
            self.done.push(self.trials.remove(at).entry);
        }
        self.shrines_settled(now);
        while let Some(at) = self.orders.iter().position(|o| now > o.since + AFTERMATH) {
            let order = self.orders.remove(at);
            let until = order.since + AFTERMATH;
            self.done.extend(order_entry(world, &order, until, false));
        }
    }

    /// A god used a power. Where there are gods, powers are many, and not each is
    /// a story.
    fn order(&mut self, world: &World, event: &Event, god: God, command: Command) {
        let held = match command {
            Command::Drought { .. } => Some(Regime::Drought),
            Command::Cold { .. } => Some(Regime::Cold),
            _ => None,
        };
        if let Some(spell) = self.spell.as_mut()
            && world.gods.is_some()
            && held == Some(spell.regime)
            && faith::author(world, spell.turn).is_none()
        {
            spell.held.get_or_insert((god, event.id));
        }
        let what = order_name(command);
        if world.gods.is_some() && !self.worth_telling(god, what, command, event.tick) {
            return;
        }
        let wanted = match god {
            God::You => format!("{what}, year {}", year(event.tick)),
            God::Rival => format!(
                "The rival's {}, year {}",
                deed_noun(command),
                year(event.tick)
            ),
        };
        let title = self.claim(wanted);
        self.orders.push(Order {
            event: event.id,
            since: event.tick,
            title,
        });
    }

    fn event(&mut self, world: &World, event: &Event) {
        let (id, tick) = (event.id, event.tick);
        self.standing(world, event);
        if world.gods.is_some() {
            self.of_gods(world, event);
        }
        match &event.kind {
            EventKind::Founding => self.founding(world, event),
            EventKind::Command(command) => self.order(world, event, God::You, *command),
            EventKind::RivalDeed(command) => self.order(world, event, God::Rival, *command),
            EventKind::WentHungry => {
                self.hungry.extend(event.people.iter().copied());
                let hungry = self.hungry.len();
                let hunger = self.hunger.get_or_insert_with(|| Hunger {
                    first: id,
                    since: tick,
                    over: None,
                    too_late: false,
                    deaths: Vec::new(),
                    left: Vec::new(),
                    peak: 0,
                    title: None,
                });
                hunger.over = None;
                hunger.too_late = false;
                hunger.peak = hunger.peak.max(hungry);
                self.weigh_hunger();
            }
            EventKind::HungerEnded | EventKind::SetOut { .. } => self.fed(event),
            EventKind::FellIll => self.fell_ill(world, event),
            EventKind::Recovered => self.well(event),
            EventKind::Died { reason, age } => {
                self.residents -= 1;
                if *reason == DeathReason::Fever
                    && let Some(sickness) = &mut self.sickness
                {
                    sickness.deaths.push(id);
                }
                self.well(event);
                if matches!(reason, DeathReason::Starvation | DeathReason::Weakness) {
                    if let Some(hunger) = &mut self.hunger {
                        hunger.deaths.push((tick, id));
                        if self.hungry.is_empty() {
                            hunger.over = Some((tick, id));
                            hunger.too_late = true;
                        }
                        self.weigh_hunger();
                    }
                    self.winter_death(world, id);
                }
                self.fed(event);
                for p in &event.people {
                    self.gone.remove(p);
                }
                if *age >= OLD_AGE && *age > self.oldest {
                    self.oldest = *age;
                    self.eldest(world, event, *age);
                }
            }
            EventKind::Left { reason } => {
                if *reason == LeaveReason::Hunger
                    && let Some(hunger) = &mut self.hunger
                {
                    hunger.left.push((tick, id, event.people.len()));
                    self.weigh_hunger();
                }
                self.fed(event);
                for p in &event.people {
                    self.gone.insert(*p, id);
                }
            }
            EventKind::Born | EventKind::Arrived { .. } => self.newcomer = Some(id),
            EventKind::Returned { .. } => {
                self.newcomer = Some(id);
                self.homecoming(world, event);
            }
            EventKind::Settled { from, set_out } => {
                self.newcomer = Some(id);
                // Their own coming home is told as that.
                if event.people.iter().any(|p| self.gone.contains_key(p)) {
                    self.homecoming(world, event);
                } else {
                    let origin = Far {
                        land: *from,
                        event: *set_out,
                    };
                    self.family(world, event, origin);
                }
            }
            EventKind::HeavyRain { .. } => self.downpour = Some(id),
            EventKind::CaravanSold { from, grams, .. } => {
                self.traders(world, event, *from, *grams);
            }
            EventKind::StockTurned {
                source,
                band: StockBand::Scarce,
                ..
            } => self.scarcity(world, event, *source),
            EventKind::HarvestDone { grams, .. } => self.harvest(world, event, *grams),
            EventKind::GranaryRecovered { days } => self.caravan(world, event, *days),
            EventKind::CustomChanged { kind, from, to, .. } => {
                self.new_way(world, event, *kind, [*from, *to]);
            }
            EventKind::WeatherTurned { regime } => self.weather(world, event, *regime),
            EventKind::WinterCame { .. } => {
                self.winter = Some(Winter {
                    sent: None,
                    came: id,
                    since: tick,
                    deaths: Vec::new(),
                    title: None,
                });
            }
            EventKind::WinterEnded { .. } => {
                if let Some(winter) = self.winter.take()
                    && winter.title.is_some()
                {
                    let entry = winter_entry(world, &winter, tick, Some(id), false);
                    self.done.push(entry);
                }
            }
            EventKind::WorkFinished { work, nth, days } => {
                self.finished(world, event, *work, *nth, *days);
            }
            EventKind::WorkRuined { work, nth } => self.ruined(world, event, *work, *nth),
            EventKind::HouseBurned | EventKind::StoreBurned { .. } => self.burned(world, event),
            _ => {}
        }
    }

    fn finished(&mut self, world: &World, event: &Event, work: WorkKind, nth: u32, days: i32) {
        self.works.0 += 1;
        self.stood.insert((work, nth), (event.tick, event.id));
        if !self.built.insert(work) {
            return;
        }
        let what = work.title();
        let title = format!("The first {what}, year {}", year(event.tick));
        let mut text = format!(
            "The village finished its first {what} {} after it was begun.",
            plural(days.max(0) as usize, "day", "days")
        );
        let begun = self.latest(world, |e| {
            matches!(e.kind, EventKind::WorkBegun { work: w, nth: n, .. } if (w, n) == (work, nth))
        });
        let champion = begun.and_then(|b| b.people.first().copied());
        if let Some(who) = champion {
            let idea = begun.and_then(|b| faith::author(world, *b.causes.first()?));
            let given = idea.map_or(String::new(), |god| {
                format!(", whispered by {}", faith::name(god))
            });
            let name = world.person(who).name();
            text += &format!(" It was the idea of {name}{given}.");
        }
        let mut told = Told::of(world, EntryKind::FirstWork, event, title, text);
        if let Some(begun) = begun {
            told.span.0 = begun.tick;
            told.events.push(begun.id);
            told.causes = begun.causes.iter().map(|c| here(world, *c)).collect();
        }
        told.people = champion.into_iter().collect();
        self.tell(world, told);
    }

    fn ruined(&mut self, world: &World, event: &Event, work: WorkKind, nth: u32) {
        self.works.1 += 1;
        let Some((since, finished)) = self.stood.remove(&(work, nth)) else {
            return;
        };
        let stood = event.tick - since;
        if stood < OLD_WORK {
            return;
        }
        let what = work.title();
        let title = format!("The {what} falls, year {}", year(event.tick));
        let text = format!(
            "The {what} had stood for {} when it fell to ruin.",
            span_words(stood)
        );
        let mut told = Told::of(world, EntryKind::Ruin, event, title, text);
        told.span.0 = since;
        told.events.push(finished);
        self.tell(world, told);
    }

    /// Kept until the day is over, as one storm may light more than one roof.
    fn burned(&mut self, world: &World, event: &Event) {
        if let Some(fire) = &mut self.fire {
            fire.events.push(event.id);
            return;
        }
        if event.kind == EventKind::HouseBurned
            && let Some(god) = faith::author(world, event.id)
            && !self.worth_a_fire(god, event.tick)
        {
            return;
        }
        let title = self.claim(format!("Fire, year {}", year(event.tick)));
        self.fire = Some(Blaze {
            since: event.tick,
            events: vec![event.id],
            title,
        });
    }

    fn weigh_hunger(&mut self) {
        let residents = self.residents.max(1) as usize;
        let Some(hunger) = self.hunger.as_ref().filter(|h| h.title.is_none()) else {
            return;
        };
        let left: usize = hunger.left.iter().map(|l| l.2).sum();
        let grave = hunger.deaths.len() >= HUNGER_DEATHS
            || left >= HUNGER_LEFT
            || hunger.peak * 100 >= residents * HUNGER_SHARE;
        if !grave {
            return;
        }
        let season = season_word(Date::at(hunger.since).season());
        let wanted = format!("The hungry {season} of year {}", year(hunger.since));
        let title = self.claim(wanted);
        if let Some(hunger) = &mut self.hunger {
            hunger.title = Some(title);
        }
    }

    /// These people are hungry here no more.
    fn fed(&mut self, event: &Event) {
        let before = self.hungry.len();
        for p in &event.people {
            self.hungry.remove(p);
        }
        if before > 0
            && self.hungry.is_empty()
            && let Some(hunger) = &mut self.hunger
        {
            hunger.over = Some((event.tick, event.id));
        }
    }

    fn fell_ill(&mut self, world: &World, event: &Event) {
        let Some(order) = event.causes.first().and_then(|c| world.events.get(*c)) else {
            return;
        };
        self.ill.extend(event.people.iter().copied());
        if self.sickness.is_none() {
            let title = self.claim(format!("The fever of year {}", year(event.tick)));
            self.sickness = Some(Sickness {
                first: event.id,
                since: event.tick,
                sent: Vec::new(),
                latest: order.tick,
                fell: 0,
                deaths: Vec::new(),
                over: None,
                title,
            });
        }
        if let Some(sickness) = &mut self.sickness {
            sickness.fell += 1;
            if !sickness.sent.contains(&order.id) {
                sickness.sent.push(order.id);
            }
            sickness.latest = sickness.latest.max(order.tick);
            sickness.over = None;
        }
    }

    /// These are ill no more, one way or the other.
    fn well(&mut self, event: &Event) {
        let before = self.ill.len();
        for p in &event.people {
            self.ill.remove(p);
        }
        if before > 0
            && self.ill.is_empty()
            && let Some(sickness) = &mut self.sickness
        {
            sickness.over = Some((event.tick, event.id));
        }
    }

    fn winter_death(&mut self, world: &World, id: EventId) {
        let cold = self.spell.as_ref().filter(|s| s.regime == Regime::Cold);
        let sent = cold.and_then(|s| faith::author(world, s.turn).or(s.held.map(|h| h.0)));
        let Some(winter) = &mut self.winter else {
            return;
        };
        winter.sent = winter.sent.or(sent);
        winter.deaths.push(id);
        if winter.deaths.len() >= WINTER_DEATHS && winter.title.is_none() {
            let wanted = format!("The killing winter of year {}", year(winter.since));
            let title = self.claim(wanted);
            if let Some(winter) = &mut self.winter {
                winter.title = Some(title);
            }
        }
    }

    fn weather(&mut self, world: &World, event: &Event, regime: Regime) {
        if self.spell.as_ref().is_some_and(|s| s.regime == regime) {
            return;
        }
        if let Some(spell) = self.spell.take()
            && spell.title.is_some()
        {
            let entry = spell_entry(world, &spell, event.tick, Some(event.id), false);
            self.done.push(entry);
        }
        if matches!(regime, Regime::Drought | Regime::Cold) {
            self.spell = Some(Spell {
                turn: event.id,
                since: event.tick,
                regime,
                title: None,
                held: None,
            });
        }
    }

    fn founding(&mut self, world: &World, event: &Event) {
        let people = founders(world);
        self.residents = people as i32;
        let title = format!("The founding in {}", place(world));
        let text = format!(
            "{} founded a village in {}.",
            plural(people, "person", "people"),
            place(world)
        );
        self.tell(
            world,
            Told::of(world, EntryKind::Founding, event, title, text),
        );
    }

    fn harvest(&mut self, world: &World, event: &Event, grams: i64) {
        let (tick, known) = (event.tick, self.harvests >= HARVESTS_KNOWN);
        let due = |told: Option<Tick>| told.is_none_or(|t| tick >= t + HARVEST_GAP);
        let told = if known && grams > self.best && due(self.best_told) {
            self.best_told = Some(tick);
            Some((EntryKind::GreatHarvest, "great", "most"))
        } else if known && grams < self.worst && due(self.worst_told) {
            self.worst_told = Some(tick);
            Some((EntryKind::ThinHarvest, "thin", "least"))
        } else {
            None
        };
        self.best = self.best.max(grams);
        self.worst = if self.harvests == 0 {
            grams
        } else {
            self.worst.min(grams)
        };
        self.harvests += 1;
        if let Some((kind, sort, than)) = told {
            let title = format!("The {sort} harvest of year {}", year(tick));
            let text = format!(
                "The harvest brought in {} of grain, the {than} of any harvest until then.",
                tonnes(grams)
            );
            self.tell(world, Told::of(world, kind, event, title, text));
        }
    }

    fn caravan(&mut self, world: &World, event: &Event, days: i32) {
        if self
            .caravan_told
            .is_some_and(|t| event.tick < t + CARAVAN_GAP)
        {
            return;
        }
        let brought = event.causes.iter().find_map(|c| {
            let cause = world.events.get(*c)?;
            match cause.kind {
                EventKind::CaravanCame { grams, .. } => {
                    Some((cause, grams, "traders from beyond the map".to_string()))
                }
                EventKind::CaravanSold { from, grams, .. } if grams > 0 => {
                    let who = format!("a caravan from {}", from.profile().place);
                    Some((cause, grams, who))
                }
                _ => None,
            }
        });
        let Some((cause, grams, who)) = brought else {
            return;
        };
        self.caravan_told = Some(event.tick);
        let title = format!("The caravan of year {}", year(cause.tick));
        let text = format!(
            "{} sold the village {} of grain and the store recovered, enough for {}.",
            capitalise(who),
            tonnes(grams),
            plural(days.max(0) as usize, "day", "days")
        );
        let mut told = Told::of(world, EntryKind::Caravan, cause, title, text);
        told.span = (cause.tick, event.tick);
        told.events.push(event.id);
        told.causes.push(here(world, cause.id));
        told.causes.extend(cause.kind.far_cause());
        self.tell(world, told);
    }

    fn family(&mut self, world: &World, event: &Event, origin: Far) {
        if !is_family(event) {
            return;
        }
        let first = self.from.insert(origin.land);
        let large = event.people.len() >= LARGE_FAMILY
            && self.large_told.is_none_or(|t| event.tick >= t + LARGE_GAP);
        if !first && !large {
            return;
        }
        let surname = event
            .household
            .and_then(|h| world.households.get(h.index()))
            .map_or("", |h| h.surname.as_str());
        let from = origin.land.profile().place;
        let title = if first {
            format!("The first family from {from}")
        } else {
            self.large_told = Some(event.tick);
            format!("The {surname} household arrives, year {}", year(event.tick))
        };
        let text = format!(
            "The {surname} household, {}, came from {from} and settled in {}.",
            plural(event.people.len(), "person", "people"),
            place(world)
        );
        let mut told = Told::of(world, EntryKind::Family, event, title, text);
        told.causes.push(origin);
        self.tell(world, told);
    }

    fn homecoming(&mut self, world: &World, event: &Event) {
        let left = event
            .people
            .iter()
            .filter_map(|p| Some((*p, world.events.get(*self.gone.get(p)?)?)))
            .min_by_key(|(p, left)| (left.tick, *p));
        for p in &event.people {
            self.gone.remove(p);
        }
        let Some((who, left)) = left else {
            return;
        };
        let away = event.tick - left.tick;
        if away < LONG_AWAY
            || self
                .home_told
                .is_some_and(|t| event.tick < t + HOMECOMING_GAP)
        {
            return;
        }
        self.home_told = Some(event.tick);
        let name = world.person(who).name();
        let title = format!("{name} comes home, year {}", year(event.tick));
        let with = match event.people.len() - 1 {
            0 => String::new(),
            n => format!(" with {}", plural(n, "other", "others")),
        };
        let text = format!(
            "After {} away, {name} came back to {}{with}.",
            plural((away / YEAR) as usize, "year", "years"),
            place(world)
        );
        let mut told = Told::of(world, EntryKind::Homecoming, event, title, text);
        told.causes = vec![here(world, left.id)];
        told.people = vec![who];
        self.tell(world, told);
    }

    fn eldest(&mut self, world: &World, event: &Event, age: i32) {
        let Some(who) = event.people.first().copied() else {
            return;
        };
        let name = world.person(who).name();
        let title = format!("{name} reaches {age}");
        let text = format!(
            "{name} died at {age}, older than anybody who had died in {} before.",
            place(world)
        );
        let mut told = Told::of(world, EntryKind::Oldest, event, title, text);
        told.people = vec![who];
        self.tell(world, told);
    }

    fn month(&mut self, world: &World, row: &MonthRow) {
        self.residents = row.residents;
        self.grown(world, row);
        self.rains(world, row);
        self.year_end(world, row);
    }

    /// The village passing a size. Of several passed at once, the furthest.
    fn grown(&mut self, world: &World, row: &MonthRow) {
        let people = row.residents;
        self.has_been_below |= people < MORE_THAN[0];
        let mut passed = None;
        for mark in MORE_THAN {
            let counts = mark != MORE_THAN[0] || self.has_been_below;
            if people >= mark && counts && self.above.insert(mark) {
                passed = Some(mark);
            }
        }
        let news = self.newcomer.and_then(|id| world.events.get(id));
        if let (Some(mark), Some(news)) = (passed, news) {
            let title = format!("{mark} people in {}", place(world));
            let text = format!("The village grew to {people} people.");
            let mut told = Told::of(world, EntryKind::Grown, news, title, text);
            told.span.1 = row.tick;
            self.tell(world, told);
        }
        let mut fallen = None;
        for mark in FEWER_THAN {
            if people < mark && self.below.insert(mark) {
                fallen = Some(mark);
            }
        }
        // The latest to have left or died.
        let lost = |e: &Event| {
            let gone = matches!(e.kind, EventKind::Left { .. } | EventKind::SetOut { .. });
            gone || died_here(e)
        };
        if let Some(mark) = fallen
            && let Some(loss) = self.latest(world, lost)
        {
            let title = format!("Fewer than {mark} in {}", place(world));
            let text = match people {
                0 => "Nobody was left in the village.".to_string(),
                1 => "Only 1 person was left in the village.".to_string(),
                _ => format!("Only {people} people were left in the village."),
            };
            let mut told = Told::of(world, EntryKind::Shrunk, loss, title, text);
            told.span.1 = row.tick;
            self.tell(world, told);
        }
    }

    fn rains(&mut self, world: &World, row: &MonthRow) {
        let record = row.rain_um > self.wettest;
        self.wettest = self.wettest.max(row.rain_um);
        let due = row.tick >= 5 * YEAR && self.rain_told.is_none_or(|t| row.tick >= t + RAIN_GAP);
        if !record || !due {
            return;
        }
        let downpour = self.downpour.and_then(|id| world.events.get(id));
        let Some(rain) = downpour.filter(|r| r.tick > row.tick - MONTH) else {
            return;
        };
        self.rain_told = Some(row.tick);
        let title = format!("The great rains of year {}", year(rain.tick));
        let text = format!(
            "{} mm of rain fell in a month, more than in any month until then.",
            row.rain_um / 1000
        );
        let mut text = text;
        let month = since_tick(world, row.tick - MONTH).take_while(|e| e.tick <= row.tick);
        let sent = month
            .filter(|_| world.gods.is_some())
            .find_map(|e| match e.kind.deed()? {
                (god, Command::Rain { .. }) => Some(god),
                _ => None,
            });
        if let Some(god) = sent {
            text += &format!(" Some of it was sent by {}.", faith::name(god));
        }
        let mut told = Told::of(world, EntryKind::Rain, rain, title, text);
        told.span.1 = row.tick;
        self.tell(world, told);
    }

    /// The first of the households of the first month to be heard of after
    /// fifty years. Only the log is asked: what a household is now may change.
    fn standing(&mut self, world: &World, event: &Event) {
        if self.fifty || event.tick < HOUSE_AGE {
            return;
        }
        let first = world.months.first().map_or(0, |row| row.households);
        let Some(home) = event
            .household
            .filter(|h| (h.index() as i64) < i64::from(first))
            .and_then(|h| world.households.get(h.index()))
        else {
            return;
        };
        self.fifty = true;
        let name = &home.surname;
        let title = format!("Fifty years of the {name} household");
        let text = format!(
            "The {name} household, one of the first in {}, was still heard of after 50 years.",
            place(world)
        );
        let mut told = Told::of(world, EntryKind::Household, event, title, text);
        told.span.0 = 0;
        told.events.push(EventId(0));
        told.causes = vec![here(world, EventId(0))];
        self.tell(world, told);
    }

    /// At the end of a year: was it the fullest of births, deaths or departures?
    fn year_end(&mut self, world: &World, row: &MonthRow) {
        for (sum, n) in self.year.iter_mut().zip([row.births, row.deaths, row.left]) {
            *sum += n;
        }
        self.age.0 += row.births;
        self.age.1 += row.deaths;
        if row.tick % YEAR != 0 {
            return;
        }
        let (counted, ended) = (std::mem::take(&mut self.year), year(row.tick - 1));
        for (i, count) in counted.into_iter().enumerate() {
            let due = self.year_told[i].is_none_or(|t| row.tick >= t + YEAR_GAP);
            let record = count > self.most[i] && count >= MANY && ended > YEARS_KNOWN;
            self.most[i] = self.most[i].max(count);
            if !(record && due) {
                continue;
            }
            let there = place(world);
            let (kind, what, text): (_, _, String) = match i {
                0 => (
                    EntryKind::Births,
                    "cradles",
                    format!("{count} children were born in {there}"),
                ),
                1 => (
                    EntryKind::Deaths,
                    "graves",
                    format!("{count} people died in {there} in one year"),
                ),
                _ => (
                    EntryKind::Departures,
                    "farewells",
                    format!("{count} people left {there} in one year"),
                ),
            };
            // What the rows count, so there is one within the year.
            let is = |e: &Event| match kind {
                EntryKind::Births => e.kind == EventKind::Born,
                EntryKind::Deaths => died_here(e),
                _ => matches!(e.kind, EventKind::Left { .. }),
            };
            let Some(last) = self.latest(world, is) else {
                continue;
            };
            self.year_told[i] = Some(row.tick);
            let title = format!("The many {what} of year {ended}");
            let text = format!("{text}, more than in any year before.");
            let mut told = Told::of(world, kind, last, title, text);
            told.span.1 = row.tick;
            self.tell(world, told);
        }
        if row.tick % AGE_OF == 0 {
            self.decade(world, row, ended);
        }
    }

    fn decade(&mut self, world: &World, row: &MonthRow, ended: i64) {
        let (births, deaths) = std::mem::take(&mut self.age);
        // The latest birth of these years or, in a dying land, whatever they still saw.
        let since = row.tick - AGE_OF;
        let born = self.latest(world, |e| e.kind == EventKind::Born);
        let lately = |e: &&Event| e.tick > since;
        let last = born
            .filter(lately)
            .or_else(|| self.latest(world, died_here).filter(lately))
            .or_else(|| self.latest(world, |_| true).filter(lately));
        let Some(last) = last else {
            return;
        };
        let title = format!("{ended} years in {}", place(world));
        let count = |n: i32, one, many| plural(n.max(0) as usize, one, many);
        let lived = match row.residents {
            0 => "Nobody lived in the village.".to_string(),
            n => format!(
                "{} lived in {}.",
                count(n, "person", "people"),
                count(row.households, "household", "households")
            ),
        };
        let born = match births {
            0 => "no child".to_string(),
            n => count(n, "child", "children"),
        };
        let died = match deaths {
            0 => "nobody".to_string(),
            n => count(n, "person", "people"),
        };
        let mut text = format!("{lived} In ten years {born} had been born and {died} had died.");
        let (finished, fallen) = std::mem::take(&mut self.works);
        if finished > 0 {
            let many = "works were finished";
            text += &format!(" {}.", plural(finished, "work was finished", many));
        }
        if fallen > 0 {
            let many = "works fell to ruin";
            text += &format!(" {}.", plural(fallen, "work fell to ruin", many));
        }
        if world.gods.is_some()
            && let Some(line) = self.faith_line()
        {
            text += &format!(" {line}");
        }
        let mut told = Told::of(world, EntryKind::Decade, last, title, text);
        told.span.1 = row.tick;
        told.causes.clear();
        self.tell(world, told);
    }

    fn traders(&mut self, world: &World, event: &Event, from: Homeland, grams: i64) {
        if grams == 0 || !self.traders.insert(from) {
            return;
        }
        let other = from.profile().place;
        let title = format!("The first traders from {other}");
        let text = format!(
            "A caravan came from {other} for the first time and sold {} of grain.",
            tonnes(grams)
        );
        let mut told = Told::of(world, EntryKind::Traders, event, title, text);
        told.causes.extend(event.kind.far_cause());
        self.tell(world, told);
    }

    fn scarcity(&mut self, world: &World, event: &Event, source: FoodSource) {
        let (name, what) = match source {
            FoodSource::Game => ("game", "Game grows scarce"),
            FoodSource::Fish => ("fish", "The fish grow scarce"),
            FoodSource::Herd => ("herds", "The herds grow thin"),
            FoodSource::Nuts => ("nuts", "Nuts and honey grow scarce"),
            FoodSource::Dates => ("dates", "Dates grow scarce"),
        };
        let told = self.scarce_told.get(name);
        if told.is_some_and(|t| event.tick < t + SCARCE_GAP) {
            return;
        }
        self.scarce_told.insert(name, event.tick);
        let title = format!("{what}, year {}", year(event.tick));
        let text = format!("{}.", describe(world, event));
        self.tell(
            world,
            Told::of(world, EntryKind::Scarcity, event, title, text),
        );
    }

    /// The stories that have not ended.
    fn open(&self, world: &World, entries: &mut Vec<Entry>) {
        let now = world.tick;
        let worth = |h: &&Hunger| world.gods.is_none() || !faith::slight(h);
        if let Some(hunger) = self
            .hunger
            .as_ref()
            .filter(|h| h.title.is_some())
            .filter(worth)
        {
            // Fed again, but not for long enough to call it over.
            let until = hunger.over.map_or(now, |(at, _)| at);
            entries.push(hunger_entry(world, hunger, until, true));
        }
        if let Some(sickness) = &self.sickness {
            // Nobody is ill, but more may yet be struck.
            let until = sickness.over.map_or(now, |(at, _)| at);
            let sent = faith::sent_by(world, &sickness.sent).is_some();
            if self.fever_due(sent, sickness.since, sickness.deaths.len()) {
                entries.push(fever_entry(world, sickness, until, true));
            }
        }
        if let Some(spell) = self.spell.as_ref().filter(|s| s.title.is_some()) {
            entries.push(spell_entry(world, spell, now, None, true));
        }
        if let Some(winter) = self.winter.as_ref().filter(|w| w.title.is_some()) {
            entries.push(winter_entry(world, winter, now, None, true));
        }
        if let Some(fire) = &self.fire {
            entries.push(fire_entry(world, fire, true));
        }
        let trials = self.trials.iter().map(|t| &t.entry);
        entries.extend(trials.chain(self.faith.open_shrines()).map(|entry| Entry {
            going: true,
            ..entry.clone()
        }));
        for order in &self.orders {
            entries.extend(order_entry(world, order, now, true));
        }
    }
}

/// One person alone is not yet a family.
fn is_family(event: &Event) -> bool {
    event.people.len() >= 2
}

/// Whether a family has come over the road into a land that none of them lived in
/// before. Those who come home are told as that.
fn family_moved(world: &World, event: &Event) -> bool {
    let known = |p: &PersonId| world.events.history(*p).first() < Some(&event.id);
    matches!(event.kind, EventKind::Settled { .. })
        && is_family(event)
        && !event.people.iter().any(known)
}

/// Somebody died in the village, not away from it.
fn died_here(event: &Event) -> bool {
    matches!(event.kind, EventKind::Died { .. }) && !event.approximate
}

fn here(world: &World, event: EventId) -> Far {
    Far {
        land: world.homeland,
        event,
    }
}

/// The most telling event behind `from`, no further back than `since`. `rank`
/// says how telling one is; the lowest wins, and of equals the nearest.
fn behind(
    world: &World,
    from: EventId,
    since: Tick,
    rank: impl Fn(&Event) -> Option<(u8, &'static str)>,
) -> Option<(EventId, &'static str)> {
    const DEPTH: usize = 8;
    let mut seen = BTreeSet::from([from]);
    let mut layer = vec![from];
    let mut best: Option<(u8, EventId, &'static str)> = None;
    for _ in 0..DEPTH {
        let mut next = Vec::new();
        for id in layer {
            let Some(event) = world.events.get(id) else {
                continue;
            };
            if let Some((score, what)) = rank(event)
                && best.is_none_or(|b| score < b.0)
            {
                best = Some((score, id, what));
            }
            for cause in &event.causes {
                let near = world.events.get(*cause).is_some_and(|c| c.tick >= since);
                if near && seen.insert(*cause) {
                    next.push(*cause);
                }
            }
        }
        layer = next;
    }
    best.map(|(_, id, what)| (id, what))
}

fn beginning(event: &Event) -> Option<(u8, &'static str)> {
    Some(match &event.kind {
        EventKind::Command(Command::Drought { .. }) => (0, "you ordered a drought"),
        EventKind::Command(Command::Cold { .. }) => (0, "you ordered a cold spell"),
        EventKind::RivalDeed(Command::Drought { .. }) => (0, "the rival ordered a drought"),
        EventKind::RivalDeed(Command::Cold { .. }) => (0, "the rival ordered a cold spell"),
        EventKind::WeatherTurned {
            regime: Regime::Drought,
        } => (1, "the rains failed"),
        EventKind::WeatherTurned {
            regime: Regime::Cold,
        } => (2, "the weather turned cold"),
        EventKind::HarvestDone {
            per_ha_permille, ..
        } if *per_ha_permille < 700 => (3, "a poor harvest"),
        EventKind::WeatherTurned {
            regime: Regime::Dry,
        } => (4, "a dry spell"),
        EventKind::StockTurned {
            source,
            band: StockBand::Scarce,
            ..
        } => (
            5,
            match source {
                FoodSource::Game => "game grew scarce",
                FoodSource::Fish => "fish grew scarce",
                FoodSource::Herd => "the herds grew thin",
                FoodSource::Nuts => "nuts and honey grew scarce",
                FoodSource::Dates => "dates grew scarce",
            },
        ),
        EventKind::WorkScarce => (6, "work stopped paying for food"),
        EventKind::GranaryEmpty => (7, "the granary ran empty"),
        EventKind::GranaryLow { .. } => (8, "the granary ran low"),
        EventKind::FellIll => (5, "a fever"),
        _ => return None,
    })
}

fn relief(event: &Event) -> Option<&'static str> {
    Some(match &event.kind {
        EventKind::Command(Command::GiftGrain { .. }) => "with your gift of grain",
        EventKind::Command(Command::OpenStores { .. }) => "thanks to the stores you opened",
        EventKind::Command(Command::GiftMoney { .. }) => "with your gift of silver",
        EventKind::RivalDeed(Command::GiftGrain { .. }) => "with the rival's gift of grain",
        EventKind::RivalDeed(Command::OpenStores { .. }) => "thanks to the stores the rival opened",
        EventKind::RivalDeed(Command::GiftMoney { .. }) => "with the rival's gift of silver",
        EventKind::CaravanSold { grams: 1.., .. } | EventKind::CaravanCame { .. } => {
            "when a caravan brought grain"
        }
        EventKind::HarvestDone { .. } => "with the harvest",
        EventKind::FoodWon { .. } => "when food came in from the wild and the herds",
        EventKind::WorkReturned => "when work paid for food again",
        _ => return None,
    })
}

/// What ended a hunger that began at `since`, if the log can tell: the latest
/// relief among the causes of `end`. Only what itself made things better is
/// followed back. Behind the trouble that was ended lies what brought it about.
fn ended_by(world: &World, end: &Event, since: Tick) -> Option<(EventId, &'static str)> {
    let better = |k: &EventKind| {
        matches!(
            k,
            EventKind::HungerEnded
                | EventKind::HouseholdFed
                | EventKind::GranaryRecovered { .. }
                | EventKind::PriceFell { .. }
                | EventKind::WorkReturned
        )
    };
    let mut seen = BTreeSet::from([end.id]);
    let mut todo = vec![end];
    let mut found: Option<(EventId, &'static str)> = None;
    while let Some(event) = todo.pop() {
        // A crop has no event of its own until all of it is in. While it comes in,
        // what it betters cites the sowing.
        let crop = |c: &EventId| {
            let cause = world.events.get(*c);
            cause.is_some_and(|c| matches!(c.kind, EventKind::FieldsSown { .. }))
        };
        let ripe = better(&event.kind) && event.causes.iter().any(crop);
        let words = relief(event).or(ripe.then_some("as the new harvest came in"));
        if let Some(words) = words
            && found.is_none_or(|(latest, _)| event.id > latest)
            && helped(world, event, end)
        {
            found = Some((event.id, words));
        }
        if !better(&event.kind) {
            continue;
        }
        let causes = event.causes.iter().filter_map(|c| world.events.get(*c));
        for cause in causes.filter(|c| c.tick >= since) {
            if seen.insert(cause.id) {
                todo.push(cause);
            }
        }
    }
    found
}

/// Whether `relief`, a cause of `end`, can be said to have brought it. Stores
/// are cited by whom they feed at the time. Anything else must have come lately,
/// and food must not have been too little: then it is cited by trouble as well.
fn helped(world: &World, relief: &Event, end: &Event) -> bool {
    if matches!(relief.kind.deed(), Some((_, Command::OpenStores { .. }))) {
        return true;
    }
    let trouble = |e: &Event| {
        matches!(
            e.kind,
            EventKind::GranaryLow { .. }
                | EventKind::GranaryEmpty
                | EventKind::PriceRose { .. }
                | EventKind::HouseholdShort { .. }
                | EventKind::WorkScarce
                | EventKind::WentHungry
                | EventKind::Weakened
        ) && e.causes.contains(&relief.id)
    };
    let after = relief.id.index() + 1..end.id.index();
    end.tick - relief.tick <= RELIEF_FELT
        && !after
            .filter_map(|n| world.events.get(EventId(n as u32)))
            .any(trouble)
}

fn hunger_entry(world: &World, hunger: &Hunger, until: Tick, going: bool) -> Entry {
    let since = hunger.since;
    let deaths: Vec<EventId> = hunger
        .deaths
        .iter()
        .filter(|d| d.0 <= until)
        .map(|d| d.1)
        .collect();
    let left: Vec<_> = hunger.left.iter().filter(|l| l.0 <= until).collect();
    let gone: usize = left.iter().map(|l| l.2).sum();
    let mut events = vec![hunger.first];
    let mut causes = Vec::new();
    let mut people = Vec::new();

    let mut text = String::new();
    if let Some((event, words)) = behind(world, hunger.first, since - 2 * YEAR, beginning) {
        causes.push(here(world, event));
        let named = words.starts_with("you ") || words.starts_with("the rival");
        let doing = faith::author(world, event).filter(|_| !named);
        let doing = doing.map_or(String::new(), |god| {
            format!(", which was {} doing", faith::whose(god))
        });
        text = format!("It began after {words}{doing}. ");
    }
    let named = deaths
        .first()
        .and_then(|id| world.events.get(*id))
        .and_then(|e| {
            let who = *e.people.first()?;
            people.push(who);
            let person = world.person(who);
            Some(format!("{}, {}", person.name(), person.age(e.tick)))
        });
    let died = match (deaths.len(), named) {
        (0, _) => "nobody died of hunger".to_string(),
        (1, Some(name)) => format!("1 person died of hunger: {name}"),
        (n, Some(name)) => format!(
            "{} died of hunger, the first of them {name}",
            plural(n, "person", "people")
        ),
        (n, None) => format!("{} died of hunger", plural(n, "person", "people")),
    };
    let went = match gone {
        0 => "nobody left for want of food".to_string(),
        n => format!("{} left for want of food", plural(n, "person", "people")),
    };
    let lead = if going { "So far, in" } else { "In" };
    text += &format!("{lead} {}, {died}; {went}.", span_words(until - since));
    events.extend(deaths.first());
    events.extend(left.first().map(|l| l.1));

    if going {
        text += " It is not over yet.";
    } else if let Some(last) = hunger.over.and_then(|(_, id)| world.events.get(id)) {
        if hunger.too_late {
            text += " For the last to die, food came too late.";
        } else if matches!(last.kind, EventKind::Died { .. } | EventKind::Left { .. }) {
            text += " It ended only when the last of the hungry had died or gone.";
        } else if let Some((event, words)) = ended_by(world, last, since) {
            causes.push(here(world, event));
            text += &format!(" It ended {words}.");
        }
        events.push(last.id);
    }
    // The first to go hungry is what a click should show; no event twice.
    let mut seen = BTreeSet::new();
    events.retain(|e| seen.insert(*e));
    Entry {
        land: world.homeland,
        tick: since,
        until,
        going,
        kind: EntryKind::Hunger,
        title: hunger.title.clone().unwrap_or_default(),
        text,
        events,
        causes,
        people,
        weighty: !deaths.is_empty(),
    }
}

fn fever_entry(world: &World, sickness: &Sickness, until: Tick, going: bool) -> Entry {
    let mut people = Vec::new();
    let named = sickness
        .deaths
        .first()
        .and_then(|id| world.events.get(*id))
        .and_then(|e| {
            let who = *e.people.first()?;
            people.push(who);
            let person = world.person(who);
            Some(format!("{}, {}", person.name(), person.age(e.tick)))
        });
    let died = match (sickness.deaths.len(), named) {
        (0, _) => "nobody died of it".to_string(),
        (1, Some(name)) => format!("1 person died of it: {name}"),
        (n, Some(name)) => format!(
            "{} died of it, the first of them {name}",
            plural(n, "person", "people")
        ),
        (n, None) => format!("{} died of it", plural(n, "person", "people")),
    };
    let lead = if going { "So far, in" } else { "In" };
    let mut text = format!(
        "{lead} {}, {} fell ill with fever; {died}.",
        span_words(until - sickness.since),
        plural(sickness.fell, "person", "people")
    );
    if let Some(sent) = faith::sent_by(world, &sickness.sent) {
        text += &format!(" {sent}");
    }
    if going {
        text += " It is not over yet.";
    }
    let mut events = vec![sickness.first];
    events.extend(sickness.deaths.first());
    events.extend(sickness.over.map(|o| o.1));
    let mut seen = BTreeSet::new();
    events.retain(|e| seen.insert(*e));
    Entry {
        land: world.homeland,
        tick: sickness.since,
        until,
        going,
        kind: EntryKind::Fever,
        title: sickness.title.clone(),
        text,
        events,
        causes: sickness.sent.iter().map(|o| here(world, *o)).collect(),
        people,
        weighty: !sickness.deaths.is_empty(),
    }
}

fn spell_entry(
    world: &World,
    spell: &Spell,
    until: Tick,
    end: Option<EventId>,
    going: bool,
) -> Entry {
    let lasted = span_words(until - spell.since);
    let cold = spell.regime == Regime::Cold;
    let text = match (cold, going) {
        (false, false) => format!("The rains failed for {lasted}."),
        (false, true) => format!("The rains have failed for {lasted} now."),
        (true, false) => format!("The cold held for {lasted}."),
        (true, true) => format!("The cold has held for {lasted} now."),
    };
    let text = match faith::author(world, spell.turn) {
        None => text,
        Some(god) => {
            let who = capitalise(faith::name(god).into());
            let has = if god == God::You { "have" } else { "has" };
            match (cold, going) {
                (false, false) => format!("{who} held back the rains for {lasted}."),
                (false, true) => format!("{who} {has} held back the rains for {lasted} now."),
                (true, false) => format!("{who} sent a cold that held for {lasted}."),
                (true, true) => format!("{who} sent a cold that has held for {lasted} now."),
            }
        }
    };
    let text = match spell.held {
        None => text,
        Some((god, _)) => {
            let who = capitalise(faith::name(god).into());
            format!("{text} {who} made it last.")
        }
    };
    let mut events = vec![spell.turn];
    events.extend(spell.held.map(|h| h.1));
    events.extend(end);
    let turn = world.events.get(spell.turn);
    Entry {
        land: world.homeland,
        tick: spell.since,
        until,
        going,
        kind: if cold {
            EntryKind::Cold
        } else {
            EntryKind::Drought
        },
        title: spell.title.clone().unwrap_or_default(),
        text,
        events,
        causes: turn.map_or_else(Vec::new, |t| {
            t.causes.iter().map(|c| here(world, *c)).collect()
        }),
        people: Vec::new(),
        weighty: false,
    }
}

fn winter_entry(
    world: &World,
    winter: &Winter,
    until: Tick,
    end: Option<EventId>,
    going: bool,
) -> Entry {
    let dead = plural(winter.deaths.len(), "person", "people");
    let text = if going {
        format!("{dead} have died of hunger since the frost set in, and it still holds.")
    } else {
        format!("{dead} died of hunger between the frost and the thaw.")
    };
    let text = match winter.sent {
        Some(god) => format!("{text} The cold was {} doing.", faith::whose(god)),
        None => text,
    };
    let mut events = vec![winter.came];
    events.extend(winter.deaths.iter().copied());
    events.extend(end);
    Entry {
        land: world.homeland,
        tick: winter.since,
        until,
        going,
        kind: EntryKind::Winter,
        title: winter.title.clone().unwrap_or_default(),
        text,
        events,
        causes: Vec::new(),
        people: Vec::new(),
        weighty: true,
    }
}

fn fire_entry(world: &World, fire: &Blaze, going: bool) -> Entry {
    let mut homes = Vec::new();
    let mut grams = 0;
    let mut causes: Vec<Far> = Vec::new();
    let mut until = fire.since;
    for event in fire.events.iter().filter_map(|id| world.events.get(*id)) {
        until = event.tick;
        match event.kind {
            EventKind::StoreBurned { grams: lost } => grams += lost,
            _ => {
                let home = event
                    .household
                    .and_then(|h| world.households.get(h.index()));
                homes.extend(home.map(|h| h.surname.as_str()));
            }
        }
        for cause in &event.causes {
            let cause = here(world, *cause);
            if !causes.contains(&cause) {
                causes.push(cause);
            }
        }
    }
    let mut text = match homes.split_last() {
        None => String::new(),
        Some((one, [])) => format!("Fire took the house of the {one} household."),
        Some((last, rest)) => format!(
            "Fire took {} houses, of the {} and {last} households.",
            homes.len(),
            rest.join(", ")
        ),
    };
    if grams > 0 {
        if !text.is_empty() {
            text += " ";
        }
        text += &format!("{} of the common store burned.", tonnes(grams));
    }
    let lightning = causes.iter().find_map(|c| faith::author(world, c.event));
    if let Some(god) = lightning {
        text += &format!(
            " {} lightning did it.",
            capitalise(faith::whose(god).into())
        );
    }
    Entry {
        land: world.homeland,
        tick: fire.since,
        until,
        going,
        kind: EntryKind::Fire,
        title: fire.title.clone(),
        text,
        events: fire.events.clone(),
        causes,
        people: Vec::new(),
        weighty: true,
    }
}

/// What traces back to a command through the cause graph, in the years after it.
///
/// Where there are gods, one that helped and changed nothing is not told.
fn order_entry(world: &World, order: &Order, until: Tick, going: bool) -> Option<Entry> {
    let first = order.event.index();
    let mut of_it = vec![true];
    let (mut died, mut starved, mut left, mut fed, mut short) = (0, 0, 0, 0, 0);
    let (mut ill, mut settlers, mut settled) = (0, 0, None);
    let (mut burned, mut begun, mut fallen) = (0, 0, 0);
    let mut cited = vec![order.event];
    let mut kinds = BTreeSet::new();
    let mut n = first + 1;
    while let Some(event) = world.events.get(EventId(n as u32)) {
        n += 1;
        if event.tick > until {
            break;
        }
        let traced = event
            .causes
            .iter()
            .any(|c| c.index() >= first && of_it[c.index() - first]);
        of_it.push(traced);
        if !traced {
            continue;
        }
        let kind = match event.kind {
            // Those the order itself brought, not whoever follows them later.
            EventKind::Arrived {
                reason: ArriveReason::Sent,
            } if event.causes.contains(&order.event) => {
                settlers += event.people.len();
                5
            }
            EventKind::SettlersCame { households, of } if event.causes.contains(&order.event) => {
                settled = Some((households.max(0) as usize, of.max(0) as usize));
                6
            }
            EventKind::FellIll => {
                ill += 1;
                7
            }
            EventKind::HouseBurned => {
                burned += 1;
                8
            }
            EventKind::WorkBegun { .. } => {
                begun += 1;
                9
            }
            EventKind::WorkRuined { .. } => {
                fallen += 1;
                10
            }
            EventKind::Died { reason, .. } => {
                died += 1;
                let hunger = matches!(reason, DeathReason::Starvation | DeathReason::Weakness);
                starved += usize::from(hunger);
                1
            }
            EventKind::Left { .. } => {
                left += event.people.len();
                2
            }
            EventKind::HouseholdFed => {
                fed += 1;
                3
            }
            EventKind::HouseholdShort { .. } => {
                short += 1;
                4
            }
            _ => continue,
        };
        if kinds.insert(kind) {
            cited.push(event.id);
        }
    }
    let mut came = Vec::new();
    if ill > 0 {
        came.push(format!("{} falling ill", plural(ill, "person", "people")));
    }
    if burned > 0 {
        came.push(format!("{} burning", plural(burned, "house", "houses")));
    }
    // Where there are gods, that something was begun says too little to be told.
    if begun > 0 && world.gods.is_none() {
        let many = "works being begun";
        came.push(plural(begun, "work being begun", many));
    }
    if fallen > 0 {
        let many = "works falling to ruin";
        came.push(plural(fallen, "work falling to ruin", many));
    }
    if died > 0 {
        let mut words = plural(died, "death", "deaths");
        if starved > 0 {
            words += &format!(" ({starved} from hunger)");
        }
        came.push(words);
    }
    if left > 0 {
        came.push(format!("{} leaving", plural(left, "person", "people")));
    }
    if short > 0 {
        let many = "times a household went short";
        came.push(plural(short, "time a household went short", many));
    }
    if fed > 0 {
        let many = "times a household was fed again";
        came.push(plural(fed, "time a household was fed again", many));
    }
    let came = match came.split_last() {
        None => None,
        Some((last, [])) => Some(last.clone()),
        Some((last, rest)) => Some(format!("{} and {last}", rest.join(", "))),
    };
    let harm = matches!(
        world.events.get(order.event).and_then(|e| e.kind.deed()),
        Some((_, Command::Drought { .. } | Command::Cold { .. }))
    );
    if world.gods.is_some() && came.is_none() && !harm {
        return None;
    }
    let after = match (came, going) {
        (Some(came), false) => format!("In the three years after, it played a part in {came}."),
        (Some(came), true) => format!("So far it has played a part in {came}."),
        (None, false) => {
            "No death, departure or short household of the next three years traces back to it."
                .into()
        }
        (None, true) => "So far no death, departure or short household traces back to it.".into(),
    };
    let said = world
        .events
        .get(order.event)
        .map_or_else(String::new, |e| describe(world, e));
    Some(Entry {
        land: world.homeland,
        tick: order.since,
        until,
        going,
        kind: EntryKind::Command,
        title: order.title.clone(),
        text: match settled {
            Some((found, of)) => format!(
                "{said}. {found} of {} found a place, {} in all. {after}",
                plural(of, "household", "households"),
                plural(settlers, "person", "people")
            ),
            None => format!("{said}. {after}"),
        },
        events: cited,
        causes: Vec::new(),
        people: Vec::new(),
        weighty: false,
    })
}

/// How many the village began with: everybody before the first who came later.
fn founders(world: &World) -> usize {
    world
        .events
        .iter()
        .find(|e| {
            matches!(
                e.kind,
                EventKind::Born | EventKind::Arrived { .. } | EventKind::Settled { .. }
            )
        })
        .and_then(|e| e.people.iter().min())
        .map_or(world.people.len(), |p| p.index())
}

/// The death of the last founder of `world`, told in the land where it happened.
fn founders_gone(world: &World, lands: &[World], realm: Option<&Realm>) -> Option<Entry> {
    let mut last: Option<(Tick, &World, PersonId)> = None;
    for n in 0..founders(world) {
        let id = PersonId(n as u32);
        let (there, person) = match realm {
            Some(realm) => {
                let who = Identity {
                    land: world.homeland,
                    id,
                };
                match realm.find(who)? {
                    Found::In(land, person) => (lands.iter().find(|w| w.homeland == land)?, person),
                    Found::OnRoad(..) => return None,
                }
            }
            None => (world, world.people.get(n)?),
        };
        let Status::Dead { at } = person.status else {
            return None;
        };
        if last.is_none_or(|l| at >= l.0) {
            last = Some((at, there, person.id));
        }
    }
    let (at, there, who) = last?;
    let death = there
        .events
        .history(who)
        .iter()
        .filter_map(|id| there.events.get(*id))
        .find(|e| matches!(e.kind, EventKind::Died { .. }))?;
    let person = there.person(who);
    let title = format!("The last founder of {}", place(world));
    let text = format!(
        "With {}, {}, the last of those who founded the village in {} died.",
        person.name(),
        person.age(at),
        place(world)
    );
    let mut told = Told::of(there, EntryKind::Founders, death, title, text);
    told.people = vec![who];
    Some(told.entry(there))
}

/// The number of the first event later than `tick`. Events come in time order.
fn first_after(world: &World, tick: Tick) -> usize {
    let (mut low, mut high) = (0, world.events.len());
    while low < high {
        let mid = (low + high) / 2;
        let event = world.events.get(EventId(mid as u32));
        if event.is_some_and(|e| e.tick <= tick) {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    low
}

fn since_tick(world: &World, tick: Tick) -> impl Iterator<Item = &Event> {
    (first_after(world, tick - 1)..world.events.len())
        .filter_map(|n| world.events.get(EventId(n as u32)))
}

fn place(world: &World) -> &'static str {
    world.homeland.profile().place
}

fn year(tick: Tick) -> i64 {
    Date::at(tick).year
}

fn season_word(season: Season) -> &'static str {
    match season {
        Season::Spring => "spring",
        Season::Summer => "summer",
        Season::Autumn => "autumn",
        Season::Winter => "winter",
    }
}

fn order_name(command: Command) -> &'static str {
    match command {
        Command::Drought { .. } => "The ordered drought",
        Command::Rain { .. } => "The summoned rain",
        Command::GiftGrain { .. } => "The gift of grain",
        Command::Cold { .. } => "The ordered cold",
        Command::Fair { .. } => "The fair weather",
        Command::OpenStores { .. } => "The open stores",
        Command::GiftMoney { .. } => "The gift of silver",
        Command::Settlers { .. } => "The settlers",
        Command::Fever { .. } => "The sent fever",
        Command::Strike { .. } => "The lightning",
        Command::Heal { .. } => "The healing",
        Command::Inspire { .. } => "The whispered idea",
        Command::Dream { .. } => "The dream",
        Command::Live { .. } | Command::Choose { .. } | Command::LeaveLife => "The borrowed life",
    }
}

/// What a deed of the rival is called in a title.
fn deed_noun(command: Command) -> &'static str {
    match command {
        Command::Drought { .. } => "drought",
        Command::Rain { .. } => "rain",
        Command::GiftGrain { .. } => "gift of grain",
        Command::Cold { .. } => "cold",
        Command::Fair { .. } => "fair weather",
        Command::OpenStores { .. } => "open stores",
        Command::GiftMoney { .. } => "gift of silver",
        Command::Settlers { .. } => "settlers",
        Command::Fever { .. } => "fever",
        Command::Strike { .. } => "lightning",
        Command::Heal { .. } => "healing",
        Command::Inspire { .. } => "whispered idea",
        Command::Dream { .. } => "dream",
        Command::Live { .. } | Command::Choose { .. } | Command::LeaveLife => "borrowed life",
    }
}

fn custom_name(kind: CustomKind) -> &'static str {
    match kind {
        CustomKind::Sharing => "A new way of sharing",
        CustomKind::Stores => "A new way with the stores",
        CustomKind::Hearth => "A new way of keeping house",
        CustomKind::Newcomers => "A new way with newcomers",
        CustomKind::Rest => "A new way of resting",
        CustomKind::Sparing => "A new way with the wild",
    }
}

fn capitalise(s: String) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => s,
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// Days below two months, then months, then whole years.
fn span_words(ticks: Tick) -> String {
    let ticks = ticks.max(0);
    if ticks < 2 * MONTH {
        plural((ticks / DAY) as usize, "day", "days")
    } else if ticks < 2 * YEAR {
        plural((ticks / MONTH) as usize, "month", "months")
    } else {
        let years = plural((ticks / YEAR) as usize, "year", "years");
        match ticks % YEAR / MONTH {
            0 => years,
            n => format!("{years} and {}", plural(n as usize, "month", "months")),
        }
    }
}

fn tonnes(grams: i64) -> String {
    format!("{:.1} t", grams as f64 / 1_000_000.0)
}

// ---- aims ------------------------------------------------------------------

/// Something the player may set out to see. Measured from the state alone, and
/// counted from when it was chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Aim {
    NoHunger,
    Crowded,
    OldVillage,
    FourStrong,
    Wanderers,
    NewWays,
    LeftAlone,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    /// Of the way there, 0 to 1.
    pub part: f32,
    pub words: String,
    pub reached: Option<Tick>,
}

const NO_HUNGER: Tick = 10 * YEAR;
const ALONE: Tick = 50 * YEAR;
const CROWD: i32 = 300;
const OLD_VILLAGE: Tick = 100 * YEAR;
const STRONG: i32 = 150;
const FAMILIES: usize = 10;

impl Aim {
    pub const ALL: [Self; 7] = [
        Self::NoHunger,
        Self::Crowded,
        Self::OldVillage,
        Self::FourStrong,
        Self::Wanderers,
        Self::NewWays,
        Self::LeftAlone,
    ];

    /// The name it is kept under.
    pub fn name(self) -> &'static str {
        match self {
            Self::NoHunger => "no-hunger",
            Self::Crowded => "crowded",
            Self::OldVillage => "old-village",
            Self::FourStrong => "four-strong",
            Self::Wanderers => "wanderers",
            Self::NewWays => "new-ways",
            Self::LeftAlone => "left-alone",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::NoHunger => "Ten years without hunger",
            Self::Crowded => "A village of 300",
            Self::OldVillage => "A hundred years",
            Self::FourStrong => "Four strong villages",
            Self::Wanderers => "Families on the road",
            Self::NewWays => "A people transformed",
            Self::LeftAlone => "Leave them be",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::NoHunger => "Nobody dies of hunger for 10 years.",
            Self::Crowded => "300 people live in one land.",
            Self::OldVillage => "A village is 100 years old.",
            Self::FourStrong => "All four lands hold more than 150 people at once.",
            Self::Wanderers => "10 families settle in a land new to them.",
            Self::NewWays => "Every custom of one land changes at least once.",
            Self::LeftAlone => "50 years pass without a command of yours.",
        }
    }

    pub fn progress(self, realm: &Realm, since: Tick) -> Progress {
        self.progress_in(realm.lands(), since)
    }

    /// The same for whatever lands there are.
    pub fn progress_in(self, lands: &[World], since: Tick) -> Progress {
        let now = lands.first().map_or(0, |w| w.tick);
        let months = || lands.iter().flat_map(|w| w.months.iter());
        match self {
            Self::NoHunger => quiet(lands, since, NO_HUNGER, "without a death by hunger", |k| {
                matches!(
                    k,
                    EventKind::Died {
                        reason: DeathReason::Starvation | DeathReason::Weakness,
                        ..
                    }
                )
            }),
            Self::LeftAlone => quiet(lands, since, ALONE, "without a command", |k| {
                matches!(k, EventKind::Command(_))
            }),
            Self::Crowded => {
                let reached = months()
                    .filter(|m| m.tick >= since && m.residents >= CROWD)
                    .map(|m| m.tick)
                    .min();
                let most = lands.iter().map(|w| w.residents.len()).max().unwrap_or(0);
                Progress {
                    part: share(most as i64, i64::from(CROWD)),
                    words: format!("The largest village has {most} of {CROWD} people."),
                    reached,
                }
            }
            Self::OldVillage => {
                let due = since.max(OLD_VILLAGE);
                let reached = months()
                    .filter(|m| m.tick >= due && m.residents > 0)
                    .map(|m| m.tick)
                    .min();
                Progress {
                    part: share(now, OLD_VILLAGE),
                    words: format!("The villages are {} of 100 years old.", now / YEAR),
                    reached,
                }
            }
            Self::FourStrong => {
                let all = lands.len() == Homeland::ALL.len();
                let rows = lands.iter().map(|w| w.months.len()).min().unwrap_or(0);
                let reached = (0..if all { rows } else { 0 })
                    .filter(|n| lands[0].months[*n].tick >= since)
                    .find(|n| lands.iter().all(|w| w.months[*n].residents > STRONG))
                    .map(|n| lands[0].months[n].tick);
                let strong = lands
                    .iter()
                    .filter(|w| w.residents.len() > STRONG as usize)
                    .count();
                Progress {
                    part: share(strong as i64, 4),
                    words: format!("{strong} of 4 lands hold more than {STRONG} people."),
                    reached,
                }
            }
            Self::Wanderers => {
                let mut moved: Vec<Tick> = lands
                    .iter()
                    .flat_map(|w| since_tick(w, since).filter(|e| family_moved(w, e)))
                    .map(|e| e.tick)
                    .collect();
                moved.sort_unstable();
                let count = moved.len().min(FAMILIES);
                Progress {
                    part: share(count as i64, FAMILIES as i64),
                    words: format!("{count} of {FAMILIES} families have settled in a new land."),
                    reached: moved.get(FAMILIES - 1).copied(),
                }
            }
            Self::NewWays => new_ways(lands, since),
        }
    }
}

fn share(have: i64, want: i64) -> f32 {
    (have as f32 / want as f32).clamp(0.0, 1.0)
}

/// So long without a thing of this kind, in any land.
fn quiet(
    lands: &[World],
    since: Tick,
    long: Tick,
    what: &str,
    breaks: impl Fn(&EventKind) -> bool,
) -> Progress {
    let now = lands.first().map_or(0, |w| w.tick);
    let mut broken: Vec<Tick> = lands
        .iter()
        .flat_map(|w| since_tick(w, since))
        .filter(|e| breaks(&e.kind))
        .map(|e| e.tick)
        .collect();
    broken.sort_unstable();
    let mut from = since;
    for at in broken {
        if at >= from + long {
            break;
        }
        from = at;
    }
    let reached = (now >= from + long).then_some(from + long);
    let years = (now - from).clamp(0, long) / YEAR;
    Progress {
        part: if reached.is_some() {
            1.0
        } else {
            share(now - from, long)
        },
        words: format!("{years} of {} years {what}.", long / YEAR),
        reached,
    }
}

fn new_ways(lands: &[World], since: Tick) -> Progress {
    let kinds = CustomKind::ALL.len();
    let mut best = 0;
    let mut reached: Option<Tick> = None;
    for world in lands {
        let mut changed: Vec<CustomKind> = Vec::new();
        for event in since_tick(world, since) {
            let EventKind::CustomChanged { kind, .. } = event.kind else {
                continue;
            };
            if !changed.contains(&kind) {
                changed.push(kind);
                if changed.len() == kinds {
                    reached = Some(reached.map_or(event.tick, |r| r.min(event.tick)));
                }
            }
        }
        best = best.max(changed.len());
    }
    Progress {
        part: share(best as i64, kinds as i64),
        words: format!("{best} of {kinds} customs have changed in one land."),
        reached,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Mark;
    use crate::customs::{Lesson, Tradition};
    use crate::gods::WithGods;
    use crate::sim::Sim;

    /// A world a day old, and a way to write into its log what no system does
    /// yet.
    fn world() -> World {
        let mut sim = Sim::found_with(Homeland::Valley, 7, Tradition::Living);
        sim.advance(DAY);
        sim.world().clone()
    }

    fn log(world: &mut World, tick: Tick, kind: EventKind, causes: &[EventId]) -> EventId {
        world.tick = tick;
        let home = matches!(kind, EventKind::HouseBurned).then(|| {
            let burning = world
                .events
                .iter()
                .filter(|e| e.kind == EventKind::HouseBurned);
            world.households[burning.count()].id
        });
        let champion = matches!(kind, EventKind::WorkBegun { .. }).then(|| world.residents[0]);
        let people: Vec<_> = champion.into_iter().collect();
        world.events.push(tick, kind, causes, &people, home, false)
    }

    /// Hunger may kill when everybody has eaten again. It happens in one world of
    /// hundreds, so the log is written here.
    #[test]
    fn who_dies_after_all_were_fed_belongs_to_the_hunger() {
        let dies = EventKind::Died {
            reason: DeathReason::Weakness,
            age: 30,
        };
        for died_late in [true, false] {
            let mut world = world();
            let who = world.residents[..world.residents.len() / 5].to_vec();
            let mut write = |days: Tick, kind: EventKind, person, causes: &[EventId]| {
                world.tick = (40 + days) * DAY;
                world.emit_person(kind, causes, person)
            };
            let mut hungry = Vec::new();
            for p in &who {
                hungry.push(write(0, EventKind::WentHungry, *p, &[EventId(0)]));
            }
            for (p, went) in who.iter().zip(&hungry) {
                write(20, EventKind::HungerEnded, *p, &[*went]);
            }
            let death = died_late.then(|| write(26, dies.clone(), who[0], &hungry[..1]));
            world.tick = 3 * YEAR;

            let entries = of_world(&world);
            let hungers = of(&entries, EntryKind::Hunger);
            let [story] = hungers[..] else {
                panic!("{} stories", hungers.len());
            };
            let late = story
                .text
                .contains("For the last to die, food came too late.");
            assert_eq!(late, died_late, "{}", story.text);
            let one = story.text.contains("1 person died of hunger");
            assert_eq!(one, died_late, "{}", story.text);
            assert_eq!(story.until, if died_late { 66 } else { 60 } * DAY);
            assert!(death.is_none_or(|d| story.events.contains(&d)));
        }
    }

    /// Begun, then finished ten days on.
    fn build(world: &mut World, tick: Tick, work: WorkKind, nth: u32) -> [EventId; 2] {
        let begun = EventKind::WorkBegun {
            work,
            nth,
            pence: 0,
        };
        let begun = log(world, tick, begun, &[EventId(0)]);
        let done = EventKind::WorkFinished {
            work,
            nth,
            days: 10,
        };
        [begun, log(world, tick + 10 * DAY, done, &[begun])]
    }

    fn of(entries: &[Entry], kind: EntryKind) -> Vec<&Entry> {
        entries.iter().filter(|e| e.kind == kind).collect()
    }

    fn cites_within_its_time(world: &World, entry: &Entry) {
        for id in &entry.events {
            let tick = world.events.get(*id).expect("cited").tick;
            assert!(
                (entry.tick..=entry.until).contains(&tick),
                "{}",
                entry.title
            );
        }
        for who in &entry.people {
            assert!(entry.text.contains(&world.person(*who).name()));
            let cited = entry.events.iter().filter_map(|id| world.events.get(*id));
            assert!(cited.flat_map(|e| &e.people).any(|p| p == who));
        }
    }

    /// A world in which newcomers are let come and sent for in turn, with so long
    /// before each change.
    fn to_and_fro(gods: WithGods, times: usize, apart: Tick) -> World {
        let sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, gods);
        let mut w = sim.into_world();
        for n in 0..times {
            w.tick += apart;
            let ways = [Form::Welcome, Form::SentFor];
            change(&mut w, ways[n % 2], ways[1 - n % 2]);
        }
        w
    }

    fn change(w: &mut World, from: Form, to: Form) {
        let why = w.emit(EventKind::GranaryEmpty, &[EventId(0)]);
        let kind = EventKind::CustomChanged {
            kind: CustomKind::Newcomers,
            from,
            to,
            lesson: Lesson::LeftHungry,
            years: 4,
        };
        w.emit(kind, &[why]);
    }

    fn customs_told(w: &World) -> Vec<Entry> {
        let all = of_world(w).into_iter();
        all.filter(|e| e.kind == EntryKind::Custom).collect()
    }

    #[test]
    fn a_way_given_up_again_is_told_with_its_beginning() {
        for gods in [WithGods::On, WithGods::Off] {
            let w = to_and_fro(gods, 3, 4 * YEAR);
            let told = customs_told(&w);
            assert_eq!(told.len(), 1);
            assert!(
                told[0].text.ends_with(
                    "Until then it let newcomers settle as they came. After 4 years it went \
                     back to that. After 4 years it took up the new way again."
                ),
                "{}",
                told[0].text
            );
            assert!(told[0].going, "it may yet be given up");
            assert_eq!((told[0].events.len(), told[0].causes.len()), (3, 3));
            cites_within_its_time(&w, &told[0]);
            // What comes ten years after the first change is a story of its own.
            let told = customs_told(&to_and_fro(gods, 2, ONLY_TRIED));
            assert_eq!(told.len(), 2);
            assert_eq!([told[0].going, told[1].going], [false, true]);
            assert!(told.iter().all(|e| e.events.len() == 1));
        }
    }

    #[test]
    fn a_third_way_is_no_going_back() {
        let mut w = to_and_fro(WithGods::Off, 1, YEAR);
        w.tick += YEAR;
        change(&mut w, Form::SentFor, Form::KinOnly);
        let told = customs_told(&w);
        assert_eq!(told.len(), 2);
        assert_eq!([told[0].going, told[1].going], [false, true]);
    }

    #[test]
    fn only_the_first_work_of_a_kind_is_told_with_whose_idea_it_was() {
        let mut world = world();
        let first = build(&mut world, 2 * DAY, WorkKind::Clearing, 0);
        build(&mut world, 30 * DAY, WorkKind::Clearing, 1);
        build(&mut world, 60 * DAY, WorkKind::Mill, 0);
        let entries = of_world(&world);
        let told = of(&entries, EntryKind::FirstWork);
        assert_eq!(told.len(), 2);
        assert!(told.iter().all(|e| e.weighty));
        assert_eq!(told[0].events, [first[1], first[0]]);
        let name = world.person(world.residents[0]).name();
        assert_eq!(
            told[0].text,
            format!(
                "The village finished its first clearing 10 days after it was begun. \
                 It was the idea of {name}."
            )
        );
        for entry in told {
            cites_within_its_time(&world, entry);
        }
    }

    #[test]
    fn a_ruin_is_told_when_the_work_had_stood_twenty_years() {
        let mut world = world();
        let ruin = |work| EventKind::WorkRuined { work, nth: 0 };
        let mill = build(&mut world, 2 * DAY, WorkKind::Mill, 0);
        build(&mut world, 20 * DAY, WorkKind::Hall, 0);
        let young = 12 * DAY + 20 * YEAR - DAY;
        log(&mut world, young, ruin(WorkKind::Hall), &[mill[1]]);
        assert!(of(&of_world(&world), EntryKind::Ruin).is_empty());
        let old = 12 * DAY + 20 * YEAR;
        let fell = log(&mut world, old, ruin(WorkKind::Mill), &[mill[1]]);
        let entries = of_world(&world);
        let told = of(&entries, EntryKind::Ruin);
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].events, [fell, mill[1]]);
        assert_eq!(
            told[0].text,
            "The mill had stood for 20 years when it fell to ruin."
        );
        cites_within_its_time(&world, told[0]);
    }

    #[test]
    fn the_fires_of_one_day_are_one_story() {
        let mut world = world();
        let strike = EventKind::Command(Command::Strike { at: Mark::Store });
        let struck = log(&mut world, 2 * DAY, strike, &[]);
        let burned = [
            EventKind::HouseBurned,
            EventKind::HouseBurned,
            EventKind::StoreBurned { grams: 2_500_000 },
        ]
        .map(|kind| log(&mut world, 2 * DAY, kind, &[struck]));
        let going = of_world(&world);
        assert!(of(&going, EntryKind::Fire)[0].going);
        log(&mut world, 4 * DAY, EventKind::HouseBurned, &[struck]);
        let entries = of_world(&world);
        let told = of(&entries, EntryKind::Fire);
        assert_eq!(told.len(), 2);
        assert!(!told[0].going && told[0].weighty);
        assert_eq!(told[0].events, burned);
        let names = [0, 1].map(|n| world.households[n].surname.clone());
        assert_eq!(
            told[0].text,
            format!(
                "Fire took 2 houses, of the {} and {} households. \
                 2.5 t of the common store burned.",
                names[0], names[1]
            )
        );
        assert_ne!(told[0].title, told[1].title);
        cites_within_its_time(&world, told[0]);
        let order = of(&entries, EntryKind::Command);
        assert!(
            order[0].text.contains("3 houses burning"),
            "{}",
            order[0].text
        );
    }

    #[test]
    fn the_ten_years_count_the_works() {
        let mut sim = Sim::found_with(Homeland::Valley, 7, Tradition::Living);
        sim.advance(DAY);
        let mut early = sim.world().clone();
        build(&mut early, 2 * DAY, WorkKind::Mill, 0);
        build(&mut early, 30 * DAY, WorkKind::Barn, 0);
        log(
            &mut early,
            50 * DAY,
            EventKind::WorkRuined {
                work: WorkKind::Barn,
                nth: 0,
            },
            &[EventId(0)],
        );
        // The months of ten years, with the works already in the log.
        sim.advance(AGE_OF);
        let later = sim.world();
        let mut reading = Reading {
            events: later.events.len(),
            ..Reading::default()
        };
        for event in early.events.iter() {
            reading.event(&early, event);
        }
        for row in &later.months {
            reading.month(later, row);
        }
        let decade = of(&reading.done, EntryKind::Decade);
        let text = &decade.first().expect("ten years").text;
        assert!(
            text.ends_with(" 2 works were finished. 1 work fell to ruin."),
            "{text}"
        );
    }
}
