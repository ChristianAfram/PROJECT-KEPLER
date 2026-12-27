//! Crafts on a planet, by the rule that is on trial: born of need, passed on by who
//! meets, lost when nobody uses them, and nothing of it in the lands without the rule.

use std::sync::OnceLock;

use kepler_sim::ages::{self, crafts};
use kepler_sim::clock::YEAR;
use kepler_sim::coarse::Counts;
use kepler_sim::coarse::log::Told;
use kepler_sim::continent::Continent;
use kepler_sim::gods::WithGods;
use kepler_sim::ids::{EventId, SettlementId};
use kepler_sim::planet::Planet;
use kepler_sim::planet::lode::Thing;
use kepler_sim::rules::Rules;
use kepler_sim::settlements::{Life, Order, Settlement};
use kepler_sim::{Sim, WorkKind};

const NOTHING: Vec<String> = Vec::new();
const BY_CRAFTS: Rules = Rules {
    moves: true,
    goods: true,
    crafts: true,
};

fn planet() -> Planet {
    static PLANET: OnceLock<Planet> = OnceLock::new();
    PLANET.get_or_init(|| Planet::new(12)).clone()
}

fn begin(rules: Rules) -> Continent {
    Continent::by(planet(), WithGods::Off, rules).expect("room for four villages")
}

/// Three centuries, and what it was a year before some of its finds.
fn lively() -> &'static (Continent, Vec<(Continent, Find)>) {
    static LAND: OnceLock<(Continent, Vec<(Continent, Find)>)> = OnceLock::new();
    LAND.get_or_init(|| {
        let mut land = begin(BY_CRAFTS);
        let mut before = Vec::new();
        for year in 0..300 {
            // As soon as there is one, but not all from the first years.
            let due = year >= 20 * before.len();
            let was = due.then(|| land.clone());
            land.advance_years(1, 2);
            if let Some(was) = was
                && let Some(find) = finds(&land).into_iter().find(|f| f.tick > was.tick())
            {
                before.push((was, find));
            }
        }
        (land, before)
    })
}

#[derive(Clone, Copy, PartialEq)]
struct Find {
    village: SettlementId,
    craft: WorkKind,
    event: EventId,
    tick: i64,
}

fn counts(village: &Settlement) -> Option<&Counts> {
    match &village.life {
        Life::Coarse(far) => Some(&far.counts),
        Life::Full(_) => None,
    }
}

fn finds(land: &Continent) -> Vec<Find> {
    let mut finds = Vec::new();
    for village in land.villages() {
        let entries = counts(village).map_or(&[][..], |c| c.log.entries());
        for (entry, n) in entries.iter().zip(0..) {
            if let Told::CraftFound { craft, .. } = entry.told {
                finds.push(Find {
                    village: village.id,
                    craft,
                    event: EventId(n),
                    tick: entry.tick(),
                });
            }
        }
    }
    finds
}

#[test]
fn the_books_are_right_and_threads_do_not_matter() {
    let (land, _) = lively();
    assert_eq!(land.audit(), NOTHING);
    let mut again = begin(BY_CRAFTS);
    again.advance_years(120, 1);
    let mut other = begin(BY_CRAFTS);
    other.advance_years(120, 4);
    assert_eq!(again.hash(), other.hash());
    assert!(!finds(&again).is_empty(), "nothing was found out");
    let other_luck = begin(BY_CRAFTS).with_luck(1);
    assert_ne!(other_luck.hash(), begin(BY_CRAFTS).hash());
}

#[test]
fn a_find_cites_what_was_lived_through_and_has_what_it_takes() {
    let (land, _) = lively();
    let all = finds(land);
    assert!(all.len() > 20, "only {} finds", all.len());
    for find in all {
        let village = &land.villages()[find.village.index()];
        let log = &counts(village).expect("nobody looks").log;
        let entry = log.get(find.event).expect("it is told");
        let Told::CraftFound {
            thing,
            lived,
            years,
            ..
        } = entry.told
        else {
            panic!("no find");
        };
        // Not after years of need that waited for a thing: what it cites decided it.
        let weight = crafts::speaks(find.craft).iter().find(|s| s.0 == lived);
        let (_, weight) = weight.expect("it speaks for it");
        let rest = i64::from(years) - entry.causes().count() as i64;
        let enough = crafts::UNSHOWN * crafts::usual_need(find.craft);
        assert!(rest * weight < enough, "{:?} after {years}", find.craft);
        assert!(entry.causes().next().is_some() && years > 0);
        for cause in entry.causes() {
            let cause = log.get(cause).expect("it is told");
            assert!(cause.tick() > entry.tick() - 12 * YEAR, "{:?}", cause.told);
        }
        let needed = crafts::made_of(find.craft);
        assert!(needed.iter().any(|of| of.has(thing)));
        if matches!(thing, Thing::Clay | Thing::Stone | Thing::Wood) {
            assert!(land.planet().things_at(village.site).has(thing));
        }
    }
}

#[test]
fn without_its_memories_no_craft_is_found() {
    let (_, before) = lively();
    assert!(before.len() > 5, "only {} finds", before.len());
    let mut with_others = 0;
    for (before, find) in before {
        let comes = |forgotten: &[EventId]| {
            let mut land = before.clone();
            land.forget_for_crafts(find.village, forgotten);
            land.advance_years(1, 2);
            let same = |f: &Find| (f.village, f.craft) == (find.village, find.craft);
            let new = finds(&land).into_iter().filter(|f| f.tick > before.tick());
            new.into_iter().any(|f| same(&f)).then_some(land)
        };
        let land = comes(&[]).expect("the same year brings it again");
        let log = &counts(&land.villages()[find.village.index()]).expect("nobody looks");
        let entry = log.log.get(find.event).expect("it is told");
        let cited: Vec<EventId> = entry.causes().collect();
        assert!(comes(&cited).is_none(), "{:?} needs no need", find.craft);
        let others = log.remembers().into_iter();
        let others = others.filter(|e| *e < find.event && !cited.contains(e));
        let others: Vec<EventId> = others.take(cited.len()).collect();
        with_others += u32::from(comes(&others).is_some());
    }
    // It matters which memories are gone.
    assert!(2 * with_others as usize > before.len(), "{with_others}");
}

#[test]
fn a_craft_is_only_lost_when_none_has_stood_for_a_lifetime() {
    let (land, _) = lively();
    let (mut lost, mut shown) = (0, 0);
    for village in land.villages() {
        let Some(counts) = counts(village) else {
            continue;
        };
        let mut last = [None; 16];
        for entry in counts.log.entries() {
            match entry.told {
                Told::Finished { work, .. } => last[work as usize] = None,
                Told::Ruined { work, .. } => last[work as usize] = Some(entry.tick()),
                Told::CraftShown { craft, by, .. } => {
                    shown += 1;
                    last[craft as usize] = Some(entry.tick());
                    assert_ne!(by.home, village.id);
                    assert!(land.find(by).is_some(), "it is told there");
                }
                Told::CraftFound { craft, .. } => last[craft as usize] = Some(entry.tick()),
                Told::CraftsBrought { crafts } => {
                    assert!(village.mother.is_some());
                    for craft in crafts.iter() {
                        last[craft as usize] = Some(entry.tick());
                    }
                }
                Told::CraftLost { craft } => {
                    lost += 1;
                    let since = last[craft as usize].expect("one stood or was known");
                    assert!(entry.tick() - since >= 29 * YEAR);
                }
                _ => {}
            }
        }
    }
    assert!(lost > 5 && shown > 5, "{lost} lost, {shown} shown");
}

#[test]
fn the_names_of_the_ages_count_the_same_people() {
    let (land, _) = lively();
    let years = ages::years(land);
    assert_eq!(years.len(), 300);
    let people: i64 = land.living().map(|v| v.life.residents()).sum();
    assert_eq!(years.last().expect("300 years").people, people);
    for year in &years {
        assert!(year.with.iter().all(|w| (0..=year.people).contains(w)));
    }
    let told = ages::name(&years);
    assert!(told.windows(2).all(|w| w[0].from <= w[1].from));
}

/// Its people know nothing of dung yards while somebody looks, and go on afterwards.
#[test]
fn whoever_looks_sees_the_eight_works_and_takes_nothing_away() {
    let mut land = lively().0.clone();
    let new = |c: &Counts| c.works.standing().filter(|w| !w.kind.is_of_all()).count();
    let some = land
        .living()
        .find(|v| counts(v).is_some_and(|c| new(c) > 0));
    let id = some.expect("one of the new works stands").id;
    let before = counts(&land.villages()[id.index()]).cloned();
    let before = before.expect("nobody looks");
    assert!(land.apply(Order::Look(id)));
    let Life::Full(sim) = &land.villages()[id.index()].life else {
        panic!("somebody looks");
    };
    assert!(sim.world().works.standing().all(|w| w.kind.is_of_all()));
    land.advance_years(1, 2);
    assert!(land.apply(Order::LookAway(id)));
    assert_eq!(land.audit(), NOTHING);
    let after = counts(&land.villages()[id.index()]).expect("nobody looks");
    let known = |c: &Counts| c.crafts().expect("they know some").known;
    assert_eq!(known(after), known(&before));
    assert_eq!(new(after), new(&before));
    land.advance_years(2, 2);
    assert_eq!(land.audit(), NOTHING);
}

#[test]
fn without_the_rule_there_is_nothing_of_it() {
    let mut land = begin(Rules::default());
    land.advance_years(60, 2);
    for village in land.villages() {
        let counts = counts(village).expect("nobody looks");
        assert!(counts.crafts().is_none());
        assert!(counts.works.built.iter().all(|w| w.kind.is_of_all()));
        let of_it = |t: &Told| matches!(t, Told::CraftFound { .. } | Told::CraftsBrought { .. });
        assert!(!counts.log.entries().iter().any(|e| of_it(&e.told)));
    }
    assert_eq!(WorkKind::ALL[..], WorkKind::EVERY[..8]);
    let valley = Sim::new(3);
    assert!(valley.world().works.built.is_empty());
}
