//! What the villages of a world of many are called and what they remember.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use kepler_sim::annals::{MOST, What, Whither, YEARS};
use kepler_sim::clock::{DAY, YEAR};
use kepler_sim::continent::Continent;
use kepler_sim::continent::names::REACH_KM;
use kepler_sim::gods::WithGods;
use kepler_sim::ids::SettlementId;
use kepler_sim::planet::Planet;
use kepler_sim::planet::sphere::distance_km;
use kepler_sim::settlements::{Life, Order, Place};

static PLANET: LazyLock<Planet> = LazyLock::new(|| Planet::new(7));

fn begun(gods: WithGods) -> Continent {
    Continent::among(PLANET.clone(), gods).expect("room for four villages")
}

/// 160 years, and how many people there were at every turn of them.
static OLD: LazyLock<(Continent, Vec<Vec<i64>>)> = LazyLock::new(|| {
    let mut now = begun(WithGods::Off);
    let mut counted = Vec::new();
    loop {
        let of = now.villages().iter();
        counted.push(of.map(|v| v.life.residents()).collect());
        if now.tick() >= 160 * YEAR {
            return (now, counted);
        }
        now.advance_years(1, 4);
    }
});

/// Every entry tells of something that is there, and why it was can be walked to where
/// no cause is known.
fn can_be_asked_why(now: &Continent) {
    for village in now.villages() {
        let annals = village.annals();
        for place in annals.cited() {
            let mut at = kepler_sim::continent::Far {
                village: village.id,
                past: place,
            };
            assert!(now.tell(at).is_some(), "{} cites nothing", village.id);
            let mut steps = 0;
            while let Some(cause) = now.causes(at).first() {
                at = *cause;
                steps += 1;
            }
            let first = place == village.beginning() && village.mother.is_none();
            assert!(first || steps > 0, "{}: no cause", village.id);
        }
    }
}

#[test]
fn every_village_has_a_name_that_no_other_near_by_has() {
    let (now, _) = &*OLD;
    assert!(now.villages().len() > 8, "too few to tell");
    let site = |id: SettlementId| now.planet().site(now.villages()[id.index()].site).unwrap();
    for village in now.villages() {
        let name = now.name(village.id);
        assert!(!name.is_empty() && name.is_ascii(), "{name:?}");
        let named = &village.annals().names()[0];
        assert_eq!(named.because, village.beginning());
        assert_eq!(named.since, village.founded.as_ref().map_or(0, |f| f.tick));
        for other in now.living().filter(|v| v.id != village.id) {
            let km = distance_km(site(village.id).place, site(other.id).place);
            assert!(now.name(other.id) != name || km > REACH_KM, "{name}");
        }
    }
    let all: BTreeSet<_> = now.villages().iter().map(|v| now.name(v.id)).collect();
    assert_eq!(
        all.len(),
        now.villages().len(),
        "none is given twice so soon"
    );
}

#[test]
fn annals_do_not_depend_on_threads_or_spans() {
    let mut one = begun(WithGods::On);
    let mut other = one.clone();
    one.advance_years(12, 1);
    for months in [5, 40, 1, 98] {
        other.advance_months(months, 4);
    }
    assert_eq!(one.hash(), other.hash());
    let annals = |c: &Continent| {
        c.villages()
            .iter()
            .map(|v| v.annals().clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(annals(&one), annals(&other));
}

#[test]
fn heads_of_a_hundred_years_and_of_the_decades_before_are_there() {
    let (now, counted) = &*OLD;
    let mut long = 0;
    for village in now.villages() {
        let born = village.founded.as_ref().map_or(0, |f| f.tick) / YEAR;
        let kept: BTreeMap<i64, u32> = village.annals().people().collect();
        let year = now.tick() / YEAR;
        for (at, heads) in &kept {
            let then = &counted[*at as usize];
            assert_eq!(i64::from(*heads), then[village.id.index()], "year {at}");
        }
        if village.over.is_none() {
            for at in born.max(year - YEARS as i64 + 1)..=year {
                assert!(kept.contains_key(&at), "{}: year {at}", village.id);
            }
            for at in (born..year).step_by(10) {
                assert!(kept.contains_key(&at), "{}: year {at}", village.id);
            }
            long += u32::from(year - born > 110);
        }
        assert!(kept.len() <= YEARS + 10 + 16);
    }
    assert!(long >= 4);
}

/// What the annals say in sums and events, the logs say one by one.
#[test]
fn great_events_and_sums_are_those_of_the_logs() {
    let (now, _) = &*OLD;
    can_be_asked_why(now);
    for village in now.villages() {
        let Life::Coarse(far) = &village.life else {
            panic!("nobody looked");
        };
        let annals = village.annals();
        assert!(annals.great().len() <= MOST);
        assert!(matches!(annals.great()[0].what, What::Founded { .. }));
        let daughters = now
            .villages()
            .iter()
            .filter(|v| v.mother == Some(village.id));
        for daughter in daughters {
            let heads = daughter.founded.as_ref().unwrap().people().count() as u32;
            assert_eq!(annals.left()[&Whither::Founded(daughter.id)], heads);
        }
        let gone: u32 = annals
            .left()
            .iter()
            .filter(|(w, _)| matches!(w, Whither::Beyond(_)))
            .map(|(_, n)| n)
            .sum();
        let mut told = 0;
        for entry in far.counts.log.entries() {
            if let kepler_sim::coarse::log::Told::Left { heads, .. } = entry.told {
                told += u32::from(heads);
            }
        }
        assert_eq!(gone, told);
        let ends = |w: &What| matches!(w, What::Over { .. });
        let last = annals.great().last().unwrap();
        assert_eq!(village.over.is_some(), ends(&last.what));
    }
    let news = now.news(0);
    assert!(news.is_sorted_by_key(|n| n.great.tick));
    let founded = news
        .iter()
        .filter(|n| matches!(n.great.what, What::Founded { .. }));
    assert_eq!(founded.count() + 4, now.villages().len());
    for n in &news {
        let words = now.tell_news(n);
        // As `v12`; how many people there were may well be said.
        let number = |w: &str| {
            w.parse::<SettlementId>()
                .is_ok_and(|id| id.to_string() == w)
        };
        assert!(!words.split(' ').any(number), "{words}");
    }
}

/// Whoever looks sees the same annals, and what happens then goes into them as well.
#[test]
fn looking_changes_no_annals_but_goes_on_with_them() {
    let mut now = OLD.0.clone();
    let id = SettlementId(1);
    let of = |c: &Continent| c.villages()[1].annals().clone();
    now.advance_months(7, 4);
    let what = |c: &Continent| {
        of(c)
            .great()
            .iter()
            .map(|g| (g.tick, g.what))
            .collect::<Vec<_>>()
    };
    let before = of(&now);
    assert!(now.apply(Order::Look(id)));
    assert!(before.cited().all(|p| matches!(p, Place::Counts(_))));
    assert!(of(&now).cited().all(|p| matches!(p, Place::World(_))));
    can_be_asked_why(&now);
    assert_eq!(of(&now).names()[0].name, before.names()[0].name);
    let seen = what(&now);
    assert!(now.apply(Order::LookAway(id)));
    assert_eq!(what(&now), seen, "it was read twice");
    assert!(now.apply(Order::Look(id)));
    now.run_ahead(id, 3 * DAY);
    now.advance_years(3, 4);
    assert!(of(&now).people().count() > before.people().count());
    assert!(now.apply(Order::LookAway(id)));
    now.advance_years(2, 4);
    can_be_asked_why(&now);
    let years: Vec<i64> = of(&now).people().map(|(year, _)| year).collect();
    assert_eq!(*years.last().unwrap(), now.tick() / YEAR);
    assert!(years.is_sorted_by(|a, b| a < b));
}

#[test]
fn a_village_can_be_called_anew_and_keeps_its_old_name() {
    let mut now = begun(WithGods::Off);
    now.advance_years(3, 4);
    let (id, old) = (SettlementId(2), now.name(SettlementId(2)).to_string());
    let because = now.villages()[2].beginning();
    let hash = now.hash();
    for (name, place) in [
        ("", because),
        ("Two\nlines", because),
        (old.as_str(), because),
        ("Hero", Place::Counts(kepler_sim::EventId(9_999_999))),
    ] {
        assert!(!now.rename(id, name, place), "{name:?}");
    }
    assert_eq!(now.hash(), hash);
    assert!(now.rename(id, " Gretas Rest ", because));
    assert_ne!(now.hash(), hash);
    assert_eq!(now.name(id), "Gretas Rest");
    let annals = now.villages()[2].annals();
    assert_eq!(annals.names().len(), 2);
    assert_eq!(annals.name_at(now.tick() - 1), old);
    assert_eq!(annals.names()[1].since, now.tick());
}
