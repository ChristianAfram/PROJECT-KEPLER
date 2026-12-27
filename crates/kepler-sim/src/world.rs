//! The state of the valley, its hash, and the few operations that touch more
//! than one part of it at once (being born, dying, moving house, leaving).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::clock::{DAY, HOUR, MONTH, Tick, YEAR, is_due, next_due};
use crate::coarse::kin::WED_FROM;
use crate::commands::{HeldWeather, LoggedCommand, Powers, Recent};
use crate::customs::{Customs, Tradition};
use crate::dice::Dice;
use crate::events::{ArriveReason, DeathReason, EventKind, EventLog, LeaveReason};
use crate::gods::{God, Gods};
use crate::homeland::{Climate, Homeland, Profile, Way};
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::ledger::{Book, Census, Favour, Food, Money, Water};
use crate::locale::Locale;
use crate::names::Names;
use crate::people::{
    Activity, Household, HouseholdStatus, MAX, Occupation, Person, Place, Sex, Status, daily_need,
};
use crate::systems;
use crate::systems::hydrology::soil_band;
use crate::systems::livings::full_stock;
use crate::ties::Ties;
use crate::valley::Valley;
use crate::works::Works;

pub const HINTERLAND_POOL: i64 = 20_000;
/// Pence per kilogram of grain when supply is comfortable.
pub const BASE_PRICE: i64 = 100;
/// Water the soil can hold, micrometres.
pub const SOIL_CAPACITY_UM: i64 = 150_000;
/// Causes kept per list. What is dropped beyond that is lost to `why`, unless
/// one of the causes kept happens to lead to it. The event log still has it.
const MAX_CAUSES: usize = 6;
/// Share of a full stock of animals that the founders found.
const FOUNDING_STOCK: f64 = 0.7;

/// Physical facts taken from the generated terrain at the founding.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Land {
    /// Hectares the founders could put under crops. See [`World::arable_ha`].
    pub arable_ha: i32,
    /// Share of the catchment under forest, 0..=1000.
    pub forest_permille: i32,
    /// Share of rain that runs off instead of soaking in, 0..=1000.
    pub runoff_permille: i32,
    /// Homes the village has room for.
    pub home_plots: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Regime {
    Drought,
    Dry,
    Normal,
    Wet,
    /// Colder than the season, by as much as the homeland's climate says.
    Cold,
}

impl Regime {
    /// Whether less grows under it than usual.
    pub fn hinders_growth(self) -> bool {
        matches!(self, Self::Drought | Self::Dry | Self::Cold)
    }
}

/// Written by weather (and by commands).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeatherState {
    pub regime: Regime,
    /// The `WeatherTurned` event that set `regime`.
    pub regime_event: EventId,
    pub temperature_c: f64,
    /// Rain falling now, micrometres per hour.
    pub rain_um_h: i64,
    /// Fallen since midnight.
    pub rain_today_um: i64,
    /// 0..=1
    pub cloud: f64,
    /// Latest `HeavyRain`.
    pub heavy_rain: Option<(Tick, EventId)>,
    /// Set by `drought` and `cold`: the regime is held until then.
    pub held_until: Option<Tick>,
    /// The commands behind that, in the order they take effect. The first one
    /// is holding the weather now.
    pub held: Vec<HeldWeather>,
    /// `rain` commands that may still be felt, in id order.
    pub rain_commands: Vec<Recent>,
    /// Running mean of the temperature over about ten days, degrees C.
    pub mean_c: f64,
    /// The latest `WinterCame` or `WinterEnded`, in lands with a real winter.
    pub winter_event: Option<EventId>,
    /// The latest `WeatherTurned` to cold, and the last tick it held.
    pub last_cold: Option<(Tick, EventId)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SoilBand {
    Parched,
    Dry,
    Good,
    Waterlogged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiverBand {
    Low,
    Normal,
    Flood,
}

/// Levels at the end of a day, to tell later what happened since.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaterMark {
    pub tick: Tick,
    pub soil_permille: i32,
    pub river_level_mm: i32,
    /// All water that reached the ground by nature since the founding: rain,
    /// melted snow, streams from the mountains. Micrometres.
    pub rained_um: i64,
}

/// The rise or fall a level is in the middle of. Small reversals do not end it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Swing {
    pub rising: bool,
    /// Where it began.
    pub from: WaterMark,
    /// The furthest it has got.
    pub furthest: WaterMark,
}

/// A weather regime and the levels it found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegimeStay {
    pub event: EventId,
    pub since: WaterMark,
}

/// Written by hydrology.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HydrologyState {
    /// Soil water as a share of what the soil can hold, 0..=1000.
    pub soil_permille: i32,
    pub soil_band: SoilBand,
    /// The `SoilTurned` event that opened the current band.
    pub soil_event: EventId,
    /// While the soil is not Good: the `SoilTurned` that last made it worse. A
    /// parched soil that is now only dry is still dry because of that.
    pub soil_trouble: Option<EventId>,
    pub river_level_mm: i32,
    pub river_band: RiverBand,
    pub river_event: EventId,
    // What the causes of the next change are worked out from:
    pub yesterday: WaterMark,
    pub soil_swing: Swing,
    pub river_swing: Swing,
    /// Regimes in force since the older of the two swings began, oldest first.
    pub stays: Vec<RegimeStay>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldStage {
    Fallow,
    Sowing,
    Growing,
    Harvesting,
}

/// Written by agriculture; `labour_minutes` is added to by people.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgricultureState {
    pub stage: FieldStage,
    pub sown_ha: f64,
    /// Accumulated growth of this season's crop, 0..=1. 1 is a perfect season.
    pub growth: f64,
    /// Grain standing in the fields. Not food until harvested.
    pub standing_grams: i64,
    pub harvested_grams: i64,
    /// Effective farm minutes worked since agriculture last ran.
    pub labour_minutes: i64,
    /// Effective farm minutes the fields want per day at this stage.
    pub labour_wanted: i64,
    /// Why this season's crop is what it is: soil bands it grew through, floods,
    /// labour lost; the weather if nothing went wrong. Reset at sowing.
    pub season_causes: Vec<EventId>,
    /// Weather regimes the crop grew under and for how many days.
    pub season_weather: Vec<(EventId, i32)>,
    /// Farmers who died or left since the last harvest.
    pub labour_lost: Vec<EventId>,
    pub last_sowing: Option<EventId>,
    pub last_harvest: Option<EventId>,
    pub last_harvest_grams: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoreBand {
    Empty,
    Low,
    Ample,
}

/// Written by the food economy (and by commands).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EconomyState {
    /// Pence per kilogram.
    pub price: i64,
    /// Price when the last `PriceRose`/`PriceFell` was logged.
    pub price_logged: i64,
    /// The last `PriceRose` or `PriceFell`.
    pub price_event: EventId,
    /// While grain is dearer than normal: the last `PriceRose`.
    pub dear_event: Option<EventId>,
    /// Days the granary, without the seed set aside, lasts at present
    /// consumption.
    pub days_of_food: i32,
    pub store_band: StoreBand,
    /// The event that opened the current store band.
    pub store_event: EventId,
    /// `gift-grain` commands that may still be felt, in id order.
    pub gifts: Vec<Recent>,
    /// Deaths and departures of the last years, in id order: fewer mouths.
    pub mouths_gone: Vec<Recent>,
    /// Births and arrivals of the last years, in id order: more mouths.
    pub mouths_come: Vec<Recent>,
}

/// One wild stock, herd or grove, as `Profile::livings` describes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StockState {
    /// Food that lives or stands there, grams. Not food until taken.
    pub grams: f64,
    /// Feed left, in days of a full stock's need. Unused by what ripens.
    pub feed: f64,
    /// Accumulated growth of this year's crop, 0..=1. Unused by what breeds.
    pub growth: f64,
    /// Since the last `FoodWon`, grams.
    pub taken: i64,
    /// Since the band last turned: taken by people, and starved, grams.
    pub thinned: (f64, f64),
    /// What went wrong since the last `FoodWon`.
    pub troubles: Vec<EventId>,
    /// Weather regimes since then and for how many days.
    pub weather: Vec<(EventId, i32)>,
    /// The `StockTurned` that opened the present scarcity.
    pub scarce: Option<EventId>,
    /// The latest `FoodWon`.
    pub last_won: Option<EventId>,
}

/// Written by the livings system; minutes are added by people and agriculture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LivingsState {
    /// One per entry of `Profile::livings`, in the same order.
    pub stocks: Vec<StockState>,
    /// Effective minutes worked since the system last ran, by `FOOD_TRADES`.
    /// Farmers: only what the fields left them.
    pub minutes: [i64; 4],
    /// `FoodWon` and `CaravanCame` of the last year, grams, in id order.
    pub hauls: Vec<Recent>,
    /// What the stocks taken all year round gave in each month when it last
    /// came round, and in the present one so far. Grams.
    pub by_month: [i64; 12],
    pub this_month: i64,
    /// What the last month brought against the same one a year before, permille,
    /// at most 1000: whether the year before is still a guide.
    pub pace: i64,
    /// Share of the need until the next haul, or the one after a haul that can be
    /// foreseen, that the store and what is expected cover, permille. Written by
    /// the economy.
    pub covered: i64,
}

/// One row per month, for charts, `diff` and the viewer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonthRow {
    /// Tick at which the month ended.
    pub tick: Tick,
    pub residents: i32,
    pub households: i32,
    pub away: i32,
    pub granary_grams: i64,
    pub price: i64,
    pub soil_permille: i32,
    pub rain_um: i64,
    pub hungry: i32,
    // Within this month:
    pub births: i32,
    pub deaths: i32,
    pub starved: i32,
    pub left: i32,
    pub arrived: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct MonthTally {
    births: i32,
    deaths: i32,
    starved: i32,
    left: i32,
    pub(crate) arrived: i32,
    /// Balance of the rain sources when the month began.
    rain_before: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct World {
    pub seed: u64,
    pub homeland: Homeland,
    pub tick: Tick,
    pub land: Land,
    pub weather: WeatherState,
    pub hydrology: HydrologyState,
    pub agriculture: AgricultureState,
    pub livings: LivingsState,
    pub economy: EconomyState,
    pub customs: Customs,
    /// Indexed by `PersonId`; the dead and the departed stay.
    pub people: Vec<Person>,
    /// Indexed by `HouseholdId`.
    pub households: Vec<Household>,
    /// By home plot: who holds it, or held it last.
    pub(crate) holders: BTreeMap<u32, HouseholdId>,
    /// People living in the valley, in id order.
    pub residents: Vec<PersonId>,
    pub food: Book<Food>,
    pub water: Book<Water>,
    pub money: Book<Money>,
    pub census: Census,
    pub commands: Vec<LoggedCommand>,
    pub months: Vec<MonthRow>,
    pub(crate) tally: MonthTally,
    pub events: EventLog,
    pub powers: Powers,
    pub works: Works,
    /// `None` in a world founded without gods, where powers are free.
    pub gods: Option<Gods>,
    /// `None` where the profile of the homeland says all. Not saved: the planet knows.
    #[serde(skip)]
    pub locale: Option<Locale>,
    /// `None` in a world whose people mean nothing to each other.
    pub ties: Option<Ties>,
    /// Whether roads lead to other lands. Then what leavers carry stays with them
    /// until [`crate::realm`] has seen them off in the same tick. Not saved: the
    /// realm knows.
    #[serde(skip)]
    pub(crate) on_a_road: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct StateHash(pub [u8; 32]);

impl std::fmt::Display for StateHash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.iter().take(8).try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl std::fmt::Debug for StateHash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self}")
    }
}

/// Push onto a bounded cause list, dropping the oldest entry when full. Note
/// what matters most last.
pub(crate) fn note_cause(list: &mut Vec<EventId>, cause: EventId) {
    if list.contains(&cause) {
        return;
    }
    if list.len() == MAX_CAUSES {
        list.remove(0);
    }
    list.push(cause);
}

impl World {
    // ---- reading -----------------------------------------------------------

    /// A copy without the log, which is most of a world.
    pub fn without_log(&self) -> World {
        World {
            seed: self.seed,
            homeland: self.homeland,
            tick: self.tick,
            land: self.land,
            weather: self.weather.clone(),
            hydrology: self.hydrology.clone(),
            agriculture: self.agriculture.clone(),
            livings: self.livings.clone(),
            economy: self.economy.clone(),
            customs: self.customs.clone(),
            people: self.people.clone(),
            households: self.households.clone(),
            holders: self.holders.clone(),
            residents: self.residents.clone(),
            food: self.food.clone(),
            water: self.water.clone(),
            money: self.money.clone(),
            census: self.census.clone(),
            commands: self.commands.clone(),
            months: self.months.clone(),
            tally: self.tally,
            events: EventLog::default(),
            powers: self.powers.clone(),
            works: self.works.clone(),
            gods: self.gods.clone(),
            ties: self.ties.clone(),
            on_a_road: self.on_a_road,
            locale: self.locale,
        }
    }

    /// Bring a copy up to date, with at most `most` events of the log at a time, and
    /// say whether it is. The log only grows, so what a copy has of it stays.
    pub fn bring_up_to_date(&self, copy: &mut World, most: usize) -> bool {
        if !copy.events.follow(&self.events, most) {
            return false;
        }
        let events = std::mem::take(&mut copy.events);
        *copy = World {
            events,
            ..self.without_log()
        };
        true
    }

    pub fn person(&self, id: PersonId) -> &Person {
        &self.people[id.index()]
    }

    pub fn household(&self, id: HouseholdId) -> &Household {
        &self.households[id.index()]
    }

    pub fn resident_households(&self) -> impl Iterator<Item = &Household> {
        self.households.iter().filter(|h| h.is_resident())
    }

    /// Grams the valley eats per day when nobody goes short.
    pub fn daily_need(&self) -> i64 {
        self.residents
            .iter()
            .map(|p| daily_need(self.person(*p).age(self.tick)))
            .sum()
    }

    pub fn household_need(&self, id: HouseholdId) -> i64 {
        self.household(id)
            .members
            .iter()
            .map(|p| daily_need(self.person(*p).age(self.tick)))
            .sum()
    }

    pub fn workers(&self, occupation: Occupation) -> usize {
        self.residents
            .iter()
            .filter(|p| self.person(**p).occupation == occupation)
            .count()
    }

    pub fn free_plots(&self) -> usize {
        let held = self.households.iter().filter(|h| h.plot.is_some()).count();
        let ruins = self.works.burnt.iter();
        let ruins = ruins
            .filter(|b| self.households.iter().all(|h| h.plot != Some(b.plot)))
            .count();
        (self.land.home_plots as usize).saturating_sub(held + ruins)
    }

    /// Hectares the village can put under crops today, clearings included.
    pub fn arable_ha(&self) -> f64 {
        f64::from(self.land.arable_ha) * self.works.gains().land as f64 / 1000.0
    }

    /// Whether what version 1.1 brought happens in this world: works, storms that
    /// set fires, and married children who stay when no house is free.
    pub(crate) fn builds(&self) -> bool {
        self.customs.tradition == Tradition::Living && self.tick > self.works.since
    }

    /// What newborns and newcomers are called.
    pub(crate) fn names(&self) -> &'static Names {
        if self.works.since > 0 {
            Names::of_old()
        } else {
            Names::of(self.homeland)
        }
    }

    fn rename(&self, person: &mut Person, sex: Sex, dice: &mut Dice) {
        person.sex = sex;
        let names = match sex {
            Sex::Female => self.names().female,
            Sex::Male => self.names().male,
        };
        person.given = (*dice.pick(names)).to_string();
    }

    /// Make this a world begun in version 1.0, which lived until `tick`. Whoever
    /// is here gets the name that version would have given them.
    pub(crate) fn begun_before_works(&mut self, tick: Tick) {
        self.works.since = tick;
        let people = self.people.iter_mut();
        let families = self.households.iter_mut();
        let called = people
            .flat_map(|p| [&mut p.given, &mut p.surname])
            .chain(families.map(|h| &mut h.surname));
        for name in called {
            let mut lands = Homeland::ALL.into_iter().map(Names::of);
            if let Some(old) = lands.find_map(|n| n.in_other(name, Names::of_old())) {
                *name = old.to_string();
            }
        }
    }

    /// Homes nobody owns, lowest first. Nobody moves into a burnt house.
    pub fn free_plot(&self) -> Option<u32> {
        let empty = |n: &u32| self.households.iter().all(|h| h.plot != Some(*n));
        (0..self.land.home_plots).find(|n| !self.works.is_burnt(*n) && empty(n))
    }

    /// The household that holds this home plot or, if it stands empty, held it
    /// last. `None` if nobody ever lived there.
    pub fn last_holder(&self, plot: u32) -> Option<HouseholdId> {
        self.holders.get(&plot).copied()
    }

    /// Hash of the complete state, history included.
    pub fn hash(&self) -> StateHash {
        let state = (
            (
                self.seed,
                self.homeland,
                self.tick,
                &self.land,
                &self.weather,
                &self.hydrology,
            ),
            (
                &self.agriculture,
                &self.livings,
                (&self.economy, &self.customs),
                &self.people,
                &self.households,
                &self.holders,
            ),
            (
                &self.food,
                &self.water,
                &self.money,
                &self.census,
                &self.tally,
            ),
            // Both logs are append-only, so length and last entry pin them down.
            (self.commands.len(), self.months.len(), self.months.last()),
            (
                self.events.len(),
                self.events.chain(),
                &self.powers,
                &self.works,
            ),
        );
        let mut bytes = postcard::to_stdvec(&state).expect("state serialises");
        // Without gods it is the hash that version 1.1 gave.
        if let Some(gods) = &self.gods {
            bytes = postcard::to_extend(gods, bytes).expect("gods serialise");
        }
        if let Some(locale) = &self.locale {
            bytes = postcard::to_extend(locale, bytes).expect("a locale serialises");
        }
        // A world without them has the hash it had before there were any.
        if let Some(ties) = &self.ties {
            bytes.extend(postcard::to_stdvec(ties).expect("ties serialise"));
        }
        StateHash(*blake3::hash(&bytes).as_bytes())
    }

    /// Violations of law 3 and of the person bookkeeping. Empty when healthy.
    pub fn audit(&self) -> Vec<String> {
        let mut wrong = Vec::new();
        let mut check = |ok: bool, what: String| {
            if !ok {
                wrong.push(what);
            }
        };
        check(
            self.food.error() == 0,
            format!("food off by {} g", self.food.error()),
        );
        check(
            self.water.error() == 0,
            format!("water off by {} um", self.water.error()),
        );
        check(
            self.money.error() == 0,
            format!("money off by {}", self.money.error()),
        );

        let alive = self.people.iter().filter(|p| p.is_alive()).count() as i64;
        let total = alive + self.census.hinterland_pool;
        let expected = self.census.expected_total() + self.crossed();
        check(
            total == expected,
            format!("{total} people, census expects {expected}"),
        );
        let residents: Vec<_> = self
            .people
            .iter()
            .filter(|p| p.is_resident())
            .map(|p| p.id)
            .collect();
        check(
            residents == self.residents,
            "resident list out of step".into(),
        );
        for (i, p) in self.people.iter().enumerate() {
            check(p.id.index() == i, format!("{} stored at {i}", p.id));
            let home = self.household(p.household);
            check(
                home.members.contains(&p.id) == p.is_alive(),
                format!("{} and {} disagree about membership", p.id, home.id),
            );
            if p.is_alive() {
                check(
                    home.is_resident() == p.is_resident(),
                    format!("{} is not where {} is", p.id, home.id),
                );
            }
        }
        if let Some(gods) = &self.gods {
            check(
                gods.faith.keys().eq(&self.residents),
                "the faithful are not those who live here".into(),
            );
            for god in God::ALL {
                let moved = self.events.iter().filter_map(|e| e.kind.favour());
                let logged: i64 = moved.filter(|(of, _)| *of == god).map(|(_, n)| n).sum();
                let of_god = gods.of(god);
                let lent = -of_god.favour.balance(Favour::Elsewhere);
                let (held, error) = (of_god.held() - lent, of_god.favour.error());
                check(
                    held == logged && error == 0,
                    format!("favour of {god} is {held}, the log says {logged}, off by {error}"),
                );
            }
        }
        for ill in &self.powers.ill {
            let here = self.person(ill.person).is_resident();
            check(here, format!("{} is ill and not here", ill.person));
        }
        for h in &self.households {
            check(h.members.is_sorted(), format!("{} members unsorted", h.id));
            let gone = matches!(h.status, HouseholdStatus::Dissolved { .. });
            check(
                gone == h.members.is_empty(),
                format!("{} status {:?}", h.id, h.status),
            );
            if gone {
                let left =
                    self.food.balance(Food::Pantry(h.id)) + self.money.balance(Money::Purse(h.id));
                check(left == 0, format!("dissolved {} still owns {left}", h.id));
            }
        }
        wrong
    }

    // ---- for systems -------------------------------------------------------

    /// The homeland's, as it is in this place.
    pub fn climate(&self) -> Climate {
        let usual = self.homeland.profile().climate;
        self.locale.map_or(usual, |l| l.climate(&usual))
    }

    /// By what the dice of the weather are thrown.
    pub(crate) fn sky(&self) -> u64 {
        self.locale.map_or(self.seed, |l| l.sky)
    }

    /// Factor on what a hectare bears.
    pub(crate) fn fertility(&self) -> f64 {
        self.locale.map_or(1.0, |l| l.soil)
    }

    pub(crate) fn dice(&self, stream: &str) -> Dice {
        Dice::new(self.seed, stream, self.tick)
    }

    /// Log an event about the valley as a whole.
    pub(crate) fn emit(&mut self, kind: EventKind, causes: &[EventId]) -> EventId {
        self.events.push(self.tick, kind, causes, &[], None, false)
    }

    /// Log an event about one person.
    pub(crate) fn emit_person(
        &mut self,
        kind: EventKind,
        causes: &[EventId],
        person: PersonId,
    ) -> EventId {
        let home = self.person(person).household;
        let approximate = !self.person(person).is_resident();
        self.events
            .push(self.tick, kind, causes, &[person], Some(home), approximate)
    }

    /// Log an event about a household and everybody in it.
    pub(crate) fn emit_household(
        &mut self,
        kind: EventKind,
        causes: &[EventId],
        household: HouseholdId,
    ) -> EventId {
        let members = self.household(household).members.clone();
        self.events
            .push(self.tick, kind, causes, &members, Some(household), false)
    }

    /// A child is born into its mother's household.
    pub(crate) fn birth(
        &mut self,
        mother: PersonId,
        father: Option<PersonId>,
        causes: &[EventId],
        dice: &mut Dice,
    ) -> PersonId {
        let home = self.person(mother).household;
        let surname = self.household(home).surname.clone();
        let mut child = self.draft_person(self.tick, surname, home, dice);
        child.mother = Some(mother);
        child.father = father;
        let id = child.id;
        self.enrol(child);
        let event = self.emit_person(EventKind::Born, causes, id);
        self.people[id.index()].origin = event;
        self.raise_in_faith(id, event);
        self.note_mouths_come(1, event);
        self.census.births += 1;
        self.tally.births += 1;
        id
    }

    /// Someone dies, in the valley or away. An emptied household dissolves and
    /// its goods go to the common store.
    pub(crate) fn death(
        &mut self,
        person: PersonId,
        reason: DeathReason,
        causes: &[EventId],
    ) -> EventId {
        assert!(self.person(person).is_alive(), "{person} died twice");
        let age = self.person(person).age(self.tick);
        let event = self.emit_person(EventKind::Died { reason, age }, causes, person);
        self.note_lost_labour(person, event);
        if self.person(person).is_resident() {
            self.note_mouths_gone(1, event);
            self.tally.deaths += 1;
            if matches!(reason, DeathReason::Starvation | DeathReason::Weakness) {
                self.tally.starved += 1;
            }
        }
        if let Some(partner) = self.person(person).partner {
            self.people[partner.index()].partner = None;
        }
        self.people[person.index()].status = Status::Dead { at: self.tick };
        self.people[person.index()].hungry = None;
        self.people[person.index()].weak = None;
        self.powers.ill.retain(|i| i.person != person);
        self.part_with(person, event);
        self.residents.retain(|p| *p != person);
        self.census.deaths += 1;
        self.leave_house(person);
        event
    }

    /// Who moves out with this person: their own children, then themselves.
    pub(crate) fn movers(&self, p: PersonId) -> Vec<PersonId> {
        let parent = |q: &Person| q.mother == Some(p) || q.father == Some(p);
        let members = self.household(self.person(p).household).members.iter();
        members
            .copied()
            .filter(|m| *m != p)
            .filter(|m| self.person(*m).occupation == Occupation::Child && parent(self.person(*m)))
            .chain([p])
            .collect()
    }

    /// Two people marry and found a household on a free plot, or move in under
    /// the `roof` of one of them. Whoever moves brings an equal share of what
    /// their old household owned. Children of either stay with the parent who
    /// moves. Returns `None` if they need a plot and none is free.
    pub(crate) fn marry(
        &mut self,
        a: PersonId,
        b: PersonId,
        roof: Option<HouseholdId>,
        causes: &[EventId],
    ) -> Option<HouseholdId> {
        let plot = self.free_plot();
        if roof.is_none() && plot.is_none() {
            return None;
        }
        let event = self.events.push(
            self.tick,
            EventKind::Married,
            causes,
            &[a.min(b), a.max(b)],
            None,
            false,
        );
        let home = roof.unwrap_or_else(|| {
            let surname = self.person(a).surname.clone();
            self.found_household(surname, plot, event)
        });
        for p in [a, b] {
            if self.person(p).household == home {
                continue;
            }
            for m in self.movers(p) {
                self.move_house(m, home);
            }
        }
        for (p, q) in [(a, b), (b, a)] {
            self.people[p.index()].partner = Some(q);
            self.people[p.index()].married = Some(event);
        }
        Some(home)
    }

    /// People from one household leave the valley together. If some stay behind,
    /// the leavers become a household of their own. Food they carry leaves the
    /// valley; money stays in their purse. Nobody loses their id.
    pub(crate) fn depart(
        &mut self,
        leavers: &[PersonId],
        reason: LeaveReason,
        causes: &[EventId],
    ) -> EventId {
        let from = self.person(leavers[0]).household;
        assert!(self.household(from).is_resident(), "{from} is already away");
        let everyone = self.household(from).members.len() == leavers.len();
        let home = if everyone {
            from
        } else {
            let surname = self.person(leavers[0]).surname.clone();
            let founded = causes[0];
            let home = self.found_household(surname, None, founded);
            for p in leavers {
                self.move_house(*p, home);
            }
            home
        };
        let event = self.emit_household(EventKind::Left { reason }, causes, home);
        if !self.on_a_road {
            self.go_beyond(home, event);
        }
        let members = self.household(home).members.clone();
        self.note_mouths_gone(members.len(), event);
        for p in &members {
            self.note_lost_labour(*p, event);
            let tick = self.tick;
            let person = &mut self.people[p.index()];
            person.status = Status::Away { since: tick };
            // Conditions beyond the valley are not simulated.
            person.hungry = None;
            person.weak = None;
        }
        self.residents.retain(|p| !members.contains(p));
        let tick = self.tick;
        let household = &mut self.households[home.index()];
        household.status = HouseholdStatus::Away { since: tick };
        household.plot = None;
        household.short = None;
        household.short_days = 0;
        household.workless = None;
        household.idle_days = 0;
        self.tally.left += members.len() as i32;
        event
    }

    /// A household that left comes home, same ids, same history. `false` if
    /// there is no room.
    pub(crate) fn come_back(
        &mut self,
        home: HouseholdId,
        reason: ArriveReason,
        causes: &[EventId],
    ) -> bool {
        let Some(plot) = self.free_plot() else {
            return false;
        };
        assert!(matches!(
            self.household(home).status,
            HouseholdStatus::Away { .. }
        ));
        self.take_plot(home, plot);
        self.settle(home, EventKind::Returned { reason }, causes);
        true
    }

    /// Strangers from the hinterland settle: a couple, or one adult, with
    /// `children`. They are drawn from the nameless pool and named here.
    /// `None` if there is no room.
    pub(crate) fn newcomers(
        &mut self,
        couple: bool,
        children: usize,
        reason: ArriveReason,
        causes: &[EventId],
        dice: &mut Dice,
    ) -> Option<HouseholdId> {
        let plot = self.free_plot()?;
        let size = 1 + usize::from(couple) + children;
        if self.census.hinterland_pool < size as i64 {
            return None;
        }
        let surname = (*dice.pick(self.names().surnames)).to_string();
        let home = self.found_household(surname, Some(plot), causes[0]);
        self.draft_family(home, couple, children, (20.0, 34.0), dice);
        self.census.hinterland_pool -= size as i64;
        let purse = 5_000 * size as i64;
        self.money
            .transfer(Money::Hinterland, Money::Purse(home), purse);
        let event = self.settle(home, EventKind::Arrived { reason }, causes);
        for p in self.household(home).members.clone() {
            self.people[p.index()].origin = event;
        }
        Some(home)
    }

    /// A household in the valley takes in people from another, such as orphans.
    pub(crate) fn take_in(
        &mut self,
        people: &[PersonId],
        to: HouseholdId,
        causes: &[EventId],
    ) -> EventId {
        for p in people {
            assert_ne!(self.person(*p).household, to, "{p} already lives there");
            self.move_house(*p, to);
        }
        self.events.push(
            self.tick,
            EventKind::TakenIn,
            causes,
            people,
            Some(to),
            false,
        )
    }

    /// Let time pass. See [`crate::Sim::advance`].
    pub(crate) fn advance(&mut self, ticks: Tick) {
        let end = self.tick + ticks.max(0);
        while self.tick < end {
            // HOUR divides every period, so nothing can be due in between.
            self.tick = next_due(self.tick, HOUR).min(end);
            for system in systems::ORDER {
                if is_due(self.tick, system.period) {
                    (system.run)(self);
                }
            }
            if is_due(self.tick, MONTH) {
                self.close_month();
            }
        }
    }

    // ---- private plumbing --------------------------------------------------

    fn settle(&mut self, home: HouseholdId, kind: EventKind, causes: &[EventId]) -> EventId {
        let members = self.household(home).members.clone();
        for p in &members {
            let person = &mut self.people[p.index()];
            person.status = Status::Resident;
            person.hunger = 0;
            person.health = person.health.max(MAX * 3 / 4);
            person.place = Place::Home;
            person.activity = Activity::Resting;
        }
        // Newcomers are enrolled as residents already; people coming back are not.
        let missing: Vec<_> = members
            .iter()
            .filter(|m| !self.residents.contains(m))
            .copied()
            .collect();
        self.residents.extend(missing);
        self.residents.sort_unstable();
        self.households[home.index()].status = HouseholdStatus::Resident;
        let event = self.emit_household(kind, causes, home);
        self.greet_in_faith(home, event);
        self.note_mouths_come(members.len(), event);
        // Enough for the road and the first days.
        let food = 7 * self.household_need(home);
        self.food
            .transfer(Food::CarriedIn, Food::Pantry(home), food);
        self.tally.arrived += members.len() as i32;
        event
    }

    fn note_lost_labour(&mut self, person: PersonId, event: EventId) {
        let p = self.person(person);
        if p.is_resident() && p.occupation.feeds() {
            note_cause(&mut self.agriculture.labour_lost, event);
        }
    }

    /// The economy forgets them again after a while.
    fn note_mouths_gone(&mut self, heads: usize, event: EventId) {
        let gone = self.recent(heads, event);
        self.economy.mouths_gone.push(gone);
    }

    pub(crate) fn note_mouths_come(&mut self, heads: usize, event: EventId) {
        let come = self.recent(heads, event);
        self.economy.mouths_come.push(come);
    }

    fn recent(&self, heads: usize, event: EventId) -> Recent {
        Recent {
            tick: self.tick,
            amount: heads as i64,
            event,
        }
    }

    pub(crate) fn found_household(
        &mut self,
        surname: String,
        plot: Option<u32>,
        founded: EventId,
    ) -> HouseholdId {
        let id = HouseholdId(self.households.len() as u32);
        self.households.push(Household {
            id,
            surname,
            members: Vec::new(),
            status: HouseholdStatus::Resident,
            plot: None,
            founded,
            farm_minutes: 0,
            craft_minutes: 0,
            short_days: 0,
            short: None,
            income: 0,
            idle_days: 0,
            workless: None,
        });
        if let Some(plot) = plot {
            self.take_plot(id, plot);
        }
        id
    }

    /// The only way to get a plot, so that `holders` misses nobody.
    pub(crate) fn take_plot(&mut self, home: HouseholdId, plot: u32) {
        self.households[home.index()].plot = Some(plot);
        self.holders.insert(plot, home);
    }

    fn move_house(&mut self, person: PersonId, to: HouseholdId) {
        let from = self.person(person).household;
        let heads = self.household(from).members.len() as i64;
        let food = self.food.balance(Food::Pantry(from)) / heads;
        self.food
            .transfer(Food::Pantry(from), Food::Pantry(to), food);
        let money = self.money.balance(Money::Purse(from)) / heads;
        self.money
            .transfer(Money::Purse(from), Money::Purse(to), money);
        let members = &mut self.households[to.index()].members;
        members.push(person);
        members.sort_unstable();
        self.leave_house(person);
        self.people[person.index()].household = to;
    }

    fn leave_house(&mut self, person: PersonId) {
        let from = self.person(person).household;
        let tick = self.tick;
        let house = &mut self.households[from.index()];
        house.members.retain(|m| *m != person);
        if house.members.is_empty() {
            // An estate goes to the commons of wherever the household lived.
            let heir = if house.is_resident() {
                Money::Treasury
            } else {
                Money::Hinterland
            };
            house.status = HouseholdStatus::Dissolved { at: tick };
            house.plot = None;
            house.short = None;
            house.workless = None;
            self.food
                .transfer(Food::Pantry(from), Food::Granary, i64::MAX);
            self.money.transfer(Money::Purse(from), heir, i64::MAX);
        }
    }

    fn draft_person(
        &self,
        born: Tick,
        surname: String,
        household: HouseholdId,
        dice: &mut Dice,
    ) -> Person {
        let sex = if dice.chance(0.5) {
            Sex::Female
        } else {
            Sex::Male
        };
        let mut person = Person {
            id: PersonId(self.people.len() as u32),
            given: String::new(),
            surname,
            sex,
            born,
            mother: None,
            father: None,
            partner: None,
            household,
            occupation: Occupation::Child,
            status: Status::Resident,
            hunger: 0,
            health: MAX * 9 / 10,
            place: Place::Home,
            activity: Activity::Sleeping,
            origin: EventId(0),
            married: None,
            hungry: None,
            weak: None,
        };
        self.rename(&mut person, sex, dice);
        person
    }

    /// Add to the person list and household. Ids are handed out in order.
    pub(crate) fn enrol(&mut self, person: Person) {
        assert_eq!(person.id.index(), self.people.len());
        self.households[person.household.index()]
            .members
            .push(person.id);
        self.residents.push(person.id);
        self.people.push(person);
    }

    fn draft_family(
        &mut self,
        home: HouseholdId,
        couple: bool,
        children: usize,
        ages: (f64, f64),
        dice: &mut Dice,
    ) {
        let surname = self.household(home).surname.clone();
        let years = |y: f64| (y * YEAR as f64) as Tick;
        let age = dice.range(ages.0, ages.1);
        let mut parents = Vec::new();
        for n in 0..1 + usize::from(couple) {
            let own_age = age + if n == 0 { 0.0 } else { dice.range(-3.0, 3.0) };
            let mut p = self.draft_person(self.tick - years(own_age), surname.clone(), home, dice);
            if couple {
                self.rename(&mut p, if n == 0 { Sex::Female } else { Sex::Male }, dice);
            }
            p.occupation = if own_age >= 60.0 {
                Occupation::Elder
            } else {
                self.homeland.profile().trades.nth(dice.below(10))
            };
            parents.push(p.id);
            self.enrol(p);
        }
        if let [a, b] = parents[..] {
            self.people[a.index()].partner = Some(b);
            self.people[b.index()].partner = Some(a);
        }
        let oldest = (age - 19.0).clamp(0.2, 13.5);
        for _ in 0..children {
            let born = self.tick - years(dice.range(0.0, oldest));
            let mut child = self.draft_person(born, surname.clone(), home, dice);
            for p in &parents {
                match self.person(*p).sex {
                    Sex::Female => child.mother = Some(*p),
                    Sex::Male => child.father = Some(*p),
                }
            }
            self.enrol(child);
        }
        if self.ties.is_some() || self.locale.is_some() {
            self.wed_grown(home);
        }
    }

    /// Whoever comes married came to it grown: nobody is younger than 19, nor was at
    /// the birth of a child. Worlds without ties keep whom they drew, but for the villages
    /// of a planet: they are kept for comparison with older versions only, and the game
    /// founds none.
    pub(crate) fn wed_grown(&mut self, home: HouseholdId) {
        const GROWN: Tick = WED_FROM as Tick * YEAR;
        let members = self.household(home).members.clone();
        let of_couple = |p: &PersonId| self.person(*p).partner.is_some();
        let (couple, others): (Vec<PersonId>, Vec<PersonId>) =
            members.into_iter().partition(of_couple);
        for p in &couple {
            let born = &mut self.people[p.index()].born;
            *born = (*born).min(self.tick - GROWN);
        }
        for p in others {
            // Not everybody else in the house is a child of the two.
            let Person { mother, father, .. } = self.person(p);
            let parents = couple
                .iter()
                .filter(|c| [*mother, *father].contains(&Some(**c)));
            let youngest = parents.map(|c| self.person(*c).born).max();
            let born = &mut self.people[p.index()].born;
            *born = youngest.map_or(*born, |y| (*born).max(y + GROWN));
        }
    }

    /// Close the month: one summary row.
    fn close_month(&mut self) {
        let rained = self.water.volume(Water::Sky) + self.water.volume(Water::Summoned);
        let t = self.tally;
        self.months.push(MonthRow {
            tick: self.tick,
            residents: self.residents.len() as i32,
            households: self.resident_households().count() as i32,
            away: self
                .people
                .iter()
                .filter(|p| matches!(p.status, Status::Away { .. }))
                .count() as i32,
            granary_grams: self.food.balance(Food::Granary),
            price: self.economy.price,
            soil_permille: self.hydrology.soil_permille,
            rain_um: rained - t.rain_before,
            hungry: self
                .residents
                .iter()
                .filter(|p| self.person(**p).hungry.is_some())
                .count() as i32,
            births: t.births,
            deaths: t.deaths,
            starved: t.starved,
            left: t.left,
            arrived: t.arrived,
        });
        self.begin_month();
    }

    pub(crate) fn begin_month(&mut self) {
        self.tally = MonthTally {
            rain_before: self.water.volume(Water::Sky) + self.water.volume(Water::Summoned),
            ..MonthTally::default()
        };
    }

    /// The land as its founders find it at the turn of a year, `now`, before any of
    /// them is entered.
    pub(crate) fn untouched(
        seed: u64,
        (homeland, land): (Homeland, Land),
        locale: Option<Locale>,
        tradition: Tradition,
        now: Tick,
    ) -> Self {
        let profile = homeland.profile();
        let waters = &profile.waters;
        let founding = EventId(0);
        let mut events = EventLog::default();
        events.push(now, EventKind::Founding, &[], &[], None, false);
        // The weather the founders found was not of their making: a root.
        let regime = Regime::Normal;
        let weather = events.push(
            now,
            EventKind::WeatherTurned { regime },
            &[],
            &[],
            None,
            false,
        );
        let start = WaterMark {
            tick: now,
            soil_permille: waters.soil_permille as i32,
            river_level_mm: 800,
            rained_um: 0,
        };
        let swing = Swing {
            rising: false,
            from: start,
            furthest: start,
        };
        let land = locale.map_or(land, |l| l.land(land));
        let climate = locale.map_or(profile.climate, |l| l.climate(&profile.climate));
        let mut world = Self {
            seed,
            homeland,
            tick: now,
            land,
            weather: WeatherState {
                regime,
                regime_event: weather,
                temperature_c: 0.0,
                rain_um_h: 0,
                rain_today_um: 0,
                cloud: 0.3,
                heavy_rain: None,
                held_until: None,
                held: Vec::new(),
                rain_commands: Vec::new(),
                mean_c: climate.mean_c - climate.year_swing_c,
                winter_event: None,
                last_cold: None,
            },
            hydrology: HydrologyState {
                soil_permille: start.soil_permille,
                soil_band: soil_band(start.soil_permille, SoilBand::Good),
                soil_event: founding,
                soil_trouble: None,
                river_level_mm: start.river_level_mm,
                river_band: RiverBand::Normal,
                river_event: founding,
                yesterday: start,
                soil_swing: swing,
                river_swing: swing,
                stays: vec![RegimeStay {
                    event: weather,
                    since: start,
                }],
            },
            agriculture: AgricultureState {
                stage: FieldStage::Fallow,
                sown_ha: 0.0,
                growth: 0.0,
                standing_grams: 0,
                harvested_grams: 0,
                labour_minutes: 0,
                labour_wanted: 0,
                season_causes: Vec::new(),
                season_weather: Vec::new(),
                labour_lost: Vec::new(),
                last_sowing: None,
                last_harvest: None,
                last_harvest_grams: 0,
            },
            livings: LivingsState::founded(profile, &land, locale.as_ref()),
            economy: EconomyState {
                price: BASE_PRICE,
                price_logged: BASE_PRICE,
                price_event: founding,
                dear_event: None,
                days_of_food: 0,
                store_band: StoreBand::Ample,
                store_event: founding,
                gifts: Vec::new(),
                mouths_gone: Vec::new(),
                mouths_come: Vec::new(),
            },
            customs: Customs::founded(tradition, founding),
            people: Vec::new(),
            households: Vec::new(),
            residents: Vec::new(),
            food: Book::default(),
            water: Book::default(),
            money: Book::default(),
            census: Census::default(),
            commands: Vec::new(),
            months: Vec::new(),
            tally: MonthTally::default(),
            holders: BTreeMap::new(),
            events,
            powers: Powers::default(),
            works: Works::default(),
            gods: None,
            ties: None,
            on_a_road: false,
            locale,
        };
        for (bucket, um) in [
            (Water::Soil, SOIL_CAPACITY_UM * waters.soil_permille / 1000),
            (Water::Groundwater, waters.groundwater_um),
            (Water::River, waters.river_um),
        ] {
            world.water.transfer(Water::Founding, bucket, um);
        }
        world
    }

    /// The founding: tick 0, some 50 households, 200 people, a stocked granary.
    pub(crate) fn found(seed: u64, valley: &Valley, tradition: Tradition) -> Self {
        Self::found_at(seed, valley, None, tradition)
    }

    /// The same where a planet says what the place is like.
    pub(crate) fn found_at(
        seed: u64,
        valley: &Valley,
        locale: Option<Locale>,
        tradition: Tradition,
    ) -> Self {
        let profile = valley.homeland.profile();
        let founding = EventId(0);
        let mut world =
            Self::untouched(seed, (valley.homeland, valley.land()), locale, tradition, 0);
        let mut dice = world.dice("founding");
        for n in 0..profile.founding.households {
            let surnames = world.names().surnames;
            let surname = surnames[n % surnames.len()].to_string();
            let home = world.found_household(surname, Some(n as u32), founding);
            // Mostly young families, some elders.
            let old = dice.chance(0.16);
            let ages = if old { (52.0, 68.0) } else { (21.0, 44.0) };
            let (fewest, counts) = profile.founding.children;
            let children = if old { 0 } else { fewest + dice.below(counts) };
            let couple = dice.chance(0.94);
            world.draft_family(home, couple, children, ages, &mut dice);
            let size = world.household(home).members.len() as i64;
            world
                .money
                .transfer(Money::Founding, Money::Purse(home), 10_000 * size);
            let week = 7 * world.household_need(home);
            world
                .food
                .transfer(Food::Founding, Food::Pantry(home), week);
        }
        world
            .money
            .transfer(Money::Founding, Money::Treasury, profile.founding.treasury);
        // Founded in midwinter: enough until the first harvest, and some spare.
        let grain = world.daily_need() * profile.founding.grain_months * MONTH / DAY;
        world.food.transfer(Food::Founding, Food::Granary, grain);
        world.census.founders = world.people.len() as i64;
        world.census.hinterland_founders = HINTERLAND_POOL;
        world.census.hinterland_pool = HINTERLAND_POOL;
        world
    }
}

impl LivingsState {
    /// Untouched stocks, with the feed of a good summer.
    fn founded(profile: &Profile, land: &Land, locale: Option<&Locale>) -> Self {
        let stocks = profile.livings.iter().map(|living| {
            let (grams, feed) = match &living.way {
                Way::Breeds(b) => (
                    FOUNDING_STOCK * full_stock(living, land, locale),
                    b.feed_max * 0.7,
                ),
                Way::Ripens { .. } => (0.0, 0.0),
            };
            StockState {
                grams,
                feed,
                growth: 0.0,
                taken: 0,
                thinned: (0.0, 0.0),
                troubles: Vec::new(),
                weather: Vec::new(),
                scarce: None,
                last_won: None,
            }
        });
        Self {
            stocks: stocks.collect(),
            minutes: [0; 4],
            hauls: Vec::new(),
            by_month: [0; 12],
            this_month: 0,
            pace: 1000,
            covered: 1000,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Command;
    use crate::sim::Sim;

    #[test]
    fn who_comes_married_came_to_it_grown() {
        let mut world = Sim::new(1).world().clone();
        let child = world.people.iter().find(|p| {
            let parents = [p.mother, p.father].into_iter().flatten();
            parents.count() == 2
        });
        let child = child.expect("a family").clone();
        let (home, wife) = (child.household, child.mother.expect("both"));
        let husband = child.father.expect("both");
        // An old lodger under their roof is no child of theirs.
        let mut lodger = world.residents.iter().copied();
        let lodger = lodger.rfind(|p| world.person(*p).household != home);
        let lodger = lodger.expect("a neighbour");
        world.households[home.index()].members.push(lodger);
        for (p, age) in [(wife, 20), (husband, 17), (child.id, 2), (lodger, 57)] {
            world.people[p.index()].born = -age * YEAR;
        }
        world.wed_grown(home);
        let ages = [wife, husband, child.id, lodger].map(|p| world.person(p).age(0));
        assert_eq!(ages, [20, 19, 0, 57]);
    }

    #[test]
    fn a_copy_follows_the_world_piece_by_piece() {
        let mut sim = crate::Sim::new(1).with_ties(crate::Bonds::On);
        let mut copy = sim.world().without_log();
        assert!(copy.events.is_empty());
        for _ in 0..2 {
            sim.advance_years(1);
            let all = sim.world().events.len() - copy.events.len();
            let pieces = (1..).take_while(|_| !sim.world().bring_up_to_date(&mut copy, 50));
            assert_eq!(pieces.count(), all.div_ceil(50) - 1);
            assert_eq!((&copy, copy.hash()), (sim.world(), sim.world().hash()));
        }
        // A copy of another world is none of this one.
        let mut other = crate::Sim::new(2);
        other.advance_years(1);
        while !other.world().bring_up_to_date(&mut copy, 1_000) {}
        assert_eq!(&copy, other.world());
    }

    #[test]
    fn the_last_holder_of_every_plot_is_remembered() {
        let mut sim = Sim::new(1);
        let mut seen: BTreeMap<u32, HouseholdId> = BTreeMap::new();
        let (mut emptied, mut changed_hands) = (false, false);
        for day in 0..30 * 360 {
            // A famine empties houses, better years fill them again.
            if day == 5 * 360 {
                sim.apply(Command::Drought { years: 2 });
            }
            sim.advance(DAY);
            let w = sim.world();
            let mut held = 0;
            for h in &w.households {
                if let Some(plot) = h.plot {
                    held += 1;
                    let before = seen.insert(plot, h.id);
                    changed_hands |= before.is_some_and(|b| b != h.id);
                }
            }
            emptied |= held < seen.len();
            for plot in 0..w.land.home_plots {
                let (known, expected) = (w.last_holder(plot), seen.get(&plot).copied());
                assert_eq!(known, expected, "plot {plot} on day {day}");
            }
        }
        let w = sim.world();
        let returned = |e: &crate::events::Event| matches!(e.kind, EventKind::Returned { .. });
        assert!(emptied && changed_hands && w.events.iter().any(returned));
        assert_eq!(w.last_holder(w.land.home_plots), None);
    }
}
