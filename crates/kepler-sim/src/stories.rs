//! Stories: what happened between the people of a land, found in its event log and
//! told in plain sentences.
//!
//! Everything here is a function of the state; nothing is stored in the world. A
//! [`Story`] is four to six events of the log, at least four of them about the same
//! people or houses, over at least two years. One of them is its turn, and at least four
//! hang together with it as causes and what came of them. Each sentence is about one
//! event and says only what the log and the register know. No event is in two stories of
//! a world.
//!
//! How one is found: a feud, a love, a lover who was passed over, help that was given
//! or refused, an idea that was not listened to, and a family that hunger struck each
//! have a shape. What has that shape is weighed by how rare its turn is, and the
//! heaviest are kept first.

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
    let mut plots = Finder { world }.plots();
    plots.sort_by_key(|p| (std::cmp::Reverse(p.weight), p.turn));
    let mut used: BTreeSet<EventId> = BTreeSet::new();
    let mut stories = Vec::new();
    for mut plot in plots {
        plot.events.retain(|(_, e)| !used.contains(e));
        if let Some(story) = plot.story(world) {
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

impl Plot {
    /// The events that are told, of those found, which are sorted by worth: the turn
    /// and what is bound to it by causes, as many as a story takes, then whatever is
    /// worth most. `None` if too few hang together.
    fn chosen(&self, world: &World) -> Option<Vec<EventId>> {
        let causes = |e: &EventId| world.events.get(*e).map_or(&[][..], |e| &e.causes);
        let bound = |a: &EventId, b: &EventId| causes(a).contains(b) || causes(b).contains(a);
        let mut found = self.events.iter().map(|(_, e)| *e);
        let mut chosen = vec![found.find(|e| *e == self.turn)?];
        while chosen.len() < FEWEST {
            let mut found = self.events.iter().map(|(_, e)| *e);
            let next = found.find(|e| !chosen.contains(e) && chosen.iter().any(|c| bound(c, e)));
            chosen.push(next?);
        }
        for (_, event) in &self.events {
            if chosen.len() < MOST && !chosen.contains(event) {
                chosen.push(*event);
            }
        }
        Some(chosen)
    }

    fn story(mut self, world: &World) -> Option<Story> {
        self.events.sort_unstable_by_key(|(worth, e)| (-worth, *e));
        self.events.dedup_by_key(|(_, e)| *e);
        // The same event twice with unlike worth.
        let mut seen = BTreeSet::new();
        self.events.retain(|(_, e)| seen.insert(*e));
        let mut events = self.chosen(world)?;
        events.sort_unstable();
        let tick = |e: &EventId| world.events.get(*e).map(|e| e.tick);
        let (from, until) = (tick(events.first()?)?, tick(events.last()?)?);
        // The harvest that brought two together belongs to it, but is not about them.
        let about_them = events.iter().filter_map(|e| world.events.get(*e));
        let about_them = about_them.filter(|e| {
            let at_home = |p: &PersonId| e.household == Some(world.person(*p).household);
            self.people
                .iter()
                .any(|p| e.people.contains(p) || at_home(p))
        });
        let whole =
            about_them.count() >= FEWEST && until - from >= LEAST_SPAN && events[0] != self.turn;
        if !whole {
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

struct Finder<'w> {
    world: &'w World,
}

impl<'w> Finder<'w> {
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
                EventKind::FoodShared { .. }
                | EventKind::FoodRefused
                | EventKind::Sheltered
                | EventKind::Befriended => {
                    if let [a, b] = event.people[..] {
                        helped.entry((a.min(b), a.max(b))).or_default().push(event);
                    }
                }
                _ => {}
            }
        }
        plots.extend(helped.into_values().filter_map(|h| self.help(&h)));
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
            events.push((3, grudge.id));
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
                && by != FeudEnd::HouseEnded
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

    /// Two who married, what struck them, and how it ended.
    fn love(&self, married: &Event) -> Option<Plot> {
        let [a, b] = married.people[..] else {
            return None;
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
        } else if let Some(friends) = between(|k| *k == EventKind::Befriended) {
            events.push((KEY - 2, friends.id));
            weight += 5;
        }
        let children = self.world.people.iter().filter(|c| {
            let of = [c.mother, c.father];
            of.contains(&Some(a)) && of.contains(&Some(b))
        });
        let children: Vec<PersonId> = children.map(|c| c.id).collect();
        let mut turn: Option<(i32, EventId)> = None;
        let mut strike = |hard: i32, event: &Event, events: &mut Vec<(i32, EventId)>| {
            events.push((if hard >= 30 { 5 } else { 2 }, event.id));
            if turn.is_none_or(|(h, _)| hard > h) {
                turn = Some((hard, event.id));
            }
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
                    strike(45 - age, event, &mut events);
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
        let (hard, turn) = turn?;
        // The turn is always told.
        events.push((KEY, turn));
        weight += hard;
        Some(Plot {
            kind: StoryKind::Love,
            title: format!("{} and {}", self.given(a), self.given(b)),
            people: [a, b].into_iter().chain(children).collect(),
            events,
            turn,
            ended: parted,
            weight,
        })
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
        let mut weight = 60;
        let mut ended = false;
        let later = self.history(rival).filter(|e| e.id > fell_out.id);
        for event in later {
            let worth = match event.kind {
                EventKind::Married => {
                    weight += 5;
                    KEY - 2
                }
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
                    weight += 30;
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
            weight,
        })
    }

    /// What two did for each other, or would not.
    fn help(&self, between: &[&Event]) -> Option<Plot> {
        let gave =
            |e: &Event| matches!(e.kind, EventKind::FoodShared { .. } | EventKind::Sheltered);
        let refused = |e: &Event| e.kind == EventKind::FoodRefused;
        let first = between.iter().find(|e| gave(e) || refused(e))?;
        let [giver, asker] = first.people[..] else {
            return None;
        };
        // The one who was helped helps, or a door that was open is shut.
        let turn = between.iter().find(|e| {
            e.id > first.id
                && (gave(e) || refused(e))
                && (e.people.first() == Some(&asker) || gave(e) != gave(first))
        });
        let turn = turn?;
        let mut weight = if turn.people.first() == Some(&asker) {
            75
        } else {
            60
        };
        let turn = turn.id;
        let mut events: Vec<(i32, EventId)> = Vec::new();
        for event in between {
            let worth = if event.id == first.id || event.id == turn {
                KEY
            } else {
                KEY - 4
            };
            events.push((worth, event.id));
            if gave(event) || refused(event) {
                let need = self.cause(event, |k| {
                    matches!(k, EventKind::HouseBurned | EventKind::HouseholdShort { .. })
                });
                events.extend(need.map(|n| {
                    let burned = n.kind == EventKind::HouseBurned;
                    (if burned { KEY - 1 } else { 3 }, n.id)
                }));
                weight += 10 * i32::from(event.kind == EventKind::Sheltered);
            }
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
        Some(Plot {
            kind: StoryKind::Help,
            title: format!("{} at {}'s door", self.given(asker), self.given(giver)),
            people: vec![asker, giver],
            events,
            turn,
            ended,
            weight,
        })
    }

    fn idea(&self, passed_over: &Event) -> Option<Plot> {
        let [passed, followed] = passed_over.people[..] else {
            return None;
        };
        let came = self.cause(passed_over, |k| matches!(k, EventKind::IdeaCame { .. }))?;
        let mut events = vec![(KEY - 3, came.id), (KEY, passed_over.id)];
        let follows = |cause: EventId, is: fn(&EventKind) -> bool| {
            let later = self.world.events.iter().skip(cause.index() + 1);
            let mut later = later.filter(move |e| is(&e.kind) && e.causes.contains(&cause));
            later.next()
        };
        events.extend(follows(passed_over.id, |k| *k == EventKind::FellOut).map(|e| (4, e.id)));
        let begun = follows(came.id, |k| matches!(k, EventKind::WorkBegun { .. }))?;
        events.push((KEY - 2, begun.id));
        let mut ended = false;
        if let Some(done) = follows(begun.id, |k| matches!(k, EventKind::WorkFinished { .. })) {
            events.push((KEY - 1, done.id));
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
        let origin = self.event(person.origin);
        if matches!(origin.kind, EventKind::Born | EventKind::Arrived { .. }) {
            events.push((KEY - 3, origin.id));
        }
        let hunger = self.history(dead).filter(|e| e.id < died.id).filter(|e| {
            matches!(e.kind, EventKind::HouseholdShort { .. }) && died.tick - e.tick < 2 * YEAR
        });
        events.extend(hunger.last().map(|e| (KEY - 2, e.id)));
        let year = self.history(dead).filter(|e| died.tick - e.tick < YEAR);
        events.extend(
            year.filter(|e| e.kind == EventKind::FoodRefused)
                .map(|e| (KEY - 2, e.id)),
        );
        let parents = [person.mother, person.father].into_iter().flatten();
        let partner = self.history(dead).filter(|e| e.kind == EventKind::Married);
        let partner: Vec<PersonId> = partner.flat_map(|e| e.people.clone()).collect();
        let close = parents.chain(partner.into_iter().filter(|p| *p != dead));
        let mut ended = true;
        for kin in close.take(2) {
            people.push(kin);
            for event in self.history(kin) {
                let after = event.id > died.id;
                let worth = match event.kind {
                    EventKind::Married => 6,
                    EventKind::Left { .. } if after => 5,
                    EventKind::Returned { .. } if after => 5,
                    EventKind::HouseholdFed if after => 2,
                    EventKind::Died { .. } if !event.approximate => 4,
                    _ => continue,
                };
                events.push((worth, event.id));
            }
            ended &= !self.world.person(kin).is_resident();
        }
        Some(Plot {
            kind: StoryKind::Hunger,
            title: format!("The hunger year of {}", self.given(dead)),
            people,
            events,
            turn: died.id,
            ended,
            weight: 45,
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
    /// Whether the last two events were on one day.
    same_day: bool,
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
            _ if passed <= MONTH => "Within the month".to_string(),
            _ if passed < 6 * MONTH && season == season_name(before) => {
                format!("Later that {season}")
            }
            _ if passed < 6 * MONTH && date.year != Date::at(before).year => {
                format!("The next {season}")
            }
            _ if passed < 6 * MONTH => format!("That {season}"),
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
        let ties = self.world.ties.as_ref();
        let temper = ties.and_then(|t| t.nature(p).traits().next());
        let temper = temper.filter(|_| age >= 14);
        match temper.map(Trait::name) {
            Some(temper) => format!("{}, {temper} and {age} years old,", person.name()),
            None => format!("{}, {age} years old,", person.name()),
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
                let (a, b) = (self.who(a, t), self.whom(b, t));
                if child {
                    format!("{a} cast out {b} for it")
                } else if died {
                    format!("{a} gave the blame for that death to {b}")
                } else {
                    format!("{a} would not forgive {b}")
                }
            }
            (EventKind::FeudBegan { .. }, Some(a), Some(b)) => {
                let (a, b) = (self.who(a, t), self.whom(b, t));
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
                FeudEnd::Marriage => "that wedding ended the feud".to_string(),
                FeudEnd::Hardship => {
                    "the same hardship struck both houses, and they let the feud be".to_string()
                }
                FeudEnd::Gift => "that help in need ended the feud".to_string(),
                FeudEnd::HouseEnded => {
                    "the feud was over, for one side had nobody left to carry it".to_string()
                }
                FeudEnd::Forgiven => "one forgave, and that ended the feud".to_string(),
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
                let of = child.map_or(String::new(), |p| {
                    format!(", child of {},", self.whom(p, t))
                });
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
            (EventKind::HarvestDone { .. }, ..) => self.together("brought in the harvest", t),
            (EventKind::FoodWon { source, .. }, ..) => {
                let what = match source {
                    FoodSource::Game => "hunted",
                    FoodSource::Fish => "fished",
                    FoodSource::Herd => "kept the herds",
                    FoodSource::Nuts | FoodSource::Dates => "gathered",
                };
                self.together(what, t)
            }
            (EventKind::WorkFinished { work, .. }, ..) if self.plot.kind != StoryKind::Idea => {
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
