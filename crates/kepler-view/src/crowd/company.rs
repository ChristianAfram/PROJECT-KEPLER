//! Seen on the ground: grown friends and lovers with nothing to do stand together
//! and turn to each other, and houses at feud keep apart.
//!
//! Who feels what for whom is the sim's. Where they stand because of it is
//! decoration, and approximate: the sim places nobody beside anybody.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use kepler_sim::ties::TieKind;
use kepler_sim::{PersonId, World};

use super::{Spot, distance, toward};

/// Friends further apart than this are not walked to each other, metres.
const WITHIN_M: f32 = 150.0;
/// Between two who stand together, metres.
const BESIDE_M: f32 = 0.9;
/// The least between two of houses at feud, metres.
const APART_M: f32 = 12.0;

/// One metre from `from` towards `to`; eastwards if they are in one place.
fn direction(from: [f32; 2], to: [f32; 2]) -> [f32; 2] {
    let way = toward(from, to);
    let long = way[0].hypot(way[1]);
    if long > 0.0 {
        way.map(|v| v / long)
    } else {
        [1.0, 0.0]
    }
}

/// Move the spots of those who are `free` as their ties would have it.
pub(super) fn keep(world: &World, free: &BTreeSet<PersonId>, spots: &mut BTreeMap<PersonId, Spot>) {
    let Some(ties) = &world.ties else { return };
    let house = |id: PersonId| world.person(id).household;
    // Most feuds of a long history are over.
    let open = ties.feuds.iter().filter(|f| f.is_open());
    let feuds: BTreeSet<_> = open
        .flat_map(|f| {
            let [a, b] = f.heads.map(house);
            [(a, b), (b, a)]
        })
        .collect();
    let at_feud = |a: PersonId, b: PersonId| feuds.contains(&(house(a), house(b)));

    let mut pairs = Vec::new();
    for &a in free {
        for tie in ties.of(a) {
            let dear = matches!(tie.kind, TieKind::Friend | TieKind::Love);
            // Nobody under age is shown as one of a pair.
            let grown = [a, tie.to]
                .iter()
                .all(|p| world.person(*p).age(world.tick) >= 18);
            if dear && grown && free.contains(&tie.to) && !at_feud(a, tie.to) {
                let pair = (a.min(tie.to), a.max(tie.to));
                pairs.push((Reverse(tie.warmth), pair));
            }
        }
    }
    pairs.sort_unstable();
    let mut taken = BTreeSet::new();
    for (_, (a, b)) in pairs {
        if taken.contains(&a) || taken.contains(&b) {
            continue;
        }
        let (Some(first), Some(second)) = (spots.get(&a).copied(), spots.get(&b).copied()) else {
            continue;
        };
        if distance(first.at, second.at) > WITHIN_M {
            continue;
        }
        let way = direction(first.at, second.at);
        let at = [
            first.at[0] + way[0] * BESIDE_M,
            first.at[1] + way[1] * BESIDE_M,
        ];
        spots.insert(
            a,
            Spot {
                facing: way,
                ..first
            },
        );
        let back = [-way[0], -way[1]];
        spots.insert(
            b,
            Spot {
                at,
                facing: back,
                ..second
            },
        );
        taken.extend([a, b]);
    }

    let has_a_feud = |p: &PersonId| feuds.iter().any(|(a, _)| *a == house(*p));
    let idle: Vec<PersonId> = free.iter().copied().filter(has_a_feud).collect();
    for (n, &b) in idle.iter().enumerate() {
        let foes: Vec<[f32; 2]> = idle[..n]
            .iter()
            .filter(|&&a| at_feud(a, b))
            .filter_map(|a| Some(spots.get(a)?.at))
            .collect();
        let Some(spot) = spots.get_mut(&b) else {
            continue;
        };
        // Around the first who is too near, until clear of them all.
        for turn in 0..8 {
            let Some(near) = foes.iter().find(|f| distance(**f, spot.at) < APART_M) else {
                break;
            };
            let way = direction(*near, spot.at);
            let angle = way[1].atan2(way[0]) + turn as f32 * 0.8;
            spot.at = [
                near[0] + angle.cos() * (APART_M + 0.5),
                near[1] + angle.sin() * (APART_M + 0.5),
            ];
        }
    }
}

#[cfg(test)]
mod tests {
    use kepler_sim::clock::YEAR;
    use kepler_sim::{Bonds, Homeland, Sim, Tradition, WithGods};

    use super::*;

    fn lived() -> Sim {
        let sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        let mut sim = sim.with_ties(Bonds::On);
        sim.advance(40 * YEAR);
        sim
    }

    fn at(x: f32, y: f32) -> Spot {
        Spot {
            at: [x, y],
            indoors: false,
            facing: [0.0, 1.0],
            work: None,
        }
    }

    #[test]
    fn friends_stand_together_and_foes_keep_apart() {
        let sim = lived();
        let world = sim.world();
        let ties = world.ties.as_ref().expect("ties");
        let house = |id: PersonId| world.person(id).household;
        let grown = |id: PersonId| world.person(id).age(world.tick) >= 18;
        let dear = world
            .residents
            .iter()
            .flat_map(|&a| ties.of(a))
            .find(|t| {
                matches!(t.kind, TieKind::Friend | TieKind::Love)
                    && world.person(t.to).is_resident()
                    && grown(t.from)
                    && grown(t.to)
                    && ties
                        .feud_between(world, house(t.from), house(t.to))
                        .is_none()
            })
            .expect("friends after forty years");
        let (a, b) = (dear.from, dear.to);
        let free = BTreeSet::from([a, b]);
        let mut spots = BTreeMap::from([(a, at(0.0, 0.0)), (b, at(40.0, 30.0))]);
        keep(world, &free, &mut spots);
        let (one, two) = (spots[&a], spots[&b]);
        assert!((distance(one.at, two.at) - BESIDE_M).abs() < 0.01);
        for (from, to) in [(one, two), (two, one)] {
            let way = direction(from.at, to.at);
            assert!(way[0] * from.facing[0] + way[1] * from.facing[1] > 0.99);
        }
        // Were one of them under age, they would not be shown as a pair.
        let mut young = world.clone();
        young.people[b.index()].born = young.tick - 17 * YEAR;
        let apart = BTreeMap::from([(a, at(0.0, 0.0)), (b, at(40.0, 30.0))]);
        let mut spots = apart.clone();
        keep(&young, &free, &mut spots);
        assert_eq!(spots, apart);
        // Who is busy, or too far off, stays where the day has put them.
        let mut far = BTreeMap::from([(a, at(0.0, 0.0)), (b, at(400.0, 0.0))]);
        keep(world, &free, &mut far);
        assert_eq!(far[&b], at(400.0, 0.0));
        let mut busy = BTreeMap::from([(a, at(0.0, 0.0)), (b, at(40.0, 0.0))]);
        keep(world, &BTreeSet::from([a]), &mut busy);
        assert_eq!(busy[&b], at(40.0, 0.0));

        let living = |h| world.residents.iter().copied().find(|id| house(*id) == h);
        let foes = ties
            .feuds
            .iter()
            .filter(|f| f.is_open())
            .find_map(|f| Some((living(house(f.heads[0]))?, living(house(f.heads[1]))?)));
        let (a, b) = foes.expect("an open feud after forty years");
        let mut spots = BTreeMap::from([(a, at(0.0, 0.0)), (b, at(2.0, 0.0))]);
        keep(world, &BTreeSet::from([a, b]), &mut spots);
        assert!(distance(spots[&a].at, spots[&b].at) >= APART_M);
    }
}
