//! For gates W2 and W6: who can reach whom, and how use makes roads.

use std::sync::OnceLock;
use std::time::Instant;

use kepler_sim::clock::{MONTH, Tick, YEAR};
use kepler_sim::planet::ways::{Change, Crossing, Grade, History, REACH_DAYS, Ways};
use kepler_sim::planet::{CellId, Flow, Planet, Site, SiteId};

fn planet() -> &'static Planet {
    static PLANET: OnceLock<Planet> = OnceLock::new();
    PLANET.get_or_init(|| Planet::new(7))
}

/// A stand-in for the simulation: villages found villages until there are
/// `most`, and each sends loads to its nearest neighbours every month.
fn live(p: &Planet, most: usize, years: i64) -> (Ways, Vec<Change>) {
    let mut ways = Ways::new(p);
    let mut settled: Vec<SiteId> = Vec::new();
    for s in p.first_sites().expect("four sites") {
        assert!(ways.settle(p, s.id, 0));
        settled.push(s.id);
    }
    let mut told = Vec::new();
    for year in 0..years {
        let grown = 4.0 * 1.012_f64.powi(year as i32);
        let mut mother = year as usize;
        for _ in 0..settled.len() {
            if settled.len() >= most.min(grown as usize) {
                break;
            }
            mother = (mother + 1) % settled.len();
            let free = ways.free_sites(p, settled[mother], 4.0);
            if let Some(free) = free.first() {
                assert!(ways.settle(p, free.site.id, year * YEAR));
                settled.push(free.site.id);
            }
        }
        for month in 1..=12 {
            let now = year * YEAR + month * MONTH;
            for s in &settled {
                for to in partners(&ways, *s) {
                    ways.carry(p, *s, to, 1.0, now).expect("a way");
                }
            }
        }
        let changes = ways.reckon(p, (year + 1) * YEAR);
        for change in &changes {
            ways.build_bridge(p, change.link);
        }
        told.extend(changes);
    }
    (ways, told)
}

fn partners(ways: &Ways, of: SiteId) -> Vec<SiteId> {
    let near = ways.neighbours(of, REACH_DAYS).iter().take(3);
    near.map(|n| n.site).collect()
}

fn again(p: &Planet, ways: &Ways) -> Ways {
    let bytes = postcard::to_stdvec(ways.history()).expect("a history");
    let history: History = postcard::from_bytes(&bytes).expect("the same history");
    Ways::from_history(p, history).expect("ways of this planet")
}

/// Good sites of the land on which the first villages stand, the nearest to the
/// first of them first.
fn close_by(p: &Planet, count: usize) -> Vec<&Site> {
    let first = p.first_sites().expect("four sites")[0];
    let days = p.days_from(first.cell);
    let mut sites: Vec<&Site> = p.sites().iter().collect();
    sites.sort_by(|a, b| {
        let (x, y) = (days[a.cell.index()], days[b.cell.index()]);
        x.total_cmp(&y).then(a.id.cmp(&b.id))
    });
    sites.truncate(count);
    sites
}

#[test]
fn neighbours_are_those_whom_travel_finds_however_they_came_and_went() {
    let p = planet();
    let sites = close_by(p, 70);
    let mut ways = Ways::new(p);
    for s in &sites {
        assert!(ways.settle(p, s.id, 0) && !ways.settle(p, s.id, 1));
    }
    for s in sites.iter().step_by(3) {
        assert!(ways.abandon(s.id) && !ways.abandon(s.id));
    }
    for s in sites.iter().step_by(6) {
        assert!(ways.settle(p, s.id, 2));
    }
    let left: Vec<&&Site> = sites.iter().filter(|s| ways.is_settled(s.id)).collect();
    let fresh = again(p, &ways);
    let mut pairs = 0;
    for a in &left {
        let mut found = Vec::new();
        for b in left.iter().filter(|b| b.id != a.id) {
            let way = p.travel(a.place, b.place).expect("on one land");
            if way.days <= 4.0 {
                found.push((way.days, b.id));
            }
        }
        found.sort_by(|x, y| x.0.total_cmp(&y.0));
        let near = ways.neighbours(a.id, 4.0);
        assert_eq!(near.len(), found.len(), "around {}", a.id);
        for (n, (days, _)) in near.iter().zip(&found) {
            assert!((n.days - days).abs() < 1e-5, "{n:?} {days}");
            let theirs = ways.neighbours(n.site, REACH_DAYS + 1.0);
            let me = theirs
                .iter()
                .find(|m| m.site == a.id)
                .expect("both know it");
            assert_eq!((me.days, me.back), (n.back, n.days));
        }
        pairs += near.len();
        // All of it is made again from what a save holds, to the last bit.
        assert_eq!(fresh.neighbours(a.id, 99.0), ways.neighbours(a.id, 99.0));
    }
    assert!(pairs > 200, "{pairs}");
}

/// On open land some ways are exactly equally long. Whoever searches, and from
/// whichever end, must choose the same.
#[test]
fn ten_thousand_villages_know_the_same_neighbours_after_a_save() {
    let p = Planet::new(3);
    let mut ways = Ways::new(&p);
    let ids: Vec<SiteId> = p.all_sites().iter().take(10_000).map(|s| s.id).collect();
    assert_eq!(ids.len(), 10_000);
    for id in &ids {
        assert!(ways.settle(&p, *id, 0));
    }
    let saved = again(&p, &ways);
    for id in &ids {
        assert_eq!(saved.neighbours(*id, 99.0), ways.neighbours(*id, 99.0));
    }
}

#[test]
fn free_sites_are_near_empty_and_the_poorer_come_last() {
    let p = planet();
    let home = p.first_sites().expect("four sites")[0];
    let mut ways = Ways::new(p);
    ways.settle(p, home.id, 0);
    let free = ways.free_sites(p, home.id, 3.0);
    assert!(free.len() > 20, "{}", free.len());
    for f in &free {
        let way = p.travel(home.place, f.site.place).expect("a way");
        assert!((way.days - f.days).abs() < 1e-5 && f.days <= 3.0);
        assert!(!f.site.reasons.for_it().is_empty());
    }
    let scores = free
        .windows(2)
        .all(|w| w[0].site.score() >= w[1].site.score());
    assert!(scores && free.iter().any(|f| f.site.is_poor()));
    let within = |s: &&Site| p.travel(home.place, s.place).is_some_and(|w| w.days <= 3.0);
    let all = p.all_sites().iter().filter(|s| s.id != home.id);
    assert_eq!(all.filter(within).count(), free.len());

    let taken = free[0].site.id;
    ways.settle(p, taken, 0);
    let now_free = ways.free_sites(p, home.id, 3.0);
    assert_eq!(now_free.len(), free.len() - 1);
    assert!(now_free.iter().all(|f| f.site.id != taken));
    ways.abandon(taken);
    assert_eq!(ways.free_sites(p, home.id, 3.0).len(), free.len());
}

/// Two villages some days apart, with one load each month between them.
#[test]
fn use_makes_a_track_a_path_and_a_road_and_disuse_lets_them_fade() {
    let p = planet();
    let home = p.first_sites().expect("four sites")[0];
    let far = |s: &&Site| {
        let way = p.travel(home.place, s.place);
        way.is_some_and(|w| (2.5..4.0).contains(&w.days) && w.cells.len() > 3)
    };
    let to = p
        .sites()
        .iter()
        .find(far)
        .expect("a village some days away");
    let mut ways = Ways::new(p);
    ways.settle(p, home.id, 0);
    assert_eq!(ways.carry(p, home.id, to.id, 1.0, 0), None, "nobody there");
    ways.settle(p, to.id, 0);

    let on_foot = p.travel(home.place, to.place).expect("a way").days;
    let mut grades = Vec::new();
    let mut days = on_foot;
    let mut year: i64 = 0;
    let mut work = |ways: &mut Ways, years: i64, loads: f64| {
        let mut seen = Vec::new();
        for _ in 0..years {
            for month in 0..12 {
                let now: Tick = year * YEAR + month * MONTH;
                if loads > 0.0 {
                    let took = ways.carry(p, home.id, to.id, loads, now).expect("a way");
                    assert!(took <= days + 1e-5, "a used way gets no slower");
                    days = took;
                }
            }
            year += 1;
            for change in ways.reckon(p, year * YEAR) {
                let pair = (home.id.min(to.id), home.id.max(to.id));
                if change.to > change.from {
                    assert_eq!(change.by, [(pair, loads * 12.0)], "it says who made it");
                } else {
                    assert!(year * YEAR - change.last_used > YEAR);
                }
                if seen.last() != Some(&change.to) {
                    seen.push(change.to);
                }
            }
        }
        seen
    };
    grades.extend(work(&mut ways, 30, 1.0));
    assert_eq!(grades, [Grade::Track, Grade::Path]);
    assert_eq!(work(&mut ways, 30, 6.0), [Grade::Road]);
    let road = ways.way(p, home.id, to.id).expect("a road");
    let back = ways.way(p, to.id, home.id).expect("a road");
    assert!(road.days < 0.75 * on_foot, "{} of {on_foot}", road.days);
    assert!(road.cells.iter().eq(back.cells.iter().rev()));
    assert!(ways.ways_at(p, road.cells[1], Grade::Road) == 2);

    let fading = work(&mut ways, 90, 0.0);
    assert_eq!(fading, [Grade::Path, Grade::Track, Grade::Faint]);
    assert!(ways.history().ways.is_empty() && ways.history().routes.is_empty());
    let after = ways.way(p, home.id, to.id).expect("a way").days;
    assert!((after - on_foot).abs() < 1e-9);
}

#[test]
fn rivers_are_forded_then_bridged_and_the_widest_have_a_ferry() {
    let p = planet();
    let (ways, _) = live(p, 150, 400);
    let (mut fords, mut bridges) = (0, 0);
    for (at, way) in &ways.history().ways {
        let along = p.drain[at.0.index()] == Some(at.1) || p.drain[at.1.index()] == Some(at.0);
        let widest = p.flow_at(at.0).max(p.flow_at(at.1));
        match way.crossing {
            None => assert!(along || widest < Flow::Stream || way.grade < Grade::Path),
            Some(Crossing::Ford) => fords += 1,
            Some(Crossing::Bridge) => bridges += 1,
            Some(Crossing::Ferry) => assert_eq!(widest, Flow::GreatRiver),
        }
        if way.crossing.is_some() {
            assert!(!along && widest >= Flow::Stream && way.grade > Grade::Faint);
        }
        assert!(way.crossing != Some(Crossing::Bridge) || widest < Flow::GreatRiver);
    }
    assert!(fords > 5 && bridges > 5, "{fords} fords, {bridges} bridges");
}

#[test]
fn the_ways_live_on_in_a_save_and_belong_to_one_planet() {
    let p = planet();
    let (mut ways, _) = live(p, 120, 350);
    let (same, _) = live(p, 120, 350);
    assert_eq!(ways.hash(), same.hash());
    let mut saved = again(p, &ways);
    assert_eq!(saved.hash(), ways.hash());
    // Both go on alike, also in what a save does not hold.
    let settled: Vec<SiteId> = ways.history().settled.keys().copied().collect();
    let before = ways.hash();
    for w in [&mut ways, &mut saved] {
        for year in 350..400 {
            for s in &settled {
                for to in partners(w, *s) {
                    w.carry(p, *s, to, 5.0, year * YEAR + 1);
                }
            }
            w.reckon(p, (year + 1) * YEAR);
        }
    }
    assert_eq!(saved.hash(), ways.hash());
    assert_ne!(before, ways.hash());
    let other = Planet::new(8);
    assert!(Ways::from_history(&other, ways.history().clone()).is_err());
}

#[test]
fn a_thousand_villages_go_about_for_a_thousand_years_in_twenty_seconds() {
    let p = planet();
    let clock = Instant::now();
    let (ways, told) = live(p, 1_000, 1_000);
    let seconds = clock.elapsed().as_secs_f64();
    let history = ways.history();
    let graded = |g: Grade| history.ways.values().filter(|w| w.grade == g).count();
    let meet = |c: &CellId| ways.ways_at(p, *c, Grade::Path) >= 3;
    println!(
        "{} villages, {} routes, {} ways ({} tracks, {} paths, {} roads), {} changes, \
         {} places where three meet, {seconds:.1} s, {} bytes, {}",
        history.settled.len(),
        history.routes.len(),
        history.ways.len(),
        graded(Grade::Track),
        graded(Grade::Path),
        graded(Grade::Road),
        told.len(),
        p.sphere.cells().filter(meet).count(),
        postcard::to_stdvec(history).expect("a history").len(),
        ways.hash(),
    );
    assert_eq!(history.settled.len(), 1_000);
    assert!(graded(Grade::Road) > 50);
    assert!(seconds < 20.0, "{seconds:.1} s");
}
