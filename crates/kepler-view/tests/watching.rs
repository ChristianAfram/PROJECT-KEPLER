//! Gate V4: the whole viewer, every plugin of it, watches a valley, and the
//! valley is afterwards the one a headless run gives.

use std::time::Duration;

use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::time::TimeUpdateStrategy;
use bevy::winit::WinitPlugin;
use kepler_sim::clock::{DAY, MONTH};
use kepler_sim::{Command, PersonId, Sim};
use kepler_view::bridge::{Power, Timeline, Trial, WhatIf, install};
use kepler_view::camera::{Rig, View};
use kepler_view::capture::Capture;
use kepler_view::crowd::PersonMark;
use kepler_view::ui::Selection;

/// The viewer as `main` builds it, but without a window or a graphics card.
fn viewer(seed: u64, speed: u32) -> App {
    let render = RenderPlugin {
        render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
            backends: None,
            ..default()
        })),
        ..default()
    };
    let mut app = App::new();
    install(&mut app, Sim::new(seed), speed);
    app.add_plugins(DefaultPlugins.set(render).disable::<WinitPlugin>())
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            170,
        )))
        .insert_resource(Rig::at(View::VILLAGE))
        .insert_resource(Capture {
            frames: None,
            shot: None,
        })
        .add_plugins(kepler_view::ViewPlugins);
    app.finish();
    app.cleanup();
    app
}

#[test]
fn being_watched_changes_nothing() {
    let drought = Command::Drought { years: 1 };
    let mut app = viewer(3, 100);
    app.update();
    let mut ordered_at = 0;
    for frame in 0..400u32 {
        match frame % 80 {
            10 => app.world_mut().resource_mut::<Timeline>().skip(MONTH),
            20 => app.world_mut().insert_resource(Selection::Village),
            30 => app
                .world_mut()
                .insert_resource(Selection::Person(PersonId(frame))),
            40 => app.world_mut().resource_mut::<Timeline>().toggle_pause(),
            50 => app.world_mut().resource_mut::<Timeline>().toggle_pause(),
            60 => app
                .world_mut()
                .resource_scope(|world, mut what_if: Mut<WhatIf>| {
                    let trial = Trial {
                        power: Power::Drought,
                        amount: 1,
                    };
                    what_if.start(world.resource::<Timeline>(), trial, 1);
                }),
            _ => {}
        }
        if frame == 200 {
            let mut timeline = app.world_mut().resource_mut::<Timeline>();
            ordered_at = timeline.world().tick;
            timeline.command(drought);
        }
        app.update();
    }

    let world = app.world_mut();
    let figures = world.query::<&PersonMark>().iter(world).count();
    let texts = world.query::<&Text>().iter(world).count();
    let seen = app.world().resource::<Timeline>().world();
    assert_eq!(figures, seen.residents.len(), "the crowd is drawn");
    assert!(texts > 50, "the panels are up");
    let mut headless = Sim::new(3);
    headless.advance(ordered_at);
    headless.apply(drought);
    headless.advance(seen.tick - ordered_at);
    assert!(seen.tick > 5 * MONTH + 3 * DAY, "time passed");
    assert_eq!(seen.hash(), headless.hash());
}
