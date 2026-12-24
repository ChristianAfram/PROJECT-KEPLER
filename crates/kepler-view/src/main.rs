use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::window::{PresentMode, WindowResizeConstraints};
use clap::{Parser, ValueEnum};
use kepler_sim::{Homeland, Sim};
use kepler_view::bridge::{install, install_lands, world_in};
use kepler_view::camera::{Rig, View};
use kepler_view::capture::{Capture, Tour};
use kepler_view::quality::{Quality, Setting};
use kepler_view::ui::Selection;

/// Watch the valley live.
#[derive(Parser)]
struct Args {
    /// Which valley.
    #[arg(long, default_value_t = 7)]
    seed: u64,
    /// The homeland: valley, desert, woods or snow.
    #[arg(long, default_value_t)]
    land: Homeland,
    /// All four lands in one run, showing `--land` first.
    #[arg(long)]
    all_lands: bool,
    /// Visit these lands during the run, like desert,snow, and end in the last.
    #[arg(long, value_delimiter = ',', requires_all = ["all_lands", "frames"])]
    visit: Vec<Homeland>,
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
    /// Look at this point instead, metres east and north of the square, like 120,-40.
    #[arg(long, value_parser = pair, allow_hyphen_values = true)]
    at: Option<[f32; 2]>,
    /// Compass turn of the camera, degrees.
    #[arg(long, allow_hyphen_values = true)]
    turn: Option<f32>,
    /// Height of the camera above the horizon, degrees.
    #[arg(long)]
    pitch: Option<f32>,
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
    /// How much the picture may cost. `auto` unless a picture is asked for,
    /// which is `ultra` so that pictures stay comparable.
    #[arg(long, value_enum)]
    quality: Option<Choice>,
}

#[derive(Clone, Copy, ValueEnum)]
enum Choice {
    Auto,
    Low,
    Medium,
    High,
    Ultra,
}

impl Choice {
    /// `None` leaves it to the governor.
    fn fixed(self) -> Option<Quality> {
        match self {
            Self::Auto => None,
            Self::Low => Some(Quality::Low),
            Self::Medium => Some(Quality::Medium),
            Self::High => Some(Quality::High),
            Self::Ultra => Some(Quality::Ultra),
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Outlook {
    Village,
    Valley,
}

fn pair(text: &str) -> Result<[f32; 2], String> {
    let (east, north) = text.split_once(',').ok_or("two numbers with a comma")?;
    let number = |t: &str| t.trim().parse::<f32>().map_err(|e| e.to_string());
    Ok([number(east)?, number(north)?])
}

fn main() -> AppExit {
    let args = Args::parse();
    let day = [args.month, args.day];
    let sim = world_in(args.land, args.seed, args.years, day, args.hour, args.rain);
    let mut view = match args.from {
        Outlook::Village => View::VILLAGE,
        Outlook::Valley => View::VALLEY,
    };
    view.distance = args.distance.unwrap_or(view.distance);
    if let Some([east, north]) = args.at {
        view.focus = Vec3::new(east, 0.0, -north);
    }
    view.yaw = args.turn.map_or(view.yaw, f32::to_radians);
    view.pitch = args.pitch.map_or(view.pitch, f32::to_radians);
    let selection = match args.inspect.as_deref() {
        None => Selection::None,
        Some(id) => id.parse().map_or(Selection::Village, Selection::Event),
    };

    let quality = args.quality.unwrap_or(if args.shot.is_some() {
        Choice::Ultra
    } else {
        Choice::Auto
    });
    let unattended = args.frames.is_some();
    // Below this the panels cover each other.
    let smallest = WindowResizeConstraints {
        min_width: args.width.min(1280) as f32,
        min_height: args.height.min(720) as f32,
        ..default()
    };
    let window = WindowPlugin {
        primary_window: Some(Window {
            title: "KEPLER".into(),
            resize_constraints: smallest,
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

    let mut app = App::new();
    if args.all_lands {
        // One clock: the others are run to the moment of the shown one.
        let tick = sim.world().tick;
        let mut shown = Some(sim);
        let sims = Homeland::ALL.map(|land| {
            shown.take_if(|_| land == args.land).unwrap_or_else(|| {
                let mut sim = Sim::found(land, args.seed);
                sim.advance(tick);
                sim
            })
        });
        if !install_lands(&mut app, sims.into(), args.land, args.speed) {
            eprintln!("the four lands do not fit one timeline");
            return AppExit::error();
        }
    } else {
        install(&mut app, sim, args.speed);
    }
    app.insert_resource(Tour(args.visit));
    app.add_plugins(
        DefaultPlugins
            .set(window)
            .set(render)
            .set(kepler_view::scans::asset_plugin()),
    )
    .insert_resource(Rig::at(view))
    .insert_resource(Capture {
        frames: args.frames,
        shot: args.shot,
    })
    .insert_resource(selection)
    .insert_resource(Setting::new(quality.fixed()))
    .add_plugins(kepler_view::ViewPlugins)
    .run()
}
