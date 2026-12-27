//! Loads of food between villages, and the ways that grow under them.
//!
//! At the end of each month a village where food is dear is sold some by its
//! neighbours: as much as still pays for the days of the way once it is gone from the
//! one and has come to the other, so that dear years are shared. The village where it
//! is dearest is served first, and buys where food and way together cost least. By the
//! rule of bonds food need not be dear for that, only cheaper elsewhere. Nobody
//! sends anything for any other reason: a village that is hungry and has no money gets
//! nothing.
//!
//! Once a year [`Ways::reckon`](crate::planet::ways::Ways::reckon) tells what the loads
//! made of the ways, and where so many cross a river that a bridge would pay for
//! itself, the two villages that send most over it build one.
//!
//! `approximate`: loads are there on the day they leave, since no way is longer than a
//! few days. A bridge stands the day it is paid for. No loads go by boat yet.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Continent;
use crate::clock::Tick;
use crate::ids::SettlementId;
use crate::planet::ways::{Grade, Link, Pair, REACH_DAYS};
use crate::settlements::{Cited, Settlement};
use crate::systems::economy::{Outlook, PRICE_MIN};
use crate::world::BASE_PRICE;

/// What one driver takes along on five beasts, grams.
pub const LOAD_G: i64 = 500_000;
/// What a load costs for a day of the way, there and back: a driver and five beasts eat
/// a tenth of what they carry on it. On the long roads between lands it is far less, for
/// there the beasts live on the grass by the way.
const PENCE_PER_LOAD_DAY: f64 = 4_000.0;
/// The same where a road leads all the way: two beasts before a cart draw what five
/// carry.
const PENCE_BY_CART: f64 = 2_000.0;
/// Days in a month that all drivers and beasts of a village are on the way together.
const DRIVING_DAYS: f64 = 60.0;
/// Most of its treasury that a village spends on food in a month, percent: as those do
/// who live by what traders bring. Its people buy the food from the store.
const PURSE_PERCENT: i64 = 40;
/// Years in which a bridge must have paid for itself.
const REPAID_YEARS: f64 = 40.0;
/// Whoever pays for a bridge must have so many times its share.
const PURSES: i64 = 3;

/// So many loads from one village to another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deal {
    pub grams: i64,
    /// Pence a kilogram, the way included.
    pub ask: i64,
    /// Of the way there.
    pub days: f64,
    /// Whether a road leads all the way.
    pub by_cart: bool,
    /// How dear all is where the drivers live, of 1000.
    pub level: i64,
}

impl Deal {
    pub fn loads(&self) -> i64 {
        self.grams / LOAD_G
    }

    pub fn pence(&self) -> i64 {
        self.grams * self.ask / 1000
    }

    pub(crate) fn wages(&self) -> i64 {
        let pence = self.loads() as f64 * self.days * load_day(self.by_cart);
        (pence * self.level as f64 / 1000.0) as i64
    }

    pub(crate) fn kg(&self) -> u32 {
        (self.grams / 1000) as u32
    }
}

/// All that ever went from one village to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dealt {
    pub loads: i64,
    pub grams: i64,
    pub pence: i64,
    /// When the last ones were sent.
    pub last: Cited,
}

/// A way became better or worse.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    pub tick: Tick,
    pub link: Link,
    pub from: Grade,
    pub to: Grade,
    /// The last loads of those who sent most over it that year. None: nobody goes
    /// there any more, since `last_used`.
    pub by: Vec<Cited>,
    pub last_used: Tick,
}

/// A bridge that two villages paid for, and when each told of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bridge {
    pub tick: Tick,
    pub link: Link,
    pub pence: i64,
    pub by: [Cited; 2],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Trade {
    /// By who sent and who got them.
    pub dealt: BTreeMap<(SettlementId, SettlementId), Dealt>,
    pub turns: Vec<Turn>,
    pub bridges: Vec<Bridge>,
}

pub(super) fn load_day(by_cart: bool) -> f64 {
    if by_cart {
        PENCE_BY_CART
    } else {
        PENCE_PER_LOAD_DAY
    }
}

/// What the way adds to a kilogram, by what the drivers eat and earn at home.
fn way_costs(way: Way, level: i64) -> f64 {
    way.days * load_day(way.by_cart) / (LOAD_G / 1000) as f64 * level as f64 / 1000.0
}

/// The way from one village to another as it is now.
#[derive(Clone, Copy)]
struct Way {
    days: f64,
    by_cart: bool,
}

/// The last of `1..=most` for which this holds, if it holds for all before it, or 0.
fn last_that(most: i64, holds: impl Fn(&i64) -> bool) -> i64 {
    let (mut yes, mut no) = (0, most + 1);
    while no - yes > 1 {
        let middle = i64::midpoint(yes, no);
        if holds(&middle) {
            yes = middle;
        } else {
            no = middle;
        }
    }
    yes
}

impl Continent {
    pub fn trade(&self) -> &Trade {
        &self.trade
    }

    /// Loads of a month. Whoever sees the stores knows what food will come to cost
    /// before it does.
    pub(super) fn send_loads(&mut self) {
        let living = |v: &Settlement| v.over.is_none().then(|| v.outlook());
        let mut outlooks: Vec<_> = self.villages().iter().map(living).collect();
        let of = |o: &Option<Outlook>| o.as_ref().map_or(BASE_PRICE, |o| o.worth(0));
        let worth: Vec<i64> = outlooks.iter().map(of).collect();
        // By the rule of bonds whoever can get it cheaper from others buys, dear or not.
        let from = if self.villages.rules.bonds {
            0
        } else {
            BASE_PRICE
        };
        let dear = worth.iter().zip(0..).filter(|(w, _)| **w > from);
        let mut dear: Vec<_> = dear.map(|(w, n)| (-w, SettlementId(n))).collect();
        dear.sort_unstable();
        let mut days_left = vec![DRIVING_DAYS; worth.len()];
        for (_, buyer) in dear {
            self.supply(buyer, &worth, &mut outlooks, &mut days_left);
        }
    }

    /// Who could sell to this village, by what a kilogram costs once it is there: who,
    /// which way, and what it costs from the next of them.
    fn sellers(
        &self,
        buyer: SettlementId,
        worth: &[i64],
        outlooks: &[Option<Outlook>],
    ) -> Vec<(SettlementId, Way, f64)> {
        let here = self.villages()[buyer.index()].site;
        let near = self.ways.neighbours(here, REACH_DAYS).iter();
        let price = worth[buyer.index()] as f64;
        let mut sellers: Vec<_> = near
            .filter_map(|n| {
                let seller = *self.at.get(&n.site)?;
                let asks = worth[seller.index()] as f64;
                if asks >= price {
                    return None;
                }
                let route = self.ways.route(n.site, here);
                let way = Way {
                    days: route.map_or(n.back, |r| r.0),
                    by_cart: route.is_some_and(|r| r.1 == Grade::Road),
                };
                let level = outlooks[seller.index()].as_ref()?.level;
                let there = asks + way_costs(way, level);
                (there < price).then_some((there, seller, way))
            })
            .collect();
        sellers.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let others = sellers.iter().skip(1).map(|s| s.0);
        let next: Vec<f64> = others.chain([f64::INFINITY]).collect();
        let sellers = sellers.into_iter().zip(next);
        sellers.map(|((_, who, way), n)| (who, way, n)).collect()
    }

    fn supply(
        &mut self,
        buyer: SettlementId,
        worth: &[i64],
        outlooks: &mut [Option<Outlook>],
        days_left: &mut [f64],
    ) {
        let village = &self.villages()[buyer.index()];
        let mut purse = village.treasury() * PURSE_PERCENT / 100;
        // No food costs less than at the cheapest.
        let cheapest = if self.villages.rules.bonds {
            1
        } else {
            PRICE_MIN
        };
        if purse * 1000 < LOAD_G * cheapest {
            return;
        }
        for (seller, way, next) in self.sellers(buyer, worth, outlooks) {
            let Way { days, by_cart } = way;
            let days_left = &mut days_left[seller.index()];
            let trips = (*days_left / (2.0 * days)) as i64;
            let (Some(sellers), Some(buyers)) =
                (&outlooks[seller.index()], &outlooks[buyer.index()])
            else {
                continue;
            };
            let level = sellers.level;
            let way = way_costs(way, level);
            let there = |loads: i64| sellers.worth(-loads * LOAD_G) as f64 + way;
            let here = |loads: i64| buyers.worth(loads * LOAD_G) as f64;
            // As many as still pay when they are gone there and have come here.
            let most = trips.min(sellers.held / LOAD_G);
            let pays = |loads: &i64| there(*loads) <= here(*loads);
            let mut loads = last_that(most, pays);
            if loads == 0 {
                continue;
            }
            // They halve the gain, unless another would sell for less.
            let least = there(loads);
            let ask = f64::midpoint(least, here(loads)).min(next.max(least));
            let ask = ask.ceil() as i64;
            loads = loads.min(purse * 1000 / ask / LOAD_G);
            if loads == 0 {
                return;
            }
            let grams = loads * LOAD_G;
            let deal = Deal {
                grams,
                ask,
                days,
                by_cart,
                level,
            };
            if self.deal(seller, buyer, &deal).is_none() {
                continue;
            }
            for who in [seller, buyer] {
                outlooks[who.index()] = Some(self.villages()[who.index()].outlook());
            }
            *days_left -= 2.0 * days * loads as f64;
            purse -= deal.pence();
        }
    }

    /// On both books, with the way they walk.
    fn deal(&mut self, seller: SettlementId, buyer: SettlementId, deal: &Deal) -> Option<()> {
        let now = self.tick();
        let site = |id: SettlementId| self.villages.all()[id.index()].site;
        let (from, to) = (site(seller), site(buyer));
        self.ways
            .carry(&self.planet, from, to, deal.loads() as f64, now)?;
        let village = self.villages.get_mut(buyer)?;
        let (called_by, in_need) = (village.why_buy(), village.is_in_need());
        let sent = self.villages.get_mut(seller)?.sell(deal, called_by)?;
        self.villages.get_mut(buyer)?.buy(deal, sent);
        if in_need && self.villages.rules.bonds {
            self.note_help(buyer, seller, deal.grams, sent);
        }
        let dealt = self.trade.dealt.entry((seller, buyer)).or_insert(Dealt {
            loads: 0,
            grams: 0,
            pence: 0,
            last: sent,
        });
        dealt.loads += deal.loads();
        dealt.grams += deal.grams;
        dealt.pence += deal.pence();
        dealt.last = sent;
        Some(())
    }

    /// What the loads of the year made of the ways.
    pub(super) fn turn_ways(&mut self) {
        self.build_bridges();
        let now = self.tick();
        for change in self.ways.reckon(&self.planet, now) {
            let by = change
                .by
                .iter()
                .filter_map(|(pair, _)| self.last_load(*pair));
            let turn = Turn {
                tick: now,
                link: change.link,
                from: change.from,
                to: change.to,
                by: by.collect(),
                last_used: change.last_used,
            };
            self.trade.turns.push(turn);
        }
    }

    /// The last that went between the villages that are there now, either way.
    fn last_load(&self, (a, b): Pair) -> Option<Cited> {
        let (a, b) = (*self.at.get(&a)?, *self.at.get(&b)?);
        let there = self.trade.dealt.get(&(a, b)).map(|d| d.last);
        there.or_else(|| self.trade.dealt.get(&(b, a)).map(|d| d.last))
    }

    fn build_bridges(&mut self) {
        for wish in self.ways.bridges_wanted(&self.planet) {
            let worth = wish.loads * wish.saves_days * PENCE_PER_LOAD_DAY * REPAID_YEARS;
            let pence = wish.pence;
            if worth < pence as f64 {
                continue;
            }
            let builders = [wish.by.0, wish.by.1].map(|s| self.at.get(&s).copied());
            let [Some(a), Some(b)] = builders else {
                continue;
            };
            let rich =
                |id: SettlementId| self.villages()[id.index()].treasury() >= PURSES * pence / 2;
            if !rich(a) || !rich(b) || !self.ways.build_bridge(&self.planet, wish.link) {
                continue;
            }
            let mut pay = |id| self.villages.get_mut(id)?.pay_bridge(pence / 2);
            if let (Some(a), Some(b)) = (pay(a), pay(b)) {
                let bridge = Bridge {
                    tick: self.tick(),
                    link: wish.link,
                    pence,
                    by: [a, b],
                };
                self.trade.bridges.push(bridge);
            }
        }
    }

    /// Whether a way of at least this grade leads from one village to the other, all
    /// along.
    pub fn joined(&self, a: SettlementId, b: SettlementId, least: Grade) -> bool {
        let site = |id: SettlementId| self.villages.get(id).map(|v| v.site);
        let (Some(a), Some(b)) = (site(a), site(b)) else {
            return false;
        };
        self.ways.route(a, b).is_some_and(|r| r.1 >= least)
    }

    /// What each village has given and got by the register of loads, against its own
    /// books.
    pub(super) fn audit_loads(&self) -> Vec<String> {
        let mut sums = vec![[0; 4]; self.villages().len()];
        for ((from, to), dealt) in &self.trade.dealt {
            sums[from.index()][0] += dealt.grams;
            sums[from.index()][1] += dealt.pence;
            sums[to.index()][2] += dealt.grams;
            sums[to.index()][3] += dealt.pence;
        }
        let villages = self.villages().iter().zip(sums);
        let wrong = villages.filter(|(v, sums)| v.loads().is_some_and(|own| own != *sums));
        wrong
            .map(|(v, sums)| format!("{} has {:?} in loads, not {sums:?}", v.id, v.loads()))
            .collect()
    }
}
