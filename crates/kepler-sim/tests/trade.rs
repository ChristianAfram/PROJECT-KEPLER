//! For gate W6: loads between villages, seen from close up. The long run of the gate
//! itself is `w6` in `planet.rs`.

use std::sync::OnceLock;

use kepler_sim::clock::DAY;
use kepler_sim::coarse::log::Told;
use kepler_sim::continent::{Continent, Far};
use kepler_sim::ids::{EventId, SettlementId};
use kepler_sim::ledger::{Food, Money};
use kepler_sim::planet::Planet;
use kepler_sim::planet::ways::{Crossing, Grade};
use kepler_sim::settlements::{Life, Order, Place, Settlement};

const NOTHING: Vec<String> = Vec::new();

/// A continent on which many villages deal with each other.
fn busy() -> &'static Continent {
    static LAND: OnceLock<Continent> = OnceLock::new();
    LAND.get_or_init(|| {
        let mut land = Continent::new(Planet::new(1)).expect("room for four villages");
        land.advance_years(450, 2);
        land
    })
}

/// All that a village tells of loads, with when.
fn loads(village: &Settlement) -> Vec<(Far, i64, Told)> {
    let Life::Coarse(far) = &village.life else {
        panic!("somebody looks at {}", village.id);
    };
    let entries = far.counts.log.entries().iter().zip(0..);
    let loads =
        entries.filter(|(e, _)| matches!(e.told, Told::LoadsSent { .. } | Told::LoadsCame { .. }));
    loads
        .map(|(entry, n)| {
            let past = Place::Counts(EventId(n));
            let village = village.id;
            (Far { village, past }, entry.day.into(), entry.told)
        })
        .collect()
}

#[test]
fn every_load_is_on_both_books_and_has_its_cause_in_the_other_village() {
    let land = busy();
    assert_eq!(land.audit(), NOTHING);
    let (mut sent, mut came) = (0, 0);
    for village in land.villages() {
        for (far, day, told) in loads(village) {
            let causes = land.causes(far);
            let there = causes[0];
            assert_ne!(there.village, village.id);
            let (then, words) = land.tell(there).expect("it is told there");
            assert!(then <= day * DAY, "{words}");
            // And one at home.
            assert_eq!(causes[1].village, village.id);
            match told {
                Told::LoadsSent { kg, ask, .. } => sent += i64::from(kg) * i64::from(ask),
                Told::LoadsCame { sent, kg, ask } => {
                    assert!(words.contains("were sold to"), "{words}");
                    assert_eq!(land.find(sent), Some(there));
                    came += i64::from(kg) * i64::from(ask);
                }
                _ => unreachable!(),
            }
        }
    }
    let pence: i64 = land.trade().dealt.values().map(|d| d.pence).sum();
    assert!(pence > 0);
    assert_eq!((sent, came), (pence, pence));
}

#[test]
fn ways_grow_where_loads_went() {
    let land = busy();
    let trade = land.trade();
    let grown = trade.turns.iter().filter(|t| t.to > t.from);
    let mut count = 0;
    for turn in grown {
        count += 1;
        assert!(!turn.by.is_empty(), "{turn:?} has no cause");
        for load in &turn.by {
            let (tick, words) = (land.find(*load).and_then(|f| land.tell(f))).expect("told");
            assert!(
                tick <= turn.tick && words.contains("were sold to"),
                "{words}"
            );
        }
    }
    assert!(count > 20, "{count}");
    assert!(!trade.bridges.is_empty());
    for bridge in &trade.bridges {
        let way = land.ways().history().ways.get(&bridge.link);
        assert!(way.is_none_or(|w| w.crossing == Some(Crossing::Bridge) || w.since > bridge.tick));
        for paid in bridge.by {
            let far = land.find(paid).expect("told");
            assert!(land.tell(far).expect("told").1.contains("for a bridge"));
            assert!(!land.causes(far).is_empty());
        }
    }
}

/// The two that dealt most with each other and still live.
fn partners(land: &Continent) -> (SettlementId, SettlementId) {
    let lives = |id: SettlementId| land.villages()[id.index()].over.is_none();
    let dealt = land.trade().dealt.iter();
    let both = dealt.filter(|((a, b), _)| lives(*a) && lives(*b));
    let (pair, _) = both.max_by_key(|(_, d)| d.loads).expect("some dealt");
    *pair
}

#[test]
fn what_was_cited_is_found_after_somebody_looked() {
    let mut land = busy().clone();
    let (seller, buyer) = partners(&land);
    let last = land.trade().dealt[&(seller, buyer)].last;
    let told = |land: &Continent| {
        let far = land.find(last).expect("cited");
        land.tell(far).expect("told")
    };
    let before = told(&land);
    assert!(land.joined(seller, buyer, Grade::Faint));
    assert!(land.apply(Order::Look(seller)));
    assert!(matches!(
        land.find(last).map(|f| f.past),
        Some(Place::World(_))
    ));
    assert_eq!(told(&land), before);
    assert!(land.apply(Order::LookAway(seller)));
    land.advance_months(1, 2);
    assert_eq!(told(&land), before);
    assert!(land.apply(Order::Look(seller)));
    assert_eq!(told(&land), before);
}

#[test]
fn a_watched_village_deals_with_the_others() {
    let mut land = busy().clone();
    let (seller, buyer) = partners(&land);
    for id in [seller, buyer] {
        assert!(land.apply(Order::Look(id)));
    }
    let of = |land: &Continent, id: SettlementId| {
        let Life::Full(sim) = &land.villages()[id.index()].life else {
            panic!("nobody looks at {id}");
        };
        let world = sim.world();
        assert_eq!(world.audit(), NOTHING);
        let loads = world.events.iter().filter(|e| {
            use kepler_sim::events::EventKind::Counted;
            matches!(
                e.kind,
                Counted(Told::LoadsSent { .. } | Told::LoadsCame { .. })
            )
        });
        let book = (
            world.food.volume(Food::Road),
            world.money.volume(Money::Road),
        );
        (loads.count(), book)
    };
    let before = [of(&land, seller), of(&land, buyer)];
    land.advance_years(6, 2);
    let after = [of(&land, seller), of(&land, buyer)];
    assert!(after[0].0 + after[1].0 > before[0].0 + before[1].0);
    assert!(after != before);
    assert_eq!(land.audit(), NOTHING);
}
