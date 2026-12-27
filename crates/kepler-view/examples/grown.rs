//! Pictures of settlements that no simulation has lived, to judge the drawing of
//! cities by before `kepler-sim` fills a `Growth`. The histories are the test
//! fixture `tests/made_up`; the game itself never shows them.
//!
//! `cargo run -p kepler-view --example grown -- mega 5000 out.png --distance 10000`

use std::path::PathBuf;
use std::sync::Arc;

use bevy::prelude::*;
use bevy::render::RenderPlugin;
use clap::Parser;
use kepler_sim::{Homeland, WithGods};
use kepler_view::bridge::{Moment, install, world_among};
use kepler_view::camera::{Rig, View};
use kepler_view::capture::Capture;
use kepler_view::city::view::Shown;
use kepler_view::quality::{Quality, Setting};
use kepler_view::settings;

#[path = "../tests/made_up/mod.rs"]
mod made_up;

#[derive(Parser)]
struct Args {
    /// village, town, city, mega or fallen.
    past: String,
    /// The year of its history to show.
    year: u16,
    shot: PathBuf,
    #[arg(long, default_value_t = 6)]
    month: i64,
    #[arg(long, default_value_t = 10)]
    hour: i64,
    #[arg(long, default_value_t = 300.0)]
    distance: f32,
    /// Metres east and north of the square, like 120,-40.
    #[arg(
        long,
        value_delimiter = ',',
        allow_hyphen_values = true,
        default_value = "0,0"
    )]
    at: Vec<f32>,
    #[arg(long, allow_hyphen_values = true, default_value_t = 20.0)]
    turn: f32,
    #[arg(long, default_value_t = 35.0)]
    pitch: f32,
    /// Set the same history in another land: desert, woods or snow.
    #[arg(long)]
    land: Option<Homeland>,
    /// Wait for a day of rain.
    #[arg(long)]
    rain: bool,
    #[arg(long, default_value_t = 6)]
    frames: u32,
    /// So many frames as in the game before the picture is taken: the settlement
    /// comes in little by little, and the log says what each frame cost.
    #[arg(long, default_value_t = 0)]
    live: u32,
}

fn main() -> AppExit {
    let args = Args::parse();
    let Some(mut past) = made_up::all().into_iter().find(|p| p.name == args.past) else {
        eprintln!("no history is called {}", args.past);
        return AppExit::error();
    };
    if let Some(land) = args.land {
        past.land = land;
        past = made_up::at_water(past);
    }
    let growth = past.growth(args.year);
    let moment = Moment {
        years: 0,
        date: [args.month, 1],
        hour: args.hour,
        rain: args.rain,
    };
    let mut app = App::new();
    let sim = world_among(past.land, past.seed, moment, WithGods::default());
    install(&mut app, sim, 0);
    settings::install(&mut app, true);
    let view = View {
        focus: Vec3::new(args.at[0], 0.0, -args.at.get(1).copied().unwrap_or(0.0)),
        distance: args.distance,
        yaw: args.turn.to_radians(),
        pitch: args.pitch.to_radians(),
    };
    let window = WindowPlugin {
        primary_window: Some(Window {
            resolution: (1600, 900).into(),
            ..default()
        }),
        ..default()
    };
    let render = RenderPlugin {
        synchronous_pipeline_compilation: true,
        ..default()
    };
    app.insert_resource(Setting::new(Some(Quality::Ultra)))
        .insert_resource(Shown(Some(Arc::new(growth))))
        .add_plugins(
            DefaultPlugins
                .set(window)
                .set(render)
                .set(kepler_view::scans::asset_plugin()),
        )
        .insert_resource(Rig::at(view))
        .insert_resource(Capture {
            frames: (args.live == 0).then_some(args.frames),
            shot: Some(args.shot),
        })
        .add_plugins(kepler_view::ViewPlugins)
        .add_systems(PostUpdate, hide)
        .add_systems(
            First,
            move |mut plan: ResMut<Capture>, mut frame: Local<u32>| {
                *frame += 1;
                if plan.frames.is_none() && *frame > args.live {
                    plan.frames = Some(args.frames);
                }
            },
        )
        .run()
}

/// The strip counts the villagers of the world behind the picture, not the people
/// of the made history: nothing is said rather than something wrong.
fn hide(mut roots: Query<&mut Node, Without<ChildOf>>) {
    for mut root in &mut roots {
        if root.display != Display::None {
            root.display = Display::None;
        }
    }
}
