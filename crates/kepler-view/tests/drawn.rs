//! Gate C8, the picture: what is drawn of a settlement holds the numbers it was
//! drawn from, near and far, and stays within what a graphics card can bear.

mod made_up;

use std::sync::Arc;

use bevy::math::Vec3;
use kepler_sim::continent::Continent;
use kepler_sim::growth::Growth;
use kepler_sim::planet::Planet;
use kepler_sim::settlements::{Order, Settlement as Settled};
use kepler_sim::valley::Valley;
use kepler_view::city::draw::{Cells, Road};
use kepler_view::city::picture::Settlement;
use kepler_view::city::pieces::{Piece, Use, burning};
use kepler_view::city::spread::spread;

use made_up::Past;

/// What the brief allows: houses drawn singly, triangles, bytes.
const MOST_SINGLES: usize = 100_000;
const MOST_TRIANGLES: usize = 2_200_000;
const MOST_BYTES: usize = 62_000_000;
/// From the middle of the picture to its corner, radians: more than the camera has
/// in a window twice as wide as high.
const CORNER: f32 = 0.65;

fn last_year(past: &Past) -> u16 {
    past.heads[past.heads.len() - 1].0
}

fn valley(past: &Past) -> Valley {
    Valley::generate_in(past.land, past.seed)
}

/// Every history half-way and at its end.
fn moments() -> Vec<(Arc<Past>, Growth)> {
    let pasts = made_up::all().into_iter().map(Arc::new);
    let both = pasts.flat_map(|past| {
        let last = last_year(&past);
        [last / 2, last].map(|year| (past.clone(), past.growth(year)))
    });
    both.collect()
}

fn count(pieces: &[Piece], used: Use) -> usize {
    let of = pieces.iter().filter(|p| p.used == used && p.houses > 0);
    of.map(|p| p.houses as usize).sum()
}

fn people(pieces: &[Piece]) -> u32 {
    pieces.iter().map(|p| p.people).sum()
}

fn volume(pieces: &[Piece]) -> f32 {
    let houses = pieces.iter().filter(|p| p.houses > 0);
    houses.map(Piece::volume).sum()
}

#[test]
fn city_c8_near_and_far_show_the_counted_houses_and_people() {
    for (past, growth) in moments() {
        let mut settlement = Settlement::default();
        settlement.follow(&valley(&past), &growth, 0);
        let picture = settlement.picture();
        for (q, (drawn, grown)) in picture.parts.iter().zip(&growth.quarters).enumerate() {
            let who = format!("{} {}: quarter {q}", past.name, growth.year);
            for (which, pieces) in [("near", &drawn.near), ("far", &drawn.far)] {
                let homes = count(pieces, Use::Home);
                assert_eq!(homes, usize::from(grown.lived_in), "{who} {which}");
                let empty = count(pieces, Use::Empty);
                assert_eq!(empty, usize::from(grown.empty), "{who} {which}");
                let ruins = count(pieces, Use::Ruin);
                assert!(ruins <= usize::from(grown.fallen()), "{who} {which}");
                let expected = if grown.lived_in > 0 { grown.heads } else { 0 };
                assert_eq!(people(pieces), expected, "{who} {which}");
                let nobody = |p: &Piece| p.used == Use::Home || p.people == 0;
                assert!(pieces.iter().all(nobody), "{who}: light in an empty house");
            }
            let (near, far) = (volume(&drawn.near), volume(&drawn.far));
            assert!((near - far).abs() <= 0.06 * near, "{who}: {near} and {far}");
        }
        for drawn in &picture.parts {
            let houses = |of: &[Piece]| of.iter().map(|p| p.houses).sum::<u32>();
            assert_eq!(houses(&drawn.wide), houses(&drawn.near), "{}", past.name);
            assert_eq!(people(&drawn.wide), people(&drawn.near), "{}", past.name);
        }
        assert!(picture.parts.len() == growth.quarters.len() + 1);
    }
}

#[test]
fn city_c8_as_many_lamps_burn_as_the_counted_people_have() {
    const AWAKE: f32 = 0.4;
    for (past, growth) in moments() {
        let mut settlement = Settlement::default();
        settlement.follow(&valley(&past), &growth, 0);
        for (drawn, grown) in settlement.picture().parts.iter().zip(&growth.quarters) {
            let heads = if grown.lived_in > 0 { grown.heads } else { 0 };
            let expected = heads as f32 * AWAKE / 2.0;
            for pieces in [&drawn.near, &drawn.far, &drawn.wide] {
                let lamps = burning(pieces, AWAKE);
                let off = (lamps - expected).abs();
                assert!(off <= 0.001 * expected + 0.01, "{}: {lamps}", past.name);
                assert!(burning(pieces, 0.0) == 0.0);
            }
            let is_busy = drawn.streets.iter().any(|road| road.busy > 0.0);
            assert!(heads > 0 || !is_busy, "{}: people of nowhere", past.name);
        }
    }
}

#[test]
fn city_c8_the_picture_stays_within_its_budget() {
    let past = made_up::mega();
    let growth = past.growth(last_year(&past));
    let mut settlement = Settlement::default();
    settlement.follow(&valley(&past), &growth, 0);
    let picture = settlement.picture();
    let houses: usize = growth.quarters.iter().map(|q| usize::from(q.houses)).sum();
    assert!(houses > 3 * MOST_SINGLES, "{houses}");
    let mb = picture.bytes() as f32 / 1e6;
    let mut worst = (0, 0);
    for i in 0..5 {
        for j in 0..5 {
            for up in [40.0, 900.0] {
                let [x, z] = [i, j].map(|v| (v as f32 - 2.0) * 2_000.0);
                let eye = Vec3::new(x, up, z);
                for turn in 0..6u8 {
                    let (z, x) = (f32::from(turn) * std::f32::consts::FRAC_PI_3).sin_cos();
                    let ahead = Vec3::new(x, -0.3, z);
                    let (singles, triangles) = picture.seen_from(eye, ahead, CORNER);
                    worst = (worst.0.max(singles), worst.1.max(triangles));
                }
            }
        }
    }
    let far = picture.seen_from(Vec3::Y * 10_000.0, Vec3::NEG_Y, CORNER);
    println!(
        "{houses} houses: {mb:.1} MB, {} batches, {} sheets; at worst {} single houses and {} triangles, {} from 10 km",
        picture.batches.len(),
        picture.sheets.len(),
        worst.0,
        worst.1,
        far.1,
    );
    assert_eq!(far.0, 0, "single houses from 10 km");
    assert!(worst.0 <= MOST_SINGLES, "{} single houses", worst.0);
    assert!(worst.1.max(far.1) <= MOST_TRIANGLES, "{worst:?} {far:?}");
    assert!(picture.bytes() <= MOST_BYTES, "{mb} MB");
}

#[test]
fn city_c8_a_new_quarter_leaves_the_drawing_of_the_old_ones() {
    let past = made_up::city();
    let after = past.growth(last_year(&past));
    let mut before = after.clone();
    before.quarters.pop();
    let valley = valley(&past);
    let mut settlement = Settlement::default();
    assert_eq!(
        settlement.follow(&valley, &before, 0),
        before.quarters.len()
    );
    let old = settlement.picture().parts;
    assert_eq!(settlement.follow(&valley, &after, 0), 1);
    let new = settlement.picture().parts;
    for q in 0..before.quarters.len() {
        assert!(Arc::ptr_eq(&old[q], &new[q]), "quarter {q} was drawn again");
    }
    assert_eq!(settlement.follow(&valley, &after, 0), 0);
}

#[test]
fn city_c8_from_orbit_nobody_is_lost() {
    for (past, growth) in moments() {
        let cells = spread(&growth);
        let heads: u32 = growth.quarters.iter().map(|q| q.heads).sum();
        let light: f32 = cells.values().map(|c| c.light).sum();
        assert!((light - heads as f32).abs() <= 0.001 * heads as f32 + 1.0);
        let is_share = |v: f32| (0.0..=1.0).contains(&v);
        assert!(cells.values().all(|c| is_share(c.grey)), "{}", past.name);
        assert!(heads == 0 || cells.values().any(|c| c.grey > 0.0));
    }
}

/// A settlement of the planet whose houses the village scene draws one by one, with
/// everybody in them: the city adds the ways that are gone, and nobody.
#[test]
fn city_c8_of_a_real_village_only_its_ways_are_added() {
    let mut land = Continent::new(Planet::new(1)).expect("room for four villages");
    land.advance_years(200, 2);
    let ways = |v: &&Settled| Growth::of(&land, v.id).map_or(0, |growth| growth.arms.len());
    let most = land.living().max_by_key(ways).expect("somebody lives").id;
    assert!(land.apply(Order::Look(most)));
    let growth = Growth::of(&land, most).expect("it is there");
    let (homeland, seed) = land.ground_of(most).expect("it has ground");
    let valley = Valley::generate_in(homeland, seed);
    let shown = usize::from(growth.quarters[0].houses);
    assert!(!growth.arms.is_empty() && shown > 0);

    let mut settlement = Settlement::default();
    settlement.follow(&valley, &growth, shown);
    let picture = settlement.picture();
    assert!(settlement.is_village());
    let [ways] = &picture.parts[..] else {
        panic!("more than its ways");
    };
    // No house, no field that nobody counted, no wood cleared that nobody felled.
    assert!(ways.near.is_empty() && ways.far.is_empty() && ways.wide.is_empty());
    assert!(ways.rebuilt.is_empty() && ways.yards.is_empty() && ways.trees.is_empty());
    let no_ground = [&ways.cells, &ways.closed, &ways.tilled];
    assert!(no_ground.iter().all(|cells| **cells == Cells::default()));
    assert!(ways.streets.iter().all(|street| street.busy == 0.0));
    // Each begins in the village and goes the way it says.
    let ends = |road: &Road| road.line.last().map(|at| at.len());
    let farthest = ways.streets.iter().filter_map(ends).fold(0.0, f64::max);
    assert!(farthest > 1_500.0, "only {farthest} m");
    for road in &ways.streets {
        let start = road.line[0];
        let is_joined = start.len() < 100.0
            || ways
                .streets
                .iter()
                .any(|other| !std::ptr::eq(road, other) && other.is_near(start, 35.0));
        assert!(is_joined, "a way begins at {start:?}, by itself");
    }

    // A way that nobody remembers is gone from the books, and from the ground.
    let mut fewer = growth.clone();
    fewer.arms.remove(0);
    settlement.follow(&valley, &fewer, shown);
    let mut anew = Settlement::default();
    anew.follow(&valley, &fewer, shown);
    let lines = |of: &Settlement| {
        let parts = of.picture().parts;
        let roads = parts.iter().flat_map(|part| &part.streets);
        roads.map(|road| road.line.clone()).collect::<Vec<_>>()
    };
    assert_eq!(lines(&settlement), lines(&anew));
}
