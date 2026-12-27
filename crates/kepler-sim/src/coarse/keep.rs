//! A counted settlement in a file of a world of many. See [`crate::continent::keep`].
//!
//! What is written is taken apart field by field, with nothing left out by `..`: whoever
//! adds a field to [`Counts`] is told here to say how it is kept. If files without it
//! exist by then, it is a part with a new number.

use std::sync::Arc;

use super::found::Founding;
use super::goods::Wares;
use super::log::{Log, Told};
use super::look::{Began, Unwatched};
use super::sky::HERE;
use super::{Counts, Gone, Home, NOBODY, Soul, UNSEEN};
use crate::ages::crafts::Crafts;
use crate::clock::MONTH;
use crate::customs::CustomKind;
use crate::ids::EventId;
use crate::locale::Locale;
use crate::parts::{Parts, fill, put};
use crate::rules::Rules;
use crate::save::SaveError;
use crate::ties::Bonds;
use crate::world::World;

/// Numbers of parts. Those below 16 belong to [`crate::settlements`].
const BEGAN: u8 = 16;
const LAND: u8 = 17;
const VILLAGE: u8 = 18;
const PEOPLE: u8 = 19;
const LOG: u8 = 20;
const BELIEF: u8 = 21;
/// By the rules on trial. Not there where nobody lives by them.
const TRIED: u8 = 22;
/// Only where people have ties and nobody ever looked: else the world as it was left
/// has them.
const BONDS: u8 = 23;
/// Since version 12: by the rule of crafts.
const CRAFTS: u8 = 24;

impl Unwatched {
    /// All but the world as it was left, its founding and its locale, which the
    /// settlement keeps.
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        let Self {
            counts,
            left,
            began,
            bonds,
        } = self;
        let began = match began {
            Began::InTheWorld => 0u8,
            Began::First => 1,
            Began::Founded(_) => 2,
        };
        put(out, BEGAN, &began);
        if left.is_none() && *bonds == Bonds::On {
            put(out, BONDS, &true);
        }
        counts.write(out);
    }

    pub(crate) fn read(
        parts: &mut Parts,
        left: Option<World>,
        founding: Option<&Arc<Founding>>,
        locale: Option<Locale>,
    ) -> Result<Self, SaveError> {
        let began = match (parts.take::<u8>(BEGAN)?, founding) {
            (0, _) => Began::InTheWorld,
            (1, None) => Began::First,
            (2, Some(founding)) => Began::Founded(Arc::clone(founding)),
            _ => return Err(SaveError::Corrupt),
        };
        let own = parts.find(BONDS)?.unwrap_or(false);
        let bonds = match &left {
            Some(_) if own => return Err(SaveError::Corrupt),
            Some(world) => world.bonds(),
            None if own => Bonds::On,
            None => Bonds::Off,
        };
        let far = Self {
            counts: Counts::read(parts, locale)?,
            left: left.map(Box::new),
            began,
            bonds,
        };
        far.is_possible().then_some(far).ok_or(SaveError::Corrupt)
    }

    /// Every number by which the rest of the crate finds something has something.
    fn is_possible(&self) -> bool {
        let taken = self.counts.log.get(self.counts.origin).map(|e| e.told);
        let Some(Told::TakenOver { residents, homes }) = taken else {
            return false;
        };
        // Who was there before the counting began.
        let (people, houses, events) = match (&self.left, &self.began) {
            (Some(world), _) => (
                world.people.len(),
                world.households.len(),
                world.events.len(),
            ),
            (None, Began::Founded(founding)) => {
                (founding.people().count(), founding.homes.len(), 1)
            }
            (None, _) => (residents as usize, homes as usize, 1),
        };
        self.left.is_some() != matches!(self.began, Began::Founded(_) | Began::First)
            && self.counts.is_possible(people, houses, events)
    }
}

impl Counts {
    fn write(&self, out: &mut Vec<u8>) {
        let Self {
            seed,
            luck,
            homeland,
            tick,
            land,
            sky,
            waters,
            fields,
            stocks,
            market,
            homes,
            away,
            customs,
            works,
            lived,
            thought_of,
            moves,
            food,
            money,
            census,
            year,
            log,
            origin,
            flooded,
            since,
            numbered,
            nameless,
            incomers,
            fates,
            hours,
            site_minutes,
            need,
            hands,
            of_trade,
            loads,
            wares,
            crafts,
            rules,
            locale: _,
            belief,
        } = self;
        let place = (seed, luck, homeland, tick, since, origin);
        put(out, LAND, &(place, land, sky, waters, fields, stocks));
        let built = (customs, works, lived, thought_of, flooded);
        let worked = (hours, site_minutes);
        put(out, VILLAGE, &(market, food, money, loads, built, worked));
        let heads = (census, moves, year, numbered, nameless);
        let sums = (need, hands, of_trade);
        put(out, PEOPLE, &(homes, away, incomers, fates, heads, sums));
        fill(out, LOG, |out| log.pack(out));
        if let Some(belief) = belief {
            put(out, BELIEF, belief);
        }
        if let Some(crafts) = crafts {
            put(out, CRAFTS, crafts);
        }
        let tried = (wares, rules);
        if tried != (&Wares::default(), &Rules::default()) {
            put(out, TRIED, &tried);
        }
    }

    fn read(parts: &mut Parts, locale: Option<Locale>) -> Result<Self, SaveError> {
        let (place, land, sky, waters, fields, stocks) = parts.take(LAND)?;
        let (seed, luck, homeland, tick, since, origin) = place;
        let (market, food, money, loads, built, worked) = parts.take(VILLAGE)?;
        let (customs, works, lived, thought_of, flooded) = built;
        let (hours, site_minutes) = worked;
        let (homes, away, incomers, fates, heads, sums) = parts.take(PEOPLE)?;
        let (census, moves, year, numbered, nameless) = heads;
        let (need, hands, of_trade) = sums;
        let (wares, rules): (Wares, Rules) = parts.find(TRIED)?.unwrap_or_default();
        let crafts: Option<Box<Crafts>> = parts.find(CRAFTS)?;
        let rules = Rules {
            crafts: crafts.is_some(),
            ..rules
        };
        Ok(Self {
            seed,
            luck,
            homeland,
            tick,
            land,
            sky,
            waters,
            fields,
            stocks,
            market,
            homes,
            away,
            customs,
            works,
            lived,
            thought_of,
            moves,
            food,
            money,
            census,
            year,
            log: Log::unpack(parts.bytes(LOG).ok_or(SaveError::Corrupt)?)?,
            origin,
            flooded,
            since,
            numbered,
            nameless,
            incomers,
            fates,
            hours,
            site_minutes,
            need,
            hands,
            of_trade,
            loads,
            wares,
            crafts,
            rules,
            locale,
            belief: parts.find(BELIEF)?,
        })
    }

    /// `people`, `houses` and `events`: how many the world has that came before.
    fn is_possible(&self, people: usize, houses: usize, events: usize) -> bool {
        let told = self.log.entries().len();
        let event = |e: EventId| e.index() < told;
        let some = |e: Option<EventId>| e.is_none_or(event);
        // Of a held weather: here, or in the world that came before.
        let either = |e: EventId| match e.0 ^ HERE {
            here if here < HERE => event(EventId(here)),
            _ => e.index() < events,
        };
        let person = |id: u32| id >= UNSEEN || (id as usize) < people;
        let house = |id: u32| id == NOBODY || (id as usize) < houses;
        let (sky, market, customs, works) = (&self.sky, &self.market, &self.customs, &self.works);
        let forms = customs.held.iter().zip(CustomKind::ALL);
        let homes = |home: &Home| {
            let Home {
                house: seen,
                souls,
                pantry,
                purse,
                income: _,
                short_days: _,
                idle_days: _,
                short: _,
                workless: _,
                settled: _,
                moved: _,
                need: _,
                workers: _,
                hands: _,
            } = home;
            house(*seen) && *pantry >= 0 && *purse >= 0 && souls.iter().all(|s| person(s.id))
        };
        let gone = |gone: &Gone| {
            let Gone {
                house: seen,
                since: _,
                souls,
                purse,
            } = gone;
            house(*seen) && *purse >= 0 && souls.iter().all(|s: &Soul| person(s.id))
        };
        self.tick >= 0
            && self.tick % MONTH == 0
            && (0..=self.tick).contains(&self.since)
            && self.stocks.len() == self.homeland.profile().livings.len()
            && market.store_g >= 0
            && market.treasury >= 0
            && self.wares.orders >= 0
            && [sky.regime_event, market.band_event, market.haul]
                .into_iter()
                .all(event)
            && some(market.dear)
            && sky.turned.is_none_or(|(_, _, e)| event(e))
            && sky.held.iter().all(|h| either(h.event))
            && sky.forced_by.is_none_or(either)
            && self.fields.because.iter().copied().all(event)
            && (self.stocks.iter()).all(|s| some(s.scarce) && some(s.last_won))
            && forms.into_iter().all(|(c, k)| c.form.kind() == k)
            && customs.held.iter().all(|c| event(c.event))
            && (customs.memories.iter()).all(|m| event(m.event) && some(m.with))
            && (works.built.iter()).all(|w| event(w.begun) && event(w.event))
            && works.idea.is_none_or(|i| event(i.event))
            && works.burnt.iter().all(|b| event(b.event))
            && self.lived.iter().all(|(_, _, e)| event(*e))
            && self.moves.arrival.is_none_or(|(e, _)| event(e))
            && some(self.loads.came)
            && self.homes.iter().all(homes)
            && self.away.iter().chain(&self.fates.lost).all(gone)
            && (self.fates.deaths.iter()).all(|d| person(d.id) && some(d.event))
            && self.fates.ended.iter().all(|(h, _)| house(*h))
            && self.fates.moved.iter().all(|(p, ..)| person(*p))
            && (self.crafts.as_ref())
                .is_none_or(|c| c.cites().all(event) && c.read as usize <= told)
            && (self.belief.as_ref()).is_none_or(|b| b.reasons().all(event))
    }
}
