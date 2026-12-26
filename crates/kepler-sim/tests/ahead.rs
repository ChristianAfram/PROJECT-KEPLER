//! Gate W7: a village where somebody walks runs ahead of the others within its month.

use std::sync::LazyLock;

use kepler_sim::clock::{DAY, HOUR, MONTH};
use kepler_sim::commands::Command;
use kepler_sim::continent::Continent;
use kepler_sim::gods::WithGods;
use kepler_sim::ids::SettlementId;
use kepler_sim::planet::Planet;
use kepler_sim::settlements::ahead::Moment;
use kepler_sim::settlements::{Life, Order};

/// Forty years on: several villages, with loads and weddings between them.
fn world() -> Continent {
    static WORLD: LazyLock<Continent> = LazyLock::new(|| {
        let mut now = Continent::new(Planet::new(7)).expect("room");
        now.advance_years(40, 3);
        now
    });
    WORLD.clone()
}

const HERE: SettlementId = SettlementId(0);

/// A month walked in steps of a minute, an hour and a day is the month passed at once,
/// in every village and between them.
#[test]
fn a_month_walked_is_the_month_passed() {
    let mut passed = world();
    assert!(passed.apply(Order::Look(HERE)));
    let mut walked = passed.clone();
    for minute in 1..=2 * DAY {
        assert!(walked.run_ahead(HERE, minute));
    }
    for hour in 49..=72 {
        assert!(walked.run_ahead(HERE, hour * HOUR));
    }
    for day in 4..=30 {
        assert!(walked.run_ahead(HERE, day * DAY));
    }
    assert!(!walked.run_ahead(HERE, 9 * MONTH), "past the month's end");
    assert_eq!(walked.villages()[0].ahead(), MONTH - 1);
    assert_eq!(walked.tick(), passed.tick());
    for months in [1, 11] {
        walked.advance_months(months, 3);
        passed.advance_months(months, 2);
        assert_eq!(walked.hash(), passed.hash());
        assert_eq!(walked.audit(), Vec::<String>::new());
    }
}

/// In the month of the visit nothing changes elsewhere.
#[test]
fn a_visit_leaves_every_other_village_as_it_would_have_been() {
    let mut alone = world();
    let mut visited = alone.clone();
    assert!(visited.apply(Order::Look(HERE)));
    for hour in 1..=700 {
        visited.run_ahead(HERE, hour * HOUR);
    }
    let others = |now: &Continent| -> Vec<_> {
        let others = now.villages().iter().filter(|v| v.id != HERE);
        others.map(|v| (v.id, v.life.hash())).collect()
    };
    assert_eq!(others(&visited), others(&alone), "while it is ahead");
    visited.advance_months(1, 3);
    alone.advance_months(1, 3);
    assert_eq!(others(&visited), others(&alone), "when they have caught up");
    assert_eq!(visited.audit(), Vec::<String>::new());
}

/// Whoever leaves on any day finds the same minute on coming back within the month, and
/// the village is counted again only once the month is over.
#[test]
fn who_comes_back_within_the_month_finds_it_as_it_was() {
    let mut now = world();
    assert!(now.apply(Order::Look(HERE)));
    for day in [1, 9, 17, 29] {
        assert!(now.run_ahead(HERE, day * DAY + 11 * HOUR));
        let left = now.hash();
        assert!(!now.apply(Order::LookAway(HERE)), "within a month");
        assert!(!now.apply(Order::Look(HERE)), "it is still open");
        assert!(!now.run_ahead(HERE, day * DAY), "time went back");
        assert_eq!(now.hash(), left);
    }
    let people = now.villages()[0].people();
    now.advance_months(1, 3);
    let after = now.villages()[0].people();
    assert!(after.iter().filter(|p| people.contains(p)).count() * 10 > people.len() * 9);
    assert!(now.apply(Order::LookAway(HERE)));
    assert_eq!(now.villages()[0].people().len(), after.len());
    assert!(now.apply(Order::Look(HERE)));
    let mut again = now.villages()[0].people();
    let mut after = after;
    again.sort_unstable();
    after.sort_unstable();
    assert_eq!(again, after, "somebody was lost or came twice");
}

/// Kept in the middle of a month, and with a power used at a minute of its own.
#[test]
fn what_is_kept_mid_month_is_the_same_when_loaded() {
    let mut now = Continent::new(Planet::new(7)).expect("room");
    now.advance_months(5, 3);
    assert!(now.apply(Order::Look(HERE)));
    let minute = 11 * DAY + 13 * HOUR + 7;
    now.run_ahead(HERE, minute);
    let given = Command::GiftGrain { tons: 5 };
    assert!(now.apply(Order::Give(HERE, given)));
    assert_eq!(now.orders()[1].tick, 5 * MONTH + minute);
    now.run_ahead(HERE, 20 * DAY);
    let load = |now: &Continent| {
        let kept = postcard::to_stdvec(&now.moment()).expect("it is plain data");
        let kept: Moment = postcard::from_bytes(&kept).expect("what was written");
        Continent::at_moment(Planet::new(7), WithGods::Off, &kept, 2).expect("room")
    };
    let mut again = load(&now);
    assert_eq!(again.hash(), now.hash(), "in the middle of the month");
    let Life::Full(sim) = &again.villages()[0].life else {
        panic!("nobody looks any more");
    };
    assert_eq!(sim.world().tick, 5 * MONTH + 20 * DAY);
    now.advance_months(3, 3);
    again.advance_months(3, 1);
    assert_eq!(again.hash(), now.hash(), "and from there on");
    assert_eq!(load(&now).hash(), now.hash(), "with the power in the past");
}
