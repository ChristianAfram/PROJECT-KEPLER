//! Stories: what a village tells of its past, and what becomes of it.

use kepler_sim::events::Refusal;
use kepler_sim::life::Choice;
use kepler_sim::save::{Archive, RealmArchive, TRUNK};
use kepler_sim::{
    Bonds, Command, EventKind, Homeland, PersonId, Realm, Roads, Sim, Tradition, WithGods,
    WithMyths,
};

/// A world of one land with everything there is, stories as asked for.
fn found(land: Homeland, seed: u64, myths: WithMyths) -> Sim {
    let sim = Sim::found_among(land, seed, Tradition::Living, WithGods::On);
    sim.with_ties(Bonds::On).with_myths(myths)
}

/// The same of all four lands.
fn realm(seed: u64, myths: WithMyths) -> Realm {
    let realm = Realm::found_among(seed, Tradition::Living, Roads::Open, WithGods::On);
    realm.with_ties(Bonds::On).with_myths(myths)
}

// ---- worlds without myths --------------------------------------------------

#[test]
fn without_myths_the_world_is_as_it_was() {
    let founded = Sim::found_among(Homeland::Valley, 1, Tradition::Living, WithGods::On);
    let mut plain = founded.with_ties(Bonds::On);
    let mut off = plain.clone().with_myths(WithMyths::Off);
    plain.advance_years(5);
    off.advance_years(5);
    assert_eq!(plain.hash(), off.hash());
    assert!(off.world().tales.is_none() && off.world().lives.is_none());
}

/// `new --seed 3 --land woods --gods on --ties on`, `run --days 40`, `do gift-grain
/// 5`, `run --days 25` by the build that wrote version 9.
#[test]
fn a_save_from_before_myths_has_none_and_the_same_hash() {
    let old = include_bytes!("data/woods.v9");
    assert_eq!(old[8..12], 9_u32.to_le_bytes());
    let archive = Archive::from_bytes(old).expect("an older save loads");
    let loaded = archive.sim(TRUNK).expect("the trunk");
    // What that build said of it.
    assert_eq!(loaded.hash().to_string(), "432fdfa2f62fcd29");
    let mut then = found(Homeland::Woods, 3, WithMyths::Off);
    then.advance_days(40);
    then.apply(Command::GiftGrain { tons: 5 });
    then.advance_days(25);
    assert_eq!(loaded, then);
    assert!(loaded.world().ties.is_some() && loaded.world().tales.is_none());
    let again = Archive::from_bytes(&archive.to_bytes()).expect("a newer save");
    assert_eq!(again, archive);
}

/// `new --seed 4 --land all --gods on --ties on`, `run --days 780` by the same build.
#[test]
fn a_realm_from_before_myths_has_none_and_the_same_hash() {
    let old = include_bytes!("data/realm.v9");
    assert_eq!(old[8..12], 9_u32.to_le_bytes());
    let archive = RealmArchive::from_bytes(old).expect("an older save loads");
    let loaded = archive.sim(TRUNK).expect("the trunk");
    assert_eq!(loaded.hash().to_string(), "a6e649c847d7e5f9");
    let mut then = realm(4, WithMyths::Off);
    then.advance_days(780);
    assert!(loaded == then);
    let again = RealmArchive::from_bytes(&archive.to_bytes()).expect("a newer save");
    assert!(again == archive);
}

// ---- lives, which cannot be lived yet --------------------------------------

#[test]
fn a_life_is_refused_with_the_reason() {
    let person = PersonId(9_999);
    let choice = Choice::Stay;
    let commands = [
        (Command::Live { person }, Refusal::NobodyToLive),
        (Command::Choose { choice }, Refusal::NotLiving),
        (Command::LeaveLife, Refusal::NotLiving),
    ];
    for myths in [WithMyths::Off, WithMyths::On] {
        let mut sim = found(Homeland::Valley, 2, myths);
        let favour = |sim: &Sim| sim.world().gods.as_ref().map(|g| g.standing[0].held());
        let before = favour(&sim);
        for (command, why) in commands {
            let without = myths == WithMyths::Off;
            let reason = if without { Refusal::NoMyths } else { why };
            let event = sim.apply(command);
            let kind = &sim.world().events.get(event).expect("logged").kind;
            assert_eq!(
                *kind,
                EventKind::CommandRefused {
                    command,
                    why: reason
                }
            );
        }
        assert_eq!(favour(&sim), before);
        assert_eq!(sim.world().audit(), Vec::<String>::new());
    }
}

#[test]
fn myths_survive_saving_and_are_kept_in_the_past() {
    let mut sim = found(Homeland::Woods, 3, WithMyths::On);
    sim.advance_years(3);
    let bytes = Archive::new(sim.clone()).to_bytes();
    let mut loaded = Archive::from_bytes(&bytes).expect("loaded");
    assert_eq!(loaded.sim(TRUNK).expect("the trunk"), sim);
    let past = loaded.branch(TRUNK, "past", Some(kepler_sim::clock::YEAR));
    past.expect("the same past");
    let past = loaded.sim("past").expect("the past");
    assert!(past.world().tales.is_some() && past.world().lives.is_some());
}
