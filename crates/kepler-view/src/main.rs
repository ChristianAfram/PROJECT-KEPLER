use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::window::PresentMode;
use clap::{Parser, ValueEnum};
use kepler_view::bridge::{Timeline, world_at};
use kepler_view::camera::{Rig, View};
use kepler_view::capture::Capture;
use kepler_view::ui::Selection;

/// Watch the valley live.
#[derive(Parser)]
struct Args {
    /// Which valley.
    #[arg(long, default_value_t = 7)]
    seed: u64,
    /// Years to run headless before opening the window.
    #[arg(long, default_value_t = 0)]
    years: i64,
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(i64).range(1..=12))]
    month: i64,
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(i64).range(1..=30))]
    day: i64,
    #[arg(long, default_value_t = 7, value_parser = clap::value_parser!(i64).range(0..=23))]
    hour: i64,
    /// Start on the next day it rains at that hour.
    #[arg(long)]
    rain: bool,
    #[arg(long, value_enum, default_value_t = Outlook::Village)]
    from: Outlook,
    /// Camera distance in metres.
    #[arg(long)]
    distance: Option<f32>,
    /// Speed multiplier: 0, 1, 5, 25 or 100.
    #[arg(long, default_value_t = 1)]
    speed: u32,
    /// Open with an event inspected, for example e123, or with `village`.
    #[arg(long)]
    inspect: Option<String>,
    #[arg(long, default_value_t = 1600)]
    width: u32,
    #[arg(long, default_value_t = 900)]
    height: u32,
    /// Quit after this many frames and report frame times. Turns vsync off.
    #[arg(long)]
    frames: Option<u32>,
    /// Save a picture just before quitting. Needs --frames.
    #[arg(long, requires = "frames")]
    shot: Option<PathBuf>,
}

#[derive(Clone, Copy, ValueEnum)]
enum Outlook {
    Village,
    Valley,
}

fn main() -> AppExit {
    let args = Args::parse();
    let mut timeline = Timeline::new(world_at(
        args.seed,
        args.years,
        [args.month, args.day],
        args.hour,
        args.rain,
    ));
    timeline.set_speed(args.speed);
    let mut view = match args.from {
        Outlook::Village => View::VILLAGE,
        Outlook::Valley => View::VALLEY,
    };
    view.distance = args.distance.unwrap_or(view.distance);
    let selection = match args.inspect.as_deref() {
        None => Selection::None,
        Some(id) => id.parse().map_or(Selection::Village, Selection::Event),
    };

    let unattended = args.frames.is_some();
    let window = WindowPlugin {
        primary_window: Some(Window {
            title: "KEPLER".into(),
            resolution: (args.width, args.height).into(),
            present_mode: if unattended {
                PresentMode::AutoNoVsync
            } else {
                PresentMode::AutoVsync
            },
            ..default()
        }),
        ..default()
    };
    let render = RenderPlugin {
        // Otherwise a short run can end before anything is ready to be drawn.
        synchronous_pipeline_compilation: unattended,
        ..default()
    };

    App::new()
        .add_plugins(DefaultPlugins.set(window).set(render))
        .insert_resource(timeline)
        .insert_resource(Rig::at(view))
        .insert_resource(Capture {
            frames: args.frames,
            shot: args.shot,
        })
        .insert_resource(selection)
        .add_plugins(kepler_view::ViewPlugins)
        .run()
}
