use std::time::Duration;

use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input::mouse::MouseButtonInput;
use bevy::input::{ButtonState, InputPlugin};
use bevy::time::TimeUpdateStrategy;

use super::*;

/// A game on a valley, sixty frames a second, drawn by nobody.
fn game(set: impl FnOnce(&mut App)) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, InputPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            16,
        )))
        .init_resource::<PointerOnUi>()
        .init_resource::<Settings>()
        .init_resource::<Capture>()
        .init_resource::<Setting>()
        .insert_resource(Rig::at(View::VILLAGE));
    crate::bridge::install(&mut app, kepler_sim::Sim::new(7), 0);
    set(&mut app);
    app.configure_sets(Update, (Phase::Input, Phase::Time, Phase::Show).chain())
        .add_plugins(CameraPlugin);
    app.update();
    app
}

fn rig(app: &App) -> &Rig {
    app.world().resource::<Rig>()
}

fn eye(app: &mut App) -> Vec3 {
    let world = app.world_mut();
    let mut camera = world.query_filtered::<&Transform, With<MainCamera>>();
    camera.single(world).unwrap().translation
}

fn press(app: &mut App, key: KeyCode) {
    app.world_mut().write_message(KeyboardInput {
        key_code: key,
        logical_key: Key::Unidentified(NativeKey::Unidentified),
        state: ButtonState::Pressed,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
}

fn click(app: &mut App) {
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Left,
        state: ButtonState::Pressed,
        window: Entity::PLACEHOLDER,
    });
}

/// Metres the eye goes from frame to frame over so many frames.
fn steps(app: &mut App, frames: usize) -> Vec<f32> {
    let mut last = eye(app);
    (0..frames)
        .map(|_| {
            app.update();
            let now = eye(app);
            now.distance(std::mem::replace(&mut last, now))
        })
        .collect()
}

#[test]
fn the_flight_begins_far_out_and_lands_softly_at_the_home_view() {
    let mut app = game(|_| {});
    let home = rig(&app).home;
    assert!(rig(&app).is_flying());
    assert!(rig(&app).shown.distance > 3.0 * home.distance);
    let steps = steps(&mut app, ((WORLD_S + BREATH_S) / 0.016) as usize + 2);
    assert!(!rig(&app).is_flying());
    assert_eq!(rig(&app).goal, home);
    assert!(eye(&mut app).distance(home.eye()) < 25.0);
    assert!((rig(&app).shown.distance - home.distance).abs() < 0.1);
    let jerk = steps.windows(2).map(|s| (s[1] - s[0]).abs());
    assert!(jerk.fold(0.0, f32::max) < 0.4, "no jump on the way");
    assert!(steps[steps.len() - 3] < 0.05, "a soft landing");
}

#[test]
fn whatever_the_player_does_ends_the_flight_without_a_jump() {
    // Turning takes over where the view is.
    let mut app = game(|_| {});
    let before = steps(&mut app, 90);
    let there = rig(&app).shown;
    press(&mut app, Act::TurnLeft.usual());
    let after = steps(&mut app, 60);
    assert!(!rig(&app).is_flying());
    let (last, first) = (before[89], after[0]);
    assert!((last - first).abs() < 0.6, "{last} then {first}");
    assert!(
        rig(&app).goal.distance > 0.7 * there.distance,
        "stays there"
    );

    // Any other key and any click leave it to come home gently.
    let digit: fn(&mut App) = |app| press(app, KeyCode::Digit2);
    for does in [digit, click] {
        let mut app = game(|_| {});
        let before = steps(&mut app, 90);
        does(&mut app);
        let after = steps(&mut app, 200);
        assert!(!rig(&app).is_flying());
        assert!((before[89] - after[0]).abs() < 0.6);
        let (home, shown) = (rig(&app).home, rig(&app).shown);
        assert!((shown.distance - home.distance).abs() < 1.0);
    }
}

/// The button goes down a frame before the mouse moves, as in every hand.
#[test]
fn dragging_in_flight_or_on_a_glide_never_hurls_the_view() {
    let hold = |app: &mut App| {
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Right,
            state: ButtonState::Pressed,
            window: Entity::PLACEHOLDER,
        });
    };
    let pull = |app: &mut App| {
        app.world_mut()
            .write_message(bevy::input::mouse::MouseMotion {
                delta: Vec2::new(4.0, 0.0),
            });
    };
    let mut app = game(|_| {});
    let before = steps(&mut app, 90);
    let there = rig(&app).shown.distance;
    hold(&mut app);
    app.update();
    pull(&mut app);
    let fastest = steps(&mut app, 60).into_iter().fold(0.0, f32::max);
    assert!(fastest < before[89] + 3.0, "{fastest} after {}", before[89]);
    assert!(rig(&app).goal.distance > 0.6 * there, "stays there");

    // Home from far out, and a nudge of the mouse on the way.
    app.world_mut().resource_mut::<Rig>().be_at(View::VALLEY);
    app.update();
    press(&mut app, Act::Village.usual());
    let before = steps(&mut app, 12)[11];
    pull(&mut app);
    let after = steps(&mut app, 1)[0];
    let on = steps(&mut app, 30).into_iter().fold(after, f32::max);
    assert!(on < before * 1.5 + 60.0, "{before} then {on}");
}

#[test]
fn there_is_no_flight_when_calm_unattended_or_told_where_to_look() {
    let still = |app: App| {
        let rig = rig(&app);
        assert!(!rig.is_flying());
        assert_eq!((rig.shown, rig.goal), (rig.home, rig.home));
    };
    still(game(|app| {
        app.world_mut().resource_mut::<Settings>().calm = true;
    }));
    still(game(|app| {
        app.world_mut().resource_mut::<Capture>().frames = Some(9);
    }));
    still(game(|app| {
        app.insert_resource(Screen::Title);
    }));
    still(game(|app| {
        app.insert_resource(Rig::at(View {
            distance: 60.0,
            ..View::VILLAGE
        }));
    }));
}

#[test]
fn another_land_is_reached_by_a_shorter_flight() {
    use kepler_sim::{Homeland, Realm, Roads, Tradition};
    let mut app = game(|app| {
        let realm = Realm::found(3, Tradition::Living, Roads::Open);
        crate::bridge::install_realm(app, realm, Homeland::Valley, 0);
    });
    steps(&mut app, 400);
    let valley = rig(&app).home;
    let mut timeline = app.world_mut().resource_mut::<Timeline>();
    assert!(timeline.show(Homeland::Woods));
    app.world_mut().run_schedule(Leave);
    assert_eq!(rig(&app).flight.map(|f| f.seconds), Some(LAND_S));
    assert_ne!(rig(&app).home, valley, "an outlook of its own");
}

#[test]
fn zooming_keeps_what_the_pointer_is_on() {
    let under = Vec3::new(40.0, 0.0, -30.0);
    let mut view = View::VILLAGE;
    // Where the point is seen, as a share of the distance.
    let seen = |v: &View| (under - v.focus) / v.distance;
    let before = seen(&view);
    zoom(&mut view, 0.5, Some(under));
    assert!((seen(&view) - before).length() < 1e-4);
    assert!(view.pitch < View::VILLAGE.pitch, "lower as it comes near");
    zoom(&mut view, 2.0, Some(under));
    assert!(view.focus.length() < 1e-3, "and back again");
    assert!((view.pitch - View::VILLAGE.pitch).abs() < 1e-4);
    // Something on the horizon does not carry the view off.
    zoom(&mut view, 0.5, Some(Vec3::X * 9_000.0));
    assert!(view.focus.length() < View::VILLAGE.distance);
}

#[test]
fn the_view_goes_over_roofs_and_ground_without_a_step() {
    let valley = Valley::generate(7);
    let top = space::ground(&valley, valley.homes[0]);
    let roofs = vec![(top, 5.0, top.y + ROOF_M)];
    let at = |x: f32| lowest(&valley, &roofs, top + Vec3::X * x);
    assert!(at(0.0) >= top.y + ROOF_M);
    let level = space::height(&valley, top + Vec3::X * 20.0) + CLEARANCE;
    assert!((at(20.0) - level).abs() < 1e-3);
    for k in -200..200 {
        assert!((at(k as f32 * 0.1) - at(k as f32 * 0.1 + 0.1)).abs() < 0.45);
    }
}

#[test]
fn only_close_by_does_the_lens_blur_anything_and_never_much() {
    assert!(focused(25.0).is_none() && focused(300.0).is_none());
    for away in [2.0, 6.0, 12.0, 19.0] {
        let lens = focused(away).expect("close by it blurs");
        assert_eq!(lens.focal_distance, away);
        assert!(lens.max_circle_of_confusion_diameter <= 8.0);
        // The hills behind somebody at a dozen metres stay hills.
        let focal = 0.5 * lens.sensor_height / (0.5 * LENS).tan();
        let circle = focal * focal / (lens.aperture_f_stops * (away - focal));
        let pixels = circle / lens.sensor_height * 1_080.0;
        assert!(away < 12.0 || pixels < 2.5, "{away}: {pixels}");
    }
}
