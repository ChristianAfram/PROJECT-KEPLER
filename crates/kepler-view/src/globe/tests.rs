//! The ground without a window: it has no gap, lies on the sim's surface and
//! stands up to the poles and the date line; and the screen goes there and back.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use bevy::math::DVec3;
use kepler_sim::planet::sphere::from_lat_lon;
use kepler_sim::planet::{Planet, RADIUS_KM};

use super::cube::{self, DEEPEST, Key, sim};
use super::data::Terrain;
use super::lod::{Sight, choose};
use super::patch::{self, QUADS, VALLEYS_FROM, skirt_km};
use super::*;

fn terrain() -> Arc<Terrain> {
    static MADE: OnceLock<Arc<Terrain>> = OnceLock::new();
    MADE.get_or_init(|| Arc::new(Terrain::new(Arc::new(Planet::new(7)))))
        .clone()
}

/// The square of a level that holds a direction.
fn holding(d: DVec3, level: u8) -> Key {
    let face = (0..6)
        .max_by(|a, b| {
            let out = |f: &u8| d.dot(cube::FACES[usize::from(*f)][0]);
            out(a).total_cmp(&out(b))
        })
        .expect("six faces");
    let [s, t] = cube::on_face(face, d).expect("on its face");
    let n = 1u32 << level;
    let index = |v: f64| ((v * f64::from(n)) as u32).min(n - 1);
    Key {
        face,
        level,
        x: index(s),
        y: index(t),
    }
}

/// Height above the sea of the mesh's edge nearest to a direction that lies on
/// it: straight from vertex to vertex.
fn on_edge(edge: &[DVec3], d: DVec3) -> Option<f64> {
    edge.windows(2).find_map(|pair| {
        let (a, b) = (pair[0], pair[1]);
        let (along, to) = (b - a, d * a.length() - a);
        let share = to.dot(along) / along.length_squared();
        (-1e-6..=1.0 + 1e-6)
            .contains(&share)
            .then(|| a.lerp(b, share.clamp(0.0, 1.0)).length() - RADIUS_KM)
    })
}

/// The four edges of a square's mesh.
fn edges(terrain: &Terrain, key: Key) -> [Vec<DVec3>; 4] {
    let (_, points) = patch::shape(terrain, key);
    let n = QUADS + 1;
    let line = |of: &dyn Fn(usize) -> usize| (0..n).map(|i| points[of(i)]).collect();
    [
        line(&|i| i),
        line(&|i| QUADS * n + i),
        line(&|i| i * n),
        line(&|i| i * n + QUADS),
    ]
}

#[test]
fn squares_of_any_two_levels_meet_without_a_gap() {
    let terrain = terrain();
    let sites = terrain.planet.first_sites().expect("four villages");
    // Edges by the villages, at a face's edge, by a pole and on the date line.
    let places = [
        DVec3::from(sites[0].place),
        DVec3::from(sites[1].place),
        DVec3::from(sites[3].place),
        DVec3::new(1.0, 1.0, 0.3).normalize(),
        DVec3::from(from_lat_lon(89.9, 30.0)),
        DVec3::from(from_lat_lon(-20.0, 180.0)),
    ];
    let mut worst: f64 = 0.0;
    let mut pairs = [[false; 10]; 10];
    for place in places {
        for coarse in 0..=DEEPEST {
            let big = holding(place, coarse);
            let big_edges = edges(&terrain, big);
            for fine in coarse..=DEEPEST {
                // The squares of the finer level just outside each edge.
                for (side, edge) in big_edges.iter().enumerate() {
                    let along = 0.37;
                    let step = 0.3 / f64::from(1u32 << (fine - coarse));
                    let (u, v) = match side {
                        0 => (along, -step),
                        1 => (along, 1.0 + step),
                        2 => (-step, along),
                        _ => (1.0 + step, along),
                    };
                    let other = holding(big.dir(u, v), fine);
                    for other_edge in &edges(&terrain, other) {
                        for k in 0..=64 {
                            // Along the finer edge, wherever it runs on ours.
                            let at = f64::from(k) / 64.0 * QUADS as f64;
                            let i = (at as usize).min(QUADS - 1);
                            let p = other_edge[i].lerp(other_edge[i + 1], at - i as f64);
                            let d = p.normalize();
                            let Some(here) = on_edge(edge, d) else {
                                continue;
                            };
                            // Only the edge that lies on ours, not one that crosses.
                            let plane = edge[0].cross(edge[QUADS]).normalize();
                            let ends = [other_edge[0], other_edge[QUADS]];
                            if ends.iter().any(|e| e.normalize().dot(plane).abs() > 2e-4) {
                                continue;
                            }
                            let there = p.length() - RADIUS_KM;
                            let gap = (here - there).abs();
                            let skirt = skirt_km(if here > there { coarse } else { fine });
                            assert!(
                                gap < skirt,
                                "{gap:.2} km between {big:?} and {other:?}, skirt {skirt:.2}"
                            );
                            worst = worst.max(gap / skirt);
                            pairs[usize::from(coarse)][usize::from(fine)] = true;
                        }
                    }
                }
            }
        }
    }
    for (coarse, row) in pairs.iter().enumerate() {
        for (fine, met) in row.iter().enumerate().skip(coarse) {
            assert!(met, "levels {coarse} and {fine} were never compared");
        }
    }
    println!("the widest gap takes {:.0} % of its skirt", worst * 100.0);
}

/// The nearest point eastwards whose square lies clear of every village's ring.
fn open_land(terrain: &Terrain, from: DVec3) -> DVec3 {
    let (east, _) = kepler_sim::planet::sphere::compass(sim(from));
    let steps =
        (0..60).map(|km| (from + DVec3::from(east) * f64::from(km) / RADIUS_KM).normalize());
    let mut clear = steps.filter(|d| terrain.round(*d, 3.0).is_empty());
    clear.next().expect("land between the villages")
}

/// Of the planet where no village may stand, and of the village's valley where one
/// does: `dale` holds that to the valley the sim lives in.
#[test]
fn every_point_of_the_ground_lies_on_the_sims_surface() {
    let terrain = terrain();
    let planet = terrain.planet.clone();
    let sites = planet.first_sites().expect("four villages");
    let mut dice = 0.618_f64;
    let (mut most_fine, mut most_between) = (0.0_f64, 0.0_f64);
    let (mut between, mut count) = (0.0, 0.0);
    let villages = sites.iter().map(|s| (DVec3::from(s.place), true));
    let open = sites
        .iter()
        .map(|s| (open_land(&terrain, DVec3::from(s.place)), false));
    for (place, is_village) in villages.chain(open) {
        let truth = |d: DVec3| {
            if is_village {
                terrain.round(d, 0.0).spot(d, true).surface
            } else {
                planet.spot(sim(d)).surface
            }
        };
        for level in [VALLEYS_FROM, DEEPEST] {
            // A larger square always holds some village.
            if !is_village && level < DEEPEST {
                continue;
            }
            let key = holding(place, level);
            let (heights, points) = patch::shape(&terrain, key);
            for (k, p) in points.iter().enumerate().step_by(7) {
                let true_m = truth(p.normalize());
                most_fine = most_fine.max((heights[k] * 1_000.0 - true_m).abs());
            }
            if level < DEEPEST {
                continue;
            }
            // Between the vertices, on the flat of the triangles.
            for _ in 0..400 {
                dice = (dice * 997.0).fract();
                let u = dice;
                dice = (dice * 991.0).fract();
                let v = dice;
                let flat = patch::mesh_height(&heights, u, v) * 1_000.0;
                let off = (flat - truth(key.dir(u, v))).abs();
                most_between = most_between.max(off);
                between += off;
                count += 1.0;
            }
        }
    }
    let mean = between / count;
    println!(
        "at vertices {most_fine:.2} m; between {mean:.1} m on average, {most_between:.0} m at most"
    );
    assert!(most_fine < 1.0, "{most_fine}");
    assert!(mean < 8.0 && most_between < 90.0, "{mean} {most_between}");
}

#[test]
fn the_poles_and_the_date_line_are_ground_like_any_other() {
    let terrain = terrain();
    for (lat, lon) in [
        (90.0, 0.0),
        (-90.0, 0.0),
        (0.0, 180.0),
        (45.0, -180.0),
        (-60.0, 179.999),
    ] {
        let d = DVec3::from(from_lat_lon(lat, lon));
        for level in [0, 3, DEEPEST] {
            let made = patch::build(&terrain, holding(d, level));
            assert!(made.positions.iter().all(|p| p.is_finite()), "{lat} {lon}");
            assert!(made.radius.is_finite() && made.radius > 0.0);
            assert_eq!(made.albedo.len(), patch::TEXELS * patch::TEXELS * 4);
        }
    }
}

#[test]
fn a_square_has_its_skirt_and_all_its_pictures() {
    let terrain = terrain();
    let made = patch::build(&terrain, Key::root(0));
    let indices = patch::indices();
    assert_eq!(indices.len() / 3, 2 * QUADS * QUADS + 8 * QUADS);
    assert!(indices.iter().all(|i| (*i as usize) < made.positions.len()));
    assert_eq!(made.positions.len(), made.uvs.len());
    let (all, levels) = patch::with_mips(made.albedo, patch::TEXELS, true);
    assert_eq!(levels, 8);
    let texels: usize = (0..levels).map(|l| (patch::TEXELS >> l).pow(2)).sum();
    assert_eq!(all.len(), 4 * texels);
}

#[test]
fn going_to_the_planet_wakes_its_eye_and_leaving_gives_the_village_back() {
    let mut app = App::new();
    app.init_resource::<Settled>()
        .insert_resource(Screen::Playing)
        .add_systems(Update, open_close);
    let village = app.world_mut().spawn((MainCamera, Camera::default())).id();
    let active = |app: &mut App| app.world().get::<Camera>(village).expect("kept").is_active;
    let globes = |app: &mut App| {
        let world = app.world_mut();
        world
            .query_filtered::<(), With<GlobeCamera>>()
            .iter(world)
            .count()
    };
    app.update();
    assert!(active(&mut app) && globes(&mut app) == 0);
    app.insert_resource(Screen::Planet);
    app.update();
    app.update();
    assert!(!active(&mut app) && globes(&mut app) == 1);
    assert!(!app.world().resource::<Settled>().0, "a picture would wait");
    app.insert_resource(Screen::Title);
    app.update();
    assert!(active(&mut app) && globes(&mut app) == 0);
    assert!(app.world().resource::<Settled>().0);
}

#[test]
fn arriving_looks_five_kilometres_down_on_the_site_and_its_ground() {
    let terrain = terrain();
    let site = terrain.planet.first_sites().expect("four villages")[0];
    let (view, ground) = arrival(&terrain.planet, &site);
    assert_eq!(view.height_km, 5.0);
    assert!(view.target.distance(DVec3::from(site.place)) < 1e-9);
    assert_eq!(ground.place, site.place);
}

/// Seconds this thread has been on a processor, where the system tells.
fn busy_seconds() -> Option<f64> {
    let told = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    let nanoseconds: f64 = told.split_whitespace().next()?.parse().ok()?;
    Some(nanoseconds / 1e9)
}

#[test]
fn a_close_view_is_built_by_three_workers() {
    let terrain = terrain();
    let home = terrain.planet.first_sites().expect("sites")[0].place;
    let view = GlobeView::over(DVec3::from(home), 30.0);
    let pose = view.pose(|d| terrain.surface_km(d));
    let sight = Sight::of(&pose, 1920.0, 1080.0, LENS);
    // All that must be made, coarse to fine, as the game asks for it.
    let mut made = BTreeSet::new();
    let shown = loop {
        let choice = choose(&sight, |k| made.contains(&k));
        if choice.want.is_empty() {
            break choice.show.len();
        }
        made.extend(choice.want);
    };
    let keys: Vec<Key> = made.into_iter().collect();
    let next = AtomicUsize::new(0);
    let start = Instant::now();
    let busy: Vec<Option<f64>> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..3)
            .map(|_| {
                scope.spawn(|| {
                    let before = busy_seconds();
                    while let Some(key) = keys.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let patch = super::patch::build(&terrain, *key);
                        assert_eq!(patch.key, *key);
                        for (picture, srgb) in [
                            (patch.albedo, true),
                            (patch.normal, false),
                            (patch.climate, false),
                            (patch.fields, false),
                            (patch.traits, false),
                        ] {
                            let side = (picture.len() / 4).isqrt();
                            super::patch::with_mips(picture, side, srgb);
                        }
                    }
                    Some(busy_seconds()? - before?)
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().expect("a worker"))
            .collect()
    });
    println!(
        "close view: {shown} squares shown, {} built in {:.1} s of 3 threads; {:?} s on a processor each",
        keys.len(),
        start.elapsed().as_secs_f64(),
        busy
    );
}
