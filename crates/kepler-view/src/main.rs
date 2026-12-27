// A double click on Windows should open the game and not a console as well.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::window::{PresentMode, WindowResizeConstraints};
use clap::{Parser, ValueEnum};
use kepler_sim::continent::keep::Card;
use kepler_sim::{Bonds, Homeland, WithGods};
use kepler_view::bridge::worlds::{Worlds, install_file};
use kepler_view::bridge::{Moment, install, install_realm, realm_bound, world_bound};
use kepler_view::camera::{Rig, View};
use kepler_view::capture::{Capture, Tour};
use kepler_view::globe::Start;
use kepler_view::globe::down::trip::Trip;
use kepler_view::globe::many::{Many, Night, kept};
use kepler_view::quality::{Quality, Setting};
use kepler_view::screen::Screen;
use kepler_view::settings;
use kepler_view::ui::Selection;

/// Four lands that live without you. Without arguments the title comes up; with
/// any, the world they describe is on screen at once and nobody keeps it.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Play the world in this file, of the viewer or of the command line; a world
    /// of many villages ends in `.many`.
    #[arg(long, conflicts_with_all = ["seed", "alone", "years"])]
    world: Option<PathBuf>,
    /// Look at the planet of the world's seed from orbit.
    #[arg(long, conflicts_with = "title")]
    planet: bool,
    /// A new world of many villages on a planet of its own, this many years
    /// after the first four.
    #[arg(long, conflicts_with_all = ["title", "planet"])]
    many: Option<u32>,
    /// Look at the world of many by night.
    #[arg(long)]
    night: bool,
    /// Where the eye starts over the planet: latitude, longitude, height in
    /// kilometres, and if wished the heading and the tilt in degrees.
    #[arg(long, value_parser = orbit, allow_hyphen_values = true)]
    over: Option<Orbit>,
    /// Choose a place on the planet from the start, 0 for the first; in a
    /// world of many, the number of the village whose page is open.
    #[arg(long)]
    place: Option<usize>,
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
    /// Open with an event inspected, for example e123, or with `village`.
    #[arg(long)]
    inspect: Option<String>,
    #[arg(long, default_value_t = 1600)]
    width: u32,
    #[arg(long, default_value_t = 900)]
    height: u32,
    /// Fly over the first village of --many, to these heights in turn, kilometres.
    /// With --shot a numbered picture is taken at each.
    #[arg(long, value_delimiter = ',', requires = "many", requires = "frames")]
    trip: Vec<f64>,
    /// The month the flight begins in: the world goes on until then.
    #[arg(long, requires = "trip", value_parser = clap::value_parser!(u8).range(1..=12))]
    trip_month: Option<u8>,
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

type Orbit = (f64, f64, f64, Option<f64>, Option<f64>);

fn orbit(text: &str) -> Result<Orbit, String> {
    let numbers = text
        .split(',')
        .map(|t| t.trim().parse::<f64>().map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    match numbers[..] {
        [lat, lon, height, ref rest @ ..] if rest.len() <= 2 => Ok((
            lat,
            lon,
            height,
            rest.first().copied(),
            rest.get(1).copied(),
        )),
        _ => Err("latitude,longitude,height and if wished heading,tilt".into()),
    }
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
        Some(id) => id.parse().map_or(Selection::Village, Selection::Event),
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
    let of_many = args.world.as_ref().filter(|path| kept::is_many(path));
    if let Some(path) = args.world.as_ref().filter(|_| of_many.is_none()) {
        if let Err(why) = install_file(&mut app, path, args.speed) {
            eprintln!("{}: {why}", path.display());
            return AppExit::error();
        }
    } else if args.alone {
        let sim = world_bound(args.land, args.seed, moment, args.gods, args.ties);
        install(&mut app, sim, args.speed);
    } else {
        let realm = realm_bound(args.land, args.seed, moment, args.gods, args.ties);
        install_realm(&mut app, realm, args.land, args.speed);
    }
    settings::install(&mut app, unattended);
    if title {
        app.insert_resource(Screen::Title);
    } else if args.planet || args.many.is_some() || of_many.is_some() {
        app.insert_resource(Screen::Planet);
    }
    let many = match (of_many, args.many) {
        (Some(path), _) => {
            if let Err(why) = Card::read(path).and_then(|card| card.can_be_opened()) {
                eprintln!("{}: {why}", path.display());
                return AppExit::error();
            }
            // Its reports come to the program's own list of worlds.
            let mut worlds = Worlds::default();
            let many = worlds.open_many(path);
            app.insert_resource(worlds);
            Some(many)
        }
        (None, Some(years)) => Some(Many::start(args.seed, years)),
        (None, None) => None,
    };
    if let Some(mut many) = many {
        if unattended {
            many.wait();
        }
        app.insert_resource(many);
        app.insert_resource(Night(args.night));
    }
    app.insert_resource(Start {
        view: args.over,
        place: args.place,
    });
    let kept = app.world().get_resource::<settings::Settings>();
    let kept = kept.and_then(|settings| settings.quality);
    app.insert_resource(Setting::new(quality.map_or(kept, Choice::fixed)));
    app.insert_resource(Tour(args.visit));
    // A flight is measured as a game is played: no frame waits for a picture's sake, as
    // `light` lets the last few of a set number do. It ends by itself.
    let flies = !args.trip.is_empty();
    let plan = Capture {
        frames: args.frames.map(|n| if flies { u32::MAX } else { n }),
        shot: args.shot.clone().filter(|_| !flies),
    };
    app.insert_resource(Trip {
        heights: args.trip,
        month: args.trip_month,
        shot: args.shot,
    });
    let end = app
        .add_plugins(
            DefaultPlugins
                .set(window)
                .set(render)
                .set(kepler_view::scans::asset_plugin())
                .set(bevy::log::LogPlugin { custom_layer: |_| Some(Box::new(probe::Slow)), ..default() }),
        )
        .insert_resource(Rig::at(view))
        .insert_resource(plan)
        .insert_resource(selection)
        .add_plugins(kepler_view::ViewPlugins)
        .run();
    // What was being watched is written before the program is gone.
    drop(app);
    kept::wait_for_all();
    end
}

mod probe {
    use bevy::log::tracing::{Id, Subscriber, field::{Field, Visit}, span::Attributes};
    use bevy::log::tracing_subscriber::{Layer, layer::Context, registry::LookupSpan};
    use std::{fmt::Debug, time::Instant};
    pub struct Slow;
    struct Name(String);
    struct At(Instant);
    struct Reads<'a>(&'a mut String);
    impl Visit for Reads<'_> {
        fn record_debug(&mut self, f: &Field, v: &dyn Debug) {
            self.0.push_str(&format!(" {}={v:?}", f.name()));
        }
    }
    impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Slow {
        fn on_new_span(&self, a: &Attributes<'_>, id: &Id, c: Context<'_, S>) {
            let mut n = a.metadata().name().to_string();
            a.record(&mut Reads(&mut n));
            if let Some(s) = c.span(id) { s.extensions_mut().replace(Name(n)); }
        }
        fn on_enter(&self, id: &Id, c: Context<'_, S>) {
            if let Some(s) = c.span(id) { s.extensions_mut().replace(At(Instant::now())); }
        }
        fn on_exit(&self, id: &Id, c: Context<'_, S>) {
            let Some(s) = c.span(id) else { return };
            let e = s.extensions();
            let (Some(at), Some(n)) = (e.get::<At>(), e.get::<Name>()) else { return };
            let ms = at.0.elapsed().as_millis();
            if ms > 100 {
                let t = std::thread::current();
                eprintln!("SPAN {ms} ms {} on {:?} {:?}", n.0, t.name(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() % 1_000_000);
            }
        }
    }
}
