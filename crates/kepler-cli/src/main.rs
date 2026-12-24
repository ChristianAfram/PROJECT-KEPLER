//! `kepler-cli`: the headless front end. Found, run, command, inspect, branch,
//! compare, copy and benchmark a world kept in one save file. The interface is
//! the "Command line" block of `docs/GATES.md`.
//!
//! Every command does its work (saving included) before printing anything, so a
//! reader that closes the pipe early loses output and nothing else.
//!
//! Commands that change a file hold `<file>.lock` while they read, work and
//! write, so that of two at once neither undoes the other. Reading needs no
//! lock: files are replaced whole.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use clap::builder::PossibleValuesParser;
use clap::{Parser, Subcommand, ValueEnum};
use kepler_sim::clock::{DAY, Date, Tick, YEAR};
use kepler_sim::customs::{Custom, CustomKind, Tradition};
use kepler_sim::events::{DeathReason, FoodSource};
use kepler_sim::ledger::Food;
use kepler_sim::people::Status;
use kepler_sim::save::{Archive, DiffRow, SaveError, TRUNK, VERSION};
use kepler_sim::{Command, EventId, EventKind, Homeland, PersonId, Sim, World, narrate};

/// `--branch` value that means every branch.
const ALL: &str = "all";
/// Yearly rows `run` prints before it starts sampling.
const RUN_ROWS: usize = 20;
/// Lines `why --full` prints.
const WHY_LINES: usize = 200;
/// Wall seconds gate G5 allows per 100 simulated years.
const BENCH_LIMIT_S_PER_CENTURY: f64 = 60.0;
const MAX_YEARS: i64 = 100_000;
/// How long to wait for another command to finish with the file.
const LOCK_WAIT: Duration = Duration::from_secs(3);
const LOCK_POLL: Duration = Duration::from_millis(20);
const MAX_BRANCH_NAME: usize = 40;
const GRAMS_PER_TONNE: f64 = 1e6;

const KINDS: [&str; 43] = [
    "founding",
    "command",
    "weather-turned",
    "heavy-rain",
    "soil-turned",
    "river-turned",
    "fields-sown",
    "harvest-done",
    "granary-low",
    "granary-empty",
    "granary-recovered",
    "price-rose",
    "price-fell",
    "household-short",
    "household-fed",
    "work-scarce",
    "work-returned",
    "went-hungry",
    "hunger-ended",
    "weakened",
    "regained",
    "born",
    "came-of-age",
    "retired",
    "married",
    "taken-in",
    "died",
    "left",
    "arrived",
    "returned",
    "food-won",
    "stock-turned",
    "caravan-came",
    "winter-came",
    "winter-ended",
    "custom-changed",
    "caravan-sent",
    "caravan-sold",
    "caravan-home",
    "set-out",
    "settled",
    "turned-away",
    "way-shown",
];

#[derive(Parser)]
#[command(
    name = "kepler-cli",
    version,
    about = "The headless front end of KEPLER"
)]
struct Cli {
    /// The working save file.
    #[arg(long, global = true, default_value = "world.kepler")]
    file: PathBuf,
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Found a world.
    New {
        #[arg(long)]
        seed: u64,
        /// The homeland: valley, desert, woods or snow.
        #[arg(long, default_value_t)]
        land: Homeland,
        /// Whether people change their customs: living or fixed.
        #[arg(long, default_value_t)]
        customs: Tradition,
        /// Overwrite an existing file.
        #[arg(long)]
        force: bool,
    },
    /// Let time pass.
    Run {
        #[arg(long, value_parser = clap::value_parser!(i64).range(0..=MAX_YEARS))]
        years: Option<i64>,
        #[arg(long, value_parser = clap::value_parser!(i64).range(0..=MAX_YEARS * 360))]
        days: Option<i64>,
        /// A branch name, or `all`.
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// Intervene: drought <years>, cold <years>, rain <mm> or gift-grain <tonnes>.
    Do {
        what: Intervention,
        amount: u32,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// The world as it is now.
    Status {
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// Every change of a custom, oldest first.
    Customs {
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// What has happened, oldest first.
    Events {
        #[arg(long, default_value_t = 20)]
        last: usize,
        #[arg(long, value_parser = PossibleValuesParser::new(KINDS))]
        kind: Option<String>,
        #[arg(long)]
        person: Option<PersonId>,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// Why did it happen? Takes an event id, `death`, `migration` or `custom`.
    Why {
        what: Question,
        /// The whole cause graph, not just one chain.
        #[arg(long)]
        full: bool,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// Start a new timeline.
    Branch {
        name: String,
        #[arg(long, default_value = TRUNK)]
        from: String,
        /// Completed years since the founding; the parent's head if omitted.
        #[arg(long, value_parser = clap::value_parser!(i64).range(0..=MAX_YEARS))]
        at_year: Option<i64>,
    },
    /// Compare two branches.
    Diff { a: String, b: String },
    /// Copy the working file to another file.
    Save { to: PathBuf },
    /// Replace the working file with another file.
    Load { from: PathBuf },
    /// Time a fresh world against gate G5.
    Bench {
        #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(i64).range(1..=MAX_YEARS))]
        years: i64,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        #[arg(long, default_value_t)]
        land: Homeland,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Intervention {
    Drought,
    Rain,
    GiftGrain,
    Cold,
}

#[derive(Clone, Copy)]
enum Question {
    Event(EventId),
    Death,
    Migration,
    /// All customs in force.
    Custom,
}

impl std::str::FromStr for Question {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "death" => Ok(Self::Death),
            "migration" => Ok(Self::Migration),
            "custom" => Ok(Self::Custom),
            _ => s
                .parse()
                .map(Self::Event)
                .map_err(|_| "expected an event id, `death`, `migration` or `custom`".into()),
        }
    }
}

/// What a command prints and how it exits.
struct Report {
    text: String,
    passed: bool,
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) if !e.use_stderr() => {
            // Help and version. A closed pipe is not worth reporting.
            let _ = e.print();
            return ExitCode::SUCCESS;
        }
        Err(e) => return fail(&one_line(&e.to_string())),
    };
    let report = match execute(&cli) {
        Ok(report) => report,
        Err(message) => return fail(&format!("error: {message}")),
    };
    let mut out = std::io::stdout().lock();
    match out
        .write_all(report.text.as_bytes())
        .and_then(|()| out.flush())
    {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => {
            fail(&format!("error: cannot write the output: {e}"))
        }
        _ if report.passed => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

fn fail(message: &str) -> ExitCode {
    let _ = writeln!(std::io::stderr(), "{message}");
    ExitCode::FAILURE
}

/// The first paragraph of a clap error, as one line.
fn one_line(error: &str) -> String {
    error
        .lines()
        .map(str::trim)
        .take_while(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn execute(cli: &Cli) -> Result<Report, String> {
    let file = cli.file.as_path();
    // Held until the command has written its result.
    let _lock = match &cli.action {
        Action::New { .. }
        | Action::Run { .. }
        | Action::Do { .. }
        | Action::Branch { .. }
        | Action::Load { .. } => Some(Lock::take(file)?),
        Action::Save { to } => Some(Lock::take(to)?),
        Action::Status { .. }
        | Action::Customs { .. }
        | Action::Events { .. }
        | Action::Why { .. }
        | Action::Diff { .. }
        | Action::Bench { .. } => None,
    };
    let text = match &cli.action {
        Action::New {
            seed,
            land,
            customs,
            force,
        } => found(file, *seed, *land, *customs, *force)?,
        Action::Run {
            years,
            days,
            branch,
        } => {
            if years.is_none() && days.is_none() {
                return Err("say how long to run with --years or --days".into());
            }
            let span = years.unwrap_or(0) * YEAR + days.unwrap_or(0) * DAY;
            run(file, branch, span)?
        }
        Action::Do {
            what,
            amount,
            branch,
        } => intervene(file, branch, *what, *amount)?,
        Action::Status { branch } => status(&read_sim(file, branch)?),
        Action::Customs { branch } => changes(read_sim(file, branch)?.world()),
        Action::Events {
            last,
            kind,
            person,
            branch,
        } => events(&read_sim(file, branch)?, *last, kind.as_deref(), *person)?,
        Action::Why { what, full, branch } => why(read_sim(file, branch)?.world(), *what, *full)?,
        Action::Branch {
            name,
            from,
            at_year,
        } => branch(file, from, name, at_year.map(|y| y * YEAR))?,
        Action::Diff { a, b } => diff(file, a, b)?,
        Action::Save { to } => {
            write(&read(file)?, to)?;
            format!("saved {} to {}\n", file.display(), to.display())
        }
        Action::Load { from } => {
            // Reading validates, so a bad file never replaces a good one.
            write(&read(from)?, file)?;
            format!("loaded {} into {}\n", from.display(), file.display())
        }
        Action::Bench { years, seed, land } => return Ok(bench(*years, *seed, *land)),
    };
    Ok(Report { text, passed: true })
}

// ---- the lock --------------------------------------------------------------

/// Exclusive use of a world file, as a file next to it that names the process.
struct Lock {
    path: PathBuf,
    owner: String,
}

impl Lock {
    fn take(world: &Path) -> Result<Self, String> {
        let Some(name) = world.file_name() else {
            return Err(format!("{} names no file", world.display()));
        };
        let mut name = name.to_os_string();
        name.push(".lock");
        let path = world.with_file_name(name);
        let owner = std::process::id().to_string();
        let started = Instant::now();
        loop {
            let created = std::fs::File::create_new(&path);
            match created.and_then(|mut f| f.write_all(owner.as_bytes())) {
                Ok(()) => return Ok(Self { path, owner }),
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
                    return Err(format!("cannot create {}: {e}", path.display()));
                }
                Err(_) if started.elapsed() < LOCK_WAIT => std::thread::sleep(LOCK_POLL),
                Err(_) => {
                    let holder = std::fs::read_to_string(&path).unwrap_or_default();
                    let (world, path) = (world.display(), path.display());
                    return Err(format!(
                        "{world} is in use by another kepler-cli (process {}); try again when it \
                         has finished. If none is running, for instance after a crash, delete \
                         {path} and try again",
                        holder.escape_debug()
                    ));
                }
            }
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // Someone may have deleted it as stale and another command taken it.
        if std::fs::read_to_string(&self.path).is_ok_and(|holder| holder == self.owner) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

// ---- the save file ---------------------------------------------------------

fn explain(error: SaveError, path: &Path) -> String {
    let path = path.display();
    match error {
        SaveError::Io(e) => format!("cannot access {path}: {e}"),
        SaveError::NotASave => format!("{path} is not a KEPLER save file"),
        SaveError::Version { found } => {
            format!("{path} has save version {found}, but this build reads version {VERSION}")
        }
        SaveError::Corrupt => format!("{path} is damaged"),
        SaveError::NoSuchBranch(name) => {
            format!("{path} has no branch named '{}'", name.escape_debug())
        }
        SaveError::BranchExists(name) => format!("{path} already has a branch named '{name}'"),
        SaveError::BadBranchPoint { asked, head } => format!(
            "cannot branch at {}, which is outside the parent's history ending {}",
            Date::at(asked),
            Date::at(head)
        ),
    }
}

fn read(path: &Path) -> Result<Archive, String> {
    Archive::read(path).map_err(|e| explain(e, path))
}

fn write(archive: &Archive, path: &Path) -> Result<(), String> {
    archive.write(path).map_err(|e| explain(e, path))
}

fn read_sim(path: &Path, branch: &str) -> Result<Sim, String> {
    read(path)?.sim(branch).map_err(|e| explain(e, path))
}

// ---- new, run, do, branch --------------------------------------------------

fn found(
    file: &Path,
    seed: u64,
    land: Homeland,
    customs: Tradition,
    force: bool,
) -> Result<String, String> {
    if !force && file.exists() {
        return Err(format!(
            "{} already exists; pass --force to overwrite it",
            file.display()
        ));
    }
    let sim = Sim::found_with(land, seed, customs);
    let (people, households, hash) = (
        sim.world().residents.len(),
        sim.world().households.len(),
        sim.hash(),
    );
    write(&Archive::new(sim), file)?;
    Ok(format!(
        "founded {} in {} with seed {seed} and {customs} customs: \
         {people} people in {households} households\n\
         state hash: {hash}\n",
        file.display(),
        land.profile().place
    ))
}

/// What one year (or the last part of one) of a run did.
struct YearRow {
    year: i64,
    residents: usize,
    births: usize,
    deaths: usize,
    starved: usize,
    left: usize,
    arrived: usize,
    harvest_grams: i64,
    granary_grams: i64,
    price: i64,
}

/// Advance by at most a year and summarise the events of that span. Deaths
/// beyond the valley (`approximate`) are not counted.
fn advance_year(sim: &mut Sim, ticks: Tick) -> YearRow {
    let before = sim.world().events.len();
    sim.advance(ticks);
    let world = sim.world();
    let mut row = YearRow {
        year: Date::at(world.tick - 1).year,
        residents: world.residents.len(),
        births: 0,
        deaths: 0,
        starved: 0,
        left: 0,
        arrived: 0,
        harvest_grams: 0,
        granary_grams: world.food.balance(Food::Granary),
        price: world.economy.price,
    };
    for event in world.events.iter().skip(before) {
        match &event.kind {
            EventKind::Born => row.births += 1,
            EventKind::Died { reason, .. } if !event.approximate => {
                row.deaths += 1;
                row.starved += usize::from(hunger_killed(*reason));
            }
            EventKind::Left { .. } => row.left += event.people.len(),
            EventKind::Arrived { .. } | EventKind::Returned { .. } => {
                row.arrived += event.people.len();
            }
            EventKind::HarvestDone { grams, .. } => row.harvest_grams += grams,
            _ => {}
        }
    }
    row
}

fn hunger_killed(reason: DeathReason) -> bool {
    matches!(reason, DeathReason::Starvation | DeathReason::Weakness)
}

/// Which of `n` rows to print: all of them, or `RUN_ROWS` spread evenly with
/// the first and last included.
fn sample(n: usize) -> Vec<usize> {
    if n <= RUN_ROWS {
        (0..n).collect()
    } else {
        (0..RUN_ROWS)
            .map(|i| i * (n - 1) / (RUN_ROWS - 1))
            .collect()
    }
}

fn run(file: &Path, branch: &str, span: Tick) -> Result<String, String> {
    let mut archive = read(file)?;
    let names: Vec<String> = if branch == ALL {
        archive.branches.keys().cloned().collect()
    } else {
        vec![branch.to_string()]
    };
    let mut out = String::new();
    for name in &names {
        let mut sim = archive.sim(name).map_err(|e| explain(e, file))?;
        let started = Instant::now();
        let from = sim.world().tick;
        let mut rows = Vec::new();
        let mut left = span;
        while left > 0 {
            let step = left.min(YEAR);
            rows.push(advance_year(&mut sim, step));
            left -= step;
        }
        let wall = started.elapsed().as_secs_f64();

        if branch == ALL {
            let _ = writeln!(out, "branch {name}");
        }
        let _ = writeln!(
            out,
            "year  residents  births  deaths  starved  left  arrived  harvest t  granary t  price"
        );
        for i in sample(rows.len()) {
            let r = &rows[i];
            let _ = writeln!(
                out,
                "{:>4}  {:>9}  {:>6}  {:>6}  {:>7}  {:>4}  {:>7}  {:>9.1}  {:>9.1}  {:>5}",
                r.year,
                r.residents,
                r.births,
                r.deaths,
                r.starved,
                r.left,
                r.arrived,
                tonnes(r.harvest_grams),
                tonnes(r.granary_grams),
                r.price
            );
        }
        let _ = writeln!(
            out,
            "sim time: {} days, from {} to {}\nwall time: {wall:.2} s\nstate hash: {}",
            span / DAY,
            Date::at(from),
            Date::at(sim.world().tick),
            sim.hash()
        );
        archive.put(name, sim).map_err(|e| explain(e, file))?;
    }
    write(&archive, file)?;
    Ok(out)
}

fn tonnes(grams: i64) -> f64 {
    grams as f64 / GRAMS_PER_TONNE
}

fn intervene(file: &Path, branch: &str, what: Intervention, amount: u32) -> Result<String, String> {
    let command = match what {
        Intervention::Drought => Command::Drought { years: amount },
        Intervention::Rain => Command::Rain { mm: amount },
        Intervention::GiftGrain => Command::GiftGrain { tons: amount },
        Intervention::Cold => Command::Cold { years: amount },
    };
    command.check()?;
    let mut archive = read(file)?;
    let mut sim = archive.sim(branch).map_err(|e| explain(e, file))?;
    let event = sim.apply(command);
    let line = narrate::line(sim.world(), event);
    archive.put(branch, sim).map_err(|e| explain(e, file))?;
    write(&archive, file)?;
    Ok(format!("{line}\n"))
}

fn branch(file: &Path, from: &str, name: &str, at: Option<Tick>) -> Result<String, String> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if name == ALL || !(1..=MAX_BRANCH_NAME).contains(&name.len()) || !name.chars().all(allowed) {
        return Err(format!(
            "'{}' cannot be a branch name; use 1 to {MAX_BRANCH_NAME} letters, digits, '-' or \
             '_', but not '{ALL}'",
            name.escape_debug()
        ));
    }
    let mut archive = read(file)?;
    archive
        .branch(from, name, at)
        .map_err(|e| explain(e, file))?;
    let at = archive
        .sim(name)
        .map_err(|e| explain(e, file))?
        .world()
        .tick;
    write(&archive, file)?;
    Ok(format!(
        "branched '{name}' from '{from}' at {}\n",
        Date::at(at)
    ))
}

// ---- status, events, why ---------------------------------------------------

fn status(sim: &Sim) -> String {
    let w = sim.world();
    let held: Vec<String> = w
        .weather
        .held
        .iter()
        .filter(|h| h.until > w.tick)
        .map(|h| {
            let regime = format!("{:?}", h.regime).to_lowercase();
            format!(", {regime} held until {}", Date::at(h.until))
        })
        .collect();
    let held = held.concat();
    let away = w
        .people
        .iter()
        .filter(|p| matches!(p.status, Status::Away { .. }))
        .count();
    let residents = || w.residents.iter().map(|p| w.person(*p));
    let hungry = residents().filter(|p| p.hungry.is_some()).count();
    let weak = residents().filter(|p| p.weak.is_some()).count();
    let households = || w.resident_households();
    let short = households().filter(|h| h.short.is_some()).count();
    let workless = households().filter(|h| h.workless.is_some()).count();
    let audit = w.audit();
    let audit = if audit.is_empty() {
        "ok".to_string()
    } else {
        format!("FAILED: {}", audit.join("; "))
    };

    let mut lines = vec![
        ("homeland", w.homeland.to_string()),
        ("date", Date::at(w.tick).to_string()),
        (
            "weather",
            format!(
                "{:?}, {:.1} C, rain {:.1} mm/h, cloud {:.0} %{held}",
                w.weather.regime,
                w.weather.temperature_c,
                w.weather.rain_um_h as f64 / 1000.0,
                w.weather.cloud * 100.0
            ),
        ),
        (
            "soil",
            format!(
                "{:?}, {:.0} % of capacity",
                w.hydrology.soil_band,
                f64::from(w.hydrology.soil_permille) / 10.0
            ),
        ),
        (
            "river",
            format!(
                "{:?}, {} mm",
                w.hydrology.river_band, w.hydrology.river_level_mm
            ),
        ),
        (
            "fields",
            format!(
                "{:?}, {:.0} of {} ha sown, growth {:.0} %, last harvest {:.1} t",
                w.agriculture.stage,
                w.agriculture.sown_ha,
                w.land.arable_ha,
                w.agriculture.growth * 100.0,
                tonnes(w.agriculture.last_harvest_grams)
            ),
        ),
        (
            "granary",
            format!(
                "{} days, {:.1} t ({:?})",
                w.economy.days_of_food,
                tonnes(w.food.balance(Food::Granary)),
                w.economy.store_band
            ),
        ),
        ("price", format!("{} pence/kg", w.economy.price)),
        ("people", w.residents.len().to_string()),
        ("households", households().count().to_string()),
        ("away", away.to_string()),
        ("hungry", hungry.to_string()),
        (
            "open troubles",
            format!(
                "{hungry} hungry, {weak} weakened, {short} households short of food, \
                 {workless} without work"
            ),
        ),
        ("customs", w.customs.tradition.to_string()),
        ("ledger audit", audit),
        ("state hash", sim.hash().to_string()),
    ];
    let after_customs = lines.iter().position(|l| l.0 == "ledger audit");
    let after_customs = after_customs.unwrap_or(lines.len());
    let held = CustomKind::ALL.map(|kind| {
        let custom = w.customs.get(kind);
        (
            kind.name(),
            format!("{} ({})", custom.form.practice(), since(custom)),
        )
    });
    lines.splice(after_customs..after_customs, held);
    let after_fields = lines.iter().position(|l| l.0 == "granary").unwrap_or(0);
    lines.splice(after_fields..after_fields, livings(w));
    lines
        .iter()
        .map(|(label, value)| format!("{:<15} {value}\n", format!("{label}:")))
        .collect()
}

fn since(custom: &Custom) -> String {
    if custom.since == 0 {
        "since the founding".into()
    } else {
        format!("since Y{}", Date::at(custom.since).year)
    }
}

fn changes(w: &World) -> String {
    let changed = |k: &EventKind| matches!(k, EventKind::CustomChanged { .. });
    let lines: String = w
        .events
        .iter()
        .filter(|e| changed(&e.kind))
        .map(|e| narrate::line(w, e.id) + "\n")
        .collect();
    match (lines.is_empty(), w.customs.tradition) {
        (false, _) => lines,
        (true, Tradition::Living) => "no custom has changed since the founding\n".into(),
        (true, Tradition::Fixed) => "customs were fixed at the founding\n".into(),
    }
}

/// What lives or stands on the land besides the fields, and what it gave.
fn livings(w: &World) -> Vec<(&'static str, String)> {
    let rows = w.homeland.profile().livings.iter().zip(&w.livings.stocks);
    rows.map(|(living, stock)| {
        let label = match living.source {
            FoodSource::Game => "game",
            FoodSource::Nuts => "nuts and honey",
            FoodSource::Fish => "fish",
            FoodSource::Herd => "herds",
            FoodSource::Dates => "dates",
        };
        let value = format!(
            "{:.1} t in stock, {:.1} t brought in since the founding",
            stock.grams / GRAMS_PER_TONNE,
            tonnes(w.food.volume(living.source.account()))
        );
        (label, value)
    })
    .collect()
}

fn kind_name(kind: &EventKind) -> &'static str {
    let index = match kind {
        EventKind::Founding => 0,
        EventKind::Command(_) => 1,
        EventKind::WeatherTurned { .. } => 2,
        EventKind::HeavyRain { .. } => 3,
        EventKind::SoilTurned { .. } => 4,
        EventKind::RiverTurned { .. } => 5,
        EventKind::FieldsSown { .. } => 6,
        EventKind::HarvestDone { .. } => 7,
        EventKind::GranaryLow { .. } => 8,
        EventKind::GranaryEmpty => 9,
        EventKind::GranaryRecovered { .. } => 10,
        EventKind::PriceRose { .. } => 11,
        EventKind::PriceFell { .. } => 12,
        EventKind::HouseholdShort { .. } => 13,
        EventKind::HouseholdFed => 14,
        EventKind::WorkScarce => 15,
        EventKind::WorkReturned => 16,
        EventKind::WentHungry => 17,
        EventKind::HungerEnded => 18,
        EventKind::Weakened => 19,
        EventKind::Regained => 20,
        EventKind::Born => 21,
        EventKind::CameOfAge { .. } => 22,
        EventKind::Retired => 23,
        EventKind::Married => 24,
        EventKind::TakenIn => 25,
        EventKind::Died { .. } => 26,
        EventKind::Left { .. } => 27,
        EventKind::Arrived { .. } => 28,
        EventKind::Returned { .. } => 29,
        EventKind::FoodWon { .. } => 30,
        EventKind::StockTurned { .. } => 31,
        EventKind::CaravanCame { .. } => 32,
        EventKind::WinterCame { .. } => 33,
        EventKind::WinterEnded { .. } => 34,
        EventKind::CustomChanged { .. } => 35,
        EventKind::CaravanSent { .. } => 36,
        EventKind::CaravanSold { .. } => 37,
        EventKind::CaravanHome { .. } => 38,
        EventKind::SetOut { .. } => 39,
        EventKind::Settled { .. } => 40,
        EventKind::TurnedAway { .. } => 41,
        EventKind::WayShown { .. } => 42,
    };
    KINDS[index]
}

fn events(
    sim: &Sim,
    last: usize,
    kind: Option<&str>,
    person: Option<PersonId>,
) -> Result<String, String> {
    let world = sim.world();
    let wanted = |id: &EventId| {
        kind.is_none_or(|k| {
            world
                .events
                .get(*id)
                .is_some_and(|e| kind_name(&e.kind) == k)
        })
    };
    let mut ids: Vec<EventId> = match person {
        Some(p) if p.index() >= world.people.len() => {
            return Err(format!("there is no person {p}"));
        }
        Some(p) => {
            let history = world.events.history(p).iter().copied();
            history.rev().filter(wanted).take(last).collect()
        }
        None => {
            let all = world.events.iter().rev().map(|e| e.id);
            all.filter(wanted).take(last).collect()
        }
    };
    ids.reverse();
    Ok(ids
        .into_iter()
        .map(|id| narrate::line(world, id) + "\n")
        .collect())
}

fn subject(world: &World, question: Question) -> Result<EventId, String> {
    let latest = |matches: fn(&EventKind) -> bool| {
        let mut newest_first = world.events.iter().rev();
        newest_first.find(|e| matches(&e.kind)).map(|e| e.id)
    };
    match question {
        Question::Event(id) => world
            .events
            .get(id)
            .map(|e| e.id)
            .ok_or_else(|| format!("there is no event {id}")),
        Question::Death => {
            latest(|k| matches!(k, EventKind::Died { reason, .. } if hunger_killed(*reason)))
                .ok_or_else(|| "nobody has died of hunger or weakness in this branch".into())
        }
        Question::Migration => latest(|k| matches!(k, EventKind::Left { .. }))
            .ok_or_else(|| "nobody has left from hunger or lack of work in this branch".into()),
        Question::Custom => Err("ask for one event at a time".into()),
    }
}

/// Each custom in force with what led to it.
fn why_customs(world: &World, full: bool) -> String {
    let mut out = String::new();
    for kind in CustomKind::ALL {
        let custom = world.customs.get(kind);
        let _ = writeln!(
            out,
            "{}: the village {} ({})",
            kind.name(),
            custom.form.practice(),
            since(custom)
        );
        out += &if full {
            why_tree(world, custom.event)
        } else {
            chain_lines(
                world,
                &world
                    .events
                    .chain_to_origin(custom.event)
                    .unwrap_or_default(),
            )
        };
    }
    out
}

fn chain_lines(world: &World, chain: &[EventId]) -> String {
    let mut out = String::new();
    for (n, step) in chain.iter().enumerate() {
        let joint = if n == 0 { "" } else { "because " };
        let _ = writeln!(out, "{joint}{}", narrate::line(world, *step));
    }
    out
}

fn why(world: &World, question: Question, full: bool) -> Result<String, String> {
    if matches!(question, Question::Custom) {
        return Ok(why_customs(world, full));
    }
    let id = subject(world, question)?;
    if full {
        return Ok(why_tree(world, id));
    }
    let Some(chain) = world.events.chain_to_outside_force(id) else {
        return Ok(format!(
            "no chain from {id} leads to weather or a command; everything that led to it:\n{}",
            why_tree(world, id)
        ));
    };
    Ok(chain_lines(world, &chain))
}

fn why_tree(world: &World, id: EventId) -> String {
    let steps = world.events.why(id);
    let mut out = String::new();
    for step in steps.iter().take(WHY_LINES) {
        let again = if step.repeated {
            " (explained above)"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "{:indent$}{}{again}",
            "",
            narrate::line(world, step.event),
            indent = 2 * step.depth
        );
    }
    if steps.len() > WHY_LINES {
        let _ = writeln!(out, "... {} more lines left out", steps.len() - WHY_LINES);
    }
    out
}

// ---- diff ------------------------------------------------------------------

/// The state of one branch at the end of a year, with departures and deaths
/// counted from the split.
#[derive(Clone, Copy, Default)]
struct Side {
    residents: i64,
    granary_grams: i64,
    price: i64,
    left: i64,
    deaths: i64,
}

struct DiffYear {
    year: i64,
    a: Side,
    b: Side,
}

fn yearly(rows: &[DiffRow]) -> Vec<DiffYear> {
    let mut years: Vec<DiffYear> = Vec::new();
    let (mut a, mut b) = (Side::default(), Side::default());
    for row in rows {
        for (side, month) in [(&mut a, row.a), (&mut b, row.b)] {
            side.residents = month.residents.into();
            side.granary_grams = month.granary_grams;
            side.price = month.price;
            side.left += i64::from(month.left);
            side.deaths += i64::from(month.deaths);
        }
        // A month closing on new year's midnight belongs to the old year.
        let year = Date::at(row.tick - 1).year;
        if years.last().is_some_and(|y| y.year == year) {
            years.pop();
        }
        years.push(DiffYear { year, a, b });
    }
    years
}

fn diff(file: &Path, a: &str, b: &str) -> Result<String, String> {
    let archive = read(file)?;
    let diff = archive.diff(a, b).map_err(|e| explain(e, file))?;
    let mut out = String::new();
    for name in [a, b] {
        let Some(branch) = archive.branches.get(name) else {
            return Err(explain(SaveError::NoSuchBranch(name.into()), file));
        };
        let _ = match &branch.parent {
            Some(parent) => writeln!(
                out,
                "{name}: branched from {parent} at {}",
                Date::at(branch.branched_at)
            ),
            None => writeln!(out, "{name}: the trunk"),
        };
    }
    let _ = writeln!(out, "split: {}", Date::at(diff.split_at));

    let years = yearly(&diff.rows);
    let Some(end) = years.last() else {
        let _ = writeln!(
            out,
            "verdict: nothing to compare yet; run both branches past the split"
        );
        return Ok(out);
    };
    let _ = writeln!(out, "columns: {a}, {b}, difference ({b} minus {a})");
    let _ = writeln!(
        out,
        "year  {:<22}{:<25}{:<19}{:<19}deaths",
        "residents", "granary t", "price", "left"
    );
    for y in &years {
        let (ta, tb) = (tonnes(y.a.granary_grams), tonnes(y.b.granary_grams));
        let _ = writeln!(
            out,
            "{:>4}  {}{ta:>7.1}{tb:>7.1}{:>+8.1}   {}{}{}",
            y.year,
            triple(y.a.residents, y.b.residents, 6),
            tb - ta,
            triple(y.a.price, y.b.price, 5),
            triple(y.a.left, y.b.left, 5),
            triple(y.a.deaths, y.b.deaths, 5).trim_end()
        );
    }
    out += &customs_apart(&archive, a, b);
    let _ = writeln!(out, "{}", verdict(a, b, end, &diff.rows));
    Ok(out)
}

/// The customs that two branches do not share now.
fn customs_apart(archive: &Archive, a: &str, b: &str) -> String {
    let customs = |name| &archive.branches[name].world.customs;
    let mut out = String::new();
    for kind in CustomKind::ALL {
        let (of_a, of_b) = (customs(a).get(kind), customs(b).get(kind));
        if of_a.form != of_b.form {
            for (name, custom) in [(a, of_a), (b, of_b)] {
                let _ = writeln!(
                    out,
                    "{}: {name} {} ({})",
                    kind.name(),
                    custom.form.practice(),
                    since(custom)
                );
            }
        }
    }
    if out.is_empty() {
        out = "customs: the same in both\n".into();
    }
    out
}

fn triple(a: i64, b: i64, width: usize) -> String {
    format!("{a:>width$}{b:>width$}{:>+width$}    ", b - a)
}

fn verdict(a: &str, b: &str, end: &DiffYear, rows: &[DiffRow]) -> String {
    if rows.iter().all(|r| r.a == r.b) {
        return format!("verdict: {a} and {b} have not diverged");
    }
    format!(
        "verdict: by year {}, {b} differs from {a} by {:+} residents, {:+.1} t of grain, \
         {:+} departed and {:+} dead",
        end.year,
        end.b.residents - end.a.residents,
        tonnes(end.b.granary_grams - end.a.granary_grams),
        end.b.left - end.a.left,
        end.b.deaths - end.a.deaths
    )
}

// ---- bench -----------------------------------------------------------------

fn bench(years: i64, seed: u64, land: Homeland) -> Report {
    let mut sim = Sim::found(land, seed);
    let started = Instant::now();
    sim.advance_years(years);
    let wall = started.elapsed().as_secs_f64();
    let limit = BENCH_LIMIT_S_PER_CENTURY * years as f64 / 100.0;
    let passed = wall < limit;
    let build = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let text = format!(
        "homeland: {land}\n\
         years: {years}\n\
         wall time: {wall:.2} s\n\
         sim years per second: {:.1}\n\
         CPU: {}\n\
         build: {build}\n\
         state hash: {}\n\
         {}: limit {limit:.1} s ({BENCH_LIMIT_S_PER_CENTURY} s per 100 years)\n",
        years as f64 / wall.max(f64::EPSILON),
        cpu_model().unwrap_or_else(|| "unknown".into()),
        sim.hash(),
        if passed { "PASS" } else { "FAIL" }
    );
    Report { text, passed }
}

fn cpu_model() -> Option<String> {
    let info = std::fs::read_to_string("/proc/cpuinfo").ok()?;
    let line = info.lines().find(|l| l.starts_with("model name"))?;
    Some(line.split_once(':')?.1.trim().to_string())
}
