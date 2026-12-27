//! How a far village comes to know a craft and forgets it, once a year, and what it
//! then thinks of building. The rule is told in [`crate::ages::crafts`].

use super::log::Told;
use super::numbers::works::PEOPLE_PER_WORK;
use super::{Counts, Lived};
use crate::ages::crafts::{
    Board, Crafts, FORGOTTEN, Known, MANY_LOADS, NEVER, SPOILED_PERCENT, SUPPLIED, UNSHOWN, Via,
    Weights, at_hand, usual_need,
};
use crate::clock::{Tick, YEAR};
use crate::continent::trade::LOAD_G;
use crate::customs::Lesson;
use crate::events::FoodSource;
use crate::ids::{EventId, SettlementId};
use crate::planet::lode::{Thing, Things};
use crate::settlements::Cited;
use crate::works::{Gains, Work, WorkKind};

/// People without whom no wall is built, and among whom nobody knows all.
const CROWD: i64 = 150;
const THRONG: i64 = 300;
/// Grams a minute that a hand in a boat brings home from beyond the shallows.
const CATCH_G_PER_MIN: i64 = 7;
/// What of a story is cited.
const CITED: usize = 3;
/// As long as anything speaks for a craft.
const MEMORY: Tick = 12 * YEAR;
/// Years in which a new craft gets its first work, if it ever does.
const WAITS: u8 = 12;

/// A craft that somebody saw elsewhere and that is needed here.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen {
    pub craft: WorkKind,
    pub at: SettlementId,
    pub via: Via,
    /// The load or the arrival, and the need.
    pub because: [EventId; 2],
}

/// What the ways give a village.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Roads {
    pub path: bool,
    pub meeting: bool,
}

/// Something remembered that speaks for a craft.
struct Spoken {
    weight: i64,
    tick: Tick,
    event: EventId,
    lived: Lived,
}

impl Counts {
    /// What this village knows, by the rule of crafts.
    pub fn crafts(&self) -> Option<&Crafts> {
        self.crafts.as_deref()
    }

    /// The first ones know nothing yet. Founders bring what their mother village uses.
    pub(crate) fn begin_crafts(&mut self, mut crafts: Crafts) {
        if !crafts.known.is_empty() {
            let told = Told::CraftsBrought {
                crafts: crafts.known,
            };
            let event = self.tell(told, &[EventId(0)]);
            for craft in crafts.known.iter() {
                crafts.events[craft as usize] = event;
            }
        }
        crafts.read = self.log.entries().len() as u32;
        self.rules.crafts = true;
        self.crafts = Some(Box::new(crafts));
    }

    /// Of the works of which kinds one stands here, and what is dug for them.
    pub(crate) fn board(&self) -> Board {
        let mut uses = Known::default();
        for work in self.works.standing() {
            uses.add(work.kind);
        }
        let mut digs = Things::default();
        if let Some(crafts) = &self.crafts {
            for (thing, craft) in DUG {
                digs.set(thing, uses.has(craft) && crafts.lode.has(thing));
            }
        }
        Board { uses, digs }
    }

    /// How much of what is remembered speaks for each craft, by its number.
    pub fn needs(&self) -> [i64; 16] {
        self.what_speaks(&[-1; 16], &[])
    }

    /// What people here remember that can speak for something, latest last.
    pub fn remembers(&self) -> Vec<EventId> {
        let events = self.remembered().map(|(_, _, event)| event);
        events.filter(|e| *e != self.origin).collect()
    }

    /// For a test of the rule: the village lives as if these had never been, as far as
    /// its crafts go.
    pub(crate) fn forget_for_crafts(&mut self, events: &[EventId]) {
        if let Some(crafts) = &mut self.crafts {
            crafts.forgotten = events.to_vec();
        }
    }

    /// Somebody looks who knows of no crafts: what they cannot be shown is kept.
    pub(crate) fn lay_aside(&mut self) -> Option<(Crafts, Vec<Work>)> {
        let crafts = self.crafts.take()?;
        let of_all = |w: &Work| w.kind.is_of_all();
        let (shown, works) = std::mem::take(&mut self.works.built)
            .into_iter()
            .partition(of_all);
        self.works.built = shown;
        self.works.idea = self.works.idea.filter(|i| i.kind.is_of_all());
        Some((*crafts, works))
    }

    /// Nobody looks any more. What was told of it before is told elsewhere now.
    pub(crate) fn take_back(&mut self, mut crafts: Crafts, works: Vec<Work>) {
        let origin = self.origin;
        let kept = works.into_iter().map(|work| Work {
            begun: origin,
            event: origin,
            ..work
        });
        self.works.built.extend(kept);
        crafts.events = crafts.events.map(|_| origin);
        crafts.supply = [None; 2];
        crafts.read = self.log.entries().len() as u32;
        self.rules.crafts = true;
        self.crafts = Some(Box::new(crafts));
    }

    // ---- the turn of a year --------------------------------------------------

    /// Forget, find, and tell what was seen elsewhere and is needed here.
    pub(crate) fn turn_crafts(&mut self, board: &[Board], roads: Roads) -> Vec<Seen> {
        let Some(mut crafts) = self.crafts.take() else {
            return Vec::new();
        };
        let met = self.met(crafts.read);
        self.take_stock(&mut crafts, &met, board, roads);
        self.forget_crafts(&mut crafts);
        let seen = self.find_crafts(&mut crafts, &met, board);
        crafts.read = self.log.entries().len() as u32;
        self.crafts = Some(crafts);
        seen
    }

    /// Whom it had to do with since then, and by what event.
    fn met(&mut self, since: u32) -> Vec<(SettlementId, Via, EventId)> {
        let mut met = Vec::new();
        let (mut kg, mut last) = (0, None);
        for (n, entry) in self.log.entries().iter().enumerate().skip(since as usize) {
            let event = EventId(n as u32);
            match entry.told {
                Told::LoadsCame {
                    sent: far, kg: k, ..
                }
                | Told::LoadsSent {
                    called_by: far,
                    kg: k,
                    ..
                } => {
                    met.push((far.home, Via::Loads, event));
                    kg += i64::from(k);
                    last = Some(event);
                }
                Told::CameFrom { sent, .. } => met.push((sent.home, Via::Newcomers, event)),
                Told::WedHere { heads, first } => {
                    let who = (first..first + u32::from(heads)).map(|n| super::UNSEEN | n);
                    let homes = who.filter_map(|n| self.incomer(n));
                    met.extend(homes.map(|w| (w.village, Via::Marriage, event)));
                }
                _ => {}
            }
        }
        if let Some(event) = last.filter(|_| kg >= MANY_LOADS * LOAD_G / 1000) {
            self.live_through(Lived::ManyLoads, event);
        }
        met
    }

    /// What is at hand this year.
    fn take_stock(
        &self,
        crafts: &mut Crafts,
        met: &[(SettlementId, Via, EventId)],
        board: &[Board],
        roads: Roads,
    ) {
        let heads = self.heads();
        let livings = self.homeland.profile().livings.iter();
        let mut things = crafts.lode;
        let mut livings = livings.map(|l| l.source);
        let herd = things.has(Thing::Herd) || livings.any(|s| s == FoodSource::Herd);
        things.set(Thing::Herd, herd);
        things.set(Thing::Path, roads.path);
        things.set(Thing::Meeting, roads.meeting);
        things.set(Thing::Crowd, heads >= CROWD);
        things.set(Thing::Throng, heads >= THRONG);
        for ((thing, _), supply) in DUG.into_iter().zip(&mut crafts.supply) {
            let came = met.iter().rev().find(|(from, via, event)| {
                let sent = || self.log.get(*event).map(|e| e.told);
                *via == Via::Loads
                    && !crafts.forgotten.contains(event)
                    && board.get(from.index()).is_some_and(|b| b.digs.has(thing))
                    && matches!(sent(), Some(Told::LoadsCame { .. }))
            });
            *supply = match (came, *supply) {
                (Some((_, _, event)), _) => Some((*event, 0)),
                (None, Some((event, years))) => Some((event, years.saturating_add(1))),
                (None, None) => None,
            };
            if supply.is_some_and(|(_, years)| years < SUPPLIED) {
                things.set(thing, true);
            }
        }
        crafts.things = things;
        let year = (self.tick / YEAR) as u16;
        for craft in WorkKind::EVERY {
            let able = &mut crafts.able[craft as usize];
            if at_hand(craft, things).is_none() {
                *able = NEVER;
            } else if *able == NEVER {
                *able = year;
            }
        }
    }

    fn forget_crafts(&mut self, crafts: &mut Crafts) {
        for work in &self.works.built {
            let n = work.kind as usize;
            if work.stands() && !crafts.known.has(work.kind) {
                // A god sent somebody a dream of it.
                crafts.known.add(work.kind);
                crafts.events[n] = work.event;
            }
        }
        for craft in crafts.known.iter() {
            let n = craft as usize;
            let mut built = self.works.built.iter().rev().filter(|w| w.kind == craft);
            if built.clone().any(|w| w.stands()) {
                crafts.idle[n] = 0;
                continue;
            }
            crafts.idle[n] += 1;
            if crafts.idle[n] < FORGOTTEN {
                continue;
            }
            // The ruin, or nothing but that they came to know it and never built one since.
            let known = crafts.events[n];
            let told = |e: EventId| self.log.get(e).map_or(0, |e| e.tick());
            let ruin = built.next().map(|w| w.event);
            let ruin = ruin.filter(|r| told(*r) >= told(known));
            let because = ruin.unwrap_or(known);
            let event = self.tell(Told::CraftLost { craft }, &[because]);
            crafts.known.remove(craft);
            crafts.events[n] = event;
            crafts.idle[n] = 0;
        }
    }

    fn find_crafts(
        &mut self,
        crafts: &mut Crafts,
        met: &[(SettlementId, Via, EventId)],
        board: &[Board],
    ) -> Vec<Seen> {
        let since = WorkKind::EVERY.map(|craft| {
            // Whatever came before the loss was of no use to keep it.
            let lost = self.log.get(crafts.events[craft as usize]);
            let lost = lost.filter(|e| matches!(e.told, Told::CraftLost { .. }));
            lost.map_or(-1, |e| e.tick())
        });
        let speaks = self.what_speaks(&since, &crafts.forgotten);
        let mut seen: Vec<(i64, Seen)> = Vec::new();
        for craft in WorkKind::EVERY {
            let (n, need) = (craft as usize, usual_need(craft));
            if crafts.known.has(craft) || speaks[n] < need {
                continue;
            }
            let Some(thing) = at_hand(craft, crafts.things) else {
                continue;
            };
            let because = || self.why_craft(craft, since[n], &crafts.forgotten);
            let shown = met.iter().rev().find(|(from, _, _)| {
                let there = board.get(from.index());
                there.is_some_and(|b| b.uses.has(craft))
            });
            if let Some((at, via, event)) = shown {
                let need = because().first().map_or(*event, |s| s.event);
                let because = [*event, need];
                let (at, via) = (*at, *via);
                let what = Seen {
                    craft,
                    at,
                    via,
                    because,
                };
                seen.push((speaks[n] * 1000 / usual_need(craft), what));
            } else if speaks[n] >= UNSHOWN * need {
                // Only what came after there was something to make it of, this year too.
                let able = (Tick::from(crafts.able[n]) - 1) * YEAR;
                let because = self.why_craft(craft, since[n].max(able), &crafts.forgotten);
                let weight: i64 = because.iter().map(|s| s.weight).sum();
                let first = because.first().filter(|_| weight >= UNSHOWN * need);
                let Some(first) = first else {
                    continue;
                };
                let of_it = because.iter().filter(|s| s.lived == first.lived);
                let told = Told::CraftFound {
                    craft,
                    thing,
                    lived: first.lived,
                    years: of_it.count() as u8,
                };
                let supply = DUG.iter().position(|(t, _)| *t == thing);
                let supply = supply.filter(|_| !crafts.lode.has(thing));
                let load = supply.and_then(|n| crafts.supply[n]).map(|s| s.0);
                let memories = CITED - load.iter().count();
                let mut cited: Vec<EventId> =
                    because.iter().take(memories).map(|s| s.event).collect();
                cited.extend(load);
                crafts.events[n] = self.tell(told, &cited);
                crafts.known.add(craft);
                crafts.idle[n] = 0;
            }
        }
        // What is needed most, as long as there are hands to keep it. What was learnt
        // lately and is not built yet will want some, too.
        let waits = crafts.known.iter().filter(|c| {
            let idle = crafts.idle[*c as usize];
            idle < WAITS && self.works.standing().all(|w| w.kind != *c)
        });
        let kept = self.works.standing().count() + waits.count();
        let room = (self.heads() as usize / PEOPLE_PER_WORK).saturating_sub(kept);
        seen.sort_by_key(|(share, s)| (-share, s.craft));
        seen.into_iter().take(room).map(|(_, seen)| seen).collect()
    }

    /// Somebody saw it at `by`, and they make it here now.
    pub(crate) fn take_up(&mut self, seen: &Seen, by: Cited) {
        let (craft, via) = (seen.craft, seen.via);
        let event = self.tell(Told::CraftShown { craft, by, via }, &seen.because);
        if let Some(crafts) = &mut self.crafts {
            crafts.known.add(craft);
            crafts.events[craft as usize] = event;
            crafts.idle[craft as usize] = 0;
            crafts.read = self.log.entries().len() as u32;
        }
    }

    /// What is remembered, customs first, each latest last.
    fn remembered(&self) -> impl Iterator<Item = (Lived, Tick, EventId)> + '_ {
        let learnt = self.customs.memories.iter();
        let learnt = learnt.map(|m| (Lived::Learnt(m.lesson), m.tick, m.event));
        learnt.chain(self.lived.iter().copied())
    }

    /// By craft, how much of what was lived through since then speaks for it.
    fn what_speaks(&self, since: &[Tick; 16], forgotten: &[EventId]) -> [i64; 16] {
        let weights = Weights::get();
        let mut sums = [0; 16];
        for (lived, tick, event) in self.remembered() {
            if !forgotten.is_empty() && forgotten.contains(&event) {
                continue;
            }
            for (craft, weight) in weights.of(lived) {
                if tick > since[*craft] {
                    sums[*craft] += weight;
                }
            }
        }
        sums
    }

    /// The same for one, one by one, the heaviest first and the latest of those. Only
    /// what can be cited: what was lived through while somebody looked, or is not told
    /// yet, has no event here but the beginning, and what has not changed for longer than
    /// people remember is no news.
    fn why_craft(&self, craft: WorkKind, since: Tick, forgotten: &[EventId]) -> Vec<Spoken> {
        let weights = Weights::get();
        let all = self.remembered().filter_map(|(lived, tick, event)| {
            let mut of = weights.of(lived).iter();
            let (_, weight) = *of.find(|(n, _)| *n == craft as usize)?;
            let told = self.log.get(event).map_or(0, |e| e.tick());
            let can_be_cited =
                event != self.origin && told > self.tick - MEMORY && !forgotten.contains(&event);
            (tick > since && can_be_cited).then_some(Spoken {
                weight,
                tick,
                event,
                lived,
            })
        });
        let mut all: Vec<Spoken> = all.collect();
        all.sort_by_key(|s| (-s.weight, -s.tick));
        all
    }

    // ---- what is built ---------------------------------------------------------

    /// Whether what a work here is made of has run out.
    pub(super) fn lacks_for(&self, kind: WorkKind) -> bool {
        let crafts = self.crafts.as_ref();
        crafts.is_some_and(|c| at_hand(kind, c.things).is_none())
    }

    /// The last load that would have to come again for this, if one did once.
    pub(super) fn failed_way(&self, kind: WorkKind) -> Option<EventId> {
        let crafts = self.crafts.as_ref()?;
        let n = DUG.iter().position(|(_, craft)| *craft == kind)?;
        crafts.supply[n].map(|s| s.0)
    }

    pub(super) fn thought_of_craft(&self, kind: WorkKind) -> Tick {
        match self.thought_of.get(kind as usize) {
            Some(tick) => *tick,
            None => {
                let crafts = self.crafts.as_ref();
                crafts.map_or(-1, |c| c.thought_of[kind as usize - self.thought_of.len()])
            }
        }
    }

    pub(super) fn think_of(&mut self, kind: WorkKind, now: Tick) {
        let old = self.thought_of.len();
        match self.thought_of.get_mut(kind as usize) {
            Some(tick) => *tick = now,
            None => {
                if let Some(crafts) = &mut self.crafts {
                    crafts.thought_of[kind as usize - old] = now;
                }
            }
        }
    }

    /// What it would build next of what it knows, and why.
    pub(super) fn next_craft(&self) -> Option<(WorkKind, Vec<EventId>)> {
        let crafts = self.crafts.as_ref()?;
        let since = WorkKind::EVERY.map(|kind| self.thought_of_craft(kind));
        let speaks = self.what_speaks(&since, &[]);
        let mut best: Option<(i64, WorkKind)> = None;
        for kind in WorkKind::EVERY {
            let share = speaks[kind as usize] * 1000 / usual_need(kind);
            if share >= 1000
                && best.is_none_or(|b| share > b.0)
                && crafts.can_make(kind)
                && self.can_have(kind)
            {
                best = Some((share, kind));
            }
        }
        let (_, kind) = best?;
        let why = self.why_craft(kind, since[kind as usize], &[]);
        let mut because: Vec<EventId> = why.iter().take(CITED - 1).map(|s| s.event).collect();
        because.push(crafts.events[kind as usize]);
        Some((kind, because))
    }

    // ---- what it changes -------------------------------------------------------

    /// Whoever has time to spare goes out in the boats.
    pub(super) fn go_out(&mut self, minutes: &[i64; 6], gains: &Gains) {
        let Some(crafts) = &mut self.crafts else {
            return;
        };
        // No boat goes out into the ice.
        if gains.boats == 0 || self.sky.mean_mc < 0 {
            return;
        }
        let spare: i64 = minutes[..4].iter().sum();
        let grams = spare.clamp(0, gains.boats) * CATCH_G_PER_MIN;
        crafts.fished += grams;
        self.market.store_g += grams;
        self.market.this_month += grams;
        self.food.won += grams;
    }

    /// At the end of a year: what the boats brought, and whether much was spoiled.
    pub(super) fn close_crafts(&mut self, eaten: i64, spoiled: i64, kept: EventId) {
        let Some(crafts) = &mut self.crafts else {
            return;
        };
        let grams = std::mem::take(&mut crafts.fished);
        if spoiled * 100 >= eaten * SPOILED_PERCENT {
            self.live_through(Lived::StoreSpoiled, kept);
        }
        if grams > 0 {
            let boats = self.works.built.iter();
            let boats = boats
                .filter(|w| w.kind == WorkKind::Boatyard)
                .map(|w| w.event);
            let because: Vec<EventId> = boats.collect();
            let kg = (grams / 1000) as u32;
            self.tell(Told::BoatsWon { kg }, &because);
        }
    }

    /// Children who died and orphans who were taken in are told at the end of the year.
    /// By the rule of crafts that is what they are remembered by from then on.
    pub(super) fn remember_by(&mut self, event: EventId) {
        let (told, origin) = (self.log.get(event).map(|e| e.told), self.origin);
        match told.filter(|_| self.crafts.is_some()) {
            Some(Told::Died { .. }) => {
                let children = self.lived.iter_mut().filter(|l| l.0 == Lived::ChildDied);
                children.filter(|l| l.2 == origin).for_each(|l| l.2 = event);
            }
            Some(Told::TakenIn { .. }) => {
                let alone = self.customs.memories.iter_mut();
                let alone = alone.filter(|m| m.lesson == Lesson::LeftAlone && m.event == origin);
                alone.for_each(|m| m.event = event);
            }
            _ => {}
        }
    }

    /// Something happened of which only crafts are made.
    pub(super) fn note_for_crafts(&mut self, lived: Lived, event: EventId) {
        if self.crafts.is_some() {
            self.live_through(lived, event);
        }
    }
}

/// What can come by road, and for which craft.
const DUG: [(Thing, WorkKind); 2] = [
    (Thing::Ore, WorkKind::Smithy),
    (Thing::Salt, WorkKind::SaltPans),
];
