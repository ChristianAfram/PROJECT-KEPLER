//! Shrines and feasts in worlds left to themselves. What they do when faith is set
//! by hand is tested in `systems::shrines`, which alone can set it.

mod common;

use std::collections::BTreeMap;

use common::Gated;
use kepler_sim::clock::YEAR;
use kepler_sim::gods::God;
use kepler_sim::{EventKind, Homeland, Sim, Tradition, WithGods};

#[test]
fn every_shrine_and_feast_has_its_causes_and_no_god_is_feasted_twice_a_year() {
    let lived = |land: Homeland| {
        let mut sim = Sim::found_among(land, 1, Tradition::Living, WithGods::On).ordered();
        sim.advance_years(15);
        let world = sim.world();
        let mut feasted = BTreeMap::new();
        let mut finished = 0;
        for event in world.events.iter() {
            let god = match event.kind {
                EventKind::FeastHeld { god, grams, .. } => {
                    assert!(grams > 0, "{land}");
                    Some(god)
                }
                EventKind::ShrineFinished { .. } => {
                    finished += 1;
                    None
                }
                EventKind::ShrineBegun { .. }
                | EventKind::ShrineWorn { .. }
                | EventKind::ShrineRuined { .. } => None,
                _ => continue,
            };
            let walked = world.events.chain_to_origin(event.id);
            assert!(walked.is_some(), "{land}: no why for {:?}", event.kind);
            if let Some(god) = god {
                let last = feasted.insert(god == God::You, event.tick);
                assert!(last.is_none_or(|t| event.tick - t >= YEAR), "{land}");
            }
        }
        assert!(finished > 0, "{land}: no shrine");
        assert!(!feasted.is_empty(), "{land}: no feast");
        assert_eq!(world.audit(), Vec::<String>::new(), "{land}");
    };
    std::thread::scope(|s| {
        for lands in Homeland::ALL.chunks(2) {
            s.spawn(move || lands.iter().for_each(|land| lived(*land)));
        }
    });
}
