//! Faith: what people make of what they lived through.
//!
//! Owns [`crate::gods::Gods::faith`] and the favour that people give. Runs daily
//! after all systems of everyday life, so that it sees what the day brought, and
//! does nothing in a world without gods.
//!
//! - `seen`: which events of the day touched somebody, how hard, and how much each
//!   looked like the doing of a god. It never tells whose deed it was.
//! - Judging, here. People ask who did it, the more so the odder it was and the more
//!   they believe. Whom they name goes by whom they trust (for good) or fear (for
//!   bad), by whom they had just prayed to, and by whom it hit: a god looks after its
//!   own and strikes those of the other. They can be wrong, and nobody but the
//!   player ever learns it.
//! - Trust and fear move by what is credited, the more the closer it was. What
//!   nothing renews fades, and children take after their parents.
//! - `worship`: what they give for it. Trust brings prayer and thanks, fear brings
//!   offerings.

mod seen;
mod worship;

use std::collections::{BTreeMap, BTreeSet};

use crate::clock::{DAY, Tick, YEAR, is_due};
use crate::events::EventKind;
use crate::gods::{Beliefs, Change, Feeling, God, Verdict};
use crate::ids::{EventId, PersonId};
use crate::people::MAX;
use crate::systems::System;
use crate::world::World;
use seen::{Happening, Reach};

/// Whoever is younger has no opinion of gods.
const TALKS_AT: i32 = 4;
/// Until this age people learn what to believe from their parents.
const GROWN_AT: i32 = 14;

/// How often people find that they hold less of what nothing renewed, and children
/// take after their parents. Seldom, for each time some of them turn.
const DRIFT: Tick = YEAR;
/// Share of what they hold that is gone after a year in which nothing renewed it,
/// permille. Fear passes sooner than trust.
const FADES: [(Feeling, i32); 2] = [(Feeling::Trust, 90), (Feeling::Fear, 135)];
/// Part of the way to what their parents hold that children go in a year, permille.
const TAUGHT: i32 = 600;

/// What a thing that could not hit harder does to somebody whose house it hit, who
/// holds nothing yet, permille.
const THANKFUL: i32 = 210;
const AFRAID: i32 = 420;
/// Share of the trust in a god, or of the fear of it, that such a thing costs it.
const FORSAKEN: i32 = 350;
const CALMED: i32 = 200;
/// How much less it does to kin elsewhere, and to who only saw something good or
/// something terrible, permille.
const KIN: i32 = 600;
const PLEASED: i32 = 350;
const ALARMED: i32 = 550;

/// How many days people think of whom they last prayed to when something comes.
const PRAYER_LASTS: Tick = 12 * DAY;
/// What speaks for a god besides what they hold of it, on the same scale: prayer
/// today, and that it was aimed at a house that is wholly its own.
const PRAYED: i32 = 900;
const AIMED: i32 = 1300;
/// The same if it alone is known for such things: what they held the last few of the
/// same kind to be, in so many years.
const KNOWN_FOR: i32 = 800;
const KNOWN_BY: usize = 4;
const REMEMBERED: Tick = 20 * YEAR;
/// What speaks for a god of whom nobody holds anything.
const UNKNOWN: i32 = 60;

pub struct Faith;

impl System for Faith {
    const NAME: &'static str = "faith";
    const PERIOD: Tick = DAY;

    fn run(world: &mut World) {
        let Some(gods) = &world.gods else { return };
        let from = gods.judged;
        for happening in seen::since(world, from) {
            judge(world, &happening);
        }
        if is_due(world.tick, DRIFT) {
            drift(world);
        }
        worship::worship(world);
        // What was logged here is not news to who did it.
        let seen = world.events.len() as u32;
        if let Some(gods) = &mut world.gods {
            gods.judged = seen;
        }
        keep_watch(world);
    }
}

/// Everybody who is old enough to believe something and lives here.
fn talkers(world: &World) -> impl Iterator<Item = (PersonId, &Beliefs)> {
    let all = world.gods.iter().flat_map(|g| &g.faith);
    let old_enough = |p: PersonId| world.person(p).age(world.tick) >= TALKS_AT;
    all.map(|(p, b)| (*p, b))
        .filter(move |(p, _)| old_enough(*p))
}

/// Means over some people of what they hold of each god.
struct Voices {
    trust: [i32; 2],
    fear: [i32; 2],
    /// Of the feeling each has most of.
    devotion: i32,
}

impl Voices {
    fn of<'a>(people: impl Iterator<Item = &'a Beliefs>) -> Self {
        let (mut heads, mut trust, mut fear, mut devotion) = (0, [0; 2], [0; 2], 0);
        for held in people {
            heads += 1;
            for (n, faith) in held.iter().enumerate() {
                trust[n] += faith.trust;
                fear[n] += faith.fear;
            }
            let most = held.iter().map(|f| f.trust.max(f.fear)).max();
            devotion += most.unwrap_or(0);
        }
        let heads = heads.max(1);
        Self {
            trust: trust.map(|t| t / heads),
            fear: fear.map(|f| f / heads),
            devotion: devotion / heads,
        }
    }

    /// Whose people they are: more than nothing if of `god` rather than the other.
    fn side_with(&self, god: God) -> i32 {
        let (one, other) = (god as usize, god.other() as usize);
        (self.trust[one] + self.fear[one]) - (self.trust[other] + self.fear[other])
    }
}

/// Those a happening touched ask which god did it, and hold it to that one.
fn judge(world: &mut World, happening: &Happening) {
    let house = house_and_kin(world, happening);
    let everybody = happening.reach != Reach::House;
    if house.is_empty() && !everybody {
        return; // nobody is left to ask
    }
    let Some(god) = who_did_it(world, happening, &house) else {
        return;
    };
    let named: Vec<PersonId> = if everybody {
        Vec::new()
    } else {
        house.keys().copied().collect()
    };
    let verdict = if happening.good {
        Verdict::Thanks
    } else {
        Verdict::Blame
    };
    let Some(credited) = world.credit(happening.what, god, verdict, &named) else {
        return;
    };
    let far = match happening.reach {
        Reach::Village => MAX,
        Reach::Seen if happening.good => PLEASED,
        Reach::Seen => ALARMED,
        Reach::House => 0,
    };
    let mut changes = Vec::new();
    for (person, held) in talkers(world) {
        let near = house.get(&person).copied().unwrap_or(0).max(far);
        let hard = happening.hard * near / MAX;
        for (feeling, by) in moved(held, god, happening.good, hard) {
            changes.push(Change {
                person,
                god,
                feeling,
                by,
                why: Some(credited),
            });
        }
    }
    world.sway_all(&changes);
    if happening.good && everybody {
        worship::give_thanks(world, god, happening.hard, credited);
    }
}

/// What it does to somebody that they hold this god to it. Whoever is devoted to the
/// other god is hard to win, and nobody can trust or fear more than wholly.
fn moved(held: &Beliefs, god: God, good: bool, hard: i32) -> [(Feeling, i32); 2] {
    let (faith, other) = (&held[god as usize], &held[god.other() as usize]);
    let grows = |most: i32, from: i32, against: i32| {
        most * hard / MAX * (MAX - from) / MAX * (MAX - against / 2) / MAX
    };
    let shrinks = |part: i32, from: i32| -(from * part / MAX * hard / MAX);
    if good {
        [
            (Feeling::Trust, grows(THANKFUL, faith.trust, other.trust)),
            (Feeling::Fear, shrinks(CALMED, faith.fear)),
        ]
    } else {
        [
            (Feeling::Fear, grows(AFRAID, faith.fear, other.fear)),
            (Feeling::Trust, shrinks(FORSAKEN, faith.trust)),
        ]
    }
}

/// Which god they name, if any.
fn who_did_it(
    world: &World,
    happening: &Happening,
    house: &BTreeMap<PersonId, i32>,
) -> Option<God> {
    let gods = world.gods.as_ref()?;
    let village = Voices::of(talkers(world).map(|(_, b)| b));
    let inside = house.iter().filter(|(_, near)| **near == MAX);
    let inside = Voices::of(inside.filter_map(|(p, _)| gods.faith.get(p)));
    let asked = if happening.reach == Reach::House {
        &inside
    } else {
        &village
    };
    let mut dice = world.dice(&format!("who did {}", happening.what));
    // Doubters shrug at what believers wonder about, but not at a wonder.
    let doubt = (MAX - happening.odd) * (MAX - asked.devotion) / MAX;
    let wonders = happening.odd * (MAX - doubt) / MAX;
    if dice.unit() * f64::from(MAX) >= f64::from(wonders) {
        return None;
    }
    // What is good comes from whom they have just prayed to, and what is bad from the
    // one they have not.
    let mut prayed = prayed_lately(world);
    if !happening.good {
        prayed.reverse();
    }
    let known = known_for(world, happening.what);
    let speaks_for = |god: God| -> i64 {
        if gods.of(god).lost.is_some() {
            return 0;
        }
        let g = god as usize;
        let voice = |v: &Voices| {
            if happening.good {
                v.trust[g] + v.fear[g] / 4
            } else {
                v.fear[g] + (MAX - v.trust[g]) / 10
            }
        };
        let near = (2 * voice(asked) + voice(&village)) / 3;
        let aimed = if happening.aimed {
            // A god looks after its own, and strikes those of the other.
            let whose = if happening.good { god } else { god.other() };
            inside.side_with(whose).clamp(0, MAX) * AIMED / MAX
        } else {
            0
        };
        let signs = prayed[g] * PRAYED / MAX + known[g] * KNOWN_FOR / MAX + aimed;
        let sum = i64::from(UNKNOWN + near + signs);
        // They talk it over, so what many signs speak for wins more than its share.
        sum * sum
    };
    let [you, rival] = God::ALL.map(speaks_for);
    if you + rival == 0 {
        return None;
    }
    let drawn = dice.unit() * (you + rival) as f64;
    Some(if drawn < you as f64 {
        God::You
    } else {
        God::Rival
    })
}

/// How fresh the last prayer to each god is, permille.
fn prayed_lately(world: &World) -> [i32; 2] {
    let mut fresh = [0; 2];
    let events = world.events.iter().rev();
    for event in events.take_while(|e| world.tick - e.tick < PRAYER_LASTS) {
        if let EventKind::Prayed { god, .. } = event.kind {
            let left = PRAYER_LASTS - (world.tick - event.tick);
            let left = (left * Tick::from(MAX) / PRAYER_LASTS) as i32;
            fresh[god as usize] = left.max(fresh[god as usize]);
        }
    }
    fresh
}

/// Which god they held to be behind things of this kind before, permille.
fn known_for(world: &World, what: EventId) -> [i32; 2] {
    let Some(what) = world.events.get(what) else {
        return [0; 2];
    };
    let mut by = [0; 2];
    let events = world.events.iter().rev();
    let remembered = events.take_while(|e| world.tick - e.tick < REMEMBERED);
    let same = remembered.filter_map(|e| match e.kind {
        EventKind::Credited { what: of, god, .. } => {
            let of = world.events.get(of)?;
            seen::alike(&of.kind, &what.kind).then_some(god)
        }
        _ => None,
    });
    for god in same.take(KNOWN_BY) {
        by[god as usize] += MAX / KNOWN_BY as i32;
    }
    by
}

/// How near something was to the people it was about and to their kin, permille.
fn house_and_kin(world: &World, happening: &Happening) -> BTreeMap<PersonId, i32> {
    let lives_here = |p: &PersonId| {
        let person = world.person(*p);
        person.is_resident() && person.age(world.tick) >= TALKS_AT
    };
    let about = &happening.people;
    let mut near = BTreeMap::new();
    if about.is_empty() {
        return near;
    }
    let of = |p: &PersonId| [world.person(*p).mother, world.person(*p).father];
    let parents: BTreeSet<PersonId> = about.iter().flat_map(of).flatten().collect();
    for p in world.residents.iter().filter(|p| lives_here(p)) {
        // Parents, children, brothers and sisters.
        let own = of(p).into_iter().flatten();
        let kin = parents.contains(p)
            || own
                .into_iter()
                .any(|o| about.contains(&o) || parents.contains(&o));
        if about.contains(p) {
            near.insert(*p, MAX);
        } else if kin {
            near.insert(*p, KIN);
        }
    }
    near
}

/// What nothing renews fades, and children take after their parents.
fn drift(world: &mut World) {
    let mut changes = Vec::new();
    for (person, held) in talkers(world) {
        let teachers = teachers(world, person);
        for god in God::ALL {
            for (feeling, share) in FADES {
                let has = held[god as usize].of(feeling);
                let (by, why) = if teachers.is_empty() {
                    (-(has * share / MAX).max(1), None)
                } else {
                    let theirs = teachers.iter().map(|(_, b)| b[god as usize].of(feeling));
                    let way = theirs.sum::<i32>() / teachers.len() as i32 - has;
                    let by = match way * TAUGHT / MAX {
                        0 => way.signum(),
                        by => by,
                    };
                    let why = (by > 0).then(|| passed_on(world, &teachers, god, feeling));
                    (by, why)
                };
                changes.push(Change {
                    person,
                    god,
                    feeling,
                    by,
                    why,
                });
            }
        }
    }
    world.sway_all(&changes);
    for god in God::ALL {
        let causes = moved_most(world, god);
        world.tell_of_faith(god, &causes);
    }
}

/// The parents of a child, if they live here, with what they hold.
fn teachers(world: &World, person: PersonId) -> Vec<(PersonId, &Beliefs)> {
    let child = world.person(person);
    if child.age(world.tick) >= GROWN_AT {
        return Vec::new();
    }
    let gods = world.gods.iter();
    let parents = gods.flat_map(|g| {
        let parents = [child.mother, child.father].into_iter().flatten();
        parents.filter_map(|p| Some((p, g.faith.get(&p)?)))
    });
    parents.collect()
}

/// Why whoever of them holds most does so. If that was in another land, all there is
/// to tell here is that they came.
fn passed_on(
    world: &World,
    teachers: &[(PersonId, &Beliefs)],
    god: God,
    feeling: Feeling,
) -> EventId {
    let held = teachers.iter().map(|(p, b)| (*p, &b[god as usize]));
    let most = held.max_by_key(|(_, f)| f.of(feeling));
    let (teacher, faith) = most.expect("only asked of who has parents here");
    let why = faith.why(feeling);
    if why.land == world.homeland {
        why.event
    } else {
        world.person(teacher).origin
    }
}

/// What made most people hold what they hold most of this god, up to three events.
fn moved_most(world: &World, god: God) -> Vec<EventId> {
    let mut heads: BTreeMap<EventId, usize> = BTreeMap::new();
    let faiths = world.gods.iter().flat_map(|g| g.faith.values());
    for faith in faiths.map(|b| &b[god as usize]) {
        let why = faith.why(faith.strongest());
        if why.land == world.homeland {
            *heads.entry(why.event).or_default() += 1;
        }
    }
    let mut heads: Vec<(EventId, usize)> = heads.into_iter().collect();
    // Of two that moved as many, the later.
    heads.sort_by_key(|(e, n)| std::cmp::Reverse((*n, *e)));
    let most: Vec<EventId> = heads.into_iter().take(3).map(|(e, _)| e).collect();
    if most.is_empty() {
        return vec![world.gods.as_ref().map_or(EventId(0), |g| g.of(god).told.2)];
    }
    most
}

/// A god is forgotten when nobody has believed in it for a year. Where roads lead
/// to other lands they have a say too: see [`crate::realm`].
fn keep_watch(world: &mut World) {
    let forgotten = world.watch_believers();
    for god in God::ALL {
        if forgotten[god as usize] && !world.on_a_road {
            world.forget_god(god);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{Date, MONTH};
    use crate::commands::{Command, Mark, act};
    use crate::customs::Tradition;
    use crate::gods::WithGods;
    use crate::homeland::Homeland;
    use crate::ledger::Food;
    use crate::sim::Sim;

    const FOUNDING: EventId = EventId(0);

    fn world(land: Homeland, seed: u64) -> World {
        Sim::found_among(land, seed, Tradition::Living, WithGods::On).into_world()
    }

    /// Whom each deed of the last day was credited to, if to anybody.
    fn credited(world: &World) -> Vec<(God, Verdict)> {
        let today = world.events.iter().rev();
        let today = today.take_while(|e| world.tick - e.tick < DAY);
        today
            .filter_map(|e| match e.kind {
                EventKind::Credited { god, verdict, .. } => Some((god, verdict)),
                _ => None,
            })
            .collect()
    }

    /// Everybody holds this of the player and this of the rival, no more.
    fn all_hold(world: &mut World, you: (i32, i32), rival: (i32, i32)) {
        for held in world.gods.as_mut().expect("gods").faith.values_mut() {
            for (faith, (trust, fear)) in held.iter_mut().zip([you, rival]) {
                (faith.trust, faith.fear) = (trust, fear);
            }
        }
    }

    #[test]
    fn nobody_can_tell_whose_deed_it_was() {
        let gift = Command::GiftGrain { tons: 9 };
        let mut named = [0; 2];
        for seed in 1..=30 {
            let founded = world(Homeland::Woods, seed);
            let home = founded.households[0].plot.expect("a home");
            for deed in [
                gift,
                Command::Strike {
                    at: Mark::Home(home),
                },
            ] {
                let [yours, its] = God::ALL.map(|god| {
                    let mut world = founded.clone();
                    act(&mut world, god, deed, &[FOUNDING]);
                    world.advance(DAY);
                    credited(&world)
                });
                assert!(!yours.is_empty(), "seed {seed}: nobody wondered at {deed}");
                assert_eq!(yours, its, "seed {seed}, {deed}");
                named[yours[0].0 as usize] += 1;
            }
        }
        // With nothing to go by, either.
        assert!(named.iter().all(|n| *n > 10), "{named:?}");
    }

    #[test]
    fn who_was_just_prayed_to_is_thanked_and_who_is_not_served_is_blamed() {
        let (mut thanked, mut blamed) = (0, 0);
        for seed in 1..=20 {
            let mut founded = world(Homeland::Valley, seed);
            all_hold(&mut founded, (400, 100), (400, 100));
            let mut helped = founded.clone();
            let (god, heads, favour) = (God::You, 9, 9);
            let prayer = EventKind::Prayed { god, heads, favour };
            helped.emit_favour(prayer, &[FOUNDING], &[], None);
            act(&mut helped, God::You, Command::GiftGrain { tons: 9 }, &[]);
            helped.advance(DAY);
            thanked += i32::from(credited(&helped).contains(&(God::You, Verdict::Thanks)));

            let home = founded.households[0].clone();
            for person in &home.members {
                let held = &mut founded.gods.as_mut().expect("gods").faith;
                let held = held.get_mut(person).expect("listed");
                (held[0].trust, held[1].trust) = (0, 900);
            }
            let at = Mark::Home(home.plot.expect("a home"));
            act(&mut founded, God::You, Command::Strike { at }, &[]);
            founded.advance(DAY);
            blamed += i32::from(credited(&founded).contains(&(God::You, Verdict::Blame)));
        }
        assert!(thanked >= 15 && blamed >= 15, "{thanked}, {blamed}");
    }

    #[test]
    fn trust_brings_prayer_and_fear_brings_food() {
        for (held, prays) in [((800, 0), true), ((0, 800), false)] {
            let mut world = world(Homeland::Snow, 2);
            all_hold(&mut world, held, (0, 0));
            for _ in 0..7 * 30 {
                let from = world.events.len();
                world.advance(DAY);
                for event in world.events.iter().skip(from) {
                    match event.kind {
                        EventKind::Prayed { god, .. } => {
                            assert!(prays && god == God::You);
                            // To the player at the turn of a month.
                            assert_eq!(Date::at(event.tick).day, 1);
                        }
                        EventKind::OfferingMade { god, grams, .. } => {
                            assert!(!prays && god == God::You);
                            let home = event.household.expect("whose it was");
                            assert!(world.household(home).short.is_none());
                            let left = world.food.balance(Food::Pantry(home));
                            assert!(left >= grams, "{home} gave what it needs");
                        }
                        _ => {}
                    }
                }
                assert_eq!(world.audit(), Vec::<String>::new());
            }
            let count = |of: fn(&EventKind) -> bool| {
                let all = world.events.iter();
                all.filter(|e| of(&e.kind)).count()
            };
            let prayers = count(|k| matches!(k, EventKind::Prayed { .. }));
            let offerings = count(|k| matches!(k, EventKind::OfferingMade { .. }));
            assert_eq!((prayers > 0, offerings > 0), (prays, !prays));
        }
    }

    #[test]
    fn a_prayer_in_need_that_nobody_hears_costs_trust() {
        let mut world = world(Homeland::Valley, 1);
        all_hold(&mut world, (600, 0), (0, 0));
        let need = world.emit(EventKind::GranaryEmpty, &[FOUNDING]);
        let month = |world: &mut World| {
            world.economy.store_band = crate::world::StoreBand::Empty;
            world.economy.store_event = need;
            world.tick += MONTH;
            worship::worship(world);
        };
        month(&mut world);
        let asked = world.events.iter().next_back().expect("a prayer").clone();
        assert!(matches!(
            asked.kind,
            EventKind::Prayed { god: God::You, .. }
        ));
        assert_eq!(asked.causes, [need]);
        month(&mut world);
        let gods = world.gods.as_ref().expect("gods");
        let (_, held) = talkers(&world).next().expect("somebody");
        assert!(held[0].trust < 600);
        assert_eq!(held[0].trust_why.event, asked.id);
        assert!(gods.of(God::You).held() > 0);
    }

    #[test]
    fn what_nothing_renews_fades_and_keeps_its_reason() {
        let mut world = world(Homeland::Valley, 1);
        all_hold(&mut world, (800, 500), (0, 0));
        let grown = |w: &World| {
            let old = talkers(w).find(|(p, _)| w.person(*p).age(w.tick) >= GROWN_AT);
            old.map(|(p, b)| (p, *b)).expect("a grown-up")
        };
        let (person, before) = grown(&world);
        drift(&mut world);
        let after = world.gods.as_ref().expect("gods").faith[&person];
        assert!(after[0].trust < before[0].trust && after[0].fear < before[0].fear);
        let share = |f: i32, was: i32| f * MAX / was;
        assert!(share(after[0].fear, 500) < share(after[0].trust, 800));
        assert_eq!(after[0].trust_why, before[0].trust_why);
        assert_eq!(after[1], before[1], "less than nothing cannot be held");
    }
}
