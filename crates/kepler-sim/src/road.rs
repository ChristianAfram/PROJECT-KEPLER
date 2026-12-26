//! The road between the lands: how long the ways are, what is under way, and
//! what one land does when something leaves it or reaches it.
//!
//! What has left one land and not reached the other is a [`Journey`]. Its food
//! and money are in the road's own ledgers, its people in the journey itself. A
//! land's books know the road as an outside party (`Food::Road`, `Money::Road`),
//! so what all lands together gave to it is what the road holds or its
//! travellers ate. [`crate::realm`] decides who goes where, and when.
//!
//! `approximate`: a caravan's drivers are paid, but stay in the census of their
//! land and do its work; a way is a number of days and not a line on a map.

use serde::{Deserialize, Serialize};

use crate::clock::{DAY, Date, MONTH, Season, Tick};
use crate::coarse::log::Told;
use crate::commands::Recent;
use crate::customs::{Custom, CustomKind};
use crate::events::EventKind;
use crate::homeland::Homeland;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::ledger::{Book, Food, Money, RoadFood, RoadMoney};
use crate::people::{HouseholdStatus, Occupation, Person, Status};
use crate::systems::economy;
use crate::world::{Regime, StoreBand, World};

/// Whether people, food and money can go from land to land.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Roads {
    #[default]
    Open,
    Closed,
}

impl std::fmt::Display for Roads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Open => "open",
            Self::Closed => "closed",
        })
    }
}

impl std::str::FromStr for Roads {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "open" => Ok(Self::Open),
            "closed" => Ok(Self::Closed),
            _ => Err("expected open or closed".into()),
        }
    }
}

// ---- the ways --------------------------------------------------------------

/// Days from land to land in good weather, in the order of `Homeland::ALL`.
const WAYS: [[i64; 4]; 4] = [
    [0, 12, 7, 14],
    [12, 0, 16, 24],
    [7, 16, 0, 9],
    [14, 24, 9, 0],
];

/// Days of the way in good weather.
pub fn way(from: Homeland, to: Homeland) -> i64 {
    WAYS[from as usize][to as usize]
}

/// Days of the way at worst.
pub fn longest_way(from: Homeland, to: Homeland) -> i64 {
    way(from, to) * 3 / 2
}

/// Days the way takes for who sets out now: half as long again if snow lies or
/// sand blows at either end.
pub(crate) fn days_now(from: &World, to: &World) -> i64 {
    if hard_going(from) || hard_going(to) {
        longest_way(from.homeland, to.homeland)
    } else {
        way(from.homeland, to.homeland)
    }
}

fn hard_going(world: &World) -> bool {
    let snow = world.weather.mean_c < 0.0;
    let bare = world.homeland.profile().terrain.green_half.is_some();
    let dry = matches!(world.weather.regime, Regime::Drought | Regime::Dry);
    snow || bare && dry && Date::at(world.tick).season() == Season::Summer
}

// ---- what is under way -----------------------------------------------------

/// Who somebody is for life: the land in whose register they were first
/// entered, by birth, founding or coming from beyond the map, and their number
/// there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Identity {
    pub land: Homeland,
    pub id: PersonId,
}

impl std::fmt::Display for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.land, self.id)
    }
}

/// Someone on the road. The ids inside `person` are those of the land they left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Traveller {
    pub who: Identity,
    pub person: Person,
    pub mother: Option<Identity>,
    pub father: Option<Identity>,
    pub partner: Option<Identity>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Family {
    pub surname: String,
    pub people: Vec<Traveller>,
    /// The customs of the land they left, as they were then.
    pub customs: [Custom; 6],
    /// What drew them, in the log of the land they set out for.
    pub drawn_by: Option<EventId>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Load {
    /// Food to sell at `ask` pence per kilogram.
    Caravan {
        ask: i64,
    },
    /// The same caravan on its way back, with the money and what nobody bought.
    CaravanHome,
    Family(Family),
    /// A family that was turned away, on its way back.
    FamilyHome(Family),
}

/// Whatever left one land and has not reached the other.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Journey {
    /// Never used again.
    pub id: u32,
    pub from: Homeland,
    pub to: Homeland,
    pub set_out: Tick,
    pub arrives: Tick,
    /// The event of its setting out, in the log of `from`.
    pub event: EventId,
    /// Grams and pence it carries. The road's ledgers hold the sums.
    pub food: i64,
    pub money: i64,
    pub load: Load,
}

impl Journey {
    pub fn family(&self) -> Option<&Family> {
        match &self.load {
            Load::Family(f) | Load::FamilyHome(f) => Some(f),
            Load::Caravan { .. } | Load::CaravanHome => None,
        }
    }

    pub fn people(&self) -> &[Traveller] {
        self.family().map_or(&[], |f| &f.people)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Road {
    pub roads: Roads,
    /// Oldest first.
    pub under_way: Vec<Journey>,
    pub food: Book<RoadFood>,
    pub money: Book<RoadMoney>,
    /// Journeys ever begun.
    pub(crate) begun: u32,
}

impl Road {
    pub fn people(&self) -> impl Iterator<Item = &Traveller> {
        self.under_way.iter().flat_map(Journey::people)
    }

    /// Put something on the road that a land has just given to it.
    pub(crate) fn begin(&mut self, mut journey: Journey) -> u32 {
        journey.id = self.begun;
        self.begun += 1;
        self.food
            .transfer(RoadFood::Lands, RoadFood::Carried, journey.food);
        self.money
            .transfer(RoadMoney::Lands, RoadMoney::Carried, journey.money);
        self.under_way.push(journey);
        self.begun - 1
    }

    /// Take a journey that is over off the road, for a land to receive.
    pub(crate) fn finish(&mut self, now: Tick) -> Option<Journey> {
        let over = self.under_way.iter().position(|j| j.arrives <= now)?;
        let journey = self.under_way.remove(over);
        self.food
            .transfer(RoadFood::Carried, RoadFood::Lands, journey.food);
        self.money
            .transfer(RoadMoney::Carried, RoadMoney::Lands, journey.money);
        Some(journey)
    }

    /// Violations of law 3 on the road itself.
    pub(crate) fn audit(&self, now: Tick) -> Vec<String> {
        let mut wrong = Vec::new();
        let carried = |f: fn(&Journey) -> i64| self.under_way.iter().map(f).sum::<i64>();
        for (what, held, listed) in [
            ("food", self.food.in_stock(), carried(|j| j.food)),
            ("money", self.money.in_stock(), carried(|j| j.money)),
        ] {
            if held != listed {
                wrong.push(format!("the road holds {held} {what}, journeys {listed}"));
            }
        }
        if self.food.error() != 0 || self.money.error() != 0 {
            wrong.push("the books of the road do not balance".into());
        }
        for j in &self.under_way {
            if j.arrives <= now || j.arrives - j.set_out > longest_way(j.from, j.to) * DAY {
                wrong.push(format!("journey {} is overdue", j.id));
            }
        }
        wrong
    }
}

// ---- trade: what one land does ---------------------------------------------

/// Most food in one caravan, and least worth a journey, grams.
const LOAD_G: i64 = 2_000_000;
const LEAST_LOAD_G: i64 = 500_000;
/// What a caravan costs its village, there and back, pence per tonne and day.
const PENCE_PER_TONNE_DAY: i64 = 800;
/// Households that share the drivers' wages of one caravan.
pub(crate) const DRIVERS: usize = 4;
/// Most of its treasury that a village spends on food in a month, percent. More
/// would leave too little for wages, and those without starve first.
const PURSE_PERCENT: i64 = 15;

/// A caravan worth sending.
pub(crate) struct Offer {
    pub grams: i64,
    pub ask: i64,
    /// Pence per kilogram left after food and way, for both sides together.
    pub gain: i64,
    /// Why food is dear there, in the log of the land that buys.
    pub called_by: EventId,
}

/// What `from` would send to `to` now, where `coming` grams are on their way.
/// The buyer pays the seller's price and the way, and they halve the gain, but
/// nobody asks more than the traders from beyond the map do.
pub(crate) fn offer(from: &World, to: &World, coming: i64) -> Option<Offer> {
    let price = from.economy.price;
    let cost = days_now(from, to) * PENCE_PER_TONNE_DAY / 1000;
    let gain = to.economy.price - price - cost;
    if gain <= 0 {
        return None;
    }
    let surplus = economy::surplus(from);
    if surplus < LEAST_LOAD_G {
        return None;
    }
    let beyond = to.homeland.profile().caravans.as_ref();
    let ask = (price + cost + gain / 2).min(beyond.map_or(i64::MAX, |c| c.price));
    if ask < price + cost {
        return None;
    }
    let grams = LOAD_G.min(surplus).min(wanted(to, ask) - coming);
    (grams >= LEAST_LOAD_G).then(|| Offer {
        grams,
        ask,
        gain,
        called_by: to.economy.dear_event.unwrap_or_else(|| need_event(to)),
    })
}

/// Grams a village lacks and can pay for.
fn wanted(world: &World, ask: i64) -> i64 {
    let of_month = world.events.iter().rev();
    let of_month = of_month.take_while(|e| world.tick - e.tick < MONTH);
    let spent: i64 = of_month
        .map(|e| match e.kind {
            EventKind::CaravanSold { pence, .. } | EventKind::CaravanCame { pence, .. } => pence,
            _ => 0,
        })
        .sum();
    let had = world.money.balance(Money::Treasury) + spent;
    let purse = (had * PURSE_PERCENT / 100 - spent).max(0);
    economy::wanted(world).min(purse * 1000 / ask)
}

/// Why a village buys: its open low or empty store or, if that is well, the haul
/// that does not suffice alone.
pub(crate) fn need_event(world: &World) -> EventId {
    match world.economy.store_band {
        StoreBand::Ample => economy::main_haul(world),
        _ => world.economy.store_event,
    }
}

impl World {
    /// Food leaves the store with paid drivers. Returns the event and the grams.
    pub(crate) fn send_caravan(
        &mut self,
        to: Homeland,
        days: i64,
        offer: &Offer,
    ) -> (EventId, i64) {
        let grams = self.food.transfer(Food::Granary, Food::Road, offer.grams);
        let share = grams * days * PENCE_PER_TONNE_DAY / 1_000_000 / DRIVERS as i64;
        let mut wages = 0;
        for home in self.drivers() {
            wages += self
                .money
                .transfer(Money::Treasury, Money::Purse(home), share);
        }
        let kind = EventKind::CaravanSent {
            to,
            grams,
            wages,
            called_by: offer.called_by,
        };
        (self.emit(kind, &[economy::main_supply(self)]), grams)
    }

    /// The poorest homes with somebody who can work.
    pub(crate) fn drivers(&self) -> Vec<HouseholdId> {
        let works = |p: &PersonId| self.person(*p).occupation.works();
        let homes = self.resident_households();
        let mut homes: Vec<(i64, HouseholdId)> = homes
            .filter(|h| h.members.iter().any(works))
            .map(|h| (self.money.balance(Money::Purse(h.id)), h.id))
            .collect();
        homes.sort_unstable();
        homes.truncate(DRIVERS);
        homes.into_iter().map(|(_, home)| home).collect()
    }

    /// The village buys what it still wants of what a caravan brought. Returns
    /// the event, the grams bought and the pence paid.
    pub(crate) fn meet_caravan(&mut self, journey: &Journey, ask: i64) -> (EventId, i64, i64) {
        let grams = journey.food.min(wanted(self, ask)).max(0);
        let grams = self.food.transfer(Food::Road, Food::Granary, grams);
        let pence = self
            .money
            .transfer(Money::Treasury, Money::Road, grams * ask / 1000);
        let mut causes = vec![need_event(self)];
        if self.customs.spare_days() > economy::SPARE_DAYS {
            // The founders would have bought less.
            causes.extend(self.customs.departure(CustomKind::Stores));
        }
        let kind = EventKind::CaravanSold {
            from: journey.from,
            grams,
            pence,
            sent: journey.event,
        };
        let event = self.emit(kind, &causes);
        if grams > 0 {
            self.livings.hauls.push(Recent {
                tick: self.tick,
                amount: grams,
                event,
            });
        }
        (event, grams, pence)
    }

    /// The village's own caravan is back.
    pub(crate) fn welcome_caravan(&mut self, journey: &Journey) {
        let grams = self.food.transfer(Food::Road, Food::Granary, journey.food);
        let pence = self
            .money
            .transfer(Money::Road, Money::Treasury, journey.money);
        let kind = EventKind::CaravanHome {
            from: journey.from,
            grams,
            pence,
            sold: journey.event,
        };
        self.emit(kind, &[]);
    }
}

// ---- families: what one land does ------------------------------------------

/// Days a store must last beyond the next haul for a land to look well off.
const WELL_OFF_DAYS: i64 = 60;

/// Days of food beyond the next haul, if this land would draw a family away from
/// home: its store ample, nobody short, food not dear and a house free.
pub(crate) fn plenty(world: &World) -> Option<i64> {
    let spare = i64::from(world.economy.days_of_food) - economy::horizon_days(world);
    let draws = !world.residents.is_empty()
        && world.economy.store_band == StoreBand::Ample
        && world.economy.dear_event.is_none()
        && spare >= WELL_OFF_DAYS
        && world.resident_households().all(|h| h.short.is_none())
        && world.free_plot().is_some();
    draws.then_some(spare)
}

impl World {
    /// Whether a family gets half the way or more on what it has, can buy and is
    /// given.
    pub(crate) fn can_reach(&self, home: HouseholdId, days: i64) -> bool {
        let (bought, given) = self.provisions(home, days);
        2 * (self.food.balance(Food::Pantry(home)) + bought + given)
            >= self.household_need(home) * days
    }

    /// What a family takes from the store for `days` on the road, grams: what it
    /// can buy, and the relief that a village in need gives those at home, half
    /// of what they eat, if they have less than that.
    fn provisions(&self, home: HouseholdId, days: i64) -> (i64, i64) {
        let need = self.household_need(home) * days;
        let (held, store) = (self.food.balance(Food::Pantry(home)), economy::edible(self));
        let purse = self.money.balance(Money::Purse(home));
        let bought = (need - held)
            .min(purse * 1000 / self.economy.price)
            .min(store)
            .max(0);
        let given = (need / 2 - held - bought).min(store - bought).max(0);
        (bought, given)
    }

    /// A household that has just left takes the road to another land. Returns
    /// the event, its people as they were, its food and its money.
    pub(crate) fn set_out(
        &mut self,
        home: HouseholdId,
        left: EventId,
        to: Homeland,
        days: i64,
        called_by: EventId,
    ) -> (EventId, Vec<Person>, i64, i64) {
        let (pantry, purse) = (Food::Pantry(home), Money::Purse(home));
        let (bought, given) = self.provisions(home, days);
        let grams = self.food.transfer(Food::Granary, pantry, bought);
        let pence = (grams * self.economy.price + 999) / 1000;
        self.money.transfer(purse, Money::Treasury, pence);
        self.food.transfer(Food::Granary, pantry, given);

        let kind = EventKind::SetOut { to, called_by };
        let event = self.emit_household(kind, &[left], home);
        let food = self.food.transfer(pantry, Food::Road, i64::MAX);
        let money = self.money.transfer(purse, Money::Road, i64::MAX);
        let at = self.tick;
        let house = &mut self.households[home.index()];
        house.status = HouseholdStatus::Dissolved { at };
        let members = std::mem::take(&mut house.members);
        let people = members
            .iter()
            .map(|p| {
                let person = &mut self.people[p.index()];
                let as_they_were = person.clone();
                person.status = Status::Moved { to, at };
                as_they_were
            })
            .collect();
        (event, people, food, money)
    }

    /// Household that left at this tick and took no road: what it carries is
    /// gone with it, and so are its people from the lists of the gods.
    pub(crate) fn go_beyond(&mut self, home: HouseholdId, event: EventId) {
        for p in self.household(home).members.clone() {
            self.part_with(p, event);
        }
        self.food
            .transfer(Food::Pantry(home), Food::CarriedOut, i64::MAX);
    }

    /// Enter people into the register, and their household. Whoever has a number
    /// here keeps it, the others get the next ones. Kin are not known yet.
    pub(crate) fn register(
        &mut self,
        surname: &str,
        people: Vec<(Option<PersonId>, Person)>,
        plot: Option<u32>,
    ) -> (HouseholdId, Vec<PersonId>) {
        let home = self.found_household(surname.to_string(), plot, EventId(0));
        let away = plot.is_none();
        let mut ids = Vec::new();
        for (known, mut person) in people {
            let id = known.unwrap_or(PersonId(self.people.len() as u32));
            person.id = id;
            person.household = home;
            person.status = if away {
                Status::Away { since: self.tick }
            } else {
                Status::Resident
            };
            person.partner = None;
            // Events of another log. What still holds is told anew here.
            person.married = None;
            person.hungry = None;
            person.weak = None;
            person.occupation = self.trade_here(person.occupation, id);
            person.place = crate::people::Place::Home;
            person.activity = crate::people::Activity::Resting;
            self.put(id, person);
            ids.push(id);
        }
        ids.sort_unstable();
        self.households[home.index()].members.clone_from(&ids);
        if away {
            let since = self.tick;
            self.households[home.index()].status = HouseholdStatus::Away { since };
        } else {
            self.residents.extend(&ids);
            self.residents.sort_unstable();
        }
        (home, ids)
    }

    /// Someone who is only known here as kin of those who came.
    pub(crate) fn register_kin(
        &mut self,
        mut kin: Person,
        lives: Homeland,
        home: HouseholdId,
    ) -> PersonId {
        let id = PersonId(self.people.len() as u32);
        kin.id = id;
        kin.household = home;
        kin.mother = None;
        kin.father = None;
        kin.partner = None;
        kin.origin = EventId(0);
        kin.married = None;
        kin.hungry = None;
        kin.weak = None;
        if !kin.is_dead() {
            kin.status = Status::Moved {
                to: lives,
                at: self.tick,
            };
        }
        self.put(id, kin);
        id
    }

    fn put(&mut self, id: PersonId, person: Person) {
        if id.index() == self.people.len() {
            self.people.push(person);
        } else {
            self.people[id.index()] = person;
        }
    }

    /// The trade somebody follows here: their own if this land knows it.
    fn trade_here(&self, trade: Occupation, id: PersonId) -> Occupation {
        let profile = self.homeland.profile();
        if profile.has_trade(trade) {
            trade
        } else {
            profile.trades.nth(id.index() % 10)
        }
    }

    /// The people of `home` have come over the road and stay. They bring what
    /// the road left them.
    pub(crate) fn settle_travellers(&mut self, home: HouseholdId, journey: &Journey) -> EventId {
        let kind = EventKind::Settled {
            from: journey.from,
            set_out: journey.event,
        };
        let drawn_by = journey.family().and_then(|f| f.drawn_by);
        let causes: Vec<EventId> = drawn_by.into_iter().collect();
        let event = self.emit_household(kind, &causes, home);
        self.unpack(home, journey, event);
        let members = self.household(home).members.clone();
        self.note_mouths_come(members.len(), event);
        self.tally.arrived += members.len() as i32;
        for p in members {
            if self.person(p).hunger >= crate::systems::people::HUNGRY_AT {
                let hungry = self.emit_person(EventKind::WentHungry, &[event], p);
                self.people[p.index()].hungry = Some(hungry);
            }
        }
        event
    }

    /// They were turned away elsewhere, and their own land has no place for them
    /// either: they go on into the world beyond.
    pub(crate) fn travellers_go_beyond(&mut self, home: HouseholdId, journey: &Journey) -> EventId {
        let heads = self.household(home).members.len() as i32;
        let kind = EventKind::TurnedAway {
            from: journey.from,
            heads,
            set_out: journey.event,
        };
        let event = self.emit_household(kind, &[], home);
        self.unpack(home, journey, event);
        self.go_beyond(home, event);
        event
    }

    fn unpack(&mut self, home: HouseholdId, journey: &Journey, event: EventId) {
        self.food
            .transfer(Food::Road, Food::Pantry(home), journey.food);
        self.money
            .transfer(Money::Road, Money::Purse(home), journey.money);
        self.households[home.index()].founded = event;
        for p in self.household(home).members.clone() {
            self.people[p.index()].origin = event;
        }
    }

    /// Strangers are sent back: there is no house for them, or custom forbids it.
    pub(crate) fn turn_away(&mut self, journey: &Journey, welcome: bool) -> EventId {
        let kind = EventKind::TurnedAway {
            from: journey.from,
            heads: journey.people().len() as i32,
            set_out: journey.event,
        };
        let custom = self.customs.departure(CustomKind::Newcomers);
        let causes: Vec<EventId> = custom.filter(|_| !welcome).into_iter().collect();
        self.emit(kind, &causes)
    }

    /// Newcomers keep to a custom of the land they came from, for all to see.
    pub(crate) fn show_custom(&mut self, from: Homeland, custom: &Custom, settled: EventId) {
        let kind = EventKind::WayShown {
            from,
            form: custom.form,
            kept: custom.event,
        };
        self.emit(kind, &[settled]);
    }

    /// People who went over the border by the road or came, net.
    pub(crate) fn crossed(&self) -> i64 {
        let net = self.events.iter().map(|e| match e.kind {
            EventKind::SetOut { .. } => -(e.people.len() as i64),
            EventKind::Settled { .. } | EventKind::TurnedAway { .. } => e.people.len() as i64,
            EventKind::Counted(told) => match told {
                Told::Founders { heads, .. } | Told::WedAway { heads } => -i64::from(heads),
                Told::WentTo { heads, .. } => -i64::from(heads),
                Told::WedHere { heads, .. } => i64::from(heads),
                Told::CameFrom { heads, .. } => i64::from(heads),
                _ => 0,
            },
            _ => 0,
        });
        net.sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sim;

    #[test]
    fn ways_are_the_same_in_both_directions_and_longer_in_snow() {
        for from in Homeland::ALL {
            assert_eq!(way(from, from), 0);
            for to in Homeland::ALL.into_iter().filter(|l| *l != from) {
                assert!(way(from, to) > 0 && way(from, to) == way(to, from));
                assert!(longest_way(from, to) > way(from, to));
            }
        }
        let valley = Sim::new(1).world().clone();
        let mut woods = Sim::found(Homeland::Woods, 1).world().clone();
        woods.weather.mean_c = 5.0;
        assert_eq!(days_now(&valley, &woods), 7);
        woods.weather.mean_c = -5.0;
        assert_eq!(days_now(&valley, &woods), 10);
    }

    #[test]
    fn food_goes_only_from_a_surplus_to_where_it_is_dearer_by_more_than_the_way() {
        let mut from = Sim::new(3).world().clone();
        let mut to = Sim::found(Homeland::Snow, 3).world().clone();
        // No more than what custom keeps.
        let surplus = economy::surplus(&from);
        from.food.transfer(Food::Granary, Food::Spoiled, surplus);
        to.economy.price = 5 * from.economy.price;
        assert!(offer(&from, &to, 0).is_none());

        from.food
            .transfer(Food::Gift, Food::Granary, 1_000 * from.daily_need());
        to.food.transfer(Food::Granary, Food::Spoiled, i64::MAX);
        let way = days_now(&from, &to) * PENCE_PER_TONNE_DAY / 1000;
        let good = offer(&from, &to, 0).expect("dear there, plenty here");
        assert_eq!(good.grams, LOAD_G);
        assert!(good.ask >= from.economy.price + way && good.ask <= to.economy.price);
        // What is on its way already is not sent twice.
        assert!(offer(&from, &to, i64::MAX / 2).is_none());
        to.economy.price = from.economy.price + way;
        assert!(offer(&from, &to, 0).is_none(), "it would not pay the way");
    }
}
