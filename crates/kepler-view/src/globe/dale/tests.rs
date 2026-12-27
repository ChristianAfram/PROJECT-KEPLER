use std::sync::OnceLock;

use kepler_sim::planet::Planet;

use super::*;

fn terrain() -> &'static Terrain {
    static MADE: OnceLock<Terrain> = OnceLock::new();
    MADE.get_or_init(|| Terrain::new(Arc::new(Planet::new(7))))
}

/// The first four sites and some more from all over the planet.
fn sites() -> Vec<&'static Site> {
    let planet = &terrain().planet;
    let first = planet.first_sites().expect("room").map(|s| s.id);
    let first = first.into_iter().filter_map(|id| planet.site(id));
    first
        .chain(planet.all_sites().iter().step_by(530))
        .collect()
}

fn valley(site: &Site) -> Valley {
    Valley::generate_in(site.homeland, terrain().seed_of(site.id))
}

fn on_circle(far: f64) -> impl Iterator<Item = DVec2> {
    (0..360).map(move |k| DVec2::from_angle(f64::from(k).to_radians()) * far)
}

/// The planet's ground is the valley's to the centimetre within its radius, the
/// planet's own beyond the rim, and nowhere between does it leap.
#[test]
fn world_the_ground_is_the_valleys_and_meets_the_planet() {
    let terrain = terrain();
    for site in sites() {
        let valley = valley(site);
        let dale = Dale::new(terrain, site, &valley, VILLAGE_KM);
        let round = Round::new(
            terrain,
            vec![Arc::new(Dale::new(terrain, site, &valley, VILLAGE_KM))],
        );
        let level = valley.height_at(valley.square);
        for far in [0.0, 0.7, 1.9, 2.79] {
            for p in on_circle(far) {
                let at = [
                    valley.square[0] + 1_000.0 * p.x as f32,
                    valley.square[1] + 1_000.0 * p.y as f32,
                ];
                let theirs = f64::from(valley.height_at(at) - level) + dale.base + drop_m(p);
                let here = round.at(dale.place(p));
                assert!((here.surface - theirs).abs() < 0.05, "{far} km: {here:?}");
                assert!(here.wet == Wet::Dry && here.valley >= 1.0);
            }
        }
        for p in on_circle(dale.rim + 0.01) {
            let d = dale.place(p);
            assert_eq!(round.spot(d, true).surface, terrain.spot(d, true).surface);
        }
        // Water in the ring is the planet's: the valley floods nothing.
        for far in [3.2, 4.0, 4.8] {
            for p in on_circle(far) {
                let under = |(height, level): (f64, Option<f64>)| level.is_some_and(|l| height < l);
                let d = dale.place(p);
                let lie = round.lie(d).expect("in the ring");
                let here = under(round.bare(d));
                let planet = under(terrain.bare(lie.planet));
                assert!(!here || planet, "{:?}: a flood", site.id);
                let wet = round.spot(d, true).wet != Wet::Dry;
                assert!(here || !wet, "{:?}: the two agree", site.id);
            }
        }
        // A step of a metre across either edge of the ring.
        for edge in [dale.radius, dale.rim] {
            for way in on_circle(1.0) {
                let [a, b] = [edge - 0.0005, edge + 0.0005].map(|far| {
                    let d = dale.place(way * far);
                    let own = terrain.spot(d, true).surface;
                    // The planet's own shores are steps.
                    let own = if edge == dale.rim { own } else { 0.0 };
                    round.spot(d, true).surface - own
                });
                assert!(
                    (a - b).abs() < 1.0,
                    "{:?}: {a} and {b} at {edge} km",
                    site.id
                );
            }
        }
    }
}

/// The planet's river comes to the valley's rim where the valley's own does, within a
/// metre, and so on the way out.
#[test]
fn world_the_river_meets_the_valleys_within_a_metre() {
    let terrain = terrain();
    let (mut met, mut without) = (0, 0);
    for site in sites() {
        let dale = Arc::new(Dale::new(terrain, site, &valley(site), VILLAGE_KM));
        let round = Round::new(terrain, vec![dale.clone()]);
        let (_, course) = dale.course(terrain, dale.rim);
        let Some(ends) = crossings(&course, dale.radius) else {
            without += 1;
            continue;
        };
        let own = [dale.river[0], dale.river[dale.river.len() - 1]];
        for (theirs, own) in ends.into_iter().zip(own) {
            let Some(at) = theirs else { continue };
            let led = dale.turned(along(&course, at), 1.0, false);
            let off_m = led.distance(own) * 1_000.0;
            assert!(off_m < 1.0, "{:?}: {off_m} m", site.id);
            met += 1;
        }
        // What is painted runs up to it as well.
        let rivers = round.rivers(dale.middle, dale.rim / RADIUS_KM);
        let ends = |p: DVec2| {
            let points = rivers
                .iter()
                .flat_map(|r| [r.way[0], r.way[r.way.len() - 1]]);
            let near = points.map(|d| dale.local(d).distance(p));
            near.filter(|far| *far > 1e-9).fold(f64::MAX, f64::min)
        };
        if dale.twist != Twist::None {
            assert!(own.into_iter().any(|p| ends(p) < STEP_KM), "{:?}", site.id);
        }
    }
    println!("{met} ends met, {without} sites without a river of the planet");
    assert!(met > 20);
}

/// There and back is the same point, and the ring never folds.
#[test]
fn world_the_ring_turns_without_folding() {
    for (of, to) in [
        ([Some(0.3), Some(2.9)], [Some(3.4), Some(6.0)]),
        ([Some(1.0), Some(1.4)], [Some(-2.0), Some(1.9)]),
        ([Some(-3.0), None], [Some(3.0), Some(0.0)]),
        ([None, None], [Some(1.0), Some(2.0)]),
    ] {
        let twist = Twist::new(of, to);
        for share in [0.0, 0.3, 0.8, 1.0] {
            let mut last = twist.turn(-0.001, share, false);
            for k in 0..628 {
                let a = f64::from(k) * 0.01;
                let there = twist.turn(a, share, false);
                let step = turns(there - last);
                assert!(step < 2.0, "{twist:?} folds at {a}: {step}");
                last = there;
                let back = twist.turn(there, share, true);
                assert!(turns(back - a + 1.0) - 1.0 < 1e-9, "{a} became {back}");
            }
        }
    }
}

/// The village's scene is the simulation's to the last sample where it is lived in and
/// worked, and the planet's beyond.
#[test]
fn world_the_scene_is_the_valley_with_the_planet_round_it() {
    let terrain = terrain();
    for site in sites().into_iter().take(4) {
        let own = valley(site);
        let dale = terrain.round(DVec3::from(site.place), 0.0);
        let dale = dale.dales.iter().find(|d| d.site == site.id).expect("made");
        let (scene, waters) = dale.scene(terrain, own.clone());
        assert!(waters.iter().all(|i| scene.cover[*i] == Cover::Water));
        let round = terrain.round(dale.middle, f64::from(SIZE_M) / 1_000.0);
        assert_eq!((&scene.homes, &scene.fields), (&own.homes, &own.fields));
        let square = DVec2::new(own.square[0].into(), own.square[1].into()) / 1_000.0;
        let level = f64::from(scene.height_at(scene.square));
        for far in [0.0, 1.0, 2.0, 2.8] {
            for p in on_circle(far) {
                let at = ((square + p) * 1_000.0).as_vec2().to_array();
                assert_eq!(scene.height_at(at), own.height_at(at), "{far} km");
            }
        }
        // Between two samples both read straight lines, so on the samples.
        for i in (0..GRID * GRID).step_by(97) {
            let p = DVec2::new((i % GRID) as f64, (i / GRID) as f64) * CELL_KM - square;
            let planet = round.at(dale.place(p)).surface - dale.base - drop_m(p);
            let here = f64::from(scene.heights[i]) - level;
            assert!((here - planet).abs() < 0.1, "{p}: {here} and {planet}");
        }
        assert!(scene.river.windows(2).all(|w| {
            let step = (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1]);
            step < 400.0
        }));
        assert!(scene.river.iter().any(|p| own.river.contains(p)));
    }
}

/// Where two valleys would overlap, the nearer has the ground, and one goes over into
/// the other without a step.
#[test]
fn world_the_nearer_of_two_valleys_wins_softly() {
    let terrain = terrain();
    let all = terrain.planet.all_sites();
    let far = |a: &Site, b: &Site| DVec3::from(a.place).distance(b.place.into()) * RADIUS_KM;
    let (a, b) = all
        .iter()
        .find_map(|a| Some((a, all.iter().find(|b| b.id != a.id && far(a, b) < 8.4)?)))
        .expect("two neighbours");
    let round = terrain.round(DVec3::from(a.place), 10.0);
    let (from, to) = (DVec3::from(a.place), DVec3::from(b.place));
    let side = from.cross(to).normalize() / RADIUS_KM;
    for off in [-3.0, -1.0, 0.0, 2.0] {
        let at = |k: i32| {
            let d = from.lerp(to, f64::from(k) / 2_000.0) + side * off;
            round.spot(d.normalize(), true).surface
        };
        let steps = (0..2_000).map(|k| (at(k + 1) - at(k)).abs());
        let most = steps.fold(0.0, f64::max);
        assert!(most < 3.0, "a step of {most} m in 4 m, {off} km beside");
    }
    let first = round.at(from);
    let second = round.at(to);
    assert!(first.valley >= 1.0 && second.valley >= 1.0);
}
