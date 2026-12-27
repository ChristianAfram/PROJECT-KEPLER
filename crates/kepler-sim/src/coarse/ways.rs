//! What a far settlement learns, comes to do differently and builds.
//!
//! The lessons, weights and prices of `systems::customs` and `systems::works`; a
//! custom and a work are the very same data as in the full world. Lightning strikes
//! on the same days as there. `approximate`: it never leaps from house to house, and
//! nobody freezes for want of a house.

use super::belief::Kind;
use super::homes::Night;
use super::log::Told;
use super::numbers::customs::{Rule, rule};
use super::numbers::works::{self as w, Lived, reasons};
use super::numbers::{customs as c, fire as f, seen as s};
use super::sky::{Day, warmth};
use super::{Counts, Hearths, food};
use crate::clock::{DAY, Date, Tick, YEAR};
use crate::customs::{Custom, CustomKind, Form, Lesson, Memory, Tradition};
use crate::dice::Dice;
use crate::homeland::Drinks;
use crate::ids::EventId;
use crate::works::{Burnt, Cost, Idea, SOUND, Stage, WHOLE, Work, WorkKind};
use crate::world::{Regime, SoilBand, StoreBand};

/// How long what was lived through is remembered: `systems::customs::MEMORY`.
const MEMORY: Tick = 12 * YEAR;
const LEAST_HOLD: Tick = 6 * YEAR;
/// `systems::works`: `SETTLING`, `BETWEEN_IDEAS`, `PATIENCE`.
const SETTLING: Tick = 10 * YEAR;
const BETWEEN_IDEAS: Tick = 7 * YEAR;
const PATIENCE: Tick = 5 * YEAR;

fn year(tick: Tick) -> i64 {
    tick.div_euclid(YEAR)
}

impl Counts {
    pub(super) fn builds(&self) -> bool {
        self.customs.tradition == Tradition::Living
    }

    // ---- lessons -----------------------------------------------------------

    /// A year teaches the same thing only once.
    pub(super) fn learn(&mut self, lesson: Lesson, event: EventId) {
        let tick = self.tick;
        let known = |m: &Memory| m.lesson == lesson && year(m.tick) == year(tick);
        if self.builds() && !self.customs.memories.iter().rev().any(known) {
            self.customs.memories.push(Memory {
                lesson,
                tick,
                event,
                with: None,
            });
        }
    }

    pub(super) fn live_through(&mut self, lived: Lived, event: EventId) {
        let tick = self.tick;
        let known = |l: &(Lived, Tick, EventId)| l.0 == lived && year(l.1) == year(tick);
        if self.builds() && !self.lived.iter().rev().any(known) {
            self.lived.push((lived, tick, event));
        }
    }

    /// What the weather of the day teaches.
    pub(super) fn notice_ground(&mut self, was: SoilBand, river: bool) {
        let soil = was != self.waters.soil_band;
        self.flooded = river && self.waters.river_band == crate::world::RiverBand::Flood;
        let drinks = self.homeland.profile().crop.drinks;
        let dry = match drinks {
            Drinks::Soil => {
                soil && matches!(self.waters.soil_band, SoilBand::Parched | SoilBand::Dry)
            }
            Drinks::River => river && food::is_low(self.waters.river_band),
        };
        if dry {
            self.live_through(Lived::Drought, self.sky.regime_event);
        }
        let why = self.sky.regime_event;
        match self.waters.soil_band {
            _ if !soil => {}
            SoilBand::Parched => self.happens(why, Kind::Ground, false, 300, 200),
            SoilBand::Dry | SoilBand::Good if was == SoilBand::Parched => {
                self.happens(why, Kind::Ground, true, 400, 300);
            }
            _ => {}
        }
    }

    pub(super) fn winter_turned(&mut self, days_late: i32) {
        let harsh = if self.sky.frozen {
            -days_late
        } else {
            days_late
        };
        if harsh >= w::HARD_WINTER_DAYS {
            self.live_through(Lived::Cold, self.sky.regime_event);
        }
        if harsh >= s::HARD_WINTER_DAYS {
            let kind = if self.sky.frozen {
                Kind::WinterCame
            } else {
                Kind::WinterEnded
            };
            self.happens(self.sky.regime_event, kind, false, 300, 250);
        }
    }

    // ---- customs -----------------------------------------------------------

    pub(super) fn month_of_customs(&mut self) {
        if !self.builds() {
            return;
        }
        let now = self.tick;
        self.customs.memories.retain(|m| now - m.tick < MEMORY);
        self.lived.retain(|l| now - l.1 < MEMORY);
        self.feel_the_season();
        for kind in CustomKind::ALL {
            let held = *self.customs.get(kind);
            if now - held.since < LEAST_HOLD {
                continue;
            }
            let Some(to) = self.drawn_to(kind, &held) else {
                continue;
            };
            let (form, because) = to;
            self.change(kind, held.form, form, because);
        }
    }

    fn feel_the_season(&mut self) {
        let climate = &self.climate();
        let mean = f64::from(self.sky.mean_mc) / 1000.0;
        let off = warmth(climate, self.sky.regime);
        if mean >= c::HEAT_C {
            // Without a warm regime it is the land alone that is hot.
            let event = if off > 0.0 {
                self.sky.regime_event
            } else {
                EventId(0)
            };
            self.learn(Lesson::Heat, event);
        } else if mean <= c::HARD_FROST_C && (climate.winter.is_some() || off < 0.0) {
            self.learn(Lesson::Frost, self.sky.regime_event);
        }
    }

    fn drawn_to(&self, kind: CustomKind, held: &Custom) -> Option<(Form, c::Reasons)> {
        let all = &self.customs.memories;
        // Thanks for the gift that filled the store are the same good year, not another.
        let year = |m: &Memory| m.tick.div_euclid(YEAR);
        let refilled = |of: &Memory| {
            let mut filled = all.iter().filter(|m| m.lesson == Lesson::Refilled);
            filled.any(|m| year(m) == year(of))
        };
        let counts = |m: &&Memory| m.lesson != Lesson::Blessed || !refilled(m);
        let lived = || {
            let since = all.iter().filter(|m| m.tick > held.since);
            since.filter(counts)
        };
        let weight = |lesson: Lesson, reasons: c::Reasons| {
            let row = reasons.iter().find(|(l, _)| *l == lesson);
            row.map_or(0, |(_, weight)| *weight)
        };
        let sum = |reasons: c::Reasons| lived().map(|m| weight(m.lesson, reasons)).sum::<i64>();
        let mut best: Option<(i64, Form, c::Reasons)> = None;
        let mut consider = |to: Form, because: c::Reasons, against: c::Reasons, needs: i64| {
            let excess = sum(because) - sum(against) - needs;
            // The land alone changes nothing: something must have happened.
            let happened =
                || lived().any(|m| m.event != EventId(0) && weight(m.lesson, because) > 0);
            if excess >= 0 && best.is_none_or(|b| excess > b.0) && happened() {
                best = Some((excess, to, because));
            }
        };
        match rule(kind) {
            Rule::Graded {
                forms,
                up,
                down,
                needs,
            } => {
                let at = forms.iter().position(|f| *f == held.form)?;
                if let Some(next) = forms.get(at + 1) {
                    consider(*next, up, down, needs);
                }
                if let Some(before) = at.checked_sub(1) {
                    consider(forms[before], down, up, needs);
                }
            }
            Rule::Choice { forms, needs } => {
                let (_, against) = forms.iter().find(|(f, _)| *f == held.form)?;
                for (form, because) in forms.iter().filter(|(f, _)| *f != held.form) {
                    consider(*form, because, against, needs);
                }
            }
        }
        best.map(|(_, to, because)| (to, because))
    }

    fn change(&mut self, kind: CustomKind, from: Form, to: Form, because: c::Reasons) {
        let since = self.customs.get(kind).since;
        let memories = &self.customs.memories;
        let of = |lesson: Lesson| {
            let lived = memories.iter().rev();
            lived.filter(move |m| m.lesson == lesson && m.tick > since)
        };
        let counted = because.iter().map(|(l, w)| (w * of(*l).count() as i64, *l));
        let Some((_, lesson)) = counted.max_by_key(|(sum, _)| *sum) else {
            return;
        };
        let years = of(lesson).count() as u8;
        let mut causes: Vec<EventId> = of(lesson).map(|m| m.event).collect();
        causes.sort_by_key(|e| *e == EventId(0));
        let told = Told::Custom {
            from,
            to,
            lesson,
            years,
        };
        let event = self.tell(told, &causes);
        self.customs.held[kind as usize] = Custom {
            form: to,
            since: self.tick,
            event,
        };
    }

    // ---- works -------------------------------------------------------------

    /// `short` are the homes that lack food.
    pub(super) fn pressed(&self, short: usize) -> bool {
        if self.market.band == StoreBand::Ample {
            return false;
        }
        self.market.band == StoreBand::Empty || short * w::MANY_SHORT > self.homes.len()
    }

    /// What was done at the building sites today.
    pub(super) fn build(&mut self, hearths: &Hearths) {
        let mut labour = std::mem::take(&mut self.site_minutes);
        while labour > 0
            && let Some(burnt) = self.works.burnt.first_mut()
        {
            let done = burnt.left.min(labour);
            burnt.left -= done;
            labour -= done;
            if burnt.left == 0 {
                self.works.burnt.remove(0);
            }
        }
        if !self.builds() {
            return;
        }
        if self.works.built.is_empty() {
            self.build_shrine(labour);
            return;
        }
        let pressed = self.pressed(hearths.short);
        let cared_for = hearths.heads / w::PEOPLE_PER_WORK as i64;
        let mut older = 0;
        for index in 0..self.works.built.len() {
            let cold = self.lacks_for(self.works.built[index].kind);
            self.keep_up(
                index,
                cold || pressed || older >= cared_for,
                pressed,
                &mut labour,
            );
            older += i64::from(self.works.built[index].stands());
        }
        let Some(work) = self
            .works
            .built
            .iter_mut()
            .find(|w| w.stage == Stage::Building)
        else {
            self.build_shrine(labour);
            return;
        };
        work.done += labour;
        if work.done < work.wanted {
            return;
        }
        work.done = work.wanted;
        work.stage = Stage::Standing;
        work.since = self.tick;
        work.condition = WHOLE;
        let (kind, nth, begun) = (work.kind, work.nth, work.begun);
        let told = Told::Finished {
            work: kind,
            nth: nth as u8,
        };
        let event = self.tell(told, &[begun]);
        if let Some(work) = self.works.built.iter_mut().find(|w| w.begun == begun) {
            work.event = event;
        }
        self.happens(event, Kind::Work, true, 400, 400);
    }

    fn build_shrine(&mut self, labour: i64) {
        if let Some(belief) = &mut self.belief {
            belief.build(labour);
        }
    }

    /// `neglected` is a work that stands and that nobody has the time for.
    fn keep_up(&mut self, index: usize, neglected: bool, pressed: bool, labour: &mut i64) {
        let work = &self.works.built[index];
        let mut condition = work.condition;
        let day = self.tick / DAY + index as i64;
        let worn =
            matches!(self.log.get(work.event), Some(e) if matches!(e.told, Told::Worn { .. }));
        // Most of what stands is as good as new, on most days.
        if work.stands() && !neglected && condition == WHOLE && day % w::WEAR_DAYS != 0 && !worn {
            return;
        }
        let work = *work;
        let points = |every: i64| i32::from(day % every == 0);
        match work.stage {
            Stage::Ruined => return,
            _ if condition <= 0 => {}
            Stage::Building if pressed => condition -= w::SITE_DECAY,
            Stage::Building => condition = (condition + w::SITE_DECAY).min(WHOLE),
            Stage::Standing if neglected => condition -= points(work.kind.lasts()),
            Stage::Standing => {
                condition -= points(w::WEAR_DAYS);
                let most = (WHOLE - condition).min(w::MENDED_A_DAY);
                let done = i64::from(most)
                    .min(*labour / w::MEND_MINUTES)
                    .min(self.market.treasury / w::MEND_PENCE)
                    .max(0);
                self.market.treasury -= done * w::MEND_PENCE;
                self.pay_out(done * w::MEND_PENCE);
                condition += done as i32;
                *labour -= done * w::MEND_MINUTES;
            }
        }
        let condition = condition.max(0);
        self.works.built[index].condition = condition;
        let (kind, nth) = (work.kind, work.nth as u8);
        let told = if condition == 0 {
            Told::Ruined { work: kind, nth }
        } else if work.stands() && !worn && condition < SOUND {
            Told::Worn { work: kind, nth }
        } else if worn && condition >= w::MENDED {
            Told::Mended { work: kind, nth }
        } else {
            return;
        };
        let mut because = vec![self.market.band_event, work.event];
        if self.lacks_for(kind)
            && let Some(load) = self.failed_way(kind)
        {
            because.insert(0, load);
        }
        let event = self.tell(told, &because);
        let work = &mut self.works.built[index];
        work.event = event;
        if condition == 0 {
            work.stage = Stage::Ruined;
            work.since = self.tick;
        }
    }

    pub(super) fn month_of_works(&mut self) {
        if self.builds() {
            self.think();
            self.begin();
        }
    }

    fn next_of(&self, kind: WorkKind) -> Option<u32> {
        let can = |nth: &u32| {
            let work = self.works.get(kind, *nth);
            work.is_none_or(|w| w.stage == Stage::Ruined)
        };
        let ruin = (0..kind.most()).find(|n| can(n) && self.works.get(kind, *n).is_some());
        ruin.or_else(|| (0..kind.most()).find(can))
    }

    pub(super) fn can_have(&self, kind: WorkKind) -> bool {
        self.next_of(kind).is_some()
    }

    fn think(&mut self) {
        let now = self.tick;
        let new = self.crafts.iter().flat_map(|c| c.thought_of);
        let latest = self.thought_of.iter().copied().chain(new).max();
        let latest = latest.unwrap_or(-1);
        if self.works.idea.is_some()
            || self.works.under_way().is_some()
            || self.builds_a_shrine()
            || !self.works.burnt.is_empty()
            || now < SETTLING
            || (latest >= 0 && now - latest < BETWEEN_IDEAS)
            || self.homes.is_empty()
        {
            return;
        }
        if self.crafts.is_some() {
            if let Some((kind, because)) = self.next_craft() {
                self.have_idea(kind, &because);
            }
            return;
        }
        let needs = &self.homeland.profile().building.needs;
        let mut best: Option<(i64, WorkKind)> = None;
        for kind in WorkKind::ALL {
            if self.next_of(kind).is_none() {
                continue;
            }
            let since = self.thought_of[kind as usize];
            let times = |lived: Lived| self.times(lived, since).count() as i64;
            let speaks: i64 = reasons(kind).iter().map(|(l, w)| w * times(*l)).sum();
            let share = speaks * 1000 / needs[kind as usize];
            if share >= 1000 && best.is_none_or(|b| share > b.0) {
                best = Some((share, kind));
            }
        }
        let Some((_, kind)) = best else {
            return;
        };
        let since = self.thought_of[kind as usize];
        let most = reasons(kind)
            .iter()
            .max_by_key(|(l, w)| w * self.times(*l, since).count() as i64);
        let because: Vec<EventId> = most
            .map(|(lived, _)| self.times(*lived, since).collect())
            .unwrap_or_default();
        self.have_idea(kind, &because);
    }

    fn have_idea(&mut self, kind: WorkKind, because: &[EventId]) {
        let event = self.tell(Told::Idea { work: kind }, because);
        self.think_of(kind, self.tick);
        self.works.idea = Some(Idea {
            kind,
            person: crate::ids::PersonId(0),
            since: self.tick,
            event,
        });
    }

    /// The years since then in which this was lived through, latest first.
    fn times(&self, lived: Lived, since: Tick) -> impl Iterator<Item = EventId> + '_ {
        let learnt = self.customs.memories.iter().rev().filter(move |m| {
            lived == Lived::Learnt(m.lesson) && m.tick > since && m.event != EventId(0)
        });
        let other = self.lived.iter().rev();
        let other = other.filter(move |l| l.0 == lived && l.1 > since);
        learnt.map(|m| m.event).chain(other.map(|l| l.2))
    }

    fn begin(&mut self) {
        let Some(idea) = self.works.idea else {
            return;
        };
        let nth = self.next_of(idea.kind);
        let given_up = self.tick - idea.since >= PATIENCE || self.lacks_for(idea.kind);
        let Some(nth) = nth.filter(|_| !given_up) else {
            self.works.idea = None;
            return;
        };
        let here = &self.homeland.profile().building;
        let ruin = self.works.get(idea.kind, nth).is_some();
        let of_new = if ruin { w::RUIN_PERCENT } else { 100 };
        let Cost { pence, minutes } = idea.kind.cost();
        let pence = pence * here.pence_percent * of_new / 10_000;
        // What only a planet's villages build is small enough for a hamlet.
        let fewest = if idea.kind.is_of_all() { w::FEWEST } else { 0 };
        let wanted = fewest.max(w::PEOPLE_PER_WORK * (self.works.standing().count() + 1));
        if !self.works.burnt.is_empty()
            || self.works.under_way().is_some()
            || self.builds_a_shrine()
            || self.pressed(self.homes.iter().filter(|h| h.short).count())
            || self.heads() < wanted as i64
            || self.market.treasury < w::PURSES * pence
        {
            return;
        }
        self.market.treasury -= pence;
        self.pay_out(pence);
        let told = Told::Begun {
            work: idea.kind,
            nth: nth as u8,
            pence: pence as u32,
        };
        let event = self.tell(told, &[idea.event]);
        let work = Work {
            kind: idea.kind,
            nth,
            stage: Stage::Building,
            since: self.tick,
            condition: WHOLE,
            done: 0,
            wanted: minutes * here.toil_percent * of_new / 10_000,
            champion: None,
            begun: event,
            event,
        };
        let mut built = self.works.built.iter_mut();
        match built.find(|w| (w.kind, w.nth) == (idea.kind, nth)) {
            Some(ruin) => *ruin = work,
            None => self.works.built.push(work),
        }
        self.works.idea = None;
    }

    // ---- fire --------------------------------------------------------------

    /// A stroke out of a storm, on the days on which `systems::fire` has one.
    pub(super) fn storm(&mut self, day: &Day, hearths: &mut Hearths) {
        let heavy = self.homeland.profile().climate.heavy_rain_um;
        let month = Date::at(self.tick - DAY).month;
        if day.rain_um <= heavy || !f::WARM_MONTHS.contains(&month) || !self.builds() {
            return;
        }
        let stream = format!("storm {}", self.homeland);
        let mut dice = Dice::new(self.seed, &stream, self.tick);
        if !dice.chance(f::STORM_CHANCE) {
            return;
        }
        let roll = dice.unit();
        let mut standing = self.works.built.iter().filter(|w| w.stage != Stage::Ruined);
        let cause = self.sky.regime_event;
        if roll < f::ON_HOUSES && !self.homes.is_empty() {
            self.burn_house(day, &mut dice, cause, hearths);
        } else if (f::ON_HOUSES..f::ON_HOUSES + f::ON_WORKS).contains(&roll)
            && standing.next().is_some()
        {
            self.strike_work(&mut dice);
            self.happens(cause, Kind::Lightning, false, 700, 400);
        } else {
            let event = self.burn_store(cause, &mut dice);
            self.happens(event, Kind::Lightning, false, 900, 400);
        }
    }

    pub(super) fn burn_store(&mut self, cause: EventId, dice: &mut Dice) -> EventId {
        let percent = f::STORE_LOSS.0 + dice.below(f::STORE_LOSS.1) as i64;
        let grams = self.market.store_g * percent / 100;
        self.market.store_g -= grams;
        self.food.burnt += grams;
        let kg = (grams / 1000) as u32;
        self.tell(Told::StoreBurned { kg }, &[cause])
    }

    /// Chance that a struck house catches fire.
    pub(super) fn tinder(&self, raining: bool) -> f64 {
        let chance = match (self.sky.regime, self.waters.soil_band) {
            (Regime::Drought, _) => f::IN_DROUGHT,
            (_, SoilBand::Parched | SoilBand::Dry) | (Regime::Dry, _) => f::IN_DRY_SPELL,
            (_, SoilBand::Waterlogged) => f::WHEN_SODDEN,
            (_, SoilBand::Good) => f::USUALLY,
        };
        if raining { chance * f::DAMPED } else { chance }
    }

    fn burn_house(&mut self, day: &Day, dice: &mut Dice, cause: EventId, hearths: &mut Hearths) {
        let tiles = hearths.gains.fire as f64 / 1000.0;
        let chance = self.tinder(day.wet_hours & (1 << 23) != 0) * tiles;
        let n = dice.below(self.homes.len());
        if !dice.chance(chance) || self.homes[n].souls.is_empty() {
            // Nobody hurt, but everybody frightened.
            self.happens(cause, Kind::Lightning, false, 600, 400);
            return;
        }
        let night = Night {
            toll: f::NIGHT_TOLL as i16,
            spared: super::numbers::demography::FRAIL_HEALTH as i16,
        };
        self.food.burnt += hearths.burn(n, &self.homes[n], self.months(), night);
        let event = self.tell(Told::HouseBurned, &[cause]);
        self.note_for_crafts(Lived::HouseBurned, event);
        self.works.burnt.push(Burnt {
            plot: n as u32,
            left: f::REBUILD_MINUTES,
            event,
        });
        self.happens(event, Kind::Lightning, false, 1000, 400);
    }

    fn strike_work(&mut self, dice: &mut Dice) {
        let standing: Vec<usize> = (0..self.works.built.len())
            .filter(|n| self.works.built[*n].stage != Stage::Ruined)
            .collect();
        self.damage(*dice.pick(&standing), dice);
    }

    pub(super) fn can_be_struck(&self, work: usize) -> bool {
        let work = self.works.built.get(work);
        work.is_some_and(|w| w.stage != Stage::Ruined)
    }

    pub(super) fn damage(&mut self, work: usize, dice: &mut Dice) {
        let work = &mut self.works.built[work];
        let lost = f::DAMAGE.0 + dice.below(f::DAMAGE.1) as i32;
        if work.stage == Stage::Building {
            work.done -= work.done * i64::from(lost) / 1000;
        } else {
            // What follows is told when it is next looked after.
            work.condition = (work.condition - lost).max(0);
        }
    }
}
