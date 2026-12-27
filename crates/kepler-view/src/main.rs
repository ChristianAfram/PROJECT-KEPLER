// A double click on Windows should open the game and not a console as well.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::window::{PresentMode, WindowResizeConstraints};
use clap::{Parser, ValueEnum};
use kepler_sim::PersonId;
use kepler_sim::WithMyths;
use kepler_sim::{Bonds, Homeland, WithGods};
use kepler_view::bridge::worlds::install_file;
use kepler_view::bridge::{Moment, install, install_realm, realm_storied, world_storied};
use kepler_view::camera::{Rig, View};
use kepler_view::capture::{Capture, Tour};
use kepler_view::quality::{Quality, Setting};
use kepler_view::screen::Screen;
use kepler_view::settings;
use kepler_view::ui::Selection;
use kepler_view::ui::life::pose::{Wish, pose};
use kepler_view::ui::life::words::Group;

/// Four lands that live without you. Without arguments the title comes up; with
/// any, the world they describe is on screen at once and nobody keeps it.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Play the world in this file, of the viewer or of the command line.
    #[arg(long, conflicts_with_all = ["seed", "alone", "years"])]
    world: Option<PathBuf>,
    /// Bring up the title whatever else is asked for.
    #[arg(long)]
    title: bool,
    /// Which world.
    #[arg(long, default_value_t = 7)]
    seed: u64,
    /// The land to show first: valley, desert, woods or snow.
    #[arg(long, default_value_t)]
    land: Homeland,
    /// Only that land, by itself: no other lands, no roads.
    #[arg(long)]
    alone: bool,
    /// Whether there are gods who live on belief: on or off.
    #[arg(long, default_value = "on", conflicts_with = "world")]
    gods: WithGods,
    /// Whether people make friends, love and feud: on or off.
    #[arg(long, default_value = "on", conflicts_with = "world")]
    ties: Bonds,
    /// Whether villages tell stories and lives can be lived: on or off.
    #[arg(long, default_value = "on", conflicts_with = "world")]
    myths: WithMyths,
    /// Take up the life of a person, by number, or the first who may be with
    /// auto, and go on to their next evening.
    #[arg(long, conflicts_with_all = ["world", "title"], requires = "frames")]
    live: Option<String>,
    /// In that life, open what is open with whom: auto, known, self or a number.
    #[arg(long, requires = "live")]
    open: Option<String>,
    /// And choose the first of those sentences.
    #[arg(long, requires = "open")]
    choose: bool,
    /// Open the short list of tales, works or customs, to show or choose one.
    #[arg(long, requires = "open", value_parser = group)]
    group: Option<Group>,
    /// Instead of an evening, live on until that person has died.
    #[arg(long, requires = "live", conflicts_with = "open")]
    to_death: bool,
    /// Visit these lands during the run, like desert,snow, and end in the last.
    #[arg(
        long,
        value_delimiter = ',',
        requires = "frames",
        conflicts_with = "alone"
    )]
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
    /// Open with an event inspected, for example e123, or with `village`, or a person as p12.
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

fn group(text: &str) -> Result<Group, String> {
    match text {
        "tales" => Ok(Group::Tales),
        "works" => Ok(Group::Works),
        "customs" => Ok(Group::Customs),
        _ => Err("tales, works or customs".into()),
    }
}

fn pair(text: &str) -> Result<[f32; 2], String> {
    let (east, north) = text.split_once(',').ok_or("two numbers with a comma")?;
    let number = |t: &str| t.trim().parse::<f32>().map_err(|e| e.to_string());
    Ok([number(east)?, number(north)?])
}

/// Without a console a crash would go unseen: keep what it said.
fn keep_crashes() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |why| {
        let home = kepler_view::notebook::home();
        let words = format!("KEPLER {}\n{why}\n", env!("CARGO_PKG_VERSION"));
        // Nothing more can be done if this fails as well.
        let _ = std::fs::create_dir_all(&home);
        let _ = std::fs::write(home.join("crash.txt"), words);
        usual(why);
    }));
}

fn main() -> AppExit {
    let args = Args::parse();
    keep_crashes();
    let moment = Moment {
        years: args.years,
        date: [args.month, args.day],
        hour: args.hour,
        rain: args.rain,
    };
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
        Some(id) => match id.strip_prefix('p').and_then(|n| n.parse().ok()) {
            Some(person) => Selection::Person(PersonId(person)),
            None => id.parse().map_or(Selection::Village, Selection::Event),
        },
    };

    let quality = args
        .quality
        .or(args.shot.is_some().then_some(Choice::Ultra));
    let unattended = args.frames.is_some();
    let title = args.title || std::env::args_os().len() == 1;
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
        // The world is saved first, see `bridge::worlds`.
        close_when_requested: false,
        ..default()
    };
    let render = RenderPlugin {
        // Otherwise a short run can end before anything is ready to be drawn.
        synchronous_pipeline_compilation: unattended,
        ..default()
    };

    let mut app = App::new();
    if let Some(path) = &args.world {
        if let Err(why) = install_file(&mut app, path, args.speed) {
            eprintln!("{}: {why}", path.display());
            return AppExit::error();
        }
    } else if args.alone {
        let sim = world_storied(
            args.land, args.seed, moment, args.gods, args.ties, args.myths,
        );
        install(&mut app, sim, args.speed);
    } else {
        let realm = realm_storied(
            args.land, args.seed, moment, args.gods, args.ties, args.myths,
        );
        install_realm(&mut app, realm, args.land, args.speed);
    }
    if let Some(live) = args.live {
        let wish = Wish {
            live,
            open: args.open,
            choose: args.choose,
            group: args.group,
            to_death: args.to_death,
        };
        if let Err(why) = pose(&mut app, wish) {
            eprintln!("{why}");
            return AppExit::error();
        }
    }
    settings::install(&mut app, unattended);
    if title {
        app.insert_resource(Screen::Title);
    }
    let kept = app.world().get_resource::<settings::Settings>();
    let kept = kept.and_then(|settings| settings.quality);
    app.insert_resource(Setting::new(quality.map_or(kept, Choice::fixed)));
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
    .add_plugins(kepler_view::ViewPlugins)
    .run()
}
