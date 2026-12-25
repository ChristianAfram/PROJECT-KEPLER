use std::collections::{BTreeMap, BTreeSet};

use bevy::asset::AssetPlugin;
use bevy::render::storage::ShaderBuffer;
use kepler_sim::clock::{DAY, HOUR, YEAR};
use kepler_sim::events::EventKind;
use kepler_sim::{Realm, Roads, Tradition};

use super::*;
use crate::camera::View;
use crate::crowd::{CrowdPlugin, PersonMark};
use crate::figures::Skin;
use crate::road::RoadPlugin;

fn app(seed: u64, land: Homeland) -> App {
    let realm = Realm::found(seed, Tradition::Living, Roads::Open);
    let mut timeline = Timeline::of_realm(realm);
    timeline.show(land);
    timeline.set_speed(0);
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        CrowdPlugin,
        RoadPlugin,
    ))
    .init_asset::<Mesh>()
    .init_asset::<Skin>()
    .init_asset::<ShaderBuffer>()
    .add_systems(PreStartup, crowd::bare_figures)
    .insert_resource(timeline)
    .insert_resource(Rig::at(View::VILLAGE));
    app.update();
    app
}

fn to_tick(app: &mut App, tick: i64) {
    let mut timeline = app.world_mut().resource_mut::<Timeline>();
    let ahead = tick - timeline.world().tick;
    timeline.skip(ahead);
    app.update();
}

fn drawn(app: &mut App) -> Vec<(u32, Who, Vec3)> {
    let world = app.world_mut();
    let mut all = world.query::<(&OnRoad, &Transform)>();
    let mut all: Vec<_> = all
        .iter(world)
        .map(|(o, t)| (o.journey, o.who, t.translation))
        .collect();
    all.sort_by_key(|a| (a.0, a.1));
    all
}

/// What should be on the tracks, worked out from the sim alone.
fn wanted(timeline: &Timeline) -> BTreeMap<u32, BTreeSet<Who>> {
    let land = timeline.shown();
    let now = timeline.world().tick;
    let under_way = &timeline.realm().expect("four lands").road().under_way;
    under_way
        .iter()
        .filter(|j| {
            let minutes = if j.from == land {
                now - j.set_out
            } else if j.to == land {
                j.arrives - now
            } else {
                return false;
            };
            minutes as f64 * PACE_M <= f64::from(WALK_M)
        })
        .map(|j| {
            let who = match j.family() {
                Some(f) => f.people.iter().map(|t| Who::Kin(t.who)).collect(),
                None => (0..drivers(j.food) as u8).map(Who::Driver).collect(),
            };
            (j.id, who)
        })
        .collect()
}

/// Five years, looked at twice a day. Returns how many families and caravans
/// were seen on the tracks.
fn five_years(seed: u64, land: Homeland) -> (usize, usize) {
    let mut app = app(seed, land);
    let (mut families, mut caravans) = (BTreeSet::new(), BTreeSet::new());
    for day in 0..5 * YEAR / DAY {
        for hour in [0, 10] {
            to_tick(&mut app, day * DAY + hour * HOUR);
            let on = drawn(&mut app);
            let mut got: BTreeMap<u32, BTreeSet<Who>> = BTreeMap::new();
            for (journey, who, _) in &on {
                assert!(got.entry(*journey).or_default().insert(*who), "twice");
            }
            let timeline = app.world().resource::<Timeline>();
            assert_eq!(got, wanted(timeline), "{seed} {land}, day {day}, {hour} h");
            let under_way = &timeline.realm().expect("four lands").road().under_way;
            for journey in under_way.iter().filter(|j| got.contains_key(&j.id)) {
                match journey.family() {
                    Some(f) => {
                        assert_eq!(got[&journey.id].len(), f.people.len());
                        families.insert(journey.id);
                    }
                    None => {
                        assert!((3..=6).contains(&got[&journey.id].len()));
                        caravans.insert(journey.id);
                    }
                }
            }
            nobody_twice(&mut app, &on, hour == 0);
        }
    }
    (families.len(), caravans.len())
}

/// Nobody is both in the village and on a track, and whoever has just arrived
/// sets off home from the square, where the track ends.
fn nobody_twice(app: &mut App, on: &[(u32, Who, Vec3)], midnight: bool) {
    let world = app.world_mut();
    let mut marks = world.query::<(&PersonMark, &Transform)>();
    let crowd: Vec<_> = marks
        .iter(world)
        .map(|(m, t)| (m.0, t.translation))
        .collect();
    let timeline = world.resource::<Timeline>();
    let shown = timeline.world();
    for (id, at) in &crowd {
        let who = Who::Kin(timeline.identity(*id));
        assert!(!on.iter().any(|o| o.1 == who), "{id} is drawn twice");
        let arrived = shown
            .events
            .get(shown.person(*id).origin)
            .is_some_and(|e| matches!(e.kind, EventKind::Settled { .. }) && e.tick == shown.tick);
        if midnight && arrived {
            assert!(at.xz().length() < 1.0, "{id} comes from {at}");
        }
    }
}

#[test]
fn road_every_day_of_five_years_shows_exactly_the_journeys_near_the_valley() {
    let (families, caravans) = five_years(7, Homeland::Valley);
    assert!(caravans >= 4, "{families} {caravans}");
}

#[test]
fn road_every_day_of_five_years_shows_exactly_the_families_near_the_fells() {
    // Families seldom move in the first years, so it takes two worlds to see enough.
    let (a, b) = (
        five_years(8, Homeland::Snow),
        five_years(29, Homeland::Snow),
    );
    let (families, caravans) = (a.0 + b.0, a.1 + b.1);
    assert!(caravans > 5 && families >= 8, "{families} {caravans}");
}

/// The first days on which a family and a caravan are on the valley's tracks.
fn busy(app: &mut App, family: bool, out: bool) -> u32 {
    for day in 1..20 * YEAR / DAY {
        to_tick(app, day * DAY + 4 * HOUR);
        let timeline = app.world().resource::<Timeline>();
        let land = timeline.shown();
        let under_way = &timeline.realm().expect("four lands").road().under_way;
        let found = under_way.iter().find(|j| {
            j.family().is_some() == family
                && if out {
                    j.from == land && timeline.world().tick - j.set_out < DAY
                } else {
                    j.to == land && j.arrives - timeline.world().tick < DAY - 3 * HOUR
                }
        });
        if let Some(journey) = found {
            return journey.id;
        }
    }
    panic!("no such journey");
}

#[test]
fn road_travellers_only_ever_go_on_and_keep_apart() {
    for (family, out) in [(true, true), (false, true), (true, false), (false, false)] {
        let mut app = app(8, Homeland::Snow);
        let id = busy(&mut app, family, out);
        let tracks = track::tracks(app.world().resource::<Timeline>().valley());
        let mut before: BTreeMap<Who, f32> = BTreeMap::new();
        let mut steps = 0;
        for _ in 0..300 {
            let tick = app.world().resource::<Timeline>().world().tick;
            to_tick(&mut app, tick + 7);
            let timeline = app.world().resource::<Timeline>();
            let under_way = &timeline.realm().expect("four lands").road().under_way;
            let Some(this) = afoot(under_way, &tracks, timeline.shown(), timeline.now())
                .find(|a| a.journey.id == id)
            else {
                break;
            };
            let track = &tracks[this.track];
            let out = this.out;
            let on = drawn(&mut app);
            let mut places = Vec::new();
            for (_, who, at) in on.iter().filter(|o| o.0 == id) {
                if *at == Vec3::ZERO {
                    continue; // Only just come into sight.
                }
                let timeline = app.world().resource::<Timeline>();
                let p = Vec2::from(space::to_valley(timeline.valley(), *at));
                // How far along the track, by the nearest piece of it.
                let s = (0..(track.length() / 0.25) as usize)
                    .map(|i| i as f32 * 0.25)
                    .min_by(|a, b| {
                        track
                            .at(*a)
                            .0
                            .distance(p)
                            .total_cmp(&track.at(*b).0.distance(p))
                    })
                    .expect("points");
                assert!(track.at(s).0.distance(p) < 2.0, "off the track");
                let ground = space::ground(valley_of(&app), p.to_array());
                assert!((at.y - ground.y).abs() < 0.1, "floating");
                if let Some(last) = before.insert(*who, s) {
                    let gone = if out { s - last } else { last - s };
                    assert!(gone > 0.0, "{who:?} went back {gone}");
                    steps += 1;
                }
                places.push(p);
            }
            for (i, a) in places.iter().enumerate() {
                for b in &places[i + 1..] {
                    assert!(a.distance(*b) > 0.35, "two in one place");
                }
            }
        }
        assert!(steps > 100, "{family} {out}: {steps}");
    }
}

fn valley_of(app: &App) -> &kepler_sim::valley::Valley {
    app.world().resource::<Timeline>().valley()
}

#[test]
fn road_leaves_nothing_behind_after_a_change_of_land_and_changes_nothing() {
    let mut app = app(7, Homeland::Valley);
    busy(&mut app, false, true);
    app.update();
    assert!(!drawn(&mut app).is_empty());
    let hash = |app: &App| {
        let timeline = app.world().resource::<Timeline>();
        timeline.realm().expect("four lands").hash()
    };
    let before = hash(&app);
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(hash(&app), before);

    let count = |app: &mut App| {
        let world = app.world_mut();
        let carts = world.query::<&Cart>().iter(world).count();
        let wheels = world.query::<&WheelPart>().iter(world).count();
        (carts, wheels)
    };
    assert!(count(&mut app).0 > 0);
    for land in [Homeland::Desert, Homeland::Woods, Homeland::Valley] {
        app.world_mut().resource_mut::<Timeline>().show(land);
        app.update();
        app.update();
        let timeline = app.world().resource::<Timeline>();
        let want = wanted(timeline);
        let visit = OfLand::of(timeline);
        let on = drawn(&mut app);
        let ids: BTreeSet<_> = on.iter().map(|o| o.0).collect();
        assert_eq!(ids, want.keys().copied().collect(), "{land}");
        let drivers = on.iter().filter(|o| matches!(o.1, Who::Driver(_))).count();
        assert_eq!(count(&mut app), (drivers, drivers), "{land}");
        let world = app.world_mut();
        let mut all = world.query_filtered::<&OfLand, With<OnRoad>>();
        assert!(all.iter(world).all(|of| *of == visit));
    }
    assert_eq!(hash(&app), before);
}

#[test]
fn road_a_cart_is_as_full_as_the_load_and_empty_going_home() {
    assert_eq!(drivers(0), 3);
    assert_eq!(drivers(2_000_000), 6);
    assert_eq!(filled(0, 0), 0);
    assert_eq!(filled(2_000_000, 0), 4);
    assert_eq!(filled(2_000_000, 4), 4);
    assert_eq!(filled(2_000_000, 5), 0);
    assert_eq!(filled(1_000, 0), 1, "a little shows");
}

#[test]
fn road_a_click_shows_the_person_or_why_they_set_out() {
    let mut app = app(7, Homeland::Valley);
    let id = busy(&mut app, true, true);
    let timeline = app.world().resource::<Timeline>();
    let under_way = &timeline.realm().expect("four lands").road().under_way;
    let journey = under_way.iter().find(|j| j.id == id).expect("on the road");
    let first = &journey.people()[0];
    assert_eq!(
        meaning(journey, Who::Kin(first.who), journey.from),
        Meaning::Select(Selection::Person(first.person.id))
    );
    assert_eq!(
        meaning(journey, Who::Kin(first.who), journey.to),
        Meaning::Visit(journey.from, journey.event)
    );
    assert_eq!(
        meaning(journey, Who::Driver(0), journey.from),
        Meaning::Select(Selection::Event(journey.event))
    );
}
