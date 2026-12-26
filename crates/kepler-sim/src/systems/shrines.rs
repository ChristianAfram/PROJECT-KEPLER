//! Shrines and feasts: what faith builds and how it is kept up.
//!
//! Owns [`crate::gods::Gods::shrines`]. Runs daily after faith, and does nothing in a
//! world without gods.
//! - Beginning. Once a month, when enough people are devout in trust or fear of a
//!   god, the village as one has put enough down to it, and nothing else is being
//!   built, it begins the shrine of that god and feeling, or builds it up again on
//!   its ruins. It cites the events that made
//!   the devout feel so, then the mood of the village.
//! - Building. `works` sends the crew and leaves the shrine what its own work does
//!   not take. A site that hunger keeps empty, or that nobody cares about, is given
//!   up.
//! - Visits. A shrine is visited while some still hold its feeling for its god.
//!   One to which nobody comes wears and falls to ruin. `approximate`: that
//!   some still hold it is enough, whoever went there (`people`), and nothing tells
//!   of one mended.
//! - Feasts. For a god with some thanks behind it, on the day of a good harvest or
//!   of thanks, at most once a year and
//!   god, on food from the common store, never while food is short.

use crate::clock::{DAY, MONTH, Tick, YEAR};
use crate::events::{EventKind, Far};
use crate::gods::{BELIEVES, Feeling, God, Gods, Shrine, Verdict};
use crate::ids::EventId;
use crate::ledger::Food;
use crate::systems::System;
use crate::systems::agriculture::seed_reserve;
use crate::systems::faith::most_cited;
use crate::systems::works::pressed;
use crate::works::{SOUND, Stage, WHOLE};
use crate::world::{StoreBand, World};

/// Whoever trusts or fears this much would give their days to a shrine.
const DEVOUT: i32 = 400;
/// Share of the village that has to be so devout, percent.
const DEVOUT_PERCENT: usize = 45;
/// What a village has to have thanked or blamed a god for before it builds for it, and
/// thanked it for before it feasts.
const FOR_A_SHRINE: usize = 20;
const FOR_A_FEAST: usize = 5;
/// Fewest people who build one.
const FEWEST: usize = 30;
/// Days of work a new shrine takes in an easy land, and a working day in minutes.
const WORK_DAYS: i64 = 1_500;
const WORKING_DAY: i64 = 540;
/// What building up a ruin costs of that, percent.
const RUIN_PERCENT: i64 = 60;
/// How long ruins lie before anybody thinks of building on them.
const MOURNED: Tick = YEAR;
/// Somebody comes while this share holds the feeling, percent.
const VISITED_PERCENT: usize = 10;
/// How long a shrine can do without a visit before it wears, a point a day.
const UNTENDED: Tick = MONTH;
const TENDED_A_DAY: i32 = 2;
/// Condition from which a worn shrine counts as mended.
const MENDED: i32 = 750;
/// Points a building site loses in a day on which it cannot go on.
const SITE_DECAY: i32 = 2;
/// A shrine that is not finished after this is given up.
const GIVEN_UP: Tick = 5 * YEAR;
/// A harvest this good is worth a feast, permille of a perfect season.
const GOOD_HARVEST: i32 = 700;
/// What each guest eats at a feast, and how many such feasts the common store
/// must be able to spare beyond the seed.
const FEAST_GRAMS: i64 = 1_500;
const FEASTS_SPARE: i64 = 10;
/// One home short of food in so many forbids a feast.
const MANY_SHORT: usize = 15;

pub struct Shrines;

impl System for Shrines {
    const NAME: &'static str = "shrines";
    const PERIOD: Tick = DAY;

    fn run(world: &mut World) {
        if world.gods.is_none() || !world.builds() {
            return;
        }
        let count = world.gods.as_ref().map_or(0, |g| g.shrines.len());
        for index in 0..count {
            tend(world, index);
        }
        if world.tick % MONTH == 0 {
            begin(world);
        }
        feast(world);
    }
}

/// The shrine that is being built, if one is.
pub(super) fn under_way(world: &World) -> Option<usize> {
    let shrines = &world.gods.as_ref()?.shrines;
    shrines.iter().position(|s| s.stage == Stage::Building)
}

/// How many residents hold at least `much` of this feeling for this god.
fn holding(gods: &Gods, god: God, feeling: Feeling, much: i32) -> usize {
    let held = gods.faith.values().map(|b| b[god as usize].of(feeling));
    held.filter(|f| *f >= much).count()
}

/// Whether the village as one put so many things down to this god, rightly or not.
fn has_done(world: &World, god: God, feeling: Feeling, enough: usize) -> bool {
    let of = match feeling {
        Feeling::Trust => Verdict::Thanks,
        Feeling::Fear => Verdict::Blame,
    };
    let of_all = world.events.iter().filter(|e| e.people.is_empty());
    let credited = of_all.filter(|e| {
        matches!(e.kind, EventKind::Credited { god: g, verdict, .. } if g == god && verdict == of)
    });
    credited.take(enough).count() == enough
}

/// The causes in their order, none twice.
fn once(causes: impl IntoIterator<Item = EventId>) -> Vec<EventId> {
    let mut all = Vec::new();
    for cause in causes {
        if !all.contains(&cause) {
            all.push(cause);
        }
    }
    all
}

fn begin(world: &mut World) {
    let free = world.works.under_way().is_none()
        && under_way(world).is_none()
        && world.works.burnt.is_empty()
        && !pressed(world);
    let heads = world.residents.len();
    if !free || heads < FEWEST || world.tick < YEAR {
        return;
    }
    let Some(gods) = &world.gods else { return };
    let mut best: Option<(usize, God, Feeling)> = None;
    for god in God::ALL {
        for feeling in Feeling::ALL {
            let old = gods.shrine(god, feeling);
            let open = old
                .is_none_or(|(_, s)| s.stage == Stage::Ruined && world.tick - s.since >= MOURNED);
            let devout = holding(gods, god, feeling, DEVOUT);
            if open
                && gods.of(god).lost.is_none()
                && devout * 100 >= heads * DEVOUT_PERCENT
                && best.is_none_or(|b| devout > b.0)
                && has_done(world, god, feeling, FOR_A_SHRINE)
            {
                best = Some((devout, god, feeling));
            }
        }
    }
    let Some((_, god, built_of)) = best else {
        return;
    };
    let old = gods.shrine(god, built_of).map(|(i, s)| (i, s.event));
    let index = old.map_or(gods.shrines.len(), |o| o.0);
    let mood = gods.of(god).told.2;
    let held = gods.faith.values().map(|b| &b[god as usize]);
    let devout = held.filter(|f| f.of(built_of) >= DEVOUT);
    let causes = most_cited(world, devout.map(|f| f.why(built_of)));
    let causes = causes.into_iter().chain([mood]);
    let causes = once(causes.chain(old.map(|o| o.1)));
    let toil = world.homeland.profile().building.toil_percent;
    let of_new = if old.is_some() { RUIN_PERCENT } else { 100 };
    let wanted = WORK_DAYS * WORKING_DAY * toil * of_new / 10_000;
    let shrine = index as u32;
    let kind = EventKind::ShrineBegun {
        shrine,
        god,
        built_of,
    };
    let event = world.emit(kind, &causes);
    let now = world.tick;
    let new = Shrine {
        god,
        built_of,
        stage: Stage::Building,
        begun: now,
        since: now,
        condition: WHOLE,
        done: 0,
        wanted,
        last_visit: now,
        begun_by: event,
        event,
        parted: None,
    };
    if let Some(gods) = &mut world.gods {
        match gods.shrines.get_mut(index) {
            Some(ruin) => *ruin = new,
            None => gods.shrines.push(new),
        }
    }
}

/// A day of one shrine: who came, what was built, what wore.
fn tend(world: &mut World, index: usize) {
    let now = world.tick;
    let Some(gods) = &world.gods else { return };
    let mut shrine = gods.shrines[index];
    if shrine.stage == Stage::Ruined {
        return;
    }
    let (god, built_of) = (shrine.god, shrine.built_of);
    let faithful = holding(gods, god, built_of, BELIEVES);
    let visited = faithful > 0 && faithful * 100 >= world.residents.len() * VISITED_PERCENT;
    if visited {
        shrine.last_visit = now;
    }
    let worn = world
        .events
        .get(shrine.event)
        .is_some_and(|e| matches!(e.kind, EventKind::ShrineWorn { .. }));
    let number = index as u32;
    let ruined = EventKind::ShrineRuined {
        shrine: number,
        god,
        built_of,
    };
    // What took their faith from those who once came, or took them from here. If it
    // only faded, nothing did.
    let lapsed = |w: &World| {
        let held = w.gods.iter().flat_map(|g| g.faith.values());
        let ended = held.filter_map(|b| b[god as usize].ended(built_of));
        let since = |why: &Far| {
            let event = w.events.get(why.event);
            why.land == w.homeland && event.is_some_and(|e| e.tick >= shrine.begun)
        };
        let lapsed = most_cited(w, ended.filter(since));
        lapsed.into_iter().chain(shrine.parted)
    };
    let mut told = None;
    if shrine.stage == Stage::Building {
        let stuck = !visited || pressed(world) || now - shrine.begun > GIVEN_UP;
        if stuck {
            shrine.condition -= SITE_DECAY;
        } else {
            shrine.condition = (shrine.condition + SITE_DECAY).min(WHOLE);
            shrine.done += std::mem::take(&mut world.works.labour);
        }
        // What is left of the day's work helps nobody else.
        world.works.labour = 0;
        if shrine.condition <= 0 {
            let hunger = pressed(world).then_some(world.economy.store_event);
            let lapsed = (!visited).then(|| lapsed(world)).into_iter().flatten();
            // Neither, and it has just taken too long.
            let causes = hunger.into_iter().chain(lapsed).chain([shrine.begun_by]);
            told = Some((ruined, once(causes), Stage::Ruined));
        } else if shrine.done >= shrine.wanted {
            shrine.done = shrine.wanted;
            shrine.condition = WHOLE;
            let kind = EventKind::ShrineFinished {
                shrine: number,
                god,
                built_of,
                days: ((now - shrine.since) / DAY) as i32,
            };
            told = Some((kind, vec![shrine.begun_by], Stage::Standing));
        }
    } else if visited {
        shrine.condition = (shrine.condition + TENDED_A_DAY).min(WHOLE);
        if worn && shrine.condition >= MENDED {
            let mut log = world.events.iter().rev();
            let finished = log.find(
                |e| matches!(e.kind, EventKind::ShrineFinished { shrine: n, .. } if n == number),
            );
            shrine.event = finished.map_or(shrine.begun_by, |e| e.id);
        }
    } else if now - shrine.last_visit > UNTENDED {
        shrine.condition -= 1;
        if shrine.condition <= 0 {
            let causes = once([shrine.event].into_iter().chain(lapsed(world)));
            told = Some((ruined, causes, Stage::Ruined));
        } else if !worn && shrine.condition < SOUND {
            let kind = EventKind::ShrineWorn {
                shrine: number,
                god,
                built_of,
            };
            let causes = once(lapsed(world).chain([shrine.event]));
            told = Some((kind, causes, Stage::Standing));
        }
    }
    shrine.condition = shrine.condition.max(0);
    if let Some((kind, causes, stage)) = told {
        shrine.event = world.emit(kind, &causes);
        if shrine.stage != stage {
            shrine.since = now;
        }
        shrine.stage = stage;
    }
    if let Some(gods) = &mut world.gods {
        gods.shrines[index] = shrine;
    }
}

/// Whether the common store has something to spare for a feast.
fn plenty(world: &World) -> bool {
    let (mut homes, mut short) = (0, 0);
    for home in world.resident_households() {
        homes += 1;
        short += usize::from(home.short.is_some());
    }
    world.economy.store_band == StoreBand::Ample && short * MANY_SHORT <= homes
}

fn feast(world: &mut World) {
    let now = world.tick;
    let today = world.events.iter().rev();
    let today = today.take_while(|e| now - e.tick < DAY);
    let occasions: Vec<(Option<God>, EventId)> = today
        .filter_map(|e| match e.kind {
            EventKind::HarvestDone {
                per_ha_permille, ..
            } if per_ha_permille >= GOOD_HARVEST => Some((None, e.id)),
            EventKind::Thanked { god, .. } => Some((Some(god), e.id)),
            _ => None,
        })
        .collect();
    if occasions.is_empty() || !plenty(world) {
        return;
    }
    for god in God::ALL {
        let occasion = occasions.iter().find(|o| o.0.is_none_or(|g| g == god));
        if let Some((_, event)) = occasion {
            feast_for(world, god, *event);
        }
    }
}

fn feast_for(world: &mut World, god: God, occasion: EventId) {
    let now = world.tick;
    let Some(gods) = &world.gods else { return };
    let trusting = holding(gods, god, Feeling::Trust, BELIEVES);
    let guests = gods.believers(god);
    if gods.of(god).lost.is_some() || trusting * 2 < world.residents.len() || guests == 0 {
        return;
    }
    let mood = gods.of(god).told.2;
    let grams = guests as i64 * FEAST_GRAMS;
    let spare = world.food.balance(Food::Granary) - seed_reserve(world);
    let mut lately = world.events.iter().rev();
    let held = lately
        .by_ref()
        .take_while(|e| now - e.tick < YEAR)
        .any(|e| matches!(e.kind, EventKind::FeastHeld { god: g, .. } if g == god));
    if held || spare < FEASTS_SPARE * grams || !has_done(world, god, Feeling::Trust, FOR_A_FEAST) {
        return;
    }
    let place = Feeling::ALL.into_iter().find_map(|f| {
        let (index, shrine) = gods.shrine(god, f)?;
        shrine.stands().then_some((index, shrine.event))
    });
    world.food.transfer(Food::Granary, Food::Eaten, grams);
    let kind = EventKind::FeastHeld {
        god,
        heads: guests as i32,
        grams,
        shrine: place.map(|p| p.0 as u32),
    };
    let causes = once([occasion, mood].into_iter().chain(place.map(|p| p.1)));
    world.emit(kind, &causes);
    if let Some((index, _)) = place
        && let Some(gods) = &mut world.gods
    {
        gods.shrines[index].last_visit = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{Command, act};
    use crate::customs::Tradition;
    use crate::gods::WithGods;
    use crate::homeland::Homeland;
    use crate::people::{MAX, Place};
    use crate::sim::Sim;
    use crate::valley::Valley;

    fn world() -> World {
        let sim = Sim::found_among(Homeland::Valley, 1, Tradition::Living, WithGods::On);
        sim.into_world()
    }

    /// Everybody feels so much for each god and feeling asked, nothing else.
    fn feel(world: &mut World, held: &[(God, Feeling)], why: EventId) {
        for p in world.residents.clone() {
            for god in God::ALL {
                for feeling in Feeling::ALL {
                    let now = world.gods.as_ref().and_then(|g| g.faith(p, god));
                    let now = now.expect("a resident").of(feeling);
                    let want = if held.contains(&(god, feeling)) {
                        700
                    } else {
                        0
                    };
                    world.sway(p, god, feeling, (want - now).clamp(-MAX, MAX), why);
                }
            }
        }
    }

    /// The village as one put enough down to each god to build for it.
    fn credited(world: &mut World, held: &[(God, Feeling)], why: EventId) {
        for (god, feeling) in held {
            let verdict = match feeling {
                Feeling::Trust => Verdict::Thanks,
                Feeling::Fear => Verdict::Blame,
            };
            for _ in 0..FOR_A_SHRINE {
                world.credit(why, *god, verdict, &[]).expect("gods");
            }
        }
    }

    /// Days with faith held where the test wants it. One resident never ceases to
    /// trust the player, so that the god is not forgotten.
    fn live(world: &mut World, days: i64, held: &[(God, Feeling)], why: EventId) {
        for _ in 0..days {
            feel(world, held, why);
            if let Some(p) = world.residents.first().copied() {
                world.sway(p, God::You, Feeling::Trust, MAX, why);
            }
            world.advance(DAY);
            let gods = world.gods.as_ref().expect("gods");
            let sites = gods.shrines.iter().filter(|s| s.stage == Stage::Building);
            let works = world.works.built.iter();
            let works = works.filter(|w| w.stage == Stage::Building);
            assert!(sites.count() + works.count() <= 1, "two building sites");
        }
    }

    fn first(world: &World, after: usize, what: fn(&EventKind) -> bool) -> &crate::events::Event {
        let mut log = world.events.iter().skip(after);
        log.find(|e| what(&e.kind)).expect("it happened")
    }

    #[test]
    fn a_shrine_is_begun_finished_worn_ruined_and_built_again_with_causes() {
        let mut w = world();
        let why = act(&mut w, God::You, Command::Rain { mm: 10 }, &[]);
        let held = [(God::You, Feeling::Trust)];
        credited(&mut w, &held, why);
        live(&mut w, 3 * 360, &held, why);
        let begun = first(&w, 0, |k| matches!(k, EventKind::ShrineBegun { .. }));
        assert!(begun.causes.contains(&why), "{:?}", begun.causes);
        let finished = first(&w, 0, |k| matches!(k, EventKind::ShrineFinished { .. }));
        assert_eq!(finished.causes, [begun.id]);
        let (begun, finished) = (begun.id, finished.id);
        let prayer = EventKind::Prayed {
            god: God::You,
            heads: 9,
            favour: 9,
        };
        w.emit_favour(prayer, &[why], &[], None);
        let goers = crate::systems::faith::goers(&w, w.tick);
        assert!(goers.len() * 2 > w.residents.len());
        assert!(goers.values().all(|p| *p == Place::Shrine(0)));
        live(&mut w, 4 * 360, &[], why);
        let worn = first(&w, 0, |k| matches!(k, EventKind::ShrineWorn { .. })).id;
        let ruined = first(&w, 0, |k| matches!(k, EventKind::ShrineRuined { .. })).id;
        let gods = w.gods.as_ref().expect("gods");
        assert_eq!(gods.shrines.len(), 1);
        assert_eq!(gods.shrines[0].stage, Stage::Ruined);
        let after = w.events.len();
        live(&mut w, 2 * 360, &held, why);
        let again = first(&w, after, |k| matches!(k, EventKind::ShrineBegun { .. }));
        assert!(again.causes.contains(&ruined), "{:?}", again.causes);
        for event in [begun, finished, worn, ruined, again.id] {
            assert!(w.events.chain_to_origin(event).is_some(), "{event:?}");
        }
        assert_eq!(w.gods.as_ref().expect("gods").shrines.len(), 1);
        assert_eq!(w.audit(), Vec::<String>::new());
    }

    /// Everybody trusts the player until the shrine stands. `then` empties it.
    fn emptied(then: impl Fn(&mut World)) -> World {
        let mut w = world();
        let why = act(&mut w, God::You, Command::Rain { mm: 10 }, &[]);
        let held = [(God::You, Feeling::Trust)];
        credited(&mut w, &held, why);
        live(&mut w, 3 * 360, &held, why);
        first(&w, 0, |k| matches!(k, EventKind::ShrineFinished { .. }));
        then(&mut w);
        w
    }

    #[test]
    fn a_shrine_decays_for_what_emptied_it_and_for_nothing_older() {
        let old = EventId(0);
        let w = emptied(|w| {
            let first = w.residents[0];
            for p in w.residents.clone() {
                // An old doubt, from before there was a shrine, does not count.
                w.sway(p, God::You, Feeling::Trust, -MAX, old);
                if p == first {
                    w.sway(p, God::You, Feeling::Trust, MAX, old);
                }
            }
            live(w, 4 * 360, &[], old);
        });
        let worn = first(&w, 0, |k| matches!(k, EventKind::ShrineWorn { .. }));
        assert!(!worn.causes.contains(&old), "{:?}", worn.causes);
        let begun = first(&w, 0, |k| matches!(k, EventKind::ShrineBegun { .. })).tick;
        let causes = worn
            .causes
            .iter()
            .map(|c| w.events.get(*c).expect("logged"));
        assert!(causes.into_iter().all(|c| c.tick >= begun));
    }

    #[test]
    fn a_shrine_remembers_who_was_taken_from_it() {
        let mut w = emptied(|_| {});
        let before = w.gods.as_ref().expect("gods").shrines[0].parted;
        let gone = w.residents[1];
        let event = w.emit(EventKind::GranaryEmpty, &[EventId(0)]);
        let doubter = w.residents[2];
        w.sway(doubter, God::You, Feeling::Trust, -MAX, event);
        w.part_with(doubter, EventId(0));
        assert_eq!(w.gods.as_ref().expect("gods").shrines[0].parted, before);
        w.part_with(gone, event);
        assert_eq!(
            w.gods.as_ref().expect("gods").shrines[0].parted,
            Some(event)
        );
    }

    #[test]
    fn no_faith_no_shrine_and_no_feast() {
        let mut w = world();
        live(&mut w, 8 * 360, &[], EventId(0));
        assert!(w.gods.as_ref().expect("gods").shrines.is_empty());
        let feasts = |e: &&crate::events::Event| matches!(e.kind, EventKind::FeastHeld { .. });
        assert_eq!(w.events.iter().filter(feasts).count(), 0);
    }

    #[test]
    fn every_god_and_feeling_gets_its_own_shrine_on_its_own_site() {
        let mut w = world();
        let all = God::ALL.map(|god| Feeling::ALL.map(|f| (god, f)));
        credited(&mut w, all.as_flattened(), EventId(0));
        // One after the other, in turn with what the village builds for itself.
        live(&mut w, 10 * 360, all.as_flattened(), EventId(0));
        let gods = w.gods.as_ref().expect("gods");
        assert_eq!(gods.shrines.len(), 4);
        let valley = Valley::generate_in(w.homeland, w.seed);
        let sites: Vec<[f32; 2]> = gods
            .shrines
            .iter()
            .map(|s| valley.shrine(s.god, s.built_of))
            .collect();
        for (i, a) in sites.iter().enumerate() {
            for b in sites[..i].iter().chain(&valley.sites) {
                assert!((a[0] - b[0]).hypot(a[1] - b[1]) > 10.0, "{a:?} on {b:?}");
            }
        }
    }

    #[test]
    fn a_feast_takes_food_from_the_common_store_once_a_year() {
        let mut w = world();
        let held = [(God::You, Feeling::Trust)];
        feel(&mut w, &held, EventId(0));
        credited(&mut w, &held, EventId(0));
        let harvest = EventKind::HarvestDone {
            grams: 0,
            lost_grams: 0,
            per_ha_permille: 900,
        };
        w.food.transfer(Food::Harvest, Food::Granary, 2_000_000_000);
        let (granary, eaten) = (w.food.balance(Food::Granary), w.food.volume(Food::Eaten));
        w.economy.store_band = StoreBand::Empty;
        let occasion = w.emit(harvest.clone(), &[EventId(0)]);
        feast(&mut w);
        assert_eq!(w.food.balance(Food::Granary), granary, "feasted in want");
        w.economy.store_band = StoreBand::Ample;
        feast(&mut w);
        feast(&mut w);
        let feasts: Vec<_> = w
            .events
            .iter()
            .filter_map(|e| match e.kind {
                EventKind::FeastHeld { heads, grams, .. } => Some((heads, grams, e)),
                _ => None,
            })
            .collect();
        assert_eq!(feasts.len(), 1);
        let (heads, grams, event) = feasts[0];
        assert_eq!(grams, i64::from(heads) * FEAST_GRAMS);
        assert_eq!(event.causes[0], occasion);
        assert!(w.events.chain_to_origin(event.id).is_some());
        assert_eq!(w.food.balance(Food::Granary), granary - grams);
        assert_eq!(w.food.volume(Food::Eaten), eaten + grams);
        assert_eq!(w.audit(), Vec::<String>::new());
    }
}
