//! From the planet into a village and back without a window: the one asked for is
//! opened, both cameras see through one eye, it is the same village on coming back, and
//! nothing of it is left standing in the end.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use kepler_sim::continent::Continent;
use kepler_sim::planet::Planet;
use kepler_sim::settlements::Life;

use super::*;
use crate::bridge::Timeline;
use crate::bridge::worlds::Worlds;
use crate::globe::Hour;
use crate::globe::camera::FARTHEST_KM;
use crate::globe::many::{kept, let_go};
use crate::globe::places::Places;
use crate::moving::{ArriveSet, MovingPlugin, OfLand, on_arrival};

fn terrain() -> Arc<Terrain> {
    static MADE: OnceLock<Arc<Terrain>> = OnceLock::new();
    MADE.get_or_init(|| Arc::new(Terrain::new(Arc::new(Planet::new(7)))))
        .clone()
}

fn dale() -> Arc<Dale> {
    let terrain = terrain();
    let site = terrain.planet.first_sites().expect("room")[2].id;
    terrain.dale(terrain.planet.site(site).expect("it is there"))
}

#[test]
fn world_both_cameras_look_through_one_eye() {
    let dale = dale();
    let ground = |d: DVec3| dale.height(dale.local(d)) / 1_000.0;
    let (east, north) = dale.compass();
    for (height, heading, tilt) in [(1.2, 0.0, 1.1), (1.4, 2.5, 0.3), (1.0, -1.9, 1.2)] {
        for (x, y) in [(0.0, 0.0), (0.9, -1.3), (-2.0, 0.4)] {
            let target = dale.middle() * RADIUS_KM + east * x + north * y;
            let mut seen = GlobeView::over(target, height);
            (seen.heading, seen.tilt) = (heading, tilt);
            let pose = seen.pose(ground);
            let at = to_village(&dale, &pose);
            let back = to_planet(&dale, &at);
            assert!(back.eye.distance(pose.eye) < 1e-3, "a metre");
            assert!(back.forward.distance(pose.forward) < 1e-5);
            assert!(back.up.distance(pose.up) < 1e-5);

            // What the village's own camera makes of the view is that eye again.
            let view = village_view(&dale, &pose, seen.target);
            let p = DVec2::new(f64::from(view.focus.x), -f64::from(view.focus.z)) / 1_000.0;
            let raised = Vec3::Y * dale_height(&dale, p);
            let eye = view.eye() + raised;
            assert!(
                eye.distance(at.translation) < 1.0,
                "{eye} {}",
                at.translation
            );
            let again = globe_view(&dale, &view);
            assert!(again.target.distance(seen.target) * RADIUS_KM < 1e-3);
            assert!((again.height_km / height - 1.0).abs() < 1e-4, "{again:?}");
            assert!((again.tilt - tilt).abs() < 1e-4);
            let turned = (again.heading - heading).sin().abs();
            assert!(turned < 1e-3, "{turned}");
        }
    }
}

/// Metres over the square in the village's own frame.
fn dale_height(dale: &Dale, p: DVec2) -> f32 {
    let [_, up, _] = axes(dale);
    let at = dale.place(p) * (RADIUS_KM + dale.height(p) / 1_000.0);
    ((at - up * (RADIUS_KM + dale.base / 1_000.0)).dot(up) * 1_000.0) as f32
}

#[test]
fn world_one_picture_gives_way_to_the_other_and_never_at_once() {
    assert_eq!(planet_share(BLEND_KM.1), 1.0);
    assert_eq!(planet_share(BLEND_KM.0), 0.0);
    let mut last = 1.0;
    for k in 0..200 {
        let share = planet_share(2.0 * 0.985_f64.powi(k));
        assert!(share <= last && last - share < 0.02);
        last = share;
    }
    assert!(HANDS_KM.0 < HANDS_KM.1 && HANDS_KM.1 < BLEND_KM.1 && BLEND_KM.1 < WAITS_KM);
}

fn takes(many: Option<ResMut<Many>>) {
    if let Some(mut many) = many {
        many.take();
    }
}

fn house(timeline: Res<Timeline>, mut commands: Commands) {
    commands.spawn(OfLand::of(&timeline));
}

/// How often the things that move in a village were put in their places.
#[derive(Resource, Default)]
struct Moved(u32);

/// The game without its pictures, high above the planet of seed 7.
fn app() -> App {
    app_of(Many::start(7, 0))
}

fn app_of(mut many: Many) -> App {
    let mut app = App::new();
    let sim = kepler_sim::Sim::new(3);
    many.wait();
    let terrain = terrain();
    assert_eq!(many.snapshot.seed, 7);
    app.add_plugins(MinimalPlugins)
        .insert_resource(Timeline::of(sim))
        .insert_resource(many)
        .insert_resource(Rig::at(View::VILLAGE))
        .insert_resource(Screen::Planet)
        .insert_resource(Hour(None))
        .init_resource::<Settled>()
        .insert_resource(Orbit::at(GlobeView::over(DVec3::X, FARTHEST_KM)))
        .insert_resource(Atlas {
            terrain,
            places: Places::default(),
            meridian: 0.0,
        })
        .add_plugins((MovingPlugin, DownPlugin));
    on_arrival(&mut app, house.in_set(ArriveSet::Build));
    app.init_resource::<Moved>()
        .add_systems(
            Update,
            (|mut moved: ResMut<Moved>| moved.0 += 1).in_set(Phase::Show),
        )
        .add_systems(Update, takes.before(approach))
        .add_systems(Update, crate::globe::fly.in_set(Globe::Picture))
        .add_systems(Update, crate::camera::place.in_set(Phase::Show));
    app.world_mut()
        .spawn((MainCamera, Camera::default(), Transform::default()));
    app.world_mut().spawn((
        GlobeCamera,
        Camera::default(),
        Transform::default(),
        Projection::default(),
    ));
    app
}

fn until(app: &mut App, what: &str, done: impl Fn(&mut World) -> bool) {
    let since = Instant::now();
    while !done(app.world_mut()) {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
        assert!(since.elapsed().as_secs() < 300, "never {what}");
    }
}

fn standing(world: &mut World) -> usize {
    let mut all = world.query_filtered::<(), With<OfLand>>();
    all.iter(world).count()
}

fn is_down(world: &mut World) -> bool {
    world.resource::<Down>().is_here()
}

/// Every person of the shown village with name and home, as a number.
fn people(app: &App) -> Vec<kepler_sim::ids::PersonId> {
    let world = app.world().resource::<Timeline>().world();
    world.people.iter().map(|p| p.id).collect()
}

fn head_for(app: &mut App, village: usize, height: f64) {
    let at = app.world().resource::<Many>().snapshot.villages[village].at;
    let mut orbit = app.world_mut().resource_mut::<Orbit>();
    (orbit.goal, orbit.soft) = (GlobeView::over(at, height), true);
}

fn rise(app: &mut App) {
    let mut rig = app.world_mut().resource_mut::<Rig>();
    let [mut view, _] = rig.views();
    (view.distance, view.pitch) = (3_000.0, 0.8);
    rig.head_for(view);
    until(app, "up", |w| !is_down(w));
}

#[test]
fn world_down_into_the_village_clicked_and_up_again() {
    let mut app = app();
    until(&mut app, "begun", |w| standing(w) == 1);
    head_for(&mut app, 2, NEAREST_KM);
    until(&mut app, "down", is_down);
    let site = app.world().resource::<Many>().snapshot.villages[2].at;
    {
        let world = app.world();
        let (timeline, down) = (world.resource::<Timeline>(), world.resource::<Down>());
        assert_eq!((timeline.village(), down.village()), (Some(2), Some(2)));
        let dale = down.dale.as_ref().expect("its ground");
        assert!(dale.middle().distance(site) < 1e-9);
        assert_eq!(*world.resource::<Screen>(), Screen::Playing);
        assert_eq!(timeline.valley().homeland, timeline.world().homeland);
    }
    assert_eq!(standing(app.world_mut()), 1, "only what is of this village");
    let there = people(&app);
    assert!(there.len() > 20);

    // Some hours pass, then up and away within the month.
    app.world_mut().resource_mut::<Timeline>().skip(500);
    let then = app.world().resource::<Timeline>().world().clone();
    rise(&mut app);
    assert_eq!(*app.world().resource::<Screen>(), Screen::Planet);
    head_for(&mut app, 2, 60.0);
    until(&mut app, "cleared", |w| standing(w) == 0);
    assert_eq!(app.world().resource::<Down>().village(), None);
    // And nobody puts figures into a village that is not there.
    let moving = |app: &App| app.world().resource::<Moved>().0;
    let before = moving(&app);
    (0..5).for_each(|_| app.update());
    assert!(before > 0 && moving(&app) == before);

    // Whoever comes back finds the same people at the same minute.
    head_for(&mut app, 2, NEAREST_KM);
    until(&mut app, "down again", is_down);
    assert_eq!(people(&app), there);
    let now = app.world().resource::<Timeline>().world();
    assert_eq!(now.hash(), then.hash());

    // Another one is another one.
    rise(&mut app);
    head_for(&mut app, 1, NEAREST_KM);
    let elsewhere = |w: &mut World| w.resource::<Timeline>().village() == Some(1) && is_down(w);
    until(&mut app, "elsewhere", elsewhere);
    assert_eq!(standing(app.world_mut()), 1);
}

/// Where the hands change, on the way down and up, neither interface is seen.
#[test]
fn world_the_interfaces_change_where_neither_is_seen() {
    for height in [HANDS_KM.0, 1.3, HANDS_KM.1] {
        assert_eq!(solid(height), [0.0, 0.0], "{height} km");
    }
    assert_eq!(solid(2.5), [1.0, 0.0]);
    assert_eq!(solid(0.03), [0.0, 1.0]);
}

/// Another world is opened by somebody who is down in a village: that village is
/// written at its minute with what was done there, and the other world hears nothing.
#[test]
fn world_another_world_opened_from_a_village_closes_that_village() {
    let folder = std::env::temp_dir().join(format!("kepler-down-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let worlds = Worlds::at(folder.clone());
    let mut app = app_of(worlds.found_many(7, "First"));
    let file = |name: &str| {
        let all = Worlds::at(folder.clone()).list();
        let found = all.into_iter().find(|e| e.name == name);
        found.expect("it is on disk").path
    };
    let first = file("First");
    until(&mut app, "begun", |w| standing(w) == 1);
    head_for(&mut app, 2, NEAREST_KM);
    until(&mut app, "down", is_down);
    let mut timeline = app.world_mut().resource_mut::<Timeline>();
    timeline.skip(500);
    timeline.command(kepler_sim::Command::GiftGrain { tons: 5 });
    timeline.skip(300);
    let then = timeline.world().hash();

    let world = app.world_mut();
    let_go(world);
    assert!(!world.contains_resource::<Many>() && !world.contains_resource::<Atlas>());
    assert_eq!(world.resource::<Timeline>().village(), None);
    assert_eq!(world.resource::<Down>().village(), None);
    assert!(!is_down(world));
    let mut second = worlds.found_many(7, "Second");
    second.wait();
    world.insert_resource(second);
    world.insert_resource(Screen::Planet);
    for _ in 0..20 {
        app.update();
    }
    kept::join(Some(&first));
    let life = |name: &str, n: usize| {
        let read = Continent::read(&file(name), 2).expect("a whole file");
        match &read.villages()[n].life {
            Life::Full(sim) => Some(sim.world().hash()),
            Life::Coarse(_) => None,
        }
    };
    assert_eq!(life("First", 2), Some(then), "as it was left");
    let_go(app.world_mut());
    kept::join(Some(&file("Second")));
    assert!((0..4).all(|n| life("Second", n).is_none()));
    let _ = std::fs::remove_dir_all(&folder);
}
