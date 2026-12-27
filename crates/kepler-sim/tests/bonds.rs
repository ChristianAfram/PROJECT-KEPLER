//! Settlements that live off each other alone, by the rule of bonds that is still on
//! trial: where food and silver come from, and what is left of it when somebody looks.

use std::sync::OnceLock;

use kepler_sim::coarse::Counts;
use kepler_sim::coarse::log::Told;
use kepler_sim::continent::Continent;
use kepler_sim::gods::WithGods;
use kepler_sim::planet::Planet;
use kepler_sim::rules::Rules;
use kepler_sim::settlements::{Life, Order};

const NOTHING: Vec<String> = Vec::new();

/// A continent on which they have lived off each other for so long.
fn lively() -> &'static Continent {
    static LAND: OnceLock<Continent> = OnceLock::new();
    LAND.get_or_init(|| {
        let rules = Rules {
            bonds: true,
            ..Rules::default()
        };
        let land = Continent::by(Planet::new(SEED), WithGods::Off, rules);
        let mut land = land.expect("room for four villages");
        land.advance_years(YEARS, 2);
        land
    })
}

const SEED: u64 = 12;
const YEARS: u32 = 400;

fn counts(land: &Continent) -> impl Iterator<Item = &Counts> {
    land.villages().iter().map(|v| match &v.life {
        Life::Coarse(far) => &far.counts,
        Life::Full(_) => panic!("somebody looks at {}", v.id),
    })
}

#[test]
fn nothing_comes_from_beyond_the_planet() {
    let land = lively();
    assert_eq!(land.audit(), NOTHING);
    let (mut earned, mut sent, mut received) = (0, 0, 0);
    for c in counts(land) {
        assert_eq!((c.food.sold, c.food.bought), (0, 0));
        assert_eq!(c.money.earned, c.silver.mined);
        earned += c.money.earned;
        sent += c.money.sent + c.money.founders;
        received += c.money.received;
    }
    // All of it was dug out of a lode, and each lode only holds so much.
    assert_eq!(earned, land.silver().dug());
    assert!(earned > 0);
    assert!(sent >= received);
    for lode in land.silver().lodes.values() {
        assert!((0..=lode.full).contains(&lode.left));
    }
}

#[test]
fn villages_feed_and_supply_each_other() {
    let land = lively();
    let by_loads: i64 = counts(land).map(|c| c.food.received).sum();
    assert!(by_loads > 0);
    assert!(!land.goods().shops.is_empty());
    let told = |is: fn(&Told) -> bool| {
        let logs = counts(land).flat_map(|c| c.log.entries());
        logs.filter(|e| is(&e.told)).count()
    };
    assert!(told(|t| matches!(t, Told::SilverDug { .. })) > 0);
    // They are no worse off for it than any village alone.
    let homes = || counts(land).flat_map(|c| &c.homes);
    let short = homes().filter(|h| h.short).count();
    assert!(short * 10 < homes().count());
}

#[test]
fn the_books_stay_right_where_somebody_looks() {
    let mut land = lively().clone();
    let dug = |c: &&Counts| c.silver.mined;
    let most = counts(&land)
        .zip(land.villages())
        .max_by_key(|(c, _)| dug(c));
    let id = most.expect("a village").1.id;
    assert!(land.apply(Order::Look(id)));
    assert_eq!(land.audit(), NOTHING);
    land.advance_months(14, 2);
    assert_eq!(land.audit(), NOTHING);
    assert!(land.apply(Order::LookAway(id)));
    land.advance_years(10, 2);
    assert_eq!(land.audit(), NOTHING);
}

#[test]
fn threads_change_nothing() {
    let (mut one, mut many) = (lively().clone(), lively().clone());
    one.advance_years(5, 1);
    many.advance_years(5, 4);
    assert_eq!(one.hash(), many.hash());
}
