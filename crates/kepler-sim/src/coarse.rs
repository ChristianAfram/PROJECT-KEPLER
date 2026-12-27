//! A settlement far from anybody's eyes, counted and not simulated person by person.
//!
//! [`Counts`] holds what a [`World`] comes down to: for every home who lives in it by
//! month of birth, sex and trade, and what it owns; the store, the treasury, soil,
//! water, crops, herds, customs and works. [`Counts::step`] lets a month pass by the
//! rules and numbers of the full systems. What makes it cheap is what it leaves out:
//! nobody has a name, a place or an hour of the day, and the history ([`log`]) counts
//! heads.
//!
//! Homes are kept apart because hunger is a matter of who can pay: while the store is
//! low the poor get half of what they need, and it is they who die and leave. A mean
//! of all homes would never starve.
//!
//! The weather is that of the full world to the day, since it comes from the seed
//! alone. The luck of people is not: births, deaths and journeys are other throws
//! with the same odds. So a year here is a year as it might have been.
//!
//! Money, food, water and people balance exactly, see [`Counts::audit`].
//!
//! Somebody who was seen in full keeps their id here, and everybody else has a number
//! by order of birth or arrival. [`look`] makes a full world of it all again.

pub mod belief;
mod folk;
pub mod food;
pub mod found;
pub mod goods;
mod homes;
mod keep;
pub mod log;
pub mod look;
pub mod moves;
mod numbers;
pub mod sky;
pub mod trade;
mod wards;
mod ways;
pub(crate) mod wed;
pub mod weigh;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use self::goods::Wares;
use self::trade::Loads;
use crate::clock::{DAY, MONTH, Tick, YEAR};
use crate::commands::Recent;
use crate::customs::Customs;
use crate::dice::Dice;
use crate::events::{DeathReason, Event, EventKind};
use crate::homeland::Climate;
use crate::homeland::{Drinks, Homeland};
use crate::ids::{EventId, PersonId, Who};
use crate::ledger::{Food, Money, Water};
use crate::locale::Locale;
use crate::people::{HouseholdStatus, Occupation, Sex};
use crate::rules::Rules;
use crate::works::{WorkKind, Works};
use crate::world::{Land, StateHash, World};
use belief::Belief;
use food::{Fields, FoodBook, Market, MoneyBook, Stock};
pub use homes::Hearths;
use log::{Log, Told};
pub use numbers::works::Lived;
use sky::{Day, Ground, Sky, Waters};

/// Those who work, first the four who fill the common store.
const TRADES: [Occupation; 6] = [
    Occupation::Farmer,
    Occupation::Hunter,
    Occupation::Fisher,
    Occupation::Herder,
    Occupation::Woodcutter,
    Occupation::Crafter,
];

/// The place after all trades, for those who have none.
const NO_TRADE: usize = TRADES.len();

/// The place in [`TRADES`] of whatever somebody does, or [`NO_TRADE`]. A table, because
/// everybody is asked every month and no two in a row do the same.
static SLOTS: [u8; 8] = {
    let mut slots = [NO_TRADE as u8; 8];
    let mut n = 0;
    while n < TRADES.len() {
        slots[TRADES[n] as usize] = n as u8;
        n += 1;
    }
    slots
};

fn slot_of(trade: Occupation) -> usize {
    usize::from(SLOTS[trade as usize])
}

/// The place of a trade in [`TRADES`].
fn trade_slot(trade: Occupation) -> Option<usize> {
    Some(slot_of(trade)).filter(|slot| *slot != NO_TRADE)
}

/// From here on numbers are those of people nobody has seen, below it `PersonId`s.
const UNSEEN: u32 = 1 << 31;
/// No parent is recorded, or no household that was ever seen.
const NOBODY: u32 = u32::MAX;

/// Somebody who is counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Soul {
    /// See [`UNSEEN`]; so are the parents'.
    id: u32,
    mother: u32,
    father: u32,
    /// Month of birth, 0 being the first after the founding.
    pub born: i32,
    /// Month in which she last gave birth.
    pub last_birth: i32,
    pub hunger: i16,
    pub health: i16,
    pub sex: Sex,
    pub trade: Occupation,
    /// Parents and their children under this roof share a number. 0: nobody's.
    pub family: u8,
    /// Married to the other one of the family who is.
    pub wed: bool,
    pub hungry: bool,
    pub weak: bool,
}

impl Soul {
    fn new(id: u32, born: i32, sex: Sex, trade: Occupation, family: u8) -> Self {
        Self {
            id,
            mother: NOBODY,
            father: NOBODY,
            born,
            last_birth: i32::MIN / 2,
            hunger: 0,
            health: 900,
            sex,
            trade,
            family,
            wed: false,
            hungry: false,
            weak: false,
        }
    }

    pub fn age(&self, month: i32) -> i32 {
        (month - self.born).div_euclid(12)
    }

    /// Whether they are that old, which is quicker to say than how old they are.
    fn is_aged(&self, years: i32, month: i32) -> bool {
        month - self.born >= 12 * years
    }

    /// Whom a power can point at while they are counted.
    pub fn person(&self) -> PersonId {
        PersonId(self.id)
    }

    fn was_seen(&self) -> bool {
        self.id < UNSEEN
    }

    /// Whose surname they bear: the father's, else the mother's, else one of their own.
    fn elder(&self) -> u32 {
        let elders = [self.father, self.mother];
        elders.into_iter().find(|n| *n != NOBODY).unwrap_or(self.id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Home {
    /// The `HouseholdId` of one that was seen in full, else `NOBODY`.
    house: u32,
    /// For how many homes that fare like it this one stands: see [`weigh`].
    #[serde(skip, default = "weigh::one")]
    weight: i64,
    pub souls: Vec<Soul>,
    /// Grams, pence.
    pub pantry: i64,
    pub purse: i64,
    /// Running mean, pence a day.
    pub income: i64,
    pub short_days: i32,
    pub idle_days: i32,
    pub short: bool,
    pub workless: bool,
    /// Whether nobody here is hungry or has health to regain.
    settled: bool,
    /// Whether somebody came or went since it was last counted.
    moved: bool,
    // What follows from who lives here:
    need: i64,
    workers: u8,
    /// Minutes of work an hour, by trade.
    hands: [u32; 6],
}

impl Default for Home {
    fn default() -> Self {
        Self {
            house: NOBODY,
            weight: 1,
            souls: Vec::new(),
            pantry: 0,
            purse: 0,
            income: 0,
            short_days: 0,
            idle_days: 0,
            short: false,
            workless: false,
            settled: false,
            moved: false,
            need: 0,
            workers: 0,
            hands: [0; 6],
        }
    }
}

/// People who left and may come back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gone {
    house: u32,
    #[serde(skip, default = "weigh::one")]
    weight: i64,
    pub since: i32,
    pub souls: Vec<Soul>,
    pub purse: i64,
}

/// Heads since the counting began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heads {
    pub opening: i64,
    pub opening_away: i64,
    pub born: i64,
    pub died: i64,
    /// Of those: of hunger or the weakness it left.
    pub starved: i64,
    pub left: i64,
    pub came: i64,
    pub returned: i64,
    pub away_died: i64,
    /// Gone for good.
    pub away_lost: i64,
    /// Went to found another settlement.
    pub founders: i64,
    /// Went to live in another, and came from one.
    pub sent: i64,
    pub received: i64,
}

/// What is told once a year.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Year {
    born: u32,
    died: u32,
    wed: u32,
    taken_in: u32,
    bought_g: i64,
    bought_pence: i64,
    eaten: i64,
    spoiled: i64,
    sold: i64,
}

/// More mouths and fewer over the last three years, by the month.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Moves {
    months: Vec<i64>,
    now: i64,
    arrival: Option<(EventId, Tick)>,
}

impl Moves {
    const MONTHS: usize = 36;

    fn come(&mut self, heads: i64, _arrived: bool) {
        self.now += heads;
    }

    fn gone(&mut self, heads: i64) {
        self.now -= heads;
    }

    fn close_month(&mut self) {
        if self.months.len() == Self::MONTHS {
            self.months.remove(0);
        }
        self.months.push(std::mem::take(&mut self.now));
    }

    fn net(&self) -> i64 {
        self.months.iter().sum::<i64>() + self.now
    }

    fn latest_arrival(&self, now: Tick) -> Option<EventId> {
        let lately = |(_, tick): &(EventId, Tick)| now - tick < Self::MONTHS as Tick * MONTH;
        self.arrival.filter(lately).map(|(event, _)| event)
    }
}

/// The death of somebody who was seen in full.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Death {
    id: u32,
    tick: Tick,
    reason: DeathReason,
    /// If hunger was behind it.
    event: Option<EventId>,
    away: bool,
}

/// What became of those who were seen in full and are counted no more.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Fates {
    deaths: Vec<Death>,
    /// Households in which nobody is left, and since when.
    ended: Vec<(u32, Tick)>,
    /// Away for longer than anybody comes back from.
    lost: Vec<Gone>,
    /// Went to live in another settlement: who, when, and in what land.
    moved: Vec<(u32, Tick, Homeland)>,
}

impl Fates {
    /// `home` is about to be forgotten because nobody lives there.
    fn end(&mut self, house: u32, now: Tick) {
        if house != NOBODY {
            self.ended.push((house, now));
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Counts {
    pub seed: u64,
    /// Sets the throws that concern people apart from those of the weather.
    luck: u64,
    pub homeland: Homeland,
    pub tick: Tick,
    pub land: Land,
    pub sky: Sky,
    pub waters: Waters,
    pub fields: Fields,
    pub stocks: Vec<Stock>,
    pub market: Market,
    pub homes: Vec<Home>,
    pub away: Vec<Gone>,
    pub customs: Customs,
    pub works: Works,
    /// What else speaks for a work, once a year each.
    lived: Vec<(Lived, Tick, EventId)>,
    /// When each kind of work was last thought of, -1 for never.
    thought_of: [Tick; WorkKind::ALL.len()],
    moves: Moves,
    pub food: FoodBook,
    pub money: MoneyBook,
    pub census: Heads,
    year: Year,
    pub log: Log,
    /// The entry with which the counting began: what lies before it explains nothing
    /// more exactly.
    origin: EventId,
    flooded: bool,
    /// When the counting began.
    since: Tick,
    /// How many were born or came since, which numbers them.
    numbered: u32,
    /// Nameless people beyond the land, of whom strangers come.
    nameless: i64,
    /// Who came from other settlements and lives, by number.
    incomers: BTreeMap<u32, wed::Incomer>,
    fates: Fates,

    /// By trade, what each worked today for the common store and at their own craft,
    /// thousandths of hours.
    hours: [[i64; 2]; 6],
    /// Minutes of work at the building sites.
    site_minutes: i64,
    // What follows from the homes:
    need: i64,
    hands: [i64; 6],
    of_trade: [i64; 6],

    #[serde(skip)]
    pub(crate) loads: Loads,
    #[serde(skip)]
    pub(crate) wares: Wares,
    /// Those of the whole planet, which hashes them.
    #[serde(skip)]
    pub(crate) rules: Rules,
    /// As in [`World::locale`].
    #[serde(skip)]
    locale: Option<Locale>,
    /// What they believe, in a world with gods. Not part of the state of others, so
    /// it is hashed apart.
    #[serde(skip)]
    belief: Option<Box<Belief>>,
    /// How many homes are kept at most, whatever they stand for, and how many villages
    /// this one is as large as. An experiment: see [`weigh`].
    #[serde(skip)]
    keep: Option<usize>,
    #[serde(skip, default = "weigh::one")]
    scale: i64,
    #[serde(skip)]
    owed: weigh::Owed,
}

/// Heads, kilograms or pence as they are told.
fn told(heads: impl TryInto<u32>) -> u32 {
    heads.try_into().unwrap_or(u32::MAX)
}

impl Counts {
    /// Count a full world, at the end of any day. Only its past is lost: its last
    /// twelve years go on being remembered, but what they were is told no more.
    pub fn of(world: &World) -> Self {
        assert_eq!(world.tick % DAY, 0, "a settlement is counted at midnight");
        let mut log = Log::default();
        let founded = world.events.get(EventId(0)).map_or(0, |e| e.tick);
        let land = log.push(founded, Told::Land, &[]);
        let residents = world.residents.len() as u32;
        let homes = world.resident_households().count() as u32;
        let taken = Told::TakenOver { residents, homes };
        let origin = log.push(world.tick, taken, &[land]);
        let regime = Told::Weather {
            regime: world.weather.regime,
        };
        let regime_event = log.push(world.tick, regime, &[]);
        let known = |old: EventId| if old == EventId(0) { land } else { origin };

        let mut customs = world.customs.clone();
        for custom in &mut customs.held {
            custom.event = known(custom.event);
        }
        for memory in &mut customs.memories {
            memory.event = known(memory.event);
            memory.with = None;
        }
        let mut works = world.works.clone();
        for work in &mut works.built {
            (work.begun, work.event) = (origin, origin);
        }
        for burnt in &mut works.burnt {
            burnt.event = origin;
        }
        if let Some(idea) = &mut works.idea {
            idea.event = origin;
        }
        let (lived, thought_of) = lived_of(world, origin);

        let opening = |balance: i64| balance;
        let water = |w: Water| world.water.balance(w);
        let fields = &world.agriculture;
        let harvested_at = fields.last_harvest.and_then(|h| world.events.get(h));
        let mut counts = Self {
            seed: world.seed,
            luck: world.seed,
            homeland: world.homeland,
            tick: world.tick,
            land: world.land,
            sky: Sky {
                regime: world.weather.regime,
                regime_event,
                now_mc: (world.weather.temperature_c * 1000.0).round() as i32,
                mean_mc: (world.weather.mean_c * 1000.0).round() as i32,
                frozen: frozen(world),
                turned: None,
                held: world.weather.held.clone(),
                forced_by: forced_by(world),
            },
            waters: Waters {
                soil_um: water(Water::Soil),
                ground_um: water(Water::Groundwater),
                river_um: water(Water::River) + water(Water::Falling),
                snow_um: water(Water::Snowpack),
                came_um: world.water.in_stock(),
                went_um: 0,
                streams_um: 0,
                ran_off_um: 0,
                soil_band: world.hydrology.soil_band,
                river_band: world.hydrology.river_band,
                river_mm: world.hydrology.river_level_mm,
            },
            fields: Fields {
                stage: fields.stage,
                sown_m2: (fields.sown_ha * 10_000.0).round() as i64,
                growth: (fields.growth * 1e9).round() as i64,
                standing_g: fields.standing_grams,
                harvested_g: fields.harvested_grams,
                wanted: fields.labour_wanted,
                harvested_at: harvested_at.map(|e| e.tick),
                because: vec![origin],
                sown_before: fields.last_sowing.is_some(),
                sown_last: None,
            },
            stocks: world
                .livings
                .stocks
                .iter()
                .map(|s| Stock {
                    grams: s.grams.round() as i64,
                    feed: (s.feed * 1e9).round() as i64,
                    growth: (s.growth * 1e9).round() as i64,
                    taken: s.taken,
                    scarce: s.scarce.map(|_| origin),
                    last_won: s.last_won.map(|_| origin),
                    full_permille: match s.last_won.and_then(|e| world.events.get(e)) {
                        Some(Event {
                            kind: EventKind::FoodWon { permille, .. },
                            ..
                        }) => *permille,
                        _ => 0,
                    },
                    in_season: s.taken,
                    won: 0,
                })
                .collect(),
            market: Market {
                store_g: world.food.balance(Food::Granary),
                treasury: world.money.balance(Money::Treasury),
                price: world.economy.price,
                price_logged: world.economy.price_logged,
                dear: world.economy.dear_event.map(|_| origin),
                band: world.economy.store_band,
                band_event: origin,
                days_of_food: i64::from(world.economy.days_of_food),
                by_month: world.livings.by_month,
                this_month: world.livings.this_month,
                pace: world.livings.pace,
                covered: world.livings.covered,
                haul: origin,
            },
            homes: Vec::new(),
            away: Vec::new(),
            customs,
            works,
            lived,
            thought_of,
            moves: moves_of(world, origin),
            food: FoodBook::default(),
            money: MoneyBook::default(),
            census: Heads::default(),
            year: Year::default(),
            log,
            origin,
            flooded: false,
            since: world.tick,
            numbered: 0,
            nameless: world.census.hinterland_pool(),
            incomers: BTreeMap::new(),
            fates: Fates::default(),
            hours: [[0; 2]; 6],
            site_minutes: 0,
            need: 0,
            hands: [0; 6],
            of_trade: [0; 6],
            loads: Loads::default(),
            wares: Wares::default(),
            rules: Rules::default(),
            locale: world.locale,
            belief: None,
            keep: None,
            scale: 1,
            owed: weigh::Owed::default(),
        };
        let gods = world.gods.as_ref();
        counts.belief = gods.map(|g| Box::new(Belief::counted(world, g, origin)));
        for household in &world.households {
            let purse = opening(world.money.balance(Money::Purse(household.id)));
            let souls = souls_of(world, &household.members);
            match household.status {
                HouseholdStatus::Resident => counts.homes.push(Home {
                    house: household.id.0,
                    souls,
                    pantry: world.food.balance(Food::Pantry(household.id)),
                    purse,
                    income: household.income,
                    short_days: household.short_days,
                    idle_days: household.idle_days,
                    short: household.short.is_some(),
                    workless: household.workless.is_some(),
                    ..Home::default()
                }),
                HouseholdStatus::Away { since } => counts.away.push(Gone {
                    house: household.id.0,
                    weight: 1,
                    since: (since / MONTH) as i32,
                    souls,
                    purse,
                }),
                HouseholdStatus::Dissolved { .. } => {}
            }
        }
        counts.away.sort_by_key(|g| g.since);
        counts.recount(true);
        counts.census.opening = counts.heads();
        counts.census.opening_away = counts.heads_away();
        counts.food.opening = counts.food_here();
        counts.money.opening = counts.money_here();
        counts
    }

    /// The same settlement under the same sky with other luck, to see how much of
    /// what happens to it is chance.
    pub fn with_luck(mut self, luck: u64) -> Self {
        self.luck = self.seed ^ luck.rotate_left(32);
        self
    }

    // ---- reading -----------------------------------------------------------

    pub(crate) fn locale(&self) -> Option<Locale> {
        self.locale
    }

    pub fn heads(&self) -> i64 {
        self.homes
            .iter()
            .map(|h| h.weight * h.souls.len() as i64)
            .sum()
    }

    /// Who somebody is who came from another settlement.
    pub(crate) fn incomer(&self, number: u32) -> Option<Who> {
        self.incomers.get(&number).map(|i| i.who)
    }

    pub(crate) fn incomers(&self) -> impl Iterator<Item = (u32, Who)> {
        self.incomers.iter().map(|(n, i)| (*n, i.who))
    }

    /// Who lives here, by number.
    pub(crate) fn numbers(&self) -> impl Iterator<Item = u32> {
        self.homes.iter().flat_map(|h| &h.souls).map(|s| s.id)
    }

    fn heads_away(&self) -> i64 {
        self.away
            .iter()
            .map(|g| g.weight * g.souls.len() as i64)
            .sum()
    }

    /// Residents by age in years, women and men.
    pub fn by_age(&self) -> Vec<[u32; 2]> {
        let mut ages = Vec::new();
        for home in &self.homes {
            for soul in &home.souls {
                let age = soul.age(self.months()).max(0) as usize;
                if ages.len() <= age {
                    ages.resize(age + 1, [0; 2]);
                }
                ages[age][usize::from(soul.sex == Sex::Male)] += home.weight as u32;
            }
        }
        ages
    }

    fn food_here(&self) -> i64 {
        let pantries = self.homes.iter().map(|h| h.weight * h.pantry);
        self.market.store_g + pantries.sum::<i64>() + self.owed.food
    }

    fn money_here(&self) -> i64 {
        let purses = self.homes.iter().map(|h| h.weight * h.purse);
        let away = self.away.iter().map(|g| g.weight * g.purse);
        let wares = self.wares.orders + self.wares.till;
        let common = self.market.treasury + self.owed.money + wares;
        common + purses.chain(away).sum::<i64>()
    }

    /// Violations of law 3. Empty when healthy.
    pub fn audit(&self) -> Vec<String> {
        let c = &self.census;
        let books = [
            ("food", self.food_here() - self.food.held()),
            (
                "money",
                self.money_here() - self.money.opening - self.money.earned
                    + self.money.spent
                    + self.money.founders
                    + self.money.sent
                    - self.money.received,
            ),
            ("water", self.waters.error()),
            (
                "people",
                self.heads() - c.opening - c.born - c.came - c.returned
                    + c.died
                    + c.left
                    + c.founders
                    + c.sent
                    - c.received,
            ),
            (
                "people away",
                self.heads_away() - c.opening_away - c.left
                    + c.returned
                    + c.away_died
                    + c.away_lost,
            ),
        ];
        let mut wrong: Vec<String> = books
            .iter()
            .filter(|(_, off)| *off != 0)
            .map(|(what, off)| format!("{what} off by {off}"))
            .collect();
        let owed = |h: &Home| h.pantry < 0 || h.purse < 0;
        if self.market.store_g < 0 || self.market.treasury < 0 || self.homes.iter().any(owed) {
            wrong.push("somebody owns less than nothing".into());
        }
        wrong
    }

    /// Hash of the complete state, history included.
    pub fn hash(&self) -> StateHash {
        let mut bytes = postcard::to_stdvec(self).expect("state serialises");
        if let Some(locale) = &self.locale {
            bytes = postcard::to_extend(locale, bytes).expect("state serialises");
        }
        if let Some(belief) = &self.belief {
            bytes = postcard::to_extend(belief, bytes).expect("state serialises");
        }
        if self.loads != Loads::default() {
            bytes = postcard::to_extend(&self.loads, bytes).expect("state serialises");
        }
        if self.wares != Wares::default() {
            bytes = postcard::to_extend(&self.wares, bytes).expect("state serialises");
        }
        StateHash(*blake3::hash(&bytes).as_bytes())
    }

    // ---- time --------------------------------------------------------------

    pub fn step_years(&mut self, years: i64) {
        self.step_months(12 * years, &mut Hearths::default());
    }

    pub fn step_months(&mut self, months: i64, room: &mut Hearths) {
        for _ in 0..months {
            self.month(room);
        }
    }

    /// Live to the end of the month.
    pub fn step(&mut self) {
        self.month(&mut Hearths::default());
    }

    /// What they believe. `None` where there are no gods.
    pub fn belief(&self) -> Option<&Belief> {
        self.belief.as_deref()
    }

    pub(crate) fn belief_mut(&mut self) -> Option<&mut Belief> {
        self.belief.as_deref_mut()
    }

    fn builds_a_shrine(&self) -> bool {
        self.belief.as_ref().is_some_and(|b| b.builds())
    }

    fn month(&mut self, hearths: &mut Hearths) {
        if let Some(belief) = &mut self.belief {
            belief.next_month(self.tick / MONTH);
        }
        hearths.load(&self.homes);
        hearths.worth(&self.works);
        loop {
            let gains = hearths.gains;
            self.day(&gains, hearths);
            if self.tick % MONTH == 0 {
                hearths.grow_older(&self.homes, self.months());
            }
            self.hold_market(&gains, hearths);
            self.build(hearths);
            hearths.worth(&self.works);
            if self.tick % MONTH == 0 {
                break;
            }
        }
        hearths.stow(&mut self.homes);
        self.month_of_people();
        if let Some(keep) = self.keep {
            self.thin(keep);
            self.recount(false);
        }
        self.month_of_works();
        self.month_of_customs();
        if self.tick % YEAR == 0 {
            self.close_year();
        }
        self.month_of_belief();
    }

    /// The number of the next one who is born or comes.
    fn number(&mut self) -> u32 {
        next_number(&mut self.numbered)
    }

    fn climate(&self) -> Climate {
        let usual = self.homeland.profile().climate;
        self.locale.map_or(usual, |l| l.climate(&usual))
    }

    fn day(&mut self, gains: &crate::works::Gains, hearths: &mut Hearths) {
        let profile = self.homeland.profile();
        let climate = &self.climate();
        let sky = self.locale.map_or(self.seed, |l| l.sky);
        let start = self.tick;
        if let Some((regime, command)) = self.sky.turn(climate, sky, start) {
            self.sky.regime = regime;
            let because = command.map(|c| match c.0 ^ sky::HERE {
                here if here < sky::HERE => EventId(here),
                _ => self.origin,
            });
            self.sky.forced_by = command;
            self.sky.regime_event = self.tell(Told::Weather { regime }, because.as_slice());
            if food::is_cold(regime) {
                self.live_through(Lived::Cold, self.sky.regime_event, wards::Of::All);
            }
        }
        let day = Day::draw(climate, sky, start, self.sky.regime);
        self.tick += DAY;
        let sent = self.belief.as_mut().map(|b| std::mem::take(&mut b.rain_mm));
        let rain_um = day.rain_um + i64::from(sent.unwrap_or(0)) * 1000;
        self.sky.pass(climate, self.tick, &day);
        if let Some(days_late) = self.sky.season_turned(climate, self.tick) {
            self.winter_turned(days_late);
        }
        let growing = self.fields.stage == crate::world::FieldStage::Growing;
        let watered = if growing {
            // The river is as large as for one village, but so is each part's share.
            self.fields.sown_m2 as f64 / 10_000.0 / self.scale as f64
        } else {
            0.0
        };
        let ground = Ground {
            profile,
            land: &self.land,
            water: self.locale.map_or(1.0, |l| l.water),
        };
        self.waters
            .pass(&ground, &self.sky, self.tick, rain_um, watered);
        let was = self.waters.soil_band;
        let (_, river) = self.waters.turn();
        self.notice_ground(was, river);

        let mut minutes = self.work(
            day.downpour(numbers::people::HEAVY_RAIN_UM_H),
            hearths.short,
        );
        for slot in &mut minutes[1..4] {
            *slot = *slot * gains.toil / 1000;
        }
        minutes[0] = self.till(minutes[0], gains);
        self.gather(&mut minutes, gains);
        self.storm(&day, hearths);
        if self.belief.is_some() {
            self.pray_today();
        }
    }

    fn close_year(&mut self) {
        let year = std::mem::take(&mut self.year);
        let kg = |grams: i64| told(grams / 1000);
        let life = [self.origin];
        let food = [self.market.haul, self.market.band_event];
        if year.born > 0 {
            self.tell(
                Told::Born {
                    heads: told(year.born),
                },
                &life,
            );
        }
        if year.died > 0 {
            self.tell(
                Told::Died {
                    heads: told(year.died),
                },
                &life,
            );
        }
        if year.wed > 0 {
            self.tell(
                Told::Wed {
                    couples: told(year.wed),
                },
                &life,
            );
        }
        if year.taken_in > 0 {
            let heads = told(year.taken_in);
            self.tell(Told::TakenIn { heads }, &life);
        }
        if year.bought_g > 0 {
            let told = Told::Traders {
                kg: kg(year.bought_g),
                pence: told(year.bought_pence),
            };
            self.tell(told, &food);
        }
        let before = [year.eaten, year.spoiled, year.sold];
        let now = [self.food.eaten, self.food.spoiled, self.food.sold];
        [self.year.eaten, self.year.spoiled, self.year.sold] = now;
        let told = Told::Kept {
            eaten: kg(now[0] - before[0]),
            spoiled: kg(now[1] - before[1]),
            sold: kg(now[2] - before[2]),
        };
        self.tell(told, &food);
    }

    // ---- plumbing ----------------------------------------------------------

    /// Numbers go on from those given before somebody looked, so that nobody ever gets
    /// that of another.
    pub(crate) fn number_from(&mut self, given: u32) {
        self.numbered = given;
    }

    pub(crate) fn numbers_given(&self) -> u32 {
        self.numbered
    }

    fn tell(&mut self, told: Told, because: &[EventId]) -> EventId {
        self.log.push(self.tick, told, because)
    }

    /// Lands of one world share its seed, but not their luck.
    fn dice(&self, stream: &str) -> Dice {
        Dice::new(self.luck, &format!("{stream} {}", self.homeland), self.tick)
    }

    /// What follows from who lives in which home: for `everybody` once a month, when
    /// all are older, and else for those where somebody came or went.
    fn recount(&mut self, everybody: bool) {
        let now = self.months();
        for home in &mut self.homes {
            if everybody || home.moved {
                home.recount(now);
            }
        }
        self.need = self.homes.iter().map(|h| h.weight * h.need).sum();
        let mut of_trade = [0; NO_TRADE + 1];
        for home in &self.homes {
            for soul in &home.souls {
                of_trade[slot_of(soul.trade)] += home.weight;
            }
        }
        self.of_trade.copy_from_slice(&of_trade[..NO_TRADE]);
        self.count_hands();
    }

    fn count_hands(&mut self) {
        self.hands = [0; 6];
        for home in &self.homes {
            for (sum, hands) in self.hands.iter_mut().zip(home.hands) {
                *sum += home.weight * i64::from(hands);
            }
        }
    }
}

fn next_number(numbered: &mut u32) -> u32 {
    let id = UNSEEN | *numbered;
    *numbered += 1;
    id
}

/// Hash of many settlements, in their order.
pub fn hash_all<'a>(settlements: impl IntoIterator<Item = &'a Counts>) -> StateHash {
    let mut all = blake3::Hasher::new();
    for counts in settlements {
        all.update(&counts.hash().0);
    }
    StateHash(*all.finalize().as_bytes())
}

// ---- taking over a full world -------------------------------------------------

/// The command that made the present weather.
fn forced_by(world: &World) -> Option<EventId> {
    let turned = world.events.get(world.weather.regime_event)?;
    turned.causes.first().copied()
}

fn frozen(world: &World) -> bool {
    let last = world.weather.winter_event.and_then(|e| world.events.get(e));
    last.is_none_or(|e| matches!(e.kind, EventKind::WinterCame { .. }))
}

fn souls_of(world: &World, members: &[PersonId]) -> Vec<Soul> {
    let mut souls = Vec::with_capacity(members.len() + 1);
    // Couples and lone parents first, each family under a number of its own.
    let mut heads: Vec<[Option<PersonId>; 2]> = Vec::new();
    let is_child = |p: PersonId| world.person(p).occupation == Occupation::Child;
    for id in members {
        let person = world.person(*id);
        let partner = person.partner.filter(|p| members.contains(p));
        let known = heads.iter().any(|h| h.contains(&Some(*id)));
        if !is_child(*id) && !known {
            heads.push([Some(*id), partner]);
        }
    }
    let month_of = |tick: Tick| (tick + MONTH - 1).div_euclid(MONTH) as i32;
    for id in members {
        let person = world.person(*id);
        let of = |h: &[Option<PersonId>; 2]| {
            if is_child(*id) {
                let parent = |p: Option<PersonId>| p.is_some() && h.contains(&p);
                parent(person.mother) || parent(person.father)
            } else {
                h.contains(&Some(*id))
            }
        };
        let family = heads.iter().position(of).map_or(0, |n| n as u8 + 1);
        let born = month_of(person.born);
        let mut soul = Soul::new(id.0, born, person.sex, person.occupation, family);
        let parent = |p: Option<PersonId>| p.map_or(NOBODY, |p| p.0);
        (soul.mother, soul.father) = (parent(person.mother), parent(person.father));
        soul.wed = person.partner.is_some_and(|p| members.contains(&p));
        (soul.hunger, soul.health) = (person.hunger as i16, person.health as i16);
        (soul.hungry, soul.weak) = (person.hungry.is_some(), person.weak.is_some());
        souls.push(soul);
    }
    for child in &world.people {
        let mother = child
            .mother
            .and_then(|m| members.iter().position(|p| *p == m));
        if let Some(n) = mother {
            let born = month_of(child.born);
            souls[n].last_birth = souls[n].last_birth.max(born);
        }
    }
    souls
}

fn moves_of(world: &World, origin: EventId) -> Moves {
    let month = |r: &Recent| (world.tick - r.tick) / MONTH;
    let mut months = vec![0; Moves::MONTHS];
    let (come, gone) = (&world.economy.mouths_come, &world.economy.mouths_gone);
    let all = come
        .iter()
        .map(|r| (r, 1))
        .chain(gone.iter().map(|r| (r, -1)));
    for (moved, sign) in all {
        let ago = month(moved) as usize;
        if ago < Moves::MONTHS {
            months[Moves::MONTHS - 1 - ago] += sign * moved.amount;
        }
    }
    let arrived = |r: &&Recent| {
        let kind = world.events.get(r.event).map(|e| &e.kind);
        matches!(
            kind,
            Some(
                EventKind::Arrived { .. }
                    | EventKind::Returned { .. }
                    | EventKind::Settled { .. }
                    | EventKind::Counted(Told::Came { .. })
            )
        )
    };
    let arrival = come.iter().rev().find(arrived);
    Moves {
        months,
        now: 0,
        arrival: arrival.map(|r| (origin, r.tick)),
    }
}

/// What the last twelve years hold that speaks for a work, and when each kind was
/// last thought of: `systems::works::look_back`.
type LivedThrough = (Vec<(Lived, Tick, EventId)>, [Tick; WorkKind::ALL.len()]);

fn lived_of(world: &World, origin: EventId) -> LivedThrough {
    let mut lived: Vec<(Lived, Tick, EventId)> = Vec::new();
    let mut thought_of = [-1; WorkKind::ALL.len()];
    let drinks = world.homeland.profile().crop.drinks;
    for event in world.events.iter() {
        if let EventKind::IdeaCame { work } = event.kind {
            thought_of[work as usize] = event.tick;
        }
        let Some(taught) = taught_by(event, drinks) else {
            continue;
        };
        let year = event.tick.div_euclid(YEAR);
        let known = lived
            .iter()
            .any(|l| l.0 == taught && l.1.div_euclid(YEAR) == year);
        if world.tick - event.tick < 12 * YEAR && !known {
            lived.push((taught, event.tick, origin));
        }
    }
    (lived, thought_of)
}

/// `systems::works::taught_by`.
fn taught_by(event: &Event, drinks: Drinks) -> Option<Lived> {
    use crate::world::{Regime, RiverBand, SoilBand};
    use numbers::works::{CHILD_UNDER_AGE, HARD_WINTER_DAYS};
    match event.kind {
        EventKind::SoilTurned {
            band: SoilBand::Parched | SoilBand::Dry,
            ..
        } if drinks == Drinks::Soil => Some(Lived::Drought),
        EventKind::RiverTurned {
            band: RiverBand::Low,
            ..
        } if drinks == Drinks::River => Some(Lived::Drought),
        EventKind::WeatherTurned {
            regime: Regime::Cold,
        } => Some(Lived::Cold),
        EventKind::WinterCame { days_late } if days_late <= -HARD_WINTER_DAYS => Some(Lived::Cold),
        EventKind::WinterEnded { days_late } if days_late >= HARD_WINTER_DAYS => Some(Lived::Cold),
        EventKind::Died {
            reason: DeathReason::Fever,
            ..
        } if !event.approximate => Some(Lived::FeverKilled),
        EventKind::Died {
            reason: DeathReason::Misfortune,
            age,
        } if age < CHILD_UNDER_AGE && !event.approximate => Some(Lived::ChildDied),
        EventKind::CaravanCame { .. } => Some(Lived::TradersCame),
        EventKind::HouseholdShort { .. } => Some(Lived::WentShort),
        EventKind::FieldsSown { ha, of_ha } if ha >= of_ha => Some(Lived::AllSown),
        EventKind::Counted(Told::Lived { what }) => Some(what),
        _ => None,
    }
}
