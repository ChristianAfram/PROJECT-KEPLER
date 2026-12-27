//! Stories: what happened between the people of a land, found in its event log and
//! told in plain sentences.
//!
//! Everything here is a function of the state; nothing is stored in the world. A
//! [`Story`] is four to six events of the log, at least four of them about the same
//! people or houses, over at least two years. One of them is its turn, and all of them
//! hang together with it: each is a cause of another, or comes of one. Each sentence is
//! about one event and says only what the log and the register know. No event is in two
//! stories of a world.
//!
//! How one is found: a feud, a love, a lover who was passed over, help that was given
//! or refused, an idea that was not listened to, and a family that hunger struck each
//! have a shape. What has that shape is weighed by how rare its turn is, and the
//! heaviest are kept first. From the turn the log is then followed both ways, and what
//! lies between two events of the shape is told too: the empty table between the empty
//! store and the grave.

use std::collections::{BTreeMap, BTreeSet};

use crate::clock::{Date, MONTH, Season, Tick, YEAR};
use crate::events::{DeathReason, Event, EventKind, FeudEnd, FoodSource, LeaveReason};
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::narrate::{aged, describe, household_name, one_work};
use crate::people::Occupation;
use crate::ties::{Tie, TieKind, Trait};
use crate::world::World;

/// Fewest and most events of a story, and the least time it spans.
pub const FEWEST: usize = 4;
pub const MOST: usize = 6;
pub const LEAST_SPAN: Tick = 2 * YEAR;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StoryKind {
    Feud,
    Love,
    /// Somebody loved one who married another.
    Rival,
    /// Food or a roof, given or refused.
    Help,
    /// Whose idea it was.
    Idea,
    /// A family that hunger struck.
    Hunger,
}

/// A sentence and the event it tells of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sentence {
    pub text: String,
    pub event: EventId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Story {
    pub kind: StoryKind,
    pub title: String,
    /// Whom it is about, the most important first.
    pub people: Vec<PersonId>,
    /// Oldest first.
    pub events: Vec<EventId>,
    /// Where it took another course.
    pub turn: EventId,
    pub from: Tick,
    pub until: Tick,
    /// Whether it is over, or may go on.
    pub ended: bool,
    pub told: Vec<Sentence>,
    /// How much out of the ordinary it is.
    pub weight: i32,
}

impl Story {
    /// All of it as one paragraph.
    pub fn text(&self) -> String {
        let told: Vec<&str> = self.told.iter().map(|s| s.text.as_str()).collect();
        told.join(" ")
    }
}

/// What somebody feels for somebody else, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Felt {
    pub tie: Tie,
    /// "Friend of Ada Holm since year 12: ..." with what made it so.
    pub text: String,
}

/// The stories of a land, the most remarkable first.
pub fn stories(world: &World) -> Vec<Story> {
    let effects = Effects::of(world);
    let log = Log {
        world,
        effects: &effects,
    };
    let mut plots = log.plots();
    plots.sort_by_key(|p| (std::cmp::Reverse(p.weight), p.turn));
    let mut used: BTreeSet<EventId> = BTreeSet::new();
    let mut stories = Vec::new();
    for plot in plots {
        if let Some(story) = plot.story(log, &used) {
            used.extend(&story.events);
            stories.push(story);
        }
    }
    stories
}

/// What this person feels for others, the strongest first.
pub fn ties_of(world: &World, person: PersonId) -> Vec<Felt> {
    let Some(ties) = &world.ties else {
        return Vec::new();
    };
    let mut felt: Vec<Tie> = ties.of(person).to_vec();
    felt.sort_by_key(|t| (std::cmp::Reverse(t.warmth.abs()), t.to));
    felt.into_iter()
        .map(|tie| Felt {
            tie,
            text: tie_text(world, &tie),
        })
        .collect()
}

fn tie_text(world: &World, tie: &Tie) -> String {
    let (from, to) = (world.person(tie.from), world.person(tie.to));
    let name = to.name();
    let is_parent = |p: PersonId| from.mother == Some(p) || from.father == Some(p);
    let what = match tie.kind {
        TieKind::Kin if from.partner == Some(tie.to) => format!("Married to {name}"),
        TieKind::Kin if is_parent(tie.to) => format!("Child of {name}"),
        TieKind::Kin if to.mother == Some(tie.from) || to.father == Some(tie.from) => {
            format!("Parent of {name}")
        }
        TieKind::Kin => format!("Kin of {name}"),
        TieKind::Known if tie.warmth < 0 => format!("Wary of {name}"),
        TieKind::Known => format!("Knows {name}"),
        TieKind::Friend => format!("Friend of {name}"),
        TieKind::Love => format!("Loves {name}"),
        TieKind::Grudge => format!("Bears a grudge against {name}"),
    };
    let since = Date::at(tie.since).year;
    let why = world.events.get(tie.why);
    let why = why.map_or(String::new(), |e| format!(": {}", describe(world, e)));
    format!("{what} since year {since}{why}")
}

/// Everything the log has of one life, oldest first.
pub fn life_of(world: &World, person: PersonId) -> Vec<Sentence> {
    let events = world.events.history(person).iter();
    let events = events.filter_map(|e| world.events.get(*e));
    events
        .map(|e| Sentence {
            text: format!("Year {}: {}.", Date::at(e.tick).year, describe(world, e)),
            event: e.id,
        })
        .collect()
}

// ---- finding ---------------------------------------------------------------

/// A story as it is found: events with what each is worth to it. The least worth
/// give way when there are more than can be told.
struct Plot {
    kind: StoryKind,
    title: String,
    people: Vec<PersonId>,
    events: Vec<(i32, EventId)>,
    turn: EventId,
    ended: bool,
    weight: i32,
}

/// Worth of an event without which there is no story.
const KEY: i32 = 10;
/// How many causes away from the turn an event may be.
const FARTHEST: usize = 5;
/// Until when what somebody went through is a reason that others would see.
const SOON: Tick = 3 * YEAR;
/// A harvest of this much of a perfect season, permille, is nobody's misfortune.
const GOOD_HARVEST: i32 = 900;

/// Two have come closer.
fn is_tie(event: &Event) -> bool {
    matches!(
        event.kind,
        EventKind::Befriended | EventKind::FellInLove { .. }
    )
}

/// Whether whoever hears of one after the other sees why it came of it. The log also
/// cites the harvest at which two met for what one gave the other, years later.
fn speaks(cause: &Event, effect: &Event) -> bool {
    let soon = effect.tick - cause.tick <= SOON;
    let ties = is_tie(effect);
    let of_village = |e: &Event| {
        matches!(
            e.kind,
            EventKind::HarvestDone { .. }
                | EventKind::GranaryLow { .. }
                | EventKind::GranaryEmpty
                | EventKind::StoreBurned { .. }
                | EventKind::WorkFinished { .. }
        )
    };
    // One mouth more or less is among the causes of an empty store, and of every
    // hungry winter that a family has after they came. That is no news of either.
    if of_village(effect)
        && !of_village(cause)
        && !matches!(cause.kind, EventKind::WorkBegun { .. })
    {
        return false;
    }
    let want = matches!(
        effect.kind,
        EventKind::HouseholdShort { .. }
            | EventKind::WorkScarce
            | EventKind::WentHungry
            | EventKind::Weakened
    ) || of_village(effect);
    if want && !soon {
        return false;
    }
    match cause.kind {
        EventKind::HarvestDone {
            per_ha_permille, ..
        } => ties || want && per_ha_permille < GOOD_HARVEST,
        EventKind::FoodWon { .. } | EventKind::FieldsSown { .. } => ties,
        EventKind::WorkFinished { .. } => ties || soon,
        EventKind::GranaryLow { .. }
        | EventKind::GranaryEmpty
        | EventKind::StoreBurned { .. }
        | EventKind::HouseBurned
        | EventKind::HouseholdShort { .. }
        | EventKind::WorkScarce
        | EventKind::WentHungry
        | EventKind::Weakened
        | EventKind::TakenIn
        | EventKind::Died { .. } => soon,
        _ => true,
    }
}

impl Plot {
    /// Whether a sentence about this event may lead from one part of the story to
    /// another: what happened to its people, and what came to their table or not.
    fn leads_on(&self, world: &World, event: &Event) -> bool {
        let about_them = || event.people.iter().any(|p| self.people.contains(p));
        match event.kind {
            // The birth of a child is news of its parents. That somebody was born is
            // no reason for whatever became of them.
            EventKind::Born => event.people.iter().any(|p| {
                let child = world.person(*p);
                let mut parents = [child.mother, child.father].into_iter().flatten();
                parents.any(|p| self.people.contains(&p))
            }),
            // Not how another house fared to which one of them moved.
            EventKind::HouseholdShort { .. } | EventKind::HouseholdFed | EventKind::WorkScarce => {
                let mut first = self.people.iter().take(3);
                first.any(|p| event.people.contains(p))
            }
            EventKind::WentHungry
            | EventKind::Weakened
            | EventKind::Married
            | EventKind::TakenIn
            | EventKind::Died { .. }
            | EventKind::Left { .. }
            | EventKind::Returned { .. }
            | EventKind::HouseBurned
            | EventKind::FoodShared { .. }
            | EventKind::FoodRefused
            | EventKind::Sheltered
            | EventKind::Befriended
            | EventKind::FellInLove { .. }
            | EventKind::FellOut
            | EventKind::FeudBegan { .. }
            | EventKind::FeudTakenUp { .. }
            | EventKind::FeudEnded { .. }
            | EventKind::IdeaPassedOver { .. } => about_them(),
            EventKind::GranaryLow { .. }
            | EventKind::GranaryEmpty
            | EventKind::HarvestDone { .. }
            | EventKind::FieldsSown { .. }
            | EventKind::StoreBurned { .. } => true,
            _ => false,
        }
    }

    fn of_first_two(&self, event: &Event) -> bool {
        let two = self.people.get(..2).unwrap_or(&self.people);
        event.people.iter().all(|p| two.contains(p))
    }

    /// The harvest that brought two together belongs to it, but is not about them.
    fn is_about_them(&self, world: &World, event: &Event) -> bool {
        let at_home = |p: &PersonId| event.household == Some(world.person(*p).household);
        let mut people = self.people.iter();
        people.any(|p| event.people.contains(p) || at_home(p))
    }

    /// Every event that a chain of causes leads to from the turn, through events that
    /// can be told, with the next one on the shortest way back. The nearest first.
    fn ways(&self, log: Log, used: &BTreeSet<EventId>) -> Vec<(EventId, EventId)> {
        let mut ways = vec![(self.turn, self.turn)];
        let mut seen = BTreeSet::from([self.turn]);
        let mut edge = 0..1;
        for _ in 0..FARTHEST {
            for n in edge.clone() {
                let from = ways[n].0;
                for near in log
                    .event(from)
                    .causes
                    .iter()
                    .chain(log.effects.of_event(from))
                {
                    if used.contains(near) || seen.contains(near) {
                        continue;
                    }
                    let (event, other) = (log.event(*near), log.event(from));
                    let found = || self.events.iter().any(|(_, e)| e == near);
                    let (cause, effect) = if event.id < other.id {
                        (event, other)
                    } else {
                        (other, event)
                    };
                    // The work of others is told of nobody.
                    let work = matches!(
                        cause.kind,
                        EventKind::HarvestDone { .. }
                            | EventKind::FieldsSown { .. }
                            | EventKind::FoodWon { .. }
                            | EventKind::WorkFinished { .. }
                    );
                    let theirs = !work || !is_tie(effect) || self.of_first_two(effect);
                    let told = theirs && speaks(cause, effect) && !event.approximate;
                    if told && (self.leads_on(log.world, event) || found()) {
                        seen.insert(*near);
                        ways.push((*near, from));
                    }
                }
            }
            edge = edge.end..ways.len();
        }
        ways
    }

    /// The events that are told: the turn, and what is bound to it by causes, with
    /// all that lies between; first what was found, by worth, then whatever is near.
    /// `None` if too few hang together, or not what makes it a story.
    fn chosen(&self, log: Log, used: &BTreeSet<EventId>) -> Option<Vec<EventId>> {
        let ways = self.ways(log, used);
        let back: BTreeMap<EventId, EventId> = ways.iter().copied().collect();
        let spans = |events: &[EventId]| {
            let ticks = || events.iter().map(|e| log.event(*e).tick);
            ticks().max() >= ticks().min().map(|t| t + LEAST_SPAN)
        };
        let of_village = |events: &[EventId]| {
            let not_theirs = |e: &&EventId| !self.is_about_them(log.world, log.event(**e));
            events.iter().filter(not_theirs).count()
        };
        // All of these with this one and what lies between.
        let with = |event: EventId, chosen: &[EventId]| {
            let mut path = Vec::new();
            let mut at = event;
            while !chosen.contains(&at) {
                path.push(at);
                at = *back.get(&at)?;
            }
            path.extend(chosen);
            let fits = path.len() <= MOST && of_village(&path) <= MOST - FEWEST;
            fits.then_some(path)
        };
        let mut chosen = vec![self.turn];
        for (_, event) in self.events.iter().filter(|(worth, _)| *worth >= KEY) {
            chosen = with(*event, &chosen)?;
        }
        // Then what makes it long enough, for which there might be no place later.
        if !spans(&chosen) {
            let found = self.events.iter().map(|(_, e)| *e);
            let near = ways.iter().map(|(e, _)| *e);
            let mut longer = found.chain(near).filter_map(|e| with(e, &chosen));
            chosen = longer.find(|c| spans(c))?;
        }
        // That one house is short twice in a year is no news.
        let again = |event: &Event, chosen: &[EventId]| {
            let want = |e: &Event| {
                matches!(
                    e.kind,
                    EventKind::HouseholdShort { .. }
                        | EventKind::HouseholdFed
                        | EventKind::WentHungry
                        | EventKind::WorkScarce
                )
            };
            let same = |e: &Event| {
                std::mem::discriminant(&e.kind) == std::mem::discriminant(&event.kind)
                    && (e.tick - event.tick).abs() < YEAR
                    && e.people.iter().any(|p| event.people.contains(p))
            };
            want(event) && chosen.iter().any(|e| same(log.event(*e)))
        };
        // Nor what became of anybody once the feud is over or the mill stands.
        let last = self.events.iter().filter(|(worth, _)| *worth >= KEY);
        let last = last.map(|(_, e)| *e).max();
        let closes = self.ended && matches!(self.kind, StoryKind::Feud | StoryKind::Idea);
        let found = self.events.iter().map(|(_, e)| *e);
        let near = ways.iter().map(|(e, _)| *e);
        let near = near.filter(|e| !closes || last.is_none_or(|l| *e < l));
        for event in found.chain(near) {
            if !again(log.event(event), &chosen)
                && let Some(more) = with(event, &chosen)
            {
                chosen = more;
            }
        }
        let theirs = chosen.len() - of_village(&chosen);
        (theirs >= FEWEST).then_some(chosen)
    }

    fn story(mut self, log: Log, used: &BTreeSet<EventId>) -> Option<Story> {
        let world = log.world;
        self.events.sort_unstable_by_key(|(worth, e)| (-worth, *e));
        // The same event twice with unlike worth.
        let mut seen = BTreeSet::new();
        self.events.retain(|(_, e)| seen.insert(*e));
        let gone = |(worth, e): &(i32, EventId)| *worth >= KEY && used.contains(e);
        if used.contains(&self.turn) || self.events.iter().any(gone) {
            return None;
        }
        let mut events = self.chosen(log, used)?;
        events.sort_unstable();
        let tick = |e: &EventId| world.events.get(*e).map(|e| e.tick);
        let (from, until) = (tick(events.first()?)?, tick(events.last()?)?);
        if events[0] == self.turn {
            return None;
        }
        let told = Teller::new(world, &self, &events).tell();
        // Whoever only gave way to more important events is not in it.
        let named = |p: &PersonId| {
            let mut events = events.iter().filter_map(|e| world.events.get(*e));
            events.any(|e| e.people.contains(p))
        };
        self.people.retain(named);
        Some(Story {
            kind: self.kind,
            title: self.title,
            people: self.people,
            events,
            turn: self.turn,
            from,
            until,
            ended: self.ended,
            told,
            weight: self.weight,
        })
    }
}

/// What came of each event: the causes of the log, read the other way.
struct Effects {
    /// Where those of each event begin in `list`, and where the last end.
    from: Vec<usize>,
    list: Vec<EventId>,
}

impl Effects {
    fn of(world: &World) -> Self {
        let mut from = vec![0; world.events.len() + 1];
        let causes = || world.events.iter().flat_map(|e| &e.causes);
        for cause in causes() {
            from[cause.index() + 1] += 1;
        }
        for n in 1..from.len() {
            from[n] += from[n - 1];
        }
        let mut next = from.clone();
        let mut list = vec![EventId(0); causes().count()];
        for event in world.events.iter() {
            for cause in &event.causes {
                list[next[cause.index()]] = event.id;
                next[cause.index()] += 1;
            }
        }
        Self { from, list }
    }

    fn of_event(&self, event: EventId) -> &[EventId] {
        &self.list[self.from[event.index()]..self.from[event.index() + 1]]
    }
}

/// The log of a land, read both ways.
#[derive(Clone, Copy)]
struct Log<'w> {
    world: &'w World,
    effects: &'w Effects,
}

impl<'w> Log<'w> {
    fn event(&self, id: EventId) -> &'w Event {
        self.world.events.get(id).expect("causes are in the log")
    }

    fn history(&self, p: PersonId) -> impl Iterator<Item = &'w Event> + use<'w> {
        let world = self.world;
        let log = world.events.history(p).iter();
        log.filter_map(|e| world.events.get(*e))
    }

    fn surname(&self, p: PersonId) -> &'w str {
        &self.world.person(p).surname
    }

    fn given(&self, p: PersonId) -> &'w str {
        &self.world.person(p).given
    }

    fn cause(&self, event: &Event, is: impl Fn(&EventKind) -> bool) -> Option<&'w Event> {
        let causes = event.causes.iter().map(|c| self.event(*c));
        let mut causes = causes.filter(|c| is(&c.kind));
        causes.next()
    }

    /// The first that came of an event and is of this kind.
    fn follows(&self, cause: EventId, is: impl Fn(&Event) -> bool) -> Option<&'w Event> {
        let effects = self.effects.of_event(cause).iter();
        let mut effects = effects.map(|e| self.event(*e));
        effects.find(|e| is(e))
    }

    fn plots(&self) -> Vec<Plot> {
        let mut plots = Vec::new();
        let mut helped: BTreeMap<(PersonId, PersonId), Vec<&Event>> = BTreeMap::new();
        for event in self.world.events.iter() {
            if event.approximate {
                continue;
            }
            match event.kind {
                EventKind::FeudBegan { .. } => plots.extend(self.feud(event)),
                EventKind::Married => plots.extend(self.love(event)),
                EventKind::FellOut => plots.extend(self.rival(event)),
                EventKind::IdeaPassedOver { .. } => plots.extend(self.idea(event)),
                EventKind::Died {
                    reason: DeathReason::Starvation | DeathReason::Weakness,
                    ..
                } => plots.extend(self.hunger(event)),
                EventKind::FoodShared { .. } | EventKind::FoodRefused | EventKind::Sheltered => {
                    if let [a, b] = event.people[..] {
                        helped.entry((a.min(b), a.max(b))).or_default().push(event);
                    }
                }
                _ => {}
            }
        }
        plots.extend(helped.into_values().flat_map(|h| self.help(&h)));
        plots
    }

    /// What wronged somebody: the events behind a grudge, by worth.
    fn wrong(&self, fell_out: &Event) -> Vec<(i32, EventId)> {
        let mut wrong = Vec::new();
        for (n, cause) in fell_out.causes.iter().map(|c| self.event(*c)).enumerate() {
            let worth = match cause.kind {
                EventKind::Founding | EventKind::Born => continue,
                _ if n == 0 => KEY - 1,
                EventKind::FellInLove { .. } | EventKind::FoodRefused => KEY - 2,
                _ => KEY - 5,
            };
            wrong.push((worth, cause.id));
        }
        wrong
    }

    fn feud(&self, began: &Event) -> Option<Plot> {
        let [one, other] = began.people[..] else {
            return None;
        };
        let feuds = &self.world.ties.as_ref()?.feuds;
        let feud = feuds.iter().find(|f| f.began == began.id)?;
        let mut events = vec![(KEY, began.id)];
        let mut weight = 90;
        if let Some(grudge) = self.cause(began, |k| *k == EventKind::FellOut) {
            events.push((KEY - 1, grudge.id));
            events.extend(self.wrong(grudge));
            if self
                .cause(grudge, |k| matches!(k, EventKind::Died { .. }))
                .is_some()
            {
                weight += 20;
            }
        }
        let mut people = vec![one, other];
        let mut turn = began.id;
        // Taken up again and again: back from the latest.
        let mut link = self.event(feud.latest);
        let mut worth = KEY - 2;
        while let EventKind::FeudTakenUp { .. } = link.kind {
            events.push((worth, link.id));
            people.extend(link.people.first());
            worth = 4;
            turn = link.id;
            weight += 5;
            link = self.cause(link, |k| {
                matches!(
                    k,
                    EventKind::FeudBegan { .. } | EventKind::FeudTakenUp { .. }
                )
            })?;
        }
        // A child who married across it and was cast out.
        let cast_out = feud.heads.iter().chain(&feud.first);
        for event in cast_out.flat_map(|p| self.history(*p)) {
            if event.kind == EventKind::FellOut
                && let Some(married) = self.cause(event, |k| *k == EventKind::Married)
                && self
                    .cause(event, |k| {
                        matches!(
                            k,
                            EventKind::FeudBegan { .. } | EventKind::FeudTakenUp { .. }
                        )
                    })
                    .is_some()
                && event.id > began.id
                && feud.ended.is_none_or(|e| event.id < e)
            {
                events.extend([(KEY - 1, married.id), (KEY - 1, event.id)]);
                people.extend(&married.people);
                turn = married.id;
                weight += 40;
                break;
            }
        }
        if let Some(ended) = feud.ended.map(|e| self.event(e)) {
            events.push((KEY, ended.id));
            if let EventKind::FeudEnded { by, .. } = ended.kind
                && matches!(by, FeudEnd::Marriage | FeudEnd::Hardship | FeudEnd::Gift)
            {
                turn = ended.id;
                weight += if by == FeudEnd::Marriage { 40 } else { 25 };
                if let Some(how) = ended.causes.first() {
                    events.push((KEY - 3, *how));
                    if by == FeudEnd::Marriage {
                        people.extend(&self.event(*how).people);
                    }
                }
            }
        } else {
            weight -= 10;
        }
        people.dedup();
        let mut seen = BTreeSet::new();
        people.retain(|p| seen.insert(*p));
        let title = if self.surname(one) == self.surname(other) {
            format!(
                "The feud of {} and {}",
                self.world.person(one).name(),
                self.given(other)
            )
        } else {
            format!(
                "The feud of {} and {}",
                self.surname(one),
                self.surname(other)
            )
        };
        Some(Plot {
            kind: StoryKind::Feud,
            title,
            people,
            events,
            turn,
            ended: feud.ended.is_some(),
            weight,
        })
    }

    /// Two who married, what struck them, and how it ended: once for each of the
    /// hardest strikes, of which one is told.
    fn love(&self, married: &Event) -> Vec<Plot> {
        const STRIKES: usize = 3;
        const HARD: i32 = 45;
        let [a, b] = married.people[..] else {
            return Vec::new();
        };
        let mut events = vec![(KEY, married.id)];
        let mut weight = 10;
        // Not whom one of them would not have instead.
        let between = |is: fn(&EventKind) -> bool| {
            let named = self.cause(married, is);
            named.filter(|e| e.people.contains(&a) && e.people.contains(&b))
        };
        let loved = between(|k| matches!(k, EventKind::FellInLove { .. }));
        if let Some(love) = loved {
            events.push((KEY - 1, love.id));
            events.extend(self.first_met(love));
            weight += 15;
        }
        let children = self.world.people.iter().filter(|c| {
            let of = [c.mother, c.father];
            of.contains(&Some(a)) && of.contains(&Some(b))
        });
        let children: Vec<PersonId> = children.map(|c| c.id).collect();
        let mut strikes: Vec<(i32, EventId)> = Vec::new();
        let mut strike = |hard: i32, event: &Event, events: &mut Vec<(i32, EventId)>| {
            events.push((if hard >= 30 { 5 } else { 2 }, event.id));
            strikes.push((hard, event.id));
        };
        let mut born = children.iter().filter_map(|c| {
            let origin = self.event(self.world.person(*c).origin);
            (origin.kind == EventKind::Born).then_some(origin.id)
        });
        let first_born = born.next();
        events.extend(first_born.map(|e| (6, e)));
        for child in &children {
            for event in self.history(*child) {
                if let EventKind::Died { age, .. } = event.kind
                    && age < 18
                    && !event.approximate
                {
                    let hard = if age < 2 { 20 } else { 45 - age };
                    strike(hard, event, &mut events);
                }
            }
        }
        let mut parted = false;
        for one in [a, b] {
            let other = if one == a { b } else { a };
            for event in self.history(one).filter(|e| e.id > married.id) {
                match event.kind {
                    EventKind::Died { reason, age } if !event.approximate => {
                        let early = (65 - age).max(0);
                        let hunger =
                            matches!(reason, DeathReason::Starvation | DeathReason::Weakness);
                        // Only while they were still a pair.
                        let widowed = self.world.person(other).age(event.tick) > 0
                            && self.gone(other).is_none_or(|t| t > event.tick);
                        if widowed {
                            strike(10 + early + 20 * i32::from(hunger), event, &mut events);
                        }
                        events.push((if widowed { KEY - 2 } else { 4 }, event.id));
                        parted = true;
                    }
                    EventKind::Left { .. } => {
                        strike(35, event, &mut events);
                        parted = true;
                    }
                    EventKind::Returned { .. } => {
                        strike(38, event, &mut events);
                        parted = false;
                    }
                    EventKind::HouseBurned => strike(50, event, &mut events),
                    EventKind::HouseholdShort { .. } if event.people.contains(&other) => {
                        events.push((1, event.id));
                    }
                    _ => {}
                }
            }
        }
        // Many lose a child in its first year. That alone is no story.
        if strikes.iter().map(|(hard, _)| hard).sum::<i32>() < HARD {
            return Vec::new();
        }
        strikes.sort_by_key(|(hard, e)| (std::cmp::Reverse(*hard), *e));
        let people: Vec<PersonId> = [a, b].into_iter().chain(children).collect();
        let plot = |(hard, turn): (i32, EventId)| {
            let mut events = events.clone();
            // The turn is always told.
            events.push((KEY, turn));
            Plot {
                kind: StoryKind::Love,
                title: format!("{} and {}", self.given(a), self.given(b)),
                people: people.clone(),
                events,
                turn,
                ended: parted,
                weight: weight + hard,
            }
        };
        strikes.into_iter().take(STRIKES).map(plot).collect()
    }

    fn gone(&self, p: PersonId) -> Option<Tick> {
        let mut history = self.history(p);
        let died = history.find(|e| matches!(e.kind, EventKind::Died { .. }));
        died.map(|e| e.tick)
    }

    /// How the two of an event that names a tie had met, unless that is all there is
    /// to say.
    fn first_met(&self, named: &Event) -> Option<(i32, EventId)> {
        let met = self.event(*named.causes.last()?);
        let tells = !matches!(met.kind, EventKind::Founding | EventKind::Born);
        tells.then_some((KEY - 6, met.id))
    }

    fn rival(&self, fell_out: &Event) -> Option<Plot> {
        let [rival, chosen] = fell_out.people[..] else {
            return None;
        };
        let married = self.cause(fell_out, |k| *k == EventKind::Married)?;
        let loved = self.cause(fell_out, |k| matches!(k, EventKind::FellInLove { .. }))?;
        let beloved = married.people.iter().copied().find(|p| *p != chosen)?;
        let mut events = vec![(KEY - 1, loved.id), (KEY, married.id), (KEY, fell_out.id)];
        events.extend(self.first_met(loved));
        let mut helped = false;
        let mut ended = false;
        let later = self.history(rival).filter(|e| e.id > fell_out.id);
        for event in later {
            let worth = match event.kind {
                EventKind::Married => KEY - 2,
                EventKind::FeudBegan { .. } if event.people.first() == Some(&rival) => KEY - 2,
                EventKind::Died { .. } if !event.approximate => {
                    ended = true;
                    KEY - 3
                }
                EventKind::Left { .. } => {
                    ended = true;
                    KEY - 4
                }
                EventKind::FoodShared { .. } | EventKind::Sheltered
                    if event.people.contains(&chosen) || event.people.contains(&beloved) =>
                {
                    helped = true;
                    KEY - 1
                }
                _ => continue,
            };
            events.push((worth, event.id));
        }
        Some(Plot {
            kind: StoryKind::Rival,
            title: format!("What {} could not forgive", self.given(rival)),
            people: vec![rival, beloved, chosen],
            events,
            turn: married.id,
            ended,
            weight: if helped { 95 } else { 60 },
        })
    }

    /// What two did for each other, or would not, for each turn it took: the one who
    /// was helped helps, a door that was open is shut, or something came of it. Who
    /// only gives again has no story.
    fn help(&self, deeds: &[&Event]) -> Vec<Plot> {
        let mut plots = Vec::new();
        let gave = |e: &Event| e.kind != EventKind::FoodRefused;
        let first = deeds[0];
        for (n, deed) in deeds.iter().enumerate() {
            let [giver, asker] = deed.people[..] else {
                continue;
            };
            let returned = deed.people.first() != first.people.first();
            if n > 0 && (returned || gave(deed) != gave(first)) {
                let weight = if returned { 75 } else { 60 };
                plots.push(self.help_of(deeds, [first, deed], weight));
            }
            for came in self
                .effects
                .of_event(deed.id)
                .iter()
                .map(|e| self.event(*e))
            {
                let weight = match came.kind {
                    // Who gave is short of it.
                    EventKind::HouseholdShort { .. } if came.people.contains(&giver) => 85,
                    EventKind::FeudEnded { .. } => 80,
                    EventKind::Befriended | EventKind::FellInLove { .. } => 60,
                    EventKind::FellOut if came.people[..] == [asker, giver] => 55,
                    _ => continue,
                };
                plots.push(self.help_of(deeds, [deed, came], weight));
            }
        }
        plots
    }

    fn help_of(&self, deeds: &[&Event], [first, turn]: [&Event; 2], mut weight: i32) -> Plot {
        let (giver, asker) = (first.people[0], first.people[1]);
        let mut events: Vec<(i32, EventId)> = vec![(KEY, first.id), (KEY, turn.id)];
        for event in deeds {
            events.push((KEY - 4, event.id));
            let need = self.cause(event, |k| {
                matches!(k, EventKind::HouseBurned | EventKind::HouseholdShort { .. })
            });
            events.extend(need.map(|n| {
                let burned = n.kind == EventKind::HouseBurned;
                (if burned { KEY - 1 } else { 3 }, n.id)
            }));
            weight += 10 * i32::from(event.kind == EventKind::Sheltered);
        }
        let mut ended = false;
        for one in [giver, asker] {
            for event in self.history(one).filter(|e| e.id > first.id) {
                if matches!(event.kind, EventKind::Died { .. }) && !event.approximate {
                    events.push((KEY - 5, event.id));
                    ended = true;
                }
            }
        }
        Plot {
            kind: StoryKind::Help,
            title: format!("{} at {}'s door", self.given(asker), self.given(giver)),
            people: vec![asker, giver],
            events,
            turn: turn.id,
            ended,
            weight,
        }
    }

    fn idea(&self, passed_over: &Event) -> Option<Plot> {
        let [passed, followed] = passed_over.people[..] else {
            return None;
        };
        let came = self.cause(passed_over, |k| matches!(k, EventKind::IdeaCame { .. }))?;
        let mut events = vec![(KEY - 3, came.id), (KEY, passed_over.id)];
        let fell_out = self.follows(passed_over.id, |e| e.kind == EventKind::FellOut);
        events.extend(fell_out.map(|e| (4, e.id)));
        let begun = self.follows(came.id, |e| matches!(e.kind, EventKind::WorkBegun { .. }))?;
        events.push((KEY - 2, begun.id));
        let mut ended = false;
        let done = |e: &Event| matches!(e.kind, EventKind::WorkFinished { .. });
        if let Some(done) = self.follows(begun.id, done) {
            events.push((KEY, done.id));
            ended = true;
        }
        for one in [followed, passed] {
            let died = self
                .history(one)
                .find(|e| matches!(e.kind, EventKind::Died { .. }));
            events.extend(died.filter(|e| !e.approximate).map(|e| (3, e.id)));
        }
        let EventKind::IdeaPassedOver { work } = passed_over.kind else {
            return None;
        };
        Some(Plot {
            kind: StoryKind::Idea,
            title: format!("Whose {} it was", work.title()),
            people: vec![passed, followed],
            events,
            turn: passed_over.id,
            ended,
            weight: 50,
        })
    }

    /// A family that lost somebody to hunger.
    fn hunger(&self, died: &Event) -> Option<Plot> {
        let dead = *died.people.first()?;
        let person = self.world.person(dead);
        let mut events = vec![(KEY, died.id)];
        let mut people = vec![dead];
        let mut weight = 65;
        let origin = self.event(person.origin);
        if matches!(origin.kind, EventKind::Born | EventKind::Arrived { .. }) {
            events.push((4, origin.id));
        }
        // Whoever else ate at that table, named after the closest.
        let mut at_table: Vec<PersonId> = Vec::new();
        let lately = |e: &&Event| e.id < died.id && died.tick - e.tick < 2 * YEAR;
        let short = self.history(dead).filter(lately);
        let short = short.filter(|e| matches!(e.kind, EventKind::HouseholdShort { .. }));
        if let Some(short) = short.last() {
            events.push((KEY - 1, short.id));
            at_table.extend(&short.people);
            // Why the table was empty, and why the store was.
            let why = |e: &Event| {
                self.cause(e, |k| {
                    matches!(
                        k,
                        EventKind::GranaryEmpty
                            | EventKind::GranaryLow { .. }
                            | EventKind::HouseBurned
                            | EventKind::StoreBurned { .. }
                            | EventKind::HarvestDone { .. }
                    )
                })
            };
            if let Some(store) = why(short) {
                events.push((KEY - 4, store.id));
                events.extend(why(store).map(|e| (KEY - 5, e.id)));
            }
            // Whoever sat at that table and starved too.
            for other in short.people.iter().filter(|p| **p != dead) {
                let starved = self.history(*other).find(|e| {
                    let hunger = DeathReason::Starvation;
                    let weak = DeathReason::Weakness;
                    let soon = (e.tick - died.tick).abs() < YEAR;
                    soon && matches!(e.kind, EventKind::Died { reason, .. } if reason == hunger || reason == weak)
                });
                if let Some(starved) = starved.filter(|e| !e.approximate) {
                    people.push(*other);
                    events.push((KEY - 4, starved.id));
                    weight += 5;
                }
            }
        }
        for event in self.history(dead).filter(lately) {
            match event.kind {
                EventKind::FoodRefused => events.push((KEY - 2, event.id)),
                EventKind::FoodShared { .. } if event.people.first() == Some(&dead) => {
                    events.push((KEY - 3, event.id));
                }
                _ => {}
            }
        }
        // Who was given the blame, and who took in those left behind.
        for event in self
            .effects
            .of_event(died.id)
            .iter()
            .map(|e| self.event(*e))
        {
            match event.kind {
                EventKind::FellOut => {
                    events.push((KEY - 2, event.id));
                    weight += 10;
                }
                EventKind::TakenIn => {
                    events.push((KEY - 3, event.id));
                    people.extend(&event.people);
                }
                _ => {}
            }
        }
        let partner = self.history(dead).filter(|e| e.kind == EventKind::Married);
        let partner: Vec<PersonId> = partner.flat_map(|e| e.people.clone()).collect();
        let partner = partner.into_iter().filter(|p| *p != dead);
        let parents = [person.mother, person.father].into_iter().flatten();
        let mut ended = true;
        for kin in partner.chain(parents).take(2) {
            people.push(kin);
            for event in self.history(kin) {
                let after = event.id > died.id;
                let worth = match event.kind {
                    EventKind::Married => 4,
                    EventKind::Left { .. } if after => 5,
                    EventKind::Returned { .. } if after => 5,
                    EventKind::HouseholdFed if after => 2,
                    EventKind::Died { .. } if !event.approximate => 3,
                    _ => continue,
                };
                events.push((worth, event.id));
            }
            ended &= !self.world.person(kin).is_resident();
        }
        people.append(&mut at_table);
        let mut seen = BTreeSet::new();
        people.retain(|p| seen.insert(*p));
        Some(Plot {
            kind: StoryKind::Hunger,
            title: format!("The hunger year of {}", self.given(dead)),
            people,
            events,
            turn: died.id,
            ended,
            weight,
        })
    }
}

// ---- telling ---------------------------------------------------------------

/// Tells the events of a story one after the other, introduces everybody once and
/// says when things happened from what was told before.
struct Teller<'a> {
    world: &'a World,
    plot: &'a Plot,
    events: &'a [EventId],
    met: BTreeSet<PersonId>,
    before: Option<Tick>,
    /// Whether the last two events were on one day, or else within a month.
    same_day: bool,
    same_month: bool,
}

impl<'a> Teller<'a> {
    fn new(world: &'a World, plot: &'a Plot, events: &'a [EventId]) -> Self {
        Self {
            world,
            plot,
            events,
            met: BTreeSet::new(),
            before: None,
            same_day: false,
            same_month: false,
        }
    }

    fn tell(mut self) -> Vec<Sentence> {
        let mut told = Vec::new();
        for id in self.events {
            let Some(event) = self.world.events.get(*id) else {
                continue;
            };
            let when = self.when(event.tick);
            let what = self.sentence(event);
            // What the wedding or the help ended, it ended at once.
            let at_once = matches!(
                event.kind,
                EventKind::FeudEnded {
                    by: FeudEnd::Marriage | FeudEnd::Gift,
                    ..
                }
            );
            let text = if at_once && self.before == Some(event.tick) {
                format!("T{}.", what.trim_start_matches('t'))
            } else {
                format!("{when} {what}.")
            };
            self.same_day = self.before == Some(event.tick);
            let soon = self.before.is_some_and(|b| event.tick - b <= MONTH);
            self.same_month = soon && !self.same_day;
            self.before = Some(event.tick);
            told.push(Sentence { text, event: *id });
        }
        if !self.plot.ended
            && self.plot.kind == StoryKind::Feud
            && told.len() < MOST
            && let Some(last) = self.events.last()
        {
            told.push(Sentence {
                text: "The two houses have not made peace to this day.".to_string(),
                event: *last,
            });
        }
        told
    }

    /// When it was, to open a sentence.
    fn when(&self, tick: Tick) -> String {
        let (date, season) = (Date::at(tick), season_name(tick));
        let Some(before) = self.before else {
            return format!("In the {season} of year {},", date.year);
        };
        let passed = tick - before;
        let years = (passed + YEAR / 2) / YEAR;
        match passed {
            0 if self.same_day => "And".to_string(),
            0 => "That same day".to_string(),
            _ if passed <= MONTH && self.same_month => "Soon after".to_string(),
            _ if passed <= MONTH => "Within the month".to_string(),
            _ if passed < 6 * MONTH && season == season_name(before) => {
                format!("Later that {season}")
            }
            _ if passed < 6 * MONTH && date.year != Date::at(before).year => {
                format!("The next {season}")
            }
            _ if passed < 6 * MONTH => format!("That {season}"),
            _ if passed < YEAR + YEAR / 2 && season == season_name(before) => {
                format!("The next {season}")
            }
            _ if passed < YEAR + YEAR / 2 => format!("In the {season} of year {},", date.year),
            _ => format!("{} later", in_words(years)),
        }
    }

    /// Somebody by name: in full with their age, trade and temper at first.
    fn who(&mut self, p: PersonId, tick: Tick) -> String {
        let person = self.world.person(p);
        if !self.met.insert(p) {
            let mut others = self.plot.people.iter().chain(&self.met);
            let alone = !others.any(|o| *o != p && self.world.person(*o).given == person.given);
            return if alone {
                person.given.clone()
            } else {
                person.name()
            };
        }
        let age = person.age(tick);
        if age < 1 {
            return person.name();
        }
        let years = if age == 1 { "year" } else { "years" };
        if age < 14
            && let Some(parent) = self.child_of_whom(p).filter(|q| self.met.contains(q))
        {
            let parent = &self.world.person(parent).given;
            return format!(
                "{}, {age} {years} old and child of {parent},",
                person.name()
            );
        }
        let ties = self.world.ties.as_ref();
        let temper = ties.and_then(|t| t.nature(p).traits().next());
        let temper = temper.filter(|_| age >= 14);
        match temper.map(Trait::name) {
            Some(temper) => format!("{}, {temper} and {age} {years} old,", person.name()),
            None => format!("{}, {age} {years} old,", person.name()),
        }
    }

    /// The same before a verb or a full stop alike: without the closing comma.
    fn whom(&mut self, p: PersonId, tick: Tick) -> String {
        let who = self.who(p, tick);
        who.trim_end_matches(',').to_string()
    }

    fn house(&self, h: Option<HouseholdId>) -> String {
        household_name(self.world, h).unwrap_or_else(|| "the household".to_string())
    }

    fn sentence(&mut self, event: &Event) -> String {
        let t = event.tick;
        let first = event.people.first().copied();
        let second = event.people.get(1).copied();
        let by_told = event
            .causes
            .first()
            .is_some_and(|c| self.events.contains(c));
        match (&event.kind, first, second) {
            (EventKind::FellInLove { returned }, Some(a), Some(b)) => {
                let (a, b) = (self.who(a, t), self.who(b, t));
                if *returned {
                    format!("{a} and {b} fell in love")
                } else {
                    format!(
                        "{a} fell in love with {}, who loved another",
                        b.trim_end_matches(',')
                    )
                }
            }
            (EventKind::Befriended, Some(a), Some(b)) => {
                let (a, b) = (self.who(a, t), self.who(b, t));
                format!("{a} and {b} became friends")
            }
            (EventKind::Married, Some(a), Some(b)) => {
                let (a, b) = self.known_first(a, b);
                let (a, b) = (self.who(a, t), self.whom(b, t));
                format!("{a} married {b}")
            }
            (EventKind::FoodShared { grams }, Some(giver), Some(asker)) => {
                let kilos = (grams + 500) / 1000;
                // Who asked speaks for a house in which somebody of the story lives.
                let short = event.causes.first().and_then(|c| self.world.events.get(*c));
                let ours = self.plot.people.iter().copied();
                let mut ours = ours.filter(|p| short.is_some_and(|s| s.people.contains(p)));
                let known = self.plot.people.contains(&asker);
                let asker = ours.next().filter(|_| !known).unwrap_or(asker);
                let (giver, asker) = (self.who(giver, t), self.whom(asker, t));
                format!("{giver} gave {kilos} kg of food to the house of {asker}")
            }
            (EventKind::FoodRefused, Some(giver), Some(asker)) => {
                let (asker, giver) = (self.who(asker, t), self.whom(giver, t));
                format!("{asker} asked for food at the door of {giver} and was turned away")
            }
            (EventKind::Sheltered, Some(host), Some(guest)) => {
                let (host, guest) = (self.who(host, t), self.whom(guest, t));
                format!("{host} took {guest} and all of that house under their own roof")
            }
            (EventKind::FellOut, Some(a), Some(b)) => {
                let cause = event.causes.first().and_then(|c| self.world.events.get(*c));
                let other = self.world.person(b);
                let married = cause.is_some_and(|c| c.kind == EventKind::Married);
                let child = married && (other.mother == Some(a) || other.father == Some(a));
                let died = cause.is_some_and(|c| matches!(c.kind, EventKind::Died { .. }));
                let causes = event
                    .causes
                    .iter()
                    .filter_map(|c| self.world.events.get(*c));
                let mut untold = causes.filter(|c| !self.events.contains(&c.id));
                let love = untold.find(|c| matches!(c.kind, EventKind::FellInLove { .. }));
                let love = love.and_then(|l| l.people.iter().find(|p| **p != a));
                let love = love.filter(|_| married && !child).copied();
                let (a, b) = (self.who(a, t), self.whom(b, t));
                if let Some(love) = love {
                    let love = self.whom(love, t);
                    let a = a.trim_end_matches(',');
                    return format!("{a}, who loved {love}, would not forgive {b}");
                }
                if child {
                    format!("{a} cast out {b} for it")
                } else if died {
                    format!("{a} gave the blame for that death to {b}")
                } else {
                    format!("{a} would not forgive {b}")
                }
            }
            (EventKind::FeudBegan { .. }, Some(a), Some(b)) => {
                let (a, b) = (self.who(a, t), self.who(b, t));
                format!("{a} declared a feud on {b} and all of that house")
            }
            (EventKind::FeudTakenUp { .. }, Some(heir), Some(other)) => {
                let gone = event.causes.first().and_then(|c| self.world.events.get(*c));
                let parent = gone.and_then(|g| {
                    let person = self.world.person(heir);
                    let parents = [person.mother, person.father];
                    let shared = |q: Option<PersonId>| q.is_some() && parents.contains(&q);
                    let close = |p: &PersonId| {
                        let other = self.world.person(*p);
                        parents.contains(&Some(*p)) || shared(other.mother) || shared(other.father)
                    };
                    g.people.iter().copied().find(|p| *p != heir && close(p))
                });
                let how = gone.map_or("was gone", |g| match g.kind {
                    EventKind::Died { .. } => "died",
                    _ => "left the village",
                });
                // Unless that they went was told just now.
                let parent = parent.filter(|_| !gone.is_some_and(|g| self.events.contains(&g.id)));
                let parent = parent.map(|p| self.who(p, t));
                let (heir, other) = (self.who(heir, t), self.whom(other, t));
                match parent {
                    Some(parent) => {
                        format!("{parent} {how}, and {heir} took up the feud with {other}")
                    }
                    None => format!("{heir} took up the feud with {other}"),
                }
            }
            (EventKind::FeudEnded { by, .. }, ..) => match by {
                FeudEnd::Marriage if !by_told => {
                    "a wedding between the houses ended the feud".to_string()
                }
                FeudEnd::Gift if !by_told => "help in need ended the feud".to_string(),
                FeudEnd::Marriage => "that wedding ended the feud".to_string(),
                FeudEnd::Hardship => {
                    "the same hardship struck both houses, and they let the feud be".to_string()
                }
                FeudEnd::Gift => "that help in need ended the feud".to_string(),
                FeudEnd::HouseEnded => {
                    "the feud was over, for one side had nobody left to carry it".to_string()
                }
                FeudEnd::Forgiven => "one forgave, and that ended the feud".to_string(),
                FeudEnd::NotTakenUp => {
                    "the feud was over, for nobody who was left took it up".to_string()
                }
                FeudEnd::LetGo => {
                    "one who carried the feud had come under one roof with another, and let \
                     this one go"
                        .to_string()
                }
            },
            (EventKind::IdeaPassedOver { work }, Some(a), Some(b)) => {
                let (a, b) = (self.who(a, t), self.whom(b, t));
                format!(
                    "{a} would have spoken for {}, but the village listened to {b}",
                    one_work(*work)
                )
            }
            (EventKind::IdeaCame { work }, Some(a), _) => {
                let a = self.who(a, t);
                format!("{a} said that the village should have {}", one_work(*work))
            }
            (EventKind::Born, Some(child), _) => {
                let name = self.whom(child, t);
                let child = self.world.person(child);
                let parents = [child.mother, child.father].into_iter().flatten();
                let mut parents = parents.filter(|p| self.plot.people.contains(p));
                match parents.next() {
                    Some(parent) => format!("{name} was born to {}", self.whom(parent, t)),
                    None => format!("{name} was born"),
                }
            }
            (EventKind::Died { reason, age }, Some(dead), _) => {
                let child = self.child_of_whom(dead);
                let known = self.met.contains(&dead);
                let name = if known {
                    self.whom(dead, t)
                } else {
                    self.met.insert(dead);
                    self.world.person(dead).name()
                };
                let child = child.filter(|_| !known);
                let wed = self.wed_to(dead).filter(|_| !known);
                let of = match (child, wed) {
                    (Some(p), _) => format!(", child of {},", self.whom(p, t)),
                    (None, Some(p)) => format!(", married to {},", self.whom(p, t)),
                    _ => String::new(),
                };
                let how = match reason {
                    DeathReason::Starvation => "starved",
                    DeathReason::Weakness => "died, weakened by hunger,",
                    DeathReason::OldAge => "died of old age",
                    DeathReason::Misfortune => "died",
                    DeathReason::Fever => "died of the fever",
                };
                match age {
                    0 => format!("{name}{of} {how} before the first birthday"),
                    age => format!("{name}{of} {how} at {age}"),
                }
            }
            (EventKind::Left { reason }, ..) => {
                let who = self.one_of(event);
                let why = match reason {
                    LeaveReason::Hunger => "hunger drove",
                    LeaveReason::NoWork => "want of work drove",
                    LeaveReason::OwnWill => "a will of their own drove",
                };
                format!("{why} {who} out of the village")
            }
            (EventKind::Returned { .. }, ..) => format!("{} came home again", self.one_of(event)),
            (EventKind::Arrived { .. }, ..) => {
                format!("{} came to live in the village", self.one_of(event))
            }
            (EventKind::HouseBurned, ..) => {
                format!("the house of {} burned down", self.one_of(event))
            }
            (EventKind::HouseholdShort { .. }, ..) => format!(
                "the house of {} could no longer get enough to eat",
                self.one_of(event)
            ),
            (EventKind::HouseholdFed, ..) => {
                format!(
                    "the house of {} had enough to eat again",
                    self.one_of(event)
                )
            }
            (EventKind::WentHungry, Some(p), _) => format!("{} went hungry", self.who(p, t)),
            (EventKind::Weakened, Some(p), _) => {
                let ill = event
                    .causes
                    .iter()
                    .filter_map(|c| self.world.events.get(*c));
                let fever = ill.take(1).any(|e| e.kind == EventKind::FellIll);
                let of = if fever { "the fever" } else { "hunger" };
                format!("{} grew weak from {of}", self.who(p, t))
            }
            (EventKind::WorkScarce, ..) => format!(
                "work no longer paid for the food of the house of {}",
                self.one_of(event).trim_end_matches(',')
            ),
            (EventKind::GranaryEmpty, ..) => "the granary stood empty".to_string(),
            (EventKind::GranaryLow { .. }, ..) => {
                "the granary would not last until the next harvest".to_string()
            }
            (EventKind::HarvestDone { .. }, ..) if self.brought_together(event.id) => {
                // The harvest ends the year of those too who work at something else.
                let farmed = self.both_farm();
                self.together(
                    if farmed {
                        "brought in the harvest"
                    } else {
                        "had worked all that year"
                    },
                    t,
                )
            }
            (EventKind::FieldsSown { .. }, ..) if self.brought_together(event.id) => {
                let farmed = self.both_farm();
                self.together(if farmed { "sowed the fields" } else { "worked" }, t)
            }
            (
                EventKind::HarvestDone {
                    per_ha_permille, ..
                },
                ..,
            ) => {
                let share = (per_ha_permille + 5) / 10;
                format!("the harvest came to {share} % of what a perfect season gives")
            }
            (EventKind::FoodWon { source, .. }, ..) if self.brought_together(event.id) => {
                let what = match source {
                    FoodSource::Game => "hunted",
                    FoodSource::Fish => "fished",
                    FoodSource::Herd => "kept the herds",
                    FoodSource::Nuts | FoodSource::Dates => "gathered",
                };
                self.together(what, t)
            }
            (EventKind::WorkFinished { work, .. }, ..) if self.brought_together(event.id) => {
                self.together(&format!("built the {}", work.title()), t)
            }
            (EventKind::WorkBegun { work, .. }, ..) => {
                format!("the village began to build the {}", work.title())
            }
            (EventKind::CameOfAge { occupation }, Some(p), _) => {
                let p = self.who(p, t);
                format!("{p} came of age and took up {}", trade(*occupation))
            }
            (EventKind::TakenIn, Some(p), _) => {
                let p = self.who(p, t);
                format!("{p} was taken in by {}", self.house(event.household))
            }
            _ => lower(&describe(self.world, event)),
        }
    }

    /// Whoever was introduced comes first.
    fn known_first(&self, a: PersonId, b: PersonId) -> (PersonId, PersonId) {
        let rank = |p: PersonId| self.plot.people.iter().position(|o| *o == p);
        let known = |p: PersonId| self.met.contains(&p);
        if known(b) && !known(a) || known(a) == known(b) && rank(b) < rank(a) && rank(b).is_some() {
            (b, a)
        } else {
            (a, b)
        }
    }

    fn child_of_whom(&self, p: PersonId) -> Option<PersonId> {
        let person = self.world.person(p);
        let mut parents = [person.mother, person.father].into_iter().flatten();
        parents.find(|q| self.plot.people.contains(q))
    }

    /// Whom of the story somebody married last.
    fn wed_to(&self, p: PersonId) -> Option<PersonId> {
        let log = self.world.events.history(p).iter().rev();
        let mut log = log.filter_map(|e| self.world.events.get(*e));
        let married = log.find(|e| e.kind == EventKind::Married)?;
        let mut pair = married.people.iter().copied();
        pair.find(|q| *q != p && self.plot.people.contains(q))
    }

    /// Whom of the story an event about a household struck.
    fn one_of(&mut self, event: &Event) -> String {
        let of = |p: &&PersonId| event.people.contains(p);
        let ours: Vec<PersonId> = self.plot.people.iter().filter(of).copied().collect();
        let known: Vec<PersonId> = ours
            .iter()
            .copied()
            .filter(|p| self.met.contains(p))
            .collect();
        let named = if known.is_empty() { &ours } else { &known };
        match named[..] {
            [] => self.house(event.household),
            [a] => self.who(a, event.tick),
            [a, b, ..] => {
                let (a, b) = (self.who(a, event.tick), self.who(b, event.tick));
                format!("{a} and {b}")
            }
        }
    }

    /// Whether two of the story grew close over the work that this event ended.
    fn brought_together(&self, work: EventId) -> bool {
        let told = self.events.iter().filter_map(|e| self.world.events.get(*e));
        let mut close = told.filter(|e| is_tie(e) && e.causes.contains(&work));
        close.any(|e| self.plot.of_first_two(e))
    }

    fn both_farm(&self) -> bool {
        let farms = |p: &PersonId| self.world.person(*p).occupation == Occupation::Farmer;
        self.plot.people.iter().take(2).all(farms)
    }

    /// The first two of the story at work.
    fn together(&mut self, did: &str, tick: Tick) -> String {
        let [a, b, ..] = self.plot.people[..] else {
            return format!("they {did} side by side");
        };
        let (a, b) = (self.who(a, tick), self.who(b, tick));
        format!("{a} and {b} {did} side by side")
    }
}

fn trade(occupation: Occupation) -> &'static str {
    match occupation {
        Occupation::Farmer => "farming",
        Occupation::Woodcutter => "woodcutting",
        Occupation::Crafter => "crafting",
        Occupation::Hunter => "hunting",
        Occupation::Fisher => "fishing",
        Occupation::Herder => "herding",
        Occupation::Child | Occupation::Elder => "no trade",
    }
}

fn season_name(tick: Tick) -> &'static str {
    match Date::at(tick).season() {
        Season::Spring => "spring",
        Season::Summer => "summer",
        Season::Autumn => "autumn",
        Season::Winter => "winter",
    }
}

/// "Seven years", "Forty-two years".
fn in_words(years: Tick) -> String {
    const SMALL: [&str; 20] = [
        "no",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 10] = [
        "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    let unit = if years == 1 { "year" } else { "years" };
    let words = match usize::try_from(years) {
        Ok(n @ 0..=19) => SMALL[n].to_string(),
        Ok(n @ 20..=99) if n % 10 == 0 => TENS[n / 10].to_string(),
        Ok(n @ 20..=99) => format!("{}-{}", TENS[n / 10], SMALL[n % 10]),
        _ => return format!("{years} {unit}"),
    };
    let (first, rest) = words.split_at(1);
    format!("{}{rest} {unit}", first.to_uppercase())
}

/// A sentence that goes on after another word. Names stay as they are.
fn lower(s: &str) -> String {
    match s.strip_prefix("The ") {
        Some(rest) => format!("the {rest}"),
        None => s.to_string(),
    }
}

// ---- single events ---------------------------------------------------------

/// What an event between two people says, for `narrate`.
pub(crate) fn between(world: &World, event: &Event) -> String {
    let who = |n: usize| match event.people.get(n) {
        Some(p) => aged(world, *p, event.tick),
        None => "someone".to_string(),
    };
    let (one, other) = (who(0), who(1));
    let house = |h: Option<HouseholdId>| {
        household_name(world, h).unwrap_or_else(|| "another household".to_string())
    };
    let home = house(event.household);
    match event.kind {
        EventKind::FoodShared { grams } => {
            let kilos = (grams + 500) / 1000;
            format!("{one}, shared {kilos} kg of food with {home}, which was short")
        }
        EventKind::FoodRefused => {
            format!("{one}, turned away {other}, who asked for food for {home}")
        }
        EventKind::Sheltered => {
            format!("{one}, took in {home}, whose house had burned")
        }
        EventKind::Befriended => format!("{one}, and {other}, became friends"),
        EventKind::FellInLove { returned: true } => {
            format!("{one}, and {other}, fell in love")
        }
        EventKind::FellInLove { returned: false } => {
            format!("{one}, fell in love with {other}, whose heart was given already")
        }
        EventKind::FellOut => format!("{one}, {}", fell_out(world, event, &other)),
        EventKind::FeudBegan { with } => {
            let with = house(Some(with));
            format!("{one}, swore that {home} would have nothing more to do with {with}")
        }
        EventKind::FeudTakenUp { with } => {
            format!("{one}, took up the old feud with {}", house(Some(with)))
        }
        EventKind::FeudEnded { with, by } => {
            let with = house(Some(with));
            // Two houses of one name are told apart by who speaks for them.
            let name = |n: usize| {
                let person = event
                    .people
                    .get(n)
                    .and_then(|p| world.people.get(p.index()));
                person.map_or("nobody".to_string(), |p| p.name())
            };
            let (home, with) = if home == with {
                let of = |n: usize| format!("the house of {}", name(n));
                (of(0), of(1))
            } else {
                (home, with)
            };
            let how = match by {
                FeudEnd::Marriage => "ended with a wedding",
                FeudEnd::Hardship => "ended in a hardship that struck both",
                FeudEnd::Gift => "ended when one helped the other",
                FeudEnd::HouseEnded => "ended, for nobody was left to carry it on",
                FeudEnd::Forgiven => "ended when one forgave the other",
                FeudEnd::NotTakenUp => "ended, for nobody who was left took it up",
                FeudEnd::LetGo => {
                    "was let go, for one who carried it had come under one roof with another feud"
                }
            };
            format!("the feud between {home} and {with} {how}")
        }
        EventKind::IdeaPassedOver { work } => {
            let work = one_work(work);
            format!("{one}, would have spoken for {work}, but the village listened to {other}")
        }
        _ => format!("{one}, met {other}"),
    }
}

/// Why the first of an event will not forgive the second, from what it cites.
fn fell_out(world: &World, event: &Event, other: &str) -> String {
    let cause = event.causes.first().and_then(|c| world.events.get(*c));
    let Some(cause) = cause else {
        return format!("fell out with {other}");
    };
    let name = |p: PersonId| world.person(p).name();
    match (&cause.kind, &cause.people[..]) {
        (EventKind::FoodRefused, _) => {
            format!("will not forgive {other}, for turning them away hungry")
        }
        (EventKind::Died { .. }, [dead, ..]) => {
            format!("blames {other}, for the death of {}", name(*dead))
        }
        (EventKind::Married, [a, b]) => {
            let chosen = event.people.get(1).copied();
            let spouse = if chosen == Some(*a) { *b } else { *a };
            let child = chosen.map(|c| world.person(c));
            let parent = event.people.first().copied();
            if child.is_some_and(|c| c.mother == parent || c.father == parent) {
                format!("cast out {other}, for marrying {}", name(spouse))
            } else {
                format!("will not forgive {other}, for marrying {}", name(spouse))
            }
        }
        (EventKind::IdeaPassedOver { work }, _) => format!(
            "will not forgive {other}, whose word on {} the village took instead",
            one_work(*work)
        ),
        _ => format!("fell out with {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::customs::Tradition;
    use crate::ties::Bonds;
    use crate::valley::Valley;
    use crate::works::WorkKind;

    fn village() -> World {
        let valley = Valley::generate_in(crate::Homeland::Valley, 1);
        let mut world = World::found(1, &valley, Tradition::Living);
        world.bind(Bonds::On);
        world
    }

    fn log(
        world: &mut World,
        tick: Tick,
        kind: EventKind,
        causes: &[EventId],
        people: &[PersonId],
    ) -> EventId {
        world.events.push(tick, kind, causes, people, None, false)
    }

    /// A bad harvest, the store, the table, hunger and a death each cite the one before.
    /// The finder asks for some of them only; the story tells the whole chain, and not
    /// that a neighbour died that year.
    #[test]
    fn what_lies_between_is_told() {
        let mut world = village();
        let person = world.people.iter().find(|p| p.mother.is_some());
        let person = person.expect("a child");
        let (child, mother) = (person.id, person.mother.expect("found by her"));
        let neighbour = world
            .people
            .iter()
            .find(|p| p.household != person.household);
        let neighbour = neighbour.expect("somebody else").id;
        let harvest = EventKind::HarvestDone {
            grams: 1,
            lost_grams: 0,
            per_ha_permille: 400,
        };
        let died = EventKind::Died {
            reason: DeathReason::Starvation,
            age: 5,
        };
        let short = EventKind::HouseholdShort { permille: 500 };
        let mut at =
            |tick, kind, cause, people: &[PersonId]| log(&mut world, tick, kind, &[cause], people);
        let harvest = at(0, harvest, EventId(0), &[]);
        let store = at(YEAR, EventKind::GranaryEmpty, harvest, &[]);
        let table = at(2 * YEAR, short, store, &[child, mother]);
        at(2 * YEAR, died.clone(), EventId(0), &[neighbour]);
        let hungry = at(2 * YEAR + MONTH, EventKind::WentHungry, table, &[child]);
        let weak = at(2 * YEAR + 2 * MONTH, EventKind::Weakened, hungry, &[child]);
        let died = at(2 * YEAR + 3 * MONTH, died, weak, &[child]);
        let told = stories(&world);
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].kind, StoryKind::Hunger);
        assert_eq!(
            told[0].events,
            [harvest, store, table, hungry, weak, died],
            "{}",
            told[0].text()
        );
    }

    #[test]
    fn a_child_of_one_is_one_year_old() {
        let mut world = village();
        let child = PersonId(0);
        world.people[child.index()].born = 0;
        let (tick, hungry) = (YEAR + MONTH, EventKind::WentHungry);
        let hungry = log(&mut world, tick, hungry, &[EventId(0)], &[child]);
        let told = told(&world, &[child], &[hungry]);
        assert!(told.contains(", 1 year old,"), "{told}");
    }

    /// The last sentence of a story of these events.
    fn told(world: &World, people: &[PersonId], events: &[EventId]) -> String {
        let plot = Plot {
            kind: StoryKind::Feud,
            title: String::new(),
            people: people.to_vec(),
            events: Vec::new(),
            turn: events[0],
            ended: true,
            weight: 0,
        };
        let told = Teller::new(world, &plot, events).tell();
        told.last().expect("told").text.clone()
    }

    #[test]
    fn who_was_not_asked_did_not_speak() {
        let mut world = village();
        let [a, b] = [0, 9].map(PersonId);
        let work = WorkKind::Mill;
        let kind = EventKind::IdeaPassedOver { work };
        let event = log(&mut world, 0, kind, &[EventId(0)], &[a, b]);
        let told = [
            told(&world, &[a, b], &[event]),
            describe(&world, world.events.get(event).expect("logged")),
        ];
        for told in told {
            assert!(told.contains("would have spoken for a mill"), "{told}");
        }
    }

    /// A parent casts a child out for whom it married. Any other quarrel between
    /// them is one like others have.
    #[test]
    fn only_a_wedding_makes_an_outcast() {
        let mut world = village();
        let child = world.people.iter().find(|p| p.mother.is_some());
        let child = child.expect("a child").id;
        let parent = world.person(child).mother.expect("found by her");
        let other = world
            .people
            .iter()
            .find(|p| p.mother.is_none() && p.id != parent);
        let other = other.expect("somebody else").id;
        let married = [child, other];
        for (cause, people, cast_out) in [
            (EventKind::Married, married, true),
            (EventKind::FoodRefused, [child, parent], false),
        ] {
            let cause = log(&mut world, 0, cause, &[EventId(0)], &people);
            let event = log(
                &mut world,
                0,
                EventKind::FellOut,
                &[cause],
                &[parent, child],
            );
            let told = told(&world, &[parent, child], &[event]);
            assert_eq!(told.contains("cast out"), cast_out, "{told}");
        }
    }
}
