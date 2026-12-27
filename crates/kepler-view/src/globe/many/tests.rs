//! The world of many without a window: time passes by exactly what the pace
//! asks, every village can be reached on the map, its page tells what the sim
//! holds, and a thousand villages cost the picture little.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use bevy::math::{DVec3, Vec2};
use bevy::prelude::*;
use kepler_sim::Command;
use kepler_sim::annals::What;
use kepler_sim::clock::{DAY, MONTH, YEAR};
use kepler_sim::continent::Continent;
use kepler_sim::homeland::Homeland;
use kepler_sim::ids::SettlementId;
use kepler_sim::planet::RADIUS_KM;
use kepler_sim::planet::ways::Grade;
use kepler_sim::settlements::Life;

use super::draw::{self, Lens};
use super::kept::{self, Keeping};
use super::living::{Living, Pace, Snapshot, Village, WAY_POINTS, Way, roomy};
use super::runner::{Ask, Many};
use super::{Night, Watched, before_the_eye, panels};
use crate::bridge::worlds::{Worlds, backup_of};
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
                // One year after another since it began, until nobody was left.
                let until = settlement.over.unwrap_or(snapshot.tick);
                let years = (until - founding.tick) / YEAR + 1;
                let told = page.history.len() as i64;
                assert!(told >= years - 1, "{told} of {years} years of {id}");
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

fn wait(many: &mut Many, done: &dyn Fn(&Snapshot) -> bool) {
    let start = Instant::now();
    while !done(&many.snapshot) {
        assert!(start.elapsed() < Duration::from_secs(120), "no answer");
        std::thread::sleep(Duration::from_millis(5));
        many.take();
    }
}

#[test]
fn the_thread_runs_on_its_own_and_does_as_asked() {
    let mut many = Many::start(7, 2);
    // Asked while the years still pass: not to be lost.
    many.ask(Ask::Watch(Some(1)));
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
    assert_eq!(many.snapshot.keeping, Keeping::Not);
    let stopped = many.snapshot.tick;
    std::thread::sleep(Duration::from_millis(300));
    many.take();
    assert_eq!(many.snapshot.tick, stopped);
}

#[test]
fn names_people_and_news_are_those_of_the_annals() {
    let (living, snapshot) = grown();
    let continent = &living.continent;
    for village in continent.villages() {
        let shown = &snapshot.villages[village.id.index()];
        assert_eq!(&*shown.name, continent.name(village.id));
        let page = living.page(village.id.0).expect("a page");
        let most = village.annals().people().map(|(_, heads)| heads).max();
        assert!(
            page.history.iter().max() <= most.as_ref(),
            "nobody is made up"
        );
        assert!(page.great.is_sorted_by_key(|g| g.0) && page.great.len() <= 6);
        let fires = page.great.iter().filter(|g| g.1 == "A house burned down");
        assert!(fires.count() <= 1, "{:?}", page.great);
        let (worst, told): (Vec<_>, Vec<_>) = page
            .great
            .iter()
            .partition(|g| g.1.starts_with("The worst "));
        assert!(worst.len() <= 1);
        for (tick, _) in told {
            let mut great = village.annals().great().iter();
            assert!(great.any(|g| g.tick == *tick));
        }
        // What is kept of one kind only is not left out for more of another.
        let kinds = village.annals().great().iter().map(|g| match g.what {
            What::Hunger { .. } => " hunger",
            What::Fever { .. } => " a fever",
            _ => "",
        });
        for kind in kinds {
            assert!(page.great.iter().any(|g| g.1.contains(kind)) || page.great.len() == 6);
        }
        let (tick, heads) = page.most.expect("they were counted");
        assert_eq!(Some(heads), most);
        assert!(tick <= snapshot.tick);
        let gone = !village.annals().left().is_empty();
        assert_eq!(page.left.is_some(), gone, "{:?}", page.left);
    }
    assert!(!snapshot.news.is_empty());
    for news in &*snapshot.news {
        let annals = continent.villages()[news.village as usize].annals();
        assert!(annals.great().iter().any(|g| g.tick == news.tick));
        assert!(
            news.words.contains(annals.name_at(news.tick)),
            "{}",
            news.words
        );
    }
}

#[test]
fn a_world_that_was_left_comes_back_as_it_was() {
    let folder = std::env::temp_dir().join(format!("kepler-many-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let mut worlds = Worlds::at(folder.clone());
    let mut many = worlds.found_many(7, "Far away");
    wait(&mut many, &|s| s.keeping == Keeping::Until(Some(0)));
    many.ask(Ask::Pace(Pace::Decade));
    wait(&mut many, &|s| s.tick > 3 * YEAR);
    many.ask(Ask::Pace(Pace::Paused));
    wait(&mut many, &|s| s.pace == Pace::Paused);
    let was = many.snapshot.clone();
    let path = worlds.list()[0].path.clone();
    drop(many);
    kept::join(Some(&path));
    let entry = worlds.list().remove(0);
    let card = entry.card.clone().expect("a card");
    assert_eq!((entry.name.as_str(), card.tick), ("Far away", was.tick));
    assert_eq!((card.villages, card.people as u64), (Some(4), was.people));
    assert!(entry.has_backup);

    let mut again = worlds.open_many(&path);
    assert_eq!(again.planet, Some(was.seed), "before it is read");
    assert!(again.is_being_read());
    wait(&mut again, &|s| s.ready);
    assert_eq!(again.snapshot.tick, was.tick);
    assert_eq!(again.snapshot.villages, was.villages);
    assert_eq!(again.snapshot.news, was.news);
    assert_eq!(again.snapshot.keeping, Keeping::Until(Some(was.tick)));
    drop(again);
    kept::join(Some(&path));

    // A damaged file is told of, and the save before the last is still there.
    let mut bytes = std::fs::read(&path).expect("a file");
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(&path, bytes).expect("written");
    drop(worlds.open_many(&path));
    kept::join(Some(&path));
    assert!(worlds.hear_of_many(), "it was not opened");
    let failure = worlds.failure.clone().expect("told");
    assert_eq!(failure.backup_of.as_deref(), Some(&*path));
    assert!(backup_of(&path).exists() && worlds.restore_many(&path));
    let mut before = worlds.open_many(&path);
    wait(&mut before, &|s| s.ready);
    assert_eq!(before.snapshot.tick, 0);
    drop(before);
    worlds.remove(&entry).expect("put aside");
    assert!(worlds.list().is_empty(), "and it stays away");
    let _ = std::fs::remove_dir_all(&folder);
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

/// Down in a village somebody lives by minutes: what is written is that village at its
/// own minute, ahead of the others, and the world goes on as if it had not been away.
#[test]
fn world_a_village_somebody_is_in_is_saved_at_its_own_minute() {
    let folder = std::env::temp_dir().join(format!("kepler-walked-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let worlds = Worlds::at(folder.clone());
    let mut many = worlds.found_many(7, "Walked in");
    wait(&mut many, &|s| s.ready);
    let path = many_file(&worlds);
    many.ask(Ask::Open(1));
    let guest = |many: &Many| {
        let since = Instant::now();
        loop {
            if let Some(guest) = many.guest() {
                return guest;
            }
            assert!(since.elapsed() < Duration::from_secs(120), "nobody came");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let mut there = guest(&many);
    let power = Command::GiftGrain { tons: 5 };
    there.sim.advance(3 * DAY + 77);
    many.ask(Ask::Give(1, there.sim.world().tick, power));
    there.sim.apply(power);
    there.sim.advance(700);
    let minute = there.sim.world().tick;
    many.ask(Ask::Lived(1, minute));
    // Nobody leaves the village first.
    drop(many);
    kept::join(Some(&path));

    let read = Continent::read(&path, 2).expect("what was written");
    let village = &read.villages()[1];
    assert_eq!((read.tick(), village.ahead()), (0, minute));
    let Life::Full(sim) = &village.life else {
        panic!("it was open");
    };
    assert_eq!(sim.hash(), there.sim.hash(), "that minute");

    // Opening it changes nothing, and coming back finds that very minute.
    let mut again = Living::new(7, read.clone(), 2);
    assert_eq!(again.continent.hash(), read.hash());
    let (seed, continent) = begun();
    let mut never = Living::new(seed, continent, 2);
    never.open(1).expect("somebody lives there");
    never.give(1, minute - 700, power);
    never.leave(1, minute);
    assert_eq!(again.continent.hash(), never.continent.hash());
    let back = again.open(1).expect("still there");
    assert_eq!(back.sim.hash(), there.sim.hash());
    again.leave(1, minute);
    never.open(1);
    never.leave(1, minute);
    again.months(3);
    never.months(3);
    assert_eq!(again.continent.hash(), never.continent.hash());
    assert!(matches!(
        again.continent.villages()[1].life,
        Life::Coarse(_)
    ));
    let _ = std::fs::remove_dir_all(&folder);
}

fn many_file(worlds: &Worlds) -> std::path::PathBuf {
    let since = Instant::now();
    loop {
        if let Some(entry) = worlds.list().first() {
            return entry.path.clone();
        }
        assert!(since.elapsed() < Duration::from_secs(120), "no file");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_page_tells_of_the_years_that_cost_the_most() {
    let (living, _) = grown();
    let mut told = 0;
    for village in living.continent.villages() {
        let page = living.page(village.id.0).expect("a page");
        let Some((tick, words)) = page.great.iter().find(|g| g.1.starts_with("The worst ")) else {
            continue;
        };
        told += 1;
        let number = |w: &str| w.trim_matches(',').parse::<u32>().ok();
        let (words, _) = words.split_once(';').unwrap_or((words, ""));
        let numbers: Vec<u32> = words.split(' ').filter_map(number).collect();
        let (lost, before) = (numbers[numbers.len() - 2], numbers[numbers.len() - 1]);
        let counts: Vec<(i64, u32)> = village.annals().people().collect();
        let at = counts.iter().position(|c| c.0 * YEAR - 1 == *tick);
        let at = at.expect("a year that was counted");
        assert_eq!(counts[at - 1].1, before, "{words}");
        assert!(
            before - counts[at].1 >= lost && lost * 10 >= before,
            "{words}"
        );
    }
    assert!(told > 0, "nobody had a bad year in 150");
}
