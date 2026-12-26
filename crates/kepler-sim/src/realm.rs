//! Four homelands in one world: founded from one seed, on one clock, joined by
//! roads.
//!
//! Each land is a [`World`] with its own ids, dice, ledgers and events, and
//! lives through a day by itself. At the end of each day comes one exchange, in
//! one fixed order, and only there do lands touch:
//! 1. Travellers eat of what they carry.
//! 2. What has arrived is received, oldest journey first. A caravan sells and
//!    goes home with the money. A family settles if a house is free and custom
//!    lets strangers in, else it goes back; where its own land has no place for
//!    it either, it goes on into the world beyond.
//! 3. Families that left a land today choose, in the order of the lands: another
//!    land if one is better off than their own and in reach, or the world beyond.
//!    Hungry families who stayed may set out too, if they know such a land.
//! 4. Each land with more food than its customs keep sends at most one caravan a
//!    day, to where it gains most.
//! 5. At month ends word of the dead reaches their widows and widowers elsewhere.
//! 6. A god in whom nobody has believed for a year, in any land, is forgotten in all.
//!    With roads closed each land forgets by itself.
//!
//! So the lands may live through a day on threads, and nothing depends on it.
//! With roads closed there is no exchange, and each land lives as it would alone.
//!
//! A person is an [`Identity`] for life. Where they live now they have a number
//! of that land; the register of a land they left says where they went.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc;

use serde::{Deserialize, Serialize};

use crate::clock::{DAY, MONTH, Tick, YEAR, is_due, next_due};
use crate::commands::{self, Command};
use crate::customs::Tradition;
use crate::dice::Dice;
use crate::events::{Event, EventKind, Far};
use crate::gods::{Beliefs, God, Gods, WithGods};
use crate::homeland::Homeland;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::ledger::{Food, Money, RoadFood, RoadMoney};
use crate::life::Course;
use crate::people::Person;
use crate::road::{
    Family, Identity, Journey, Load, Offer, Road, Roads, Traveller, days_now, offer, plenty,
};
use crate::systems::economy;
use crate::systems::life;
use crate::systems::migration;
use crate::systems::people::travel_day;
use crate::systems::tales;
use crate::tales::WithMyths;
use crate::ties::Bonds;
use crate::valley::Valley;
use crate::world::{StateHash, StoreBand, World};

/// How many families that could better themselves in another land go there. The
/// others have kin or a trade to go to in the world beyond.
const GO_TO_NEIGHBOURS: f64 = 0.7;

/// How long a land knows that strangers from it were turned away elsewhere.
const REFUSAL_REMEMBERED: Tick = 5 * YEAR;

/// Chance that the drivers of a caravan tell a story where they sold something.
const DRIVERS_TELL: f64 = 0.05;

/// Who is who across the lands.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Registers {
    /// By land: the identity behind each local number that was given to someone
    /// from elsewhere. All other numbers are identities of that land.
    strangers: [BTreeMap<PersonId, Identity>; 4],
    /// The same the other way round.
    numbers: [BTreeMap<Identity, PersonId>; 4],
    /// Where everybody is who ever took the road.
    movers: BTreeMap<Identity, Stay>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Stay {
    In(Homeland, PersonId),
    /// The journey they are on.
    OnRoad(u32),
}

/// Where somebody is, and the one entry that holds what they are now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Found<'a> {
    In(Homeland, &'a Person),
    OnRoad(&'a Journey, &'a Person),
}

impl<'a> Found<'a> {
    pub fn person(self) -> &'a Person {
        match self {
            Self::In(_, person) | Self::OnRoad(_, person) => person,
        }
    }
}

/// One line of a `why` answer that may cross borders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FarStep {
    pub event: Far,
    pub depth: usize,
    pub repeated: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Realm {
    pub seed: u64,
    /// In the order of `Homeland::ALL`.
    pub(crate) lands: Vec<World>,
    pub(crate) road: Road,
    pub(crate) registers: Registers,
    /// What those on the road believe, everybody's until they arrive somewhere.
    /// Empty without gods.
    pub(crate) beliefs: BTreeMap<Identity, Beliefs>,
}

impl Realm {
    pub fn found(seed: u64, tradition: Tradition, roads: Roads) -> Self {
        Self::found_among(seed, tradition, roads, WithGods::Off)
    }

    /// The same, with or without gods who live on what people believe.
    pub fn found_among(seed: u64, tradition: Tradition, roads: Roads, gods: WithGods) -> Self {
        let lands = Homeland::ALL.map(|land| {
            let seed = land_seed(seed, land);
            World::found(seed, &Valley::generate_in(land, seed), tradition)
        });
        let mut realm = Self {
            seed,
            lands: lands.into(),
            road: Road {
                roads,
                ..Road::default()
            },
            registers: Registers::default(),
            beliefs: BTreeMap::new(),
        };
        realm.wake();
        realm.with_gods(gods)
    }

    /// The same founding, with gods in every land if they are asked for. Only for a
    /// realm in which no time has passed and that has none.
    pub fn with_gods(mut self, gods: WithGods) -> Self {
        assert_eq!(self.tick(), 0, "gods come at the founding");
        for world in &mut self.lands {
            assert!(world.gods.is_none(), "gods come once");
            if gods == WithGods::On {
                world.gods_come();
            }
        }
        self
    }

    /// The same founding, with or without ties between people in every land.
    pub fn with_ties(mut self, bonds: Bonds) -> Self {
        assert_eq!(self.tick(), 0, "ties are chosen at the founding");
        self.lands.iter_mut().for_each(|w| w.bind(bonds));
        self
    }

    /// The same founding, with or without stories and lives in every land.
    pub fn with_myths(mut self, myths: WithMyths) -> Self {
        assert_eq!(self.tick(), 0, "myths are chosen at the founding");
        self.lands.iter_mut().for_each(|w| w.tell(myths));
        self
    }

    /// Restore what is not saved. Must follow every deserialisation.
    pub(crate) fn wake(&mut self) {
        for world in &mut self.lands {
            world.on_a_road = self.road.roads == Roads::Open;
        }
    }

    // ---- reading -----------------------------------------------------------

    pub fn land(&self, land: Homeland) -> &World {
        &self.lands[land as usize]
    }

    pub fn lands(&self) -> &[World] {
        &self.lands
    }

    pub fn road(&self) -> &Road {
        &self.road
    }

    pub fn tick(&self) -> Tick {
        self.lands[0].tick
    }

    pub fn hash(&self) -> StateHash {
        let lands: Vec<[u8; 32]> = self.lands.iter().map(|w| w.hash().0).collect();
        let state = (self.seed, lands, &self.road, &self.registers);
        let mut bytes = postcard::to_stdvec(&state).expect("state serialises");
        if self.has_gods() {
            bytes = postcard::to_extend(&self.beliefs, bytes).expect("beliefs serialise");
        }
        StateHash(*blake3::hash(&bytes).as_bytes())
    }

    pub fn has_gods(&self) -> bool {
        self.lands[0].gods.is_some()
    }

    /// What somebody on the road believes. Whoever lives in a land is listed in its
    /// [`Gods::faith`].
    pub fn beliefs_on_road(&self, who: Identity) -> Option<&Beliefs> {
        self.beliefs.get(&who)
    }

    /// Who stands behind a number of one land's register.
    pub fn identity(&self, land: Homeland, id: PersonId) -> Identity {
        let stranger = self.registers.strangers[land as usize].get(&id).copied();
        stranger.unwrap_or(Identity { land, id })
    }

    /// The one entry of somebody, alive or dead, in the land where they live or
    /// died, or on the road. `None` if there never was such a person.
    pub fn find(&self, who: Identity) -> Option<Found<'_>> {
        let home = Stay::In(who.land, who.id);
        match self.registers.movers.get(&who).copied().unwrap_or(home) {
            Stay::In(land, id) => {
                let person = self.land(land).people.get(id.index())?;
                Some(Found::In(land, person))
            }
            Stay::OnRoad(journey) => {
                let on_road = self.road.under_way.iter().find(|j| j.id == journey)?;
                let traveller = on_road.people().iter().find(|t| t.who == who)?;
                Some(Found::OnRoad(on_road, &traveller.person))
            }
        }
    }

    /// For loading: every number and journey the registers name exists, and both
    /// directions agree.
    pub(crate) fn registers_resolve(&self) -> bool {
        let r = &self.registers;
        let there = |land: Homeland, id: &PersonId| id.index() < self.land(land).people.len();
        Homeland::ALL.into_iter().all(|land| {
            let (strangers, numbers) = (&r.strangers[land as usize], &r.numbers[land as usize]);
            strangers.len() == numbers.len()
                && strangers.iter().all(|(id, who)| {
                    there(land, id) && who.land != land && numbers.get(who) == Some(id)
                })
        }) && r.movers.iter().all(|(who, stay)| {
            let stays = match stay {
                Stay::In(land, id) => {
                    there(*land, id) && self.number(*land as usize, *who) == Some(*id)
                }
                Stay::OnRoad(_) => true,
            };
            there(who.land, &who.id) && stays && self.find(*who).is_some()
        })
    }

    pub fn event(&self, at: Far) -> Option<&Event> {
        self.land(at.land).events.get(at.event)
    }

    /// The direct causes of an event, over the border too, most important first.
    /// Who arrives is there above all because of setting out; who sets out has
    /// reasons at home first.
    pub fn causes(&self, at: Far) -> Vec<Far> {
        let Some(event) = self.event(at) else {
            return Vec::new();
        };
        let here = event.causes.iter().map(|c| Far {
            land: at.land,
            event: *c,
        });
        let over_the_border = event.kind.far_cause();
        let first = !matches!(event.kind, EventKind::SetOut { .. });
        let far = |wanted: bool| over_the_border.filter(|_| first == wanted);
        far(true)
            .into_iter()
            .chain(here)
            .chain(far(false))
            .collect()
    }

    /// The full cause graph, depth first, effect first, across all lands.
    pub fn why(&self, at: Far) -> Vec<FarStep> {
        let mut steps = Vec::new();
        let mut seen = BTreeSet::new();
        let mut stack = vec![(at, 0)];
        while let Some((event, depth)) = stack.pop() {
            if self.event(event).is_none() {
                continue;
            }
            let repeated = !seen.insert(event);
            steps.push(FarStep {
                event,
                depth,
                repeated,
            });
            if !repeated {
                let causes = self.causes(event).into_iter().rev();
                stack.extend(causes.map(|c| (c, depth + 1)));
            }
        }
        steps
    }

    /// The chain back to weather or a command in any land, effect first. See
    /// `EventLog::chain_to_outside_force`.
    pub fn chain_to_outside_force(&self, at: Far) -> Option<Vec<Far>> {
        self.chain_to(at, EventKind::is_outside_force)
    }

    /// The same, or else back to the founding of a land.
    pub fn chain_to_origin(&self, at: Far) -> Option<Vec<Far>> {
        self.chain_to_outside_force(at)
            .or_else(|| self.chain_to(at, |k| *k == EventKind::Founding))
    }

    fn chain_to(&self, at: Far, is_end: fn(&EventKind) -> bool) -> Option<Vec<Far>> {
        self.event(at)?;
        let mut seen = BTreeSet::from([at]);
        // The chain so far, each link with the causes it has not tried yet.
        let mut chain = vec![(at, self.causes(at).into_iter())];
        while let Some((here, untried)) = chain.last_mut() {
            let kind = &self.event(*here)?.kind;
            if kind.ends_chain(is_end, !self.causes(*here).is_empty()) {
                return Some(chain.into_iter().map(|(e, _)| e).collect());
            }
            match untried.next() {
                None => drop(chain.pop()),
                Some(cause) if seen.insert(cause) => {
                    chain.push((cause, self.causes(cause).into_iter()));
                }
                Some(_) => {}
            }
        }
        None
    }

    /// Violations of law 3 and of the registers, in all lands and on the road.
    /// Empty when healthy.
    pub fn audit(&self) -> Vec<String> {
        let mut wrong = self.road.audit(self.tick());
        for world in &self.lands {
            let of_land = world.audit().into_iter();
            wrong.extend(of_land.map(|w| format!("{}: {w}", world.homeland)));
            if world.tick != self.tick() {
                wrong.push(format!("the clock of {} is off", world.homeland));
            }
        }
        let given = |f: &dyn Fn(&World) -> i64| self.lands.iter().map(f).sum::<i64>();
        for (what, lands, road) in [
            (
                "food",
                given(&|w| w.food.balance(Food::Road)),
                self.road.food.balance(RoadFood::Lands),
            ),
            (
                "money",
                given(&|w| w.money.balance(Money::Road)),
                self.road.money.balance(RoadMoney::Lands),
            ),
            (
                "people",
                -given(&World::crossed),
                -(self.road.people().count() as i64),
            ),
        ] {
            if lands + road != 0 {
                wrong.push(format!("{what} on the road off by {}", lands + road));
            }
        }
        // Everybody lives in one place, and that is where they are found.
        let mut living = BTreeSet::new();
        for world in &self.lands {
            for person in world.people.iter().filter(|p| p.is_alive()) {
                let who = self.identity(world.homeland, person.id);
                let found = self.find(who).map(Found::person);
                if !living.insert(who) || !found.is_some_and(|f| std::ptr::eq(f, person)) {
                    wrong.push(format!("{who} is in {} and elsewhere", world.homeland));
                }
            }
        }
        let travellers: BTreeSet<Identity> = self.road.people().map(|t| t.who).collect();
        if self.has_gods() && !self.beliefs.keys().eq(&travellers) {
            wrong.push("the faithful on the road are not those who travel".into());
        }
        for traveller in self.road.people() {
            let on_road = matches!(self.find(traveller.who), Some(Found::OnRoad(..)));
            if !living.insert(traveller.who) || !on_road {
                wrong.push(format!("{} is on the road and elsewhere", traveller.who));
            }
        }
        wrong
    }

    // ---- time and commands -------------------------------------------------

    pub fn apply(&mut self, land: Homeland, command: Command) -> EventId {
        let here = land as usize;
        let course = |w: &World| {
            w.lives
                .as_ref()
                .is_some_and(|l| l.course != Course::default())
        };
        let matters = life::is_own(&command) || self.lands.iter().any(course);
        let turn = self.lands.iter().map(|w| w.commands.len() as u32).sum();
        let mut others = (0..self.lands.len()).filter(|n| *n != here);
        let elsewhere = others.find(|n| life::is_lived(&self.lands[*n]));
        let one_life = elsewhere.filter(|_| matches!(command, Command::Live { .. }));
        let event = match one_life {
            Some(_) => commands::second_life(&mut self.lands[here], command),
            None => commands::apply(&mut self.lands[here], command),
        };
        if let Some(lives) = self.lands[here].lives.as_mut().filter(|_| matters) {
            lives.course.turns.push((event, turn));
        }
        // A power used in one land ends a life in another.
        let used = self.lands[here].events.get(event).map(|e| &e.kind);
        let used = used.is_some_and(|k| k.deed().is_some());
        if let Some(other) = elsewhere.filter(|_| used) {
            commands::step_out(&mut self.lands[other]);
        }
        event
    }

    /// Let `ticks` sim minutes pass, on one thread. How a span is cut up never
    /// matters.
    pub fn advance(&mut self, ticks: Tick) {
        let end = self.tick() + ticks.max(0);
        while self.tick() < end {
            let stop = self.next_stop(end);
            for world in &mut self.lands {
                world.advance(stop - world.tick);
            }
            self.exchange_if_due();
        }
    }

    /// The same with the lands on up to `threads` threads. The result is the same.
    pub fn advance_on(&mut self, threads: usize, ticks: Tick) {
        let threads = threads.min(self.lands.len());
        if threads <= 1 {
            return self.advance(ticks);
        }
        let end = self.tick() + ticks.max(0);
        std::thread::scope(|s| {
            // Each worker is handed whole lands and hands them back, so that no
            // land is ever shared.
            let workers: Vec<_> = (0..threads)
                .map(|_| {
                    let (give, given) = mpsc::channel::<(World, Tick)>();
                    let (back, returned) = mpsc::channel();
                    s.spawn(move || {
                        for (mut world, stop) in given {
                            world.advance(stop - world.tick);
                            if back.send(world).is_err() {
                                return;
                            }
                        }
                    });
                    (give, returned)
                })
                .collect();
            while self.tick() < end {
                let stop = self.next_stop(end);
                let lands = std::mem::take(&mut self.lands);
                for (n, world) in lands.into_iter().enumerate() {
                    let sent = workers[n % threads].0.send((world, stop));
                    sent.expect("the worker is there");
                }
                for n in 0..Homeland::ALL.len() {
                    let world = workers[n % threads].1.recv();
                    self.lands.push(world.expect("a land panicked, see above"));
                }
                self.exchange_if_due();
            }
        });
    }

    pub fn advance_days(&mut self, days: i64) {
        self.advance(days * DAY);
    }

    pub fn advance_years(&mut self, years: i64) {
        self.advance(years * YEAR);
    }

    /// How far the lands can go by themselves.
    fn next_stop(&self, end: Tick) -> Tick {
        match self.road.roads {
            Roads::Open => next_due(self.tick(), DAY).min(end),
            Roads::Closed => end,
        }
    }

    fn exchange_if_due(&mut self) {
        if self.road.roads == Roads::Open && is_due(self.tick(), DAY) {
            self.exchange();
        }
    }

    // ---- the exchange ------------------------------------------------------

    fn exchange(&mut self) {
        let now = self.tick();
        self.eat(now);
        while let Some(journey) = self.road.finish(now) {
            self.receive(journey);
        }
        for land in Homeland::ALL {
            self.see_off(land);
        }
        for land in Homeland::ALL {
            self.trade(land);
        }
        if is_due(now, MONTH) {
            self.word_of_the_dead();
        }
        self.forget_gods();
    }

    fn forget_gods(&mut self) {
        let now = self.tick();
        for god in God::ALL {
            let forgotten = |g: &Gods| g.of(god).is_forgotten(now) && g.believers(god) == 0;
            let mut lands = self.lands.iter();
            if lands.all(|w| w.gods.as_ref().is_some_and(forgotten))
                && !self.beliefs.values().any(|b| b[god as usize].believes())
            {
                self.lands.iter_mut().for_each(|w| w.forget_god(god));
            }
        }
    }

    fn eat(&mut self, now: Tick) {
        for journey in &mut self.road.under_way {
            let days_left = (journey.arrives - now) / DAY + 1;
            let (Load::Family(family) | Load::FamilyHome(family)) = &mut journey.load else {
                continue;
            };
            let mut people: Vec<&mut Person> =
                family.people.iter_mut().map(|t| &mut t.person).collect();
            let eaten = travel_day(&mut people, journey.food, days_left, now - DAY);
            journey.food -= eaten;
            self.road
                .food
                .transfer(RoadFood::Carried, RoadFood::Eaten, eaten);
        }
    }

    // ---- arriving ----------------------------------------------------------

    fn receive(&mut self, journey: Journey) {
        let world = &mut self.lands[journey.to as usize];
        match journey.load {
            Load::Caravan { ask } => {
                let (event, sold, pence) = world.meet_caravan(&journey, ask);
                if sold > 0
                    && self
                        .dice(journey.to, "tale", journey.id)
                        .chance(DRIVERS_TELL)
                {
                    self.tell_tale(&journey, event);
                }
                let food = journey.food - sold;
                self.go_back(journey, event, food, pence, Load::CaravanHome);
            }
            Load::CaravanHome => world.welcome_caravan(&journey),
            Load::Family(_) => {
                let to = journey.to as usize;
                // Their own people, and kin of people here.
                let known = journey.people().iter().any(|t| {
                    let kin = [Some(t.who), t.mother, t.father, t.partner];
                    kin.into_iter().flatten().any(|k| self.knows(journey.to, k))
                });
                let world = &mut self.lands[to];
                let welcome = known || world.customs.takes_strangers();
                if welcome && world.free_plot().is_some() {
                    self.settle(&journey);
                } else {
                    let event = world.turn_away(&journey, welcome);
                    let (food, money) = (journey.food, journey.money);
                    let Load::Family(mut family) = journey.load.clone() else {
                        return;
                    };
                    family.drawn_by = None;
                    self.go_back(journey, event, food, money, Load::FamilyHome(family));
                }
            }
            Load::FamilyHome(_) => {
                if world.economy.store_band == StoreBand::Ample && world.free_plot().is_some() {
                    self.settle(&journey);
                } else {
                    let (home, _) = self.register(&journey, None);
                    for t in journey.people() {
                        self.beliefs.remove(&t.who);
                    }
                    self.lands[journey.to as usize].travellers_go_beyond(home, &journey);
                }
            }
        }
    }

    /// The same way in the other direction, with what is carried now.
    fn go_back(&mut self, journey: Journey, event: EventId, food: i64, money: i64, load: Load) {
        let days = days_now(self.land(journey.to), self.land(journey.from));
        let travellers: Vec<Identity> = journey.people().iter().map(|t| t.who).collect();
        let id = self.road.begin(Journey {
            from: journey.to,
            to: journey.from,
            arrives: self.tick() + days * DAY,
            set_out: self.tick(),
            event,
            food,
            money,
            load,
            ..journey
        });
        for who in travellers {
            self.registers.movers.insert(who, Stay::OnRoad(id));
        }
    }

    fn settle(&mut self, journey: &Journey) {
        let to = journey.to as usize;
        let plot = self.lands[to].free_plot();
        let (home, _) = self.register(journey, plot);
        let settled = self.lands[to].settle_travellers(home, journey);
        for t in journey.people() {
            let (held, id) = (self.beliefs.remove(&t.who), self.number(to, t.who));
            if let (Some(gods), Some(held), Some(id)) = (&mut self.lands[to].gods, held, id) {
                gods.faith.insert(id, held);
            }
        }
        self.follow_life(journey, settled);
        self.show_ways(journey, settled);
        self.tell_tale(journey, settled);
    }

    /// A family that stays, or a caravan that sold something, tells a story from home:
    /// what most of them know.
    fn tell_tale(&mut self, journey: &Journey, came: EventId) {
        let (from, to) = (journey.from, journey.to);
        let left: Vec<PersonId> = match &journey.load {
            Load::Family(family) => family.people.iter().map(|t| t.person.id).collect(),
            // The drivers are nobody in particular.
            Load::Caravan { .. } => self.land(from).residents.clone(),
            Load::CaravanHome | Load::FamilyHome(_) => return,
        };
        let known = tales::carried(self.land(from), &left, journey.set_out);
        let Some(known) = known else { return };
        let here = journey.people().iter();
        let here = here.filter_map(|t| self.number(to as usize, t.who));
        let here: Vec<PersonId> = here.collect();
        self.lands[to as usize].hear_tale(known, came, &here);
    }

    /// Whoever is lived in and has settled in another land is lived in there now. What
    /// they had decided was about the land they left.
    fn follow_life(&mut self, journey: &Journey, settled: EventId) {
        let to = journey.to as usize;
        for t in journey.people() {
            let from = (0..self.lands.len()).filter(|n| *n != to).find(|n| {
                let lived = self.lands[*n].lives.as_ref().and_then(|l| l.lived);
                lived.is_some() && lived == self.number(*n, t.who)
            });
            if let (Some(from), Some(id)) = (from, self.number(to, t.who)) {
                life::leave_behind(&mut self.lands[from]);
                life::arrive(&mut self.lands[to], id, settled);
            }
        }
    }

    /// One way in which the people they came from differ from those they came to,
    /// if any, is there for all to see.
    fn show_ways(&mut self, journey: &Journey, settled: EventId) {
        let Load::Family(family) = &journey.load else {
            return;
        };
        let mut dice = self.dice(journey.to, "ways", journey.id);
        let world = &mut self.lands[journey.to as usize];
        let here = world.customs.forms();
        let other = family.customs.iter().filter(|c| !here.contains(&c.form));
        let other: Vec<_> = other.copied().collect();
        if world.customs.tradition == Tradition::Living && !other.is_empty() {
            world.show_custom(journey.from, dice.pick(&other), settled);
        }
    }

    fn dice(&self, land: Homeland, stream: &str, n: u32) -> Dice {
        self.land(land).dice(&format!("{stream} {n}"))
    }

    /// The number somebody has in the register of a land, if any.
    fn number(&self, land: usize, who: Identity) -> Option<PersonId> {
        if who.land as usize == land {
            return Some(who.id);
        }
        self.registers.numbers[land].get(&who).copied()
    }

    fn knows(&self, land: Homeland, who: Identity) -> bool {
        self.number(land as usize, who).is_some()
    }

    /// Enter a family into the register of the land it has reached, with a house
    /// or, without a `plot`, as people of that land who live beyond the map.
    fn register(&mut self, journey: &Journey, plot: Option<u32>) -> (HouseholdId, Vec<PersonId>) {
        let to = journey.to as usize;
        let travellers = journey.people();
        let surname = journey.family().map_or("", |f| f.surname.as_str());
        let people = travellers.iter().map(|t| {
            let known = self.number(to, t.who);
            (known, t.person.clone())
        });
        let people = people.collect();
        let next = self.lands[to].people.len() as u32;
        let (home, ids) = self.lands[to].register(surname, people, plot);
        // Those without a number got the next ones, in this order.
        let mut new = (next..).map(PersonId);
        for t in travellers {
            let id = match self.number(to, t.who) {
                Some(id) => id,
                None => {
                    let id = new.next().expect("endless");
                    self.enter(to, t.who, id);
                    id
                }
            };
            let stay = Stay::In(journey.to, id);
            self.registers.movers.insert(t.who, stay);
        }
        for t in travellers {
            let mut kin = [t.mother, t.father, t.partner].into_iter();
            let mut kin = || kin.next().flatten().map(|k| self.kin(to, k, home));
            let (mother, father, partner) = (kin(), kin(), kin());
            let id = self.number(to, t.who).expect("entered above");
            let people = &mut self.lands[to].people;
            let person = &mut people[id.index()];
            (person.mother, person.father, person.partner) = (mother, father, partner);
            if let Some(partner) = partner {
                people[partner.index()].partner = Some(id);
            }
            for parent in [t.mother, t.father].into_iter().flatten() {
                self.enter_parents(to, parent, home);
            }
        }
        (home, ids)
    }

    /// Where people have ties, close kin do not marry. So that cousins and uncles are
    /// known as such however they came, the parents of a traveller's parents are
    /// entered too, from the register of the land where the child was born.
    fn enter_parents(&mut self, land: usize, of: Identity, home: HouseholdId) {
        let Some(child) = self.number(land, of) else {
            return;
        };
        if self.lands[land].ties.is_none() {
            return;
        }
        let born = self.land(of.land).person(of.id);
        let parents = [born.mother, born.father];
        let parents = parents.map(|p| p.map(|p| self.identity(of.land, p)));
        let [mother, father] = parents.map(|p| p.map(|p| self.kin(land, p, home)));
        let child = &mut self.lands[land].people[child.index()];
        (child.mother, child.father) = (mother, father);
    }

    fn enter(&mut self, land: usize, who: Identity, id: PersonId) {
        self.registers.strangers[land].insert(id, who);
        self.registers.numbers[land].insert(who, id);
        // They keep the temper they were born with.
        let born = self.land(who.land).ties.as_ref().map(|t| t.nature(who.id));
        if let (Some(nature), Some(ties)) = (born, &mut self.lands[land].ties) {
            ties.bring_nature(id, nature);
        }
    }

    /// The local number of somebody's kin. If the land has never heard of them,
    /// they are entered as living elsewhere, so that brothers and sisters who
    /// come one after the other are known as such.
    fn kin(&mut self, land: usize, who: Identity, home: HouseholdId) -> PersonId {
        if let Some(id) = self.number(land, who) {
            return id;
        }
        let found = self.find(who).expect("kin are in a register");
        let lives = match found {
            Found::In(land, _) => land,
            Found::OnRoad(journey, _) => journey.to,
        };
        let person = found.person().clone();
        let id = self.lands[land].register_kin(person, lives, home);
        self.enter(land, who, id);
        id
    }

    // ---- setting out -------------------------------------------------------

    /// Those who left a land today take the road to another, or go beyond. Then
    /// some of the hungry who stayed set out for a land that is better off.
    fn see_off(&mut self, land: Homeland) {
        if !is_due(self.tick(), MONTH) {
            return; // when people leave, see `systems::migration`
        }
        for (home, left) in self.land(land).left_just_now() {
            match self.better_land(land, home) {
                Some((to, days))
                    if self
                        .dice(land, "choice", self.land(land).unlived(left).0)
                        .chance(GO_TO_NEIGHBOURS) =>
                {
                    self.take_the_road(land, home, left, to, days);
                }
                _ => self.lands[land as usize].go_beyond(home, left),
            }
        }
        for home in migration::driven_out(self.land(land)) {
            let Some((to, days)) = self.better_land(land, home) else {
                continue;
            };
            let chance = migration::flight_chance(self.land(land));
            if self.dice(land, "flight", home.0).chance(chance) {
                let world = &mut self.lands[land as usize];
                if let Some((home, left)) = migration::flee(world, home) {
                    self.take_the_road(land, home, left, to, days);
                }
            }
        }
    }

    /// Where a family would be best off, if anywhere better than at home, and the
    /// days it takes to get there.
    fn better_land(&self, land: Homeland, home: HouseholdId) -> Option<(Homeland, i64)> {
        let here = self.land(land);
        let at_home = plenty(here).unwrap_or(0);
        let others = Homeland::ALL.into_iter().filter(|l| *l != land);
        let better = others.filter_map(|to| {
            let there = self.land(to);
            let days = days_now(here, there);
            // Houses that others are on their way to are as good as taken.
            let coming = self.road.under_way.iter();
            let coming = coming.filter(|j| j.to == to && j.family().is_some());
            let room = coming.count() < there.free_plots();
            let gain = plenty(there)? - at_home - 2 * days;
            (room && gain > 0 && here.can_reach(home, days) && !self.refused(land, to, home))
                .then_some((gain, to, days))
        });
        // Of equals the first.
        let best = better.reduce(|a, b| if b.0 > a.0 { b } else { a })?;
        Some((best.1, best.2))
    }

    /// Whether those who were turned away from `to` in the last years have told of
    /// it at home. Families with kin there go all the same.
    fn refused(&self, land: Homeland, to: Homeland, home: HouseholdId) -> bool {
        let (here, there) = (self.land(land), self.land(to));
        let members = here.household(home).members.iter();
        let mut kin = members.flat_map(|p| {
            let p = here.person(*p);
            [Some(p.id), p.mother, p.father, p.partner]
        });
        if kin.any(|k| k.is_some_and(|k| self.knows(to, self.identity(land, k)))) {
            return false;
        }
        let (now, back) = (self.tick(), days_now(here, there) * DAY);
        let remembered = there.events.iter().rev();
        let mut remembered = remembered.take_while(|e| now - e.tick < REFUSAL_REMEMBERED);
        remembered.any(|e| {
            let refused = matches!(e.kind, EventKind::TurnedAway { from, .. } if from == land);
            refused && e.people.is_empty() && now - e.tick >= back
        })
    }

    fn take_the_road(
        &mut self,
        land: Homeland,
        home: HouseholdId,
        left: EventId,
        to: Homeland,
        days: i64,
    ) {
        let now = self.tick();
        let drawn_by = economy::main_supply(self.land(to));
        let world = &mut self.lands[land as usize];
        let surname = world.household(home).surname.clone();
        let customs = world.customs.held;
        let (event, people, food, money) = world.set_out(home, left, to, days, drawn_by);
        for person in &people {
            if let Some(held) = self.lands[land as usize].part_with(person.id, event) {
                self.beliefs.insert(self.identity(land, person.id), held);
            }
        }
        let people: Vec<Traveller> = people
            .into_iter()
            .map(|person| {
                let known = |id: Option<PersonId>| id.map(|id| self.identity(land, id));
                Traveller {
                    who: self.identity(land, person.id),
                    mother: known(person.mother),
                    father: known(person.father),
                    partner: known(person.partner),
                    person,
                }
            })
            .collect();
        let who: Vec<Identity> = people.iter().map(|t| t.who).collect();
        let id = self.road.begin(Journey {
            id: 0,
            from: land,
            to,
            set_out: now,
            arrives: now + days * DAY,
            event,
            food,
            money,
            load: Load::Family(Family {
                surname,
                people,
                customs,
                drawn_by: Some(drawn_by),
            }),
        });
        for who in who {
            self.registers.movers.insert(who, Stay::OnRoad(id));
        }
    }

    fn trade(&mut self, land: Homeland) {
        let here = self.land(land);
        let others = Homeland::ALL.into_iter().filter(|l| *l != land);
        let offers = others.filter_map(|to| {
            let coming = self.road.under_way.iter().filter(|j| j.to == to);
            let coming = coming.filter(|j| matches!(j.load, Load::Caravan { .. }));
            let coming = coming.map(|j| j.food).sum();
            Some((to, offer(here, self.land(to), coming)?))
        });
        // Of equals the first.
        let better = |a: (Homeland, Offer), b: (Homeland, Offer)| {
            if b.1.gain > a.1.gain { b } else { a }
        };
        let Some((to, offer)) = offers.reduce(better) else {
            return;
        };
        let days = days_now(here, self.land(to));
        let (event, food) = self.lands[land as usize].send_caravan(to, days, &offer);
        let now = self.tick();
        self.road.begin(Journey {
            id: 0,
            from: land,
            to,
            set_out: now,
            arrives: now + days * DAY,
            event,
            food,
            money: 0,
            load: Load::Caravan { ask: offer.ask },
        });
    }

    /// Whoever lost somebody in another land hears of it. Of a couple only the
    /// survivor's entry changes: the dead stay married, and the partner they name may
    /// long have married somebody else.
    fn word_of_the_dead(&mut self) {
        for land in Homeland::ALL {
            let entries = self.land(land).people.iter().filter(|p| p.is_alive());
            let bereft = entries.filter(|p| {
                let partner = p.partner.map(|partner| self.identity(land, partner));
                let found = partner.and_then(|who| self.find(who));
                found.is_some_and(|f| f.person().is_dead())
            });
            let bereft: Vec<PersonId> = bereft.map(|p| p.id).collect();
            for id in bereft {
                self.lands[land as usize].people[id.index()].partner = None;
            }
            self.let_go_of_the_dead(land);
        }
    }

    /// Nobody goes on feeling for who has died in another land.
    fn let_go_of_the_dead(&mut self, land: Homeland) {
        let world = self.land(land);
        let Some(ties) = &world.ties else { return };
        let ends = ties.all().iter().flat_map(|t| [t.from, t.to]);
        let elsewhere: BTreeSet<PersonId> =
            ends.filter(|p| !world.person(*p).is_resident()).collect();
        let dead = elsewhere.into_iter().filter(|p| {
            let found = self.find(self.identity(land, *p));
            found
                .is_some_and(|f| !matches!(f, Found::In(l, _) if l == land) && f.person().is_dead())
        });
        let dead: Vec<PersonId> = dead.collect();
        if let Some(ties) = &mut self.lands[land as usize].ties {
            for person in dead {
                ties.drop_all_of(person);
            }
        }
    }
}

/// The seed of one land of a realm.
pub fn land_seed(seed: u64, land: Homeland) -> u64 {
    let mut h = blake3::Hasher::new();
    h.update(&seed.to_le_bytes());
    h.update(b"land");
    h.update(land.profile().name.as_bytes());
    let hash = h.finalize();
    let first = hash.as_bytes().first_chunk::<8>().expect("32 bytes");
    u64::from_le_bytes(*first)
}

impl World {
    /// Households whose people left at this tick, with the event of it.
    fn left_just_now(&self) -> Vec<(HouseholdId, EventId)> {
        let events = self.events.iter().rev();
        let mut left: Vec<_> = events
            .take_while(|e| e.tick == self.tick)
            .filter(|e| matches!(e.kind, EventKind::Left { .. }))
            .filter_map(|e| Some((e.household?, e.id)))
            // A few are called home on the same day.
            .filter(|(home, _)| !self.household(*home).is_resident())
            .collect();
        left.reverse();
        left
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::YEAR;
    use crate::names::Names;
    use crate::people::Status;

    /// Each people has names of its own. Who comes over the road keeps theirs, and
    /// whoever is born after it is called as people are there.
    #[test]
    fn every_land_calls_its_people_by_names_of_its_own() {
        let mut realm = Realm::found(7, Tradition::Living, Roads::Open);
        realm.advance(20 * YEAR);
        let mut strangers = 0;
        for world in realm.lands() {
            let own = Names::of(world.homeland);
            let mut natives = 0;
            for (n, person) in world.people.iter().enumerate() {
                let given = person.given.as_str();
                let here = own.female.contains(&given) || own.male.contains(&given);
                let event = world.events.get(person.origin).expect("an origin");
                let founder = n < world.census.founders as usize;
                let born_here = event.kind == EventKind::Born && event.people == [person.id];
                if founder || born_here {
                    natives += 1;
                    assert!(here, "{}: {}", world.homeland, person.name());
                }
                strangers += usize::from(!here);
            }
            assert!(natives > 200, "{}: {natives} natives", world.homeland);
        }
        assert!(strangers > 0, "nobody kept a name from another land");
    }

    /// Somebody's partner stays behind in another land and dies there. The one who
    /// left is told and may marry again, and stays married then, whatever name the
    /// dead still carry.
    #[test]
    fn the_word_of_a_death_reaches_the_partner_and_no_one_else() {
        let mut realm = Realm::found(1, Tradition::Living, Roads::Open);
        let (valley, desert) = (Homeland::Valley, Homeland::Desert);
        let couple = |world: &World| {
            let mut people = world.people.iter();
            let one = people.find(|p| p.partner.is_some()).expect("a couple");
            (one.id, one.partner.expect("a partner"))
        };
        let (_, stayed) = couple(realm.land(valley));
        let (left, other) = couple(realm.land(desert));
        let there = Identity {
            land: valley,
            id: stayed,
        };
        let home = realm.land(desert).person(left).household;
        let entry = realm.kin(desert as usize, there, home);
        let partner = |realm: &Realm, id: PersonId| realm.land(desert).person(id).partner;
        let people = &mut realm.lands[desert as usize].people;
        people[left.index()].partner = Some(entry);
        people[entry.index()].partner = Some(left);
        people[other.index()].partner = None;

        realm.word_of_the_dead();
        assert_eq!(partner(&realm, left), Some(entry), "nobody has died");

        realm.lands[valley as usize].people[stayed.index()].status = Status::Dead { at: 0 };
        realm.word_of_the_dead();
        assert_eq!(partner(&realm, left), None);

        let people = &mut realm.lands[desert as usize].people;
        people[left.index()].partner = Some(other);
        people[other.index()].partner = Some(left);
        realm.word_of_the_dead();
        assert_eq!(partner(&realm, left), Some(other));
        assert_eq!(partner(&realm, other), Some(left));
    }

    /// Two were close until one moved to another land and died there.
    #[test]
    fn nobody_keeps_a_tie_to_who_died_in_another_land() {
        let realm = Realm::found(1, Tradition::Living, Roads::Open);
        let mut realm = realm.with_ties(crate::Bonds::On);
        let (valley, desert) = (Homeland::Valley, Homeland::Desert);
        let died = Identity {
            land: valley,
            id: PersonId(0),
        };
        let home = realm.land(desert).person(PersonId(0)).household;
        let here = realm.kin(desert as usize, died, home);
        let ties = |realm: &Realm| realm.land(desert).ties.as_ref().expect("bound").all().len();
        let own = realm.lands[desert as usize].ties.as_mut().expect("bound");
        own.add(PersonId(0), here, 500, EventId(0), 0);
        own.add(here, PersonId(0), 500, EventId(0), 0);
        own.add(PersonId(0), PersonId(9), 500, EventId(0), 0);
        realm.word_of_the_dead();
        assert_eq!(ties(&realm), 3, "nobody has died");
        realm.lands[valley as usize].people[0].status = Status::Dead { at: 0 };
        realm.word_of_the_dead();
        assert_eq!(ties(&realm), 1);
    }
}
