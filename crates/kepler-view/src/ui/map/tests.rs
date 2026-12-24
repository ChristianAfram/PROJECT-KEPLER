use std::collections::HashSet;

use kepler_sim::clock::{DAY, HOUR, YEAR};
use kepler_sim::{Realm, Roads, Tradition};

use super::*;

fn app() -> App {
    let realm = Realm::found(8, Tradition::Living, Roads::Open);
    let mut timeline = Timeline::of_realm(realm);
    timeline.set_speed(0);
    let mut app = App::new();
    app.insert_resource(timeline)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<PointerOnUi>()
        .init_resource::<Assets<Image>>()
        .add_plugins(MapPlugin);
    app.update();
    app
}

fn press(app: &mut App, key: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(key);
    app.update();
    let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    input.release(key);
    input.clear();
}

fn marks(app: &mut App) -> Vec<u32> {
    let world = app.world_mut();
    let mut all: Vec<_> = world.query::<&MapMark>().iter(world).map(|m| m.0).collect();
    all.sort_unstable();
    all
}

fn under_way(app: &App) -> Vec<Journey> {
    let timeline = app.world().resource::<Timeline>();
    timeline
        .realm()
        .expect("four lands")
        .road()
        .under_way
        .clone()
}

#[test]
fn road_map_marks_are_the_journeys_one_to_one_at_their_share_of_the_way() {
    let mut app = app();
    press(&mut app, KeyCode::KeyM);
    let (mut seen, mut families) = (0, 0);
    for day in 1..5 * YEAR / DAY {
        let mut timeline = app.world_mut().resource_mut::<Timeline>();
        let ahead = day * DAY + 7 * HOUR - timeline.world().tick;
        timeline.skip(ahead);
        app.update();
        app.update();
        let journeys = under_way(&app);
        let mut ids: Vec<_> = journeys.iter().map(|j| j.id).collect();
        ids.sort_unstable();
        assert_eq!(marks(&mut app), ids, "day {day}");
        seen += ids.len();
        families += journeys.iter().filter(|j| j.family().is_some()).count();
        let timeline = app.world().resource::<Timeline>();
        for j in &journeys {
            let share = share(j, timeline.now());
            assert!((0.0..1.0).contains(&share), "{share}");
            let gone = (timeline.world().tick - j.set_out) as f32;
            assert!((share - gone / (j.arrives - j.set_out) as f32).abs() < 1e-5);
        }
    }
    assert!(seen > 100 && families > 10, "{seen} {families}");
}

#[test]
fn road_map_a_mark_goes_from_its_land_to_the_other() {
    for from in Homeland::ALL {
        for to in Homeland::ALL.into_iter().filter(|l| *l != from) {
            let ends = |t| along(from, to, t).0;
            assert!(ends(0.0).distance(PLACES[from as usize]) < 0.1);
            assert!(ends(1.0).distance(PLACES[to as usize]) < 0.1);
            // The other way runs on the same line.
            assert!(ends(0.3).distance(along(to, from, 0.7).0) < 0.1);
            for t in 0..=20 {
                let p = ends(t as f32 / 20.0);
                assert!(p.x > 30.0 && p.x < LIST_X && p.y > 30.0 && p.y < PAGE.y - 30.0);
            }
        }
    }
}

#[test]
fn road_map_every_journey_is_said_in_words() {
    let mut app = app();
    press(&mut app, KeyCode::KeyM);
    let mut kinds = HashSet::new();
    for day in 1..6 * YEAR / DAY {
        let mut timeline = app.world_mut().resource_mut::<Timeline>();
        let ahead = day * DAY - timeline.world().tick;
        timeline.skip(ahead);
        let tick = app.world().resource::<Timeline>().world().tick;
        for j in under_way(&app) {
            let line = words(&j, tick);
            assert!(
                line.contains(place(j.from)) && line.contains(place(j.to)),
                "{line}"
            );
            assert!(line.ends_with("to go"), "{line}");
            if let Some(f) = j.family() {
                assert!(line.contains(&f.surname), "{line}");
                assert!(line.contains(&j.people().len().to_string()), "{line}");
            }
            kinds.insert(std::mem::discriminant(&j.load));
        }
    }
    assert!(kinds.len() >= 3);
}

#[test]
fn road_map_escape_closes_the_map_and_nothing_else_hears_it() {
    let mut app = app();
    press(&mut app, KeyCode::KeyM);
    assert!(app.world().resource::<Map>().open);
    assert!(
        app.world().resource::<PointerOnUi>().0,
        "clicks fall through"
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.update();
    let input = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(!input.just_pressed(KeyCode::Escape));
    assert!(!app.world().resource::<Map>().open);
    app.update();
    let world = app.world_mut();
    assert_eq!(world.query::<&MapRoot>().iter(world).count(), 0);
}

#[test]
fn road_map_a_land_can_be_chosen_by_keys_and_the_world_is_left_alone() {
    let mut app = app();
    let hash = |app: &App| {
        let timeline = app.world().resource::<Timeline>();
        timeline.realm().expect("four lands").hash()
    };
    let before = hash(&app);
    press(&mut app, KeyCode::KeyM);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.world().resource::<Map>().focus, Some(1));
    press(&mut app, KeyCode::Enter);
    assert!(!app.world().resource::<Map>().open);
    app.update();
    assert_eq!(hash(&app), before);
    let world = app.world_mut();
    assert_eq!(world.query::<&MapRoot>().iter(world).count(), 0);
}

/// The page fits the window and looks the same however large the interface is.
#[test]
fn road_map_is_the_same_at_every_size_of_the_interface() {
    let laid_out = |scale: f32| {
        let mut app = app();
        app.insert_resource(UiScale(scale));
        app.world_mut().spawn(Window {
            resolution: (1920, 1080).into(),
            ..default()
        });
        app.update();
        press(&mut app, KeyCode::KeyM);
        app.update();
        let world = app.world_mut();
        let mut sizes: Vec<f32> = Vec::new();
        for (node, font) in world.query::<(&Node, Option<&TextFont>)>().iter(world) {
            for side in [node.left, node.top, node.width, node.height] {
                if let Val::Px(side) = side {
                    sizes.push(side * scale);
                }
            }
            if let Some(TextFont {
                font_size: FontSize::Px(size),
                ..
            }) = font
            {
                sizes.push(size * scale);
            }
        }
        sizes
    };
    let usual = laid_out(1.0);
    let widest = usual.iter().copied().fold(0.0, f32::max);
    assert!((widest - 1920.0).abs() < 3.0, "{widest}");
    for scale in [0.8, 1.2, 1.6] {
        let sizes = laid_out(scale);
        assert_eq!(sizes.len(), usual.len());
        for (size, usual) in sizes.into_iter().zip(&usual) {
            assert!((size - usual).abs() < 3.5, "{scale}: {size}, not {usual}");
        }
    }
}

/// The system says again and again that a held key goes down.
#[test]
fn road_map_a_held_escape_is_one_press() {
    let mut app = app();
    press(&mut app, KeyCode::KeyM);
    for _ in 0..5 {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.clear();
        input.press(KeyCode::Escape);
        app.update();
        let input = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(!input.just_pressed(KeyCode::Escape));
    }
    assert!(!app.world().resource::<Map>().open);
}
