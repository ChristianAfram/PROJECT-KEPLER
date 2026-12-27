//! Ore in the hills, by the rule of bonds that is still on trial, and the silver that
//! hands dig out of it.
//!
//! By that rule nobody beyond the planet buys or sells anything, so all silver but the
//! purses of the first villages comes out of the ground, and there is only so much of
//! it. Where a village stands on ore, those who work at a craft dig for as long as
//! nobody wants what they make and it feeds them, and get less for a day the less is
//! left. A little of all silver is worn away or lost each year.
//!
//! So it is scarce in one place and common in another, and what everything costs in a
//! village follows how much of it there is: 120 days of food for each head buy at the
//! normal price. What the store does not need is shared by those who filled it, and
//! what found nothing to buy at a fair is paid to neighbours.
//!
//! `approximate`: prices are whole pence, so where silver is very scarce they move in
//! steps of a tenth and more, and they fall to a twentieth of the normal at most. Where
//! ore lies follows from how high and steep the land is, not from its rock, and all
//! lodes hold as much. A village that somebody looks at does not dig, knows only normal
//! prices and still deals beyond the map, as a valley alone does.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Continent;
use super::goods::Fair;
use crate::coarse::goods::MINUTES_A_DAY;
use crate::dice::Dice;
use crate::planet::{Planet, SiteId};

/// Of all places, those that stand on ore.
const PLACES: f64 = 0.05;
/// Metres above the sea from which on there is any.
const HILLS_M: f64 = 300.0;
/// Pence in a lode.
const LODE: i64 = 30_000_000;
/// Pence that a hand digs out in a day while it is full.
const PENCE_A_DAY: f64 = 300.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lode {
    /// Pence, at first and now.
    pub full: i64,
    pub left: i64,
    /// Dug out since the last turn of the year.
    year: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Silver {
    pub lodes: BTreeMap<SiteId, Lode>,
}

impl Silver {
    pub(super) fn of(planet: &Planet) -> Self {
        let sites = planet.all_sites();
        let mut hills: Vec<(f64, SiteId)> = Vec::new();
        for site in sites {
            let (height, steep) = (
                planet.height[site.cell.index()],
                planet.steep[site.cell.index()],
            );
            if height > HILLS_M && steep > 0.0 {
                // Whoever has the greatest of these is drawn as often as it is steep.
                let luck = Dice::new(planet.seed, "ore", site.id.0.into()).unit();
                hills.push(((1.0 - luck).ln() / (steep * steep), site.id));
            }
        }
        hills.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        hills.truncate((sites.len() as f64 * PLACES).ceil() as usize);
        let lode = Lode {
            full: LODE,
            left: LODE,
            year: 0,
        };
        Self {
            lodes: hills.into_iter().map(|(_, id)| (id, lode)).collect(),
        }
    }

    /// Pence that were ever dug out.
    pub fn dug(&self) -> i64 {
        self.lodes.values().map(|l| l.full - l.left).sum()
    }
}

impl Continent {
    pub fn silver(&self) -> &Silver {
        &self.silver
    }

    /// What was made since the last fair and did not sell was never made: they dug.
    pub(super) fn dig(&mut self, fair: &Fair) {
        for (site, lode) in &mut self.silver.lodes {
            let Some(id) = self.at.get(site) else {
                continue;
            };
            let Some((minutes, living)) = fair.unsold(*id) else {
                continue;
            };
            let share = lode.left as f64 / lode.full as f64;
            let pay = PENCE_A_DAY * share.sqrt() / MINUTES_A_DAY as f64;
            if pay < living {
                continue;
            }
            let pence = ((minutes * pay) as i64).min(lode.left);
            let village = self.villages.get_mut(*id);
            if let Some(counts) = village.and_then(|v| v.counted_mut()) {
                counts.mine(pence);
                lode.left -= pence;
                lode.year += pence;
            }
        }
    }

    pub(super) fn tell_silver(&mut self) {
        for (site, lode) in &mut self.silver.lodes {
            let pence = std::mem::take(&mut lode.year);
            let village = self.at.get(site).and_then(|id| self.villages.get_mut(*id));
            if let Some(counts) = village.and_then(|v| v.counted_mut())
                && pence > 0
            {
                counts.tell_mined(pence, lode.left * 100 / lode.full);
            }
        }
    }

    /// That all silver came out of the ground, and that nobody dealt beyond the map. Of
    /// use only while nobody has looked or used a power.
    pub(super) fn audit_silver(&self) -> Vec<String> {
        if !self.villages.rules.bonds || !self.villages.orders().is_empty() {
            return Vec::new();
        }
        let (mut mined, mut wrong) = (0, Vec::new());
        for counts in self.villages().iter().filter_map(|v| v.counted()) {
            let (food, money) = (&counts.food, &counts.money);
            mined += counts.silver.mined;
            if (food.sold, food.bought, money.earned) != (0, 0, counts.silver.mined) {
                wrong.push(format!("{food:?} and {money:?} came from beyond the map"));
            }
        }
        if mined != self.silver.dug() {
            wrong.push(format!(
                "{mined} pence were got out of the ground, and {} dug",
                self.silver.dug()
            ));
        }
        wrong
    }
}
