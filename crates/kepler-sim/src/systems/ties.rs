//! Ties: how people come to mean something to each other, and to hate each other.
//!
//! Owns `world.ties`. Runs daily, last of all, and does nothing in a world founded
//! without ties. No dice are thrown, but for what happened while nobody looked: every
//! change has an event of this log for a cause, which both lived through.
//! - Greeting. Whoever is new gets a temperament from the seed and the parents, and
//!   ties to parents, children, brothers and sisters in the house.
//! - Hearing. Each new event of the log is looked at once:
//!   - A household that moves in gets to know those next door.
//!   - The harvest, a season of hunting, fishing or herding and a finished work bring
//!     those closer who worked side by side: people of one trade next to each other in
//!     age, those who built in the same weeks, and the unmarried with somebody of
//!     about their age whom they could marry. Who works in the workshops or the
//!     woods has no harvest; they grow closer in the same way once a year, because of
//!     the event that made the later of them one of the trade.
//!   - `HouseholdShort`: its head asks up to two houses for food, the dearest first,
//!     else those with most in the pantry and next door. The one asked shares or
//!     refuses by what they feel, their temper, what they have and how the store
//!     stands. What is given goes from pantry to pantry. The proud ask only those
//!     close to them. A generous enemy gives unasked.
//!   - `HouseBurned`: another house takes them in.
//!   - `Married`: who loved one of the two and was not chosen resents the other.
//!   - `Died` of hunger: the closest kin blame who refused the house food that year.
//!   - `IdeaPassedOver`: who was not listened to resents who was.
//! - Naming. `Befriended`, `FellInLove` and `FellOut` are logged as a tie passes a
//!   mark, and cite what it was that did it and how the two had met. Of all they are
//!   close to, people call one a friend.
//! - Feuds. A grudge deep enough is declared (`FeudBegan`) and is then a matter of
//!   two houses, each in one feud at a time. When who carries it dies or leaves, a
//!   child in the village takes it up, or a brother or sister if there is none. It ends by a wedding between the houses, unless
//!   a stubborn parent casts the child out instead; by hunger or fire that struck both;
//!   by help in need; and when nobody is left to carry it. The stubborn accept
//!   neither help nor a common hardship as a reason.
//! - Fading. What nothing renews fades by two points a month.
//!
//! `approximate`: a feud is no violence. Who sleeps at another's after a fire is told
//! and changes what they feel; where they are at night is not simulated.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::clock::{DAY, MONTH, Tick, YEAR, is_due};
use crate::dice::Dice;
use crate::events::{DeathReason, Event, EventKind, FeudEnd, FoodSource};
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::ledger::Food;
use crate::people::{Occupation, Person};
use crate::systems::{System, demography};
use crate::ties::{
    Bonds, FEUD_AT, FRIENDS_AT, Feud, GRUDGE_AT, LOVE_AT, PROUD_FEUD_AT, TieKind, Ties, Trait,
};
use crate::valley::Valley;
use crate::world::{StoreBand, World};

// What events are worth, in points of warmth.
/// Parent and child, husband and wife.
const CLOSEST: i32 = 600;
const SIBLING: i32 = 400;
const NEXT_DOOR: i32 = 120;
const A_YEAR_OF_WORK: i32 = 100;
const BUILT_TOGETHER: i32 = 120;
const COURTING_UNTIL: i32 = 30;
const WEDDED: i32 = 300;
const FED: i32 = 250;
const FEEDING: i32 = 80;
const SHELTERED: i32 = 300;
const SHELTERING: i32 = 150;
const LISTENED_TO: i32 = 80;
const REFUSED: i32 = 250;
const REFUSED_BY_KIN: i32 = 400;
const BEREFT: i32 = 600;
const OUTDONE: i32 = 450;
const PASSED_OVER: i32 = 450;
const DECLARED_UPON: i32 = 300;
/// What a child feels who takes up a feud or is cast out, and what is left of a
/// grudge once there is peace.
const HANDED_DOWN: i32 = -450;
const AFTER_PEACE: i32 = -100;

const ADULT_AGE: i32 = 18;
/// From here on the next of age speaks for a house.
const ELDER_AGE: i32 = 70;
const GROWN: i32 = 14;

// Asking for food.
const ASKS: usize = 2;
/// Least time between two times that one house asks.
const ASKS_AGAIN: Tick = 3 * MONTH;
/// Days of food in a pantry from which others ask for some, tenths.
const HAS_SOME: i64 = 20;
const NEIGHBOUR_ASKED: i32 = 40;
/// Nobody asks any more where so many have asked within a month.
const DOOR_OPEN_TO: usize = 5;
/// Coldness at which nobody asks any more, and warmth from which the proud do.
const TOO_COLD: i32 = -200;
const PROUD_ASKS: i32 = 200;
/// What it takes to say yes: the sum of what they feel, 300 for the generous, 5 for
/// each tenth of a day in the pantry above four days, less for a store that runs out.
const SAYS_YES: i32 = 100;
const FOR_GENEROUS: i32 = 300;
const KEEPS_DAYS: i64 = 40;
const STORE_LOW: i32 = 150;
const STORE_EMPTY: i32 = 300;
/// Part of the pantry that is given at most, and how many days of need.
const GIVES_PART: i64 = 3;
const GIVES_DAYS: i64 = 3;
/// Who starved within this time of a refusal might have lived.
const BLAMED_FOR: Tick = YEAR;
const MOURNERS: usize = 2;
const FULL_HOUSE: usize = 10;

// What `catch_up` cannot know from what is told, as often as in villages that were
// watched: 8 of them for 45 years, 1,905 weddings and 262 grudges.
/// Share of the couples who loved each other before they married.
const WED_FOR_LOVE: f64 = 0.12;
/// Quarrels that somebody who is grown begins in a thousand years.
const QUARRELS: i64 = 2;

pub struct TiesSystem;

impl World {
    /// Give the people of a world that begins ties, or none.
    pub(crate) fn bind(&mut self, bonds: Bonds) {
        self.ties = match bonds {
            Bonds::Off => None,
            Bonds::On => {
                let valley = Valley::generate_in(self.homeland, self.seed);
                Some(Ties::founded(&valley))
            }
        };
    }

    pub(crate) fn bonds(&self) -> Bonds {
        match self.ties {
            None => Bonds::Off,
            Some(_) => Bonds::On,
        }
    }
}

impl System for TiesSystem {
    const NAME: &'static str = "ties";
    const PERIOD: Tick = DAY;

    fn run(world: &mut World) {
        let Some(ties) = world.ties.take() else {
            return;
        };
        let mut village = Village {
            world,
            ties,
            then: None,
        };
        village.greet();
        while let Some(event) = village.next_event() {
            village.hear(&event);
        }
        if is_due(village.world.tick, MONTH) {
            village.share_hardship();
            village.fade();
        }
        let Village { world, ties, .. } = village;
        world.ties = Some(ties);
    }
}

/// What people came to mean to each other since `left`, while the village was only
/// counted: see [`crate::coarse`]. Whoever is new is greeted, and those who were here
/// go through the years once more by what is told of them, so that friends share what
/// both lived through and what nothing renewed has faded. The feuds there were are
/// still carried, or end with their houses.
///
/// `approximate`: who fell out over what the village built or ate is drawn by lot, and
/// so is which of the couples married for love.
pub(crate) fn catch_up(world: &mut World, left: Tick, looked: EventId) {
    let Some(ties) = world.ties.take() else {
        return;
    };
    let mut village = Village {
        world,
        ties,
        then: Some(left),
    };
    let couples = village.newly_wed();
    village.greet();
    for couple in couples {
        village.wed_unseen(couple);
    }
    let mut month = left - left.rem_euclid(MONTH) + MONTH;
    let told = village.world.events.len();
    let (mut quiet_since, mut owed) = (left, 0);
    while village.ties.heard < told
        && let Some(event) = village.next_event()
    {
        while month <= event.tick {
            village.fade();
            month += MONTH;
        }
        village.then = Some(event.tick);
        village.hear(&event);
        if matches!(
            event.kind,
            EventKind::IdeaCame { .. } | EventKind::GranaryLow { .. } | EventKind::GranaryEmpty
        ) {
            let time = event.tick - std::mem::replace(&mut quiet_since, event.tick);
            owed = village.quarrel(owed, time, event.id);
        }
    }
    while month <= village.world.tick {
        village.fade();
        month += MONTH;
    }
    village.settle_feuds(looked);
    village.meet_all();
    village.ties.heard = village.world.events.len();
    let Village { world, ties, .. } = village;
    world.ties = Some(ties);
}

/// The world with its ties taken out, so that both can change.
struct Village<'w> {
    world: &'w mut World,
    ties: Ties,
    /// When what is heard now happened, if that was while nobody looked.
    then: Option<Tick>,
}

impl Village<'_> {
    fn fade(&mut self) {
        let world = &*self.world;
        let at_home = |a: PersonId, b| world.person(a).household == world.person(b).household;
        self.ties.fade(world.tick, at_home);
    }

    /// Whether somebody was here, and grown, when it happened.
    fn was_there(&self, id: PersonId) -> bool {
        let Some(then) = self.then else {
            return true;
        };
        let person = self.person(id);
        let came = self.world.events.get(person.origin);
        person.age(then) >= GROWN && came.is_none_or(|e| e.tick <= then)
    }

    /// Over something that divided the village some fall out, as many as in the time
    /// since the last such thing. `owed` is what is left of one from then, and comes
    /// back.
    fn quarrel(&mut self, owed: i64, time: Tick, over: EventId) -> i64 {
        const ONE: i64 = 1_000 * YEAR;
        let grown = self.world.residents.iter().copied();
        let grown: Vec<PersonId> = grown.filter(|p| self.was_there(*p)).collect();
        let mut owed = owed + QUARRELS * time * grown.len() as i64;
        let mut dice = Dice::new(self.world.seed, "quarrels", i64::from(over.0));
        while owed >= ONE {
            owed -= ONE;
            if grown.is_empty() {
                continue;
            }
            let from = *dice.pick(&grown);
            let others = grown.iter().copied();
            let others: Vec<PersonId> = others
                .filter(|p| self.house(*p) != self.house(from))
                .collect();
            if !others.is_empty() {
                self.slight(from, *dice.pick(&others), PASSED_OVER, &[over]);
            }
        }
        owed
    }

    /// Couples who mean nothing to each other yet, as they married unseen.
    fn newly_wed(&self) -> Vec<[PersonId; 2]> {
        let couple = |a: &PersonId| Some([*a, self.person(*a).partner?]);
        let couples = self.world.residents.iter().filter_map(couple);
        let strangers = |[a, b]: &[PersonId; 2]| {
            let tie = self.ties.get(*a, *b).map(|t| t.kind);
            a < b && !matches!(tie, Some(TieKind::Kin | TieKind::Love))
        };
        couples.filter(strangers).collect()
    }

    fn wed_unseen(&mut self, [a, b]: [PersonId; 2]) {
        let now = self.world.tick;
        let why = self.person(a).origin.max(self.person(b).origin);
        self.make_kin(a, b, CLOSEST, why);
        let couple = i64::from(a.0);
        let loved = Dice::new(self.world.seed, "wed for love", couple).chance(WED_FOR_LOVE);
        let (kind, why) = if loved {
            let kind = EventKind::FellInLove { returned: true };
            (TieKind::Love, self.log(kind, &[why], [a, b]))
        } else {
            (TieKind::Kin, why)
        };
        for (from, to) in [(a, b), (b, a)] {
            if self.ties.get(from, to).map(|t| t.kind) != Some(TieKind::Kin) {
                self.ties.add(from, to, WEDDED, why, now);
            }
            self.ties.name(from, to, kind, why, now);
        }
    }

    /// A feud whose carrier is gone passes on or ends, and nobody keeps one up
    /// against their own roof.
    fn settle_feuds(&mut self, looked: EventId) {
        for n in 0..self.ties.feuds.len() {
            for side in 0..2 {
                let feud = self.ties.feuds[n];
                let carries = self.person(feud.heads[side]).is_resident();
                if feud.is_open() && !carries {
                    self.pass_on(feud.heads[side], looked);
                }
            }
            let feud = self.ties.feuds[n];
            let [one, other] = feud.heads.map(|h| self.house(h));
            if feud.is_open() && one == other {
                self.make_peace(n, FeudEnd::Gift, &[looked]);
            }
        }
    }

    /// Those next door to each other know each other since both are here.
    fn meet_all(&mut self) {
        let homes = self.world.resident_households().map(|h| h.id);
        for home in homes.collect::<Vec<_>>() {
            for other in self.next_door(home) {
                if let (Some(a), Some(b)) = (self.head(home), self.head(other))
                    && a != b
                    && self.ties.get(a, b).is_none()
                {
                    let why = self.joined(a).max(self.joined(b));
                    self.warm(a, b, NEXT_DOOR, why);
                }
            }
        }
    }

    fn next_event(&mut self) -> Option<Event> {
        let event = self.world.events.get(EventId(self.ties.heard as u32))?;
        self.ties.heard += 1;
        Some(event.clone())
    }

    fn person(&self, id: PersonId) -> &Person {
        self.world.person(id)
    }

    fn house(&self, id: PersonId) -> HouseholdId {
        self.person(id).household
    }

    fn age(&self, id: PersonId) -> i32 {
        self.person(id).age(self.world.tick)
    }

    fn is(&self, id: PersonId, wanted: Trait) -> bool {
        self.ties.nature(id).is(wanted)
    }

    /// Who speaks for a house: the eldest who is grown and not old, else the eldest.
    fn head(&self, home: HouseholdId) -> Option<PersonId> {
        let members = self.world.household(home).members.iter().copied();
        members.min_by_key(|p| {
            let grown = (ADULT_AGE..=ELDER_AGE).contains(&self.age(*p));
            (!grown, self.person(*p).born, *p)
        })
    }

    fn log(&mut self, kind: EventKind, causes: &[EventId], who: [PersonId; 2]) -> EventId {
        let home = Some(self.house(who[0]));
        self.log_of(kind, causes, who, home)
    }

    fn log_of(
        &mut self,
        kind: EventKind,
        causes: &[EventId],
        who: [PersonId; 2],
        home: Option<HouseholdId>,
    ) -> EventId {
        let tick = self.world.tick;
        let approximate = self.then.is_some();
        self.world
            .events
            .push(tick, kind, causes, &who, home, approximate)
    }

    // ---- greeting ----------------------------------------------------------

    fn greet(&mut self) {
        self.ties.draw_natures(self.world);
        for n in self.ties.greeted..self.world.people.len() {
            let id = PersonId(n as u32);
            if !self.person(id).is_resident() {
                continue;
            }
            for other in self.world.household(self.house(id)).members.clone() {
                let (a, b) = (self.person(id), self.person(other));
                let close = demography::is_parent(a, b)
                    || demography::is_parent(b, a)
                    || a.partner == Some(other);
                let warmth = if close {
                    CLOSEST
                } else if demography::are_siblings(a, b) {
                    SIBLING
                } else {
                    continue;
                };
                // The later of their beginnings here is the first they both saw.
                let why = a.origin.max(b.origin);
                self.make_kin(id, other, warmth, why);
            }
        }
        self.ties.greeted = self.world.people.len();
    }

    fn make_kin(&mut self, a: PersonId, b: PersonId, warmth: i32, why: EventId) {
        let now = self.world.tick;
        for (from, to) in [(a, b), (b, a)] {
            if self.ties.get(from, to).is_none() {
                self.ties.add(from, to, warmth, why, now);
                self.ties.name(from, to, TieKind::Kin, why, now);
            }
        }
    }

    // ---- hearing -----------------------------------------------------------

    fn hear(&mut self, event: &Event) {
        let trade = |source: FoodSource| match source {
            FoodSource::Game => Some(Occupation::Hunter),
            FoodSource::Fish => Some(Occupation::Fisher),
            FoodSource::Herd => Some(Occupation::Herder),
            FoodSource::Nuts | FoodSource::Dates => None,
        };
        match (&event.kind, event.household) {
            (EventKind::Founding, _) => {
                let homes = self.world.resident_households().map(|h| h.id);
                for home in homes.collect::<Vec<_>>() {
                    self.meet_neighbours(home, event.id);
                }
            }
            (
                EventKind::Arrived { .. } | EventKind::Returned { .. } | EventKind::Settled { .. },
                Some(home),
            ) => self.meet_neighbours(home, event.id),
            (EventKind::HarvestDone { .. }, _) => {
                self.worked(Occupation::Farmer, Some(event.id));
                self.worked(Occupation::Crafter, None);
                self.worked(Occupation::Woodcutter, None);
            }
            (EventKind::FoodWon { source, .. }, _) if self.first_of_year(event) => {
                if let Some(trade) = trade(*source) {
                    self.worked(trade, Some(event.id));
                }
            }
            (EventKind::WorkFinished { .. }, _) => self.built(event.id),
            (EventKind::HouseholdShort { .. }, Some(home)) => self.ask(home, event.id),
            (EventKind::HouseBurned, Some(home)) => self.shelter(home, event.id),
            (EventKind::TakenIn, Some(home)) => self.taken_in(home, event),
            (EventKind::Married, _) => self.wedding(event),
            (EventKind::Died { reason, .. }, _) => {
                let starved = matches!(reason, DeathReason::Starvation | DeathReason::Weakness);
                for dead in &event.people {
                    self.pass_on(*dead, event.id);
                    if starved {
                        self.blame(*dead, event);
                    }
                    self.ties.drop_all_of(*dead);
                }
            }
            (EventKind::Left { .. }, _) => {
                for gone in &event.people {
                    self.pass_on(*gone, event.id);
                }
            }
            (EventKind::IdeaCame { .. }, _) => self.listened_to(event),
            (EventKind::IdeaPassedOver { .. }, _) => {
                if let [passed, followed] = event.people[..] {
                    self.slight(passed, followed, PASSED_OVER, &[event.id]);
                }
            }
            _ => {}
        }
    }

    /// The nearest houses that are lived in, of the two next door.
    fn next_door(&self, home: HouseholdId) -> Vec<HouseholdId> {
        let plot = self.world.household(home).plot;
        let near = plot.and_then(|p| self.ties.next_door.get(p as usize));
        let lives_at = |plot: &u32| {
            let mut homes = self.world.resident_households();
            homes.find(|h| h.plot == Some(*plot)).map(|h| h.id)
        };
        near.into_iter().flatten().filter_map(lives_at).collect()
    }

    fn meet_neighbours(&mut self, home: HouseholdId, why: EventId) {
        for other in self.next_door(home) {
            if let (Some(a), Some(b)) = (self.head(home), self.head(other))
                && a != b
                && self.ties.get(a, b).is_none()
                && self.was_there(a)
                && self.was_there(b)
            {
                self.warm(a, b, NEXT_DOOR, why);
            }
        }
    }

    /// Whether this is the first season of the source in its calendar year.
    fn first_of_year(&self, event: &Event) -> bool {
        let EventKind::FoodWon { source, .. } = event.kind else {
            return false;
        };
        let year = event.tick.div_euclid(YEAR);
        let before = self.world.events.iter().take(event.id.index()).rev();
        let mut this_year = before.take_while(|e| e.tick.div_euclid(YEAR) == year);
        !this_year.any(|e| matches!(e.kind, EventKind::FoodWon { source: s, .. } if s == source))
    }

    /// Those of one trade next to each other in age worked side by side this year.
    fn worked(&mut self, trade: Occupation, why: Option<EventId>) {
        let of_trade = |p: &&PersonId| self.person(**p).occupation == trade;
        let hands = self.world.residents.iter().filter(of_trade).copied();
        let hands: Vec<PersonId> = hands.filter(|p| self.was_there(*p)).collect();
        self.side_by_side(&hands, A_YEAR_OF_WORK, why);
    }

    /// Those who went to the building site in the same weeks, see `works::Crew`.
    fn built(&mut self, why: EventId) {
        const SHIFTS: u32 = 4;
        for shift in 0..SHIFTS {
            let on_site = |p: &&PersonId| {
                let trade = self.person(**p).occupation;
                p.0 % SHIFTS == shift
                    && matches!(trade, Occupation::Crafter | Occupation::Woodcutter)
            };
            let hands = self.world.residents.iter().filter(on_site).copied();
            let hands: Vec<PersonId> = hands.filter(|p| self.was_there(*p)).collect();
            self.side_by_side(&hands, BUILT_TOGETHER, Some(why));
        }
    }

    fn side_by_side(&mut self, hands: &[PersonId], warmth: i32, why: Option<EventId>) {
        for (n, a) in hands.iter().enumerate() {
            let home = self.house(*a);
            let next = hands[n + 1..].iter().take(3);
            let Some(b) = next.copied().find(|b| self.house(*b) != home) else {
                continue;
            };
            let why = why.unwrap_or_else(|| self.joined(*a).max(self.joined(b)));
            self.warm(*a, b, warmth, why);
        }
        self.court(hands, warmth, why);
    }

    /// The unmarried look for each other: each is by the side of the nearest in age
    /// who is nobody's yet and might one day be theirs.
    fn court(&mut self, hands: &[PersonId], warmth: i32, why: Option<EventId>) {
        let free = |p: &&PersonId| {
            let old = self.age(**p) > COURTING_UNTIL;
            !old && self.person(**p).partner.is_none()
        };
        let mut free: Vec<PersonId> = hands.iter().filter(free).copied().collect();
        while !free.is_empty() {
            let a = free.remove(0);
            let world = &*self.world;
            let suits =
                |b: &PersonId| demography::matches(world, world.person(a), world.person(*b));
            // Who has begun something goes on with it.
            let dearest = (0..free.len()).filter(|n| suits(&free[*n]));
            let dearest = dearest.max_by_key(|n| {
                let known = self.ties.warmth(a, free[*n]);
                (known, Reverse(*n))
            });
            if let Some(b) = dearest.map(|n| free.remove(n)) {
                let why = why.unwrap_or_else(|| self.joined(a).max(self.joined(b)));
                self.warm(a, b, warmth, why);
            }
        }
    }

    /// Since when somebody has had their trade here.
    fn joined(&self, id: PersonId) -> EventId {
        let log = self.world.events.history(id).iter().rev();
        let mut log = log.filter_map(|e| self.world.events.get(*e));
        let joined = log.find(|e| {
            matches!(
                e.kind,
                EventKind::CameOfAge { .. }
                    | EventKind::Arrived { .. }
                    | EventKind::Returned { .. }
                    | EventKind::Settled { .. }
            )
        });
        joined.map_or(self.person(id).origin, |e| e.id)
    }

    fn taken_in(&mut self, home: HouseholdId, event: &Event) {
        let now = self.world.tick;
        let hosts = self.world.household(home).members.iter().copied();
        let hosts = hosts.filter(|p| !event.people.contains(p));
        let Some(host) = hosts.min_by_key(|p| (self.age(*p) < ADULT_AGE, self.person(*p).born))
        else {
            return;
        };
        for guest in &event.people {
            self.ties.add(*guest, host, SHELTERED, event.id, now);
            self.ties.add(host, *guest, FEEDING, event.id, now);
        }
        // Enemies under one roof.
        if let Some(n) = self.ties.feud_between(self.world, home, home) {
            self.make_peace(n, FeudEnd::Gift, &[event.id]);
        }
    }

    /// Whose idea was followed thanks whoever stood behind them most.
    fn listened_to(&mut self, event: &Event) {
        let Some(who) = event.people.first().copied() else {
            return;
        };
        let home = self.house(who);
        let behind = self.ties.all().iter().filter(|t| {
            let grown = self.person(t.from).occupation != Occupation::Child;
            t.to == who && t.warmth > 0 && grown && self.house(t.from) != home
        });
        let behind = behind.filter(|t| self.person(t.from).is_resident());
        if let Some(most) = behind.max_by_key(|t| (t.warmth, Reverse(t.from))).copied() {
            self.warm(who, most.from, LISTENED_TO, event.id);
        }
    }

    // ---- warmth ------------------------------------------------------------

    /// Two people have grown closer.
    fn warm(&mut self, a: PersonId, b: PersonId, by: i32, why: EventId) {
        let now = self.world.tick;
        self.ties.add(a, b, by, why, now);
        self.ties.add(b, a, by, why, now);
        self.name_warmth(a, b, why);
    }

    fn name_warmth(&mut self, a: PersonId, b: PersonId, why: EventId) {
        let now = self.world.tick;
        let (Some(there), Some(back)) = (self.ties.get(a, b), self.ties.get(b, a)) else {
            return;
        };
        let (there, back) = (*there, *back);
        let both = there.warmth.min(back.warmth);
        let bound = |k: TieKind| matches!(k, TieKind::Kin | TieKind::Love | TieKind::Grudge);
        if bound(there.kind) && bound(back.kind) {
            return;
        }
        let causes = [why, there.met];
        let world = &*self.world;
        let (one, other) = (world.person(a), world.person(b));
        let may_love = both >= LOVE_AT
            && demography::may_marry(world, one)
            && demography::may_marry(world, other)
            && demography::matches(world, one, other);
        let has = |p: PersonId, kind: TieKind| {
            let mut ties = self.ties.of(p).iter();
            ties.any(|t| t.kind == kind && world.person(t.to).is_resident())
        };
        let loves = |p: PersonId| has(p, TieKind::Love);
        // Many grow close; only one at a time is called their friend, or the log would
        // hold little else.
        let befriend = both >= FRIENDS_AT
            && (there.kind, back.kind) == (TieKind::Known, TieKind::Known)
            && !has(a, TieKind::Friend)
            && !has(b, TieKind::Friend);
        if may_love && !(loves(a) && loves(b)) {
            let returned = !loves(a) && !loves(b);
            let (from, to) = if loves(a) { (b, a) } else { (a, b) };
            let event = self.log(EventKind::FellInLove { returned }, &causes, [from, to]);
            self.ties.name(from, to, TieKind::Love, event, now);
            if returned {
                self.ties.name(to, from, TieKind::Love, event, now);
            }
        } else if befriend {
            let event = self.log(EventKind::Befriended, &causes, [a, b]);
            self.ties.name(a, b, TieKind::Friend, event, now);
            self.ties.name(b, a, TieKind::Friend, event, now);
        }
    }

    // ---- need --------------------------------------------------------------

    /// Days of food in a pantry, tenths.
    fn days_in(&self, home: HouseholdId) -> i64 {
        let need = self.world.household_need(home).max(1);
        self.world.food.balance(Food::Pantry(home)) * 10 / need
    }

    fn asked_lately(&self, who: PersonId) -> bool {
        let log = self.world.events.history(who).iter().rev();
        let log = log.filter_map(|e| self.world.events.get(*e));
        let mut lately = log.take_while(|e| self.world.tick - e.tick < ASKS_AGAIN);
        lately.any(|e| {
            let asked = matches!(
                e.kind,
                EventKind::FoodShared { .. } | EventKind::FoodRefused
            );
            asked && e.people.get(1) == Some(&who)
        })
    }

    fn overrun(&self, home: HouseholdId) -> bool {
        let Some(head) = self.head(home) else {
            return true;
        };
        let log = self.world.events.history(head).iter().rev();
        let log = log.filter_map(|e| self.world.events.get(*e));
        let month = log.take_while(|e| self.world.tick - e.tick < MONTH);
        let asked = month.filter(|e| {
            let asked = matches!(
                e.kind,
                EventKind::FoodShared { .. } | EventKind::FoodRefused
            );
            asked && e.people.first() == Some(&head)
        });
        asked.count() >= DOOR_OPEN_TO
    }

    /// What a house feels for each other one it feels anything for.
    fn feelings(&self, home: HouseholdId) -> BTreeMap<HouseholdId, i32> {
        let mut felt: BTreeMap<HouseholdId, (i32, i32)> = BTreeMap::new();
        for p in &self.world.household(home).members {
            for tie in self.ties.of(*p) {
                let (cold, warm) = felt.entry(self.house(tie.to)).or_default();
                *cold = tie.warmth.min(*cold);
                *warm = tie.warmth.max(*warm);
            }
        }
        felt.into_iter().map(|(h, (c, w))| (h, c + w)).collect()
    }

    fn ask(&mut self, home: HouseholdId, short: EventId) {
        let Some(asker) = self.head(home) else {
            return;
        };
        if !self.world.household(home).is_resident() || self.asked_lately(asker) {
            return;
        }
        if self.enemy_gives(home, asker, short) {
            return;
        }
        let feelings = self.feelings(home);
        let near = self.next_door(home);
        let proud = self.is(asker, Trait::Proud);
        let mut could: Vec<(i32, Reverse<HouseholdId>)> = Vec::new();
        for other in self.world.resident_households() {
            if other.id == home || other.short.is_some() {
                continue;
            }
            let days = self.days_in(other.id);
            let felt = feelings.get(&other.id).copied().unwrap_or(0);
            let least = if proud { PROUD_ASKS } else { TOO_COLD };
            if days < HAS_SOME || felt < least || self.overrun(other.id) {
                continue;
            }
            let near = if near.contains(&other.id) {
                NEIGHBOUR_ASKED
            } else {
                0
            };
            could.push((felt + days as i32 + near, Reverse(other.id)));
        }
        could.sort_unstable_by_key(|c| Reverse(*c));
        for (_, Reverse(other)) in could.into_iter().take(ASKS) {
            if self.ties.feud_between(self.world, home, other).is_some() {
                continue;
            }
            if self.answer(other, home, asker, short) {
                return;
            }
        }
    }

    /// Somebody at feud with them who is generous helps without being asked.
    fn enemy_gives(&mut self, home: HouseholdId, asker: PersonId, short: EventId) -> bool {
        let Some(n) = self.ties.feud_of(self.world, home) else {
            return false;
        };
        let heads = self.ties.feuds[n].heads;
        let Some(enemy) = heads.into_iter().find(|h| self.house(*h) != home) else {
            return false;
        };
        let theirs = self.house(enemy);
        let able =
            self.world.household(theirs).short.is_none() && self.days_in(theirs) >= KEEPS_DAYS;
        if !able || !self.is(enemy, Trait::Generous) {
            return false;
        }
        let because = self.ties.feuds[n].latest;
        let shared = self.give(theirs, home, [enemy, asker], &[short, because]);
        self.reconcile(n, home, shared);
        true
    }

    /// Help in need ends a feud, unless who carries it for the house that was helped
    /// is stubborn.
    fn reconcile(&mut self, feud: usize, helped: HouseholdId, help: EventId) {
        let heads = self.ties.feuds[feud].heads;
        let head = heads.into_iter().find(|h| self.house(*h) == helped);
        if head.is_some_and(|h| !self.is(h, Trait::Stubborn)) {
            self.make_peace(feud, FeudEnd::Gift, &[help]);
        }
    }

    /// The house that is asked shares or refuses. `true` if it shares.
    fn answer(
        &mut self,
        asked: HouseholdId,
        home: HouseholdId,
        asker: PersonId,
        short: EventId,
    ) -> bool {
        let Some(giver) = self.head(asked) else {
            return false;
        };
        let (felt, tie) = self.ties.feeling(self.world, asked, home);
        let beyond = (self.days_in(asked) - KEEPS_DAYS) as i32 * 5;
        let store = match self.world.economy.store_band {
            StoreBand::Ample => 0,
            StoreBand::Low => -STORE_LOW,
            StoreBand::Empty => -STORE_EMPTY,
        };
        let generous = self.is(giver, Trait::Generous);
        let to_strangers = beyond + store + if generous { FOR_GENEROUS } else { 0 };
        let says_yes = to_strangers + felt >= SAYS_YES;
        let mut causes = vec![short];
        // The tie is a cause if they would have answered a stranger differently.
        if says_yes != (to_strangers >= SAYS_YES) {
            causes.extend(tie.map(|t| t.why));
        }
        if says_yes {
            self.give(asked, home, [giver, asker], &causes);
            return true;
        }
        if store < 0 {
            causes.push(self.world.economy.store_event);
        }
        let refused = self.log_of(EventKind::FoodRefused, &causes, [giver, asker], Some(home));
        let kin = self.ties.get(asker, giver).map(|t| t.kind) == Some(TieKind::Kin);
        let hurt = if kin { REFUSED_BY_KIN } else { REFUSED };
        self.slight(asker, giver, hurt, &[refused]);
        false
    }

    fn give(
        &mut self,
        from: HouseholdId,
        to: HouseholdId,
        [giver, asker]: [PersonId; 2],
        causes: &[EventId],
    ) -> EventId {
        let held = self.world.food.balance(Food::Pantry(from));
        let wanted = GIVES_DAYS * self.world.household_need(to);
        let grams = self.world.food.transfer(
            Food::Pantry(from),
            Food::Pantry(to),
            wanted.min(held / GIVES_PART),
        );
        let kind = EventKind::FoodShared { grams };
        let shared = self.log_of(kind, causes, [giver, asker], Some(to));
        let now = self.world.tick;
        self.ties.add(asker, giver, FED, shared, now);
        self.ties.add(giver, asker, FEEDING, shared, now);
        self.name_warmth(asker, giver, shared);
        shared
    }

    /// Who lost their house goes to people they are close to, else next door.
    fn shelter(&mut self, home: HouseholdId, burned: EventId) {
        let Some(guest) = self.head(home) else {
            return;
        };
        let feelings = self.feelings(home);
        let near = self.next_door(home);
        let burnt = |plot: Option<u32>| plot.is_some_and(|p| self.world.works.is_burnt(p));
        let homes = self.world.resident_households();
        let homes =
            homes.filter(|h| h.id != home && h.members.len() <= FULL_HOUSE && !burnt(h.plot));
        let best = homes.filter_map(|h| {
            let host = self.head(h.id)?;
            let felt = feelings.get(&h.id).copied().unwrap_or(0);
            let enemy = self.ties.feud_between(self.world, home, h.id).is_some();
            if (enemy || felt < TOO_COLD) && !self.is(host, Trait::Generous) {
                return None;
            }
            let near = if near.contains(&h.id) { 100 } else { 0 };
            let score = felt + near - 10 * h.members.len() as i32;
            Some((score, Reverse(h.id), host, felt))
        });
        let Some((_, Reverse(at), host, felt)) = best.max() else {
            return;
        };
        let mut causes = vec![burned];
        if felt > 0 {
            let (_, tie) = self.ties.feeling(self.world, home, at);
            causes.extend(tie.map(|t| t.why));
        }
        let taken = self.log_of(EventKind::Sheltered, &causes, [host, guest], Some(home));
        let now = self.world.tick;
        self.ties.add(guest, host, SHELTERED, taken, now);
        self.ties.add(host, guest, SHELTERING, taken, now);
        self.name_warmth(guest, host, taken);
        if let Some(n) = self.ties.feud_between(self.world, home, at) {
            self.reconcile(n, home, taken);
        }
    }

    // ---- grudges -----------------------------------------------------------

    /// `from` was wronged, or feels so, by `to`.
    fn slight(&mut self, from: PersonId, to: PersonId, by: i32, causes: &[EventId]) {
        if self.house(from) == self.house(to) || !self.person(to).is_resident() {
            return;
        }
        let by = if self.is(from, Trait::Proud) {
            by * 3 / 2
        } else {
            by
        };
        self.ties.add(from, to, -by, causes[0], self.world.tick);
        self.name_coldness(from, to, causes);
    }

    fn name_coldness(&mut self, from: PersonId, to: PersonId, causes: &[EventId]) {
        let Some(tie) = self.ties.get(from, to).copied() else {
            return;
        };
        if tie.warmth <= GRUDGE_AT && tie.kind != TieKind::Grudge {
            // How they met says little; what they were to each other a lot.
            let mut causes = causes.to_vec();
            if matches!(tie.kind, TieKind::Friend | TieKind::Love | TieKind::Kin) {
                causes.push(tie.why);
            }
            let event = self.log(EventKind::FellOut, &causes, [from, to]);
            let now = self.world.tick;
            self.ties.name(from, to, TieKind::Grudge, event, now);
        }
        let proud = self.is(from, Trait::Proud);
        if tie.warmth <= if proud { PROUD_FEUD_AT } else { FEUD_AT } {
            self.declare(from, to, causes[0]);
        }
    }

    fn declare(&mut self, from: PersonId, to: PersonId, last: EventId) {
        let world = &*self.world;
        let (one, other) = (world.person(from), world.person(to));
        let close = demography::is_parent(one, other)
            || demography::is_parent(other, one)
            || demography::are_siblings(one, other);
        let homes = [one.household, other.household];
        let busy = |h: HouseholdId| self.ties.feud_of(world, h).is_some();
        if close || self.age(from) < ADULT_AGE || homes.into_iter().any(busy) {
            return;
        }
        let mut causes: Vec<EventId> = self.ties.get(from, to).map(|t| t.why).into_iter().collect();
        causes.push(last);
        let now = self.world.tick;
        let began = self.log(EventKind::FeudBegan { with: homes[1] }, &causes, [from, to]);
        self.ties.feuds.push(Feud {
            heads: [from, to],
            first: [from, to],
            since: now,
            began,
            latest: began,
            ended: None,
        });
        self.ties.add(to, from, -DECLARED_UPON, began, now);
    }

    fn blame(&mut self, dead: PersonId, died: &Event) {
        let log = self.world.events.iter().rev();
        let mut year = log.take_while(|e| died.tick - e.tick < BLAMED_FOR);
        let refused =
            year.find(|e| e.kind == EventKind::FoodRefused && e.household == died.household);
        let refused = refused.and_then(|e| Some((e.id, *e.people.first()?)));
        let Some((refusal, refuser)) = refused else {
            return;
        };
        let kin = self.ties.of(dead).iter().filter(|t| {
            let kin = matches!(t.kind, TieKind::Kin | TieKind::Love);
            kin && self.person(t.to).is_resident() && self.age(t.to) >= GROWN
        });
        let mut kin: Vec<(i32, PersonId)> = kin.map(|t| (t.warmth, t.to)).collect();
        kin.sort_unstable_by_key(|(warmth, p)| (Reverse(*warmth), *p));
        for (_, mourner) in kin.into_iter().take(MOURNERS) {
            if mourner != refuser {
                self.slight(mourner, refuser, BEREFT, &[died.id, refusal]);
            }
        }
    }

    // ---- weddings ----------------------------------------------------------

    fn wedding(&mut self, event: &Event) {
        let [a, b] = event.people[..] else {
            return;
        };
        let now = self.world.tick;
        for (from, to) in [(a, b), (b, a)] {
            self.ties.add(from, to, WEDDED, event.id, now);
            let loved = self.ties.get(from, to).map(|t| t.kind) == Some(TieKind::Love);
            if !loved {
                self.ties.name(from, to, TieKind::Kin, event.id, now);
            }
        }
        let home = self.house(a);
        if self.world.household(home).founded == event.id {
            self.meet_neighbours(home, event.id);
        }
        self.outdo(a, b, event.id);
        let across = self.ties.feuds.iter().position(|f| {
            let of = |head: PersonId, p: PersonId| self.is_of(head, p);
            let [x, y] = f.heads;
            f.is_open() && (of(x, a) && of(y, b) || of(x, b) && of(y, a))
        });
        if let Some(n) = across {
            self.wed_across(n, a, b, event.id);
        }
    }

    /// Whether somebody is of the family of who carries a feud.
    fn is_of(&self, head: PersonId, p: PersonId) -> bool {
        let (h, p) = (self.person(head), self.person(p));
        h.id == p.id
            || demography::is_parent(h, p)
            || demography::is_parent(p, h)
            || demography::are_siblings(h, p)
    }

    /// Who loved one of the two and now cannot have them.
    fn outdo(&mut self, a: PersonId, b: PersonId, married: EventId) {
        let now = self.world.tick;
        let loves = self.ties.all().iter().filter(|t| t.kind == TieKind::Love);
        let lost = loves.filter(|t| {
            let of_one = [a, b].contains(&t.from);
            let for_one = [a, b].contains(&t.to);
            of_one != for_one
        });
        let lost: Vec<_> = lost.copied().collect();
        for tie in lost {
            if let Some(love) = self.ties.get_mut(tie.from, tie.to) {
                love.warmth /= 2;
            }
            self.ties
                .name(tie.from, tie.to, TieKind::Known, tie.met, now);
            let lover = self.person(tie.from);
            if ![a, b].contains(&tie.from) && lover.is_resident() && lover.partner.is_none() {
                let chosen = if tie.to == a { b } else { a };
                self.slight(tie.from, chosen, OUTDONE, &[married, tie.why]);
            }
        }
    }

    /// Love crossed a feud. It ends it, or a stubborn parent casts the child out.
    fn wed_across(&mut self, feud: usize, a: PersonId, b: PersonId, married: EventId) {
        let Feud { heads, latest, .. } = self.ties.feuds[feud];
        let mut cast_out = Vec::new();
        for head in heads {
            for child in [a, b] {
                let parent = demography::is_parent(self.person(head), self.person(child));
                if parent && self.is(head, Trait::Stubborn) && self.house(head) != self.house(child)
                {
                    cast_out.push((head, child));
                }
            }
        }
        if cast_out.is_empty() {
            self.make_peace(feud, FeudEnd::Marriage, &[married]);
            return;
        }
        for (parent, child) in cast_out {
            self.turn_cold(parent, child, married);
            let event = self.log(EventKind::FellOut, &[married, latest], [parent, child]);
            let now = self.world.tick;
            self.ties.name(parent, child, TieKind::Grudge, event, now);
        }
    }

    /// Let nothing but coldness be left.
    fn turn_cold(&mut self, from: PersonId, to: PersonId, why: EventId) {
        let too_warm = self.ties.warmth(from, to) - HANDED_DOWN;
        if too_warm > 0 {
            self.ties.add(from, to, -too_warm, why, self.world.tick);
        }
    }

    // ---- feuds -------------------------------------------------------------

    /// Somebody died or left. A child takes up the feud they carried.
    fn pass_on(&mut self, gone: PersonId, why: EventId) {
        let carried = |f: &Feud| f.is_open() && f.heads.contains(&gone);
        let carried: Vec<usize> = (0..self.ties.feuds.len())
            .filter(|n| carried(&self.ties.feuds[*n]))
            .collect();
        for n in carried {
            let Feud { heads, latest, .. } = self.ties.feuds[n];
            let side = usize::from(heads[1] == gone);
            let other = heads[1 - side];
            let home = self.house(gone);
            let children = self.world.residents.iter().copied().filter(|c| {
                demography::is_parent(self.person(gone), self.person(*c))
                    && self.house(*c) != self.house(other)
            });
            let heir = children.min_by_key(|c| {
                let grown = self.age(*c) >= GROWN;
                (!grown, self.house(*c) != home, self.person(*c).born, *c)
            });
            // Who has no child is avenged by a brother or a sister.
            let heir = heir.or_else(|| {
                let siblings = self.world.residents.iter().copied().filter(|s| {
                    demography::are_siblings(self.person(gone), self.person(*s))
                        && self.age(*s) >= GROWN
                        && self.house(*s) != self.house(other)
                });
                siblings.min_by_key(|s| (self.house(*s) != home, self.person(*s).born, *s))
            });
            let Some(heir) = heir else {
                self.make_peace(n, FeudEnd::HouseEnded, &[why]);
                continue;
            };
            let now = self.world.tick;
            let with = self.house(other);
            let taken = self.log(
                EventKind::FeudTakenUp { with },
                &[why, latest],
                [heir, other],
            );
            let feud = &mut self.ties.feuds[n];
            (feud.heads[side], feud.latest) = (heir, taken);
            self.turn_cold(heir, other, taken);
            self.ties.name(heir, other, TieKind::Grudge, taken, now);
        }
    }

    fn make_peace(&mut self, feud: usize, by: FeudEnd, because: &[EventId]) {
        let Feud { heads, latest, .. } = self.ties.feuds[feud];
        let homes = heads.map(|h| self.house(h));
        let mut causes = because.to_vec();
        causes.push(latest);
        let ended = self.log(EventKind::FeudEnded { with: homes[1], by }, &causes, heads);
        self.ties.feuds[feud].ended = Some(ended);
        let now = self.world.tick;
        let members = homes.map(|h| self.world.household(h).members.clone());
        for (from, to) in [(0, 1), (1, 0)] {
            for a in &members[from] {
                for b in &members[to] {
                    let tie = self.ties.get_mut(*a, *b);
                    if let Some(tie) = tie.filter(|t| t.warmth < AFTER_PEACE) {
                        tie.warmth = AFTER_PEACE;
                        self.ties.name(*a, *b, TieKind::Known, ended, now);
                    }
                }
            }
        }
    }

    /// Two houses at feud that both go hungry, or both lost their home, let it be.
    fn share_hardship(&mut self) {
        for n in 0..self.ties.feuds.len() {
            let feud = self.ties.feuds[n];
            if !feud.is_open() || feud.heads.iter().any(|h| self.is(*h, Trait::Stubborn)) {
                continue;
            }
            let homes = feud.heads.map(|h| self.world.household(self.house(h)));
            let burnt = |plot: Option<u32>| {
                let mut burnt = self.world.works.burnt.iter();
                burnt.find(|b| Some(b.plot) == plot).map(|b| b.event)
            };
            let hungry = homes.map(|h| h.short);
            let homeless = homes.map(|h| burnt(h.plot));
            let both = [hungry, homeless].into_iter().find_map(|struck| {
                let [Some(a), Some(b)] = struck else {
                    return None;
                };
                (a.min(b) > feud.latest).then_some([a, b])
            });
            if let Some(struck) = both {
                self.make_peace(n, FeudEnd::Hardship, &struck);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Homeland;
    use crate::customs::Tradition;
    use crate::ties::{Nature, goer};

    /// A village on its second day, its people greeted and nobody with a temper.
    fn village() -> World {
        let valley = Valley::generate_in(Homeland::Valley, 1);
        let mut world = World::found(1, &valley, Tradition::Living);
        world.bind(Bonds::On);
        world.advance(DAY + 1);
        let ties = world.ties.as_mut().expect("bound");
        ties.natures.fill(Nature::default());
        world
    }

    fn with<T>(world: &mut World, act: impl FnOnce(&mut Village) -> T) -> T {
        let ties = world.ties.take().expect("bound");
        let mut village = Village {
            world,
            ties,
            then: None,
        };
        let result = act(&mut village);
        let Village { world, ties, .. } = village;
        world.ties = Some(ties);
        result
    }

    /// The heads of two houses that are no kin.
    fn two_heads(v: &Village) -> [PersonId; 2] {
        let homes: Vec<HouseholdId> = v.world.resident_households().map(|h| h.id).collect();
        [homes[0], homes[5]].map(|h| v.head(h).expect("lived in"))
    }

    fn give_nature(v: &mut Village, who: PersonId, traits: &[Trait]) {
        v.ties.natures[who.index()] = Nature::of(traits);
    }

    #[test]
    fn the_generous_give_where_others_refuse() {
        for (traits, shares) in [(&[][..], false), (&[Trait::Generous][..], true)] {
            with(&mut village(), |v| {
                let [giver, asker] = two_heads(v);
                give_nature(v, giver, traits);
                let (from, to) = (v.house(giver), v.house(asker));
                // Two days of food: enough for themselves and little more.
                let held = v.world.food.balance(Food::Pantry(from));
                let keeps = 2 * v.world.household_need(from);
                let spare = (held - keeps).max(0);
                v.world
                    .food
                    .transfer(Food::Pantry(from), Food::Pantry(to), spare);
                let before = v.world.food.balance(Food::Pantry(to));
                assert_eq!(v.answer(from, to, asker, EventId(0)), shares);
                let after = v.world.food.balance(Food::Pantry(to));
                assert_eq!(after > before, shares);
            });
        }
    }

    #[test]
    fn the_proud_take_a_slight_harder() {
        let felt = [&[][..], &[Trait::Proud][..]].map(|traits| {
            with(&mut village(), |v| {
                let [a, b] = two_heads(v);
                give_nature(v, a, traits);
                v.slight(a, b, PASSED_OVER, &[EventId(0)]);
                (v.ties.warmth(a, b), v.ties.feuds.len())
            })
        });
        assert!(felt[1].0 < felt[0].0, "{felt:?}");
        assert_eq!([felt[0].1, felt[1].1], [0, 1]);
    }

    #[test]
    fn the_stubborn_accept_no_help_as_peace() {
        for (traits, open) in [(&[][..], false), (&[Trait::Stubborn][..], true)] {
            with(&mut village(), |v| {
                let [a, b] = two_heads(v);
                give_nature(v, b, traits);
                v.slight(a, b, 1000, &[EventId(0)]);
                assert_eq!(v.ties.feuds.len(), 1);
                v.reconcile(0, v.house(b), EventId(0));
                assert_eq!(v.ties.feuds[0].is_open(), open);
            });
        }
    }

    #[test]
    fn the_restless_leave_first() {
        let mut world = village();
        let could: Vec<PersonId> = world.residents.iter().copied().take(5).collect();
        assert_eq!(goer(&world, &could, could[1]), could[1]);
        let ties = world.ties.as_mut().expect("bound");
        ties.natures[could[3].index()] = Nature::of(&[Trait::Restless]);
        assert_eq!(goer(&world, &could, could[1]), could[3]);
    }

    /// A child who marries across a feud ends it, unless a stubborn parent casts
    /// them out.
    #[test]
    fn love_may_cross_a_feud() {
        for (traits, open) in [(&[][..], false), (&[Trait::Stubborn][..], true)] {
            with(&mut village(), |v| {
                let [_, b] = two_heads(v);
                let residents = v.world.residents.clone();
                let child = residents.iter().copied().find(|c| {
                    let parent = v.person(*c).mother;
                    parent.is_some_and(|p| v.house(p) != v.house(b))
                });
                let child = child.expect("a child");
                let parent = v.person(child).mother.expect("found by her");
                give_nature(v, parent, traits);
                v.slight(parent, b, 1000, &[EventId(0)]);
                assert_eq!(v.ties.feuds.len(), 1);
                // They have a home of their own by then.
                let own = v.house(b);
                v.world.people[child.index()].household = own;
                v.wed_across(0, child, b, EventId(0));
                assert_eq!(v.ties.feuds[0].is_open(), open);
                assert_eq!(v.ties.warmth(parent, child) < 0, open);
            });
        }
    }
}
