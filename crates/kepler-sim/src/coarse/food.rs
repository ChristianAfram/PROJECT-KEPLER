//! Fields, livings, the store, its price, and what each home gets of it.
//!
//! Crops and stocks live by the day, because a week of drought in June is not a week
//! of it in May. The market is held every day too: a home that earns nearly enough
//! goes hungry on some days and not on others, and a market every five days killed
//! other numbers. `systems::agriculture`, `livings` and `economy` say why every rule
//! is as it is.

use serde::{Deserialize, Serialize};

use super::belief::Kind;
use super::log::Told;
use super::numbers::{agriculture as a, economy as e, people as p, seen as s};
use super::{Counts, Hearths, Lived, trade_slot};
use crate::clock::{DAY, Date, MONTH, Tick, YEAR};
use crate::customs::{CustomKind, Form, Lesson};
use crate::homeland::{Breeds, Caravans, Drinks, Living, Way};
use crate::ids::EventId;
use crate::people::{Occupation, daily_need};
use crate::systems::economy::Outlook;
use crate::systems::economy::SPARE_DAYS;
use crate::systems::livings::full_stock;
use crate::works::{Gains, Sites};
use crate::world::{BASE_PRICE, FieldStage, Regime, RiverBand, StoreBand};

const ALL_YEAR: (u8, u8) = (1, 12);
/// Growth and feed are kept as whole numbers of this part.
const PART: f64 = 1e9;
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
    /// The last sowing that was finished: when, hectares, and of how many.
    pub(super) sown_last: Option<(Tick, i32, i32)>,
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
    /// Taken since the counting began.
    pub(super) won: i64,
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
    /// With those who founded another settlement.
    pub founders: i64,
    /// To another settlement, and from one.
    pub sent: i64,
    pub received: i64,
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
            - self.founders
            - self.sent
            + self.received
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
    /// With those who founded another settlement.
    pub founders: i64,
    /// To another settlement, and from one.
    pub sent: i64,
    pub received: i64,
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

/// `systems::economy::price_target`.
fn price_target(lasting: i64, horizon: i64) -> i64 {
    let wanted = horizon + SPARE_DAYS;
    let surplus = lasting - horizon;
    if lasting < wanted {
        BASE_PRICE + (e::PRICE_MAX - BASE_PRICE) * (wanted - lasting) / wanted
    } else if surplus <= e::GLUT_FROM_DAYS {
        BASE_PRICE
    } else {
        let depth = surplus.min(e::GLUT_FULL_DAYS) - e::GLUT_FROM_DAYS;
        BASE_PRICE - (BASE_PRICE - e::PRICE_MIN) * depth / (e::GLUT_FULL_DAYS - e::GLUT_FROM_DAYS)
    }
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
    pub(super) fn work(&mut self, downpour: u32, short: usize) -> [i64; 6] {
        let start = self.tick - DAY;
        let date = Date::at(start);
        let day = start / DAY;
        let rest = day % p::DAYS_PER_WEEK == p::DAYS_PER_WEEK - 1;
        let at_work = self.working_hours(date);
        let (all, dry) = (at_work.count_ones(), (at_work & !downpour).count_ones());
        let mut hours = [[0; 2]; 6];
        let (one_in, crew) = self.crew(date.month, short);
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
        self.hours = hours;
        minutes
    }

    /// `systems::works::crew`: one in how many goes to the building site, and of
    /// which trades.
    fn crew(&self, month: u8, short: usize) -> (i64, [bool; 6]) {
        let one_in = match self.works.sites() {
            Sites::Upkeep | Sites::Quiet if self.builds_a_shrine() => 4,
            Sites::Homes | Sites::Building => 4,
            Sites::Upkeep => 12,
            Sites::Quiet => 0,
        };
        if one_in == 0 || (self.works.burnt.is_empty() && self.pressed(short)) {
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

    /// Of all who live here, grams a day.
    pub fn people_need(&self) -> i64 {
        self.need
    }

    fn fertility(&self) -> f64 {
        self.locale.map_or(1.0, |l| l.soil)
    }

    /// Grams on a hectare after a perfect season.
    fn perfect_yield(&self, gains: &Gains) -> f64 {
        let perfect = self.homeland.profile().crop.perfect_g_per_ha;
        perfect * self.fertility() * gains.harvest as f64 / 1000.0
    }

    fn needed_ha(&self) -> f64 {
        let year = (self.people_need() * YEAR / DAY) as f64;
        year / (self.homeland.profile().crop.net_middling_g_per_ha * self.fertility())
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
        let held = self.market.store_g + self.ahead(gains, horizon).food(horizon);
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
                let (ha, of_ha) = (self.sown_ha().round(), self.arable_ha(gains).round());
                self.fields.sown_last = Some((self.tick, ha as i32, of_ha as i32));
                if ha >= of_ha {
                    self.live_through(Lived::AllSown, self.market.haul);
                }
            }
            FieldStage::Growing if harvest => {
                let perfect = self.perfect_yield(gains);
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
        let perfect = self.perfect_yield(gains);
        let share = grams as f64 / (self.sown_ha() * perfect).max(1.0);
        let told = Told::Harvest {
            kg: (grams / 1000) as u32,
            lost_kg: (self.fields.standing_g / 1000) as u32,
            permille: (share * 1000.0).round() as u16,
        };
        // The weather that did it: whatever hindered it, else what held last.
        let mut because = std::mem::take(&mut self.fields.because);
        because.reverse();
        because.sort_by_key(|c| !self.hindered(*c));
        because.push(self.market.haul);
        let before = self.fields.harvested_at.and_then(|_| self.last_harvest());
        let event = self.tell(told, &because);
        self.judge_harvest(event, (share * 1000.0).round() as i32, before);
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

    /// How good the last one was, permille, if anybody wants to know.
    fn last_harvest(&self) -> Option<i32> {
        self.belief.as_ref()?;
        let mut told = self.log.entries().iter().rev();
        told.find_map(|e| match e.told {
            Told::Harvest { permille, .. } => Some(i32::from(permille)),
            _ => None,
        })
    }

    fn judge_harvest(&mut self, event: EventId, now: i32, before: Option<i32>) {
        let (good, hard, odd) = if now < s::POOR_HARVEST {
            (false, 300 + s::POOR_HARVEST - now, 400)
        } else if before.is_some_and(|b| b < s::POOR_HARVEST) {
            (true, 500, 400)
        } else if now >= s::RICH_HARVEST {
            (true, 250, 200)
        } else {
            return;
        };
        self.happens(event, Kind::Harvest, good, hard, odd);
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
        full_stock(living, &self.land, self.locale.as_ref()) * cleared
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
        stock.won += grams;
        self.market.store_g += grams;
        self.food.won += grams;
    }

    fn judge(&mut self, n: usize, living: &Living, breeds: &Breeds) {
        let share =
            self.stocks[n].grams as f64 / full_stock(living, &self.land, self.locale.as_ref());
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
                self.tell(Told::Recovered { source, permille }, &[weather, opened]);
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
        self.stocks[n].in_season = 0;
        let grams = std::mem::take(&mut self.stocks[n].taken);
        self.tell_won(n, grams);
    }

    pub(super) fn tell_won(&mut self, n: usize, grams: i64) {
        if grams == 0 {
            return;
        }
        let source = self.homeland.profile().livings[n].source;
        let mut because = vec![self.sky.regime_event];
        because.extend(self.stocks[n].scarce);
        let kg = (grams / 1000) as u32;
        let permille = self.stocks[n].full_permille as u16;
        let told = Told::Won {
            source,
            kg,
            permille,
        };
        let event = self.tell(told, &because);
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
        let caravans = self.homeland.profile().caravans.as_ref();
        let Some(caravans) = caravans.filter(|_| !self.rules.bonds) else {
            return 0;
        };
        let purse = self.market.treasury * caravans.purse_percent / 100;
        (purse * 1000 / caravans.price).min(caravans.load_g)
    }

    /// What `systems::livings::expected` and the caravans of the months to come are
    /// asked for over and over, reckoned once, for so many days.
    fn ahead(&self, gains: &Gains, days: i64) -> Ahead {
        let profile = self.homeland.profile();
        let mut ahead = Ahead {
            into_month: (self.tick / DAY).rem_euclid(30),
            visit_g: self.affordable(),
            pace: self.market.pace,
            months: [Coming::default(); FORESIGHT_MONTHS],
            stocks: [(0.0, 0.0, 0.0); MOST_LIVINGS],
            bred: 0,
        };
        let steady = profile.livings.iter().zip(&self.stocks);
        for (living, stock) in steady.filter(|(l, _)| l.months == ALL_YEAR) {
            if let Way::Breeds(breeds) = &living.way {
                let spared = self.left_alone(breeds)[1] * self.carried(living, gains);
                let grams = stock.grams as f64;
                let growth = grams * (breeds.births - breeds.deaths);
                ahead.stocks[ahead.bred] = (grams, growth, spared);
                ahead.bred += 1;
            }
        }
        if ahead.bred == 0 && profile.caravans.is_none() {
            return ahead;
        }
        let this = (self.tick / MONTH).rem_euclid(12) as usize;
        let (mut grams, mut visits) = (0, 0);
        let last = ((ahead.into_month + days) / 30) as usize;
        for (n, month) in ahead.months[..=last].iter_mut().enumerate() {
            let of_year = (this + n) % 12;
            let calls = |c: &Caravans| (c.months.0..=c.months.1).contains(&(of_year as u8 + 1));
            // One comes at the end of the month before, which is the first of this.
            visits += i64::from(n > 0 && profile.caravans.as_ref().is_some_and(calls));
            let in_full = self.market.by_month[of_year];
            *month = Coming {
                grams,
                visits,
                in_full,
            };
            grams += if n == 0 {
                in_full * (30 - ahead.into_month) / 30
            } else {
                in_full
            };
        }
        ahead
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

    pub(super) fn edible(&self, gains: &Gains) -> i64 {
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
    fn lasting_days(&self, held: i64, gains: &Gains, need: i64, horizon: i64) -> (i64, i64) {
        let next = self.herd_haul(gains, horizon);
        let ahead = self.ahead(gains, furthest(horizon, next));
        // Days that the food of `day` lasts, or, if it is enough, what is over.
        let outlook = |day: i64, haul: i64| {
            let food = held + haul + ahead.food(day);
            let over = food - day * need;
            if over < 0 {
                Err(food * horizon / (day * need))
            } else {
                Ok(over)
            }
        };
        let days = |seen: Result<i64, i64>| seen.map_or_else(|d| d, |over| horizon + over / need);
        let (mut lacking, mut least_over) = (None, i64::MAX);
        for day in self.checkpoints(horizon) {
            match outlook(day, 0) {
                Ok(over) => least_over = least_over.min(over),
                Err(days) => lacking = Some(lacking.map_or(days, |d: i64| d.min(days))),
            }
        }
        // Days that lack something are always fewer than the horizon has.
        let to_haul = days(lacking.map_or(Ok(least_over), Err));
        let covered = |days: i64| (days * 1000 / horizon).clamp(0, 1000);
        let Some(haul) = next else {
            return (to_haul, covered(to_haul));
        };
        let after = days(outlook(horizon + YEAR / DAY, haul));
        let foreseen = after.max((horizon + SPARE_DAYS) * e::FORESIGHT_PERCENT / 100);
        (to_haul.min(foreseen), covered(to_haul.min(after)))
    }

    pub(super) fn lacking(&self, gains: &Gains, need: i64, horizon: i64) -> i64 {
        let held = self.edible(gains);
        let spare = self.customs.spare_days();
        let next = self.herd_haul(gains, horizon);
        let ahead = self.ahead(gains, furthest(horizon, next));
        let gap = |day: i64, haul: i64| (day + spare) * need - held - haul - ahead.stocks_give(day);
        let to_haul = self.checkpoints(horizon).map(|day| gap(day, 0)).max();
        let beyond = next.map(|h| gap(horizon + YEAR / DAY, h));
        to_haul.max(beyond).unwrap_or(0)
    }

    // ---- market ------------------------------------------------------------

    pub(super) fn hold_market(&mut self, gains: &Gains, hearths: &mut Hearths) {
        self.pay_wages(gains, hearths);
        let need = self.people_need().max(daily_need(18));
        let spoiled = self.market.store_g * gains.spoiling / (1000 * e::SPOIL_DIVISOR);
        self.market.store_g -= spoiled;
        self.food.spoiled += spoiled;
        let excess = self.excess(gains);
        if excess > 0 && !self.rules.bonds {
            let sold = excess * e::EXPORT_PERCENT / 100;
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
        let (lasting, covered) = self.lasting_days(self.edible(gains), gains, need, horizon);
        self.market.covered = covered;
        self.market.days_of_food = lasting;
        self.move_price(lasting, horizon);
        self.turn_band(need, lasting, horizon, hearths.heads);
        let ration = self.ration(need, lasting, horizon);
        self.feed_homes(ration, hearths);
    }

    /// What is in the store beyond what the village keeps.
    pub(super) fn excess(&self, gains: &Gains) -> i64 {
        let need = self.people_need().max(daily_need(18));
        self.edible(gains) - self.customs.sell_above_days() * need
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

    /// `systems::economy::outlook_of`.
    pub(crate) fn outlook(&self) -> Outlook {
        let gains = self.works.gains();
        let horizon = self.horizon_days();
        let next = horizon + YEAR / DAY;
        let haul = self.herd_haul(&gains, horizon);
        let ahead = self.ahead(&gains, furthest(horizon, haul));
        let coming = self.checkpoints(horizon);
        Outlook {
            held: self.edible(&gains),
            need: self.people_need().max(daily_need(18)),
            horizon,
            coming: coming.map(|day| (day, ahead.food(day))).collect(),
            after: haul.map(|haul| (next, haul + ahead.food(next))),
            level: self.level(),
        }
    }

    fn move_price(&mut self, lasting: i64, horizon: i64) {
        let target = self.dear(price_target(lasting, horizon));
        let price = self.market.price;
        let step = (price * e::PRICE_STEP_PERCENT / 100).max(1);
        self.market.price += (target - price).clamp(-step, step);
        self.tell_price();
    }

    fn tell_price(&mut self) {
        let (price, from) = (self.market.price, self.market.price_logged);
        let normal = self.dear(BASE_PRICE);
        if price <= normal {
            self.market.dear = None;
        }
        // A step of a penny is not worth telling, however few of them there are.
        if (price - from).abs() * 100 < from * e::PRICE_LOG_PERCENT
            || self.rules.bonds && (price - from).abs() < 2
        {
            return;
        }
        self.market.price_logged = price;
        let because = [self.market.band_event, self.market.haul];
        let (low, high) = (
            price < from && price < normal,
            price > from && price > normal,
        );
        let (from, to) = (from as u32, price as u32);
        // Around the normal price it says little, and little follows from it.
        if high {
            let event = self.tell(Told::PriceRose { from, to }, &because);
            self.market.dear = Some(event);
        } else if low {
            let event = self.tell(Told::PriceFell { from, to }, &because);
            self.learn(Lesson::Glut, event);
        }
    }

    fn turn_band(&mut self, need: i64, lasting: i64, horizon: i64, heads: i64) {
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
        if band == StoreBand::Ample || old == StoreBand::Empty {
            // What came from others in this need.
            because.extend(self.loads.came.filter(|c| *c > self.market.band_event));
            because.reverse();
        }
        let (told, lesson) = match band {
            StoreBand::Empty => (Told::StoreEmpty, Lesson::StoreEmpty),
            StoreBand::Low => (Told::StoreLow { days }, Lesson::StoreLow),
            StoreBand::Ample => (Told::StoreFilled { days }, Lesson::Refilled),
        };
        let grown = self.moves.net();
        let crowd =
            (grown > 0 && grown * 100 >= e::MOUTHS_PERCENT * heads && band != StoreBand::Ample)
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
        match band {
            StoreBand::Empty => self.happens(event, Kind::StoreEmpty, false, 500, 250),
            StoreBand::Ample => self.happens(event, Kind::StoreFilled, true, 300, 300),
            StoreBand::Low => {}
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
}

/// Two harvests and the way there.
const FORESIGHT_MONTHS: usize = 38;
/// No land lives on more kinds of game, fish and herds than that.
const MOST_LIVINGS: usize = 4;

/// What comes in between hauls.
struct Ahead {
    /// Days of this month that are gone.
    into_month: i64,
    visit_g: i64,
    pace: i64,
    months: [Coming; FORESIGHT_MONTHS],
    /// Of each stock taken all year round: grams, growth a year, and what is spared.
    stocks: [(f64, f64, f64); MOST_LIVINGS],
    bred: usize,
}

/// Until the beginning of a month: grams, and caravans that called. Then what such a
/// month brings.
#[derive(Clone, Copy, Default)]
struct Coming {
    grams: i64,
    visits: i64,
    in_full: i64,
}

impl Ahead {
    fn food(&self, days: i64) -> i64 {
        let month = ((self.into_month + days) / 30) as usize;
        self.stocks_give(days) + self.months[month].visits * self.visit_g
    }

    fn stocks_give(&self, days: i64) -> i64 {
        if self.bred == 0 {
            return 0;
        }
        let years = days as f64 / 360.0;
        let left = |(grams, growth, spared): &(f64, f64, f64)| grams + growth * years - spared;
        let spare: f64 = self.stocks[..self.bred]
            .iter()
            .map(|s| left(s).max(0.0))
            .sum();
        let end = self.into_month + days;
        let last = &self.months[(end / 30) as usize];
        let since = if end < 30 { days } else { end % 30 };
        let grams = last.grams + last.in_full * since / 30;
        (grams * self.pace / 1000).min(spare as i64)
    }
}

/// The last day that is looked at: a year on where the herds are the next haul.
fn furthest(horizon: i64, herd_haul: Option<i64>) -> i64 {
    horizon + herd_haul.map_or(0, |_| YEAR / DAY)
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
