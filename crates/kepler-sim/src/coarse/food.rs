//! Fields, livings, the store, its price, and what each home gets of it.
//!
//! Crops and stocks live by the day, because a week of drought in June is not a week
//! of it in May. The market is held every `MARKET_DAYS`: wages are paid, homes buy and
//! eat for that long at one price. `systems::agriculture`, `livings`, `economy` and
//! `people` say why every rule is as it is.

use serde::{Deserialize, Serialize};

use super::log::Told;
use super::numbers::{agriculture as a, economy as e, people as p};
use super::{Counts, Home, Lived, MARKET_DAYS, Soul, trade_slot};
use crate::clock::{DAY, Date, MONTH, Tick, YEAR};
use crate::customs::{CustomKind, Form, Lesson};
use crate::homeland::{Breeds, Drinks, Living, Way};
use crate::ids::EventId;
use crate::people::{MAX, Occupation, daily_need};
use crate::systems::economy::SPARE_DAYS;
use crate::systems::livings::full_stock;
use crate::systems::people::HUNGRY_AT;
use crate::works::{Gains, Sites};
use crate::world::{BASE_PRICE, FieldStage, Regime, RiverBand, StoreBand};

const ALL_YEAR: (u8, u8) = (1, 12);
/// Growth and feed are kept as whole numbers of this part.
const PART: f64 = 1e9;
/// Pay is reckoned in this part of a penny.
const PENNY: i64 = 1_000_000;
const M2_PER_HA: f64 = 10_000.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fields {
    pub stage: FieldStage,
    pub sown_m2: i64,
    /// Billionths of a perfect season.
    pub growth: i64,
    pub standing_g: i64,
    pub harvested_g: i64,
    /// Minutes a day the fields want at this stage.
    pub wanted: i64,
    /// End of the last harvest.
    pub harvested_at: Option<Tick>,
    /// Why this crop is what it is, latest last.
    pub because: Vec<EventId>,
    pub sown_before: bool,
}

/// What `Profile::livings` describes, in the same order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stock {
    pub grams: i64,
    /// Billionths of a day of a full stock's need.
    pub feed: i64,
    pub growth: i64,
    /// This year.
    pub taken: i64,
    pub scarce: Option<EventId>,
    pub last_won: Option<EventId>,
    /// How full it was when the last season closed, permille.
    pub full_permille: i32,
    /// Taken since the last season closed.
    pub in_season: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Market {
    pub store_g: i64,
    pub treasury: i64,
    pub price: i64,
    pub price_logged: i64,
    /// While grain is dearer than normal: the last rise.
    pub dear: Option<EventId>,
    pub band: StoreBand,
    pub band_event: EventId,
    pub days_of_food: i64,
    /// What the stocks taken all year round gave in each month, as in
    /// `LivingsState`, and the month so far.
    pub by_month: [i64; 12],
    pub this_month: i64,
    pub pace: i64,
    pub covered: i64,
    /// The main haul, for what lives off it.
    pub haul: EventId,
}

/// Grams since the counting began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoodBook {
    pub opening: i64,
    pub harvested: i64,
    pub won: i64,
    pub bought: i64,
    pub carried_in: i64,
    pub eaten: i64,
    pub spoiled: i64,
    pub sown: i64,
    pub sold: i64,
    pub carried_out: i64,
    pub burnt: i64,
}

impl FoodBook {
    pub(super) fn held(&self) -> i64 {
        self.opening + self.harvested + self.won + self.bought + self.carried_in
            - self.eaten
            - self.spoiled
            - self.sown
            - self.sold
            - self.carried_out
            - self.burnt
    }
}

/// Pence since the counting began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoneyBook {
    pub opening: i64,
    /// From beyond the map, for goods, timber and grain, and in newcomers' purses.
    pub earned: i64,
    /// Beyond the map: for goods, grain, stone and iron, and in leavers' purses.
    pub spent: i64,
}

fn on_curve(curve: &[(f64, f64)], x: f64) -> f64 {
    for pair in curve.windows(2) {
        let [(x0, y0), (x1, y1)] = [pair[0], pair[1]];
        if x <= x1 {
            return y0 + (y1 - y0) * ((x - x0) / (x1 - x0)).max(0.0);
        }
    }
    curve[curve.len() - 1].1
}

/// Bits of the hours `from..to`.
const fn hours(from: i64, to: i64) -> u32 {
    ((1 << to) - 1) & !((1 << from) - 1)
}

impl Counts {
    // ---- work --------------------------------------------------------------

    /// Hours in which people are at work on the day before `self.tick`, by the hour.
    fn working_hours(&self, date: Date) -> u32 {
        let winter = matches!(date.month, 11 | 12 | 1 | 2);
        let (start, end) = if winter { (8, 16) } else { (7, 18) };
        let mean_c = f64::from(self.sky.mean_mc) / 1000.0;
        let in_store = self.homeland.profile().haul.closes;
        let of_year = i64::from(date.day_of_year());
        let at_work = match self.customs.form(CustomKind::Rest) {
            Form::MiddayRest if mean_c >= p::HOT_C => {
                hours(start, end + 2) & !hours(p::MIDDAY_HOURS.start, p::MIDDAY_HOURS.end)
            }
            Form::Fireside if mean_c < 0.0 => hours(start, end.min(p::HEARTH_HOUR)),
            Form::Feast if (in_store..in_store + p::FEAST_DAYS).contains(&of_year) => 0,
            _ => hours(start, end),
        };
        let meals = p::MEAL_HOURS.iter().fold(0, |m, h| m | 1 << h);
        at_work & !meals
    }

    /// Note the hours worked on the day that ended, and return the minutes the
    /// people of each trade brought to their own work.
    pub(super) fn work(&mut self, downpour: u32) -> [i64; 6] {
        let start = self.tick - DAY;
        let date = Date::at(start);
        let day = start / DAY;
        let rest = day % p::DAYS_PER_WEEK == p::DAYS_PER_WEEK - 1;
        let at_work = self.working_hours(date);
        let (all, dry) = (at_work.count_ones(), (at_work & !downpour).count_ones());
        let mut hours = [[0; 2]; 6];
        let (one_in, crew) = self.crew(date.month);
        let mut minutes = [0; 6];
        let busy = matches!(
            self.fields.stage,
            FieldStage::Sowing | FieldStage::Harvesting
        );
        for (slot, trade) in super::TRADES.iter().enumerate() {
            if rest && !(*trade == Occupation::Farmer && busy) {
                continue;
            }
            let indoors = match trade {
                Occupation::Crafter => true,
                Occupation::Farmer => self.fields.stage == FieldStage::Harvesting,
                _ => false,
            };
            let own = i64::from(if indoors { all } else { dry }) * 1000;
            let (own, built) = if one_in > 0 && crew[slot] {
                (own - own / one_in, i64::from(dry) * 1000 / one_in)
            } else {
                (own, 0)
            };
            hours[slot] = [if slot < 4 { own + built } else { built }, own];
            minutes[slot] = self.hands[slot] * own / 1000;
            self.site_minutes += self.hands[slot] * built / 1000;
        }
        self.hours[(day % MARKET_DAYS) as usize] = hours;
        minutes
    }

    /// `systems::works::crew`: one in how many goes to the building site, and of
    /// which trades.
    fn crew(&self, month: u8) -> (i64, [bool; 6]) {
        let one_in = match self.works.sites() {
            Sites::Homes | Sites::Building => 4,
            Sites::Upkeep => 12,
            Sites::Quiet => 0,
        };
        if one_in == 0 || (self.works.burnt.is_empty() && self.pressed()) {
            return (0, [false; 6]);
        }
        let livings = self.homeland.profile().livings;
        let idle = |trade: Occupation| {
            let mut of_trade = livings.iter().filter(|l| l.trade == trade);
            of_trade.all(|l| !(l.months.0..=l.months.1).contains(&month))
        };
        let goes = super::TRADES.map(|trade| match trade {
            Occupation::Farmer => self.fields.stage == FieldStage::Fallow && idle(trade),
            Occupation::Herder => idle(trade) && self.market.band == StoreBand::Ample,
            Occupation::Crafter | Occupation::Woodcutter => true,
            _ => false,
        });
        (one_in, goes)
    }

    // ---- fields ------------------------------------------------------------

    pub(super) fn arable_ha(&self, gains: &Gains) -> f64 {
        f64::from(self.land.arable_ha) * gains.land as f64 / 1000.0
    }

    fn sown_ha(&self) -> f64 {
        self.fields.sown_m2 as f64 / M2_PER_HA
    }

    fn water_factor(&self, drinks: Drinks) -> f64 {
        match drinks {
            Drinks::Soil => on_curve(&a::MOISTURE_CURVE, self.waters.soil_permille() as f64),
            Drinks::River => on_curve(&a::RIVER_CURVE, f64::from(self.waters.river_mm)),
        }
    }

    fn warmth_factor(&self, (none, full): (f64, f64)) -> f64 {
        ((f64::from(self.sky.now_mc) / 1000.0 - none) / (full - none)).clamp(0.0, 1.0)
    }

    pub(super) fn people_need(&self) -> i64 {
        self.need
    }

    fn needed_ha(&self) -> f64 {
        let year = (self.people_need() * YEAR / DAY) as f64;
        year / self.homeland.profile().crop.net_middling_g_per_ha
    }

    fn sowing_days(&self) -> f64 {
        let (first, last) = self.homeland.profile().crop.sow_months;
        f64::from(last - first + 1) * 30.0
    }

    /// Seed spoken for, grams.
    fn seed_reserve(&self, gains: &Gains) -> i64 {
        let arable = self.arable_ha(gains);
        let (left, days) = match self.fields.stage {
            FieldStage::Fallow => (arable, self.sowing_days()),
            FieldStage::Sowing => {
                let first = Tick::from(self.homeland.profile().crop.sow_months.0);
                let gone = (self.tick.rem_euclid(YEAR) - (first - 1) * MONTH) / DAY;
                (arable - self.sown_ha(), self.sowing_days() - gone as f64)
            }
            FieldStage::Growing | FieldStage::Harvesting => return 0,
        };
        let hands = self.of_trade[0] as f64;
        let sowable = hands * a::SOWING_MIN_PER_FARMER_DAY * days.max(0.0) / a::SOW_MIN_PER_HA;
        let enough = self.needed_ha() - (arable - left);
        (left.min(sowable).min(enough).max(0.0) * a::SEED_G_PER_HA).round() as i64
    }

    fn meant_ha(&self, gains: &Gains) -> f64 {
        let done = self.sown_ha();
        let left = self.arable_ha(gains) - done;
        let needed = (self.needed_ha() - done).max(0.0);
        let horizon = self.horizon_days();
        let to_eat = (horizon + SPARE_DAYS) * self.people_need();
        let held = self.market.store_g + self.expected(gains, horizon);
        let spare = held - self.seed_reserve(gains) - to_eat;
        left.min(needed + spare.max(0) as f64 / a::SEED_G_PER_HA)
            .max(0.0)
    }

    /// A day on the fields. What the farmers had to spare comes back.
    pub(super) fn till(&mut self, minutes: i64, gains: &Gains) -> i64 {
        let labour = minutes * gains.toil / 1000;
        let spare = (labour - self.fields.wanted).max(0);
        match self.fields.stage {
            FieldStage::Fallow => {}
            FieldStage::Sowing => self.sow(labour, gains),
            FieldStage::Growing => self.grow(labour, gains),
            FieldStage::Harvesting => {
                let reach = labour.max(0) * a::HARVEST_G_PER_MIN;
                let grams = reach.min(self.fields.standing_g);
                self.fields.standing_g -= grams;
                self.fields.harvested_g += grams;
                self.market.store_g += grams;
                self.food.harvested += grams;
            }
        }
        self.turn_season(gains);
        self.fields.wanted = self.labour_wanted(gains);
        spare
    }

    fn sow(&mut self, labour: i64, gains: &Gains) {
        let left = self.arable_ha(gains) - self.sown_ha();
        let able = (labour as f64 / a::SOW_MIN_PER_HA).min(left).max(0.0);
        if able == 0.0 {
            return;
        }
        let mut ha = able.min(self.meant_ha(gains));
        let wanted = (ha * a::SEED_G_PER_HA).round() as i64;
        let got = wanted.min(self.market.store_g);
        if got < wanted {
            ha = got as f64 / a::SEED_G_PER_HA;
        }
        if ha < able && !self.fields.because.contains(&self.market.band_event) {
            self.fields.because.push(self.market.band_event);
        }
        self.market.store_g -= got;
        self.food.sown += got;
        self.fields.sown_m2 += (ha * M2_PER_HA).round() as i64;
    }

    fn grow(&mut self, labour: i64, gains: &Gains) {
        let sown = self.sown_ha();
        if sown <= 0.0 {
            return;
        }
        let manned = (labour as f64 / (sown * a::FIELD_MIN_PER_HA_DAY)).min(1.0);
        let weeding = a::UNWEEDED_FACTOR + (1.0 - a::UNWEEDED_FACTOR) * manned;
        let crop = &self.homeland.profile().crop;
        let warm = crop.warmth.map_or(1.0, |w| self.warmth_factor(w));
        let days = a::GROWN_BY_DAY - f64::from(crop.sow_months.1) * 30.0;
        let season = with_works(self.water_factor(crop.drinks) * warm, gains);
        let gain = (season * weeding / days * PART).round() as i64;
        self.fields.growth = (self.fields.growth + gain).min(PART as i64);
        if self.flooded {
            let lost = self.fields.growth as f64 * a::FLOOD_LOSS;
            self.fields.growth -= lost.round() as i64;
        }
        let regime = self.sky.regime_event;
        if self.fields.because.last() != Some(&regime) {
            self.fields.because.push(regime);
        }
    }

    fn turn_season(&mut self, gains: &Gains) {
        let date = Date::at(self.tick);
        let crop = &self.homeland.profile().crop;
        let sowing = (crop.sow_months.0..=crop.sow_months.1).contains(&date.month);
        let harvest = match date.month {
            8 => date.day >= a::HARVEST_START_DAY,
            9 | 10 => true,
            _ => false,
        };
        let fields = &mut self.fields;
        match fields.stage {
            FieldStage::Fallow if sowing => {
                fields.stage = FieldStage::Sowing;
                fields.sown_m2 = 0;
                fields.growth = 0;
                fields.standing_g = 0;
                fields.harvested_g = 0;
                fields.because.clear();
            }
            FieldStage::Sowing if !sowing => {
                fields.stage = FieldStage::Growing;
                fields.sown_before = true;
                let ha = self.sown_ha().round();
                if ha >= self.arable_ha(gains).round() {
                    self.live_through(Lived::AllSown, self.market.haul);
                }
            }
            FieldStage::Growing if harvest => {
                let perfect = crop.perfect_g_per_ha * gains.harvest as f64 / 1000.0;
                let grown = self.fields.growth as f64 / PART;
                let standing = self.sown_ha() * perfect * grown;
                self.fields.standing_g = standing.round() as i64;
                self.fields.stage = FieldStage::Harvesting;
            }
            _ => {}
        }
        if self.fields.stage == FieldStage::Harvesting && (self.fields.standing_g == 0 || !harvest)
        {
            self.bring_home(gains);
        }
    }

    fn bring_home(&mut self, gains: &Gains) {
        let grams = self.fields.harvested_g;
        let perfect = self.homeland.profile().crop.perfect_g_per_ha * gains.harvest as f64 / 1000.0;
        let share = grams as f64 / (self.sown_ha() * perfect).max(1.0);
        let told = Told::Harvest {
            kg: (grams / 1000) as u32,
            permille: (share * 1000.0).round() as u16,
        };
        // The weather that did it: whatever hindered it, else what held last.
        let mut because = std::mem::take(&mut self.fields.because);
        because.reverse();
        because.sort_by_key(|c| !self.hindered(*c));
        because.push(self.market.haul);
        let event = self.tell(told, &because);
        self.fields.stage = FieldStage::Fallow;
        self.fields.standing_g = 0;
        self.fields.harvested_at = Some(self.tick);
        if self
            .main_living()
            .is_none_or(|n| self.stocks[n].in_season < grams)
        {
            self.market.haul = event;
        }
    }

    fn hindered(&self, cause: EventId) -> bool {
        match self.log.get(cause).map(|e| e.told) {
            Some(Told::Weather { regime }) => regime.hinders_growth(),
            _ => true,
        }
    }

    fn labour_wanted(&self, gains: &Gains) -> i64 {
        let gang = |ha: f64| ha * a::FIELD_MIN_PER_HA_DAY;
        let arable = self.arable_ha(gains);
        match self.fields.stage {
            FieldStage::Fallow => a::FALLOW_MIN_PER_DAY,
            FieldStage::Sowing => {
                let seeded = self.market.store_g as f64 / a::SEED_G_PER_HA;
                let left = self.meant_ha(gains).min(seeded);
                (left * a::SOW_MIN_PER_HA).min(gang(arable)).round() as i64
            }
            FieldStage::Growing => gang(self.sown_ha()).round() as i64,
            FieldStage::Harvesting => {
                let left = self.fields.standing_g / a::HARVEST_G_PER_MIN;
                left.min(gang(arable).round() as i64)
            }
        }
    }

    // ---- other livings -----------------------------------------------------

    fn main_living(&self) -> Option<usize> {
        (0..self.stocks.len()).max_by_key(|n| self.stocks[*n].taken)
    }

    fn carried(&self, living: &Living, gains: &Gains) -> f64 {
        let cleared = if living.of_the_land {
            gains.land as f64 / 1000.0
        } else {
            1.0
        };
        full_stock(living, &self.land) * cleared
    }

    /// A day of what lives and ripens. `minutes` by trade, of which the hunters turn
    /// to nuts before they turn to game.
    pub(super) fn gather(&mut self, minutes: &mut [i64; 6], gains: &Gains) {
        let livings = self.homeland.profile().livings;
        let month = Date::at(self.tick - DAY).month;
        for (n, living) in livings.iter().enumerate() {
            let full = self.carried(living, gains);
            let slot = trade_slot(living.trade).unwrap_or(0);
            let left = match &living.way {
                Way::Breeds(breeds) => {
                    self.live(n, living, breeds, full, gains);
                    let left = self.take(n, living, breeds, full, month, minutes[slot]);
                    self.judge(n, living, breeds);
                    left
                }
                Way::Ripens { from, until } => {
                    if (*from..=*until).contains(&month) {
                        let warm = self.warmth_factor(living.warmth);
                        let season = with_works(warm * self.water_factor(living.drinks), gains);
                        let gain = season / (f64::from(until - from + 1) * 30.0);
                        let growth = &mut self.stocks[n].growth;
                        *growth = (*growth + (gain * PART).round() as i64).min(PART as i64);
                    }
                    self.pick(n, living, full, month, minutes[slot])
                }
            };
            minutes[slot] = left;
        }
        if self.tick % MONTH == 0 {
            let m = &mut self.market;
            let grams = std::mem::take(&mut m.this_month);
            let before = std::mem::replace(&mut m.by_month[usize::from(month) - 1], grams);
            m.pace = (grams * 1000)
                .checked_div(before)
                .map_or(1000, |p| p.min(1000));
        }
    }

    fn live(&mut self, n: usize, living: &Living, breeds: &Breeds, full: f64, gains: &Gains) {
        let warm = self.warmth_factor(living.warmth);
        let mut grown = breeds.feed_growth * warm * self.water_factor(living.drinks);
        let mut lost = 1.0;
        if !breeds.hides {
            grown *= gains.hay as f64 / 1000.0;
            lost = gains.herd_loss as f64 / 1000.0;
        }
        let frost = (f64::from(-self.sky.now_mc) / 1000.0).max(0.0);
        let stock = &mut self.stocks[n];
        let (grams, feed) = (stock.grams as f64, stock.feed as f64 / PART);
        let appetite = grams / full * (1.0 + breeds.frost_appetite * frost);
        let eaten = appetite.min(feed + grown);
        let unfed = if appetite > 0.0 {
            1.0 - eaten / appetite
        } else {
            0.0
        };
        stock.feed = ((feed + grown - eaten).min(breeds.feed_max) * PART).round() as i64;
        let born = breeds.births * (1.0 - unfed) - breeds.deaths * lost;
        let starved = unfed * breeds.starve * lost;
        stock.grams += (grams * (born / (YEAR / DAY) as f64 - starved)).round() as i64;
    }

    /// Shares of a full stock that custom leaves alone: with an ample store and with a
    /// low one.
    fn left_alone(&self, breeds: &Breeds) -> [f64; 2] {
        let [ample, thin, _] = breeds.spare;
        [self.customs.spared(ample), self.customs.spared(thin)]
    }

    /// Returns the minutes left over.
    fn take(
        &mut self,
        n: usize,
        living: &Living,
        breeds: &Breeds,
        full: f64,
        month: u8,
        minutes: i64,
    ) -> i64 {
        let in_need = self.market.band != StoreBand::Ample;
        let open = (living.months.0..=living.months.1).contains(&month);
        let [ample, thin] = self.left_alone(breeds);
        let last = breeds.spare[2];
        let spared = if in_need {
            last + (thin - last) * self.market.covered as f64 / 1000.0
        } else {
            ample
        };
        let grams = self.stocks[n].grams as f64;
        let free = grams - spared * full;
        if minutes == 0 || free <= 0.0 || !(open || in_need) {
            return minutes;
        }
        let mut rate = living.g_per_min * self.customs.easy_take();
        if breeds.hides {
            rate *= (grams / full).min(1.0);
        }
        if self.sky.mean_mc < 0 {
            rate *= breeds.in_frost;
        }
        let taken = (minutes as f64 * rate).min(free) as i64;
        self.bring_in(n, taken);
        if living.months == ALL_YEAR {
            self.market.this_month += taken;
        }
        0
    }

    fn pick(&mut self, n: usize, living: &Living, full: f64, month: u8, minutes: i64) -> i64 {
        if !(living.months.0..=living.months.1).contains(&month) {
            return minutes;
        }
        let stock = &mut self.stocks[n];
        let ripe = std::mem::take(&mut stock.growth) as f64 / PART * full;
        stock.grams += ripe.round() as i64;
        let grams = ((minutes as f64 * living.g_per_min) as i64).min(stock.grams);
        self.bring_in(n, grams);
        if Date::at(self.tick).month != month && month == living.months.1 {
            // The rest falls and rots.
            self.stocks[n].grams = 0;
            self.close_season(n);
        }
        minutes - ((grams as f64 / living.g_per_min).ceil() as i64).min(minutes)
    }

    fn bring_in(&mut self, n: usize, grams: i64) {
        let stock = &mut self.stocks[n];
        let grams = grams.clamp(0, stock.grams);
        stock.grams -= grams;
        stock.taken += grams;
        stock.in_season += grams;
        self.market.store_g += grams;
        self.food.won += grams;
    }

    fn judge(&mut self, n: usize, living: &Living, breeds: &Breeds) {
        let share = self.stocks[n].grams as f64 / full_stock(living, &self.land);
        let permille = (share * 1000.0).round() as u16;
        let source = living.source;
        let weather = self.sky.regime_event;
        match self.stocks[n].scarce {
            None if share < breeds.scarce.0 => {
                let because = if self.market.band == StoreBand::Ample {
                    [weather, self.market.haul]
                } else {
                    [self.market.band_event, weather]
                };
                let event = self.tell(Told::Scarce { source, permille }, &because);
                self.stocks[n].scarce = Some(event);
                self.learn(Lesson::StockScarce, event);
            }
            Some(opened) if share > breeds.scarce.1 => {
                self.tell(Told::Recovered { source }, &[weather, opened]);
                self.stocks[n].scarce = None;
            }
            _ => {}
        }
        if self.tick % (3 * MONTH) == 0 {
            self.stocks[n].full_permille = i32::from(permille);
            self.stocks[n].in_season = 0;
        }
        if self.tick % YEAR == 0 {
            self.close_season(n);
        }
    }

    /// A year of this living, or the months in which it ripened.
    fn close_season(&mut self, n: usize) {
        let grams = std::mem::take(&mut self.stocks[n].taken);
        self.stocks[n].in_season = 0;
        if grams == 0 {
            return;
        }
        let source = self.homeland.profile().livings[n].source;
        let mut because = vec![self.sky.regime_event];
        because.extend(self.stocks[n].scarce);
        let kg = (grams / 1000) as u32;
        let event = self.tell(Told::Won { source, kg }, &because);
        self.stocks[n].last_won = Some(event);
        if grams > self.fields.harvested_g {
            self.market.haul = event;
        }
    }

    // ---- how long it will last ---------------------------------------------

    /// `systems::economy::horizon_days`.
    pub(super) fn horizon_days(&self) -> i64 {
        let today = self.tick.rem_euclid(YEAR) / DAY;
        let haul = &self.homeland.profile().haul;
        let harvested = self.fields.harvested_at.filter(|_| haul.is_harvest);
        let in_already = harvested.is_some_and(|t| self.tick - t < e::HARVEST_SEASON_DAYS * DAY);
        let days = if !in_already && (haul.opens..haul.closes).contains(&today) {
            haul.closes - today
        } else {
            let next = (haul.expected - today).rem_euclid(360);
            if in_already && next < haul.expected - haul.opens + 1 {
                next + 360
            } else {
                next
            }
        };
        days.max(e::MIN_HORIZON_DAYS)
    }

    fn affordable(&self) -> i64 {
        let Some(caravans) = &self.homeland.profile().caravans else {
            return 0;
        };
        let purse = self.market.treasury * caravans.purse_percent / 100;
        (purse * 1000 / caravans.price).min(caravans.load_g)
    }

    /// Caravans that call within `days`.
    fn visits(&self, days: i64) -> i64 {
        let Some(caravans) = &self.homeland.profile().caravans else {
            return 0;
        };
        let month = self.tick / MONTH;
        let last = (self.tick + days * DAY) / MONTH;
        let open = |m: &i64| {
            let of_year = (m.rem_euclid(12) + 1) as u8;
            (caravans.months.0..=caravans.months.1).contains(&of_year)
        };
        (month + 1..=last).filter(open).count() as i64
    }

    /// `systems::livings::expected`.
    fn expected_stocks(&self, gains: &Gains, days: i64) -> i64 {
        let livings = self.homeland.profile().livings;
        if livings.iter().all(|l| l.months != ALL_YEAR) {
            return 0;
        }
        let years = days as f64 / 360.0;
        let mut spare = 0.0;
        for (living, stock) in livings.iter().zip(&self.stocks) {
            if let Way::Breeds(breeds) = &living.way
                && living.months == ALL_YEAR
            {
                let spared = self.left_alone(breeds)[1] * self.carried(living, gains);
                let grams = stock.grams as f64;
                let grown = grams * (breeds.births - breeds.deaths) * years;
                spare += (grams + grown - spared).max(0.0);
            }
        }
        let today = self.tick.rem_euclid(YEAR) / DAY;
        let (mut day, end) = (today, today + days);
        let mut grams = 0;
        while day < end {
            let next = ((day / 30 + 1) * 30).min(end);
            let month = (day / 30).rem_euclid(12) as usize;
            grams += self.market.by_month[month] * (next - day) / 30;
            day = next;
        }
        (grams * self.market.pace / 1000).min(spare as i64)
    }

    fn expected(&self, gains: &Gains, days: i64) -> i64 {
        self.expected_stocks(gains, days) + self.visits(days) * self.affordable()
    }

    /// `systems::livings::herd_haul`.
    fn herd_haul(&self, gains: &Gains, days: i64) -> Option<i64> {
        let years = days as f64 / 360.0;
        let livings = self.homeland.profile().livings.iter();
        let grams = livings
            .zip(&self.stocks)
            .filter_map(|(living, stock)| match &living.way {
                Way::Breeds(breeds) if living.months != ALL_YEAR => {
                    let spared = self.left_alone(breeds)[0] * self.carried(living, gains);
                    let grams = stock.grams as f64;
                    let grown = grams * (breeds.births - breeds.deaths) * years;
                    Some((grams + grown - spared).max(0.0) as i64)
                }
                _ => None,
            });
        grams.reduce(|a, b| a + b)
    }

    fn edible(&self, gains: &Gains) -> i64 {
        (self.market.store_g - self.seed_reserve(gains)).max(0)
    }

    /// The days worth looking at. Where nothing comes in on the way only the last is.
    fn checkpoints(&self, horizon: i64) -> impl Iterator<Item = i64> + use<> {
        let profile = self.homeland.profile();
        let steady = profile.livings.iter().any(|l| l.months == ALL_YEAR);
        let first = if steady || profile.caravans.is_some() {
            e::CHECK_DAYS
        } else {
            horizon
        };
        (first..horizon)
            .step_by(e::CHECK_DAYS as usize)
            .chain([horizon])
    }

    /// `systems::economy::lasting_days`.
    fn lasting_days(&self, gains: &Gains, need: i64, horizon: i64) -> (i64, i64) {
        let held = self.edible(gains);
        let outlook = |day: i64, haul: i64| {
            let food = held + haul + self.expected(gains, day);
            let over = food - day * need;
            if over < 0 {
                food * horizon / (day * need)
            } else {
                horizon + over / need
            }
        };
        let to_haul = self.checkpoints(horizon).map(|d| outlook(d, 0)).min();
        let to_haul = to_haul.unwrap_or(0);
        let covered = |days: i64| (days * 1000 / horizon).clamp(0, 1000);
        let Some(haul) = self.herd_haul(gains, horizon) else {
            return (to_haul, covered(to_haul));
        };
        let after = outlook(horizon + YEAR / DAY, haul);
        let foreseen = after.max((horizon + SPARE_DAYS) * e::FORESIGHT_PERCENT / 100);
        (to_haul.min(foreseen), covered(to_haul.min(after)))
    }

    fn lacking(&self, gains: &Gains, need: i64, horizon: i64) -> i64 {
        let held = self.edible(gains);
        let spare = self.customs.spare_days();
        let gap = |day: i64, haul: i64| {
            (day + spare) * need - held - haul - self.expected_stocks(gains, day)
        };
        let to_haul = self.checkpoints(horizon).map(|day| gap(day, 0)).max();
        let beyond = self
            .herd_haul(gains, horizon)
            .map(|h| gap(horizon + YEAR / DAY, h));
        to_haul.max(beyond).unwrap_or(0)
    }

    // ---- market ------------------------------------------------------------

    /// Wages of the days since the last market, then food for as many to come.
    pub(super) fn hold_market(&mut self, gains: &Gains) {
        let days = MARKET_DAYS;
        self.pay_wages(gains, days);
        let need = self.people_need().max(daily_need(18));
        for _ in 0..days {
            let m = &mut self.market;
            let spoiled = m.store_g * gains.spoiling / (1000 * e::SPOIL_DIVISOR);
            m.store_g -= spoiled;
            self.food.spoiled += spoiled;
        }
        let excess = self.edible(gains) - self.customs.sell_above_days() * need;
        if excess > 0 {
            let sold = excess * e::EXPORT_PERCENT * days / 100;
            let pence = sold * self.market.price / 2 / 1000;
            self.market.store_g -= sold;
            self.food.sold += sold;
            self.market.treasury += pence;
            self.money.earned += pence;
        }
        let horizon = self.horizon_days();
        if self.tick % MONTH == 0 && self.visits_today() {
            for _ in 0..gains.caravans {
                self.trade(self.lacking(gains, need, horizon));
            }
        }
        let (lasting, covered) = self.lasting_days(gains, need, horizon);
        self.market.covered = covered;
        self.market.days_of_food = lasting;
        self.move_price(lasting, horizon, days);
        self.turn_band(need, lasting, horizon);
        let ration = self.ration(need, lasting, horizon);
        self.feed_homes(ration, days);
        self.count_hands();
    }

    fn visits_today(&self) -> bool {
        let caravans = self.homeland.profile().caravans.as_ref();
        let month = Date::at(self.tick).month;
        caravans.is_some_and(|c| (c.months.0..=c.months.1).contains(&month))
    }

    fn trade(&mut self, lacking: i64) {
        let Some(caravans) = &self.homeland.profile().caravans else {
            return;
        };
        let grams = self.affordable().min(lacking);
        if grams <= 0 {
            return;
        }
        let pence = (grams * caravans.price / 1000).min(self.market.treasury);
        self.market.store_g += grams;
        self.food.bought += grams;
        self.market.treasury -= pence;
        self.money.spent += pence;
        self.year.bought_g += grams;
        self.year.bought_pence += pence;
        self.live_through(Lived::TradersCame, self.market.band_event);
    }

    /// The common store pays every day for what was done for it that day, by the hour;
    /// what crafters make is sold beyond the map.
    fn pay_wages(&mut self, gains: &Gains, days: i64) {
        let hours = std::mem::take(&mut self.hours);
        let mut pay = [[[0; 2]; 6]; MARKET_DAYS as usize];
        let (mut pool, mut sum) = (self.market.treasury, [[0; 2]; 6]);
        for (day, hours) in hours.iter().enumerate() {
            let worked = |s: usize| self.hands[s] * hours[s][0];
            let total: i64 = (0..6).map(worked).sum();
            let paid = if total > 0 {
                pool / e::PAYOUT_DIVISOR
            } else {
                0
            };
            pool -= paid;
            for slot in 0..6 {
                let share = i128::from(paid) * i128::from(hours[slot][0]) * i128::from(PENNY);
                let share = share.checked_div(i128::from(total)).unwrap_or(0);
                sum[slot][0] += i64::try_from(share).unwrap_or(0);
                if slot >= 4 {
                    let craft = hours[slot][1] * e::CRAFT_PENCE_PER_100_MIN * gains.craft;
                    sum[slot][1] += craft * (PENNY / 1000) / 100_000;
                }
            }
            pay[day] = sum;
        }
        let stay = (1.0 - 1.0 / e::INCOME_DAYS as f64).powi(days as i32);
        for home in &mut self.homes {
            home.wages = pay.map(|day| home.earned(&day).iter().sum());
            let [wages, sales] = home.earned(&sum);
            self.market.treasury -= wages;
            self.money.earned += sales;
            home.purse += wages + sales;
            // Thousandths of a penny a day.
            let daily = (wages + sales) * 1000 / days;
            home.income = if home.income == 0 {
                daily
            } else {
                daily + ((home.income - daily) as f64 * stay).round() as i64
            };
        }
    }

    fn move_price(&mut self, lasting: i64, horizon: i64, days: i64) {
        let wanted = horizon + SPARE_DAYS;
        let surplus = lasting - horizon;
        let target = if lasting < wanted {
            BASE_PRICE + (e::PRICE_MAX - BASE_PRICE) * (wanted - lasting) / wanted
        } else if surplus <= e::GLUT_FROM_DAYS {
            BASE_PRICE
        } else {
            let depth = surplus.min(e::GLUT_FULL_DAYS) - e::GLUT_FROM_DAYS;
            BASE_PRICE
                - (BASE_PRICE - e::PRICE_MIN) * depth / (e::GLUT_FULL_DAYS - e::GLUT_FROM_DAYS)
        };
        for _ in 0..days {
            let price = self.market.price;
            let step = (price * e::PRICE_STEP_PERCENT / 100).max(1);
            self.market.price += (target - price).clamp(-step, step);
            self.tell_price();
        }
    }

    fn tell_price(&mut self) {
        let (price, from) = (self.market.price, self.market.price_logged);
        if price <= BASE_PRICE {
            self.market.dear = None;
        }
        if (price - from).abs() * 100 < from * e::PRICE_LOG_PERCENT {
            return;
        }
        self.market.price_logged = price;
        let because = [self.market.band_event, self.market.haul];
        // Around the normal price it says little, and little follows from it.
        if price > from && price > BASE_PRICE {
            let event = self.tell(Told::PriceRose { to: price as u32 }, &because);
            self.market.dear = Some(event);
        } else if price < from && price < BASE_PRICE {
            let event = self.tell(Told::PriceFell { to: price as u32 }, &because);
            self.learn(Lesson::Glut, event);
        }
    }

    fn turn_band(&mut self, need: i64, lasting: i64, horizon: i64) {
        let old = self.market.band;
        let band = match old {
            _ if self.market.store_g < need => StoreBand::Empty,
            StoreBand::Empty if lasting < e::RESTOCKED_DAYS => StoreBand::Empty,
            _ if lasting >= horizon + SPARE_DAYS => StoreBand::Ample,
            StoreBand::Ample if lasting >= horizon => StoreBand::Ample,
            _ => StoreBand::Low,
        };
        if band == old {
            return;
        }
        let days = lasting.max(0) as u32;
        let mut because = vec![self.market.haul, self.market.band_event];
        let (told, lesson) = match band {
            StoreBand::Empty => (Told::StoreEmpty, Lesson::StoreEmpty),
            StoreBand::Low => (Told::StoreLow { days }, Lesson::StoreLow),
            StoreBand::Ample => (Told::StoreFilled { days }, Lesson::Refilled),
        };
        let grown = self.moves.net();
        let crowd = (grown > 0
            && grown * 100 >= e::MOUTHS_PERCENT * self.heads()
            && band != StoreBand::Ample)
            .then(|| self.moves.latest_arrival(self.tick))
            .flatten();
        because.extend(crowd);
        if band == StoreBand::Low && self.sky.regime.hinders_growth() {
            because.insert(0, self.sky.regime_event);
        }
        let event = self.tell(told, &because);
        self.market.band = band;
        self.market.band_event = event;
        self.learn(lesson, event);
        if crowd.is_some() && band == StoreBand::Low {
            self.learn(Lesson::Crowded, event);
        }
    }

    fn ration(&self, need: i64, lasting: i64, horizon: i64) -> i64 {
        let planned = if self.market.band == StoreBand::Ample {
            1000
        } else {
            (lasting * 1000 / horizon).clamp(e::RATION_FLOOR, 1000)
        };
        planned.min(self.market.store_g.min(need) * 1000 / need)
    }

    fn feed_homes(&mut self, ration: i64, days: i64) {
        let relief = self.customs.relief();
        let ample = self.market.band == StoreBand::Ample;
        let day = Table {
            price: self.market.price,
            ration,
            ample,
            relief: if ample {
                [e::RELIEF_KEPT, relief.ample]
            } else {
                [relief.workerless, relief.scarce]
            },
            now: self.months(),
        };
        let mut homes = std::mem::take(&mut self.homes);
        let mut went_short = false;
        for home in &mut homes {
            let was_short = home.short;
            if home.at_ease(&day, days) {
                home.live(&day, days, self);
            } else {
                // From hand to mouth it matters on which day the wages come.
                let wages = std::mem::take(&mut home.wages);
                let last = wages.len() - 1;
                home.purse -= wages[last] - wages[0];
                for nth in 0..=last {
                    if nth > 0 {
                        home.purse += wages[nth] - wages[nth - 1];
                    }
                    home.live(&day, 1, self);
                }
            }
            went_short |= home.short && !was_short;
        }
        self.homes = homes;
        if went_short {
            self.live_through(Lived::WentShort, self.market.band_event);
        }
    }
}

/// What every home finds at one market.
struct Table {
    price: i64,
    ration: i64,
    ample: bool,
    /// Share of their need the poor are given, without and with somebody who works.
    relief: [i64; 2],
    now: i32,
}

/// Growth once works have saved a part of what drought or a chill would cost.
fn with_works(factor: f64, gains: &Gains) -> f64 {
    1.0 - (1.0 - factor) * gains.drought_loss as f64 / 1000.0
}

pub(super) fn is_low(band: RiverBand) -> bool {
    band == RiverBand::Low
}

pub(super) fn is_cold(regime: Regime) -> bool {
    regime == Regime::Cold
}

// ---- hunger ----------------------------------------------------------------

/// The `part`th third of a daily amount.
const fn third(daily: i64, part: i64) -> i64 {
    daily * (part + 1) / 3 - daily * part / 3
}

pub(super) fn ceiling(age: i32) -> i32 {
    let lost = (age - p::AGEING_AGE).max(0) * p::CEILING_LOSS_PER_YEAR;
    (MAX - lost).max(p::CEILING_FLOOR)
}

impl Home {
    /// Pence from the common store and from what was sold, at `pay` for each hand.
    fn earned(&self, pay: &[[i64; 2]; 6]) -> [i64; 2] {
        let of = |from: usize| {
            let slots = self.hands.iter().zip(pay);
            slots.map(|(h, p)| i64::from(*h) * p[from]).sum::<i64>() / PENNY
        };
        [of(0), of(1)]
    }

    /// Whether these days are all alike here, so that they can be reckoned at once.
    fn at_ease(&self, day: &Table, days: i64) -> bool {
        let all = days * self.need * day.price / 1000;
        self.settled && !self.short && day.ration >= 1000 && self.purse >= 2 * all
    }

    /// Shop, eat and be judged for `days` alike.
    fn live(&mut self, day: &Table, days: i64, village: &mut Counts) {
        let need = self.need.max(1);
        let all = need * days;
        let price = day.price;
        let mut want = ((e::PANTRY_DAYS + days - 1) * need - self.pantry).max(0);
        if day.ration < 1000 {
            want = want.min(all * day.ration / 1000);
        }
        let market = &mut village.market;
        let means = self.purse * 1000 / price;
        let bought = want.min(means).min(market.store_g);
        let paid = ((bought * price + 999) / 1000).min(self.purse);
        self.purse -= paid;
        market.treasury += paid;
        market.store_g -= bought;
        let mut held = self.pantry + bought;
        if means < want {
            let share = day.relief[usize::from(self.works())].min(day.ration);
            let given = (all * share / 1000 - held).clamp(0, market.store_g);
            market.store_g -= given;
            held += given;
        }
        let ate = held.min(all);
        self.pantry = held - ate;
        village.food.eaten += ate;

        let keep = e::SAVINGS_DAYS * need * price / 1000;
        for _ in 0..days {
            let goods = (self.purse - keep).max(0) * e::GOODS_PERCENT / 100;
            self.purse -= goods;
            village.money.spent += goods;
        }
        self.judge_food(held * 1000 / all, held >= e::STOCKED_DAYS * need, day, days);
        self.judge_work(need * price, days);
        if ate < all || !self.settled {
            self.feel(ate / days, days, day.now);
        }
    }

    fn judge_food(&mut self, obtained: i64, stocked: bool, day: &Table, days: i64) {
        if obtained < e::SHORT_BELOW {
            self.short_days += days as i32;
        } else if !self.short || obtained >= e::FED_FROM {
            self.short_days = 0;
        }
        if !self.short {
            self.short = self.short_days >= e::SHORT_AFTER_DAYS;
        } else if obtained >= e::FED_FROM && (day.ample || stocked) {
            self.short = false;
        }
    }

    /// `cost` of a day's food, thousandths of a penny as the income is.
    fn judge_work(&mut self, cost: i64, days: i64) {
        if !self.works() {
            (self.idle_days, self.workless) = (0, false);
            return;
        }
        if self.income < cost {
            self.idle_days += days as i32;
        } else {
            self.idle_days = 0;
        }
        if self.idle_days >= e::WORK_SCARCE_AFTER_DAYS {
            self.workless = true;
        } else if self.income * 100 >= cost * e::WORK_RETURNED_PERCENT {
            self.workless = false;
        }
    }

    /// Live `days` on `got` grams a day, as `systems::people` serves it: the same share
    /// for all up to what does no lasting harm, then the children first.
    fn feel(&mut self, got: i64, days: i64, now: i32) {
        let is_child = |s: &Soul| s.age(now) < 14;
        let of = |s: &Soul| daily_need(s.age(now));
        let child_need: i64 = self.souls.iter().filter(|s| is_child(s)).map(of).sum();
        let need = self.need.max(1);
        let got = got.min(need);
        let base = need * p::SUBSISTENCE_PERMILLE / 1000;
        let child_got = if got <= base {
            got * child_need / need
        } else {
            (child_need * p::SUBSISTENCE_PERMILLE / 1000 + got - base).min(child_need)
        };
        let missed = |need: i64, got: i64| {
            if need == 0 {
                0
            } else {
                ((need - got) * 1000 + need - 1) / need
            }
        };
        let child_missed = missed(child_need, child_got);
        let adult_missed = missed(need - child_need, got - child_got);
        let mut settled = true;
        for soul in &mut self.souls {
            let age = soul.age(now);
            let missed = if age < 14 { child_missed } else { adult_missed };
            let ceiling = ceiling(age);
            let (mut hunger, mut health) = (i32::from(soul.hunger), i32::from(soul.health));
            for meal in 0..3 * days {
                hunger = next_hunger(hunger, missed, meal % 3);
                health = next_health(health, hunger, ceiling, meal % 3);
            }
            (soul.hunger, soul.health) = (hunger as i16, health as i16);
            if hunger >= HUNGRY_AT {
                soul.hungry = true;
            } else if hunger < p::FED_BELOW {
                soul.hungry = false;
            }
            if health <= p::WEAK_AT {
                soul.weak = true;
            } else if health > p::REGAINED_AT {
                soul.weak = false;
            }
            settled &= hunger == 0 && health >= ceiling;
        }
        self.settled = settled;
        self.count_hands();
    }
}

fn next_hunger(hunger: i32, missed_permille: i64, meal: i64) -> i32 {
    let target = (p::HUNGER_TARGET_SPAN * missed_permille / 1000).min(i64::from(MAX)) as i32;
    if hunger < target {
        let rise = (third(p::HUNGER_PER_DAY, meal) * missed_permille + 999) / 1000;
        (hunger + rise as i32).min(target)
    } else {
        hunger - ((hunger - target) * p::HUNGER_RELIEF_PERMILLE + 999) / 1000
    }
}

fn next_health(health: i32, hunger: i32, ceiling: i32, meal: i64) -> i32 {
    let health = health - i32::from(health > ceiling && meal == 0);
    if hunger > p::HARMFUL_HUNGER {
        let span = MAX - p::HARMFUL_HUNGER;
        let loss = ((hunger - p::HARMFUL_HUNGER) * p::HEALTH_LOSS_PER_MEAL + span / 2) / span;
        (health - loss).max(0)
    } else if hunger < p::RECOVERY_HUNGER && health < ceiling {
        (health + third(p::HEALTH_GAIN_PER_DAY, meal) as i32).min(ceiling)
    } else {
        health
    }
}
