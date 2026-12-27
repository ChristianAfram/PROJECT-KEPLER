//! Villages that people leave for others, by the rule of moves that is still on trial:
//! both books, both logs, and what is left of it when somebody looks.

use std::sync::OnceLock;

use kepler_sim::coarse::log::Told;
use kepler_sim::coarse::moves::Draw;
use kepler_sim::continent::{Continent, Far};
use kepler_sim::gods::WithGods;
use kepler_sim::ids::{EventId, SettlementId};
use kepler_sim::planet::Planet;
use kepler_sim::rules::Rules;
use kepler_sim::settlements::{Life, Order, Place};

const NOTHING: Vec<String> = Vec::new();

fn begin() -> Continent {
    let rules = Rules {
        moves: true,
        goods: false,
        ..Rules::default()
    };
    Continent::by(Planet::new(1), WithGods::Off, rules).expect("room for four villages")
}

/// A continent on which many have gone from one village to another.
fn lively() -> &'static Continent {
    static LAND: OnceLock<Continent> = OnceLock::new();
    LAND.get_or_init(|| {
        let mut land = begin();
        land.advance_years(400, 2);
        land
    })
}

fn told(land: &Continent, id: SettlementId) -> Vec<(Far, Told)> {
    let Life::Coarse(far) = &land.villages()[id.index()].life else {
        panic!("somebody looks at {id}");
    };
    let entries = far.counts.log.entries().iter().zip(0..);
    let at = |n| Far {
        village: id,
        past: Place::Counts(EventId(n)),
    };
    entries.map(|(entry, n)| (at(n), entry.told)).collect()
}

/// Where most have come to and somebody still lives.
fn busiest(land: &Continent) -> SettlementId {
    let lives = |id: &SettlementId| land.villages()[id.index()].over.is_none();
    let went = land.moves().went.iter().filter(|((_, to), _)| lives(to));
    let most = went.max_by_key(|(_, kin)| kin.heads).expect("some went");
    most.0.1
}

#[test]
fn every_move_is_on_both_books_and_both_cite_what_decided_it() {
    let land = lively();
    assert_eq!(land.audit(), NOTHING);
    let (mut went, mut came) = (0, 0);
    let mut seen = [false; 4];
    for village in land.villages() {
        for (far, event) in told(land, village.id) {
            match event {
                Told::WentTo {
                    village: to,
                    heads,
                    draw,
                    here,
                    there,
                    called_by,
                } => {
                    went += heads;
                    seen[draw as usize] = true;
                    // The numbers bear out the reason, and it says so.
                    let better = match draw {
                        Draw::Work => there > here,
                        Draw::Food | Draw::Safety => there < here,
                        Draw::Kin => there > 0 && called_by.is_some(),
                    };
                    let (_, words) = land.tell(far).expect("told");
                    assert!(better, "{words}");
                    // They had left first, and that is told at home.
                    let causes = land.causes(far);
                    let left = causes.iter().find(|c| c.village == village.id);
                    let left = left.and_then(|c| land.tell(*c)).expect("why they left");
                    assert!(left.1.contains("left"), "{words} because {}", left.1);
                    let called = called_by.map(|c| land.find(c).expect("found again"));
                    assert!(called.is_none_or(|c| c.village == to && causes[0] == c));
                }
                Told::CameFrom {
                    sent, heads, draw, ..
                } => {
                    came += heads;
                    let decided = land.find(sent).expect("found again");
                    assert_eq!(land.causes(far)[0], decided);
                    assert_eq!(decided.village, sent.home);
                    let Place::Counts(n) = decided.past else {
                        panic!("nobody ever looked");
                    };
                    let there = told(land, sent.home)[n.index()].1;
                    assert!(
                        matches!(there, Told::WentTo { village: v, heads: h, draw: d, .. }
                        if (v, h, d) == (village.id, heads, draw))
                    );
                    // A low store is no reason to come.
                    let words = land.causes(far).into_iter().filter_map(|c| land.tell(c));
                    assert!(words.into_iter().all(|(_, w)| !w.contains("ran low")));
                }
                _ => {}
            }
        }
    }
    let kin: u32 = land.moves().went.values().map(|k| k.heads).sum();
    assert_eq!((went, came), (kin, kin));
    assert!(went > 500, "{went}");
    assert!(seen.iter().filter(|s| **s).count() >= 3, "{seen:?}");
}

#[test]
fn the_books_stay_right_where_somebody_looks() {
    let mut land = lively().clone();
    let to = busiest(&land);
    let went = land.moves().went.iter();
    let from = went.filter(|((_, t), _)| *t == to);
    let from = from.max_by_key(|(_, kin)| kin.heads).expect("some came");
    let from = from.0.0;
    let heads = |land: &Continent, id: SettlementId| land.villages()[id.index()].life.residents();
    for id in [to, from] {
        let before = heads(&land, id);
        if land.villages()[id.index()].over.is_none() {
            assert!(land.apply(Order::Look(id)));
        }
        assert_eq!(heads(&land, id), before);
        assert_eq!(land.audit(), NOTHING);
    }
    land.advance_months(14, 2);
    assert_eq!(land.audit(), NOTHING);
    assert!(land.apply(Order::LookAway(to)));
    land.advance_years(10, 2);
    assert_eq!(land.audit(), NOTHING);
}

#[test]
fn moves_are_the_same_on_one_thread_and_on_four() {
    let (mut one, mut four) = (begin(), begin());
    one.advance_years(120, 1);
    four.advance_years(120, 4);
    assert_eq!(one.hash(), four.hash());
    let mut without = Continent::new(Planet::new(1)).expect("room for four villages");
    without.advance_years(120, 4);
    assert!(without.moves().went.is_empty());
    assert_ne!(without.hash(), one.hash());
}
