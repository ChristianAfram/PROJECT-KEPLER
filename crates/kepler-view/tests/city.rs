//! Gate C8, as far as it can be held before the simulation fills a `Growth`: on
//! histories made up for it. What is drawn is what is counted, and what stands,
//! stands.

mod made_up;

use std::collections::BTreeSet;

use kepler_sim::growth::{Era, Growth};
use kepler_sim::valley::Valley;
use kepler_view::city::faces::{BORDER, Kind};
use kepler_view::city::geo::{P, Slab, off_line, p};
use kepler_view::city::plan::{Apart, City, House, Site, State};
use kepler_view::city::woods;

use made_up::Past;

fn all_houses(city: &City, growth: &Growth) -> Vec<Vec<House>> {
    let quarter = |(q, g): (usize, &kepler_sim::growth::Grown)| {
        (0..usize::from(g.houses))
            .map(|n| city.place(growth, q, n))
            .map(|h| h.unwrap_or_else(|| panic!("no place in quarter {q} of {}", growth.year)))
            .collect()
    };
    growth.quarters.iter().enumerate().map(quarter).collect()
}

/// Where and how a house stands, without what a rebuilding may change.
fn stands(h: &House) -> ([f32; 2], f32, [f32; 2]) {
    (h.at, h.facing, h.size)
}

/// Small settlements in every land and one of each larger kind.
fn pasts() -> Vec<Past> {
    let mut all = Vec::new();
    for (i, land) in kepler_sim::Homeland::ALL.into_iter().enumerate() {
        for seed in 0..3 {
            all.push(made_up::at_water(Past {
                land,
                seed: 20 + 7 * seed + i as u64,
                ..made_up::town()
            }));
        }
    }
    all.extend([made_up::village(), made_up::city(), made_up::fallen()]);
    all
}

#[test]
fn city_c8_every_counted_house_has_a_place_and_no_standing_house_moves() {
    for past in pasts() {
        let valley = Valley::generate_in(past.land, past.seed);
        let site = Site::of(&valley);
        let last = past.heads[past.heads.len() - 1].0;
        let mut before: Vec<Vec<House>> = Vec::new();
        for year in (0..=last).step_by(100).chain([last]) {
            let growth = past.growth(year);
            let now = all_houses(&City::new(&site, &growth), &growth);
            for (q, (old, new)) in before.iter().zip(&now).enumerate() {
                assert!(old.len() <= new.len());
                for (n, (a, b)) in old.iter().zip(new).enumerate() {
                    let who = format!("{} {}, seed {}: {q}/{n}", past.name, past.land, past.seed);
                    assert_eq!(stands(a), stands(b), "{who} moved by {year}");
                }
            }
            before = now;
        }
    }
}

/// A house is rebuilt in the way of its day and never back into an older one, the
/// oldest first, and as many are new as the counts say.
#[test]
fn city_c8_old_houses_give_way_by_their_years_and_never_come_back() {
    for past in [made_up::town(), made_up::city()] {
        let site = Site::of(&Valley::generate_in(past.land, past.seed));
        let last = past.heads[past.heads.len() - 1].0;
        let city = City::new(&site, &past.growth(last));
        let mut before: Vec<Vec<House>> = Vec::new();
        for year in (0..=last).step_by(20) {
            let growth = past.growth(year);
            let now = all_houses(&city, &growth);
            for (old, new) in before.iter().zip(&now) {
                let back = old.iter().zip(new).filter(|(a, b)| a.era > b.era).count();
                assert_eq!(back, 0, "{} {year}: new houses grew old", past.name);
            }
            before = now;
        }
        let growth = past.growth(last);
        for (grown, houses) in growth.quarters.iter().zip(&before) {
            if houses.len() < 200 || grown.older() == grown.era {
                continue;
            }
            let share = |of: &[House]| {
                let new = of.iter().filter(|h| h.era == grown.era).count();
                new as f64 / of.len() as f64
            };
            let counted = f64::from(grown.renewed) / 255.0;
            // What burnt was rebuilt before its turn.
            let burnt = f64::from(grown.burnt_share) / 255.0;
            let off = share(houses) - counted;
            assert!(off > -0.09 && off < 0.09 + burnt, "{off} of {counted}");
            let (first, rest) = houses.split_at(houses.len() / 2);
            assert!(share(first) >= share(rest) - 0.02, "{}", past.name);
        }
    }
}

#[test]
fn city_c8_the_founders_village_is_the_one_of_today() {
    let (mut along, mut by_chance) = (0, 0);
    for past in pasts() {
        let valley = Valley::generate_in(past.land, past.seed);
        let site = Site::of(&valley);
        let growth = past.growth(past.heads[past.heads.len() - 1].0);
        let city = City::new(&site, &growth);
        for (n, home) in valley.homes.iter().enumerate() {
            let h = city.place(&growth, 0, n).expect("a founder's plot");
            let at = [h.at[0] + valley.square[0], h.at[1] + valley.square[1]];
            assert!((at[0] - home[0]).hypot(at[1] - home[1]) < 0.02);
        }
        // Those houses were strung along the lanes that the plan goes by.
        let lanes = |turned: f64| {
            let turn = |a: &P| P::polar(a.angle() + turned, a.len());
            site.lanes
                .iter()
                .map(|l| l.iter().map(turn).collect())
                .collect::<Vec<Vec<P>>>()
        };
        let near = |lanes: &[Vec<P>]| {
            let is = |h: &&P| {
                lanes
                    .iter()
                    .any(|l| (12.9..30.1).contains(&off_line(**h, l)))
            };
            site.homes.iter().take(60).filter(is).count()
        };
        along += near(&lanes(0.0));
        by_chance += near(&lanes(0.45));
    }
    assert!(
        along * 2 > by_chance * 3,
        "{along} at the lanes, {by_chance} at any"
    );
}

#[test]
fn city_c8_houses_keep_off_each_other_the_water_and_the_streets() {
    for past in pasts() {
        let valley = Valley::generate_in(past.land, past.seed);
        let site = Site::of(&valley);
        let growth = past.growth(past.heads[past.heads.len() - 1].0);
        let city = City::new(&site, &growth);
        let (river, wide) = city.river_line();
        let widest = wide.iter().copied().fold(0.0, f64::max);
        let mut all: Vec<(Slab, usize, usize)> = Vec::new();
        for (q, g) in growth.quarters.iter().enumerate() {
            let lots = &city.lots(q)[..usize::from(g.houses)];
            for lot in lots {
                let wet = off_line(lot.slab.at, &river) < widest;
                let least = (0..river.len())
                    .min_by(|a, b| {
                        river[*a]
                            .to(lot.slab.at)
                            .total_cmp(&river[*b].to(lot.slab.at))
                    })
                    .map_or(0.0, |i| wide[i]);
                assert!(!wet || off_line(lot.slab.at, &river) > least + 4.0);
            }
            // The founders' own houses are nearer to each other than a plan allows.
            let from = if q == 0 {
                site.homes.len().min(lots.len())
            } else {
                0
            };
            all.extend(lots[from..].iter().enumerate().map(|(n, l)| (l.slab, q, n)));
        }
        all.sort_by(|a, b| a.0.at.x.total_cmp(&b.0.at.x));
        for (i, a) in all.iter().enumerate() {
            let near = all[i + 1..]
                .iter()
                .take_while(|b| b.0.at.x - a.0.at.x < 60.0);
            for b in near {
                assert!(
                    !a.0.hits(&b.0),
                    "{} seed {}: {a:?} {b:?}",
                    past.name,
                    past.seed
                );
            }
        }
    }
}

#[test]
fn city_c8_every_street_lies_on_an_arm_or_leads_to_one() {
    for past in pasts() {
        let valley = Valley::generate_in(past.land, past.seed);
        let site = Site::of(&valley);
        let growth = past.growth(past.heads[past.heads.len() - 1].0);
        let city = City::new(&site, &growth);
        for (q, g) in growth.quarters.iter().enumerate() {
            let way = |w: u32| city.way(q, w);
            let doors: BTreeSet<u32> = city.lots(q)[..usize::from(g.houses)]
                .iter()
                .map(|l| l.way)
                .collect();
            for door in doors {
                // Streets end at older ones, so this comes to an end.
                let mut at = door;
                while matches!(way(at).kind, Kind::Street) {
                    let ends = way(at).ends;
                    let next = ends.into_iter().filter(|w| *w != BORDER).min();
                    let next = next.expect("a street ends somewhere");
                    assert!(next < at, "{at} hangs on {next}");
                    // And truly meets it.
                    let line = &way(at).line;
                    let end = if ends[0] == next {
                        line[0]
                    } else {
                        line[line.len() - 1]
                    };
                    assert!(off_line(end, &way(next).line) < 1.0, "{at} misses {next}");
                    at = next;
                }
                assert_ne!(way(at).kind, Kind::Border);
            }
        }
    }
}

#[test]
fn city_c8_lived_in_empty_and_fallen_are_as_many_as_counted() {
    for past in [made_up::fallen(), made_up::city()] {
        let valley = Valley::generate_in(past.land, past.seed);
        let site = Site::of(&valley);
        let growth = past.growth(past.heads[past.heads.len() - 1].0);
        let city = City::new(&site, &growth);
        for (q, g) in growth.quarters.iter().enumerate() {
            let states = city.states(&growth, q);
            let count = |s: State| states.iter().filter(|t| **t == s).count();
            assert_eq!(states.len(), usize::from(g.houses));
            assert_eq!(count(State::LivedIn), usize::from(g.lived_in));
            assert_eq!(count(State::Empty), usize::from(g.empty));
            assert_eq!(
                count(State::Roofless) + count(State::Gone),
                usize::from(g.fallen())
            );
        }
    }
}

#[test]
fn city_c8_other_histories_make_other_places_and_one_history_the_same() {
    let past = made_up::city();
    let valley = Valley::generate_in(past.land, past.seed);
    let site = Site::of(&valley);
    // The same ground; the ways came from elsewhere and people came earlier.
    let mut other = made_up::city();
    for (i, arm) in other.arms.iter_mut().enumerate() {
        arm.bearing = arm.bearing.wrapping_add(9_000 + 1_500 * i as u16);
    }
    other.heads = vec![
        (0, 200.0),
        (300, 6_000.0),
        (700, 40_000.0),
        (1_240, 72_000.0),
    ];
    let places = |past: &Past| {
        let growth = past.growth(1_240);
        let houses = all_houses(&City::new(&site, &growth), &growth);
        houses
            .into_iter()
            .skip(1)
            .flatten()
            .map(|h| h.at)
            .collect::<Vec<_>>()
    };
    let (one, again, two) = (places(&past), places(&past), places(&other));
    assert_eq!(one, again);
    let near = |a: &&[f32; 2]| two.iter().any(|b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1.0);
    let shared = one.iter().filter(near).count();
    assert!(shared * 2 < one.len(), "{shared} of {}", one.len());
}

#[test]
fn city_c8_what_is_added_later_leaves_the_plan_as_if_made_at_once() {
    for past in [made_up::city(), made_up::fallen()] {
        let valley = Valley::generate_in(past.land, past.seed);
        let site = Site::of(&valley);
        let last = past.heads[past.heads.len() - 1].0;
        let mut city = City::new(&site, &past.growth(0));
        for year in (0..=last).step_by(60).chain([last]) {
            let growth = past.growth(year);
            let had = city.quarters();
            let new = city.grow(&growth);
            assert_eq!(new, growth.quarters.len() - had, "only new ones are laid");
            let whole = City::new(&site, &growth);
            assert_eq!(
                all_houses(&city, &growth),
                all_houses(&whole, &growth),
                "{year}"
            );
        }
    }
}

#[test]
fn city_c8_woods_shrink_and_come_back_only_where_people_left() {
    let mut trees = 0;
    for past in pasts().into_iter().chain([made_up::mega()]) {
        let valley = Valley::generate_in(past.land, past.seed);
        let site = Site::of(&valley);
        let last = past.heads[past.heads.len() - 1].0;
        let spots: Vec<P> = (-60..=60)
            .flat_map(|i| (-60..=60).map(move |j| p(150.0 * f64::from(i), 150.0 * f64::from(j))))
            .collect();
        // The ground farmed least and most so far says who left what.
        let mut before: Option<(f64, Vec<bool>)> = None;
        for year in (0..=last).step_by(120).chain([last]) {
            let farmed = woods::farmed(&past.growth(year));
            let now: Vec<bool> = spots.iter().map(|at| site.is_wood(*at, farmed)).collect();
            trees += now.iter().filter(|t| **t).count();
            if let Some((most, then)) = &before {
                for ((at, was), is) in spots.iter().zip(then).zip(&now) {
                    let left = farmed < *most && at.len() < *most;
                    assert!(*was || !is || left, "{} {year}: {at:?}", past.name);
                }
            }
            before = Some((farmed, now));
        }
    }
    assert!(trees > 10_000);
}

#[test]
fn city_c8_a_town_turns_to_its_river_and_its_wall_to_its_houses() {
    for past in [made_up::town(), made_up::city(), made_up::fallen()] {
        let valley = Valley::generate_in(past.land, past.seed);
        let site = Site::of(&valley);
        let growth = past.growth(past.heads[past.heads.len() - 1].0);
        let city = City::new(&site, &growth);
        let (river, _) = city.river_line();
        let mut quays = 0.0;
        for a in &city.apart {
            match a {
                Apart::Quay { line, .. } => quays += line[0].to(line[line.len() - 1]),
                // Nothing great stands farther out than the first houses beyond the ring.
                Apart::Seat { face, .. } => assert!(face.middle().len() < 700.0),
                _ => {}
            }
        }
        assert!(quays > 60.0, "{}: {quays}", past.name);
        let all = growth.quarters.iter().enumerate();
        let lots = all.flat_map(|(q, g)| &city.lots(q)[..usize::from(g.houses)]);
        let at_bank = lots.filter(|l| off_line(l.slab.at, &river) < 75.0).count();
        assert!(at_bank >= 12, "{}: {at_bank}", past.name);
    }
}

/// Ten million: every place found, and at most the promised time for them.
#[test]
fn city_c8_a_megacity_finds_all_its_places() {
    let past = made_up::mega();
    let valley = Valley::generate_in(past.land, past.seed);
    let site = Site::of(&valley);
    let growth = past.growth(1_880);
    assert!(growth.heads() > 9_900_000);
    assert!(growth.quarters.iter().any(|q| q.first == Era::Wires));
    let city = City::new(&site, &growth);
    let houses: usize = all_houses(&city, &growth).iter().map(Vec::len).sum();
    assert_eq!(houses, growth.houses() as usize);
    let far = |q: usize| {
        city.lots(q)
            .iter()
            .map(|l| l.slab.at.to(p(0.0, 0.0)))
            .fold(0.0, f64::max)
    };
    assert!((0..city.quarters()).map(far).fold(0.0, f64::max) < 24_000.0);
}
