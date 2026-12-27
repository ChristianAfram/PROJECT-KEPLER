//! People who leave a village in need or without work go to another.
//!
//! At the end of each month every band on the road weighs the villages it has heard
//! of: how much food the work there buys, how many went short there in the last years,
//! who of home has gone there before, and the days of the way. It goes to the best one
//! that is better than home and has room for a house. If there is none it stays on the
//! road, founds a village with others or goes home.
//!
//! `approximate`: a band arrives in the month in which it decides. Nobody is watched
//! while people move: a village that somebody looks at keeps its own way of letting
//! people go and come.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Continent;
use crate::coarse::moves::{Draw, Prospect, Reason};
use crate::ids::SettlementId;
use crate::planet::ways::REACH_DAYS;
use crate::settlements::Cited;

/// Villages that people at home can tell of.
const HEARD_OF: usize = 24;
/// What a day more of the way takes off a place, as a share of its worth.
const DAY_COSTS: f64 = 0.05;
/// A place must be better than home by this share.
const BETTER_BY: f64 = 0.1;
/// What it is worth to know people there, and how many of them for half of it.
const KIN_WORTH: f64 = 0.4;
const KIN_HALF: f64 = 10.0;
/// Months over which people judge how safe a place is from hunger: as long as they
/// remember anything.
const REMEMBERED: i64 = 144;
/// Parts of a thousandth in which that is kept.
const FINE: i64 = 1000;

/// Those who ever went from one village to live in another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kin {
    pub heads: u32,
    /// When the last of them came there.
    pub last: Cited,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moves {
    /// By whence and whither.
    pub went: BTreeMap<(SettlementId, SettlementId), Kin>,
    /// By village: homes that went short, of a thousand and in parts of one, in the
    /// mean of the last years.
    short: Vec<Option<i64>>,
}

impl Moves {
    /// Whom it tells of.
    pub(super) fn villages(&self) -> impl Iterator<Item = SettlementId> + '_ {
        self.went.keys().flat_map(|(from, to)| [*from, *to])
    }

    pub(super) fn cited(&self) -> impl Iterator<Item = Cited> + '_ {
        self.went.values().map(|kin| kin.last)
    }
}

/// A village as others hear of it.
#[derive(Clone, Copy)]
struct Heard {
    now: Prospect,
    /// Homes that went short, of a thousand.
    short: i64,
}

impl Heard {
    /// Share of the homes that had enough.
    fn fed(&self) -> f64 {
        1.0 - self.short as f64 / 1000.0
    }
}

/// How much better a place is than another by each of [`Draw::ALL`], as logarithms.
fn better(there: &Heard, home: &Heard, kin: u32) -> [f64; 4] {
    let times = |a: f64, b: f64| (a.max(0.01) / b.max(0.01)).ln();
    let kin = f64::from(kin);
    [
        times(there.now.pay, home.now.pay),
        times(home.now.price, there.now.price),
        times(there.fed(), home.fed()),
        KIN_WORTH * kin / (kin + KIN_HALF),
    ]
}

impl Continent {
    pub fn moves(&self) -> &Moves {
        &self.moves
    }

    pub(super) fn find_places(&mut self) {
        self.remember_hunger();
        let mut heard = BTreeMap::new();
        for n in 0..self.villages().len() {
            let from = SettlementId(n as u32);
            let village = &self.villages()[n];
            if village.over.is_some() || !village.has_travellers() {
                continue;
            }
            // The last first, so that the places of the others stay what they are.
            for band in village.travellers().into_iter().rev() {
                if let Some((to, why)) = self.best_place(from, &mut heard) {
                    self.move_band(from, band, to, why);
                    heard.remove(&to);
                }
            }
            if let Some(village) = self.villages.get_mut(from) {
                village.come_back();
            }
        }
    }

    fn remember_hunger(&mut self) {
        let short = &mut self.moves.short;
        short.resize(self.villages.all().len(), None);
        for (mean, village) in short.iter_mut().zip(self.villages.all()) {
            let Some(now) = village.short_permille() else {
                *mean = None;
                continue;
            };
            let now = now * FINE;
            let was = mean.unwrap_or(now);
            *mean = Some(was + (now - was) / REMEMBERED);
        }
    }

    fn hear(&self, id: SettlementId) -> Option<Heard> {
        let short = self.moves.short.get(id.index()).copied().flatten()?;
        Some(Heard {
            now: self.villages()[id.index()].prospect()?,
            short: short / FINE,
        })
    }

    fn best_place(
        &self,
        from: SettlementId,
        heard: &mut BTreeMap<SettlementId, Option<Heard>>,
    ) -> Option<(SettlementId, Reason)> {
        let mut hear = |id: SettlementId| *heard.entry(id).or_insert_with(|| self.hear(id));
        let home = hear(from)?;
        let near = self
            .ways
            .neighbours(self.villages()[from.index()].site, REACH_DAYS);
        let mut best: Option<(f64, SettlementId, Draw, Heard)> = None;
        for (id, way) in near
            .iter()
            .filter_map(|n| Some((*self.at.get(&n.site)?, n.days)))
            .take(HEARD_OF)
        {
            let Some(there) = hear(id).filter(|h| h.now.has_room) else {
                continue;
            };
            let by = better(&there, &home, self.kin(from, id).map_or(0, |k| k.heads));
            let worth = by.iter().sum::<f64>() - DAY_COSTS * way;
            if worth < BETTER_BY || best.is_some_and(|b| b.0 >= worth) {
                continue;
            }
            let most = Draw::ALL.into_iter().zip(by);
            let most = most.max_by(|a, b| a.1.total_cmp(&b.1));
            best = most.map(|(draw, _)| (worth, id, draw, there));
        }
        let (_, to, draw, there) = best?;
        let kin = self.kin(from, to);
        let (here, there) = match draw {
            Draw::Work => (home.now.pay as u32, there.now.pay as u32),
            Draw::Food => (home.now.price as u32, there.now.price as u32),
            Draw::Safety => (home.short as u32, there.short as u32),
            Draw::Kin => (0, kin.map_or(0, |k| k.heads)),
        };
        let called_by = kin.filter(|_| draw == Draw::Kin).map(|k| k.last);
        let why = Reason {
            draw,
            here,
            there,
            called_by,
        };
        Some((to, why))
    }

    fn kin(&self, from: SettlementId, to: SettlementId) -> Option<&Kin> {
        self.moves.went.get(&(from, to))
    }

    fn move_band(
        &mut self,
        from: SettlementId,
        band: usize,
        to: SettlementId,
        mut why: Reason,
    ) -> Option<()> {
        let site = self.villages()[to.index()].site;
        let land = self.planet.site(site)?.homeland;
        if why.called_by.is_none() {
            why.called_by = self.villages.get_mut(to)?.why_come(why.draw);
        }
        let home = self.villages.get_mut(from)?;
        let (party, creed, sent) = home.send_on(band, (to, land), &why)?;
        let heads = party.people.len() as u32;
        let village = self.villages.get_mut(to)?;
        let last = village.take_in_band(party, creed.as_ref(), sent, why.draw)?;
        let kin = self.moves.went.entry((from, to));
        let kin = kin.or_insert(Kin { heads: 0, last });
        (kin.heads, kin.last) = (kin.heads + heads, last);
        if self.villages.rules.bonds {
            self.note_kin(from, to, heads, last);
        }
        Some(())
    }
}
