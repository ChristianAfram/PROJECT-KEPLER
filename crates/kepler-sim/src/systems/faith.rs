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
//!   own and strikes those of the other. Every house makes up its own mind, so a
//!   village can be divided over it. They can be wrong, and nobody but the
//!   player ever learns it.
//!   A god who does nothing and in whom hardly anybody believes is named by nobody
//!   else, or else a village that loves one god would make the silent one its devil.
//! - Trust and fear move by what is credited, the more the closer it was. A kindness
//!   of one god wins trust from the other, and so does a blow, from which the other
//!   did not guard them. What nothing renews fades, more slowly for who knows a story
//!   with that god in it, and children take after their parents.
//! - Who is lived in can decide to pray to a god or to turn away from it. Then they
//!   come to trust it, or cease to, and those close to them a little with them.
//! - `worship`: what they give for it. Trust brings prayer and thanks, fear brings
//!   offerings.

mod seen;
mod worship;

pub(super) use worship::goers;

use std::collections::{BTreeMap, BTreeSet};

use crate::clock::{DAY, Tick, YEAR, is_due};
use crate::events::{Event, EventKind, Far};
use crate::gods::{BELIEVES, Beliefs, Change, Feeling, God, Gods, Verdict};
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::life::Choice;
use crate::people::MAX;
use crate::systems::System;
use crate::systems::tales::Keepers;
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
const FADES: [(Feeling, i32); 2] = [(Feeling::Trust, 60), (Feeling::Fear, 135)];
/// Part of the way to what their parents hold that children go in a year, permille.
const TAUGHT: i32 = 600;

/// What a thing that could not hit harder does to somebody whose house it hit, who
/// holds nothing yet, permille.
const THANKFUL: i32 = 210;
const AFRAID: i32 = 420;
/// Share of the trust in a god, or of the fear of it, that such a thing costs it.
const FORSAKEN: i32 = 350;
const CALMED: i32 = 200;
/// Share of the trust in the other god that such a kindness wins over, and that a blow
/// costs it, for it did not guard them.
const WON_OVER: i32 = 120;
const UNGUARDED: i32 = 100;
/// So many have to name the same god for the village to have said it, percent. Else
/// both camps are named.
const CLEAR: usize = 67;
/// Fewest of the village that hold out against what all others say, percent.
const HOLD_OUT: usize = 20;
/// People get used to being given to, never to being struck: after so many kindnesses
/// of a god in a year the next one means half as much.
const USED_TO: i32 = 4;
/// How much less it does to kin elsewhere, and to who only saw something good or
/// something terrible, permille.
const KIN: i32 = 600;
const PLEASED: i32 = 350;
const ALARMED: i32 = 550;

/// Part of the way to whole trust that somebody goes who decides to pray, and to none who
/// turns away; and what their house and who is close to them go along, permille.
const RESOLVED: i32 = 600;
const TAKEN_ALONG: i32 = 200;
/// Warmth from which somebody is close enough for that.
const CLOSE: i32 = 300;

/// How many days people think of whom they last prayed to when something comes.
const PRAYER_LASTS: Tick = 12 * DAY;
/// What speaks for a god besides what they hold of it, on the same scale: prayer
/// today, and that it was aimed at a house that is wholly its own.
const PRAYED: i32 = 1500;
const AIMED: i32 = 1300;
/// The same if it alone is known for such things: what they held the last few of the
/// same kind to be, in so many years.
const KNOWN_FOR: i32 = 800;
const KNOWN_BY: usize = 4;
const REMEMBERED: Tick = 20 * YEAR;
/// How much odder a misfortune looks to people who wholly fear a god, permille.
const DREADED: i32 = 250;
/// What speaks for a god of whom nobody holds anything.
const UNKNOWN: i32 = 60;
/// A god in whom fewer than one in so many believe, and who did nothing here for so
/// long, is a tale: only who still holds with it thinks of it when something comes.
const FEW: usize = 10;
const SILENT: Tick = YEAR;

pub struct Faith;

impl System for Faith {
    const NAME: &'static str = "faith";
    const PERIOD: Tick = DAY;

    fn run(world: &mut World) {
        let Some(gods) = &world.gods else { return };
        let from = gods.judged;
        turn_as_decided(world, from);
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

/// What somebody has decided about a god since then moves them, and who is close.
fn turn_as_decided(world: &mut World, from: u32) {
    let news = world.events.iter().skip(from as usize);
    let decided = news.filter_map(|e| match e.kind {
        EventKind::Chosen {
            choice: Choice::Pray(god),
        } => Some((e.id, *e.people.first()?, god, true)),
        EventKind::Chosen {
            choice: Choice::TurnAway(god),
        } => Some((e.id, *e.people.first()?, god, false)),
        _ => None,
    });
    let decided: Vec<(EventId, PersonId, God, bool)> = decided.collect();
    for (chosen, who, god, prays) in decided {
        let home = world.person(who).household;
        let warmth = |p: PersonId| world.ties.as_ref().map_or(0, |t| t.warmth(p, who));
        let mut changes = Vec::new();
        for (person, held) in talkers(world) {
            let part = if person == who {
                RESOLVED
            } else if world.person(person).household == home || warmth(person) >= CLOSE {
                TAKEN_ALONG
            } else {
                continue;
            };
            let trust = held[god as usize].trust;
            let far = if prays { MAX - trust } else { -trust };
            changes.push(Change {
                person,
                god,
                feeling: Feeling::Trust,
                by: far * part / MAX,
                why: Some(chosen),
            });
        }
        world.sway_all(&changes);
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
    /// Whom they only fear they do not belong to.
    fn side_with(&self, god: God) -> i32 {
        self.trust[god as usize] - self.trust[god.other() as usize]
    }
}

/// Those a happening touched ask which god did it, and hold it to that one.
fn judge(world: &mut World, happening: &Happening) {
    if talkers(world).next().is_none() {
        return; // nobody here who could say anything
    }
    let house = house_and_kin(world, happening);
    let everybody = happening.reach != Reach::House;
    if house.is_empty() && !everybody {
        return; // nobody is left to ask
    }
    let camps = who_did_it(world, happening, &house);
    // What most say is what the village says.
    let first = usize::from(camps[1].len() > camps[0].len());
    let heads = camps[0].len() + camps[1].len();
    for god in [God::ALL[first], God::ALL[1 - first]] {
        let camp = &camps[god as usize];
        if !camp.is_empty() {
            let for_all = everybody && camp.len() * 100 >= heads * CLEAR;
            hold_to(world, happening, god, &house, (camp, heads), for_all);
        }
    }
}

/// Those of a camp, among so many who say something, hold it to this god. `for_all`:
/// theirs is what the village says.
fn hold_to(
    world: &mut World,
    happening: &Happening,
    god: God,
    house: &BTreeMap<PersonId, i32>,
    (camp, heads): (&[PersonId], usize),
    for_all: bool,
) {
    let verdict = if happening.good {
        Verdict::Thanks
    } else {
        Verdict::Blame
    };
    let before = kindnesses(world, god);
    let weight = if happening.good {
        happening.hard * USED_TO / (USED_TO + before)
    } else {
        happening.hard
    };
    let named = if for_all { &[] } else { camp };
    let Some(credited) = world.credit(happening.what, god, verdict, named) else {
        return;
    };
    let far = match happening.reach {
        Reach::Village => MAX,
        Reach::Seen if happening.good => PLEASED,
        Reach::Seen => ALARMED,
        Reach::House => 0,
    };
    let mut changes = Vec::new();
    for &person in camp {
        let Some(held) = world.gods.as_ref().and_then(|g| g.faith.get(&person)) else {
            continue;
        };
        let near = house.get(&person).copied().unwrap_or(0).max(far);
        let hard = weight * near / MAX;
        for (god, feeling, by) in moved(held, god, happening.good, hard) {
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
    if happening.good && happening.reach != Reach::House {
        let deed = worship::Kindness {
            hard: happening.hard,
            price: happening.price,
            before,
            credited,
        };
        worship::give_thanks(world, god, &deed, camp, heads);
    }
}

/// Whether the village holds a god to something, or a good part of it.
fn by_many(world: &World, credited: &Event) -> bool {
    let few = world.residents.len() * HOLD_OUT / 100;
    credited.people.is_empty() || credited.people.len() >= few
}

/// How often many thanked this god for something within a year.
fn kindnesses(world: &World, god: God) -> i32 {
    let lately = world.events.iter().rev();
    let lately = lately.take_while(|e| world.tick - e.tick < YEAR);
    let thanks = lately.filter(|e| {
        by_many(world, e)
            && matches!(e.kind, EventKind::Credited { god: by, verdict: Verdict::Thanks, .. } if by == god)
    });
    thanks.count() as i32
}

/// What it does to somebody that they hold this god to it. Nobody can trust or fear
/// more than wholly, and who is devoted to the other god is hard to win.
fn moved(held: &Beliefs, god: God, good: bool, hard: i32) -> [(God, Feeling, i32); 3] {
    let (faith, other) = (&held[god as usize], &held[god.other() as usize]);
    let part = |of: i32, share: i32| of * share / MAX * hard / MAX;
    let (trust, fear) = (Feeling::Trust, Feeling::Fear);
    if good {
        let doubts = MAX - other.trust / 2;
        [
            (god, trust, part(MAX - faith.trust, THANKFUL) * doubts / MAX),
            (god, fear, -part(faith.fear, CALMED)),
            (god.other(), trust, -part(other.trust, WON_OVER)),
        ]
    } else {
        let doubts = MAX - other.fear / 2;
        [
            (god, fear, part(MAX - faith.fear, AFRAID) * doubts / MAX),
            (god, trust, -part(faith.trust, FORSAKEN)),
            (god.other(), trust, -part(other.trust, UNGUARDED)),
        ]
    }
}

/// Who of them names which god. Nobody, if they do not take it for the doing of one.
fn who_did_it(
    world: &World,
    happening: &Happening,
    house: &BTreeMap<PersonId, i32>,
) -> [Vec<PersonId>; 2] {
    let mut camps = [Vec::new(), Vec::new()];
    let Some(gods) = world.gods.as_ref() else {
        return camps;
    };
    let village = Voices::of(talkers(world).map(|(_, b)| b));
    let inside = house.iter().filter(|(_, near)| **near == MAX);
    let inside = Voices::of(inside.filter_map(|(p, _)| gods.faith.get(p)));
    let only_house = happening.reach == Reach::House;
    let asked = if only_house { &inside } else { &village };
    let mut dice = world.dice(&format!("who did {}", world.unlived(happening.what)));
    // Doubters shrug at what believers wonder about, but not at a wonder.
    let dread = asked.fear[0].max(asked.fear[1]) * DREADED / MAX;
    let odd = happening.odd + if happening.good { 0 } else { dread };
    let odd = odd.min(MAX);
    let doubt = (MAX - odd) * (MAX - asked.devotion) / MAX;
    let wonders = odd * (MAX - doubt) / MAX;
    if dice.unit() * f64::from(MAX) >= f64::from(wonders) {
        return camps;
    }
    let signs = Signs::of(world, happening, &inside);
    if only_house {
        if let Some(god) = signs.name(gods, &inside, &village, dice.unit()) {
            camps[god as usize] = house.keys().copied().collect();
        }
        return camps;
    }
    // Every house makes up its own mind.
    let mut homes: BTreeMap<HouseholdId, Vec<(PersonId, &Beliefs)>> = BTreeMap::new();
    for (person, held) in talkers(world) {
        let home = world.person(person).household;
        homes.entry(home).or_default().push((person, held));
    }
    for members in homes.values() {
        let own = Voices::of(members.iter().map(|(_, held)| *held));
        if let Some(god) = signs.name(gods, &own, &village, dice.unit()) {
            camps[god as usize].extend(members.iter().map(|(p, _)| *p));
        }
    }
    // A few houses are talked round.
    let all = camps[0].len() + camps[1].len();
    if let Some(few) = (0..2).find(|n| camps[*n].len() * 100 < all * HOLD_OUT) {
        let round = std::mem::take(&mut camps[few]);
        camps[1 - few].extend(round);
    }
    for camp in &mut camps {
        camp.sort_unstable();
    }
    camps
}

/// What speaks for each god being behind something, for all to see.
struct Signs {
    good: bool,
    /// How fresh a prayer to it is.
    prayed: [i32; 2],
    /// What it is known for, and that it was aimed at certain people.
    others: [i32; 2],
    /// Whether it is no more than a tale here.
    tale: [bool; 2],
}

impl Signs {
    fn of(world: &World, happening: &Happening, inside: &Voices) -> Self {
        let known = known_for(world, happening.what);
        let others = God::ALL.map(|god| {
            let aimed = if happening.aimed {
                // A god looks after its own, and strikes those of the other.
                let whose = if happening.good { god } else { god.other() };
                inside.side_with(whose).clamp(0, MAX) * AIMED / MAX
            } else {
                0
            };
            known[god as usize] * KNOWN_FOR / MAX + aimed
        });
        let tale = God::ALL.map(|god| {
            world.gods.as_ref().is_some_and(|gods| {
                let deed = gods.of(god).last_deed;
                let silent = deed.is_none_or(|(t, _)| world.tick - t >= SILENT);
                silent && gods.believers(god) * FEW < world.residents.len()
            })
        });
        Self {
            good: happening.good,
            prayed: prayed_lately(world),
            others,
            tale,
        }
    }

    /// Which god a house names, with this much luck.
    fn name(&self, gods: &Gods, house: &Voices, village: &Voices, luck: f64) -> Option<God> {
        // What is good comes from whom they have just prayed to, and what is bad from
        // the one they have not. Who does not trust a god did not pray.
        let mut prayed = God::ALL.map(|god| {
            let trust = house.trust[god as usize].min(BELIEVES);
            self.prayed[god as usize] * trust / BELIEVES
        });
        if !self.good {
            prayed.reverse();
        }
        let speaks_for = |god: God| -> i64 {
            let g = god as usize;
            let holds = house.trust[g].max(house.fear[g]) >= BELIEVES;
            if gods.of(god).lost.is_some() || self.tale[g] && !holds {
                return 0;
            }
            let voice = |v: &Voices| {
                if self.good {
                    v.trust[g] + v.fear[g] / 4
                } else {
                    v.fear[g] + (MAX - v.trust[g]) / 10
                }
            };
            let near = (2 * voice(house) + voice(village)) / 3;
            let sum = i64::from(UNKNOWN + near + prayed[g] * PRAYED / MAX + self.others[g]);
            // They talk it over, so what many signs speak for wins more than its share.
            sum * sum
        };
        let [you, rival] = God::ALL.map(speaks_for);
        if you + rival == 0 {
            return None;
        }
        Some(if luck * ((you + rival) as f64) < you as f64 {
            God::You
        } else {
            God::Rival
        })
    }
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
    let keepers = Keepers::of(world);
    let mut changes = Vec::new();
    for (person, held) in talkers(world) {
        let teachers = teachers(world, person);
        for god in God::ALL {
            for (feeling, share) in FADES {
                let has = held[god as usize].of(feeling);
                let share = share - share * keepers.keeps(person, god, feeling) / MAX;
                let fades = -(has * share / MAX).max(1);
                let (by, why) = if teachers.is_empty() {
                    (fades, None)
                } else {
                    let theirs = teachers.iter().map(|(_, b)| b[god as usize].of(feeling));
                    let way = theirs.sum::<i32>() / teachers.len() as i32 - has;
                    let by = match way * TAUGHT / MAX {
                        0 => way.signum(),
                        by => by,
                    };
                    match cost_them(world, &teachers, god, feeling) {
                        _ if by > 0 => (by, Some(passed_on(world, &teachers, god, feeling))),
                        // They hear why their parents hold less.
                        Some(loss) => (by, Some(loss)),
                        None => (by.max(fades), None),
                    }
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
        let causes = turned_by(world, god);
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

/// What cost whoever of them holds least some of it, if anything here did.
fn cost_them(
    world: &World,
    teachers: &[(PersonId, &Beliefs)],
    god: God,
    feeling: Feeling,
) -> Option<EventId> {
    let held = teachers.iter().map(|(_, b)| &b[god as usize]);
    let lost = held.filter_map(|f| Some((f.of(feeling), f.lost(feeling)?)));
    let here = lost.filter(|(_, why)| why.land == world.homeland);
    let (_, why) = here.min_by_key(|(held, why)| (*held, why.event))?;
    Some(why.event)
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

/// What turned the village most since it was last told how it holds with this god:
/// who came and holds otherwise, or else what raised the feeling that rose or lowered
/// the one that fell, or who went. Nothing that the last telling already knew of. If
/// it only faded, all there is to cite is how it stood.
fn turned_by(world: &World, god: God) -> Vec<EventId> {
    let Some(gods) = &world.gods else {
        return Vec::new();
    };
    let (trust, fear) = gods.mean(god);
    let (trusted, feared, mood) = gods.of(god).told;
    let (trust, fear) = (trust - trusted, fear - feared);
    let (feeling, by) = if fear.abs() > trust.abs() {
        (Feeling::Fear, fear)
    } else {
        (Feeling::Trust, trust)
    };
    let heads = gods.faith.len() as i32;
    // Whether these many could have made half of the difference.
    let enough = |some: usize| some as i32 * MAX * 2 >= by.abs() * heads;

    // How it would stand without those who came since.
    let came = |p: &PersonId| world.person(*p).origin > mood;
    let stayed = gods.faith.iter().filter(|(p, _)| !came(p));
    let stayed: Vec<i32> = stayed.map(|(_, b)| b[god as usize].of(feeling)).collect();
    let now = if feeling == Feeling::Trust {
        trusted + trust
    } else {
        feared + fear
    };
    let without = stayed.iter().sum::<i32>() / stayed.len().max(1) as i32;
    if (now - without) * by.signum() * 2 >= by.abs() {
        let mut comings: Vec<EventId> = gods
            .faith
            .keys()
            .filter(|p| came(p))
            .map(|p| world.person(*p).origin)
            .collect();
        comings.sort_unstable();
        comings.dedup();
        return comings.into_iter().rev().take(3).collect();
    }

    let held = gods.faith.values().map(|b| &b[god as usize]);
    let whys = held.filter_map(|f| match by {
        1.. => Some(f.why(feeling)),
        _ => f.lost(feeling),
    });
    let new = |w: &Far| w.land == world.homeland && w.event > mood;
    let whys: Vec<Far> = whys.filter(new).collect();
    if enough(whys.len()) {
        return most_cited(world, whys.into_iter());
    }
    let since = world.events.iter().rev().take_while(|e| e.id > mood);
    let went = since.filter(|e| {
        matches!(
            e.kind,
            EventKind::Died { .. } | EventKind::Left { .. } | EventKind::SetOut { .. }
        )
    });
    let went: Vec<&Event> = went.collect();
    let told_at = world.events.get(mood).map_or(0, |e| e.tick);
    let years = (world.tick - told_at) as f64 / YEAR as f64;
    let kept = FADES
        .iter()
        .find(|(f, _)| *f == feeling)
        .map_or(1.0, |(_, share)| 1.0 - f64::from(*share) / f64::from(MAX));
    let held_then = if feeling == Feeling::Trust {
        trusted
    } else {
        feared
    };
    let faded = f64::from(held_then) * (1.0 - kept.powf(years));
    let only_faded = by < 0 && faded * 2.0 >= f64::from(-by);
    if only_faded || !enough(went.iter().map(|e| e.people.len()).sum()) {
        return vec![mood];
    }
    went.iter().take(3).map(|e| e.id).collect()
}

/// Up to three events that are the reason of most, of those in the log of this land.
pub(super) fn most_cited(world: &World, whys: impl Iterator<Item = Far>) -> Vec<EventId> {
    let mut heads: BTreeMap<EventId, usize> = BTreeMap::new();
    for why in whys.filter(|w| w.land == world.homeland) {
        *heads.entry(why.event).or_default() += 1;
    }
    let mut heads: Vec<(EventId, usize)> = heads.into_iter().collect();
    // Of two that moved as many, the later.
    heads.sort_by_key(|(e, n)| std::cmp::Reverse((*n, *e)));
    heads.into_iter().take(3).map(|(e, _)| e).collect()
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
    use crate::events::DeathReason;
    use crate::gods::{WithGods, price};
    use crate::homeland::Homeland;
    use crate::ledger::Food;
    use crate::people::{Activity, Place};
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
    fn where_nobody_can_speak_nobody_gives_thanks() {
        let mut world = world(Homeland::Valley, 1);
        for held in world.residents.clone() {
            world.people[held.index()].born = world.tick - YEAR;
        }
        act(&mut world, God::You, Command::GiftGrain { tons: 9 }, &[]);
        let from = world.events.len() as u32 - 2;
        for happening in seen::since(&world, from) {
            judge(&mut world, &happening);
        }
        assert_eq!(credited(&world), []);
    }

    /// Everything `run` made people say and give since the event `from`.
    fn thanked(world: &World, from: usize, god: God) -> (i64, i64) {
        let new = world.events.iter().skip(from);
        let (mut paid, mut got) = (0, 0);
        for event in new {
            match event.kind {
                EventKind::Command(command) | EventKind::RivalDeed(command) => {
                    paid += price(&command);
                }
                EventKind::Thanked {
                    god: to, favour, ..
                } if to == god => got += favour,
                _ => {}
            }
        }
        (paid, got)
    }

    #[test]
    fn no_series_of_deeds_lives_off_the_thanks_for_it() {
        let mut any = 0;
        for (heads, trust) in [(12, 1000), (40, 700), (200, 400), (200, 1000)] {
            for god in God::ALL {
                for heals in [true, false] {
                    let mut world = world(Homeland::Woods, 3);
                    world.residents.truncate(heads);
                    let here = world.residents.clone();
                    let gods = world.gods.as_mut().expect("gods");
                    gods.faith.retain(|p, _| here.contains(p));
                    gods.judged = world.events.len() as u32;
                    let from = world.events.len();
                    let trusted = |g| if g == god { (trust, 0) } else { (0, 0) };
                    all_hold(&mut world, trusted(God::You), trusted(God::Rival));
                    for person in here.iter().take(7).copied() {
                        let deed = if heals {
                            let weak = world.emit_person(EventKind::Weakened, &[FOUNDING], person);
                            world.people[person.index()].weak = Some(weak);
                            Command::Heal { person }
                        } else {
                            Command::GiftMoney {
                                pounds: heads as u32 * 4,
                            }
                        };
                        act(&mut world, god, deed, &[FOUNDING]);
                    }
                    Faith::run(&mut world);
                    let (paid, got) = thanked(&world, from, god);
                    assert!(got <= paid, "{got} for {paid}, {heads} heads, {god}");
                    any += got;
                }
            }
        }
        assert!(any > 0, "nobody was thanked");
    }

    #[test]
    fn a_divided_village_thanks_each_god_only_out_of_its_own_camp() {
        let mut divided = 0;
        for seed in 1..=20 {
            let mut world = world(Homeland::Valley, seed);
            all_hold(&mut world, (700, 0), (700, 0));
            act(&mut world, God::You, Command::GiftGrain { tons: 36 }, &[]);
            Faith::run(&mut world);
            let thanks = world.events.iter().filter_map(|e| match e.kind {
                EventKind::Thanked { heads, .. } => Some((heads, e.people.clone())),
                _ => None,
            });
            let thanks: Vec<_> = thanks.collect();
            if let [(a, one), (b, other)] = &thanks[..] {
                divided += 1;
                assert!(!one.is_empty() && one.iter().all(|p| !other.contains(p)));
                assert!((a + b) as usize <= talkers(&world).count());
            }
        }
        assert!(divided > 0, "never divided");
    }

    #[test]
    fn who_goes_to_a_god_is_there_on_the_evening_of_its_day() {
        let mut world = world(Homeland::Valley, 2);
        all_hold(&mut world, (800, 0), (0, 0));
        world.forget_god(God::Rival);
        world.advance(3 * DAY);
        let asked = world.events.iter().next_back().expect("a prayer").clone();
        assert!(matches!(asked.kind, EventKind::Prayed { .. }));
        let mut there = 0;
        for _ in 0..24 {
            world.advance(crate::clock::HOUR);
            let people = world.residents.iter().map(|p| world.person(*p));
            for person in people.filter(|p| p.activity == Activity::Praying) {
                assert!(world.gods.as_ref().expect("gods").faith[&person.id][0].trust > 0);
                assert!(matches!(person.place, Place::Square | Place::Home));
                there += 1;
            }
        }
        assert!(there * 2 > world.residents.len(), "{there}");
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
            world.forget_god(God::Rival);
            for _ in 0..7 * 30 {
                let from = world.events.len();
                world.advance(DAY);
                for event in world.events.iter().skip(from) {
                    match event.kind {
                        EventKind::Prayed { god, .. } => {
                            assert!(prays && god == God::You);
                            // To the player on the fourth of a month.
                            assert_eq!(Date::at(event.tick).day, 4);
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
        world.tick = 3 * DAY;
        let season = |world: &mut World| {
            world.economy.store_band = crate::world::StoreBand::Empty;
            world.economy.store_event = need;
            world.tick += 3 * MONTH;
            worship::worship(world);
        };
        season(&mut world);
        let asked = world.events.iter().next_back().expect("a prayer").clone();
        assert!(matches!(
            asked.kind,
            EventKind::Prayed { god: God::You, .. }
        ));
        assert_eq!(asked.causes, [need]);
        season(&mut world);
        let gods = world.gods.as_ref().expect("gods");
        let (_, held) = talkers(&world).next().expect("somebody");
        assert!(held[0].trust < 600);
        // It is why they trust it less, not why they trust it.
        let lost = held[0].lost(Feeling::Trust);
        assert_eq!(lost.map(|w| w.event), Some(asked.id));
        assert_ne!(held[0].trust_why.event, asked.id);
        assert!(gods.of(God::You).held() > 0);
    }

    #[test]
    fn either_god_is_forgotten_after_a_year_without_a_believer() {
        for god in God::ALL {
            let mut world = world(Homeland::Desert, 1);
            let mut days = 0;
            while world.gods.as_ref().expect("gods").of(god).lost.is_none() {
                all_hold(&mut world, (0, 0), (0, 0));
                world.advance(DAY);
                days += 1;
                assert!(days <= 2 * 360, "{god}");
            }
            let standing = world.gods.as_ref().expect("gods").of(god).clone();
            let lost = standing.lost.expect("lost");
            let lost = world.events.get(lost).expect("logged");
            assert_eq!(lost.kind, EventKind::GodForgotten { god });
            assert_eq!(lost.tick - standing.last_believed, YEAR);
        }
    }

    #[test]
    fn a_silent_god_in_whom_nobody_believes_is_not_made_the_devil() {
        let blamed = |fear: i32, acted: bool| {
            let mut w = world(Homeland::Valley, 1);
            w.tick = 200 * YEAR;
            all_hold(&mut w, (0, fear), (800, 0));
            let deed = (w.tick, EventId(0));
            w.gods.as_mut().expect("gods").of_mut(God::You).last_deed = acted.then_some(deed);
            let voices = Voices::of(talkers(&w).map(|(_, b)| b));
            let storm = Happening {
                what: EventId(0),
                people: Vec::new(),
                reach: Reach::Village,
                price: 0,
                good: false,
                hard: MAX,
                odd: MAX,
                aimed: false,
            };
            let signs = Signs::of(&w, &storm, &voices);
            let gods = w.gods.as_ref().expect("gods");
            signs.name(gods, &voices, &voices, 0.0) == Some(God::You)
        };
        assert!(!blamed(BELIEVES - 1, false));
        // Who believes in it, or sees what it does, may well name it.
        assert!(blamed(BELIEVES, false));
        assert!(blamed(0, true));
    }

    #[test]
    fn what_one_god_does_costs_the_other_trust() {
        let mut w = world(Homeland::Valley, 1);
        all_hold(&mut w, (500, 0), (500, 0));
        let held = w.gods.as_ref().expect("gods").faith[&w.residents[0]];
        for good in [true, false] {
            for god in God::ALL {
                let of_other = |hard| {
                    let all = moved(&held, god, good, hard).into_iter();
                    let of_other = all.filter(|m| m.0 == god.other());
                    of_other.map(|m| m.2).sum::<i32>()
                };
                assert!(of_other(MAX) < of_other(MAX / 2), "{god:?} {good}");
                assert!(of_other(MAX / 2) < 0, "{god:?} {good}");
            }
        }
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

    /// Everybody's trust in the player as the village was last told of it, by an event
    /// of today, and what `turned_by` makes of it now.
    fn told_at(world: &mut World, trust: i32) -> EventId {
        let god = God::You;
        let (fear, believers) = (0, 0);
        let kind = EventKind::VillageFaithTurned {
            god,
            trust,
            fear,
            believers,
        };
        let mood = world.emit(kind, &[FOUNDING]);
        let gods = world.gods.as_mut().expect("gods");
        gods.of_mut(god).told = (trust, fear, mood);
        mood
    }

    #[test]
    fn a_village_turns_for_what_came_since_it_was_last_told() {
        let mut world = world(Homeland::Valley, 1);
        let sway = |world: &mut World, by: i32, why: Option<EventId>| {
            let change = |p: &PersonId| Change {
                person: *p,
                god: God::You,
                feeling: Feeling::Trust,
                by,
                why,
            };
            let all: Vec<Change> = world.residents.iter().map(change).collect();
            world.sway_all(&all);
        };
        all_hold(&mut world, (0, 0), (0, 0));
        let old = world.emit(EventKind::GranaryEmpty, &[FOUNDING]);
        sway(&mut world, 600, Some(old));
        sway(&mut world, -10, Some(old));
        let mood = told_at(&mut world, 590);
        // Years go by, and it only fades. What cost it a little long ago is not why.
        world.tick += 6 * YEAR;
        sway(&mut world, -150, None);
        assert_eq!(turned_by(&world, God::You), [mood]);
        let new = world.emit(EventKind::GranaryEmpty, &[FOUNDING]);
        sway(&mut world, -250, Some(new));
        assert_eq!(turned_by(&world, God::You), [new]);
    }

    #[test]
    fn who_came_or_went_turned_the_village_and_not_what_a_few_credited() {
        let mut world = world(Homeland::Valley, 1);
        all_hold(&mut world, (0, 0), (0, 0));
        let mood = told_at(&mut world, 0);
        let few = world.residents[0];
        let credited = world.emit(EventKind::GranaryEmpty, &[FOUNDING]);
        world.sway(few, God::You, Feeling::Trust, 300, credited);
        let half: Vec<PersonId> = world.residents[world.residents.len() / 2..].to_vec();
        let came = world.emit(EventKind::Founding, &[FOUNDING]);
        for person in &half {
            world.people[person.index()].origin = came;
            let gods = world.gods.as_mut().expect("gods");
            gods.faith.get_mut(person).expect("listed")[0].trust = 800;
        }
        assert_eq!(turned_by(&world, God::You), [came]);

        // They die, and nobody else holds less than before.
        let trusted = gods_mean(&world);
        let mood_then = told_at(&mut world, trusted);
        assert!(mood_then > mood);
        let died = EventKind::Died {
            reason: DeathReason::Fever,
            age: 30,
        };
        let mut gone = Vec::new();
        for person in &half {
            let event = world.emit_person(died.clone(), &[FOUNDING], *person);
            world.part_with(*person, event);
            gone.push(event);
        }
        let causes = turned_by(&world, God::You);
        assert!(causes.len() == 3 && causes.iter().all(|c| gone.contains(c)));
    }

    fn gods_mean(world: &World) -> i32 {
        world.gods.as_ref().expect("gods").mean(God::You).0
    }

    #[test]
    fn what_a_day_took_is_cited_even_on_the_day_on_which_the_year_fades() {
        let mut world = world(Homeland::Valley, 1);
        world.tick = DRIFT;
        all_hold(&mut world, (600, 0), (600, 0));
        if let Some(gods) = &mut world.gods {
            gods.judged = world.events.len() as u32;
        }
        let gift = Command::GiftGrain { tons: 5 };
        act(&mut world, God::You, gift, &[]);
        let first = world.events.len() as u32;
        Faith::run(&mut world);
        // Whoever thanked one god has less left for the other, and more than that faded.
        let mut cited = 0;
        for held in world.gods.as_ref().expect("gods").faith.values() {
            for faith in held.iter().filter(|f| f.trust < 600 * 94 / 100) {
                let lost = faith.lost(Feeling::Trust).expect("cited");
                assert!(lost.event.0 >= first);
                cited += 1;
            }
        }
        assert!(cited > 0);
    }
}
