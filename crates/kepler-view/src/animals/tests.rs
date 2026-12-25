use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use bevy::ecs::system::RunSystemOnce;
use kepler_sim::World as Land;
use kepler_sim::clock::{DAY, HOUR};
use kepler_sim::events::FoodSource;
use kepler_sim::valley::Valley;

use super::herd::{Ground, lay_out, pose, wanted, yards as keep_yards};
use super::*;
use crate::bridge::{Moment, realm_in, world_in};
use crate::capture::Capture;
use crate::moving::MovingPlugin;
use crate::settlement::plan::{self, Shape};
use crate::ui::Selection;

const NOON: Moment = Moment {
    years: 0,
    date: [6, 1],
    hour: 12,
    rain: false,
};

fn households(world: &Land) -> Vec<(u32, u8)> {
    world
        .resident_households()
        .filter_map(|h| Some((h.plot?, h.members.len().min(255) as u8)))
        .collect()
}

/// Everything a land has, herds and yards.
fn all_of(land: Homeland, seed: u64) -> (Valley, Plan, i64) {
    let sim = world_in(land, seed, NOON);
    let valley = Valley::generate_in(land, sim.world().seed);
    let mut plan = lay_out(&valley);
    let yards = keep_yards(&valley, &households(sim.world()));
    plan.animals.extend(yards);
    (valley, plan, sim.world().tick)
}

#[test]
fn every_land_has_its_kinds() {
    use Species::*;
    let expected = [
        (Homeland::Valley, vec![Sheep, Cow, Hen, Dog, Bird]),
        (Homeland::Desert, vec![Goat, Camel, Hen, Dog, Bird]),
        (Homeland::Woods, vec![Goat, Pig, Deer, Hen, Dog, Bird]),
        (Homeland::Snow, vec![Reindeer, Dog, Bird]),
    ];
    for (land, kinds) in expected {
        for seed in [1, 7, 11] {
            let (_, plan, _) = all_of(land, seed);
            let found: BTreeSet<Species> = plan.animals.iter().map(|a| a.species).collect();
            let kinds: BTreeSet<Species> = kinds.iter().copied().collect();
            assert_eq!(found, kinds, "{land} of seed {seed}");
        }
    }
}

#[test]
fn reindeer_and_deer_follow_the_stock() {
    for (land, species, source) in [
        (Homeland::Snow, Species::Reindeer, FoodSource::Herd),
        (Homeland::Woods, Species::Deer, FoodSource::Game),
    ] {
        let sim = world_in(land, 7, NOON);
        let mut world = sim.world().clone();
        let at = land
            .profile()
            .livings
            .iter()
            .position(|l| l.source == source)
            .unwrap();
        let full = wanted(&world, species);
        assert!(full >= 6, "{species:?}: {full}");
        world.livings.stocks[at].grams /= 2.0;
        let half = wanted(&world, species);
        assert!(half.abs_diff(full / 2) <= 1, "{full} then {half}");
        world.livings.stocks[at].grams = 0.0;
        assert_eq!(wanted(&world, species), 0);
    }
}

#[test]
fn nobody_stands_in_water_a_house_or_a_field() {
    for land in Homeland::ALL {
        for seed in [1, 7, 11] {
            let (valley, plan, tick) = all_of(land, seed);
            let ground = Ground::new(&valley);
            for minute in (0..DAY).step_by(10) {
                let t = (tick + minute) as f64;
                for animal in &plan.animals {
                    if animal.species == Species::Bird {
                        continue;
                    }
                    let p = pose(valley.seed, &plan.herds, animal, t);
                    if !p.shown {
                        continue;
                    }
                    let what = format!(
                        "{:?} {} of {land}, seed {seed}, minute {minute}, at {:?}",
                        animal.species, animal.id, p.at
                    );
                    assert!(!ground.in_water(p.at), "in the water: {what}");
                    assert!(!ground.in_field(p.at), "in a field: {what}");
                    let housed = valley.homes.iter().enumerate().any(|(n, home)| {
                        let front =
                            (Vec2::from(valley.square) - Vec2::from(*home)).normalize_or(Vec2::Y);
                        let at = Vec2::from(p.at) - Vec2::from(*home);
                        let half = Shape::of(n, None).half();
                        at.dot(front.perp()).abs() < half.x && at.dot(front).abs() < half.y
                    });
                    assert!(!housed, "in a house: {what}");
                    if !matches!(animal.species, Species::Hen | Species::Dog) {
                        assert!(
                            plan::distance(p.at, valley.square) > plan::SQUARE_R,
                            "on the square: {what}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn the_same_seed_and_time_give_the_same_places() {
    for land in Homeland::ALL {
        let (valley, first, tick) = all_of(land, 7);
        let (_, again, _) = all_of(land, 7);
        assert_eq!(first.animals.len(), again.animals.len());
        for (a, b) in first.animals.iter().zip(&again.animals) {
            for hours in [0, 5, 13, 23] {
                let t = (tick + hours * HOUR) as f64 + 0.25;
                assert_eq!(
                    pose(valley.seed, &first.herds, a, t),
                    pose(valley.seed, &again.herds, b, t),
                );
            }
        }
    }
}

/// The plugin's systems with the moving between lands, without a window.
fn app(timeline: Timeline) -> App {
    let mut app = App::new();
    app.insert_resource(timeline)
        .init_resource::<Selection>()
        .init_resource::<Capture>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<Coat>>()
        .init_resource::<Assets<ShaderBuffer>>()
        .add_plugins(MovingPlugin);
    register(&mut app);
    app.update();
    app.update();
    app
}

fn places(app: &mut App) -> Vec<(u64, Species, Transform, bool)> {
    let mut query = app
        .world_mut()
        .query::<(&Creature, &Transform, &Visibility)>();
    let mut all: Vec<_> = query
        .iter(app.world())
        .map(|(c, t, v)| (c.animal.id, c.animal.species, *t, *v != Visibility::Hidden))
        .collect();
    all.sort_by_key(|a| a.0);
    all
}

fn drawn(app: &mut App, species: Species) -> usize {
    places(app).iter().filter(|a| a.1 == species && a.3).count()
}

fn flow(app: &mut App, seconds: f64) {
    let mut timeline = app.world_mut().resource_mut::<Timeline>();
    timeline.set_speed(1);
    timeline.flow(seconds);
}

#[test]
fn they_stand_still_when_time_does() {
    let mut app = app(Timeline::of(world_in(Homeland::Valley, 7, NOON)));
    let before = places(&mut app);
    assert!(before.iter().filter(|a| a.3).count() > 50);
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(places(&mut app), before);
    flow(&mut app, 30.0);
    app.update();
    assert_ne!(places(&mut app), before);
}

#[test]
fn a_change_of_land_changes_the_animals() {
    let realm = realm_in(Homeland::Valley, 7, NOON);
    let mut app = app(Timeline::of_realm(realm));
    assert!(drawn(&mut app, Species::Sheep) > 20);
    assert_eq!(drawn(&mut app, Species::Reindeer), 0);
    assert!(
        app.world_mut()
            .resource_mut::<Timeline>()
            .show(Homeland::Snow)
    );
    for _ in 0..40 {
        app.update();
    }
    assert_eq!(drawn(&mut app, Species::Sheep), 0);
    let wanted = wanted(
        app.world().resource::<Timeline>().world(),
        Species::Reindeer,
    );
    assert!(wanted > 0);
    assert_eq!(drawn(&mut app, Species::Reindeer), wanted);
}

#[test]
fn two_hundred_cost_under_a_millisecond() {
    let mut app = app(Timeline::of(world_in(Homeland::Valley, 7, NOON)));
    let creatures: Vec<Creature> = {
        let mut query = app.world_mut().query::<&Creature>();
        query.iter(app.world()).copied().collect()
    };
    let have = creatures.len();
    assert!(have > 0 && have <= 200, "{have}");
    let spawn =
        move |mut commands: Commands, timeline: Res<Timeline>, menagerie: Res<Menagerie>| {
            for creature in creatures.iter().cycle().take(200 - have) {
                spawn(&mut commands, &menagerie, &timeline, *creature);
            }
        };
    app.world_mut().run_system_once(spawn).unwrap();
    let mut best = Duration::MAX;
    for _ in 0..40 {
        // Time goes on, so that every row is new.
        flow(&mut app, 0.1);
        let started = Instant::now();
        app.world_mut().run_system_once(step).unwrap();
        best = best.min(started.elapsed());
    }
    let shown = places(&mut app).iter().filter(|a| a.3).count();
    assert!(shown > 150, "{shown}");
    println!("200 animals, {shown} shown: {best:?} a frame");
    assert!(best < Duration::from_millis(1), "{best:?}");
}

#[test]
fn low_quality_draws_fewer() {
    assert!(share(Quality::Low) < share(Quality::Medium));
    assert!(share(Quality::Medium) < share(Quality::High));
}
