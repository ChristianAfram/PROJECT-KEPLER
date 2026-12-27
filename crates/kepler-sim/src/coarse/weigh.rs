//! Homes that stand for several: how a town is counted at the price of a village.
//!
//! A home of weight w stands for w homes that fare like it. Nothing is averaged, so bad
//! luck that stays with a home stays with it. What befalls only some of the w splits
//! them off; when there are more homes than the settlement keeps, two like homes become
//! one: which of the two is drawn by their weights, so that on average nothing changes,
//! and it takes the weight of the other.
//!
//! Heads are exact, because only homes with as many are joined; as many women, men,
//! girls and boys, as long as such are left. What the other one owned more or less than
//! the one that stays is handed on to all homes, to each by what it has, so that the poor
//! stay poor and the rich rich. The few pennies and grams that cannot be divided go
//! through the treasury and the store: see [`Owed`], which belongs to the books.
//!
//! `approximate`, and an experiment so far: only `kepler-cli bench` asks for it, and it
//! knows neither gods nor anybody who was seen in full.

use std::cmp::Reverse;

use super::numbers::people as p;
use super::{Counts, Gone, Home, NO_TRADE, NOBODY, Soul, UNSEEN, slot_of};
use crate::clock::MONTH;
use crate::dice::Dice;
use crate::people::{Sex, daily_need};

/// Into so many parts the homes behind one fall at most when only some of them are hit.
pub(super) const PARTS: i64 = 16;

/// What joining homes left over, or took too much of: grams and pence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Owed {
    pub food: i64,
    pub money: i64,
    /// All that ever went through the store and the treasury, whichever way.
    pub moved: [i64; 2],
    /// Homes joined: that had only as many heads, also as many of each sex, and also of
    /// each sex as many children.
    pub joined: [i64; 3],
    /// By how many the men of each generation outnumber the women more than they did,
    /// since those who stay are of other ages than those who go. Were it left to grow,
    /// brides and grooms would not find each other.
    pub men: Vec<i64>,
}

/// Most whom hunger kills die when their health is gone, and then all homes behind one do
/// at once. A year teaches a thing only once, so people learn less from as many dead if
/// they die in large lots. Reckoned from single homes of 32 villages, good and bad years
/// are as frequent (within a tenth) if no more than three homes are struck as one. That
/// is one in so many of all homes.
const FINE: f64 = 1_280.0;

/// So many generations of three years, after which the numbers are used again.
const GENERATIONS: i32 = 40;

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

/// The homes behind one were not born in the same month. Where that was looked at, the
/// eldest of two that were joined were 31 to 49 months apart, so they pass an age evenly
/// over so many months before and after the one that is kept.
const BORN_APART: i32 = 48;

/// Of so many homes, how many pass an age this month that the one which stands for them
/// passed so many months ago. One alone does so on the day.
pub(super) fn how_many_pass(dice: &mut Dice, weight: i64, ago: i32) -> i64 {
    if weight == 1 || ago >= BORN_APART {
        return if ago >= 0 { weight } else { 0 };
    }
    if ago < -BORN_APART {
        return 0;
    }
    how_many(dice, weight, 1.0 / f64::from(BORN_APART - ago))
}

/// `many` out of `of`, brought to a whole number of pieces by lot, so that the mean stays:
/// what parts from a lump is no smaller than a piece, or is all of it.
pub(super) fn in_pieces(dice: &mut Dice, many: i64, of: i64, piece: i64) -> i64 {
    let less = many - many % piece;
    if many == less || many == of {
        return many;
    }
    let more = (less + piece).min(of);
    if dice.chance((many - less) as f64 / (more - less) as f64) {
        more
    } else {
        less
    }
}

/// So many pieces a home of middling weight is made of.
const PIECES: i64 = 8;

impl Counts {
    /// Homes that part from others do so in pieces of so many: one, up to thousands of
    /// homes for each that is kept. So no more fall apart in a town of millions.
    pub(super) fn piece(&self) -> i64 {
        let kept = self.keep.map_or(i64::MAX, |keep| PIECES * keep as i64);
        (self.houses() / kept).max(1)
    }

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

    pub fn owed(&self) -> &Owed {
        &self.owed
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

    /// Join homes until there are no more than are kept, and of those who moved away
    /// half as many.
    pub(super) fn thin(&mut self, keep: usize) {
        let mut dice = Dice::new(self.luck, "homes that stand for others", self.tick);
        let (now, price) = ((self.tick / MONTH) as i32, self.market.price.max(1));
        let held = [self.food_here(), self.money_here()];
        for strict in (0..3).rev() {
            let kind = |h: &Home| Kind::of_home(h, now, price, strict);
            let joined = join(
                &mut self.homes,
                keep,
                kind,
                |h| &mut h.weight,
                &mut dice,
                &mut self.owed.men,
            );
            self.owed.joined[strict as usize] += joined;
            let kind = |g: &Gone| Kind::of_gone(g, now, price, strict);
            join(
                &mut self.away,
                keep / 2,
                kind,
                |g| &mut g.weight,
                &mut dice,
                &mut self.owed.men,
            );
        }
        // What is over or missing goes to all of them or comes from all, to each by what
        // they have, so that nobody changes places and who has nothing gets nothing.
        self.owed.food += held[0] - self.food_here();
        let pantries = self.homes.iter_mut().map(|h| (h.weight, &mut h.pantry));
        hand_on(&mut self.owed.food, pantries.collect());
        self.owed.money += held[1] - self.money_here();
        let purses = self.homes.iter_mut().map(|h| (h.weight, &mut h.purse));
        let beyond = self.away.iter_mut().map(|g| (g.weight, &mut g.purse));
        hand_on(&mut self.owed.money, purses.chain(beyond).collect());
        // The last pennies are the village's.
        let stores = [&mut self.market.store_g, &mut self.market.treasury];
        let owed = [&mut self.owed.food, &mut self.owed.money];
        for ((owed, store), moved) in owed.into_iter().zip(stores).zip(&mut self.owed.moved) {
            let pays = (*owed).max(-*store);
            *store += pays;
            *owed -= pays;
            *moved += pays.abs();
        }
    }
}

/// Join what is of a kind until no more than `keep` are left or none are alike. Returns
/// how many went.
fn join<T>(
    all: &mut Vec<T>,
    keep: usize,
    kind: impl Fn(&T) -> Kind,
    weight: impl Fn(&mut T) -> &mut i64,
    dice: &mut Dice,
    owed: &mut Vec<i64>,
) -> i64 {
    let before = all.len();
    if before <= keep {
        return 0;
    }
    let mut kinds: Vec<Kind> = all.iter().map(kind).collect();
    while all.len() > keep {
        let pairs = pair(&kinds, all.len() - keep, finest(&kinds, keep), dice, owed);
        if pairs.is_empty() {
            break;
        }
        for (stays, goes) in pairs {
            let more = std::mem::take(&mut kinds[goes].weight);
            kinds[stays].weight += more;
            *weight(&mut all[stays]) += more;
            *weight(&mut all[goes]) = 0;
        }
        all.retain_mut(|one| *weight(one) > 0);
        kinds.retain(|kind| kind.weight > 0);
    }
    (before - all.len()) as i64
}

/// Hand `owed` on to those who hold such goods, in proportion, as far as whole numbers
/// for each of the homes behind them go.
fn hand_on(owed: &mut i64, mut holders: Vec<(i64, &mut i64)>) {
    // The lightest come last, so that little is left.
    holders.sort_by_key(|(weight, _)| Reverse(*weight));
    let total: i128 = holders
        .iter()
        .map(|(weight, held)| i128::from(*weight) * i128::from(**held))
        .sum();
    let (all, mut so_far, mut given) = (i128::from(*owed), 0, 0);
    for (weight, held) in holders {
        if *held == 0 {
            continue;
        }
        let weight = i128::from(weight);
        so_far += weight * i128::from(*held);
        let gets = (all * so_far / total - given) / weight;
        let gets = gets.max(-i128::from(*held));
        given += gets * weight;
        *held += gets as i64;
    }
    *owed -= given as i64;
}

/// The chance that `one` stays and not `other`: by weight, but if there are too many men
/// or women of the ages in which the two differ, so much less that this is expected to be
/// made good.
fn chance_to_stay(one: &Kind, other: &Kind, owed: &[i64]) -> f64 {
    let all = (one.weight + other.weight) as f64;
    let mut apart: Vec<(usize, i64)> = Vec::new();
    let less = other.sexes.iter().map(|(at, by)| (*at, -by));
    for (at, by) in one.sexes.iter().copied().chain(less) {
        match apart.iter_mut().find(|a| a.0 == at) {
            Some(a) => a.1 += by,
            None => apart.push((at, by)),
        }
    }
    let differ: i64 = apart.iter().map(|(_, by)| by * by).sum();
    let too_many: i64 = apart.iter().map(|(at, by)| owed[*at] * by).sum();
    let chance = one.weight as f64 / all;
    if differ == 0 {
        return chance;
    }
    // Never by more than there is room for on both sides, or the light would stay more
    // often than their weight says, and those are mostly homes where something happened.
    let room = chance.min(1.0 - chance);
    chance - (too_many as f64 / (all * differ as f64)).clamp(-room, room)
}

fn place_of(soul: &Soul) -> (usize, i64) {
    let generation = soul.born.div_euclid(36).rem_euclid(GENERATIONS);
    let counts = if soul.sex == Sex::Male { 1 } else { -1 };
    (generation as usize, counts)
}

/// So many of the next in line each is held against.
const NEXT: usize = 6;

/// For how many homes one in need may stand. If all in need are too many for that they
/// share one half of those that are kept, and the others have the other half. One that
/// was heavy before it came to be in need stays so: equal parts of it would fall together.
fn finest(kinds: &[Kind], keep: usize) -> i64 {
    let sum = |of: &dyn Fn(&Kind) -> bool| {
        let homes = kinds.iter().filter(|k| of(k)).map(|k| k.weight);
        homes.sum::<i64>() as f64
    };
    let mean = (sum(&|_| true) / FINE).max(2.0 * sum(&|k| k.needy) / keep.max(1) as f64);
    // Joined up to a limit they stand for three quarters of it on the average.
    (mean * 4.0 / 3.0) as i64
}

/// At most `many` pairs of homes to be joined: who stays and who goes. The light and
/// the like are joined first, and those in need beyond their `fine` weight only if there
/// is nobody else; who stays is drawn by weight.
fn pair(
    kinds: &[Kind],
    many: usize,
    fine: i64,
    dice: &mut Dice,
    owed: &mut Vec<i64>,
) -> Vec<(usize, usize)> {
    owed.resize(GENERATIONS as usize, 0);
    let mut order: Vec<usize> = (0..kinds.len()).collect();
    order.sort_unstable_by_key(|n| {
        let kind = &kinds[*n];
        (kind.heads, kind.fares, kind.trades, kind.oldest, *n)
    });
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    let mut too_heavy = Vec::new();
    for (at, a) in order.iter().enumerate() {
        for b in order[at + 1..].iter().take(NEXT) {
            let (one, other) = (&kinds[*a], &kinds[*b]);
            if one.heads != other.heads {
                break;
            }
            let apart = one.weight as f64 * other.weight as f64 * one.unlike(other);
            if (one.needy || other.needy) && one.weight + other.weight > fine {
                too_heavy.push((apart, *a, *b));
            } else {
                pairs.push((apart, *a, *b));
            }
        }
    }
    if pairs.is_empty() {
        pairs = too_heavy;
    }
    let nearest = |a: &(f64, usize, usize), b: &(f64, usize, usize)| {
        a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2)))
    };
    // Mostly the first few are enough, so the others are sorted only if not.
    let front = pairs.len().min(4 * many);
    if front < pairs.len() {
        pairs.select_nth_unstable_by(front, nearest);
    }
    pairs[..front].sort_unstable_by(nearest);
    let mut taken = vec![false; kinds.len()];
    let mut joined = Vec::new();
    for at in 0..pairs.len() {
        if joined.len() == many {
            break;
        }
        if at == front {
            pairs[front..].sort_unstable_by(nearest);
        }
        let (_, a, b) = pairs[at];
        if !taken[a] && !taken[b] {
            (taken[a], taken[b]) = (true, true);
            let a_older = (kinds[a].oldest, a) < (kinds[b].oldest, b);
            joined.push(if a_older { (a, b) } else { (b, a) });
        }
    }
    // Each stays with the chance of its weight, but all are drawn by one throw: where
    // the older one has stayed, the younger one is the likelier in the next pair of
    // that age. So no generation grows or shrinks by the lot.
    joined.sort_unstable_by_key(|(older, _)| (kinds[*older].oldest, *older));
    let mut lot = dice.unit();
    for (stays, goes) in &mut joined {
        lot += chance_to_stay(&kinds[*stays], &kinds[*goes], owed);
        if lot >= 1.0 {
            lot -= 1.0;
        } else {
            std::mem::swap(stays, goes);
        }
        let more = kinds[*goes].weight;
        for (at, by) in &kinds[*stays].sexes {
            owed[*at] += more * by;
        }
        for (at, by) in &kinds[*goes].sexes {
            owed[*at] -= more * by;
        }
    }
    joined
}

/// What makes two homes alike.
#[derive(Default)]
struct Kind {
    weight: i64,
    /// Women, men, girls and boys: what must be the same.
    heads: u32,
    /// Whether they lack food, work or strength.
    fares: u8,
    /// Whether hunger may strike here within half a year: they are short, have no work or
    /// no silver for a month's food. So it was with 85 in 100 homes that it struck.
    needy: bool,
    /// How many of each trade, four bits each.
    trades: u32,
    oldest: i32,
    /// The place of each in `Owed::men`, and what they count there.
    sexes: Vec<(usize, i64)>,
    /// Days that their food and their silver last.
    food: f64,
    silver: f64,
    health: f64,
}

impl Kind {
    fn of(souls: &[Soul], now: i32, strict: u32) -> Self {
        let (mut heads, mut trades) = (0, 0);
        for soul in souls {
            let grown = soul.age(now) >= 14;
            let sex = u32::from(soul.sex == Sex::Male);
            let place = match strict {
                2 => sex + 2 * u32::from(grown),
                1 => sex,
                _ => 0,
            };
            heads += 1 << (8 * place);
            let slot = slot_of(soul.trade);
            if (trades >> (4 * slot)) & 15 < 15 {
                trades += 1 << (4 * slot);
            }
        }
        let health: i64 = souls.iter().map(|s| i64::from(s.health)).sum();
        Self {
            heads,
            trades,
            oldest: souls.iter().map(|s| s.born).min().unwrap_or(0),
            sexes: souls.iter().map(place_of).collect(),
            health: health as f64 / souls.len().max(1) as f64,
            ..Self::default()
        }
    }

    fn of_home(home: &Home, now: i32, price: i64, strict: u32) -> Self {
        let ails = home.souls.iter().any(|s| s.hungry || s.weak);
        let need = home.need.max(1);
        let silver = (home.purse * 1000 / price) as f64 / need as f64;
        Self {
            weight: home.weight,
            fares: u8::from(home.short) + 2 * u8::from(ails) + 4 * u8::from(home.workless),
            needy: home.short || home.workless || silver < 30.0,
            food: home.pantry as f64 / need as f64,
            silver,
            ..Self::of(&home.souls, now, strict)
        }
    }

    fn of_gone(gone: &Gone, now: i32, price: i64, strict: u32) -> Self {
        let need: i64 = gone.souls.iter().map(|s| daily_need(s.age(now))).sum();
        Self {
            weight: gone.weight,
            silver: (gone.purse * 1000 / price) as f64 / need.max(1) as f64,
            ..Self::of(&gone.souls, now, strict)
        }
    }

    /// Never nothing, so that light ones go before heavy ones.
    fn unlike(&self, other: &Self) -> f64 {
        let years = f64::from((self.oldest - other.oldest).abs()) / 12.0;
        let trades = (0..=NO_TRADE)
            .map(|slot| [self.trades, other.trades].map(|t| (t >> (4 * slot)) & 15))
            .map(|[a, b]| a.abs_diff(b))
            .sum::<u32>();
        let share = |a: f64, b: f64| (a - b).abs() / (a + b + 1.0);
        0.2 + f64::from(self.fares.abs_diff(other.fares).min(1)) * 4.0
            + f64::from(trades)
            + years / 10.0
            + share(self.food, other.food)
            + 2.0 * share(self.silver, other.silver)
            + (self.health - other.health).abs() / f64::from(p::WEAK_AT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Homeland, Sim};

    #[test]
    fn those_behind_a_home_grow_old_one_after_the_other() {
        let mut dice = Dice::new(5, "ages", 0);
        let (mut months, mut passed) = (0, 0);
        for _ in 0..2_000 {
            let mut left = 40;
            for ago in -60..60 {
                let now = how_many_pass(&mut dice, left, ago);
                months += now * i64::from(ago);
                passed += now;
                left -= now;
                if left == 0 {
                    break;
                }
            }
            assert_eq!(left, 0);
        }
        assert_eq!(passed, 80_000);
        // On the average on the day.
        let mean = months as f64 / passed as f64;
        assert!(mean.abs() < 1.0, "{mean}");
        for (ago, passes) in [(-1, 0), (0, 1), (500, 1)] {
            assert_eq!(how_many_pass(&mut dice, 1, ago), passes);
        }
    }

    /// Rare things still happen, as often as they should, and never to a crumb.
    #[test]
    fn pieces_keep_the_mean() {
        let mut dice = Dice::new(3, "pieces", 0);
        for (weight, piece, chance) in [(600, 75, 0.001), (1_000, 75, 0.03), (40, 75, 0.01)] {
            let throws = 400_000;
            let (mut sum, mut hits) = (0, 0);
            for _ in 0..throws {
                let many = how_many(&mut dice, weight, chance);
                let many = in_pieces(&mut dice, many, weight, piece);
                assert!(many % piece == 0 || many == weight, "{many} of {weight}");
                sum += many;
                hits += i64::from(many > 0);
            }
            let (mean, meant) = (sum as f64 / throws as f64, weight as f64 * chance);
            // Five times what luck explains.
            let luck = 5.0 * mean * 1.5 / (hits as f64).sqrt();
            assert!((mean - meant).abs() < luck, "{weight} x {chance}: {mean}");
        }
    }

    /// Else the light ones, or the old, would slowly win.
    #[test]
    fn who_stays_is_drawn_by_weight() {
        let mut dice = Dice::new(1, "pairs", 0);
        let kinds = |weights: [i64; 6]| {
            let of = |(n, weight)| Kind {
                weight,
                oldest: n as i32 / 2 * 1_000 + n as i32,
                heads: n as u32 / 2,
                ..Kind::default()
            };
            weights.into_iter().enumerate().map(of).collect::<Vec<_>>()
        };
        let weights = [1, 9, 30, 10, 5, 5];
        let (kinds, throws) = (kinds(weights), 40_000);
        let mut stayed = [0; 6];
        for _ in 0..throws {
            for (stays, _) in pair(&kinds, 3, 0, &mut dice, &mut Vec::new()) {
                stayed[stays] += 1;
            }
        }
        for (n, stayed) in stayed.into_iter().enumerate() {
            let meant = weights[n] as f64 / (weights[n] + weights[n ^ 1]) as f64;
            let share = f64::from(stayed) / f64::from(throws);
            assert!((share - meant).abs() < 0.0125, "{n}: {share} for {meant}");
        }
    }

    /// Those in need are not joined beyond their limit as long as there are others.
    #[test]
    fn those_in_need_are_joined_last() {
        let of = |needy, weight| Kind {
            needy,
            weight,
            heads: u32::from(needy),
            ..Kind::default()
        };
        let mut dice = Dice::new(2, "need", 0);
        let mut joined = |kinds: &[Kind], fine| {
            let pairs = pair(kinds, 9, fine, &mut dice, &mut Vec::new());
            let needy = pairs.iter().filter(|(stays, _)| kinds[*stays].needy);
            [needy.count(), pairs.len()]
        };
        let town = [of(true, 2), of(true, 3), of(false, 20), of(false, 30)];
        assert_eq!(joined(&town, 4), [0, 1]);
        assert_eq!(joined(&town, 5), [1, 2]);
        assert_eq!(joined(&town[..2], 4), [1, 1]);
        // Three homes in 3,840, or an equal share of half the rows; both by a third more.
        assert_eq!(finest(&[of(true, 384), of(false, 3_456)], 400), 4);
        assert_eq!(finest(&[of(true, 1_800), of(false, 2_040)], 400), 12);
    }

    /// A man too many makes it less likely that another stays, but on the average it is
    /// the weight that says who does, also for a light one against a heavy one.
    #[test]
    fn too_many_men_of_an_age_are_made_good() {
        let of = |weight, sexes: &[(usize, i64)]| Kind {
            weight,
            sexes: sexes.to_vec(),
            ..Kind::default()
        };
        let (son, daughter) = (of(1, &[(3, 1), (5, -1)]), of(40, &[(3, -1), (5, 1)]));
        let chance = |debt: i64| {
            let mut owed = vec![0; GENERATIONS as usize];
            owed[3] = debt;
            chance_to_stay(&son, &daughter, &owed)
        };
        let meant = 1.0 / 41.0;
        assert_eq!(chance(0), meant);
        assert!(chance(2) < meant && chance(-2) > meant);
        for debt in [1, 7, 400, 100_000] {
            assert!(chance(debt) >= 0.0);
            assert!((chance(debt) + chance(-debt) - 2.0 * meant).abs() < 1e-12);
        }
        // Where the two are alike there is nothing to make good.
        assert_eq!(chance_to_stay(&son, &son, &[9; GENERATIONS as usize]), 0.5);

        // Of many that are joined one after the other as many sons stay as were there.
        let (mut dice, mut owed) = (Dice::new(4, "sons", 0), Vec::new());
        let kinds = [of(5, &[(3, 1), (5, -1)]), of(5, &[(3, -1), (5, 1)])];
        for _ in 0..2_000 {
            pair(&kinds, 1, 0, &mut dice, &mut owed);
            assert!(owed[3].abs() <= 20, "{}", owed[3]);
        }
    }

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
                assert!(town.houses() <= i64::from(town.land.home_plots));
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
