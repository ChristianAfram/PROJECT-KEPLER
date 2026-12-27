//! Gates W1, a land that makes sense, W2, villages found villages, W4, any village can
//! be entered, and W6, roads help in years of hunger. The limits are those of `docs/GATES.md`; where it gives no
//! number, the one used is a constant here.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use kepler_sim::Homeland;
use kepler_sim::coarse::Counts;
use kepler_sim::coarse::log::Told;
use kepler_sim::continent::Continent;
use kepler_sim::events::LeaveReason;
use kepler_sim::gods::WithGods;
use kepler_sim::ids::SettlementId;
use kepler_sim::planet::sites::{APART_KM, GOOD, POOR};
use kepler_sim::planet::sphere::{add, compass, distance_km, dot, lat_lon, scale, sub, unit};
use kepler_sim::planet::travel::{DOWN, UP};
use kepler_sim::planet::ways::Grade;
use kepler_sim::planet::{CellId, Dir, Flow, Planet, RADIUS_KM, Site, Sphere, Wet, ground};
use kepler_sim::settlements::{Life, Order, Settlement};
use kepler_sim::world::StoreBand;

const SEEDS: u64 = 20;
const MOST_SECONDS: f64 = 10.0;
/// Before a range falls at least so many times the rain that falls behind it, and
/// in so many of all places where wind crosses one it is wetter before it.
const WETTER: f64 = 1.5;
const MOSTLY: f64 = 0.75;

/// What one seed gave, so that no planet has to be made for every test.
struct Facts {
    seed: u64,
    seconds: f64,
    land: f64,
    rivers: usize,
    /// River cells whose water does not run down to a sea or lake.
    astray: Vec<CellId>,
    /// Places where wind crosses a range: rain before it, rain behind it.
    crossings: Vec<(f64, f64)>,
    /// Mean warmth at sea by ten degrees of latitude, from the equator.
    sea_warmth: Vec<f64>,
    /// By the same belts: how much colder it is above 3,000 m than below 500 m.
    colder_high: Vec<f64>,
    good: [usize; 4],
    /// Share of the good sites that lie at a great river or a harbour.
    well_placed: f64,
    first: usize,
    first_on_one_land: bool,
}

fn facts() -> &'static [Facts] {
    static FACTS: OnceLock<Vec<Facts>> = OnceLock::new();
    FACTS.get_or_init(|| {
        let half = |odd: u64| move || (1..=SEEDS).filter(|s| s % 2 == odd).map(look).collect();
        let mut all: Vec<Facts> = std::thread::scope(|s| {
            let other = s.spawn(half(0));
            let mut mine: Vec<Facts> = half(1)();
            mine.extend(other.join().expect("planets are made"));
            mine
        });
        all.sort_by_key(|f| f.seed);
        for f in &all {
            let (wet, dry) = rain_of(&f.crossings);
            println!(
                "seed {}: {:.1} s, land {:.1} %, {} river cells, {} crossings {:.1} times wetter \
                 before, in {:.0} %; warmth {:.1} to {:.1}; good sites {:?}",
                f.seed,
                f.seconds,
                f.land * 100.0,
                f.rivers,
                f.crossings.len(),
                wet / dry,
                share_wetter(&f.crossings) * 100.0,
                f.sea_warmth[0],
                f.sea_warmth.last().copied().unwrap_or(f64::NAN),
                f.good,
            );
        }
        all
    })
}

fn look(seed: u64) -> Facts {
    let clock = Instant::now();
    let p = Planet::new(seed);
    let seconds = clock.elapsed().as_secs_f64();
    let rivers = p
        .sphere
        .cells()
        .filter(|c| p.is_land(*c) && p.flow_at(*c).is_river());
    let rivers: Vec<CellId> = rivers.collect();
    let first = p.first_sites();
    Facts {
        seed,
        seconds,
        land: p.land_share(),
        astray: rivers
            .iter()
            .copied()
            .filter(|c| !runs_down(&p, *c))
            .collect(),
        rivers: rivers.len(),
        crossings: crossings(&p),
        sea_warmth: belts(&p, |c| p.sea[c.index()])
            .into_iter()
            .flatten()
            .collect(),
        colder_high: {
            let low = belts(&p, |c| p.is_land(c) && p.height[c.index()] < 500.0);
            let high = belts(&p, |c| p.is_land(c) && p.height[c.index()] > 3_000.0);
            low.into_iter()
                .zip(high)
                .filter_map(|(l, h)| Some(l? - h?))
                .collect()
        },
        good: Homeland::ALL.map(|h| p.sites().iter().filter(|s| s.homeland == h).count()),
        well_placed: {
            let well = |s: &&Site| Flow::of(s.river_m3_s) == Flow::GreatRiver || p.is_harbour(s);
            p.sites().iter().filter(well).count() as f64 / p.sites().len() as f64
        },
        first: first.iter().flatten().count(),
        first_on_one_land: first.is_some_and(|f| {
            let land = |k: usize| p.continent[f[k].cell.index()];
            (1..4).all(|k| land(k) == land(0))
        }),
    }
}

/// Follows the water: every step lower than the last, to the sea or a lake.
fn runs_down(p: &Planet, from: CellId) -> bool {
    let mut at = from;
    loop {
        let Some(to) = p.drain[at.index()] else {
            return false;
        };
        if p.level(to) >= p.level(at) {
            return false;
        }
        if p.sea[to.index()] || p.lake[to.index()].is_some() {
            return true;
        }
        if !p.sphere.neighbours(at).contains(&to) || p.flow[to.index()] < p.flow[at.index()] {
            return false;
        }
        at = to;
    }
}

/// The four cells before and the four behind `c` on the way of the wind.
fn along_the_wind(p: &Planet, c: CellId, season: usize) -> [Vec<CellId>; 2] {
    [-1.0, 1.0].map(|way| {
        let mut at = c;
        let mut cells = Vec::new();
        for _ in 0..4 {
            let wind = scale(p.wind[at.index()][season], way);
            let here = p.sphere.centre(at);
            let ahead = |m: &CellId| dot(unit(sub(p.sphere.centre(*m), here)), wind);
            let ring = p.sphere.neighbours(at).iter();
            at = *ring
                .max_by(|a, b| ahead(a).total_cmp(&ahead(b)))
                .expect("a neighbour");
            cells.push(at);
        }
        cells
    })
}

fn crossings(p: &Planet) -> Vec<(f64, f64)> {
    let mut found = Vec::new();
    for c in p.sphere.cells().filter(|c| p.height[c.index()] > 1_500.0) {
        for season in 0..4 {
            let sides = along_the_wind(p, c, season);
            let falls = |side: &[CellId]| {
                p.height[side[3].index()].max(0.0) < p.height[c.index()] - 1_000.0
                    && side
                        .iter()
                        .all(|m| p.height[m.index()] < p.height[c.index()])
            };
            if sides.iter().all(|s| falls(s)) {
                let rain = |side: &[CellId]| -> f64 {
                    side.iter().map(|m| p.rain[m.index()][season]).sum::<f64>() / 4.0
                };
                found.push((rain(&sides[0]), rain(&sides[1])));
            }
        }
    }
    found
}

fn rain_of(crossings: &[(f64, f64)]) -> (f64, f64) {
    crossings
        .iter()
        .fold((0.0, 0.0), |s, c| (s.0 + c.0, s.1 + c.1))
}

fn share_wetter(crossings: &[(f64, f64)]) -> f64 {
    let wetter = crossings.iter().filter(|(before, behind)| before > behind);
    wetter.count() as f64 / crossings.len() as f64
}

/// Mean warmth by ten degrees of latitude, both halves of the planet together.
/// `None` where fewer than five cells count.
fn belts(p: &Planet, counts: impl Fn(CellId) -> bool) -> Vec<Option<f64>> {
    let mut belts = [(0.0, 0u32); 9];
    for c in p.sphere.cells().filter(|c| counts(*c)) {
        let belt = (lat_lon(p.sphere.centre(c)).0.abs() / 10.0) as usize;
        belts[belt.min(8)].0 += p.mean_warmth(c);
        belts[belt.min(8)].1 += 1;
    }
    belts
        .map(|(sum, n)| (n >= 5).then(|| sum / f64::from(n)))
        .to_vec()
}

#[test]
fn w1_every_planet_is_made_in_ten_seconds() {
    for f in facts() {
        assert!(
            f.seconds <= MOST_SECONDS,
            "seed {}: {:.1} s",
            f.seed,
            f.seconds
        );
    }
}

#[test]
fn w1_a_quarter_to_almost_half_is_land() {
    for f in facts() {
        assert!(
            (0.25..=0.45).contains(&f.land),
            "seed {}: {}",
            f.seed,
            f.land
        );
    }
}

#[test]
fn w1_every_river_runs_downhill_to_a_sea_or_lake() {
    for f in facts() {
        assert!(f.rivers > 500, "seed {}: {} river cells", f.seed, f.rivers);
        assert!(f.astray.is_empty(), "seed {}: {:?}", f.seed, f.astray);
    }
}

#[test]
fn w1_it_is_wet_before_the_mountains_and_dry_behind_them() {
    for f in facts() {
        assert!(
            f.crossings.len() >= 50,
            "seed {}: {}",
            f.seed,
            f.crossings.len()
        );
        let (before, behind) = rain_of(&f.crossings);
        assert!(
            before >= WETTER * behind,
            "seed {}: {before} {behind}",
            f.seed
        );
        let share = share_wetter(&f.crossings);
        assert!(share >= MOSTLY, "seed {}: {share}", f.seed);
    }
}

#[test]
fn w1_it_is_warm_at_the_equator_and_cold_at_the_poles_and_on_heights() {
    for f in facts() {
        assert!(
            f.sea_warmth[0] > 20.0,
            "seed {}: {:?}",
            f.seed,
            f.sea_warmth
        );
        let falls = f.sea_warmth.windows(2).all(|w| w[1] < w[0]);
        assert!(falls, "seed {}: {:?}", f.seed, f.sea_warmth);
        let pole = f.sea_warmth.last().copied();
        assert!(pole < Some(-10.0), "seed {}: {:?}", f.seed, f.sea_warmth);
        assert!(!f.colder_high.is_empty(), "seed {}", f.seed);
        let cold = f.colder_high.iter().all(|by| *by > 10.0);
        assert!(cold, "seed {}: {:?}", f.seed, f.colder_high);
    }
}

#[test]
fn w1_every_people_finds_a_hundred_good_sites() {
    for f in facts() {
        assert!(
            f.good.iter().all(|n| *n >= 100),
            "seed {}: {:?}",
            f.seed,
            f.good
        );
        assert_eq!(f.first, 4, "seed {}", f.seed);
        assert!(f.first_on_one_land, "seed {}", f.seed);
    }
}

#[test]
fn w1_the_same_seed_gives_the_same_planet_on_one_thread_and_on_more() {
    let sphere = Arc::new(Sphere::new());
    for seed in [1, 2] {
        let alone = Planet::new(seed).hash();
        let together = std::thread::scope(|s| {
            let both = [0, 1].map(|_| s.spawn(|| Planet::on(sphere.clone(), seed).hash()));
            both.map(|t| t.join().expect("a planet"))
        });
        assert_eq!(together, [alone, alone]);
    }
    assert_ne!(Planet::new(1).hash(), Planet::new(2).hash());
}

/// For gate W5: towns can only be told to grow at good places if few places are.
#[test]
fn few_sites_lie_at_a_great_river_or_a_harbour() {
    for f in facts() {
        let share = f.well_placed;
        assert!((0.05..0.35).contains(&share), "seed {}: {share:.2}", f.seed);
    }
}

// ---- what the gate rests on ------------------------------------------------

fn planet() -> &'static Planet {
    static PLANET: OnceLock<Planet> = OnceLock::new();
    PLANET.get_or_init(|| Planet::new(7))
}

#[test]
fn neighbours_know_each_other_and_the_cells_cover_the_planet_once() {
    let s = &planet().sphere;
    let mut whole = 0.0;
    for c in s.cells() {
        whole += s.area_km2(c);
        let ring = s.neighbours(c);
        assert!(ring.len() == 5 || ring.len() == 6);
        for n in ring {
            assert!(*n != c && s.neighbours(*n).contains(&c), "{c} and {n}");
            assert!((15.0..22.0).contains(&s.distance_km(c, *n)), "{c} and {n}");
        }
    }
    let sphere = 4.0 * std::f64::consts::PI * RADIUS_KM * RADIUS_KM;
    assert!((whole / sphere - 1.0).abs() < 1e-9, "{whole}");
}

#[test]
fn sites_stand_apart_on_dry_land_and_say_why() {
    let p = planet();
    let sites = p.all_sites();
    assert!(p.sites().iter().all(|s| s.score() >= GOOD && !s.is_poor()));
    let poor = p.poor_sites();
    assert!(poor.iter().all(|s| s.score() < GOOD && s.is_poor()));
    assert_eq!(p.sites().len() + poor.len(), sites.len());
    assert!(poor.len() > 2_000, "{} poorer places", poor.len());
    let mut by_cell = vec![Vec::new(); p.sphere.len()];
    for (k, s) in sites.iter().enumerate() {
        assert!(s.score() >= POOR);
        assert_eq!(s.score(), s.reasons.0.iter().sum::<i32>());
        assert!(!s.reasons.for_it().is_empty());
        assert_eq!(p.sphere.cell_at(s.place), s.cell);
        assert_eq!(p.homeland[s.cell.index()], Some(s.homeland));
        assert_eq!(p.site(s.id), Some(s));
        assert!(k == 0 || sites[k - 1].score() >= s.score());
        by_cell[s.cell.index()].push(s);
    }
    for c in p.sphere.cells() {
        assert_eq!(p.sites_in(c).count(), by_cell[c.index()].len());
        assert!(p.sites_in(c).all(|s| s.cell == c));
    }
    for s in sites {
        let ring = p.sphere.neighbours(s.cell).iter().chain([&s.cell]);
        for o in ring.flat_map(|c| &by_cell[c.index()]) {
            assert!(o.id == s.id || distance_km(o.place, s.place) >= APART_KM);
        }
    }
    let first = p.first_sites().expect("four sites");
    assert_eq!(first.map(|s| s.homeland), Homeland::ALL);
    assert!(first.iter().all(|s| !p.is_southern(s.place)));
}

#[test]
fn a_way_is_as_long_there_and_back_but_for_the_climb() {
    let p = planet();
    let first = p.first_sites().expect("four sites");
    let mut ways = 0;
    let places = first.iter().chain(p.sites().iter().step_by(400));
    for to in places.skip(1) {
        let (Some(there), Some(back)) = (
            p.travel(first[0].place, to.place),
            p.travel(to.place, first[0].place),
        ) else {
            assert_ne!(
                p.continent[to.cell.index()],
                p.continent[first[0].cell.index()]
            );
            continue;
        };
        ways += 1;
        let climb = (p.height[to.cell.index()] - p.height[first[0].cell.index()]) / 1_000.0;
        let explained = (UP - DOWN) * climb;
        assert!(
            (there.days - back.days - explained).abs() < 1e-6,
            "{there:?} {back:?}"
        );
        assert!((there.km - back.km).abs() < 1e-6);
        assert!(there.km >= distance_km(first[0].place, to.place) - 1e-6);
        assert!(there.days > there.km / 24.0 - 1e-9);
        for pair in there.cells.windows(2) {
            assert!(p.sphere.neighbours(pair[0]).contains(&pair[1]));
            assert!(p.is_land(pair[0]) && p.is_land(pair[1]));
        }
    }
    assert!(ways >= 5, "{ways}");
    let near = p.within(first[0].cell, 3.0);
    assert_eq!(near[0], (first[0].cell, 0.0));
    let days = p.days_from(first[0].cell);
    assert_eq!(near.len(), days.iter().filter(|d| **d <= 3.0).count());
}

#[test]
fn boats_reach_other_lands_from_harbour_to_harbour_and_only_if_asked_for() {
    let p = planet();
    let from = p.first_sites().expect("four sites")[0];
    let land = |c: CellId| p.continent[c.index()];
    let mut others = p.sites().iter().filter(|s| land(s.cell) == Some(1));
    let to = others.next().expect("a second continent");
    assert_eq!(p.travel(from.place, to.place), None);
    assert_eq!(p.travel_with(from.place, to.place, &p.boats(0.5)), None);

    let boats = p.boats(6.0);
    let there = p.travel_with(from.place, to.place, &boats).expect("a way");
    let back = p.travel_with(to.place, from.place, &boats).expect("a way");
    let climb = (p.height[to.cell.index()] - p.height[from.cell.index()]) / 1_000.0;
    assert!((there.km - back.km).abs() < 1e-6 && there.days_at_sea > 0.0);
    // Boats do not climb: from harbour to harbour that part is lost.
    assert!((there.days - back.days - (UP - DOWN) * climb).abs() < 1.0);
    assert_eq!(there.cells.first(), Some(&from.cell));
    assert_eq!(there.cells.last(), Some(&to.cell));
    for pair in there.cells.windows(2) {
        assert!(p.sphere.neighbours(pair[0]).contains(&pair[1]), "{pair:?}");
        for (land, sea) in [(pair[0], pair[1]), (pair[1], pair[0])] {
            let leaves = p.is_land(land) && p.sea[sea.index()];
            assert!(!leaves || boats.harbours.contains(&land), "{land}");
        }
    }
    // On one land and without a harbour it is the way on foot.
    let near = p
        .sites()
        .iter()
        .find(|s| land(s.cell) == land(from.cell) && s.id != from.id);
    let near = near.expect("another site").place;
    let mut none = p.boats(6.0);
    none.harbours.clear();
    assert_eq!(
        p.travel_with(from.place, near, &none),
        p.travel(from.place, near)
    );
}

fn moved(from: Dir, east_m: f64, north_m: f64) -> Dir {
    let (east, north) = compass(from);
    let metre = 1.0 / RADIUS_KM / 1_000.0;
    let off = add(scale(east, east_m * metre), scale(north, north_m * metre));
    unit(add(from, off))
}

#[test]
fn the_ground_meets_its_cell_and_the_land_around_it() {
    let p = planet();
    // At every centre the surface is the cell's own height.
    for c in p.sphere.cells().filter(|c| p.is_land(*c)) {
        let (told, spot) = (p.height[c.index()], p.relief(p.sphere.centre(c)));
        assert!(
            (spot.height - told.max(0.5)).abs() < 0.01,
            "{c}: {told} {spot:?}"
        );
    }
    // No step where one cell ends and the next begins.
    for c in p.sphere.cells().filter(|c| p.is_land(*c)).step_by(60) {
        for m in p.sphere.neighbours(c) {
            let border = unit(add(p.sphere.centre(c), p.sphere.centre(*m)));
            for k in -3..3 {
                let at = |x: i32| p.spot(moved(border, f64::from(x), 0.0));
                let (a, b) = (at(k), at(k + 1));
                let step = (a.height - b.height).abs();
                assert!(step < 2.0 || a.wet != b.wet, "{c} to {m}: {a:?} {b:?}");
            }
        }
    }
}

#[test]
fn a_ground_is_cut_from_the_planet_and_its_rivers_run_down() {
    let p = planet();
    let (mut with_river, mut with_sea) = (0, 0);
    for site in p.sites().iter().step_by(97) {
        let g = p.ground(site);
        assert_eq!(g.heights.len(), ground::GRID * ground::GRID);
        let middle = ground::SIZE_M / 2.0;
        let here = p.spot(site.place);
        assert_eq!(here.wet, Wet::Dry, "{} stands in water", site.id);
        assert!((g.height(middle, middle) - here.height).abs() < 0.01);
        let [x, y] = g.slope(middle, middle);
        assert!(x.hypot(y) < 0.45, "{}: {x} {y}", site.id);
        let edge = p.spot(moved(site.place, middle, middle));
        assert!((g.height(2.0 * middle, 2.0 * middle) - edge.height).abs() < 0.5);
        // The next ground to the east shows the same land where they overlap.
        let next = p.ground_at(moved(site.place, 1_000.0, 0.0));
        let (a, b) = (
            g.height(middle + 1_000.0, middle),
            next.height(middle, middle),
        );
        assert!((a - b).abs() < 0.5, "{}: {a} {b}", site.id);
        for course in &g.courses {
            assert!(course.way.windows(2).all(|w| w[1][2] <= w[0][2] + 1e-9));
            with_river += usize::from(course.flow >= Flow::Stream);
        }
        with_sea += usize::from(g.shore);
    }
    assert!(with_river > 10 && with_sea > 3, "{with_river} {with_sea}");
}

#[test]
fn every_site_knows_the_climate_of_its_place_by_its_own_seasons() {
    let p = planet();
    let mut seen = std::collections::BTreeSet::new();
    let (mut north, mut south) = (0, 0);
    for s in p.sites() {
        let here = &s.climate;
        assert_eq!(here.southern, p.is_southern(s.place));
        let lat = lat_lon(s.place).0.abs();
        if lat > 25.0 {
            assert!(here.warmth_c[1] > here.warmth_c[3], "{}: {here:?}", s.id);
            *(if here.southern {
                &mut south
            } else {
                &mut north
            }) += 1;
        }
        let usual = &s.homeland.profile().climate;
        assert!((here.mean_c - usual.mean_c - here.off.warmer_c).abs() < 1e-9);
        assert!((here.normal_year_um / usual.normal_year_um - here.off.rain).abs() < 1e-9);
        assert!((here.season_rain.iter().sum::<f64>() - 4.0).abs() < 1e-9);
        // A year of the cell itself, but for its height and its neighbours' share.
        let cell = p.mean_warmth(s.cell);
        assert!(
            (here.mean_c - cell).abs() < 12.0,
            "{}: {cell} {here:?}",
            s.id
        );
        assert_eq!(
            here.winter.is_some(),
            here.year_swing_c * 0.985 > here.mean_c
        );
        assert!(
            seen.insert(here.mean_c.to_bits()),
            "{} is like another",
            s.id
        );
    }
    assert!(north > 500 && south > 500, "{north} {south}");
}

/// Gate W2.
const W2_SEEDS: u64 = 10;
const W2_YEARS: u32 = 1000;
const W2_SETTLEMENTS: usize = 300;
const W2_OF_TEN: usize = 8;

fn counts(village: &Settlement) -> &Counts {
    match &village.life {
        Life::Coarse(far) => &far.counts,
        Life::Full(_) => panic!("nobody looked at {}", village.id),
    }
}

/// Gate W6. A year of hunger brings less than this share of what the ten years before
/// it brought in the mean, and less than people need.
const W6_SHARE: f64 = 0.75;
const W6_YEARS: usize = 10;

/// People in villages in years of hunger, and how many of them died or left for it in
/// that year and the next.
#[derive(Clone, Copy, Default)]
struct Hungry {
    years: usize,
    heads: i64,
    lost: i64,
}

impl Hungry {
    fn add(&mut self, other: Self) {
        self.years += other.years;
        self.heads += other.heads;
        self.lost += other.lost;
    }

    fn share(&self) -> f64 {
        self.lost as f64 / self.heads as f64
    }
}

/// One village, year by year.
#[derive(Default)]
struct Lived {
    /// Entries of its history that were read, and food won until then.
    read: usize,
    won: i64,
    of_year: Vec<i64>,
    /// Heads and losses of a year of hunger that is not over, and whether a road led to
    /// a full neighbour.
    hungry: Option<(Hungry, bool)>,
}

/// Those who have a road all the way to a village whose store is full.
fn with_full_neighbour(land: &Continent) -> BTreeSet<SettlementId> {
    let at: BTreeMap<_, _> = land.living().map(|v| (v.site, v)).collect();
    let full = |v: &Settlement| counts(v).market.band == StoreBand::Ample;
    let mut all = BTreeSet::new();
    for (a, b) in land.ways().history().routes.keys() {
        let (Some(a), Some(b)) = (at.get(a), at.get(b)) else {
            continue;
        };
        if land.joined(a.id, b.id, Grade::Road) {
            all.extend(full(b).then_some(a.id));
            all.extend(full(a).then_some(b.id));
        }
    }
    all
}

/// At the end of a year. Adds to those with and those without such a road.
fn look_for_hunger(land: &Continent, lived: &mut Vec<Lived>, sums: &mut [Hungry; 2]) {
    lived.resize_with(land.villages().len(), Lived::default);
    let near = with_full_neighbour(land);
    for village in land.villages() {
        let (counts, own) = (counts(village), &mut lived[village.id.index()]);
        let entries = counts.log.entries();
        let lost = entries[own.read..].iter().map(|e| match e.told {
            Told::Starved { heads }
            | Told::Left {
                heads,
                reason: LeaveReason::Hunger,
            } => i64::from(heads),
            _ => 0,
        });
        let lost: i64 = lost.sum();
        own.read = entries.len();
        if let Some((mut before, road)) = own.hungry.take() {
            before.lost += lost;
            sums[usize::from(road)].add(before);
        }
        if village.over.is_some() {
            continue;
        }
        let won = counts.food.harvested + counts.food.won;
        let year = won - std::mem::replace(&mut own.won, won);
        let last = own.of_year.iter().rev().take(W6_YEARS);
        let mean = last.sum::<i64>() as f64 / W6_YEARS as f64;
        let is_hungry = own.of_year.len() >= W6_YEARS
            && (year as f64) < W6_SHARE * mean
            && year < 360 * counts.people_need();
        own.of_year.push(year);
        if is_hungry {
            let hungry = Hungry {
                years: 1,
                heads: counts.heads() + lost,
                lost,
            };
            own.hungry = Some((hungry, near.contains(&village.id)));
        }
    }
}

/// A thousand years of a continent.
struct Run {
    living: usize,
    /// In years of hunger: without a road to a full neighbour, and with one.
    hungry: [Hungry; 2],
    wrong: Vec<String>,
}

/// The first of the ten seeds: 1, or what the environment says, to see ten that nobody
/// had in view when the rules were made.
fn first_seed() -> u64 {
    let given = std::env::var("KEPLER_FIRST_SEED").ok();
    given.map_or(1, |s| s.parse().expect("a number"))
}

/// Those of all seeds, which gates W2 and W6 share.
fn runs() -> &'static [Run] {
    static RUNS: OnceLock<Vec<Run>> = OnceLock::new();
    RUNS.get_or_init(|| {
        let first = first_seed();
        let next = AtomicU64::new(first);
        let work = || {
            let seeds = std::iter::from_fn(|| Some(next.fetch_add(1, Ordering::Relaxed)));
            let seeds = seeds.take_while(|s| *s < first + W2_SEEDS);
            seeds.map(found_villages).collect::<Vec<_>>()
        };
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        std::thread::scope(|scope| {
            let others: Vec<_> = (0..cores).map(|_| scope.spawn(work)).collect();
            let all = others.into_iter();
            all.flat_map(|t| t.join().expect("the villages live"))
                .collect()
        })
    })
}

/// What becomes of one continent, and what is wrong with its foundings and loads.
fn found_villages(seed: u64) -> Run {
    let mut land = Continent::new(Planet::new(seed)).expect("room for four villages");
    let (mut lived, mut hungry) = (Vec::new(), [Hungry::default(); 2]);
    for _ in 0..W2_YEARS {
        land.advance_years(1, 1);
        look_for_hunger(&land, &mut lived, &mut hungry);
    }
    // Every load is on both books, or the audit says so.
    let mut wrong = land.audit();
    let mut taken: BTreeMap<_, [i64; 3]> = BTreeMap::new();
    for village in &land.villages()[4..] {
        let founding = village.founded.as_ref().expect("founded by somebody");
        let all = [
            founding.people().count() as i64,
            founding.food(),
            founding.money(),
        ];
        // The books of the daughter begin with what her founders brought.
        let counts = counts(village);
        let brought = [all[0], counts.food.opening, counts.money.opening];
        if brought != all || all.contains(&0) {
            wrong.push(format!("{}: {all:?} went, {brought:?} came", village.id));
        }
        let sums = taken.entry(founding.mother).or_default();
        sums.iter_mut()
            .zip(all)
            .for_each(|(sum, more)| *sum += more);
        // The founding, those who set out, and at least one reason for it.
        let chain = land.how_founded(village.id);
        let from_mother = chain.get(1).is_some_and(|c| c.village == founding.mother);
        if chain.len() < 3 || !from_mother {
            wrong.push(format!("{}: founded without a cause", village.id));
        }
    }
    for village in land.villages() {
        let counts = counts(village);
        let (heads, food) = (counts.census.founders, counts.food.founders);
        let gave = [heads, food, counts.money.founders];
        if gave != taken.remove(&village.id).unwrap_or_default() {
            wrong.push(format!("{}: gave {gave:?}, not what they took", village.id));
        }
    }
    let (living, all) = (land.living().count(), land.villages().len());
    let people: i64 = land.living().map(|v| v.life.residents()).sum();
    let loads: i64 = land.trade().dealt.values().map(|d| d.loads).sum();
    if loads == 0 {
        wrong.push("nobody sent any load".into());
    }
    let [without, with] = hungry;
    println!(
        "seed {seed}: {living} settlements with {people} people, {all} founded in all, \
         {loads} loads; in years of hunger {:.1} % lost with a road ({}), {:.1} % without ({})",
        100.0 * with.share(),
        with.years,
        100.0 * without.share(),
        without.years
    );
    Run {
        living,
        hungry,
        wrong,
    }
}

#[test]
fn w2_villages_found_villages() {
    let all = runs();
    assert_eq!(all.len() as u64, W2_SEEDS);
    let wrong: Vec<&String> = all.iter().flat_map(|run| &run.wrong).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
    let enough = all.iter().filter(|r| r.living >= W2_SETTLEMENTS).count();
    assert!(
        enough >= W2_OF_TEN,
        "{enough} of {W2_SEEDS} seeds have {W2_SETTLEMENTS} settlements"
    );
}

#[test]
fn w6_a_road_to_a_full_neighbour_helps_in_years_of_hunger() {
    let mut sums = [Hungry::default(); 2];
    for run in runs() {
        assert!(run.wrong.is_empty(), "{:#?}", run.wrong);
        sums[0].add(run.hungry[0]);
        sums[1].add(run.hungry[1]);
    }
    let [without, with] = sums;
    println!(
        "{:.2} % of {} lost with a road, {:.2} % of {} without",
        100.0 * with.share(),
        with.heads,
        100.0 * without.share(),
        without.heads
    );
    assert!(with.years > 1000 && without.years > 1000);
    assert!(with.share() < without.share());
}

/// Gate W4.
const W4_SECONDS: f64 = 2.0;

/// People, food and money of a village, however it is lived.
fn sums(village: &Settlement) -> [i64; 3] {
    match &village.life {
        Life::Coarse(far) => {
            let counts = &far.counts;
            let homes = || counts.homes.iter();
            let abroad: i64 = counts.away.iter().map(|g| g.purse).sum();
            [
                counts.heads(),
                counts.market.store_g + homes().map(|h| h.pantry).sum::<i64>(),
                counts.market.treasury + homes().map(|h| h.purse).sum::<i64>() + abroad,
            ]
        }
        Life::Full(sim) => {
            let world = sim.world();
            let heads = world.residents.len() as i64;
            [heads, world.food.in_stock(), world.money.in_stock()]
        }
    }
}

/// Who everybody is that has been here, by who they are.
fn known(village: &Settlement) -> BTreeMap<(SettlementId, u32), String> {
    let Life::Full(sim) = &village.life else {
        panic!("somebody looks at {}", village.id);
    };
    let who = |n: u32| {
        let who = village.who(n);
        (who.village, who.number)
    };
    let people = sim.world().people.iter();
    let each = people.map(|p| {
        let parents = [p.mother, p.father].map(|q| q.map(|q| who(q.0)));
        let is = (&p.given, &p.surname, p.sex, p.born, parents);
        (who(p.id.0), format!("{is:?}"))
    });
    each.collect()
}

/// Every village that lives is opened and closed, and a year later once more. How long
/// the slowest took, and the hash of the world after it.
fn open_all(mut land: Continent, threads: usize) -> (f64, usize, String) {
    let mut slowest: f64 = 0.0;
    let mut seen = BTreeMap::new();
    let mut opened = 0;
    for time in 0..2 {
        let all: Vec<SettlementId> = land.living().map(|v| v.id).collect();
        // Some stay open for a month, so that people live on while somebody looks.
        for some in all.chunks(40) {
            for id in some {
                let before = sums(&land.villages()[id.index()]);
                let started = Instant::now();
                assert!(land.apply(Order::Look(*id)), "{id}");
                slowest = slowest.max(started.elapsed().as_secs_f64());
                opened += 1;
                let village = &land.villages()[id.index()];
                assert_eq!(sums(village), before, "{id} opens");
                assert_eq!(village.life.audit(), Vec::<String>::new(), "{id}");
                let now = known(village);
                if let Some(then) = seen.get(id) {
                    let then: &BTreeMap<_, String> = then;
                    for (who, was) in then {
                        assert_eq!(now.get(who), Some(was), "{who:?} in {id}");
                    }
                }
            }
            if some.first() == all.first() {
                land.advance_months(1, threads);
            }
            for id in some {
                let village = &land.villages()[id.index()];
                let before = sums(village);
                if time == 0 {
                    seen.insert(*id, known(village));
                }
                assert!(land.apply(Order::LookAway(*id)), "{id}");
                assert_eq!(sums(&land.villages()[id.index()]), before, "{id} closes");
            }
        }
        assert_eq!(land.audit(), Vec::<String>::new());
        land.advance_months(12, threads);
    }
    (slowest, opened, land.hash().to_string())
}

#[test]
fn w4_any_village_can_be_entered() {
    let seed = first_seed();
    let land = Continent::among(Planet::new(seed), WithGods::On);
    let mut land = land.expect("room for four villages");
    land.advance_years(W2_YEARS, 4);
    let (slowest, opened, hash) = open_all(land.clone(), 4);
    println!("seed {seed}: {opened} times a village was opened, at most {slowest:.2} s");
    assert!(opened >= 2 * W2_SETTLEMENTS);
    assert!(slowest <= W4_SECONDS, "{slowest} s");
    // Gate E4: twice, and on any number of threads.
    let (_, _, again) = open_all(land.clone(), 4);
    let (_, _, alone) = open_all(land, 1);
    assert_eq!((&hash, &hash), (&again, &alone));
}
