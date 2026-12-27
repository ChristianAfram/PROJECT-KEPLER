//! What the chronicle tells of the gods. Nothing here is heard of in a world
//! without them.
//!
//! A century holds thousands of prayers and deeds, so only turns of the story are
//! told: a village going over to a god or away, shrines, a god's first feast, the
//! rival answering the player, a god forgotten, and now and then thanks or blame
//! that went to the wrong one. A power is told the first time a god uses it, and
//! again only after many years.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    Entry, EntryKind, Hunger, Reading, Told, capitalise, here, order_name, plural, span_words,
    tonnes, year,
};
use crate::clock::{DAY, MONTH, Tick, YEAR};
use crate::commands::Command;
use crate::events::{Event, EventKind};
use crate::gods::{Feeling, God, Verdict, did};
use crate::ids::EventId;
use crate::world::{SoilBand, World};

/// How long before a power of a god is worth telling again: one that hurts, any
/// other.
const HARM_AGAIN: Tick = 25 * YEAR;
const POWER_AGAIN: Tick = 60 * YEAR;
const ANSWER_GAP: Tick = 25 * YEAR;
const MISTAKE_GAP: Tick = 10 * YEAR;
/// Gifts below these are too small to be told.
const SMALL_RAIN: u32 = 30;
const SMALL_GRAIN: u32 = 10;
const FEW_GONE: usize = 20;
/// How soon after a deed the thanks or blame for it are still a story.
const FRESH: Tick = 2 * MONTH;
const MOOD_GAP: Tick = 12 * YEAR;
/// What becomes of a shrine within so long of its raising or its fall is one story with
/// that, and the entry stays open until then.
const SHRINE_STORY: Tick = 15 * YEAR;
/// Share of the village, percent, with which it is a god's, and below which it has
/// turned away again.
const WON: i32 = 65;
const LOST: i32 = 30;
/// How far trust and fear must lie apart, permille, to say that one rules.
const RULES: i32 = 200;

#[derive(Clone, Debug, Default)]
pub(super) struct Faith {
    /// The feeling with which the village holds to each god, once most believe.
    held: [Option<Feeling>; 2],
    mood_told: [Option<Tick>; 2],
    /// Percent of the village that believes, when last counted.
    share: [Option<i32>; 2],
    /// The share the last word on faith at the end of ten years was about.
    summed: [Option<i32>; 2],
    /// Shrines of which something may yet be told in the same entry.
    shrines: Vec<((God, Feeling), Entry)>,
    raised: BTreeSet<(God, Feeling)>,
    fallen: BTreeSet<(God, Feeling)>,
    feasted: BTreeSet<God>,
    /// When an answer was last told, and to what sort of deed.
    answer_told: Option<(Tick, &'static str)>,
    /// When a mistake was last told, and who was thought to have done what.
    mistake_told: Option<(Tick, God, Verdict)>,
    /// The rival's deed of the last answer told.
    answered: Option<EventId>,
    /// When a fever a god sent was last told, and the most that had died of one.
    fever: Option<Tick>,
    worst_fever: usize,
    /// When a power of a god was last told.
    powers: BTreeMap<(God, &'static str), Tick>,
}

impl Faith {
    pub(super) fn open_shrines(&self) -> impl Iterator<Item = &Entry> {
        self.shrines.iter().map(|(_, entry)| entry)
    }
}

/// The god whose doing `event` is, by the log.
pub(super) fn author(world: &World, event: EventId) -> Option<God> {
    world.gods.as_ref()?;
    God::ALL
        .into_iter()
        .find(|god| did(&world.events, event, *god))
}

/// As the chronicle names them.
pub(super) fn name(god: God) -> &'static str {
    match god {
        God::You => "you",
        God::Rival => "the rival",
    }
}

/// The same, after a verb.
fn them(god: God) -> &'static str {
    match god {
        God::You => "you",
        God::Rival => "it",
    }
}

/// The same, as whose it is.
pub(super) fn whose(god: God) -> &'static str {
    match god {
        God::You => "your",
        God::Rival => "the rival's",
    }
}

fn harms(command: Command) -> bool {
    matches!(
        command,
        Command::Drought { .. }
            | Command::Cold { .. }
            | Command::Fever { .. }
            | Command::Strike { .. }
    )
}

/// A deed as the village saw it, with no god in it.
fn seen(world: &World, command: Command) -> String {
    let person = |id: crate::ids::PersonId| {
        let person = world.people.get(id.index());
        person.map_or("somebody".to_string(), |p| p.name())
    };
    match command {
        Command::Drought { .. } => "The rains stopped".into(),
        Command::Cold { .. } => "A long cold set in".into(),
        Command::Fair { .. } => "The weather turned kind".into(),
        Command::Rain { mm } => format!("{mm} mm of rain fell out of nowhere"),
        Command::GiftGrain { tons } => format!("{tons} t of grain appeared in the common store"),
        Command::GiftMoney { .. } => "Every household found silver it had not earned".into(),
        Command::OpenStores { .. } => "The stores stood open to the poor".into(),
        Command::Settlers { .. } => "Strangers came looking for a house".into(),
        Command::Fever { .. } => "A fever went through the village".into(),
        Command::Strike { .. } => "Lightning struck out of a clear sky".into(),
        Command::Heal { person: id } => format!("{} rose from the sickbed overnight", person(id)),
        Command::Inspire { person: id, work } => {
            format!("{} woke with the idea of a {}", person(id), work.title())
        }
        Command::Dream { person: id, .. } => {
            format!("{} dreamt of how it was in the old days", person(id))
        }
        Command::Live { .. } | Command::Choose { .. } | Command::LeaveLife => {
            "Somebody was not quite themselves".into()
        }
    }
}

/// To follow a colon. Those who begin with a name keep it.
fn lower(seen: String) -> String {
    let starts_common = ["The ", "A ", "Every ", "Strangers ", "Lightning "];
    if starts_common.iter().any(|w| seen.starts_with(w)) {
        let mut chars = seen.chars();
        let first = chars.next().into_iter().flat_map(char::to_lowercase);
        first.chain(chars).collect()
    } else {
        seen
    }
}

/// What moved a village to build, from the causes of the beginning: "the grain
/// of year 2".
fn because(world: &World, begun: &Event) -> Option<String> {
    let causes = begun.causes.iter().filter_map(|c| world.events.get(*c));
    causes.into_iter().find_map(|cause| {
        let cause = match cause.kind {
            EventKind::Credited { what, .. } => world.events.get(what)?,
            _ => cause,
        };
        let chain = world.events.chain_to_outside_force(cause.id);
        let deed = chain.and_then(|c| world.events.get(*c.last()?));
        let sent = deed.and_then(|d| Some((d, d.kind.deed()?.1)));
        let (when, what) = match sent {
            Some((deed, command)) => (deed.tick, sent_thing(command)),
            None => (cause.tick, happened(&cause.kind)?),
        };
        Some(format!("{what} of year {}", year(when)))
    })
}

fn sent_thing(command: Command) -> &'static str {
    match command {
        Command::Drought { .. } => "the drought",
        Command::Cold { .. } => "the cold",
        Command::Fair { .. } => "the fair weather",
        Command::Rain { .. } => "the rain",
        Command::GiftGrain { .. } => "the grain",
        Command::GiftMoney { .. } => "the silver",
        Command::OpenStores { .. } => "the open stores",
        Command::Settlers { .. } => "the settlers",
        Command::Fever { .. } => "the fever",
        Command::Strike { .. } => "the lightning",
        Command::Heal { .. } => "the healing",
        Command::Inspire { .. } => "the new idea",
        Command::Dream { .. } => "the dream",
        Command::Live { .. } | Command::Choose { .. } | Command::LeaveLife => "the borrowed life",
    }
}

fn happened(kind: &EventKind) -> Option<&'static str> {
    Some(match kind {
        EventKind::HarvestDone { .. } => "the harvest",
        EventKind::GranaryRecovered { .. } => "the full stores",
        EventKind::HouseholdFed | EventKind::HungerEnded => "the end of the hunger",
        EventKind::Recovered => "the recoveries",
        EventKind::Born => "the births",
        EventKind::Died { .. } => "the deaths",
        EventKind::LightningStruck { .. } => "the lightning",
        EventKind::HouseBurned | EventKind::StoreBurned { .. } => "the fire",
        EventKind::FellIll => "the fever",
        EventKind::SoilTurned { band, .. } => match band {
            SoilBand::Parched | SoilBand::Dry => "the dry fields",
            SoilBand::Good => "the good fields",
            SoilBand::Waterlogged => "the drowned fields",
        },
        EventKind::WentHungry => "the hunger",
        _ => return None,
    })
}

/// How many entries of faith one year of a land may hold by the time one of this
/// kind is told: the less telling, the fewer. None for what is not of faith.
fn room(kind: EntryKind) -> Option<usize> {
    match kind {
        EntryKind::Faith | EntryKind::Forgotten => Some(4),
        EntryKind::Answer | EntryKind::Mistake | EntryKind::Shrine => Some(3),
        EntryKind::Feast | EntryKind::Command => Some(2),
        _ => None,
    }
}

/// A hunger that killed nobody and sent few away, which a chronicle with gods has
/// no room for.
pub(super) fn slight(hunger: &Hunger) -> bool {
    let gone: usize = hunger.left.iter().map(|l| l.2).sum();
    hunger.deaths.is_empty() && gone < FEW_GONE
}

/// Drops records of births, which are the dullest, and what is too much of one year among the entries of one land, from `from`
/// on. They are taken in the order in which they were told, so that what has been
/// told stays.
pub(super) fn keep_the_telling(entries: &mut Vec<Entry>, from: usize) {
    let mut told: BTreeMap<_, usize> = BTreeMap::new();
    for entry in entries.split_off(from) {
        if entry.kind == EntryKind::Births {
            continue;
        }
        if let Some(room) = room(entry.kind) {
            let of_year = told.entry(year(entry.tick)).or_default();
            if *of_year >= room {
                continue;
            }
            *of_year += 1;
        }
        entries.push(entry);
    }
}

/// How many, in a word.
fn crowd(share: i32) -> &'static str {
    match share {
        0 => "nobody",
        s if s < LOST => "few",
        s if s < WON => "many",
        _ => "most people",
    }
}

impl Reading {
    /// Whether a power that a god just used is worth an entry of its own.
    pub(super) fn worth_telling(
        &mut self,
        god: God,
        what: &'static str,
        c: Command,
        now: Tick,
    ) -> bool {
        // The stories of the fever and of the fire tell who sent them.
        let told_elsewhere = matches!(c, Command::Fever { .. } | Command::Strike { .. });
        let small = match c {
            Command::Rain { mm } => mm < SMALL_RAIN,
            Command::GiftGrain { tons } => tons < SMALL_GRAIN,
            Command::GiftMoney { .. } => true,
            _ => false,
        };
        if told_elsewhere || small {
            return false;
        }
        let again = if harms(c) { HARM_AGAIN } else { POWER_AGAIN };
        let last = self.faith.powers.get(&(god, what));
        let due = last.is_none_or(|t| now >= t + again);
        if due {
            self.faith.powers.insert((god, what), now);
        }
        due
    }

    /// Whether a fever is news: not one of many that a god sends, unless it is
    /// the worst of them yet.
    pub(super) fn fever_due(&self, god_sent: bool, since: Tick, deaths: usize) -> bool {
        !god_sent
            || self.faith.fever.is_none_or(|t| since >= t + HARM_AGAIN)
            || deaths > 2 * self.faith.worst_fever.max(5)
    }

    pub(super) fn fever_told(&mut self, since: Tick, deaths: usize) {
        self.faith.fever = Some(since);
        self.faith.worst_fever = self.faith.worst_fever.max(deaths);
    }

    /// Whether the fire a god's lightning lit is worth telling.
    pub(super) fn worth_a_fire(&mut self, god: God, now: Tick) -> bool {
        let key = (god, "fire");
        let due = self
            .faith
            .powers
            .get(&key)
            .is_none_or(|t| now >= t + HARM_AGAIN);
        if due {
            self.faith.powers.insert(key, now);
        }
        due
    }

    pub(super) fn of_gods(&mut self, world: &World, event: &Event) {
        match event.kind {
            EventKind::VillageFaithTurned {
                god,
                trust,
                fear,
                believers,
            } => self.mood(world, event, god, (trust, fear), believers),
            EventKind::ShrineFinished {
                god,
                built_of,
                days,
                ..
            } => self.shrine_raised(world, event, (god, built_of), days),
            EventKind::ShrineRuined { god, built_of, .. } => {
                self.shrine_fallen(world, event, (god, built_of));
            }
            EventKind::FeastHeld {
                god, heads, grams, ..
            } => {
                if self.faith.feasted.insert(god) {
                    let title = format!("The first feast for {}", name(god));
                    let text = format!(
                        "{} feasted for {} on {} from the common store.",
                        plural(heads.max(0) as usize, "person", "people"),
                        name(god),
                        tonnes(grams)
                    );
                    self.tell(world, Told::of(world, EntryKind::Feast, event, title, text));
                }
            }
            EventKind::GodForgotten { god } => {
                self.faith.share[god as usize] = Some(0);
                self.faith.held[god as usize] = None;
                let is = if god == God::You { "are" } else { "is" };
                let title = format!("{} {is} forgotten", capitalise(name(god).into()));
                let text = format!(
                    "Nobody in any land had believed in {} for a year, and there it ends.",
                    name(god)
                );
                self.tell(
                    world,
                    Told::of(world, EntryKind::Forgotten, event, title, text),
                );
            }
            EventKind::RivalDeed(_) => self.answered(world, event),
            EventKind::Credited {
                what,
                god,
                verdict,
                right: false,
            } => self.mistaken(world, event, what, god, verdict),
            _ => {}
        }
    }

    fn mood(
        &mut self,
        world: &World,
        event: &Event,
        god: God,
        (trust, fear): (i32, i32),
        believers: i32,
    ) {
        let g = god as usize;
        let share = believers.saturating_mul(100) / self.residents.max(1);
        let share = share.clamp(0, 100);
        self.faith.share[g] = Some(share);
        let feeling = if fear > trust {
            Feeling::Fear
        } else {
            Feeling::Trust
        };
        let due = self.faith.mood_told[g].is_none_or(|t| event.tick >= t + MOOD_GAP);
        let (who, when) = (name(god), year(event.tick));
        let count = plural(believers.max(0) as usize, "person", "people");
        let told = match self.faith.held[g] {
            None if share >= WON && due => {
                self.faith.held[g] = Some(feeling);
                let how = match feeling {
                    Feeling::Trust => "more out of trust than out of fear",
                    Feeling::Fear => "more out of fear than out of trust",
                };
                Some((
                    format!("The village turns to {who}, year {when}"),
                    format!("Most of the village now believes in {who}, {how}: {count}."),
                ))
            }
            Some(_) if share < LOST => {
                self.faith.held[g] = None;
                let still = match believers {
                    ..=0 => format!("Nobody in the village believes in {who} any more."),
                    1 => format!("Only 1 person in the village still believes in {who}."),
                    _ => format!("Only {count} in the village still believe in {who}."),
                };
                Some((format!("The village turns from {who}, year {when}"), still))
            }
            Some(was) if was != feeling && (trust - fear).abs() >= RULES && due => {
                self.faith.held[g] = Some(feeling);
                Some(match feeling {
                    Feeling::Fear => (
                        format!("Fear of {who}, year {when}"),
                        format!(
                            "Those who had trusted {who} had mostly come to fear {}.",
                            them(god)
                        ),
                    ),
                    Feeling::Trust => (
                        format!("Trust in {who}, year {when}"),
                        format!(
                            "Those who had feared {who} had mostly come to trust {}.",
                            them(god)
                        ),
                    ),
                })
            }
            _ => None,
        };
        if let Some((title, text)) = told {
            self.faith.mood_told[g] = Some(event.tick);
            self.tell(world, Told::of(world, EntryKind::Faith, event, title, text));
        }
    }

    fn shrine_raised(&mut self, world: &World, event: &Event, of: (God, Feeling), days: i32) {
        let again = self.faith.fallen.remove(&of);
        self.faith.raised.insert(of);
        let (who, built_of) = (name(of.0), of.1.name());
        let title = if again {
            format!("A shrine to {who} rises again, year {}", year(event.tick))
        } else {
            format!("A shrine of {built_of} to {who}, year {}", year(event.tick))
        };
        let how_long = plural(days.max(0) as usize, "day", "days");
        let begun = event.causes.first().and_then(|c| world.events.get(*c));
        let why = begun.and_then(|b| because(world, b));
        let why = why.map_or(String::new(), |why| format!(" after {why}"));
        if let Some((_, entry)) = self.faith.shrines.iter_mut().find(|(o, _)| *o == of) {
            let later = span_words(event.tick - entry.until);
            let words = format!("{later} later the village built it anew{why}.");
            entry.go_on(world, begun.unwrap_or(event), &words);
            if begun.is_some() {
                entry.until = event.tick;
                entry.events.push(event.id);
            }
            return;
        }
        let text = if again {
            format!("On its ruins the village built the shrine of {built_of} to {who} anew{why}.")
        } else {
            format!(
                "The village raised a shrine of {built_of} to {who}{why}, in {how_long} of work."
            )
        };
        let mut told = Told::of(world, EntryKind::Shrine, event, title, text);
        if let Some(begun) = begun {
            told.span.0 = begun.tick;
            told.events.push(begun.id);
            told.causes = begun.causes.iter().map(|c| here(world, *c)).collect();
        }
        self.tell_of_shrine(world, of, told);
    }

    /// Only of a shrine that once stood.
    fn shrine_fallen(&mut self, world: &World, event: &Event, of: (God, Feeling)) {
        if !self.faith.raised.contains(&of) || !self.faith.fallen.insert(of) {
            return;
        }
        if let Some((_, entry)) = self.faith.shrines.iter_mut().find(|(o, _)| *o == of) {
            let later = span_words(event.tick - entry.until);
            let words = format!("{later} later hardly anybody came any more, and it fell.");
            entry.go_on(world, event, &words);
            return;
        }
        let (who, built_of) = (name(of.0), of.1.name());
        let title = format!("A shrine to {who} falls, year {}", year(event.tick));
        let text =
            format!("Hardly anybody came any more, and the shrine of {built_of} to {who} fell.");
        let told = Told::of(world, EntryKind::Shrine, event, title, text);
        self.tell_of_shrine(world, of, told);
    }

    fn tell_of_shrine(&mut self, world: &World, of: (God, Feeling), mut told: Told) {
        told.title = self.claim(told.title);
        self.faith.shrines.push((of, told.entry(world)));
    }

    pub(super) fn shrines_settled(&mut self, now: Tick) {
        let settled = |(_, e): &(_, Entry)| now >= e.tick + SHRINE_STORY;
        while let Some(at) = self.faith.shrines.iter().position(settled) {
            self.done.push(self.faith.shrines.remove(at).1);
        }
    }

    /// The rival's deed that answers one of the player's, both together.
    fn answered(&mut self, world: &World, event: &Event) {
        let yours = event
            .causes
            .iter()
            .filter_map(|c| world.events.get(*c))
            .find(|c| matches!(c.kind, EventKind::Command(_)));
        let Some(yours) = yours else { return };
        let (EventKind::Command(first), EventKind::RivalDeed(back)) = (&yours.kind, &event.kind)
        else {
            return;
        };
        let (to, back) = (order_name(*first), *back);
        // The answer to the same sort of deed is worth less the second time.
        let due = self.faith.answer_told.is_none_or(|(t, last)| {
            event.tick
                >= t + if last == to {
                    2 * ANSWER_GAP
                } else {
                    ANSWER_GAP
                }
        });
        if !due {
            return;
        }
        self.faith.answer_told = Some((event.tick, to));
        self.faith.answered = Some(event.id);
        // Told here, so not once more as the rival's first of its kind.
        self.faith
            .powers
            .insert((God::Rival, order_name(back)), event.tick);
        let title = format!("The rival answers, year {}", year(event.tick));
        let after = match (event.tick - yours.tick) / DAY {
            0 => "The same day".to_string(),
            n => format!("{} later", plural(n as usize, "day", "days")),
        };
        let text = format!(
            "{}. {after} the rival answered: {}.",
            crate::narrate::describe(world, yours),
            lower(seen(world, back)),
        );
        let mut told = Told::of(world, EntryKind::Answer, event, title, text);
        told.span.0 = yours.tick;
        told.events.push(yours.id);
        told.causes = vec![here(world, yours.id)];
        self.tell(world, told);
    }

    /// Thanks or blame for one god's deed that went to the other.
    fn mistaken(
        &mut self,
        world: &World,
        event: &Event,
        what: EventId,
        god: God,
        verdict: Verdict,
    ) {
        if !did(&world.events, what, god.other()) {
            return;
        }
        let chain = world.events.chain_to_outside_force(what);
        let deed = chain.and_then(|c| world.events.get(*c.last()?));
        let Some((deed, command)) = deed.and_then(|d| Some((d, d.kind.deed()?.1))) else {
            return;
        };
        // Nobody is blamed for a gift.
        if verdict == Verdict::Blame && !harms(command) {
            return;
        }
        // Not about what was only just told as an answer.
        let just_told = self.faith.answered == Some(deed.id);
        let answering = self.faith.answer_told;
        let answering = answering.is_some_and(|(t, _)| event.tick - t < FRESH);
        if just_told || answering || event.tick - deed.tick > FRESH {
            return;
        }
        // Seldom: blame before thanks and great things before small. The longer
        // nothing has been told, the less it takes.
        let from = self.faith.mistake_told.map_or(0, |(t, g, v)| {
            let again = (g, v) == (god, verdict);
            t + if again { 2 * MISTAKE_GAP } else { MISTAKE_GAP }
        });
        let great = harms(command)
            || world.events.get(what).is_some_and(|e| {
                matches!(
                    e.kind,
                    EventKind::Died { .. }
                        | EventKind::HarvestDone { .. }
                        | EventKind::GranaryRecovered { .. }
                        | EventKind::SoilTurned { .. }
                )
            });
        let weight = 2 * u8::from(verdict == Verdict::Blame) + u8::from(great);
        if event.tick < from {
            return;
        }
        let needed = match (event.tick - from) / YEAR {
            ..2 => 3,
            2..5 => 2,
            5..9 => 1,
            _ => 0,
        };
        if weight < needed {
            return;
        }
        self.faith.mistake_told = Some((event.tick, god, verdict));
        let by = match event.people.first() {
            None => "The village".to_string(),
            Some(p) => {
                let others = match event.people.len() - 1 {
                    0 => String::new(),
                    n => format!(" and {}", plural(n, "other", "others")),
                };
                format!("{}{others}", world.person(*p).name())
            }
        };
        let (did_what, title) = match verdict {
            Verdict::Thanks => ("thanked", "Thanks to the wrong god"),
            Verdict::Blame => ("blamed", "The wrong god blamed"),
        };
        let title = format!("{title}, year {}", year(event.tick));
        // Thanks after a harm is for having come through it.
        let (seen, thought, truly) = (seen(world, command), name(god), name(god.other()));
        let text = if harms(command) && verdict == Verdict::Thanks {
            format!(
                "{seen}. {by} thanked {thought} for coming through it; it was {truly} who sent it."
            )
        } else {
            format!("{seen}. {by} {did_what} {thought} for it; it was {truly}.")
        };
        let mut told = Told::of(world, EntryKind::Mistake, event, title, text);
        told.span.0 = deed.tick;
        told.events.push(deed.id);
        told.causes = vec![here(world, deed.id)];
        told.people = event.people.first().copied().into_iter().collect();
        self.tell(world, told);
    }

    /// A word on faith to end ten years with, if it changed much.
    pub(super) fn faith_line(&mut self) -> Option<String> {
        // At the founding about half hold with either.
        let now = God::ALL.map(|g| self.faith.share[g as usize].unwrap_or(50));
        let then = God::ALL.map(|g| self.faith.summed[g as usize].unwrap_or(50));
        let changed =
            (0..2).any(|n| crowd(now[n]) != crowd(then[n]) && now[n].abs_diff(then[n]) >= 25);
        if !changed {
            return None;
        }
        self.faith.summed = now.map(Some);
        let [you, rival] = now.map(crowd);
        Some(if you == rival {
            match you {
                "nobody" => "By now nobody believed in either god.".to_string(),
                _ => format!("By now {you} believed in both gods."),
            }
        } else {
            format!("By now {you} believed in you and {rival} in the rival.")
        })
    }
}

/// Who sent a fever, if a god did.
pub(super) fn sent_by(world: &World, orders: &[EventId]) -> Option<String> {
    let by: BTreeSet<God> = orders.iter().filter_map(|o| author(world, *o)).collect();
    match by.into_iter().collect::<Vec<_>>()[..] {
        [] => None,
        [god] => Some(format!("{} sent it.", capitalise(name(god).into()))),
        _ => Some("Both gods had a hand in sending it.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chronicle::of_world;
    use crate::commands::act;
    use crate::customs::Tradition;
    use crate::gods::WithGods;
    use crate::homeland::Homeland;
    use crate::ledger::Favour;
    use crate::sim::Sim;

    /// The chronicle of three years after the rival does one thing.
    fn after(homeland: Homeland, command: Command) -> Vec<Entry> {
        let sim = Sim::found_among(homeland, 1, Tradition::Living, WithGods::On);
        let mut world = sim.into_world();
        world.advance(YEAR);
        let gods = world.gods.as_mut().expect("gods");
        let book = &mut gods.of_mut(God::Rival).favour;
        book.transfer(Favour::Founding, Favour::Held, 100_000);
        let deed = act(&mut world, God::Rival, command, &[EventId(0)]);
        world.advance(4 * YEAR);
        let entries = of_world(&world);
        let from_it = |id: &EventId| {
            let chain = world.events.chain_to_outside_force(*id);
            chain.is_some_and(|c| c.contains(&deed))
        };
        let of_it: Vec<Entry> = entries
            .into_iter()
            .filter(|e| e.events.iter().any(from_it) || e.causes.iter().any(|c| from_it(&c.event)))
            .collect();
        for e in &of_it {
            println!("{:?} | {}\n    {}", e.kind, e.title, e.text);
        }
        // What came of it names the rival; a mere consequence need not.
        let blaming = [EntryKind::Command, EntryKind::Cold, EntryKind::Fever];
        for e in of_it.iter().filter(|e| blaming.contains(&e.kind)) {
            let told = format!("{} {}", e.title, e.text);
            assert!(told.to_lowercase().contains("rival"), "{told}");
            assert!(
                !told.contains("you ordered") && !told.contains("You "),
                "{told}"
            );
        }
        of_it
    }

    fn has(entries: &[Entry], kind: EntryKind, words: &str) {
        let found = entries
            .iter()
            .any(|e| e.kind == kind && e.text.contains(words));
        assert!(found, "no {kind:?} with {words:?}");
    }

    #[test]
    fn a_shrine_that_falls_and_rises_is_one_story() {
        let of_shrines = |apart: Tick| {
            let sim = Sim::found_among(Homeland::Valley, 1, Tradition::Living, WithGods::On);
            let mut w = sim.into_world();
            let (shrine, god, built_of) = (0, God::Rival, Feeling::Trust);
            for rises in [true, false, true] {
                w.tick += apart;
                let kind = EventKind::ShrineBegun {
                    shrine,
                    god,
                    built_of,
                };
                let ruined = EventKind::ShrineRuined {
                    shrine,
                    god,
                    built_of,
                };
                if !rises {
                    w.emit(ruined, &[EventId(0)]);
                    continue;
                }
                let begun = w.emit(kind, &[EventId(0)]);
                let days = 0;
                let finished = EventKind::ShrineFinished {
                    shrine,
                    god,
                    built_of,
                    days,
                };
                w.emit(finished, &[begun]);
            }
            let all = of_world(&w).into_iter();
            all.filter(|e| e.kind == EntryKind::Shrine)
                .collect::<Vec<_>>()
        };
        let one = of_shrines(5 * YEAR);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].events.len(), 5);
        assert!(one[0].going);
        assert!(
            one[0].text.ends_with(
                "5 years later hardly anybody came any more, and it fell. 5 years later the \
                 village built it anew."
            ),
            "{}",
            one[0].text
        );
        assert_eq!(of_shrines(SHRINE_STORY).len(), 3);
    }

    #[test]
    fn a_drought_of_the_rival_is_the_rivals() {
        let entries = after(Homeland::Valley, Command::Drought { years: 3 });
        has(&entries, EntryKind::Command, "The rival god ordered");
        // The rains had failed by themselves already.
        has(&entries, EntryKind::Drought, "The rival made it last.");
    }

    #[test]
    fn a_cold_of_the_rival_is_the_rivals() {
        let entries = after(Homeland::Woods, Command::Cold { years: 3 });
        has(&entries, EntryKind::Command, "The rival god ordered");
        has(&entries, EntryKind::Cold, "The rival sent a cold");
    }

    #[test]
    fn a_fever_of_the_rival_is_the_rivals() {
        let entries = after(Homeland::Desert, Command::Fever { severity: 3 });
        has(&entries, EntryKind::Fever, "The rival sent it.");
    }
}
