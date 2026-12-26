//! Homes that stand for several: how a town is counted at the price of a village.
//!
//! A home of weight w stands for w homes that fare like it. Nothing is averaged, so bad
//! luck that stays with a home stays with it. What befalls only some of the w splits
//! them off; when there are more homes than the settlement keeps, two like homes become
//! one: which of the two is thrown by their weights, so that on average nothing changes,
//! and it takes the weight of the other.
//!
//! Heads are exact, because only homes with as many are joined; as many women, men,
//! girls and boys, as long as such are left. What the other one owned more or less than
//! the one that stays goes to the common store and the treasury, or comes from them as
//! soon as they have it: until then it is owed in [`Owed`], which belongs to the books.
//!
//! `approximate`, and an experiment so far: only `kepler-cli bench` asks for it, and it
//! knows neither gods nor anybody who was seen in full.

use super::numbers::people as p;
use super::{Counts, Gone, Home, NOBODY, UNSEEN};
use crate::clock::MONTH;
use crate::dice::Dice;
use crate::people::Sex;

/// Into so many parts the homes behind one fall at most when only some of them are hit.
const PARTS: i64 = 16;

/// What joining homes left over, or took too much of: grams and pence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Owed {
    pub food: i64,
    pub money: i64,
    /// All that ever passed, whichever way.
    pub moved: [i64; 2],
    /// Homes joined: that had only as many heads, also as many of each sex, and also of
    /// each sex as many children.
    pub joined: [i64; 3],
}

pub(super) const fn one() -> i64 {
    1
}

/// Of so many homes, how many are hit by what hits each with this chance. One throw
/// where there is but one.
pub(super) fn how_many(dice: &mut Dice, weight: i64, chance: f64) -> i64 {
    if weight == 1 {
        return i64::from(dice.chance(chance));
    }
    let parts = weight.min(PARTS);
    let miss = 1.0 - chance;
    let roll = dice.unit();
    if miss <= 0.0 {
        return weight;
    }
    let mut odds = miss.powi(parts as i32);
    let (mut hit, mut below) = (0, odds);
    while roll >= below && hit < parts {
        hit += 1;
        odds *= (parts - hit + 1) as f64 / hit as f64 * chance / miss;
        below += odds;
    }
    if hit == 0 || weight % parts == 0 {
        return hit * (weight / parts);
    }
    // The parts are not quite alike.
    let more = hit * (weight % parts);
    let more = more / parts + i64::from(dice.chance((more % parts) as f64 / parts as f64));
    hit * (weight / parts) + more
}

impl Counts {
    /// So many such settlements in one: land, plots, store and people as much each.
    pub fn as_large_as(mut self, scale: i64) -> Self {
        assert!(self.belief.is_none(), "gods weigh nobody yet");
        self.scale = scale;
        self.land.arable_ha *= scale as i32;
        self.land.home_plots *= scale as u32;
        for stock in &mut self.stocks {
            for grams in [&mut stock.grams, &mut stock.taken, &mut stock.in_season] {
                *grams *= scale;
            }
        }
        let fields = &mut self.fields;
        for of in [&mut fields.sown_m2, &mut fields.standing_g] {
            *of *= scale;
        }
        (fields.harvested_g, fields.wanted) = (fields.harvested_g * scale, fields.wanted * scale);
        let market = &mut self.market;
        for of in [&mut market.store_g, &mut market.treasury] {
            *of *= scale;
        }
        market.by_month = market.by_month.map(|g| g * scale);
        market.this_month *= scale;
        for net in &mut self.moves.months {
            *net *= scale;
        }
        self.moves.now *= scale;
        for home in &mut self.homes {
            home.weight *= scale;
            home.house = NOBODY;
        }
        for gone in &mut self.away {
            gone.weight *= scale;
            gone.house = NOBODY;
        }
        let homes = self.homes.iter_mut().map(|h| &mut h.souls);
        for soul in homes
            .chain(self.away.iter_mut().map(|g| &mut g.souls))
            .flatten()
        {
            soul.id |= UNSEEN;
        }
        self.recount(true);
        self.census.opening = self.heads();
        self.census.opening_away = self.heads_away();
        self.food.opening = self.food_here();
        self.money.opening = self.money_here();
        self
    }

    /// Every home for itself.
    pub fn one_by_one(mut self) -> Self {
        let homes = std::mem::take(&mut self.homes);
        for home in homes {
            let one = Home {
                weight: 1,
                ..home.clone()
            };
            self.homes
                .extend(std::iter::repeat_n(one, home.weight as usize));
        }
        for gone in std::mem::take(&mut self.away) {
            let one = Gone {
                weight: 1,
                ..gone.clone()
            };
            self.away
                .extend(std::iter::repeat_n(one, gone.weight as usize));
        }
        self
    }

    /// Keep at most so many homes, whatever they stand for.
    pub fn keeping(mut self, homes: usize) -> Self {
        self.keep = Some(homes);
        for soul in self.homes.iter_mut().flat_map(|h| &mut h.souls) {
            soul.id |= UNSEEN;
        }
        self
    }

    pub fn owed(&self) -> Owed {
        self.owed
    }

    /// How many homes are kept, and how many they stand for.
    pub fn kept(&self) -> [i64; 2] {
        [self.homes.len() as i64, self.houses()]
    }

    /// Homes, by what they stand for.
    pub(super) fn houses(&self) -> i64 {
        self.homes.iter().map(|h| h.weight).sum()
    }

    pub(super) fn short_houses(&self) -> usize {
        let short = self.homes.iter().filter(|h| h.short);
        short.map(|h| h.weight).sum::<i64>() as usize
    }

    /// So many of the homes behind this one go their own way from here. Returns where
    /// they are.
    pub(super) fn part(homes: &mut Vec<Home>, home: usize, many: i64) -> usize {
        if homes[home].weight == many {
            return home;
        }
        homes[home].weight -= many;
        let mut apart = homes[home].clone();
        (apart.weight, apart.house) = (many, NOBODY);
        homes.push(apart);
        homes.len() - 1
    }

    /// Join homes until there are no more than are kept.
    pub(super) fn thin(&mut self, keep: usize) {
        if self.homes.len() > keep {
            let mut dice = Dice::new(self.luck, "homes that stand for others", self.tick);
            // First only such as have the same people in them, by age and sex; then by
            // sex; then as many.
            for strict in (0..3).rev() {
                while self.homes.len() > keep {
                    let before = self.homes.len();
                    self.join_like(before - keep, strict, &mut dice);
                    if self.homes.len() == before {
                        break;
                    }
                }
            }
        }
        // What is over is the village's, and what is owed comes from it.
        for (owed, held) in [
            (&mut self.owed.food, &mut self.market.store_g),
            (&mut self.owed.money, &mut self.market.treasury),
        ] {
            let pays = (*owed).max(-*held);
            *held += pays;
            *owed -= pays;
        }
    }

    fn join_like(&mut self, many: usize, strict: u32, dice: &mut Dice) {
        let now = (self.tick / MONTH) as i32;
        let price = self.market.price.max(1);
        let mut order: Vec<(Kind, usize)> = Vec::with_capacity(self.homes.len());
        order.extend(
            self.homes
                .iter()
                .enumerate()
                .map(|(n, home)| (Kind::of(home, now, price, strict), n)),
        );
        order.sort_unstable_by_key(|(kind, n)| (kind.heads, kind.fares, kind.oldest, *n));
        let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
        for two in order.windows(2) {
            let [(a, n), (b, m)] = two else { continue };
            let (n, m) = (*n, *m);
            if a.heads == b.heads {
                let weights = self.homes[n].weight as f64 * self.homes[m].weight as f64;
                pairs.push((weights * (1.0 + a.unlike(b)), n, m));
            }
        }
        pairs.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut gone = vec![false; self.homes.len()];
        let mut taken = gone.clone();
        let mut left = many;
        for (_, a, b) in pairs {
            if left == 0 {
                break;
            }
            if taken[a] || taken[b] {
                continue;
            }
            (taken[a], taken[b]) = (true, true);
            left -= 1;
            let both = self.homes[a].weight + self.homes[b].weight;
            let a_stays = (dice.below(both as usize) as i64) < self.homes[a].weight;
            let (stays, goes) = if a_stays { (a, b) } else { (b, a) };
            let weight = self.homes[goes].weight;
            let food = weight * (self.homes[goes].pantry - self.homes[stays].pantry);
            let money = weight * (self.homes[goes].purse - self.homes[stays].purse);
            self.owed.food += food;
            self.owed.money += money;
            self.owed.moved[0] += food.abs();
            self.owed.moved[1] += money.abs();
            self.owed.joined[strict as usize] += 1;
            self.homes[stays].weight = both;
            gone[goes] = true;
        }
        let mut gone = gone.into_iter();
        self.homes.retain(|_| !gone.next().unwrap_or(false));
    }
}

/// What makes two homes alike.
struct Kind {
    /// Women, men, girls and boys: what must be the same.
    heads: u32,
    /// Whether they lack food, work or strength.
    fares: u8,
    oldest: i32,
    days: f64,
    health: f64,
}

impl Kind {
    fn of(home: &Home, now: i32, price: i64, strict: u32) -> Self {
        let mut heads = 0;
        for soul in &home.souls {
            let grown = soul.age(now) >= 14;
            let sex = u32::from(soul.sex == Sex::Male);
            let place = match strict {
                2 => sex + 2 * u32::from(grown),
                1 => sex,
                _ => 0,
            };
            heads += 1 << (8 * place);
        }
        let ails = home.souls.iter().any(|s| s.hungry || s.weak);
        let owns = home.pantry + home.purse * 1000 / price;
        let health: i64 = home.souls.iter().map(|s| i64::from(s.health)).sum();
        Self {
            heads,
            fares: u8::from(home.short) + 2 * u8::from(ails) + 4 * u8::from(home.workless),
            oldest: home.souls.iter().map(|s| s.born).min().unwrap_or(0),
            days: owns as f64 / home.need.max(1) as f64,
            health: health as f64 / home.souls.len().max(1) as f64,
        }
    }

    fn unlike(&self, other: &Self) -> f64 {
        let years = f64::from((self.oldest - other.oldest).abs()) / 12.0;
        f64::from(self.fares.abs_diff(other.fares).min(1)) * 4.0
            + years / 10.0
            + (self.days - other.days).abs() / 30.0
            + (self.health - other.health).abs() / f64::from(p::WEAK_AT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Homeland, Sim};

    fn town(land: Homeland, seed: u64, villages: i64) -> Counts {
        Counts::of(Sim::found(land, seed).world()).as_large_as(villages)
    }

    #[test]
    fn as_many_are_hit_as_the_chance_says() {
        let mut dice = Dice::new(1, "weigh", 0);
        for (weight, chance) in [(1, 0.3), (7, 0.02), (16, 0.5), (45, 0.1), (3_000, 0.004)] {
            let throws = 200_000;
            let hit: i64 = (0..throws)
                .map(|_| {
                    let hit = how_many(&mut dice, weight, chance);
                    assert!((0..=weight).contains(&hit));
                    hit
                })
                .sum();
            let mean = hit as f64 / throws as f64;
            let meant = weight as f64 * chance;
            // Five times what luck explains.
            let part = weight as f64 / weight.min(PARTS) as f64;
            let luck = (meant * part.ceil() / throws as f64).sqrt() * 5.0;
            assert!((mean - meant).abs() < luck, "{weight} x {chance}: {mean}");
        }
        assert_eq!(how_many(&mut dice, 90, 1.0), 90);
        assert_eq!(how_many(&mut dice, 90, 0.0), 0);
    }

    #[test]
    fn the_books_of_a_weighed_town_are_exact_every_month() {
        for (land, villages, keep) in [
            (Homeland::Valley, 8, 100),
            (Homeland::Desert, 30_000, 150),
            (Homeland::Snow, 40, 60),
            (Homeland::Woods, 1, 35),
        ] {
            let mut town = town(land, 3, villages).keeping(keep);
            for _ in 0..12 * 30 {
                town.step();
                assert_eq!(town.audit(), Vec::<String>::new(), "{land} x {villages}");
                assert!(town.homes.len() <= keep);
            }
            assert!(town.owed.joined[2] > 0);
        }
    }

    /// Joining homes makes and unmakes nobody, and no man of a woman.
    #[test]
    fn joining_keeps_the_heads_of_each_sex() {
        let mut town = town(Homeland::Valley, 5, 8).one_by_one();
        town.step_years(20);
        let sexes = |t: &Counts| {
            let ages = t.by_age();
            [0, 1].map(|sex| ages.iter().map(|a| a[sex]).sum::<u32>())
        };
        let before = (town.heads(), town.houses(), sexes(&town));
        town.thin(town.homes.len() / 3);
        assert!(town.homes.iter().any(|h| h.weight > 1));
        assert_eq!(before, (town.heads(), town.houses(), sexes(&town)));
        assert_eq!(town.audit(), Vec::<String>::new());
    }

    /// A village in which every home stands for itself is the village of today.
    #[test]
    fn a_village_without_weights_is_the_same() {
        let founded = || Counts::of(Sim::found(Homeland::Snow, 2).world());
        let (mut today, mut single) = (founded(), founded().as_large_as(1).one_by_one());
        today.step_years(40);
        single.step_years(40);
        assert_eq!(today.heads(), single.heads());
        assert_eq!(today.food, single.food);
        assert_eq!(today.money, single.money);
        assert_eq!(today.census, single.census);
    }
}
