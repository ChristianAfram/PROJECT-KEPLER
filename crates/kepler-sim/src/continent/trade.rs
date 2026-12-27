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
use crate::settlements::{Cited, Crew, Settlement};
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
        (pence * (self.level as f64 / 1000.0)) as i64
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
    way.days * load_day(way.by_cart) / (LOAD_G / 1000) as f64 * (level as f64 / 1000.0)
}

/// What a village can count on, and what its food is worth by that.
pub(super) struct Store {
    outlook: Outlook,
    worth: i64,
    /// Worth once a load is gone.
    without_a_load: i64,
}

impl Store {
    pub fn of(village: &Settlement) -> Self {
        let outlook = village.outlook();
        Self {
            worth: outlook.worth(0),
            without_a_load: outlook.worth(-LOAD_G),
            outlook,
        }
    }
}

/// By village: who is near, and the way from there. `None` if that has to be looked up
/// again.
pub(super) type Reach = Vec<Option<Vec<(SettlementId, Way)>>>;

/// What a kilogram costs once it is there, who sells it, and which way it comes.
type Offer = (f64, SettlementId, Way);

/// The way from one village to another as it is now.
#[derive(Clone, Copy, Debug)]
pub(super) struct Way {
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
    /// before it does. `stores` are those at the end of the month, by village.
    pub(super) fn send_loads(&mut self, crew: &mut Crew, mut stores: Vec<Option<Store>>) {
        let of = |s: &Option<Store>| s.as_ref().map_or(BASE_PRICE, |s| s.worth);
        let worth: Vec<i64> = stores.iter().map(of).collect();
        let level = |s: &Option<Store>| s.as_ref().map_or(1000, |s| s.outlook.level);
        let levels: Vec<i64> = stores.iter().map(level).collect();
        // By the rule of bonds whoever can get it cheaper from others buys, dear or not.
        let from = if self.villages.rules.bonds {
            0
        } else {
            BASE_PRICE
        };
        let dear = worth.iter().zip(0..).filter(|(w, _)| **w > from);
        let mut dear: Vec<_> = dear.map(|(w, n)| (-w, SettlementId(n))).collect();
        dear.sort_unstable();
        if self.reach.is_empty() && !dear.is_empty() {
            self.reach = self.villages.see(crew, |v| Some(self.ways_to(v)));
        }
        let mut days_left = vec![DRIVING_DAYS; worth.len()];
        for (_, buyer) in dear {
            let ways = self.reach[buyer.index()].take();
            let ways = ways.unwrap_or_else(|| self.ways_to(&self.villages()[buyer.index()]));
            let routes = self.ways.history().routes.len();
            self.supply(buyer, &ways, (&worth, &levels), &mut stores, &mut days_left);
            if self.ways.history().routes.len() == routes {
                self.reach[buyer.index()] = Some(ways);
            }
        }
    }

    /// Everybody in reach of this village, and the way from there.
    fn ways_to(&self, buyer: &Settlement) -> Vec<(SettlementId, Way)> {
        let near = self.ways.neighbours(buyer.site, REACH_DAYS).iter();
        let near = near.filter_map(|n| {
            let route = self.ways.route(n.site, buyer.site);
            let way = Way {
                days: route.map_or(n.back, |r| r.0),
                by_cart: route.is_some_and(|r| r.1 == Grade::Road),
            };
            Some((*self.at.get(&n.site)?, way))
        });
        near.collect()
    }

    /// A village buys where it is cheapest once it is there, then from the next, as long
    /// as it pays.
    fn supply(
        &mut self,
        buyer: SettlementId,
        ways: &[(SettlementId, Way)],
        (worth, levels): (&[i64], &[i64]),
        stores: &mut [Option<Store>],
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
        // Who asks less than food is worth here, with what a kilogram costs once it is
        // here.
        let costs = |seller: SettlementId, way: Way| way_costs(way, levels[seller.index()]);
        let price = worth[buyer.index()] as f64;
        let offers = |(seller, way): &(SettlementId, Way)| {
            let there = worth[seller.index()] as f64 + costs(*seller, *way);
            (there < price).then_some((there, *seller, *way))
        };
        let cheaper = |a: &Offer, b: &Offer| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
        let mut last: Option<Offer> = None;
        loop {
            let Some(buys) = &stores[buyer.index()] else {
                return;
            };
            let here = |loads: i64| buys.outlook.worth(loads * LOAD_G) as f64;
            let trips = |seller: SettlementId, way: Way| {
                (days_left[seller.index()] / (2.0 * way.days)) as i64
            };
            // Most have nothing that would still pay with one load gone there and come
            // here.
            let first = here(1);
            let pays = |(_, seller, way): &Offer| {
                stores[seller.index()].as_ref().is_some_and(|s| {
                    s.without_a_load as f64 + costs(*seller, *way) <= first
                        && trips(*seller, *way).min(s.outlook.held / LOAD_G) >= 1
                })
            };
            let later = |o: &Offer| last.as_ref().is_none_or(|l| cheaper(l, o).is_lt());
            let offer = ways.iter().filter_map(offers).filter(later).filter(pays);
            let Some(offer) = offer.min_by(cheaper) else {
                return;
            };
            last = Some(offer);
            let (_, seller, way) = offer;
            let Some(sells) = &stores[seller.index()] else {
                return;
            };
            let there =
                |loads: i64| sells.outlook.worth(-loads * LOAD_G) as f64 + costs(seller, way);
            // As many as still pay when they are gone there and have come here.
            let most = trips(seller, way).min(sells.outlook.held / LOAD_G);
            let mut loads = last_that(most, |loads| there(*loads) <= here(*loads));
            // They halve the gain, unless another would sell for less.
            let others = ways.iter().filter_map(offers);
            let next = others.filter(|o| cheaper(&offer, o).is_lt()).map(|o| o.0);
            let next = next.fold(f64::INFINITY, f64::min);
            let least = there(loads);
            let ask = f64::midpoint(least, here(loads)).min(next.max(least));
            let ask = ask.ceil() as i64;
            loads = loads.min(purse * 1000 / ask / LOAD_G);
            if loads == 0 {
                return;
            }
            let deal = Deal {
                grams: loads * LOAD_G,
                ask,
                days: way.days,
                by_cart: way.by_cart,
                level: levels[seller.index()],
            };
            if self.deal(seller, buyer, &deal).is_none() {
                continue;
            }
            for who in [seller, buyer] {
                stores[who.index()] = Some(Store::of(&self.villages()[who.index()]));
            }
            days_left[seller.index()] -= 2.0 * way.days * loads as f64;
            purse -= deal.pence();
        }
    }

    /// Loads go from one village to another. `None` if no way leads there.
    pub(super) fn carry(
        &mut self,
        from: SettlementId,
        to: SettlementId,
        loads: f64,
    ) -> Option<f64> {
        let now = self.tick();
        let site = |id: SettlementId| self.villages.all()[id.index()].site;
        let sites = (site(from), site(to));
        if self.ways.route(sites.0, sites.1).is_none() {
            // From now on they go one way.
            for who in [from, to] {
                if let Some(reach) = self.reach.get_mut(who.index()) {
                    *reach = None;
                }
            }
        }
        self.ways.carry(&self.planet, sites.0, sites.1, loads, now)
    }

    /// On both books, with the way they walk.
    fn deal(&mut self, seller: SettlementId, buyer: SettlementId, deal: &Deal) -> Option<()> {
        self.carry(seller, buyer, deal.loads() as f64)?;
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
        self.reach.clear();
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
