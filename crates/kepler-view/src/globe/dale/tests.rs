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
                let planet = under(terrain.bare(lie.d));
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

/// The valley's river goes on from the metre where the valley ends, to the metre where
/// the planet's own course is left, or into water; and it never runs round the village.
#[test]
fn world_the_river_meets_the_valleys_within_a_metre() {
    let terrain = terrain();
    let (mut met, mut mouths, mut brooks, mut without) = (0, 0, 0, 0);
    for site in sites() {
        let dale = Dale::new(terrain, site, &valley(site), VILLAGE_KM);
        let round = terrain.round(dale.middle, 2.0 * dale.rim);
        let (_, course) = dale.course(terrain, dale.rim);
        let own = [dale.river[0], dale.river[dale.river.len() - 1]];
        for (join, own) in dale.joins.iter().zip(own) {
            assert!(join.way[0].distance(own) < 0.001, "{:?}", site.id);
            let to = join.way[join.way.len() - 1];
            match join.onward {
                Onward::Up | Onward::Down => {
                    let off = off_line(&course, to);
                    assert!(off < 0.001, "{:?}: {off} km", site.id);
                    met += 1;
                }
                Onward::Mouth => mouths += 1,
                Onward::Brook => brooks += 1,
            }
            // From above it is a river, not a ring.
            let turned = join.way.windows(2).map(|w| sweep(angle(w[0]), angle(w[1])));
            let turned = turned.sum::<f64>().abs().to_degrees();
            assert!(turned < 190.0, "{:?}: {turned} degrees round", site.id);
            for step in join.way.windows(2) {
                let far = step[0].distance(step[1]);
                assert!(far < 4.0 * STEP_KM, "{:?}: a leap of {far} km", site.id);
                assert!(step[1].length() > dale.radius - 0.01, "{:?}", site.id);
            }
        }
        without += u32::from(course.is_empty());
        // What is painted has no loose end between the planet's course and the valley's.
        let rivers = round.rivers(dale.middle, 2.0 * dale.rim / RADIUS_KM);
        let far = |p: DVec2, r: &River| {
            let ends = [r.way[0], r.way[r.way.len() - 1]];
            ends.map(|d| dale.local(d).distance(p))
                .into_iter()
                .fold(f64::MAX, f64::min)
        };
        for join in &dale.joins {
            let to = join.way[join.way.len() - 1];
            if matches!(join.onward, Onward::Up | Onward::Down) && !dale.passes {
                let meet = rivers.iter().filter(|r| far(to, r) < 0.001).count();
                assert!(
                    meet >= 2,
                    "{:?}: a loose end at {to}, {:?}",
                    site.id,
                    join.onward
                );
                let wide = rivers.iter().filter(|r| far(to, r) < 0.001);
                let wide: Vec<f64> = wide.map(River::width_km).collect();
                let (least, most) = wide
                    .iter()
                    .fold((f64::MAX, 0.0f64), |(l, m), w| (l.min(*w), m.max(*w)));
                let leap = (most - least) * 1_000.0;
                assert!(leap < 12.0, "{:?}: {leap} m wider at {to}", site.id);
            }
        }
    }
    println!("{met} ends met, {mouths} mouths, {brooks} brooks, {without} sites without a river");
    assert!(met > 20);
}

fn off_line(line: &[DVec2], p: DVec2) -> f64 {
    let pieces = line.windows(2).map(|w| {
        let (a, ab) = (w[0], w[1] - w[0]);
        let t = (p - a).dot(ab) / ab.length_squared().max(1e-18);
        (a + ab * t.clamp(0.0, 1.0)).distance(p)
    });
    pieces.fold(f64::MAX, f64::min)
}

/// Each end of the valley's river takes the nearer end of the planet's, whichever way
/// that runs, so no way is longer than it must be and no two cross.
#[test]
fn world_the_ends_that_are_nearest_are_joined() {
    let terrain = terrain();
    let site = &sites()[0];
    let own = Dale::new(terrain, site, &valley(site), VILLAGE_KM);
    let [up, down] = [own.river[0], own.river[own.river.len() - 1]].map(|p| p.normalize());
    for (from, to) in [(up, down), (down, up)] {
        let mut dale = Dale::new(terrain, site, &valley(site), VILLAGE_KM);
        dale.others.clear();
        let line = [from * 9.0, from * 1.0, DVec2::ZERO, to * 1.0, to * 9.0];
        dale.join(&close(&line, STEP_KM));
        for (join, end) in dale.joins.iter().zip([up, down]) {
            let last = join.way[join.way.len() - 1];
            assert!((last.length() - dale.rim).abs() < 0.001, "{last}");
            assert!(last.normalize().distance(end) < 0.05, "{last} for {end}");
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
