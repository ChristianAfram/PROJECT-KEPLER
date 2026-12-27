//! What people make for each other, by the rule of goods: silver earned with food buys
//! iron and cloth, and more seldom glass and silverware, where they are cheapest with
//! the way they come.
//!
//! Nine goods of three ranks. A few hands live by what a hundred people spend on one
//! everyday good; for one of the towns' goods it takes some two thousand people within
//! reach, for a rare one twenty thousand. Four times a year is a fair: every village
//! spends what its homes laid aside, more on the better goods the more is left when
//! they have eaten. A workshop asks what feeds its hands, and more while it cannot make
//! all that is wanted. Its goods go to whoever pays least for the way, as loads on the
//! ways there are. What nobody near enough makes comes from beyond the map, as it does
//! for a valley alone; but nobody there buys what is made here. By the rule of bonds
//! nothing comes from there: the silver is paid for work at home.
//!
//! At the turn of the year a workshop opens where hands are idle and the silver spent
//! within reach, on what would be cheaper from there, would feed them. It closes after
//! some years in which it does not. Nothing else decides where they stand: whoever
//! works there lives, eats and buys there.
//!
//! `approximate`: goods are there on the day of the fair. A village that somebody looks
//! at takes no part, but deals beyond the map as a valley alone does.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Continent;
use super::trade::load_day;
use crate::clock::{DAY, Tick, YEAR};
use crate::coarse::goods::{FAIR_DAYS, MINUTES_A_DAY, Stall};
use crate::ids::SettlementId;
use crate::planet::ways::{Grade, REACH_DAYS};
use crate::settlements::{Cited, Place};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Good {
    Ironware,
    Cloth,
    Pots,
    FineCloth,
    Tools,
    Glass,
    Books,
    Silverware,
    Instruments,
}

/// How many people it takes to live by them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    Everyday,
    Town,
    Rare,
}

const GOODS: usize = Good::ALL.len();

impl Good {
    /// By rank.
    pub const ALL: [Self; 9] = [
        Self::Ironware,
        Self::Cloth,
        Self::Pots,
        Self::FineCloth,
        Self::Tools,
        Self::Glass,
        Self::Books,
        Self::Silverware,
        Self::Instruments,
    ];

    pub fn rank(self) -> Rank {
        match self {
            Self::Ironware | Self::Cloth | Self::Pots => Rank::Everyday,
            Self::FineCloth | Self::Tools | Self::Glass | Self::Books => Rank::Town,
            Self::Silverware | Self::Instruments => Rank::Rare,
        }
    }

    pub fn maker(self) -> &'static str {
        match self {
            Self::Ironware => "smithy",
            Self::Cloth => "weaving shed",
            Self::Pots => "pottery",
            Self::FineCloth => "house of fine cloth",
            Self::Tools => "toolmaker's",
            Self::Glass => "glass house",
            Self::Books => "house of books",
            Self::Silverware => "silversmiths' yard",
            Self::Instruments => "instrument makers' yard",
        }
    }
}

impl Rank {
    pub const ALL: [Self; 3] = [Self::Everyday, Self::Town, Self::Rare];

    fn goods(self) -> impl Iterator<Item = Good> {
        Good::ALL.into_iter().filter(move |g| g.rank() == self)
    }

    /// The fewest hands that can run a workshop: a quarter of all people work for what
    /// the others spend on goods, so these are they who live by one good of some 100,
    /// 2,000 and 20,000 people.
    fn hands(self) -> f64 {
        match self {
            Self::Everyday => 5.0,
            Self::Town => 34.0,
            Self::Rare => 200.0,
        }
    }

    /// Minutes of work in a load of 500 kg. What somebody makes in a day weighs half a
    /// kilogram, a tenth of one, and next to nothing.
    fn minutes_a_load(self) -> f64 {
        let days = match self {
            Self::Everyday => 1_000.0,
            Self::Town => 5_000.0,
            Self::Rare => 25_000.0,
        };
        days * MINUTES_A_DAY as f64
    }

    /// Of all that people spend on goods. Who has as much again as food costs, and so
    /// an ease of 1, spends more on what is no need.
    fn share(self, ease: f64) -> f64 {
        let ease = ease.clamp(0.0, 1.0);
        match self {
            Self::Everyday => 0.65 - 0.15 * ease,
            Self::Town => 0.27 + 0.08 * ease,
            Self::Rare => 0.08 + 0.07 * ease,
        }
    }
}

/// So many villages people know of who look for an everyday good.
const HEARD_OF: usize = 24;
/// What a workshop may ask at most, times what feeds its hands, and by how much it goes
/// up when all is sold and down when much is left.
const DEAREST: f64 = 3.0;
const STEP: f64 = 1.1;
const ALL_SOLD: f64 = 0.97;
const MUCH_LEFT: f64 = 0.85;
/// Of what a village asked for it may miss so much and still be well served.
const MISSED: f64 = 0.1;
/// A new workshop must be cheaper by this share to draw custom from another.
const CHEAPER_BY: f64 = 0.02;
/// It has a lean year if it does not feed this share of its hands, and closes after so
/// many of them.
const LEAN: f64 = 0.7;
const LEAN_YEARS: u32 = 3;
const FAIRS: usize = (YEAR / DAY / FAIR_DAYS) as usize;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shop {
    pub good: Good,
    pub home: SettlementId,
    /// When it opened, as told there.
    pub opened: Cited,
    pub since: Tick,
    /// Where those live who were to buy most, and what they lived by then.
    pub for_whom: Vec<Cited>,
    /// By buyer, pence of this year and of the best one.
    pub sold: BTreeMap<SettlementId, i64>,
    pub best: BTreeMap<SettlementId, i64>,
    /// Hands that the custom of last year fed.
    pub fed: f64,
    lean: u32,
}

impl Shop {
    fn pence(&self) -> i64 {
        self.sold.values().sum()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Goods {
    pub shops: Vec<Shop>,
    /// Workshops that opened and closed since the beginning, by rank.
    pub ever: [[u32; 2]; 3],
    /// By village: times what feeds a hand that its goods cost.
    scarce: Vec<f64>,
    /// By village: pence laid aside for each good at the last fairs.
    wished: Vec<[[f64; GOODS]; FAIRS]>,
    /// By village: what a minute of each cost at the last fair with the way. Endless
    /// where not all was to be had.
    cost: Vec<[f64; GOODS]>,
}

impl Goods {
    /// Whom it tells of.
    pub(super) fn villages(&self) -> impl Iterator<Item = SettlementId> + '_ {
        let of = |s: &'_ Shop| -> Vec<SettlementId> {
            let buyers = s.sold.keys().chain(s.best.keys());
            buyers.copied().chain([s.home]).collect()
        };
        self.shops.iter().flat_map(of)
    }

    pub(super) fn cited(&self) -> impl Iterator<Item = Cited> + '_ {
        let of =
            |s: &'_ Shop| -> Vec<Cited> { s.for_whom.iter().copied().chain([s.opened]).collect() };
        self.shops.iter().flat_map(of)
    }
}

/// Silver for a good from one village to another.
#[derive(Clone, Copy)]
struct Sale {
    shop: usize,
    buyer: SettlementId,
    pence: i64,
    minutes: f64,
}

/// What a fair knows of all villages.
pub(super) struct Fair {
    stalls: Vec<Option<Stall>>,
    /// Pence that can still be sold for.
    room: Vec<f64>,
    /// Pence for a minute of plain work.
    asks: Vec<f64>,
}

impl Fair {
    /// Minutes of work in this village that nobody bought, and what feeds a hand for one.
    pub(super) fn unsold(&self, village: SettlementId) -> Option<(f64, f64)> {
        let stall = self.stalls.get(village.index())?.as_ref()?;
        let paid = self.asks[village.index()] * stall.skill;
        (paid > 0.0).then(|| (self.room[village.index()] / paid, stall.living))
    }
}

impl Goods {
    /// How much of the silver laid aside for goods in a village found some within reach
    /// at the last fairs, of 1, and what a minute's work in them cost there, the way
    /// included.
    pub fn served(&self, village: SettlementId) -> (f64, f64) {
        let n = village.index();
        let (Some(wished), Some(cost)) = (self.wished.get(n), self.cost.get(n)) else {
            return (0.0, 0.0);
        };
        let (mut all, mut found, mut paid) = (0.0, 0.0, 0.0);
        for (g, cost) in cost.iter().enumerate() {
            let wish: f64 = wished.iter().map(|fair| fair[g]).sum();
            all += wish;
            if cost.is_finite() {
                found += wish;
                paid += wish * cost;
            }
        }
        (found / all.max(1.0), paid / found.max(1.0))
    }
}

impl Continent {
    pub fn goods(&self) -> &Goods {
        &self.goods
    }

    pub(super) fn hold_fair(&mut self) {
        let mut fair = self.set_out_stalls();
        let mut sales = Vec::new();
        let nth = (self.tick() / (FAIR_DAYS * DAY)) as usize % FAIRS;
        for good in Good::ALL {
            let (g, rank) = (good as usize, good.rank());
            let kinds = rank.goods().count() as f64;
            let wish = |stall: &Option<Stall>| {
                let stall = stall.as_ref();
                stall.map_or(0.0, |s| s.orders as f64 * rank.share(s.ease) / kinds)
            };
            let wished: Vec<f64> = fair.stalls.iter().map(wish).collect();
            let mut purse = wished.clone();
            let cost = self.sell(good, &mut fair, &mut purse, &mut sales);
            for (n, wish) in wished.into_iter().enumerate() {
                let served = purse[n] <= wish * MISSED;
                self.goods.wished[n][nth][g] = wish;
                self.goods.cost[n][g] = if served { cost[n] } else { f64::INFINITY };
            }
        }
        self.ask_anew(&fair);
        self.settle_up(&fair, &sales);
        self.dig(&fair);
    }

    fn set_out_stalls(&mut self) -> Fair {
        let count = self.villages().len();
        let goods = &mut self.goods;
        goods.scarce.resize(count, 1.0);
        goods.wished.resize(count, [[0.0; GOODS]; FAIRS]);
        goods.cost.resize(count, [f64::INFINITY; GOODS]);
        let stalls: Vec<_> = self.villages().iter().map(|v| v.stall()).collect();
        let mut fair = Fair {
            room: vec![0.0; count],
            asks: vec![f64::INFINITY; count],
            stalls,
        };
        for (n, stall) in fair.stalls.iter().enumerate() {
            let Some(stall) = stall else {
                self.goods.wished[n] = [[0.0; GOODS]; FAIRS];
                continue;
            };
            let paid = stall.living * self.goods.scarce[n];
            fair.room[n] = stall.made * paid;
            fair.asks[n] = paid / stall.skill;
        }
        fair
    }

    /// What a minute's work costs more for the way from one village to one that is so
    /// near to it.
    fn way_adds(&self, good: Good, from: SettlementId, to: SettlementId, days: f64) -> f64 {
        let site = |id: SettlementId| self.villages()[id.index()].site;
        let route = self.ways.route(site(from), site(to));
        let (days, by_cart) = route.map_or((days, false), |r| (r.0, r.1 == Grade::Road));
        days * load_day(by_cart) / good.rank().minutes_a_load()
    }

    /// Who may buy a good made in this village and what the way adds, itself first,
    /// where all is so dear.
    fn reach(&self, good: Good, home: SettlementId, level: f64) -> Vec<(SettlementId, f64)> {
        let known = match good.rank() {
            Rank::Everyday => HEARD_OF,
            Rank::Town | Rank::Rare => usize::MAX,
        };
        let site = self.villages()[home.index()].site;
        let near = self.ways.neighbours(site, REACH_DAYS).iter();
        let near = near.filter_map(|n| Some((*self.at.get(&n.site)?, n.days)));
        let near = near.take(known);
        let near = near.map(|(id, days)| (id, self.way_adds(good, home, id, days) * level));
        std::iter::once((home, 0.0)).chain(near).collect()
    }

    /// The silver in `purse` goes for a good to where it costs least, until all is spent
    /// or sold. Returns what a minute cost each village in the end.
    fn sell(
        &self,
        good: Good,
        fair: &mut Fair,
        purse: &mut [f64],
        sales: &mut Vec<Sale>,
    ) -> Vec<f64> {
        let mut offers = Vec::new();
        for (shop, of) in self.goods.shops.iter().enumerate() {
            let home = of.home.index();
            if of.good != good || fair.room[home] < 1.0 {
                continue;
            }
            let level = fair.stalls[home].as_ref().map_or(1.0, |s| s.level);
            for (buyer, way) in self.reach(good, of.home, level) {
                if purse[buyer.index()] >= 1.0 {
                    offers.push((fair.asks[home] + way, buyer, shop));
                }
            }
        }
        offers.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        let mut cost = vec![f64::INFINITY; purse.len()];
        for (price, buyer, shop) in offers {
            let (b, home) = (buyer.index(), self.goods.shops[shop].home.index());
            let pence = purse[b].min(fair.room[home]).floor();
            if pence < 1.0 {
                continue;
            }
            purse[b] -= pence;
            fair.room[home] -= pence;
            cost[b] = price;
            sales.push(Sale {
                shop,
                buyer,
                pence: pence as i64,
                minutes: pence / price,
            });
        }
        cost
    }

    /// Where all was sold goods cost more next time.
    fn ask_anew(&mut self, fair: &Fair) {
        for (n, stall) in fair.stalls.iter().enumerate() {
            let Some(stall) = stall else { continue };
            let scarce = &mut self.goods.scarce[n];
            let all = stall.made * stall.living * *scarce;
            let sold = if all > 0.0 {
                1.0 - fair.room[n] / all
            } else {
                0.0
            };
            if sold >= ALL_SOLD {
                *scarce = (*scarce * STEP).min(DEAREST);
            } else if sold < MUCH_LEFT {
                *scarce = (*scarce / STEP).max(1.0);
            }
        }
    }

    /// The silver changes hands, on the books of both, and the loads go their way.
    fn settle_up(&mut self, fair: &Fair, sales: &[Sale]) {
        // By village: paid, of that at home, got.
        let mut books = vec![[0; 3]; fair.stalls.len()];
        for sale in sales {
            let Shop { home, good, .. } = self.goods.shops[sale.shop];
            let buyer = sale.buyer;
            if home == buyer {
                books[home.index()][1] += sale.pence;
            } else {
                let loads = sale.minutes / good.rank().minutes_a_load();
                if self.carry(home, buyer, loads).is_none() {
                    continue;
                }
            }
            books[buyer.index()][0] += sale.pence;
            books[home.index()][2] += sale.pence;
            let sold = &mut self.goods.shops[sale.shop].sold;
            *sold.entry(buyer).or_insert(0) += sale.pence;
        }
        for (n, [paid, own, got]) in books.into_iter().enumerate() {
            let village = self.villages.get_mut(SettlementId(n as u32));
            if let Some(counts) = village.and_then(|v| v.counted_mut())
                && fair.stalls[n].is_some()
            {
                counts.after_fair(paid, own, got);
            }
        }
    }

    // ---- workshops ---------------------------------------------------------

    pub(super) fn turn_shops(&mut self) {
        self.tell_goods();
        self.close_shops();
        self.open_shops();
        for shop in &mut self.goods.shops {
            if shop.pence() > shop.best.values().sum() {
                shop.best.clone_from(&shop.sold);
            }
            shop.sold.clear();
        }
    }

    /// Each village tells what goods brought in from others and what they cost.
    fn tell_goods(&mut self) {
        type Most = (i64, i64, Option<(SettlementId, Cited)>);
        let count = self.villages().len();
        let (mut sold, mut bought) = (vec![Most::default(); count], vec![Most::default(); count]);
        for shop in &self.goods.shops {
            for (buyer, pence) in shop.sold.iter().filter(|(b, _)| **b != shop.home) {
                let sums = [
                    (&mut sold[shop.home.index()], *buyer),
                    (&mut bought[buyer.index()], shop.home),
                ];
                for ((all, most, who), other) in sums {
                    *all += pence;
                    if *pence > *most {
                        (*most, *who) = (*pence, Some((other, shop.opened)));
                    }
                }
            }
        }
        for n in 0..count {
            let pence = |all: i64| u32::try_from(all).unwrap_or(u32::MAX);
            let sold = sold[n];
            let sold = sold
                .2
                .and_then(|(buyer, _)| Some((pence(sold.0), self.pays_with(buyer)?)));
            let bought = bought[n];
            let bought = bought.2.map(|(_, opened)| (pence(bought.0), opened));
            let village = self.villages.get_mut(SettlementId(n as u32));
            if let Some(counts) = village.and_then(|v| v.counted_mut()) {
                counts.tell_goods(sold, bought);
            }
        }
    }

    /// What the people of a village live by, as told there.
    fn pays_with(&mut self, buyer: SettlementId) -> Option<Cited> {
        let village = self.villages.get_mut(buyer)?;
        let haul = village.counted()?.why_order();
        village.cite(haul)
    }

    /// Pence a year that feed the fewest hands of a workshop here.
    fn feeds(stall: &Stall, good: Good) -> f64 {
        stall.living * (MINUTES_A_DAY * YEAR / DAY) as f64 * good.rank().hands()
    }

    fn close_shops(&mut self) {
        let mut shops = std::mem::take(&mut self.goods.shops);
        let stalls: Vec<_> = self.villages().iter().map(|v| v.stall()).collect();
        for shop in &mut shops {
            let Some(stall) = &stalls[shop.home.index()] else {
                continue;
            };
            let fed = shop.pence() as f64 / Self::feeds(stall, shop.good);
            shop.fed = fed * shop.good.rank().hands();
            shop.lean = if fed < LEAN { shop.lean + 1 } else { 0 };
        }
        let over = |s: &Shop| self.villages.all()[s.home.index()].over.is_some();
        let closes = |s: &Shop| s.lean >= LEAN_YEARS;
        let (gone, stay): (Vec<_>, Vec<_>) = shops.into_iter().partition(|s| over(s) || closes(s));
        for shop in &gone {
            self.goods.ever[shop.good.rank() as usize][1] += 1;
            if closes(shop) {
                let lost = self.lost_to(shop, &stay);
                self.tell_closed(shop, lost);
            }
        }
        self.goods.shops = stay;
    }

    /// What took most of its custom away: the workshop where those buy who bought here,
    /// or the end of their village.
    fn lost_to(&self, shop: &Shop, others: &[Shop]) -> Option<Cited> {
        let now = |b: &SettlementId| shop.sold.get(b).copied().unwrap_or(0);
        let fell = shop.best.iter().map(|(b, was)| (was - now(b), *b));
        let (_, buyer) = fell.max().filter(|(less, _)| *less > 0)?;
        let of = |s: &&Shop| s.sold.get(&buyer).copied().unwrap_or(0);
        let others = others.iter().filter(|s| s.good == shop.good);
        let most = others.max_by_key(of).filter(|s| of(s) > 0);
        most.map(|s| s.opened)
    }

    fn tell_closed(&mut self, shop: &Shop, lost: Option<Cited>) {
        let Some(village) = self.villages.get_mut(shop.home) else {
            return;
        };
        let opened = match village.place(shop.opened.nth) {
            Some(Place::Counts(event)) => Some(event),
            // Told in what was seen in full, to which the counts have no other link.
            _ => None,
        };
        if let Some(counts) = village.counted_mut() {
            counts.close_shop(shop.good, opened, lost);
        }
    }

    fn open_shops(&mut self) {
        let stalls: Vec<_> = self.villages().iter().map(|v| v.stall()).collect();
        let mut idle: Vec<f64> = stalls.iter().map(|s| s.map_or(0.0, |s| s.hands)).collect();
        for shop in &self.goods.shops {
            let home = shop.home.index();
            if let Some(stall) = &stalls[home] {
                let fewest = shop.good.rank().hands();
                let fed = shop.pence() as f64 / Self::feeds(stall, shop.good) * fewest;
                idle[home] -= fed.max(fewest);
            }
        }
        for good in Good::ALL.into_iter().rev() {
            let mut has = vec![false; stalls.len()];
            for shop in self.goods.shops.iter().filter(|s| s.good == good) {
                has[shop.home.index()] = true;
            }
            // Custom only gets less as others open, so whoever has most when asked again
            // has most of all.
            let mut hopes: Vec<(f64, usize)> = Vec::new();
            for n in 0..stalls.len() {
                if !has[n] && idle[n] >= good.rank().hands() {
                    hopes.push((self.hope(good, n, &stalls), n));
                }
            }
            hopes.retain(|h| h.0 >= 1.0);
            hopes.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
            while let Some((_, n)) = hopes.pop() {
                let hope = self.hope(good, n, &stalls);
                if hope < 1.0 {
                    continue;
                }
                if hopes.last().is_some_and(|next| next.0 > hope) {
                    let at = hopes.partition_point(|h| h.0 <= hope);
                    hopes.insert(at, (hope, n));
                    continue;
                }
                self.open_shop(good, n, &stalls);
                idle[n] -= good.rank().hands();
            }
        }
    }

    /// Who would buy a good from this village, and for how many pence a year.
    fn custom(
        &self,
        good: Good,
        n: usize,
        stalls: &[Option<Stall>],
    ) -> Vec<(f64, SettlementId, f64)> {
        let Some(stall) = &stalls[n] else {
            return Vec::new();
        };
        let ask = stall.living * self.goods.scarce[n] / stall.skill;
        let g = good as usize;
        let reach = self
            .reach(good, SettlementId(n as u32), stall.level)
            .into_iter();
        let would =
            reach.filter(|(b, way)| ask + way < self.goods.cost[b.index()][g] * (1.0 - CHEAPER_BY));
        // A young village has not been to four fairs yet.
        let year = |b: SettlementId| {
            let fairs = self.goods.wished[b.index()].iter().map(|f| f[g]);
            let been = fairs.clone().filter(|w| *w > 0.0).count().max(1);
            fairs.sum::<f64>() * FAIRS as f64 / been as f64
        };
        would.map(|(b, way)| (year(b), b, ask + way)).collect()
    }

    /// How many times over a new workshop would feed its hands.
    fn hope(&self, good: Good, n: usize, stalls: &[Option<Stall>]) -> f64 {
        let Some(stall) = &stalls[n] else { return 0.0 };
        let pence: f64 = self.custom(good, n, stalls).iter().map(|c| c.0).sum();
        pence / Self::feeds(stall, good)
    }

    fn open_shop(&mut self, good: Good, n: usize, stalls: &[Option<Stall>]) {
        let home = SettlementId(n as u32);
        let mut custom = self.custom(good, n, stalls);
        for (_, buyer, price) in &custom {
            self.goods.cost[buyer.index()][good as usize] = *price;
        }
        custom.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let buyers = custom.len() as u32;
        let most = custom.iter().map(|c| c.1).filter(|b| *b != home).take(4);
        let most: Vec<SettlementId> = most.collect();
        let for_whom: Vec<Cited> = most.iter().filter_map(|b| self.pays_with(*b)).collect();
        let Some(village) = self.villages.get_mut(home) else {
            return;
        };
        let Some(counts) = village.counted_mut() else {
            return;
        };
        let event = counts.open_shop(good, buyers, for_whom.first().copied());
        let Some(opened) = village.cite(event) else {
            return;
        };
        self.goods.ever[good.rank() as usize][0] += 1;
        self.goods.shops.push(Shop {
            good,
            home,
            opened,
            since: self.villages.tick(),
            for_whom,
            sold: BTreeMap::new(),
            best: BTreeMap::new(),
            fed: 0.0,
            lean: 0,
        });
    }
}
