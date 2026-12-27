//! What stands on the square: a kerb about old paving, a trough by the well,
//! benches, and stalls where there is something to sell.
//!
//! The sim has a square to be on, but nothing on it. So everything here is made
//! of its numbers, see [`Fittings::of`]: how many live here and what they work
//! at, their silver, and how much has been paved. Where a thing stands is
//! decoration, clear of the ways and of where people gather.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use kepler_sim::World;
use kepler_sim::ledger::Money;
use kepler_sim::people::Occupation;
use kepler_sim::valley::Valley;

use super::green::{Green, Way};
use super::mesh::hash;
use super::plan::{self, Square};
use super::props::Prop;
use super::yard;

/// Paving is given a kerb once it reaches so far from the well, metres.
const KERB_FROM_M: f32 = 9.0;
/// Length of one piece of kerb, and the share of them that carts have broken out.
pub const KERB_M: f32 = 1.5;
const KERB_LOST: f32 = 0.12;
/// People to a bench, and hands who make, catch or shoot something to a stall.
const TO_A_BENCH: usize = 80;
const TO_A_STALL: usize = 7;
const MOST_BENCHES: usize = 5;
const MOST_STALLS: usize = 4;
/// The trough lies so far from the well: a bucket's walk, clear of the rope.
const TROUGH_M: f32 = 4.6;
/// Room left free along the ways and about where people stand together.
const WAY_ROOM_M: f32 = 0.5;
const KNOT_ROOM_M: f32 = 2.4;

/// How the square is furnished, in the steps that show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fittings {
    pub benches: usize,
    pub stalls: usize,
    /// A wooden trough, then one of stone.
    pub trough: Option<Prop>,
}

/// The silver a head in the middle household, pence.
fn middling_silver(world: &World) -> i64 {
    let mut purses: Vec<i64> = world
        .resident_households()
        .map(|h| world.money.balance(Money::Purse(h.id)) / h.members.len().max(1) as i64)
        .collect();
    purses.sort_unstable();
    purses.get(purses.len() / 2).copied().unwrap_or(0)
}

impl Fittings {
    pub fn of(world: &World, green: Green) -> Self {
        let sells = |p: &&kepler_sim::PersonId| {
            matches!(
                world.person(**p).occupation,
                Occupation::Crafter | Occupation::Hunter | Occupation::Fisher
            )
        };
        Self::after(
            world.residents.len(),
            world.residents.iter().filter(sells).count(),
            yard::means(middling_silver(world)),
            green,
        )
    }

    /// Nobody furnishes a square before the first stones lie; a poor village has a
    /// trough and a bench, a rich one keeps a market.
    fn after(people: usize, sellers: usize, means: u8, green: Green) -> Self {
        if !green.settled() {
            return Self::default();
        }
        let means = usize::from(means);
        Self {
            benches: (people * (1 + means) / (2 * TO_A_BENCH)).min(MOST_BENCHES),
            stalls: (sellers * means / (2 * TO_A_STALL)).min(MOST_STALLS),
            trough: Some(if means > 0 && green.core_m() > KERB_FROM_M {
                Prop::StoneTrough
            } else {
                Prop::Trough
            }),
        }
    }
}

/// One thing on the square: where, and the way its front looks.
#[derive(Clone, Copy, Debug)]
pub struct Set {
    pub prop: Prop,
    pub at: Vec2,
    pub front: Vec2,
}

/// Whether a thing of radius `r` at `p` leaves the ways and the knots free.
fn free(valley: &Valley, square: &Square, ways: &[Way], p: Vec2, r: f32) -> bool {
    let on_way = ways.iter().any(|way| {
        way.line.windows(2).any(|s| {
            plan::off_segment(p.into(), s[0].into(), s[1].into()) < way.half + r + WAY_ROOM_M
        })
    });
    let apart = |o: [f32; 2], keep: f32| p.distance(o.into()) > keep + r;
    !on_way
        && plan::knots(valley)
            .into_iter()
            .all(|k| apart(k, KNOT_ROOM_M))
        && (0..4).all(|i| apart(square.lamp(i), 0.6))
        && apart(square.barn, 7.0)
        && apart(square.silo, 6.0)
        && valley.homes.iter().all(|h| apart(*h, 8.5))
        && valley.workshops.iter().all(|w| apart(*w, 8.0))
}

/// All that stands on the square. `paved` is whether this land lays stones.
pub fn layout(
    valley: &Valley,
    green: Green,
    ways: &[Way],
    fittings: Fittings,
    paved: bool,
) -> Vec<Set> {
    let well = Vec2::from(valley.square);
    let square = Square::new(valley);
    let mut out: Vec<Set> = Vec::new();
    // Round the well at growing distances until there is room.
    let place = |out: &mut Vec<Set>, prop: Prop, from: f32, turn: f32| {
        let spot = (0..4).flat_map(|ring| (0..36).map(move |k| (ring, k)));
        let found = spot
            .map(|(ring, k)| {
                let a = turn + k as f32 / 36.0 * TAU;
                (well + Vec2::from_angle(a) * (from + 1.7 * ring as f32), a)
            })
            .find(|(at, _)| {
                free(valley, &square, ways, *at, prop.radius())
                    && out
                        .iter()
                        .all(|o| o.at.distance(*at) > o.prop.radius() + prop.radius() + 0.6)
            });
        if let Some((at, a)) = found {
            // Towards the well, as nearly as whoever set it down cared.
            let askew = 0.35 * (hash(out.len() as i32, 811) - 0.5);
            out.push(Set {
                prop,
                at,
                front: -Vec2::from_angle(a + askew),
            });
        }
    };
    if let Some(trough) = fittings.trough {
        place(&mut out, trough, TROUGH_M, 0.9);
    }
    let edge = green.core_m().max(9.0);
    for k in 0..fittings.stalls {
        place(&mut out, Prop::Stall, edge - 3.0, 2.2 + 0.75 * k as f32);
    }
    for k in 0..fittings.benches {
        place(&mut out, Prop::Bench, edge - 1.2, 0.3 + 1.3 * k as f32);
    }
    if paved && green.core_m() > KERB_FROM_M {
        out.extend(kerb(well, green.core_m(), ways));
    }
    out
}

/// Stones on edge about the paving, open where a way crosses.
fn kerb(well: Vec2, r: f32, ways: &[Way]) -> impl Iterator<Item = Set> {
    let n = (TAU * r / KERB_M) as i32;
    (0..n).filter_map(move |k| {
        let out = Vec2::from_angle(k as f32 / n as f32 * TAU);
        let at = well + out * (r + 0.10 * (hash(k, 821) - 0.5));
        let crossed = ways.iter().any(|way| {
            way.line.windows(2).any(|s| {
                plan::off_segment(at.into(), s[0].into(), s[1].into()) < way.half + 0.5 * KERB_M
            })
        });
        let stands = !crossed && hash(k, 823) > KERB_LOST;
        // Either way round, so that the pieces differ.
        let front = if hash(k, 827) < 0.5 { out } else { -out };
        stands.then_some(Set {
            prop: Prop::Kerb,
            at,
            front,
        })
    })
}

/// The turn that brings a thing's front, +z, to look along `front` on the map.
pub fn yaw(front: Vec2) -> f32 {
    front.x.atan2(-front.y).rem_euclid(2.0 * PI)
}

#[cfg(test)]
mod tests {
    use super::super::{green, ways};
    use super::*;
    use kepler_sim::Homeland;
    use kepler_sim::Sim;
    use kepler_sim::clock::YEAR;

    fn count(all: &[Set], prop: Prop) -> usize {
        all.iter().filter(|s| s.prop == prop).count()
    }

    #[test]
    fn a_square_is_furnished_by_years_people_and_silver() {
        let old = Green::after(392, 120, 60, true);
        let young = Green::after(214, 52, 2, false);
        assert_eq!(Fittings::after(400, 60, 2, young), Fittings::default());
        let (poor, rich) = (
            Fittings::after(400, 60, 0, old),
            Fittings::after(400, 60, 2, old),
        );
        assert_eq!((poor.stalls, poor.trough), (0, Some(Prop::Trough)));
        assert!(rich.stalls > 1 && rich.benches > poor.benches);
        assert_eq!(rich.trough, Some(Prop::StoneTrough));
        assert_eq!(Fittings::after(400, 0, 2, old).stalls, 0, "nothing to sell");
    }

    #[test]
    fn everything_has_its_room_and_the_ways_stay_open() {
        let fittings = Fittings {
            benches: MOST_BENCHES,
            stalls: MOST_STALLS,
            trough: Some(Prop::StoneTrough),
        };
        for land in Homeland::ALL {
            let valley = Valley::generate_in(land, 7);
            let over = green::ways(&valley, 120, &[]);
            let old = Green::after(392, 120, 60, true);
            let all = layout(&valley, old, &over, fittings, true);
            println!("{land}: {} pieces of kerb", count(&all, Prop::Kerb));
            assert!(count(&all, Prop::Kerb) > 20, "{land}");
            assert_eq!(count(&all, Prop::StoneTrough), 1, "{land}");
            assert!(count(&all, Prop::Stall) > 1, "{land}");
            assert!(count(&all, Prop::Bench) > 2, "{land}");
            let square = Square::new(&valley);
            for set in all.iter().filter(|s| s.prop != Prop::Kerb) {
                assert!(free(&valley, &square, &over, set.at, set.prop.radius()));
            }
            let grown = Green::after(207, 69, 20, false);
            let young = layout(&valley, grown, &over, fittings, true);
            assert_eq!(count(&young, Prop::Kerb), 0, "{land}: a kerb in year 20");
        }
    }

    #[test]
    fn the_sims_own_numbers_furnish_it() {
        for land in Homeland::ALL {
            let mut sim = Sim::found(land, 7);
            for years in [2, 18, 40] {
                sim.advance(years * YEAR);
                let world = sim.world();
                let valley = Valley::generate_in(land, 7);
                let built = super::super::built(world, &valley);
                let green = Green::of(world, built);
                let now = Fittings::of(world, green);
                println!(
                    "{land} year {}: {} people, {} p, core {:.1} m, {now:?}",
                    world.tick / YEAR,
                    world.residents.len(),
                    middling_silver(world),
                    green.core_m(),
                );
                assert_eq!(now == Fittings::default(), world.tick < 5 * YEAR, "{land}");
            }
            assert!(ways(land).paved || land != Homeland::Valley);
        }
    }

    #[test]
    fn a_front_looks_where_it_is_told() {
        for a in [0.0, 1.0, 2.5, 4.0] {
            let front = Vec2::from_angle(a);
            let shown = Quat::from_rotation_y(yaw(front)) * Vec3::Z;
            assert!(shown.distance(Vec3::new(front.x, 0.0, -front.y)) < 1e-5);
        }
    }
}
