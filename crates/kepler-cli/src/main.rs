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

mod life;
mod realm;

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
use kepler_sim::gods::{God, Gods};
use kepler_sim::ledger::Food;
use kepler_sim::people::Status;
use kepler_sim::save::{
    Archive, Archives, Diff, DiffRow, SaveError, Saved, TRUNK, Timeline, VERSION,
};
use kepler_sim::tales::{TaleId, descent};
use kepler_sim::works::{SOUND, Stage};
use kepler_sim::{
    Bonds, Command, EventId, EventKind, Far, Homeland, PersonId, Realm, Roads, Sim, WithGods,
    WithMyths, World, narrate, stories,
};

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

const KINDS: [&str; 105] = [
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
    "settlers-came",
    "fell-ill",
    "recovered",
    "idea-came",
    "work-begun",
    "work-finished",
    "work-worn",
    "work-mended",
    "work-ruined",
    "lightning-struck",
    "house-burned",
    "house-rebuilt",
    "store-burned",
    "healed",
    "god-came",
    "power-paid",
    "power-refused",
    "rival-deed",
    "prayed",
    "thanked",
    "offering-made",
    "credited",
    "came-to-believe",
    "lost-faith",
    "village-faith-turned",
    "shrine-begun",
    "shrine-finished",
    "shrine-worn",
    "shrine-ruined",
    "feast-held",
    "god-forgotten",
    "food-shared",
    "food-refused",
    "sheltered",
    "befriended",
    "fell-in-love",
    "fell-out",
    "feud-began",
    "feud-taken-up",
    "feud-ended",
    "idea-passed-over",
    "tale-born",
    "tale-made-up",
    "tale-heard",
    "tale-changed",
    "tales-merged",
    "tale-taught",
    "teaching-renewed",
    "teaching-split",
    "tale-forgotten",
    "ruin-found",
    "life-taken",
    "life-left",
    "life-handed-on",
    "line-ended",
    "chosen",
    "kept-company",
    "command-refused",
    "dream-passed-over",
    "answered",
    "trade-taken",
    "custom-kept",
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
        /// The homeland, valley, desert, woods or snow, or all of them.
        #[arg(long, default_value = "valley")]
        land: Lands,
        /// Whether roads join all lands: open or closed.
        #[arg(long)]
        roads: Option<Roads>,
        /// Whether people change their customs: living or fixed.
        #[arg(long, default_value_t)]
        customs: Tradition,
        /// Whether powers cost favour that belief brings, and a rival god wants it
        /// too: on or off.
        #[arg(long, default_value_t)]
        gods: WithGods,
        /// Whether people have ties: friends, lovers, grudges and feuds.
        #[arg(long, default_value_t)]
        ties: Bonds,
        /// Whether villages tell stories of their past, and a life can be lived there.
        #[arg(long, default_value_t)]
        myths: WithMyths,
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
    /// Intervene: drought <years>, cold <years>, fair <years>, rain <mm>,
    /// gift-grain <tonnes>, open-stores <months>, gift-money <pounds>,
    /// settlers <households>, fever <1 to 3>, strike <home:12, work:0 or store>,
    /// heal <person>, inspire <person> <work> or dream <person> <story> <doer, hero,
    /// number, when, place or lesson>.
    Do {
        what: Intervention,
        /// The number, what to strike, or who and which work, or story and what in it.
        #[arg(required = true, num_args = 1..=3)]
        on: Vec<String>,
        /// Where, in a world of all lands.
        #[arg(long)]
        land: Option<Homeland>,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// Step down and live the life of a villager.
    Live {
        person: PersonId,
        /// Where, in a world of all lands.
        #[arg(long)]
        land: Option<Homeland>,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// Decide something in the life that is lived, in the words of `evening`.
    Choose {
        #[arg(required = true, num_args = 1..=3)]
        choice: Vec<String>,
        #[arg(long)]
        land: Option<Homeland>,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// Be a god again.
    LeaveLife {
        #[arg(long)]
        land: Option<Homeland>,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// What the one whose life is lived knows, whom they stand beside of an evening and
    /// what they can decide.
    Evening {
        /// Let time pass until the next evening first.
        #[arg(long)]
        next: bool,
        #[arg(long)]
        land: Option<Homeland>,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// What became of a choice, the most lasting first; or every choice of the lives
    /// that are over.
    Became {
        /// The event of the choice.
        choice: Option<EventId>,
        #[arg(long, default_value_t = 10)]
        first: usize,
        #[arg(long)]
        land: Option<Homeland>,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// The world as it is now.
    Status {
        /// One land of a world of all lands.
        #[arg(long)]
        land: Option<Homeland>,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// Every change of a custom, oldest first.
    Customs {
        /// One land of a world of all lands.
        #[arg(long)]
        land: Option<Homeland>,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// What stands, is being built or lies in ruins, and whose idea it was.
    Works {
        /// One land of a world of all lands.
        #[arg(long)]
        land: Option<Homeland>,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// The stories of the people, the most remarkable first; or one life.
    Stories {
        #[arg(long, default_value_t = 10)]
        first: usize,
        /// The life and the ties of one person.
        #[arg(long)]
        person: Option<PersonId>,
        /// One land of a world of all lands.
        #[arg(long)]
        land: Option<Homeland>,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// What a village tells of its past, what that goes back to and how it changed.
    Tales {
        /// One land of a world of all lands.
        #[arg(long)]
        land: Option<Homeland>,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// The gods: their favour, who believes in them and their shrines.
    Faith {
        /// One land of a world of all lands.
        #[arg(long)]
        land: Option<Homeland>,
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
        /// One land of a world of all lands.
        #[arg(long)]
        land: Option<Homeland>,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// Why did it happen? Takes an event id, `death`, `migration` or `custom`. In a
    /// world of all lands an event is named with its land, `woods:e123`.
    Why {
        what: Question,
        /// One land of a world of all lands.
        #[arg(long)]
        land: Option<Homeland>,
        /// The whole cause graph, not just one chain.
        #[arg(long)]
        full: bool,
        #[arg(long, default_value = TRUNK)]
        branch: String,
    },
    /// What is under way between the lands.
    Road {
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
        /// The event of a choice: from the morning of that day, to live it otherwise.
        #[arg(long, conflicts_with = "at_year")]
        at_choice: Option<EventId>,
        /// Where the choice was made, in a world of all lands.
        #[arg(long, requires = "at_choice")]
        land: Option<Homeland>,
    },
    /// Compare two branches.
    Diff {
        a: String,
        b: String,
        /// One land of a world of all lands.
        #[arg(long)]
        land: Option<Homeland>,
    },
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
        /// The homeland, or all of them.
        #[arg(long, default_value = "valley")]
        land: Lands,
    },
}

/// What a world is founded of.
#[derive(Clone, Copy)]
enum Lands {
    One(Homeland),
    All,
}

impl std::str::FromStr for Lands {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        if s == ALL {
            return Ok(Self::All);
        }
        let one = s.parse().map(Self::One);
        one.map_err(|e: String| format!("{e}, or all"))
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Intervention {
    Drought,
    Rain,
    GiftGrain,
    Cold,
    Fair,
    OpenStores,
    GiftMoney,
    Settlers,
    Fever,
    Strike,
    Heal,
    Inspire,
    Dream,
}

#[derive(Clone, Copy)]
enum Question {
    Event(EventId),
    Far(Far),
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
            _ if s.contains(':') => s.parse().map(Self::Far),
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
        | Action::Live { .. }
        | Action::Choose { .. }
        | Action::LeaveLife { .. }
        | Action::Evening { next: true, .. }
        | Action::Branch { .. }
        | Action::Load { .. } => Some(Lock::take(file)?),
        Action::Save { to } => Some(Lock::take(to)?),
        Action::Status { .. }
        | Action::Evening { .. }
        | Action::Became { .. }
        | Action::Customs { .. }
        | Action::Works { .. }
        | Action::Faith { .. }
        | Action::Stories { .. }
        | Action::Tales { .. }
        | Action::Events { .. }
        | Action::Why { .. }
        | Action::Road { .. }
        | Action::Diff { .. }
        | Action::Bench { .. } => None,
    };
    let text = match &cli.action {
        Action::New {
            seed,
            land,
            roads,
            customs,
            gods,
            ties,
            myths,
            force,
        } => {
            if !force && file.exists() {
                return Err(format!(
                    "{} already exists; pass --force to overwrite it",
                    file.display()
                ));
            }
            match (land, roads) {
                (Lands::All, roads) => {
                    let roads = roads.unwrap_or_default();
                    realm::found(file, *seed, *customs, roads, *gods, *ties, *myths)?
                }
                (Lands::One(land), None) => {
                    found(file, *seed, *land, *customs, *gods, *ties, *myths)?
                }
                (Lands::One(_), Some(_)) => {
                    return Err("one land has no roads; pass --land all".into());
                }
            }
        }
        Action::Run {
            years,
            days,
            branch,
        } => {
            if years.is_none() && days.is_none() {
                return Err("say how long to run with --years or --days".into());
            }
            let span = years.unwrap_or(0) * YEAR + days.unwrap_or(0) * DAY;
            match read(file)? {
                Saved::Land(archive) => run(archive, file, branch, span)?,
                Saved::Realm(archive) => realm::run(archive, file, branch, span)?,
            }
        }
        Action::Do {
            what,
            on,
            land,
            branch,
        } => order(file, branch, ordered(*what, on)?, *land)?,
        Action::Live {
            person,
            land,
            branch,
        } => order(file, branch, Command::Live { person: *person }, *land)?,
        Action::Choose {
            choice,
            land,
            branch,
        } => {
            let choice = choice.join(" ").parse()?;
            order(file, branch, Command::Choose { choice }, *land)?
        }
        Action::LeaveLife { land, branch } => order(file, branch, Command::LeaveLife, *land)?,
        Action::Evening { next, land, branch } => {
            let head = if *next {
                life::advance(file, branch, *land)?
            } else {
                Head::read(file, branch)?
            };
            life::evening(head.lived(*land)?)
        }
        Action::Became {
            choice,
            first,
            land,
            branch,
        } => {
            let head = Head::read(file, branch)?;
            match (head.pick(*land)?, choice) {
                (Asked::Realm(_), _) => return Err(realm::NAME_A_LAND.into()),
                (Asked::Land(world), Some(choice)) => life::became(world, *choice, *first)?,
                (Asked::Land(world), None) => life::choices(world),
            }
        }
        Action::Works { land, branch } => {
            let head = Head::read(file, branch)?;
            match head.pick(*land)? {
                Asked::Land(world) => works(world),
                Asked::Realm(realm) => realm::works(realm),
            }
        }
        Action::Stories {
            first,
            person,
            land,
            branch,
        } => {
            let head = Head::read(file, branch)?;
            match (head.pick(*land)?, person) {
                (Asked::Land(world), None) => told_stories(world, *first),
                (Asked::Land(world), Some(person)) => told_life(world, *person)?,
                (Asked::Realm(realm), None) => realm::stories(realm, *first),
                (Asked::Realm(_), Some(_)) => return Err(realm::NAME_A_LAND.into()),
            }
        }
        Action::Tales { land, branch } => {
            let head = Head::read(file, branch)?;
            match head.pick(*land)? {
                Asked::Land(world) => told_tales(std::slice::from_ref(world), world),
                Asked::Realm(realm) => realm::tales(realm),
            }
        }
        Action::Faith { land, branch } => {
            let head = Head::read(file, branch)?;
            match head.pick(*land)? {
                Asked::Land(world) => faith(world),
                Asked::Realm(realm) => realm::faith(realm),
            }
        }
        Action::Status { land, branch } => {
            let head = Head::read(file, branch)?;
            match head.pick(*land)? {
                Asked::Land(world) => status(world),
                Asked::Realm(realm) => realm::status(realm),
            }
        }
        Action::Customs { land, branch } => {
            let head = Head::read(file, branch)?;
            match head.pick(*land)? {
                Asked::Land(world) => changes(world),
                Asked::Realm(realm) => realm::customs(realm),
            }
        }
        Action::Events {
            last,
            kind,
            person,
            land,
            branch,
        } => {
            let head = Head::read(file, branch)?;
            let kind = kind.as_deref();
            match (head.pick(*land)?, person) {
                (Asked::Land(world), _) => events(world, *last, kind, *person)?,
                (Asked::Realm(realm), None) => realm::events(realm, *last, kind),
                (Asked::Realm(_), Some(_)) => return Err(realm::NAME_A_LAND.into()),
            }
        }
        Action::Why {
            what,
            land,
            full,
            branch,
        } => match Head::read(file, branch)? {
            Head::Realm(realm) => realm::why(&realm, *land, *what, *full)?,
            Head::Land(sim) => {
                is_of(sim.world(), *land)?;
                why(sim.world(), *what, *full)?
            }
        },
        Action::Road { branch } => match Head::read(file, branch)? {
            Head::Realm(realm) => realm::road(&realm),
            Head::Land(_) => return Err("a world of one land has no roads".into()),
        },
        Action::Branch {
            name,
            from,
            at_year,
            at_choice,
            land,
        } => {
            let mut at = at_year.map(|y| y * YEAR);
            check_name(name)?;
            if let Some(choice) = at_choice {
                let head = Head::read(file, from)?;
                match head.pick(*land)? {
                    Asked::Land(world) => at = Some(life::day_of(world, *choice)?),
                    Asked::Realm(_) => return Err(realm::NAME_A_LAND.into()),
                }
            }
            match read(file)? {
                Saved::Land(archive) => branch(archive, file, from, name, at)?,
                Saved::Realm(archive) => branch(archive, file, from, name, at)?,
            }
        }
        Action::Diff { a, b, land } => match read(file)? {
            Saved::Land(archive) => {
                let diff = archive.diff(a, b).map_err(|e| explain(e, file))?;
                is_of(&archive.branches[a].world, *land)?;
                told_diff(&archive, |world| world, &diff, a, b)
            }
            Saved::Realm(archive) => realm::diff(&archive, file, a, b, *land)?,
        },
        Action::Save { to } => {
            let saved = read(file)?;
            saved.write(to).map_err(|e| explain(e, to))?;
            format!("saved {} to {}\n", file.display(), to.display())
        }
        Action::Load { from } => {
            // Reading validates, so a bad file never replaces a good one.
            let saved = read(from)?;
            saved.write(file).map_err(|e| explain(e, file))?;
            format!("loaded {} into {}\n", from.display(), file.display())
        }
        Action::Bench { years, seed, land } => {
            return Ok(match land {
                Lands::One(land) => bench(*years, *seed, *land),
                Lands::All => realm::bench(*years, *seed),
            });
        }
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
        SaveError::OlderRules => format!("{path}: {error}"),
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

fn read(path: &Path) -> Result<Saved, String> {
    Saved::read(path).map_err(|e| explain(e, path))
}

fn write<W: Timeline>(archive: &Archives<W>, path: &Path) -> Result<(), String> {
    archive.write(path).map_err(|e| explain(e, path))
}

/// Where a branch has got to.
enum Head {
    Land(Box<Sim>),
    Realm(Box<Realm>),
}

/// What a question is about.
enum Asked<'a> {
    Land(&'a World),
    Realm(&'a Realm),
}

impl Head {
    fn read(path: &Path, branch: &str) -> Result<Self, String> {
        let head = match read(path)? {
            Saved::Land(archive) => archive.sim(branch).map(|s| Self::Land(Box::new(s))),
            Saved::Realm(archive) => archive.sim(branch).map(|r| Self::Realm(Box::new(r))),
        };
        head.map_err(|e| explain(e, path))
    }

    /// The land that is asked for, or else the one where a life is lived.
    fn lived(&self, land: Option<Homeland>) -> Result<&World, String> {
        match self.pick(land)? {
            Asked::Land(world) => Ok(world),
            Asked::Realm(realm) => life::land_of(realm).ok_or(realm::NAME_A_LAND.into()),
        }
    }

    /// The land that is asked for, or else the whole.
    fn pick(&self, land: Option<Homeland>) -> Result<Asked<'_>, String> {
        match (self, land) {
            (Self::Realm(realm), None) => Ok(Asked::Realm(realm)),
            (Self::Realm(realm), Some(land)) => Ok(Asked::Land(realm.land(land))),
            (Self::Land(sim), _) => {
                is_of(sim.world(), land)?;
                Ok(Asked::Land(sim.world()))
            }
        }
    }
}

/// A world of one land may be asked for by that name only.
fn is_of(world: &World, land: Option<Homeland>) -> Result<(), String> {
    if land.is_some_and(|l| l != world.homeland) {
        return Err(format!("this world is {} alone", world.homeland));
    }
    Ok(())
}

// ---- new, run, do, branch --------------------------------------------------

fn found(
    file: &Path,
    seed: u64,
    land: Homeland,
    customs: Tradition,
    gods: WithGods,
    ties: Bonds,
    myths: WithMyths,
) -> Result<String, String> {
    let sim = Sim::found_among(land, seed, customs, gods);
    let sim = sim.with_ties(ties).with_myths(myths);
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
#[derive(Default)]
struct YearRow {
    year: i64,
    residents: usize,
    births: usize,
    deaths: usize,
    starved: usize,
    left: usize,
    arrived: usize,
    /// People who came over the road, back home included.
    moved: usize,
    caravans: usize,
    harvest_grams: i64,
    granary_grams: i64,
    price: i64,
}

impl YearRow {
    /// Sums up the events of `world` from number `before` on. Deaths beyond the
    /// valley (`approximate`) are not counted.
    fn of(world: &World, before: usize) -> Self {
        let mut row = Self {
            year: Date::at(world.tick - 1).year,
            residents: world.residents.len(),
            granary_grams: world.food.balance(Food::Granary),
            price: world.economy.price,
            ..Self::default()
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
                EventKind::Settled { .. } => row.moved += event.people.len(),
                EventKind::CaravanSent { .. } => row.caravans += 1,
                EventKind::HarvestDone { grams, .. } => row.harvest_grams += grams,
                _ => {}
            }
        }
        row
    }

    /// Count what happened in another land in the same year.
    fn add(&mut self, other: &Self) {
        self.births += other.births;
        self.deaths += other.deaths;
        self.starved += other.starved;
        self.left += other.left;
        self.arrived += other.arrived;
        self.moved += other.moved;
        self.caravans += other.caravans;
    }
}

/// Advance by at most a year and summarise the events of that span.
fn advance_year(sim: &mut Sim, ticks: Tick) -> YearRow {
    let before = sim.world().events.len();
    sim.advance(ticks);
    YearRow::of(sim.world(), before)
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

/// The branches that `--branch` asks for.
fn asked<W>(archive: &Archives<W>, branch: &str) -> Vec<String> {
    if branch == ALL {
        archive.branches.keys().cloned().collect()
    } else {
        vec![branch.to_string()]
    }
}

fn run(mut archive: Archive, file: &Path, branch: &str, span: Tick) -> Result<String, String> {
    let names = asked(&archive, branch);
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

fn order(
    file: &Path,
    branch: &str,
    command: Command,
    land: Option<Homeland>,
) -> Result<String, String> {
    command.check()?;
    let mut archive = match read(file)? {
        Saved::Land(archive) => archive,
        Saved::Realm(archive) => return realm::order(archive, file, branch, command, land),
    };
    let mut sim = archive.sim(branch).map_err(|e| explain(e, file))?;
    is_of(sim.world(), land)?;
    let event = sim.apply(command);
    let told: String = followed(sim.world(), command, event)
        .map(|id| narrate::line(sim.world(), id) + "\n")
        .collect();
    archive.put(branch, sim).map_err(|e| explain(e, file))?;
    write(&archive, file)?;
    Ok(told)
}

/// The command that `do` was asked for.
fn ordered(what: Intervention, on: &[String]) -> Result<Command, String> {
    let name = what.to_possible_value();
    let name = name.as_ref().map_or("do", |v| v.get_name());
    let one = |wanted: &str| match on {
        [only] => Ok(only.as_str()),
        _ => Err(format!("{name} takes {wanted}, not '{}'", on.join(" "))),
    };
    let amount = || {
        let given = one("one whole number")?;
        let number = given.parse::<u32>();
        number.map_err(|_| format!("{name} takes one whole number, not '{given}'"))
    };
    let person = |given: &str| {
        let person = given.parse::<PersonId>();
        person.map_err(|_| format!("'{given}' is not a person; name one like p17"))
    };
    Ok(match what {
        Intervention::Drought => Command::Drought { years: amount()? },
        Intervention::Rain => Command::Rain { mm: amount()? },
        Intervention::GiftGrain => Command::GiftGrain { tons: amount()? },
        Intervention::Cold => Command::Cold { years: amount()? },
        Intervention::Fair => Command::Fair { years: amount()? },
        Intervention::OpenStores => Command::OpenStores { months: amount()? },
        Intervention::GiftMoney => Command::GiftMoney { pounds: amount()? },
        Intervention::Settlers => Command::Settlers {
            households: amount()?,
        },
        Intervention::Fever => Command::Fever {
            severity: amount()?,
        },
        Intervention::Strike => Command::Strike {
            at: one("home:<plot>, work:<number> or store")?.parse()?,
        },
        Intervention::Heal => Command::Heal {
            person: person(one("one person")?)?,
        },
        Intervention::Inspire => match on {
            [who, work] => Command::Inspire {
                person: person(who)?,
                work: work
                    .parse()
                    .map_err(|e: String| format!("'{work}' is not a work; {e}"))?,
            },
            _ => {
                return Err(format!(
                    "inspire takes a person and a work, like p17 mill, not '{}'",
                    on.join(" ")
                ));
            }
        },
        Intervention::Dream => match on {
            [who, tale, slot] => Command::Dream {
                person: person(who)?,
                tale: tale
                    .parse()
                    .map_err(|e: String| format!("'{tale}' is not a story; {e}"))?,
                slot: slot
                    .parse()
                    .map_err(|e: String| format!("'{slot}' is no part of a story; {e}"))?,
            },
            _ => {
                return Err(format!(
                    "dream takes a person, a story and a part of it, like p17 valley:t3 doer, \
                     not '{}'",
                    on.join(" ")
                ));
            }
        },
    })
}

/// The order itself and, for one that is pointed at something, what came of it
/// at once. For any other the life that it ended.
fn followed(world: &World, command: Command, event: EventId) -> impl Iterator<Item = EventId> {
    let pointed = matches!(
        command,
        Command::Strike { .. }
            | Command::Heal { .. }
            | Command::Inspire { .. }
            | Command::Dream { .. }
            | Command::Live { .. }
            | Command::Choose { .. }
            | Command::LeaveLife
    );
    let after = world.events.iter().skip(event.index());
    let told =
        after.filter(move |e| pointed || e.id == event || matches!(e.kind, EventKind::LifeLeft));
    told.map(|e| e.id)
}

fn check_name(name: &str) -> Result<(), String> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if name == ALL || !(1..=MAX_BRANCH_NAME).contains(&name.len()) || !name.chars().all(allowed) {
        return Err(format!(
            "'{}' cannot be a branch name; use 1 to {MAX_BRANCH_NAME} letters, digits, '-' or \
             '_', but not '{ALL}'",
            name.escape_debug()
        ));
    }
    Ok(())
}

fn branch<W: Timeline>(
    mut archive: Archives<W>,
    file: &Path,
    from: &str,
    name: &str,
    at: Option<Tick>,
) -> Result<String, String> {
    archive
        .branch(from, name, at)
        .map_err(|e| explain(e, file))?;
    let at = archive.branches[name].world.tick();
    write(&archive, file)?;
    Ok(format!(
        "branched '{name}' from '{from}' at {}\n",
        Date::at(at)
    ))
}

// ---- status, events, why ---------------------------------------------------

fn status(w: &World) -> String {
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
    let stores = w.powers.open_stores.iter().filter(|o| o.until > w.tick);
    let stores = stores.map(|o| o.until).max();
    let open = stores.map_or(String::new(), |until| {
        format!(", open to the poor until {}", Date::at(until))
    });
    let ill = w.powers.ill.len();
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
                "{} days, {:.1} t ({:?}){open}",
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
                "{hungry} hungry, {weak} weakened, {ill} ill, {short} households short of food, \
                 {workless} without work"
            ),
        ),
        ("customs", w.customs.tradition.to_string()),
        ("ledger audit", audit),
        ("state hash", w.hash().to_string()),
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
    let gods = w.gods.iter().flat_map(|gods| {
        let told = |f: &dyn Fn(God) -> String| {
            let each = God::ALL.map(|god| format!("{god} {}", f(god)));
            each.join(", ")
        };
        [
            ("favour", told(&|god| gods.of(god).held().to_string())),
            ("believers", told(&|god| gods.believers(god).to_string())),
        ]
    });
    lines.splice(after_customs..after_customs, held.into_iter().chain(gods));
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

/// What stands, is being built and lies in ruins, the idea that waits and the
/// houses that burned.
fn works(w: &World) -> String {
    let named = |p: PersonId| {
        let person = w.people.get(p.index());
        person.map_or(format!("{p}"), |x| format!("{} ({p})", x.name()))
    };
    let mut out = String::new();
    for (index, work) in w.works.built.iter().enumerate() {
        let state = match work.stage {
            Stage::Building => format!("being built, {} % done", work.progress() / 10),
            Stage::Standing if work.condition < SOUND => {
                format!("standing but worn, {} % sound", work.condition / 10)
            }
            Stage::Standing => format!("standing, {} % sound", work.condition / 10),
            Stage::Ruined => "in ruins".to_string(),
        };
        let nth = match work.kind.most() {
            1 => String::new(),
            _ => format!(" {}", work.nth + 1),
        };
        let whose = work
            .champion
            .map_or(String::new(), |p| format!(", the idea of {}", named(p)));
        let _ = writeln!(
            out,
            "work:{index}  {}{nth}: {state} since {}{whose}",
            work.kind.title(),
            Date::at(work.since)
        );
    }
    if let Some(idea) = w.works.idea {
        let _ = writeln!(
            out,
            "wanted: a {}, the idea of {} since {}",
            idea.kind.title(),
            named(idea.person),
            Date::at(idea.since)
        );
    }
    for burnt in &w.works.burnt {
        let home = w.last_holder(burnt.plot).map(|h| w.household(h));
        let whose = home.map_or(String::new(), |h| {
            format!(" of the {} household", h.surname)
        });
        let since = w.events.get(burnt.event).map_or(w.tick, |e| e.tick);
        let _ = writeln!(
            out,
            "home:{}  the house{whose}: burnt since {}",
            burnt.plot,
            Date::at(since)
        );
    }
    match (out.is_empty(), w.customs.tradition) {
        (false, _) => out,
        (true, Tradition::Living) => "nothing has been built and nothing is wanted yet\n".into(),
        (true, Tradition::Fixed) => "where the ways are fixed nothing but houses is built\n".into(),
    }
}

/// Each god with what it has here.
fn faith(w: &World) -> String {
    let Some(gods) = &w.gods else {
        return "this world was founded without gods\n".into();
    };
    God::ALL.map(|god| god_told(w, gods, god)).concat()
}

fn god_told(w: &World, gods: &Gods, god: God) -> String {
    let standing = gods.of(god);
    let (trust, fear) = gods.mean(god);
    let mut out = format!(
        "{god}: {} favour, {} of {} people believe, trust {:.1} %, fear {:.1} %\n",
        standing.held(),
        gods.believers(god),
        w.residents.len(),
        f64::from(trust) / 10.0,
        f64::from(fear) / 10.0
    );
    if let Some(event) = standing.lost {
        let _ = writeln!(out, "  lost: {}", narrate::line(w, event));
    }
    let shrines = gods.shrines.iter().enumerate();
    let mut shrines = shrines.filter(|(_, s)| s.god == god).peekable();
    if shrines.peek().is_none() {
        out += "  no shrine\n";
    }
    for (index, shrine) in shrines {
        let state = match shrine.stage {
            Stage::Building => format!("being built, {} % done", shrine.progress() / 10),
            Stage::Standing => format!("standing, {} % sound", shrine.condition / 10),
            Stage::Ruined => "in ruins".to_string(),
        };
        let _ = writeln!(
            out,
            "  shrine:{index}  of {}: {state} since {}, last visited {}",
            shrine.built_of.name(),
            Date::at(shrine.since),
            Date::at(shrine.last_visit)
        );
    }
    out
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
        EventKind::SettlersCame { .. } => 43,
        EventKind::FellIll => 44,
        EventKind::Recovered => 45,
        EventKind::IdeaCame { .. } => 46,
        EventKind::WorkBegun { .. } => 47,
        EventKind::WorkFinished { .. } => 48,
        EventKind::WorkWorn { .. } => 49,
        EventKind::WorkMended { .. } => 50,
        EventKind::WorkRuined { .. } => 51,
        EventKind::LightningStruck { .. } => 52,
        EventKind::HouseBurned => 53,
        EventKind::HouseRebuilt => 54,
        EventKind::StoreBurned { .. } => 55,
        EventKind::Healed => 56,
        EventKind::GodCame { .. } => 57,
        EventKind::PowerPaid { .. } => 58,
        EventKind::PowerRefused { .. } => 59,
        EventKind::RivalDeed(_) => 60,
        EventKind::Prayed { .. } => 61,
        EventKind::Thanked { .. } => 62,
        EventKind::OfferingMade { .. } => 63,
        EventKind::Credited { .. } => 64,
        EventKind::CameToBelieve { .. } => 65,
        EventKind::LostFaith { .. } => 66,
        EventKind::VillageFaithTurned { .. } => 67,
        EventKind::ShrineBegun { .. } => 68,
        EventKind::ShrineFinished { .. } => 69,
        EventKind::ShrineWorn { .. } => 70,
        EventKind::ShrineRuined { .. } => 71,
        EventKind::FeastHeld { .. } => 72,
        EventKind::GodForgotten { .. } => 73,
        EventKind::FoodShared { .. } => 74,
        EventKind::FoodRefused => 75,
        EventKind::Sheltered => 76,
        EventKind::Befriended => 77,
        EventKind::FellInLove { .. } => 78,
        EventKind::FellOut => 79,
        EventKind::FeudBegan { .. } => 80,
        EventKind::FeudTakenUp { .. } => 81,
        EventKind::FeudEnded { .. } => 82,
        EventKind::IdeaPassedOver { .. } => 83,
        EventKind::TaleBorn { .. } => 84,
        EventKind::TaleMadeUp { .. } => 85,
        EventKind::TaleHeard { .. } => 86,
        EventKind::TaleChanged { .. } => 87,
        EventKind::TalesMerged { .. } => 88,
        EventKind::TaleTaught { .. } => 89,
        EventKind::TeachingRenewed { .. } => 90,
        EventKind::TeachingSplit { .. } => 91,
        EventKind::TaleForgotten { .. } => 92,
        EventKind::RuinFound { .. } => 93,
        EventKind::LifeTaken => 94,
        EventKind::LifeLeft => 95,
        EventKind::LifeHandedOn { .. } => 96,
        EventKind::LineEnded => 97,
        EventKind::Chosen { .. } => 98,
        EventKind::KeptCompany => 99,
        EventKind::CommandRefused { .. } => 100,
        EventKind::DreamPassedOver { .. } => 101,
        EventKind::Answered { .. } => 102,
        EventKind::TradeTaken { .. } => 103,
        EventKind::CustomKept { .. } => 104,
    };
    KINDS[index]
}

/// Every story a village tells, what it goes back to, and what became of it since.
/// `lands` are those whose logs can be read for that.
fn told_tales(lands: &[World], world: &World) -> String {
    let Some(tales) = &world.tales else {
        return "this world was founded without stories\n".into();
    };
    let mut out = String::new();
    let line = |land: Homeland, event| {
        let land = lands.iter().find(|w| w.homeland == land);
        land.map(|w| narrate::line(w, event))
    };
    for held in &tales.held {
        let Some(tale) = tales.get(held.tale) else {
            continue;
        };
        let id = TaleId {
            home: world.homeland,
            nth: held.tale,
        };
        let known = tales.known_to(world, held.seat) * 100 / world.residents.len().max(1);
        let taught = if held.taught.is_some() {
            ", taught"
        } else {
            ""
        };
        let _ = writeln!(out, "{id}, known to {known} %{taught}");
        let _ = writeln!(out, "  {}", narrate::told(world, tale));
        if let Some(facts) = tales.facts(tale) {
            let root = line(facts.at.land, facts.at.event).unwrap_or("not known here".into());
            let _ = writeln!(out, "  {}, {}: {root}", narrate::root(facts), facts.at.land);
        }
        for (id, tale) in descent(lands, id).into_iter().rev() {
            if let Some(event) = line(id.home, tale.event) {
                let _ = writeln!(out, "    {}: {event}", id.home);
            }
        }
    }
    let _ = writeln!(out, "stories told: {}", tales.held.len());
    out
}

/// Each story with its title, years and events, then what is told of it.
fn told_stories(world: &World, first: usize) -> String {
    let stories = stories::stories(world);
    let mut out = String::new();
    for story in stories.iter().take(first) {
        let years = [story.from, story.until].map(|t| Date::at(t).year);
        let events: Vec<String> = story.events.iter().map(|e| e.to_string()).collect();
        let _ = writeln!(
            out,
            "{}, years {} to {} ({})\n  {}\n",
            story.title,
            years[0],
            years[1],
            events.join(" "),
            story.text()
        );
    }
    let _ = writeln!(out, "stories: {}", stories.len());
    out
}

fn told_life(world: &World, person: PersonId) -> Result<String, String> {
    let Some(who) = world.people.get(person.index()) else {
        return Err(format!("there is no person {person}"));
    };
    let mut out = format!("{} ({person})\n", who.name());
    for sentence in stories::life_of(world, person) {
        let _ = writeln!(out, "  {} {}", sentence.event, sentence.text);
    }
    for felt in stories::ties_of(world, person) {
        let _ = writeln!(out, "  {:+} {}", felt.tie.warmth, felt.text);
    }
    Ok(out)
}

fn events(
    world: &World,
    last: usize,
    kind: Option<&str>,
    person: Option<PersonId>,
) -> Result<String, String> {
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
        Question::Far(far) if far.land == world.homeland => {
            subject(world, Question::Event(far.event))
        }
        Question::Far(_) => Err(format!("this world is {} alone", world.homeland)),
        Question::Custom => Err("ask for one event at a time".into()),
    }
}

fn custom_line(kind: CustomKind, custom: &Custom) -> String {
    let (practice, since) = (custom.form.practice(), since(custom));
    format!("{}: the village {practice} ({since})\n", kind.name())
}

/// Each custom in force with what led to it.
fn why_customs(world: &World, full: bool) -> String {
    let mut out = String::new();
    for kind in CustomKind::ALL {
        let custom = world.customs.get(kind);
        out += &custom_line(kind, custom);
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

/// The comparison of two branches that are known to exist, for one land.
fn told_diff<W>(
    archive: &Archives<W>,
    land: impl Fn(&W) -> &World,
    diff: &Diff,
    a: &str,
    b: &str,
) -> String {
    let mut out = String::new();
    for name in [a, b] {
        let branch = &archive.branches[name];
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
        return out;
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
    let world = |name: &str| land(&archive.branches[name].world);
    out += &customs_apart((a, world(a)), (b, world(b)));
    let _ = writeln!(out, "{}", verdict(a, b, end, &diff.rows));
    out
}

/// The customs that two branches do not share now.
fn customs_apart((a, in_a): (&str, &World), (b, in_b): (&str, &World)) -> String {
    let mut out = String::new();
    for kind in CustomKind::ALL {
        let (of_a, of_b) = (in_a.customs.get(kind), in_b.customs.get(kind));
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
    let hash = sim.hash().to_string();
    timed(&format!("homeland: {land}"), years, wall, &hash)
}

/// The verdict on a run of `years` that took `wall` seconds.
fn timed(what: &str, years: i64, wall: f64, hash: &str) -> Report {
    let limit = BENCH_LIMIT_S_PER_CENTURY * years as f64 / 100.0;
    let passed = wall < limit;
    let build = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let text = format!(
        "{what}\n\
         years: {years}\n\
         wall time: {wall:.2} s\n\
         sim years per second: {:.1}\n\
         CPU: {}\n\
         build: {build}\n\
         state hash: {hash}\n\
         {}: limit {limit:.1} s ({BENCH_LIMIT_S_PER_CENTURY} s per 100 years)\n",
        years as f64 / wall.max(f64::EPSILON),
        cpu_model().unwrap_or_else(|| "unknown".into()),
        if passed { "PASS" } else { "FAIL" }
    );
    Report { text, passed }
}

fn cpu_model() -> Option<String> {
    let info = std::fs::read_to_string("/proc/cpuinfo").ok()?;
    let line = info.lines().find(|l| l.starts_with("model name"))?;
    Some(line.split_once(':')?.1.trim().to_string())
}
