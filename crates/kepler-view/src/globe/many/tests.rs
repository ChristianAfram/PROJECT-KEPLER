//! The world of many without a window: time passes by exactly what the pace
//! asks, every village can be reached on the map, its page tells what the sim
//! holds, and a thousand villages cost the picture little.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use bevy::math::{DVec3, Vec2};
use bevy::prelude::*;
use kepler_sim::Command;
use kepler_sim::clock::{MONTH, YEAR};
use kepler_sim::continent::Continent;
use kepler_sim::homeland::Homeland;
use kepler_sim::ids::SettlementId;
use kepler_sim::planet::RADIUS_KM;
use kepler_sim::planet::ways::Grade;
use kepler_sim::settlements::Life;

use super::draw::{self, Lens};
use super::living::{Living, Pace, Snapshot, Village, WAY_POINTS, Way, roomy};
use super::runner::{Ask, Many};
use super::{Night, Watched, before_the_eye, panels};
use crate::globe::camera::GlobeView;
use crate::globe::places::{Place, Places};

const SCREEN: Vec2 = Vec2::new(1600.0, 900.0);

fn begun() -> (u64, Continent) {
    static MADE: OnceLock<(u64, Continent)> = OnceLock::new();
    MADE.get_or_init(|| roomy(7)).clone()
}

/// A world some generations on, with daughters.
fn grown() -> &'static (Living, Snapshot) {
    static MADE: OnceLock<(Living, Snapshot)> = OnceLock::new();
    MADE.get_or_init(|| {
        let (seed, continent) = begun();
        let mut living = Living::new(seed, continent, 2);
        living.months(12 * 150);
        let snapshot = living.snapshot(true);
        assert!(snapshot.villages.len() > 8, "{}", snapshot.villages.len());
        (living, snapshot)
    })
}

#[test]
fn a_pause_and_each_pace_advance_the_sim_exactly() {
    let (seed, continent) = begun();
    let mut direct = continent.clone();
    let mut living = Living::new(seed, continent, 2);
    for _ in 0..100 {
        assert!(!living.pass(0.1));
    }
    assert_eq!(living.tick(), 0, "paused");

    let mut months = 0;
    for (pace, seconds, more) in [
        (Pace::Year, 4.0, 12),
        (Pace::Decade, 5.0, 120),
        (Pace::Century, 3.0, 600),
    ] {
        living.set_pace(pace);
        // Frames of a fiftieth of a second.
        for _ in 0..(seconds * 50.0) as u32 {
            living.pass(0.02);
        }
        months += more;
        assert_eq!(living.tick(), i64::from(months) * MONTH, "{pace:?}");
    }
    living.set_pace(Pace::Paused);
    assert!(!living.pass(10.0));
    direct.advance_months(months, 1);
    assert_eq!(
        living.continent.hash(),
        direct.hash(),
        "the sim and no more"
    );
}

#[test]
fn until_something_happens_stops_at_the_next_village() {
    let (seed, continent) = begun();
    let mut living = Living::new(seed, continent, 2);
    living.set_pace(Pace::Until);
    let mut calls = 0;
    while living.pace == Pace::Until {
        living.pass(0.0);
        calls += 1;
        assert!(calls <= 100);
    }
    let snapshot = living.snapshot(true);
    let (village, times) = snapshot.stopped.expect("something happened");
    assert_eq!((times, village), (1, 4), "the first daughter");
    assert_eq!(snapshot.villages.len(), 5);
    assert_eq!(snapshot.tick % YEAR, 0);
    let news = snapshot.news.last().expect("told");
    assert_eq!(news.village, 4);
    assert!(
        news.words.contains(&*snapshot.villages[4].name),
        "{}",
        news.words
    );
}

#[test]
fn every_village_alive_is_on_the_map_and_can_be_reached() {
    let (living, snapshot) = grown();
    let alive: Vec<u32> = living.continent.living().map(|v| v.id.0).collect();
    assert_eq!(alive.len(), snapshot.living as usize);
    let mut named: Vec<u32> = (0..snapshot.places.len())
        .filter_map(|k| snapshot.places.get(k)?.village)
        .collect();
    named.sort_unstable();
    assert_eq!(named, alive);
    for id in alive {
        let village = &snapshot.villages[id as usize];
        let view = GlobeView::over(village.at, 40.0);
        let lens = Lens::new(view.pose(|_| village.height_km), SCREEN);
        let at = lens
            .pixel(village.at * (RADIUS_KM + village.height_km))
            .expect("in sight");
        assert!(lens.holds(at, 0.0));
        assert_eq!(draw::pick(snapshot, &lens, at), Some(id));
    }
}

#[test]
fn the_page_tells_what_the_sim_holds() {
    let (living, snapshot) = grown();
    let continent = &living.continent;
    for settlement in continent.villages() {
        let id = settlement.id.0;
        let page = living.page(id).expect("a page");
        let village = &snapshot.villages[id as usize];
        if settlement.over.is_none() {
            assert_eq!(i64::from(village.people), settlement.life.residents());
            assert_eq!(page.history.last(), Some(&village.people));
        }
        assert_eq!(village.mother, settlement.mother.map(|m| m.0));
        for daughter in &page.daughters {
            let of = continent.villages()[*daughter as usize].mother;
            assert_eq!(of, Some(settlement.id));
        }
        match &settlement.founded {
            Some(founding) => {
                assert_eq!(village.founded, founding.tick);
                assert_eq!(page.why, Some(founding.why));
                assert_eq!(page.founders as usize, founding.people().count());
                assert_eq!(
                    (page.food_g, page.money),
                    (founding.food(), founding.money())
                );
                let words = panels::founding_words(&page).expect("told");
                assert!(words.contains(founding.why.because()), "{words}");
                let chain = continent.how_founded(SettlementId(id));
                assert_eq!(page.causes.len(), chain.len());
                let own = &snapshot.villages[id as usize].name;
                assert_eq!(page.causes[0].1, format!("{own} was founded"));
                for (told, far) in page.causes.iter().zip(chain).skip(1) {
                    let (tick, words) = continent.tell(far).expect("in the books");
                    assert_eq!(told.0, tick);
                    let rest: String = words.chars().skip(1).collect();
                    assert!(told.1.contains(&rest), "{} / {words}", told.1);
                }
                // One year after another since it began.
                let years = (snapshot.tick - founding.tick) / YEAR + 1;
                assert!(page.history.len() as i64 >= years - 1);
            }
            None => assert!(page.why.is_none() && page.daughters.len() < 100),
        }
    }
}

fn texts(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut all = world.query::<&Text>();
    all.iter(world).map(|t| t.0.clone()).collect()
}

#[test]
fn a_page_on_screen_names_the_village_its_people_and_its_family() {
    let (living, _) = grown();
    let continent = &living.continent;
    let mother = continent
        .villages()
        .iter()
        .find_map(|v| v.mother)
        .expect("a daughter");
    let daughter = continent
        .villages()
        .iter()
        .find(|v| v.mother == Some(mother))
        .expect("its daughter");
    let (seed, fresh) = begun();
    let mut again = Living::new(seed, fresh, 2);
    again.months(12 * 150);
    again.watched = Some(daughter.id.0);
    let snapshot = again.snapshot(true);
    let name = |id: u32| snapshot.villages[id as usize].name.to_string();
    let (child, parent) = (name(daughter.id.0), name(mother.0));
    let why = daughter.founded.as_ref().expect("founded").why.because();
    let people = panels::heads_words(&snapshot.villages[daughter.id.index()]);

    let mut app = App::new();
    app.add_plugins(AssetPlugin::default())
        .init_asset::<Image>()
        .init_resource::<Night>()
        .insert_resource(Watched(Some(daughter.id.0)))
        .insert_resource(Many::still(snapshot));
    panels::page_for_test(&mut app);
    app.update();
    let shown = texts(&mut app);
    for wanted in [child, parent, people] {
        assert!(shown.contains(&wanted), "{wanted} not in {shown:?}");
    }
    assert!(shown.iter().any(|t| t.contains(why)), "{shown:?}");
    assert!(shown.iter().any(|t| t == "How it came to be"));
    // Closed again.
    app.insert_resource(Watched(None));
    app.update();
    assert!(texts(&mut app).iter().all(|t| !t.contains(why)));
}

/// A world of a thousand villages and its ways, made up.
fn thousand() -> Snapshot {
    let (_, continent) = begun();
    let home = DVec3::from(continent.planet().first_sites().expect("four")[0].place);
    let east = DVec3::Z.cross(home).normalize();
    let north = home.cross(east);
    let spot = |k: usize| {
        let (x, y) = ((k % 32) as f64 - 16.0, (k / 32) as f64 - 16.0);
        (home + east * x * 0.012 + north * y * 0.012).normalize()
    };
    let villages: Vec<Village> = (0..1_000)
        .map(|k| Village {
            at: spot(k),
            height_km: 0.2,
            people: 20 + (k * 37 % 400) as u32,
            origin: Homeland::ALL[k % 4],
            name: format!("Village {k}").into(),
            mother: (k > 3).then_some((k / 2) as u32),
            founded: 0,
            over: (k % 9 == 8).then_some(0),
        })
        .collect();
    let places = villages
        .iter()
        .enumerate()
        .map(|(n, v)| Place {
            at: v.at,
            height_km: v.height_km,
            size: v.people as f32,
            name: v.name.to_string(),
            site: None,
            village: Some(n as u32),
        })
        .collect();
    let ways = (0..3_000)
        .map(|k| {
            let (a, b) = (
                spot(k % 1_000),
                spot((k % 1_000 + 1 + k / 1_000 * 32) % 1_000),
            );
            Way {
                points: std::array::from_fn(|i| {
                    a.lerp(b, i as f64 / (WAY_POINTS - 1) as f64).normalize() * RADIUS_KM
                }),
                grade: Grade::Road,
            }
        })
        .collect();
    Snapshot {
        ready: true,
        living: 888,
        villages: Arc::new(villages),
        places: Places::new(places),
        ways: Arc::new(ways),
        ..default()
    }
}

#[test]
fn a_thousand_villages_cost_the_picture_under_two_milliseconds() {
    let mut many = Many::still(Snapshot::default());
    let at = thousand().villages[500].at;
    let pose = GlobeView::over(at, 900.0).pose(|_| 0.0);
    let (mut taking, mut painting) = (f64::MAX, f64::MAX);
    // The best of many: other work on the machine only ever adds.
    for _ in 0..40 {
        many.leave(thousand());
        let start = Instant::now();
        assert!(many.take());
        let lens = Lens::new(pose, SCREEN);
        let places = &many.snapshot.places;
        let shown = places.thin(pose.eye, SCREEN, Some(3), |p| lens.pixel(p));
        taking = taking.min(start.elapsed().as_secs_f64() * 1_000.0);
        let start = Instant::now();
        let paint = draw::paint(&many.snapshot, &lens, at, Some(3), &[]);
        let (_, corners) = before_the_eye(&lens, &paint);
        painting = painting.min(start.elapsed().as_secs_f64() * 1_000.0);
        assert!(!shown.is_empty() && corners.len() > 10_000);
    }
    println!(
        "1,000 villages: the snapshot taken and named in {taking:.2} ms, painted with \
         3,000 ways in {painting:.2} ms"
    );
    assert!(taking < 2.0, "{taking} ms");
    // Painted only when the eye or the world has moved.
    assert!(painting < 8.0, "{painting} ms");
}

#[test]
fn from_far_off_only_the_largest_stay_circles_and_size_still_says_people() {
    let mut villages = thousand().villages.to_vec();
    for (n, v) in villages.iter_mut().enumerate() {
        v.people = 20 + n as u32;
        v.over = None;
    }
    // A city grown far past any village.
    villages[0].people = 2_000_000;
    let (near, far) = (
        draw::Sizes::of(&villages, 200.0),
        draw::Sizes::of(&villages, 3_600.0),
    );
    let small = villages[1].people;
    let large = villages[villages.len() - 1].people;
    assert!(far.radius(small) < 2.0 && near.radius(small) > 2.0);
    assert!(far.radius(large) > 2.0 * far.radius(small));
    for sizes in [near, far] {
        let radii = [small, large, 2_000_000].map(|p| sizes.radius(p));
        assert!(radii[0] < radii[1] && radii[1] < radii[2], "{radii:?}");
        assert!(radii[2] < 30.0, "{radii:?}");
    }
    // Where there are few, all stay circles however far one looks.
    let few = draw::Sizes::of(&villages[..4], 3_600.0);
    assert!(few.radius(small) > far.radius(small));
}

#[test]
fn the_thread_runs_on_its_own_and_does_as_asked() {
    let mut many = Many::start(7, 2);
    // Asked while the years still pass: not to be lost.
    many.ask(Ask::Watch(Some(1)));
    let wait = |many: &mut Many, done: &dyn Fn(&Snapshot) -> bool| {
        let start = Instant::now();
        while !done(&many.snapshot) {
            assert!(start.elapsed() < Duration::from_secs(120), "no answer");
            std::thread::sleep(Duration::from_millis(5));
            many.take();
        }
    };
    wait(&mut many, &|s| s.ready);
    assert_eq!(many.snapshot.tick, 2 * YEAR, "the years asked for");
    let page = many.snapshot.page.as_ref();
    assert_eq!(page.map(|p| p.village), Some(1));
    many.ask(Ask::Watch(Some(0)));
    wait(&mut many, &|s| s.page.is_some());
    many.ask(Ask::Pace(Pace::Decade));
    wait(&mut many, &|s| s.tick > 3 * YEAR);
    many.ask(Ask::Pace(Pace::Paused));
    wait(&mut many, &|s| s.pace == Pace::Paused);
    let stopped = many.snapshot.tick;
    std::thread::sleep(Duration::from_millis(300));
    many.take();
    assert_eq!(many.snapshot.tick, stopped);
}

#[test]
fn world_what_is_done_in_a_village_is_done_in_the_world_and_nowhere_else() {
    let (seed, continent) = begun();
    let mut unseen = Living::new(seed, continent.clone(), 2);
    let mut living = Living::new(seed, continent, 2);
    unseen.months(30);
    living.months(30);
    let mut guest = living.open(1).expect("somebody lives there");
    let ground = living.continent.ground_of(SettlementId(1));
    assert_eq!(ground.expect("it is there").0, guest.sim.world().homeland);

    let power = Command::GiftGrain { tons: 5 };
    guest.sim.advance(5_000);
    let minute = guest.sim.world().tick;
    guest.sim.apply(power);
    living.give(1, minute, power);
    guest.sim.advance(700);
    living.leave(1, guest.sim.world().tick);
    let theirs = |living: &Living, n: usize| living.continent.villages()[n].hash();
    let again = living.open(1).expect("still there");
    assert_eq!(again.sim.hash(), guest.sim.hash(), "the minute it was left");
    living.leave(1, again.sim.world().tick);

    // When the month is over it is counted again, and nobody else noticed.
    living.months(1);
    unseen.months(1);
    let life = &living.continent.villages()[1].life;
    assert!(matches!(life, Life::Coarse(_)));
    for n in [0, 2, 3] {
        assert_eq!(theirs(&living, n), theirs(&unseen, n), "village {n}");
    }
}
