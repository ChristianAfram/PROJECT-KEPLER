//! For gate W2: villages found villages, seen from close up. The long run of the gate
//! itself is `w2` in `planet.rs`.

use std::sync::OnceLock;

use kepler_sim::clock::{MONTH, YEAR};
use kepler_sim::coarse::found::{Founding, Why};
use kepler_sim::commands::Command;
use kepler_sim::continent::Continent;
use kepler_sim::gods::{God, WithGods};
use kepler_sim::ids::SettlementId;
use kepler_sim::ledger::{Food, Money};
use kepler_sim::narrate::describe;
use kepler_sim::people::{Person, Status};
use kepler_sim::planet::Planet;
use kepler_sim::settlements::{Life, Order, Settlement};
use kepler_sim::world::World;

const NOTHING: Vec<String> = Vec::new();

fn beginning() -> &'static Continent {
    static FIRST: OnceLock<Continent> = OnceLock::new();
    FIRST.get_or_init(|| Continent::new(Planet::new(1)).expect("room for four villages"))
}

/// At the turn of the year in which so many had been founded, and a month before.
fn founded(count: usize) -> (Continent, Continent) {
    let mut now = beginning().clone();
    for _ in 0..300 {
        now.advance_months(11, 4);
        let before = now.clone();
        now.advance_months(1, 4);
        if now.villages().len() >= 4 + count {
            return (before, now);
        }
    }
    panic!("no village founded {count} in 300 years");
}

fn world(of: &Continent, id: SettlementId) -> &World {
    match &of.villages()[id.index()].life {
        Life::Full(sim) => sim.world(),
        Life::Coarse(_) => panic!("nobody looks at {id}"),
    }
}

fn is(person: &Person, founding: &Founding, n: usize) -> bool {
    let founder = founding.people().nth(n).expect("a founder");
    person.given == founder.given
        && person.sex == founder.sex
        && person.born <= i64::from(founder.born) * MONTH
        && person.born > i64::from(founder.born - 1) * MONTH
}

#[test]
fn what_leaves_the_mother_is_what_the_daughter_has() {
    let (before, now) = founded(6);
    for daughter in &now.villages()[4..] {
        let founding = daughter.founded.as_ref().expect("a founding");
        assert_eq!(daughter.mother, Some(founding.mother));
        assert!(founding.people().count() >= 40 && founding.food() > 0 && founding.money() > 0);
        assert!(founding.tools > 0 && founding.tick % YEAR == 0);
    }
    assert_eq!(now.audit(), NOTHING);
    // Of those founded just now both books are still as they were on the first day.
    for daughter in now.villages().iter().skip(before.villages().len()) {
        let founding = daughter.founded.as_ref().expect("a founding");
        let Life::Coarse(far) = &daughter.life else {
            panic!("nobody looked");
        };
        assert_eq!(far.counts.food.opening, founding.food());
        assert_eq!(far.counts.money.opening, founding.money());
        assert_eq!(far.counts.heads(), founding.people().count() as i64);
        let founders: Vec<_> = founding.people().map(|f| f.who).collect();
        assert_eq!(daughter.people(), founders);

        let mother = founding.mother.index();
        let (then, after) = (
            before.villages()[mother].sent(),
            now.villages()[mother].sent(),
        );
        assert_eq!(after.heads - then.heads, founders.len() as i64);
        assert_eq!(after.food - then.food, founding.food());
        assert_eq!(after.money - then.money, founding.money());
        let left = now.villages()[mother].people();
        assert!(founders.iter().all(|f| !left.contains(f)));
    }
}

/// Whoever founds a village has the name that somebody would have found who looked at
/// the mother village before they went. Whom an unseen father left behind since then is
/// called after nobody known.
#[test]
fn founders_keep_their_names() {
    let (mut before, now) = founded(3);
    let founding = now.villages()[6].founded.clone().expect("a founding");
    let first = now
        .villages()
        .iter()
        .skip(4)
        .map(|v| v.founded.as_ref().expect("a founding"));
    let of_day: Vec<&_> = first.filter(|f| f.tick == now.tick()).collect();
    assert!(!of_day.is_empty());
    for new in of_day {
        assert!(before.apply(Order::Look(new.mother)) || new.mother == founding.mother);
        let people = &world(&before, new.mother).people;
        let mut here = now.villages()[new.mother.index()].people();
        here.extend(new.people().map(|f| f.who));
        for (n, founder) in new.people().enumerate() {
            // A child of the last month was not born yet.
            let born = i64::from(founder.born) * MONTH > before.tick();
            let mut known = people.iter().filter(|p| is(p, new, n));
            let elder = founder.father.or(founder.mother);
            let alone = elder.is_some_and(|e| !here.contains(&e));
            let same = known.any(|p| alone || p.surname == founder.surname);
            assert!(born || same, "{founder:?} is unknown at home");
        }
    }
}

#[test]
fn the_daughter_is_the_same_village_when_somebody_looks() {
    let (_, mut now) = founded(2);
    now.advance_years(3, 4);
    let id = SettlementId(5);
    let village = &now.villages()[5];
    let founding = village.founded.clone().expect("a founding");
    let (heads, told) = (village.life.residents(), now.how_founded(id));
    assert!(now.apply(Order::Look(id)));
    let world = world(&now, id);
    assert_eq!(world.audit(), NOTHING);
    assert_eq!(world.residents.len() as i64, heads);
    for (n, founder) in founding.people().enumerate() {
        assert!(is(&world.people[n], &founding, n), "{founder:?}");
        assert_eq!(world.people[n].surname, founder.surname);
        assert_eq!(now.villages()[5].who(n as u32), founder.who);
    }
    assert_eq!(world.food.volume(Food::Founding), founding.food());
    assert_eq!(world.money.volume(Money::Founding), founding.money());
    let tells = |now: &Continent| -> Vec<_> {
        let chain = now.how_founded(id).into_iter().skip(1);
        chain.map(|f| now.tell(f).expect("told")).collect()
    };
    assert_eq!(now.how_founded(id).len(), told.len());
    let seen = tells(&now);
    now.advance_months(5, 4);
    assert_eq!(now.audit(), NOTHING);
    assert!(now.apply(Order::LookAway(id)));
    assert_eq!((tells(&now), now.audit()), (seen, NOTHING));
}

/// A village that somebody looks at founds others too, for causes that are in its log.
#[test]
fn a_watched_village_founds_villages() {
    let mut now = beginning().clone();
    let id = SettlementId(2);
    assert!(now.apply(Order::Look(id)));
    let mut sent = None;
    for _ in 0..80 {
        now.advance_years(1, 4);
        sent = now.villages().iter().find(|v| v.mother == Some(id));
        if sent.is_some() {
            break;
        }
    }
    let daughter = sent.expect("a daughter in 80 years");
    let founding = daughter.founded.clone().expect("a founding");
    assert_eq!(now.audit(), NOTHING);
    let chain = now.how_founded(daughter.id);
    assert!(chain.len() > 2, "{chain:?}");
    let mother = world(&now, id);
    let moved = |p: &&Person| matches!(p.status, Status::Moved { .. });
    assert_eq!(
        mother.people.iter().filter(moved).count(),
        founding.people().count()
    );
    for founder in founding.people().filter(|f| f.who.village == id) {
        let known = &mother.people[founder.who.number as usize];
        assert_eq!(
            (&known.given, &known.surname),
            (&founder.given, &founder.surname)
        );
        assert!(matches!(known.status, Status::Moved { .. }));
    }
}

#[test]
fn how_time_is_cut_up_and_on_how_many_threads_never_matters() {
    let mut whole = beginning().clone();
    whole.advance_months(12 * 40, 4);
    let mut pieces = beginning().clone();
    for months in [1, 10, 2, 35, 200, 7, 225] {
        pieces.advance_months(months, 1);
    }
    assert!(whole.villages().len() > 4);
    assert_eq!(whole.hash(), pieces.hash());
}

/// Founders take along what they hold of the gods, who get nothing for a new village.
#[test]
fn a_village_with_gods_founds_villages_that_believe() {
    let land = Continent::among(Planet::new(1), WithGods::On);
    let mut now = land.expect("room for four villages");
    let belief = |v: &Settlement| match &v.life {
        Life::Coarse(far) => far.counts.belief().expect("gods").clone(),
        Life::Full(_) => panic!("nobody looks"),
    };
    while now.villages().len() < 6 {
        let before = now.clone();
        now.advance_months(12, 4);
        assert!(now.tick() < 300 * YEAR, "none founded in 300 years");
        // Each in the year of its founding: what befalls it later is its own.
        for daughter in &now.villages()[before.villages().len()..] {
            let mother = daughter.mother.expect("a mother");
            let (theirs, own) = (belief(&before.villages()[mother.index()]), belief(daughter));
            for god in God::ALL {
                let (was, is) = (theirs.of(god).trust.mean(), own.of(god).trust.mean());
                assert!((was - is).abs() < 120.0, "{god}: {was} and {is}");
            }
        }
    }
    assert_eq!(now.audit(), NOTHING);
    let id = now.villages()[4].id;
    assert!(now.apply(Order::Look(id)));
    assert_eq!(now.audit(), NOTHING);
    assert!(now.apply(Order::Give(id, Command::Rain { mm: 10 })));
    now.advance_months(14, 4);
    assert!(now.apply(Order::LookAway(id)));
    now.advance_years(20, 4);
    assert_eq!(now.audit(), NOTHING);
}

/// Whoever marries into another village stays who they are, there and in both logs.
#[test]
fn people_marry_into_other_villages() {
    let mut now = beginning().clone();
    let stranger = |v: &Settlement| {
        let people = v.people().into_iter().filter(|w| w.village != v.id);
        let founders: Vec<_> = v
            .founded
            .iter()
            .flat_map(|f| f.people())
            .map(|f| f.who)
            .collect();
        people.filter(|w| !founders.contains(w)).collect::<Vec<_>>()
    };
    let wed = (0..150).find_map(|_| {
        now.advance_years(1, 4);
        let mut living = now.living();
        living.find_map(|v| Some((v.id, *stranger(v).first()?)))
    });
    let (home, who) = wed.expect("a wedding in 150 years");
    assert_eq!(now.audit(), NOTHING);
    // Nobody is in two places.
    let mut all: Vec<_> = now.living().flat_map(Settlement::people).collect();
    let heads = all.len();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), heads);

    assert!(now.apply(Order::Look(home)));
    assert_eq!(now.audit(), NOTHING);
    assert!(stranger(&now.villages()[home.index()]).contains(&who));
    let told = |id: SettlementId, words: &str| {
        let events = world(&now, id).events.iter();
        let mut told = events.map(|e| describe(world(&now, id), e));
        told.any(|t| t.contains(words))
    };
    assert!(told(home, "came from other villages to marry"));
}

/// Dead villages stay in the history, and their place is free again.
#[test]
fn a_village_can_come_to_an_end() {
    let mut now = beginning().clone();
    let over = (0..700).find_map(|_| {
        now.advance_years(1, 4);
        now.villages()
            .iter()
            .find(|v| v.over.is_some())
            .map(|v| v.id)
    });
    let village = &now.villages()[over.expect("an end in 700 years").index()];
    assert_eq!((village.life.residents(), now.audit()), (0, NOTHING));
    assert!(!now.ways().is_settled(village.site) && !now.clone().apply(Order::Look(village.id)));
    assert!(now.living().all(|v| v.id != village.id));
    let causes = now.causes(kepler_sim::continent::Far {
        village: village.id,
        past: village.end().expect("told"),
    });
    assert!(!causes.is_empty());
}

#[test]
fn every_reason_to_leave_has_words_of_its_own() {
    let mut words: Vec<&str> = Why::ALL.iter().map(|w| w.because()).collect();
    words.sort_unstable();
    words.dedup();
    assert_eq!(words.len(), Why::ALL.len());
}
