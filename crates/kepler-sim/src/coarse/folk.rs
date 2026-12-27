//! Births, deaths, weddings, trades, and who comes and goes. Once a month.
//!
//! The rules and odds of `systems::demography` and `systems::migration`, thrown for
//! the people of a home by age, sex and trade. `approximate`: nobody has kin beyond
//! their own roof, so orphans go to any home that can feed them, not to an aunt, and
//! whether bride and groom are cousins nobody knows.

use std::cmp::Reverse;

use super::log::Told;
use super::numbers::{demography as d, fever as v, migration as m, people as p};
use super::wards::Of;
use super::weigh::{PARTS, how_many, how_many_pass, in_pieces};
use super::{
    Counts, Death, Fates, Gone, Home, Lived, NO_TRADE, NOBODY, Soul, homes, next_number, slot_of,
    told, trade_slot,
};
use crate::clock::{DAY, MONTH, Tick, YEAR};
use crate::customs::{CustomKind, Lesson};
use crate::dice::Dice;
use crate::events::{ArriveReason, DeathReason, LeaveReason};
use crate::homeland::Drinks;
use crate::ids::EventId;
use crate::people::{MAX, Occupation, Sex, daily_need};
use crate::world::{BASE_PRICE, FieldStage, RiverBand, SoilBand, StoreBand};

/// What strangers bring in their purse for each head, pence, and the food anybody
/// brings, days: `World::newcomers`, `World::settle`.
const PURSE_A_HEAD: i64 = 5_000;
const PACK_DAYS: i64 = 7;
/// Months away after which nobody comes back: `migration::MAX_AWAY`.
pub(super) const MAX_AWAY: i32 = 15 * 12;
/// Months between births: `demography::BIRTH_SPACING`.
const BIRTH_SPACING: i32 = 20;

pub(super) fn yearly_risk(age: i32) -> f64 {
    if age < d::INFANT_UNTIL {
        d::INFANT_RISK
    } else if age < d::ADULT_AGE {
        d::CHILD_RISK
    } else {
        let past = f64::from((age - d::AGEING_FROM).max(0));
        (d::ADULT_RISK * (past / d::RISK_DOUBLING_YEARS).exp2()).min(0.999)
    }
}

/// Risk a month, by age.
pub(super) fn monthly_risks() -> &'static [f64; 128] {
    static RISKS: std::sync::OnceLock<[f64; 128]> = std::sync::OnceLock::new();
    RISKS.get_or_init(|| {
        std::array::from_fn(|age| 1.0 - (1.0 - yearly_risk(age as i32)).powf(1.0 / 12.0))
    })
}

/// What somebody of an age needs a day.
static NEEDS: [i32; 128] = {
    let mut needs = [0; 128];
    let mut age = 0;
    while age < needs.len() {
        needs[age] = daily_need(age as i32) as i32;
        age += 1;
    }
    needs
};

fn risk(age: i32) -> f64 {
    monthly_risks()[age.clamp(0, 127) as usize]
}

fn lost_health(health: i32) -> f64 {
    f64::from((d::FRAIL_HEALTH - health).max(0))
}

fn fertility(age: i32, hunger: i32, health: i32) -> f64 {
    let (first, last) = d::MOTHER_AGES;
    let by_age = if age < first || age > last {
        0.0
    } else if age <= d::FERTILITY_DECLINES_AFTER {
        1.0
    } else {
        f64::from(last + 1 - age) / f64::from(last + 1 - d::FERTILITY_DECLINES_AFTER)
    };
    let (from, stop) = d::BIRTH_HUNGER;
    let fed = (f64::from(stop - hunger) / f64::from(stop - from)).clamp(0.0, 1.0);
    let well = (f64::from(health) / f64::from(d::FRAIL_HEALTH)).clamp(0.0, 1.0);
    by_age * fed * well
}

impl Counts {
    pub(super) fn month_of_people(&mut self) {
        let now = self.months();
        let mut dice = self.dice("coarse demography");
        self.deaths(&mut dice, now);
        self.working_life(&mut dice, now);
        self.births(&mut dice, now);
        self.weddings(&mut dice, now);
        self.care(&mut dice, now);
        self.forget_empty_homes();
        self.recount(true);
        let mut dice = self.dice("coarse migration");
        // Strangers keep away from wards where somebody goes short.
        let open = 1.0 - self.share_near(self.short_houses() as i64);
        if self.leaving(&mut dice, now) {
            self.forget_empty_homes();
            self.recount(false);
        }
        // One household a month for each village that this one is as large as. By the rule
        // of moves all who come are from other villages.
        let strangers = !self.rules.moves && open > 0.0;
        let mut left = if strangers { self.scale } else { 0 };
        let party = match self.keep {
            Some(_) => (self.scale + 15) / 16,
            None => 1,
        };
        while left > 0 {
            if self.arriving(party.min(left), open, &mut dice, now) {
                self.recount(false);
            }
            left -= party;
        }
        self.moves.close_month();
    }

    pub(super) fn forget_empty_homes(&mut self) {
        let (fates, now) = (&mut self.fates, self.tick);
        self.homes.retain(|h| {
            if h.souls.is_empty() {
                fates.end(h.house, now);
            }
            !h.souls.is_empty()
        });
    }

    /// Months since the founding. Ages are whole at the end of each.
    pub(super) fn months(&self) -> i32 {
        (self.tick / MONTH) as i32
    }

    // ---- deaths ------------------------------------------------------------

    fn deaths(&mut self, dice: &mut Dice, now: i32) {
        let nursing = self.works.gains().risk as f64 / 1000.0;
        let piece = self.piece();
        let (mut starved, mut other, mut early) = (0, 0, 0);
        // Homes that lost somebody to hunger, and a child to something else.
        let (mut starved_in, mut child_in) = (0, 0);
        let (fates, tick) = (&mut self.fates, self.tick);
        let told_before = fates.deaths.len();
        // Of those that parted from the others here: who is still to be asked, and
        // whether hunger has taken somebody of them already.
        let (first, mut parted) = (self.homes.len(), Vec::new());
        let mut h = 0;
        while h < self.homes.len() {
            let (mut n, mut counted) = match h.checked_sub(first) {
                Some(at) => parted[at],
                None => (0, false),
            };
            while n < self.homes[h].souls.len() {
                let weight = self.homes[h].weight;
                let soul = &self.homes[h].souls[n];
                let age = soul.age(now);
                let nursed = if age <= d::OLD_AGE { nursing } else { 1.0 };
                let background = risk(age) * nursed;
                let ails = soul.hungry | soul.weak | (i32::from(soul.health) < d::FRAIL_HEALTH);
                let mut roll = if weight == 1 { dice.unit() } else { 0.0 };
                if !ails && weight == 1 && roll >= background {
                    n += 1;
                    continue;
                }
                let lost = lost_health(i32::from(soul.health));
                let frailty =
                    1.0 + (d::FRAIL_MAX_FACTOR - 1.0) * lost / f64::from(d::FRAIL_HEALTH - 1);
                let starving = soul.hungry || soul.weak;
                let extra = if starving {
                    d::FAMINE_RISK * (lost / f64::from(d::FRAIL_HEALTH)).powi(2)
                } else {
                    0.0
                };
                let odds = background * frailty + extra;
                let mut heads = weight;
                if weight > 1 {
                    if soul.health > 0 {
                        heads = how_many(dice, weight, odds);
                        heads = in_pieces(dice, heads, weight, piece);
                    }
                    // What it is that takes them, all alike.
                    roll = dice.unit() * odds;
                }
                if heads == 0 || (weight == 1 && soul.health > 0 && roll >= odds) {
                    n += 1;
                    continue;
                }
                let reason = if soul.health <= 0 && soul.hungry {
                    DeathReason::Starvation
                } else if starving && (soul.health <= 0 || roll >= background) {
                    DeathReason::Weakness
                } else {
                    of_age_or_mishap(age)
                };
                let hunger = matches!(reason, DeathReason::Starvation | DeathReason::Weakness);
                if hunger {
                    starved += heads;
                    starved_in += if counted { 0 } else { heads };
                } else {
                    early += heads * i64::from(reason == DeathReason::Misfortune);
                    other += heads;
                    let child = age < super::numbers::works::CHILD_UNDER_AGE;
                    child_in += if child { heads } else { 0 };
                }
                fates.death(soul, tick, reason, false);
                let of = Self::part(&mut self.homes, h, heads);
                self.homes[of].lose(n);
                if of == h {
                    counted |= hunger;
                } else {
                    parted.push((n, counted | hunger));
                    n += 1;
                }
            }
            let home = &mut self.homes[h];
            h += 1;
            if home.souls.is_empty() {
                self.market.store_g += home.weight * std::mem::take(&mut home.pantry);
                self.market.treasury += home.weight * std::mem::take(&mut home.purse);
            }
        }
        self.census.died += starved + other;
        self.census.starved += starved;
        self.year.died += other as u32;
        self.moves.gone(starved + other);
        self.mourn(told(early), 700, 200);
        self.mourn(told(starved), 800, 250);
        if child_in > 0 {
            self.live_through(Lived::ChildDied, self.origin, Of::Homes(child_in));
        }
        if starved > 0 {
            let because = [self.market.band_event, self.market.haul];
            let event = self.tell(
                Told::Starved {
                    heads: told(starved),
                },
                &because,
            );
            for death in &mut self.fates.deaths[told_before..] {
                let hunger = matches!(
                    death.reason,
                    DeathReason::Starvation | DeathReason::Weakness
                );
                death.event = hunger.then_some(event);
            }
            let homes = Of::Homes(starved_in);
            self.learn(Lesson::HungerKilled, event, homes);
            let plenty = self.stocks.iter().any(|s| {
                s.last_won.is_some()
                    && s.full_permille >= super::numbers::customs::PLENTIFUL_PERMILLE
            });
            if plenty {
                self.learn(Lesson::HungerAmidPlenty, event, homes);
            }
        }
        // Beyond the map people age and die too, reckoned once a year.
        if self.tick % YEAR == 0 {
            let (fates, tick) = (&mut self.fates, self.tick);
            for gone in &mut self.away {
                let before = gone.souls.len();
                gone.souls.retain(|s| {
                    let age = s.age(now);
                    let lives = dice.unit() >= yearly_risk(age);
                    if !lives {
                        fates.death(s, tick, of_age_or_mishap(age), true);
                    }
                    lives
                });
                self.census.away_died += gone.weight * (before - gone.souls.len()) as i64;
            }
            // Who never comes back is still somewhere, but no longer followed, and what
            // they own stays beyond the map.
            let followed = |g: &mut Gone| now - g.since <= MAX_AWAY && !g.souls.is_empty();
            let lost: Vec<Gone> = self.away.extract_if(.., |g| !followed(g)).collect();
            for gone in lost {
                self.lose_sight(gone);
            }
        }
    }

    pub(super) fn lose_sight(&mut self, gone: Gone) {
        let heads = gone.weight * gone.souls.len() as i64;
        self.census.away_lost += heads;
        self.money.spent += gone.weight * gone.purse;
        if gone.souls.is_empty() {
            self.fates.end(gone.house, self.tick);
        } else if gone.souls.iter().any(Soul::was_seen) {
            self.fates.lost.push(gone);
        } else {
            self.nameless += heads;
        }
    }

    // ---- trades ------------------------------------------------------------

    fn working_life(&mut self, dice: &mut Dice, now: i32) {
        // Who comes of age this month, or grows too old to work.
        let turns = |soul: &Soul| {
            let until = match soul.trade {
                Occupation::Child => d::ADULT_AGE,
                Occupation::Elder => i32::MAX / 12,
                _ => d::RETIREMENT_AGE,
            };
            soul.is_aged(until, now)
        };
        for h in 0..self.homes.len() {
            if !self.homes[h].souls.iter().any(turns) {
                continue;
            }
            for n in 0..self.homes[h].souls.len() {
                let soul = self.homes[h].souls[n];
                let age = soul.age(now);
                if soul.trade == Occupation::Child && age >= d::ADULT_AGE {
                    let trade = self.choose_trade(&self.homes[h], &soul, dice);
                    if let Some(slot) = trade_slot(trade) {
                        self.of_trade[slot] += self.homes[h].weight;
                    }
                    let soul = &mut self.homes[h].souls[n];
                    soul.trade = trade;
                    // Grown up, they are no longer somebody's to take along.
                    soul.family = 0;
                } else if let Some(slot) = trade_slot(soul.trade)
                    && age >= d::RETIREMENT_AGE
                {
                    self.of_trade[slot] -= self.homes[h].weight;
                    self.homes[h].souls[n].trade = Occupation::Elder;
                }
            }
        }
    }

    fn choose_trade(&self, home: &Home, soul: &Soul, dice: &mut Dice) -> Occupation {
        let profile = self.homeland.profile();
        let gains = self.works.gains();
        let trades = &profile.trades;
        let parents: Vec<Occupation> = home
            .souls
            .iter()
            .filter(|p| soul.family != 0 && p.family == soul.family && p.trade.works())
            .map(|p| p.trade)
            .collect();
        let mut trade = if !parents.is_empty() && dice.chance(d::PARENT_TRADE_CHANCE) {
            *dice.pick(&parents)
        } else {
            trades.nth(dice.below(10))
        };
        let arable = self.arable_ha(&gains);
        let farmers_enough = self.of_trade[0] as f64 > arable / profile.crop.ha_per_farmer.0;
        // Hands a living has, of those it can use.
        let manned = |l: &crate::homeland::Living| {
            let slot = trade_slot(l.trade).unwrap_or(0);
            self.of_trade[slot] as f64 / self.room_for_hands(l, &gains)
        };
        let mut livings = profile.livings.iter().filter(|l| l.hands > 0.0);
        let no_room = match trade {
            Occupation::Farmer => farmers_enough,
            _ => livings.any(|l| l.trade == trade && manned(l) >= 1.0),
        };
        if no_room {
            trade = *dice.pick(trades.open);
        }
        if trades.open.contains(&trade) {
            let short = profile
                .livings
                .iter()
                .zip(&self.stocks)
                .filter(|(l, s)| l.hands > 0.0 && s.last_won.is_some())
                .map(|(l, _)| (manned(l), l.trade))
                .filter(|(share, _)| *share < d::SHORT_HANDED_SHARE)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, trade)) = short {
                return trade;
            }
        }
        let sown = self.fields.sown_m2 as f64 / 10_000.0;
        let underworked = self.fields.sown_before
            && self.fields.stage != FieldStage::Sowing
            && sown < d::UNDERWORKED_SHARE * arable;
        if !farmers_enough && underworked {
            Occupation::Farmer
        } else {
            trade
        }
    }

    fn room_for_hands(&self, living: &crate::homeland::Living, gains: &crate::works::Gains) -> f64 {
        let hands = living.hands * self.scale as f64;
        if living.of_the_land {
            hands * gains.land as f64 / 1000.0
        } else {
            hands
        }
    }

    // ---- births and weddings -----------------------------------------------

    fn births(&mut self, dice: &mut Dice, now: i32) {
        let (mut born, piece) = (0, self.piece());
        // Of those that parted from the others here: who is still to be asked.
        let (first, mut parted) = (self.homes.len(), Vec::new());
        let mut h = 0;
        while h < self.homes.len() {
            let from = h.checked_sub(first).map_or(0, |at| parted[at]);
            for n in from..self.homes[h].souls.len() {
                let mother = &self.homes[h].souls[n];
                let may = (mother.sex == Sex::Female)
                    & mother.wed
                    & (now - mother.last_birth >= BIRTH_SPACING);
                if !may {
                    continue;
                }
                let mother = *mother;
                let odds = fertility(
                    mother.age(now),
                    i32::from(mother.hunger),
                    i32::from(mother.health),
                );
                let weight = self.homes[h].weight;
                let many = how_many(dice, weight, d::BIRTH_CHANCE * odds);
                let many = in_pieces(dice, many, weight, piece);
                if many == 0 {
                    continue;
                }
                let girls = how_many(dice, many, 0.5);
                let girls = in_pieces(dice, girls, many, piece);
                for (sex, heads) in [(Sex::Female, girls), (Sex::Male, many - girls)] {
                    if heads == 0 {
                        continue;
                    }
                    let of = Self::part(&mut self.homes, h, heads);
                    if of != h {
                        parted.push(n + 1);
                    }
                    let home = &mut self.homes[of];
                    home.souls[n].last_birth = now;
                    let id = next_number(&mut self.numbered);
                    let mut child = Soul::new(id, now, sex, Occupation::Child, mother.family);
                    child.mother = mother.id;
                    child.father = home.husband(&mother).map_or(NOBODY, |f| f.id);
                    home.souls.push(child);
                    home.settled = false;
                }
                born += many;
            }
            h += 1;
        }
        self.census.born += born;
        self.year.born += born as u32;
        self.bring_up(told(born));
        self.moves.come(born, false);
    }

    fn weddings(&mut self, dice: &mut Dice, now: i32) {
        let free = |s: &Soul| {
            let (from, to) = d::MARRYING_AGES;
            !s.wed & s.is_aged(from, now) & !s.is_aged(to + 1, now)
        };
        let mut plots = i64::from(self.land.home_plots) - {
            let lived_in = self.homes.iter().filter(|h| !h.souls.is_empty());
            lived_in.map(|h| h.weight).sum::<i64>()
        };
        let grows = self.builds();
        let mut men: Vec<(usize, i32)> = Vec::new();
        for (h, home) in self.homes.iter().enumerate() {
            let single = home.souls.iter().filter(|s| (s.sex == Sex::Male) & free(s));
            men.extend(single.map(|s| (h, s.born)));
        }
        let ample = self.market.band == StoreBand::Ample;
        let (mut wed, piece) = (0, self.piece());
        for bride_home in 0..self.homes.len() {
            // Whoever is on the list when the month ends, by the month of birth.
            let brides: Vec<i32> = self.homes[bride_home]
                .souls
                .iter()
                .filter(|s| (s.sex == Sex::Female) & free(s))
                .map(|s| s.born)
                .collect();
            for born in brides {
                let custom = self.customs.roof();
                let roof = if grows && plots <= 0 {
                    custom.max(d::CROWDED_ROOF)
                } else {
                    custom
                };
                if roof == 0 && plots <= 0 {
                    break;
                }
                let age = (now - born) / 12;
                let suits = |(h, b): &(usize, i32)| {
                    *h != bride_home && ((now - b) / 12 - age).abs() <= d::MARRIAGE_AGE_GAP
                };
                // Each of the brides behind this one looks for herself, or as many as
                // there are of him.
                let mut left = self.homes[bride_home].weight;
                let part = piece.max((left + PARTS - 1) / PARTS);
                while left > 0 {
                    let homes = &self.homes;
                    let suitors = men.iter().filter(|m| suits(m)).map(|m| homes[m.0].weight);
                    let suitors = suitors.sum::<i64>();
                    if suitors == 0 {
                        break;
                    }
                    let mut nth = dice.below(suitors as usize) as i64;
                    let at = (0..men.len()).filter(|i| suits(&men[*i])).find(|i| {
                        nth -= homes[men[*i].0].weight;
                        nth < 0
                    });
                    let Some(at) = at else {
                        break;
                    };
                    let (groom_home, groom_born) = men[at];
                    let grooms = homes[groom_home].weight;
                    let brides = left.min(grooms.max(part));
                    left -= brides;
                    let find = |home: &Home, sex: Sex, born: i32| {
                        let mut souls = home.souls.iter();
                        souls.position(|s| s.sex == sex && s.born == born && free(s))
                    };
                    let (Some(bride), Some(groom)) = (
                        find(&homes[bride_home], Sex::Female, born),
                        find(&homes[groom_home], Sex::Male, groom_born),
                    ) else {
                        break;
                    };
                    let mut chance = d::WEDDING_CHANCE * self.dares([bride_home, groom_home]);
                    if !ample {
                        chance *= d::SHORT_STORE_FACTOR;
                    }
                    if homes[bride_home].souls[bride].hungry
                        || homes[groom_home].souls[groom].hungry
                    {
                        chance *= d::HUNGRY_FACTOR;
                    }
                    let couples = how_many(dice, brides, chance).min(grooms);
                    let couples = in_pieces(dice, couples, brides.min(grooms), piece);
                    if couples == 0 {
                        continue;
                    }
                    let room = |host: usize, guest: usize, who: usize| {
                        let mouths = homes[host].souls.len() + homes[guest].movers(who).len();
                        (mouths <= roof).then_some(host)
                    };
                    let under = room(groom_home, bride_home, bride)
                        .or_else(|| room(bride_home, groom_home, groom));
                    if under.is_none() && plots <= 0 {
                        continue;
                    }
                    // No more of them settle than there are plots, or for years nobody
                    // could come.
                    let couples = match under {
                        Some(_) => couples,
                        None => couples.min(plots),
                    };
                    if couples == grooms {
                        men.swap_remove(at);
                    }
                    let his = Self::part(&mut self.homes, groom_home, couples);
                    let hers = Self::part(&mut self.homes, bride_home, couples);
                    let under = under.map(|host| if host == groom_home { his } else { hers });
                    self.marry((his, groom), (hers, bride), under);
                    plots -= couples * i64::from(under.is_none());
                    for h in [his, hers] {
                        plots += couples * i64::from(self.homes[h].souls.is_empty());
                    }
                    wed += couples;
                }
            }
        }
        self.year.wed += wed as u32;
    }

    /// They live under the roof of one of them, or in a home of their own.
    pub(super) fn marry(
        &mut self,
        groom: (usize, usize),
        bride: (usize, usize),
        roof: Option<usize>,
    ) {
        let to = roof.unwrap_or_else(|| {
            self.homes.push(Home {
                weight: self.homes[groom.0].weight,
                ..Home::default()
            });
            self.homes.len() - 1
        });
        let family = self.homes[to].fresh_family();
        for (from, who) in [groom, bride] {
            if from == to {
                let old = self.homes[to].souls[who].family;
                for soul in &mut self.homes[to].souls {
                    if old != 0 && soul.family == old && soul.trade == Occupation::Child {
                        soul.family = family;
                    }
                }
                self.homes[to].souls[who].family = family;
                self.homes[to].souls[who].wed = true;
                continue;
            }
            let movers = self.homes[from].movers(who);
            let mut party = self.homes[from].split(&movers);
            for soul in &mut party.souls {
                soul.family = family;
                soul.wed = soul.trade != Occupation::Child;
            }
            self.homes[to].join(party);
        }
    }

    // ---- care --------------------------------------------------------------

    /// Orphans and lone old people move in with a home that can feed them.
    fn care(&mut self, dice: &mut Dice, now: i32) {
        let alone = |h: &Home| {
            !h.souls.is_empty()
                && (h.souls.iter().all(|s| !s.is_aged(d::ADULT_AGE, now))
                    || matches!(&h.souls[..], [only] if only.age(now) > d::LONE_ELDER_AGE))
        };
        let (mut heads, mut homes) = (0, 0);
        let piece = self.piece();
        for from in 0..self.homes.len() {
            let home = &self.homes[from];
            let due = match &home.souls[..] {
                [only] if only.is_aged(d::ADULT_AGE, now) => {
                    let old = 12 * (d::LONE_ELDER_AGE + 1);
                    let due = how_many_pass(dice, home.weight, now - only.born - old);
                    in_pieces(dice, due, home.weight, piece)
                }
                _ if alone(home) => home.weight,
                _ => 0,
            };
            if due == 0 {
                continue;
            }
            let from = Self::part(&mut self.homes, from, due);
            // Each of the homes behind this one looks for itself, or as many as find room.
            while self.homes[from].weight > 0 && !self.homes[from].souls.is_empty() {
                let guests = self.homes[from].souls.len();
                let burden = |h: &Home, more: usize| {
                    let workers = h.souls.iter().filter(|s| s.trade.works()).count();
                    (h.souls.len() + more) * 100 / workers.max(1)
                };
                let able: Vec<usize> = (0..self.homes.len())
                    .filter(|h| *h != from && !self.homes[*h].souls.is_empty())
                    .filter(|h| !alone(&self.homes[*h]))
                    .collect();
                let kin: Vec<usize> = able
                    .iter()
                    .copied()
                    .filter(|h| burden(&self.homes[*h], guests) <= d::FULL_HOUSE)
                    .collect();
                let to = if kin.is_empty() {
                    able.into_iter().max_by_key(|h| {
                        let home = &self.homes[*h];
                        (Reverse(burden(home, 0)), home.pantry, home.purse)
                    })
                } else {
                    let all = kin.iter().map(|h| self.homes[*h].weight).sum::<i64>();
                    let mut nth = dice.below(all as usize) as i64;
                    kin.into_iter().find(|h| {
                        nth -= self.homes[*h].weight;
                        nth < 0
                    })
                };
                let Some(to) = to else { break };
                let many = self.homes[from].weight.min(self.homes[to].weight);
                let to = Self::part(&mut self.homes, to, many);
                let last = many == self.homes[from].weight;
                let from = Self::part(&mut self.homes, from, many);
                let all: Vec<usize> = (0..guests).collect();
                let mut party = self.homes[from].split(&all);
                let family = self.homes[to].fresh_family();
                for soul in &mut party.souls {
                    soul.family = if soul.trade == Occupation::Child {
                        family
                    } else {
                        0
                    };
                }
                self.homes[to].join(party);
                heads += many as u32 * guests as u32;
                homes += many;
                if last {
                    break;
                }
            }
        }
        if heads > 0 {
            self.year.taken_in += heads;
            self.learn(Lesson::LeftAlone, self.origin, Of::Homes(homes));
        }
    }

    // ---- leaving -----------------------------------------------------------

    /// Returns whether anybody left.
    fn leaving(&mut self, dice: &mut Dice, now: i32) -> bool {
        let (mouths, piece) = (self.need, self.piece());
        let (mut hungry, mut workless) = (0, 0);
        // Out of so many homes.
        let mut out_of = [0; 2];
        let dread = self.dread();
        let mut fled = [false; 2];
        for h in 0..self.homes.len() {
            let home = &self.homes[h];
            if !home.short && !home.workless {
                continue;
            }
            let fit: Vec<usize> = (0..home.souls.len())
                .filter(|n| !home.souls[*n].weak)
                .collect();
            // As many of them as dread a god leave sooner.
            let dreads = dread.map_or(0, |(share, _)| how_many(dice, home.weight, share));
            let part = dreads as f64 / home.weight as f64;
            let sooner = |chance: f64| part * (chance * m::FLEES).min(1.0) + (1.0 - part) * chance;
            if home.short && home.short_days >= m::HUNGER_AFTER_DAYS && home.may_travel(&fit, now) {
                let many = how_many(dice, home.weight, sooner(self.hunger_chance(home, mouths)));
                let many = in_pieces(dice, many, home.weight, piece);
                if many > 0 {
                    fled[0] |= dreads > 0;
                    out_of[0] += many;
                    let of = Self::part(&mut self.homes, h, many);
                    hungry += self.depart(of, &fit, now);
                    if of == h {
                        continue;
                    }
                }
            }
            let home = &self.homes[h];
            let month = 30 * home.need * self.market.price / 1000;
            if !home.workless || home.idle_days < m::IDLE_AFTER_DAYS || home.purse > month {
                continue;
            }
            let lone: Vec<usize> = fit
                .iter()
                .copied()
                .filter(|n| home.may_go_alone(*n, now))
                .collect();
            let weight = home.weight;
            let many = if lone.is_empty() {
                0
            } else {
                let many = how_many(dice, weight, sooner(m::LONE_LEAVE));
                in_pieces(dice, many, weight, piece)
            };
            let travels = home.may_travel(&fit, now);
            if many > 0 {
                fled[1] |= dreads > 0;
                out_of[1] += many;
                let goer = *dice.pick(&lone);
                let of = Self::part(&mut self.homes, h, many);
                workless += self.depart(of, &[goer], now);
            }
            if many < weight && travels {
                let stayed = weight - many;
                let many = how_many(dice, stayed, sooner(m::IDLE_HOUSEHOLD_LEAVE));
                let many = in_pieces(dice, many, stayed, piece);
                if many > 0 {
                    fled[1] |= dreads > 0;
                    out_of[1] += many;
                    let h = Self::part(&mut self.homes, h, many);
                    workless += self.depart(h, &fit, now);
                }
            }
        }
        let reasons = [
            (hungry, LeaveReason::Hunger, Lesson::LeftHungry),
            (workless, LeaveReason::NoWork, Lesson::LeftWorkless),
        ];
        for ((heads, reason, lesson), homes) in reasons.into_iter().zip(out_of) {
            if heads > 0 {
                let mut because = vec![self.market.band_event, self.market.haul];
                if reason == LeaveReason::NoWork {
                    because.splice(0..0, self.market.dear);
                }
                let heads = told(heads);
                if fled[usize::from(reason == LeaveReason::NoWork)] {
                    because.extend(dread.map(|(_, deed)| deed));
                }
                let event = self.tell(Told::Left { heads, reason }, &because);
                self.learn(lesson, event, Of::Homes(homes));
            }
        }
        hungry + workless > 0
    }

    fn hunger_chance(&self, home: &Home, mouths: i64) -> f64 {
        let days = f64::from(home.short_days - m::HUNGER_AFTER_DAYS)
            / f64::from(m::HUNGER_FULL_DAYS - m::HUNGER_AFTER_DAYS);
        let hungry = home.souls.iter().filter(|s| s.hungry).count() as f64;
        let hungry = hungry / home.souls.len() as f64;
        let granary = match self.market.band {
            StoreBand::Empty => 1.0,
            StoreBand::Low => 0.5,
            StoreBand::Ample => 0.0,
        };
        let severity = m::WEIGHT_DAYS * days.clamp(0.0, 1.0)
            + m::WEIGHT_HUNGRY * hungry
            + m::WEIGHT_GRANARY * granary;
        let pressure = m::HUNGER_LEAVE_MIN + (m::HUNGER_LEAVE_MAX - m::HUNGER_LEAVE_MIN) * severity;
        pressure * self.hopelessness(mouths)
    }

    fn hopelessness(&self, mouths: i64) -> f64 {
        if self.market.band == StoreBand::Ample {
            return 1.0;
        }
        let days = self.market.days_of_food * mouths / self.need.max(1);
        let share = days as f64 / self.horizon_days() as f64;
        ((m::ENOUGH_SHARE - share) / (m::ENOUGH_SHARE - m::HOPELESS_SHARE)).clamp(0.0, 1.0)
    }

    pub(super) fn depart(&mut self, h: usize, who: &[usize], now: i32) -> i64 {
        let weight = self.homes[h].weight;
        let mut party = self.homes[h].split(who);
        self.food.carried_out += weight * party.pantry;
        for soul in &mut party.souls {
            (soul.hungry, soul.weak) = (false, false);
        }
        let heads = weight * party.souls.len() as i64;
        let eats: i64 = party.souls.iter().map(|s| daily_need(s.age(now))).sum();
        self.need -= weight * eats;
        if self.homes[h].souls.is_empty() {
            // The household goes on, elsewhere.
            party.house = std::mem::replace(&mut self.homes[h].house, NOBODY);
        }
        self.away.push(Gone {
            house: party.house,
            weight,
            since: now,
            souls: party.souls,
            purse: party.purse,
        });
        self.census.left += heads;
        self.moves.gone(heads);
        heads
    }

    // ---- arriving ----------------------------------------------------------

    /// So many households think of coming, all of one mind. Returns whether any came.
    fn arriving(&mut self, many: i64, open: f64, dice: &mut Dice, now: i32) -> bool {
        if self.homes.is_empty() {
            return self.resettle(many, dice, now);
        }
        if self.market.band != StoreBand::Ample {
            return false;
        }
        let today = self.tick.rem_euclid(YEAR) / DAY;
        let expected = self.homeland.profile().haul.expected;
        let to_harvest = (expected - today - 1).rem_euclid(YEAR / DAY) + 1;
        let draws = self.market.days_of_food > to_harvest && self.market.price <= BASE_PRICE;
        let plenty = if draws { m::ARRIVE_FOR_PLENTY } else { 0.0 };
        let pull = plenty + m::ARRIVE_FOR_WORK * self.idle_land();
        // Who hears that they live in dread of a god stays away.
        let at_peace = 1.0 - self.dread().map_or(0.0, |(share, _)| share);
        let welcome = pull * self.customs.welcome_percent() as f64 / 100.0;
        let mut comes = open * (welcome * at_peace);
        // Where there is room for a few of them only, it is enough that as many are
        // drawn here.
        let room = (i64::from(self.land.home_plots) - self.houses()).max(1);
        if room < many {
            comes = 1.0 - (1.0 - comes).powf(many as f64 / room as f64);
        }
        if !dice.chance(comes) {
            return false;
        }
        let reason = if dice.chance(plenty / pull) {
            ArriveReason::Plenty
        } else {
            ArriveReason::Work
        };
        self.welcome(reason, many, dice, now)
    }

    pub(super) fn idle_land(&self) -> f64 {
        let profile = self.homeland.profile();
        let gains = self.works.gains();
        let livings = profile.livings.iter();
        let hands: f64 = livings.map(|l| self.room_for_hands(l, &gains)).sum();
        let workers: i64 = self.of_trade[..4].iter().sum();
        let ha = profile.crop.ha_per_farmer.1;
        let land = self.arable_ha(&gains) + hands * ha;
        (1.0 - workers as f64 * ha / land).clamp(0.0, 1.0)
    }

    /// Nobody is left: whoever comes brings food until past the harvest, and seed.
    fn resettle(&mut self, many: i64, dice: &mut Dice, now: i32) -> bool {
        let watered = match self.homeland.profile().crop.drinks {
            Drinks::Soil => self.waters.soil_band == SoilBand::Good,
            Drinks::River => self.waters.river_band != RiverBand::Low,
        };
        if self.fields.stage != FieldStage::Fallow
            || !watered
            || !dice.chance(m::ARRIVE_FOR_WORK)
            || !self.welcome(ArriveReason::Work, many, dice, now)
        {
            return false;
        }
        self.recount(false);
        let days = self.horizon_days() + m::PROVISIONS_SPARE_DAYS;
        for home in &mut self.homes {
            home.pantry += days * home.need;
            self.food.carried_in += home.weight * days * home.need;
        }
        true
    }

    fn welcome(&mut self, reason: ArriveReason, many: i64, dice: &mut Dice, now: i32) -> bool {
        let grown = |g: &Gone| g.souls.iter().any(|s| s.age(now) >= m::ADULT_AGE);
        let known = |g: &Gone| now - g.since <= MAX_AWAY && grown(g);
        let room = i64::from(self.land.home_plots) - self.houses();
        let many = many.min(room.max(1));
        let wanted = if self.away.iter().any(known) {
            how_many(dice, many, m::RETURN_SHARE)
        } else {
            0
        };
        if room <= 0 {
            return false;
        }
        let mut came = Vec::new();
        let (mut back, mut heads) = (0, 0);
        while back < wanted {
            let Some(at) = self.away.iter().position(known) else {
                break;
            };
            let left = wanted - back;
            let gone = if self.away[at].weight > left {
                self.away[at].weight -= left;
                Gone {
                    weight: left,
                    ..self.away[at].clone()
                }
            } else {
                self.away.remove(at)
            };
            let mut home = Home {
                weight: gone.weight,
                house: gone.house,
                souls: gone.souls,
                purse: gone.purse,
                ..Home::default()
            };
            home.souls.iter_mut().for_each(Soul::come_home);
            back += home.weight;
            heads += home.weight * home.souls.len() as i64;
            came.push(home);
        }
        let returned = heads;
        self.census.returned += returned;
        let first = self.numbered;
        // No more than there are beyond the land.
        let party = 2 + self.homeland.profile().founding.newcomer_children as i64;
        let new = (many - back).min(self.nameless / party);
        if new > 0 && (self.homes.is_empty() || self.customs.takes_strangers()) {
            let home = self.strangers(new, dice, now);
            let all = home.weight * home.souls.len() as i64;
            self.census.came += all;
            self.nameless -= all;
            heads += all;
            came.push(home);
        }
        if came.is_empty() {
            return false;
        }
        for mut home in came {
            home.recount(now);
            home.pantry = PACK_DAYS * home.need;
            self.food.carried_in += home.weight * home.pantry;
            self.homes.push(home);
        }
        self.greet(heads as usize);
        let mut because = vec![self.market.haul, self.market.band_event];
        because.sort_by_key(|c| Reverse(*c));
        because.extend(self.customs.departure(CustomKind::Newcomers));
        let event = self.tell(
            Told::Came {
                heads: told(heads),
                back: told(returned),
                reason,
                first,
            },
            &because,
        );
        self.moves.come(heads, true);
        self.moves.arrival = Some((event, self.tick));
        true
    }

    /// Households that a god sends, as many as find a plot. Returns how many came.
    pub(super) fn send_settlers(&mut self, wanted: u32, deed: EventId, dice: &mut Dice) -> i64 {
        let now = self.months();
        let first = self.numbered;
        let (mut came, mut heads) = (0, 0);
        for _ in 0..wanted {
            if self.homes.len() >= self.land.home_plots as usize {
                break;
            }
            let deserted = self.homes.is_empty();
            let mut home = self.strangers(1, dice, now);
            home.recount(now);
            home.pantry = PACK_DAYS * home.need;
            if deserted {
                home.pantry += (self.horizon_days() + m::PROVISIONS_SPARE_DAYS) * home.need;
            }
            self.food.carried_in += home.pantry;
            heads += home.souls.len();
            came += 1;
            self.homes.push(home);
            self.recount(false);
        }
        if came > 0 {
            self.greet(heads);
            self.census.came += heads as i64;
            let told = Told::Came {
                heads: heads as u16,
                back: 0,
                reason: ArriveReason::Sent,
                first,
            };
            let event = self.tell(told, &[deed]);
            self.moves.come(heads as i64, true);
            self.moves.arrival = Some((event, self.tick));
        }
        came
    }

    /// A fever goes through the village. `approximate`: all of it at once. Returns how
    /// many fell ill.
    pub(super) fn fever(&mut self, severity: u32, deed: EventId, dice: &mut Dice) -> u16 {
        let now = self.months();
        let of = severity.clamp(1, 3) as usize - 1;
        let nursed = self.works.gains().risk as f64 / 1000.0;
        let (mut ill, mut lost) = (0, Vec::new());
        for home in &mut self.homes {
            let mut n = 0;
            while n < home.souls.len() {
                let soul = &mut home.souls[n];
                n += 1;
                if !dice.chance(v::SHARE[of]) {
                    continue;
                }
                ill += 1;
                let days = (v::COURSE_DAYS.0 + dice.below(v::COURSE_DAYS.1)) as i32;
                let age = (now - soul.born).div_euclid(12);
                let by_age = v::RISK_BY_AGE.iter().find(|(below, _)| age < *below);
                let by_age = by_age.map_or(v::RISK_OF_THE_OLD, |(_, factor)| *factor);
                let starved = if soul.hungry || soul.weak {
                    v::RISK_OF_THE_STARVED
                } else {
                    1.0
                };
                let risk = (v::RISK[of] * by_age * nursed * starved).min(1.0);
                if dice.chance(1.0 - (1.0 - risk).powi(days)) {
                    n -= 1;
                    lost.push(*soul);
                    home.lose(n);
                    home.moved = true;
                    continue;
                }
                let toll = v::TOLL[of] * days;
                soul.health = soul
                    .health
                    .min((i32::from(soul.health) - toll).max(1) as i16);
                (home.settled, home.moved) = (false, true);
            }
            if home.souls.is_empty() {
                self.market.store_g += std::mem::take(&mut home.pantry);
                self.market.treasury += std::mem::take(&mut home.purse);
            }
        }
        if ill == 0 {
            return 0;
        }
        let died = lost.len() as u16;
        let event = self.tell(Told::Fever { ill, died }, &[deed]);
        let before = self.fates.deaths.len();
        for soul in &lost {
            self.fates.death(soul, self.tick, DeathReason::Fever, false);
        }
        for death in &mut self.fates.deaths[before..] {
            death.event = Some(event);
        }
        self.census.died += i64::from(died);
        self.moves.gone(i64::from(died));
        if died > 0 {
            self.live_through(Lived::FeverKilled, event, Of::Homes(i64::from(died)));
            self.mourn(died, 800, 500);
        }
        self.forget_empty_homes();
        self.recount(false);
        ill
    }

    /// `World::newcomers`: a couple with children, or one adult.
    fn strangers(&mut self, many: i64, dice: &mut Dice, now: i32) -> Home {
        let profile = self.homeland.profile();
        let couple = dice.chance(m::COUPLE_SHARE);
        let children = if couple {
            dice.below(profile.founding.newcomer_children + 1)
        } else {
            0
        };
        let months = |years: f64| (years * 12.0) as i32;
        let age = dice.range(20.0, 34.0);
        let mut home = Home {
            weight: many,
            ..Home::default()
        };
        for n in 0..1 + usize::from(couple) {
            let own = age + if n == 0 { 0.0 } else { dice.range(-3.0, 3.0) };
            let sex = if couple && n == 0 || !couple && dice.chance(0.5) {
                Sex::Female
            } else {
                Sex::Male
            };
            let trade = profile.trades.nth(dice.below(10));
            let born = now - months(own);
            let mut soul = Soul::new(self.number(), born, sex, trade, u8::from(couple));
            soul.wed = couple;
            home.souls.push(soul);
        }
        let oldest = (age - 19.0).clamp(0.2, 13.5);
        for _ in 0..children {
            let born = now - months(dice.range(0.0, oldest));
            let sex = if dice.chance(0.5) {
                Sex::Female
            } else {
                Sex::Male
            };
            let mut child = Soul::new(self.number(), born, sex, Occupation::Child, 1);
            // Only couples bring children, and she is the first of the two.
            (child.mother, child.father) = (home.souls[0].id, home.souls[1].id);
            home.souls.push(child);
            home.souls[0].last_birth = home.souls[0].last_birth.max(born);
        }
        home.purse = PURSE_A_HEAD * home.souls.len() as i64;
        self.money.earned += many * home.purse;
        home
    }
}

/// What takes people who have enough to eat.
pub(super) fn of_age_or_mishap(age: i32) -> DeathReason {
    if age > d::OLD_AGE {
        DeathReason::OldAge
    } else {
        DeathReason::Misfortune
    }
}

impl Fates {
    fn death(&mut self, soul: &Soul, tick: Tick, reason: DeathReason, away: bool) {
        if soul.was_seen() {
            self.deaths.push(Death {
                id: soul.id,
                tick,
                reason,
                event: None,
                away,
            });
        }
    }
}

impl Soul {
    /// Conditions beyond the land are not followed.
    pub(super) fn come_home(&mut self) {
        self.hunger = 0;
        self.health = self.health.max((MAX * 3 / 4) as i16);
    }
}

impl Home {
    pub(super) fn works(&self) -> bool {
        self.workers > 0
    }

    fn husband(&self, wife: &Soul) -> Option<&Soul> {
        let mut souls = self.souls.iter();
        souls.find(|s| s.wed && s.family == wife.family && s.id != wife.id)
    }

    /// Somebody dies. The widowed are free again; what is left to nobody goes to the
    /// village, which the caller sees to.
    fn lose(&mut self, n: usize) {
        let gone = self.souls.remove(n);
        if gone.wed {
            for soul in &mut self.souls {
                if soul.family == gone.family {
                    soul.wed = false;
                }
            }
        }
    }

    /// Their own children, then themselves.
    pub(super) fn movers(&self, who: usize) -> Vec<usize> {
        let family = self.souls[who].family;
        let child = |n: &usize| {
            *n != who
                && family != 0
                && self.souls[*n].family == family
                && self.souls[*n].trade == Occupation::Child
        };
        let mut movers: Vec<usize> = (0..self.souls.len()).filter(child).collect();
        movers.push(who);
        movers
    }

    /// These move out, each with an equal share of what the home has.
    pub(super) fn split(&mut self, who: &[usize]) -> Home {
        let mut party = Home {
            weight: self.weight,
            ..Home::default()
        };
        let mut stay = Vec::with_capacity(self.souls.len() + 1);
        let heads = self.souls.len() as i64;
        let going = who.len() as i64;
        for (n, soul) in std::mem::take(&mut self.souls).into_iter().enumerate() {
            if who.contains(&n) {
                party.souls.push(soul);
            } else {
                stay.push(soul);
            }
        }
        self.souls = stay;
        // Whom one leaves behind is no spouse any more.
        for side in [&mut self.souls, &mut party.souls] {
            for n in 0..side.len() {
                let soul = side[n];
                let paired = side
                    .iter()
                    .enumerate()
                    .any(|(i, o)| i != n && o.wed && o.family == soul.family);
                side[n].wed &= paired;
            }
        }
        party.pantry = self.pantry * going / heads;
        party.purse = self.purse * going / heads;
        self.pantry -= party.pantry;
        self.purse -= party.purse;
        party.settled = false;
        (self.moved, party.moved) = (true, true);
        party
    }

    fn join(&mut self, party: Home) {
        self.souls.extend(party.souls);
        self.pantry += party.pantry;
        self.purse += party.purse;
        self.settled = false;
        self.moved = true;
    }

    fn fresh_family(&self) -> u8 {
        let used = |f: &u8| self.souls.iter().any(|s| s.family == *f);
        (1..=u8::MAX).find(|f| !used(f)).unwrap_or(u8::MAX)
    }

    /// An adult goes along, and any child who stays still has one.
    pub(super) fn may_travel(&self, who: &[usize], now: i32) -> bool {
        let age = |n: &usize| self.souls[*n].age(now);
        let stay = || (0..self.souls.len()).filter(|n| !who.contains(n));
        who.iter().any(|n| age(n) >= m::ADULT_AGE)
            && (stay().all(|n| age(&n) >= m::CHILD_UNDER_AGE)
                || stay().any(|n| age(&n) >= m::ADULT_AGE))
    }

    fn may_go_alone(&self, n: usize, now: i32) -> bool {
        let soul = &self.souls[n];
        self.souls.len() > 1
            && !soul.wed
            && (m::ADULT_AGE..=m::LONE_LEAVER_MAX_AGE).contains(&soul.age(now))
            && self.movers(n).len() == 1
            && self.may_travel(&[n], now)
    }

    /// What follows from who lives here now.
    pub(super) fn recount(&mut self, now: i32) {
        self.moved = false;
        let (mut need, mut workers) = (0, 0);
        for soul in &mut self.souls {
            let age = soul.age(now);
            need += NEEDS[age.clamp(0, 127) as usize];
            workers += u8::from(slot_of(soul.trade) != NO_TRADE);
            // A year older, a little less can be hoped for.
            if self.settled & (age > p::AGEING_AGE) {
                soul.health = soul.health.min(homes::ceiling(age) as i16);
            }
        }
        (self.need, self.workers) = (i64::from(need), workers);
        self.count_hands();
    }

    pub(super) fn count_hands(&mut self) {
        let mut hands = [0; NO_TRADE + 1];
        for soul in &self.souls {
            let minutes = p::MINUTES_PER_HOUR as i32 * i32::from(soul.health) / MAX;
            hands[slot_of(soul.trade)] += minutes.unsigned_abs() * u32::from(!soul.weak);
        }
        self.hands.copy_from_slice(&hands[..NO_TRADE]);
    }
}
