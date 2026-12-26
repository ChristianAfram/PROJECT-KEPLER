//! The whole viewer goes from land to land: nothing of one stays in another,
//! nothing piles up, and no land's history is touched.

use std::time::Duration;

use bevy::image::{CompressedImageFormatSupport, CompressedImageFormats};
use bevy::mesh::Mesh3d;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::render::storage::ShaderBuffer;
use bevy::time::TimeUpdateStrategy;
use bevy::winit::WinitPlugin;
use kepler_sim::{Homeland, Realm, Roads, Tradition};
use kepler_view::bridge::{Timeline, install_realm};
use kepler_view::camera::{Rig, View};
use kepler_view::capture::Capture;
use kepler_view::crowd::PersonMark;
use kepler_view::figures::Skin;
use kepler_view::moving::{Moving, OfLand, Travel};
use kepler_view::scans::{Built, Land, Scans, asset_plugin};
use kepler_view::ui::Selection;

fn viewer(speed: u32) -> App {
    let render = RenderPlugin {
        render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
            backends: None,
            ..default()
        })),
        ..default()
    };
    let mut app = App::new();
    // As a graphics card would say, so that the scans load and can be counted.
    app.insert_resource(CompressedImageFormatSupport(CompressedImageFormats::all()));
    let realm = Realm::found(3, Tradition::Living, Roads::Open);
    install_realm(&mut app, realm, Homeland::Valley, speed);
    app.add_plugins(
        DefaultPlugins
            .set(render)
            .set(asset_plugin())
            .disable::<WinitPlugin>(),
    )
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        170,
    )))
    .insert_resource(Rig::at(View::VILLAGE))
    .insert_resource(Capture::default())
    .add_plugins(kepler_view::ViewPlugins);
    app.finish();
    app.cleanup();
    app
}

/// Run until the panel is gone and what was let go has been freed.
fn settle(app: &mut App) {
    for frame in 0..6_000 {
        app.update();
        let world = app.world();
        let server = world.resource::<AssetServer>();
        let loaded = world.resource::<Scans>().loaded(server).expect("scans");
        let settled = world
            .resource::<Moving>()
            .settled(world.resource::<Travel>());
        if frame > 8 && loaded && settled {
            // Until the name of the land has faded, some seconds after.
            for _ in 0..80 {
                app.update();
            }
            return;
        }
        if !loaded {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    panic!("the land never loaded");
}

/// Entities, meshes, images, materials and buffers.
fn count(app: &mut App) -> Vec<usize> {
    let world = app.world_mut();
    let entities = world.query::<Entity>().iter(world).count();
    vec![
        entities,
        world.resource::<Assets<Mesh>>().len(),
        world.resource::<Assets<Image>>().len(),
        world.resource::<Assets<StandardMaterial>>().len(),
        world.resource::<Assets<Land>>().len(),
        world.resource::<Assets<Built>>().len(),
        world.resource::<Assets<Skin>>().len(),
        world.resource::<Assets<ShaderBuffer>>().len(),
    ]
}

/// Everything marked is of this visit, and everything drawn is marked or is one
/// of the few things that serve every land.
fn nothing_stays_behind(app: &mut App) {
    let world = app.world_mut();
    let visit = world.resource::<Timeline>().visit();
    let marks: Vec<_> = world.query::<&OfLand>().iter(world).copied().collect();
    assert!(marks.len() > 100);
    assert!(marks.iter().all(|m| m.0 == visit), "visit {visit}");
    let drawn: Vec<_> = world
        .query_filtered::<Entity, With<Mesh3d>>()
        .iter(world)
        .collect();
    let unmarked = drawn
        .into_iter()
        .filter(|&entity| {
            let mut at = Some(entity);
            while let Some(e) = at {
                if world.get::<OfLand>(e).is_some() {
                    return false;
                }
                at = world.get::<ChildOf>(e).map(ChildOf::parent);
            }
            true
        })
        .count();
    // The puffs of the chimney smoke and of the shrines' threads, and the ring
    // under the selection.
    assert_eq!(unmarked, 545);
}

#[test]
fn every_land_is_seen_and_nothing_piles_up() {
    let mut app = viewer(0);
    settle(&mut app);
    nothing_stays_behind(&mut app);
    let mut counts: Vec<Vec<Vec<usize>>> = vec![Vec::new(); 4];
    counts[0].push(count(&mut app));
    let round = [1, 2, 3, 0];
    for step in 0..12 {
        let at = round[step % 4];
        let land = Homeland::ALL[at];
        // Something of the old land to be forgotten.
        app.insert_resource(Selection::Village);
        app.update();
        app.world_mut().resource_mut::<Travel>().to(land);
        settle(&mut app);
        assert_eq!(app.world().resource::<Timeline>().shown(), land);
        assert_eq!(*app.world().resource::<Selection>(), Selection::None);
        nothing_stays_behind(&mut app);
        let world = app.world_mut();
        let figures = world.query::<&PersonMark>().iter(world).count();
        let residents = world.resource::<Timeline>().world().residents.len();
        assert_eq!(figures, residents, "{land}");
        counts[at].push(count(&mut app));
    }
    for (land, of) in Homeland::ALL.into_iter().zip(&counts) {
        println!("{land}: {of:?}");
        // At the start the panel has not yet been drawn, nor its letters.
        let again = &of[usize::from(land == Homeland::Valley)..];
        assert!(
            again.len() > 1 && again.windows(2).all(|w| w[0] == w[1]),
            "{land}"
        );
    }
}

#[test]
fn moving_about_changes_no_history() {
    let mut app = viewer(100);
    settle(&mut app);
    for land in [Homeland::Snow, Homeland::Desert] {
        app.world_mut().resource_mut::<Travel>().to(land);
        settle(&mut app);
    }
    // A link into another land opens there what it leads to.
    let mut travel = app.world_mut().resource_mut::<Travel>();
    travel.see(Homeland::Valley, Selection::Village);
    settle(&mut app);
    assert_eq!(*app.world().resource::<Selection>(), Selection::Village);
    // Asked directly, without the panel going up first.
    assert!(
        app.world_mut()
            .resource_mut::<Timeline>()
            .show(Homeland::Woods)
    );
    for _ in 0..300 {
        app.update();
    }
    nothing_stays_behind(&mut app);
    let timeline = app.world().resource::<Timeline>();
    let tick = timeline.world().tick;
    assert!(tick > 1_440, "time passed: {tick}");
    let mut headless = Realm::found(3, Tradition::Living, Roads::Open);
    headless.advance(tick);
    let seen = timeline.realm().expect("four lands");
    assert_eq!(seen.hash(), headless.hash());
}
