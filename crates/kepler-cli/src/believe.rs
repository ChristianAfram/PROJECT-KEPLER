//! `bench --compare --gods on`: what far villages believe against what people do whom
//! the full model lets believe one by one.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use kepler_sim::clock::{DAY, YEAR};
use kepler_sim::coarse::belief::Wish;
use kepler_sim::coarse::look::Unwatched;
use kepler_sim::coarse::{Counts, log::Told};
use kepler_sim::commands::Mark;
use kepler_sim::customs::Tradition;
use kepler_sim::gods::{BELIEVES, Feeling, God, WithGods, price};
use kepler_sim::world::StoreBand;
use kepler_sim::{Command, EventKind, Homeland, Sim};

use crate::Report;

/// The players of gate B4.
#[path = "../../kepler-sim/tests/players/mod.rs"]
mod players;
use players::Player;

const PLAYERS: [Player; 3] = [Player::Kind, Player::Cruel, Player::Absent];

/// Points of a hundred, and percent of the years until a god is forgotten.
const SHARE_WITHIN: f64 = 10.0;
const YEARS_WITHIN: f64 = 10.0;
/// The first years of each part of a run that is held against its like.
const PARTS: [i64; 5] = [1, 4, 11, 31, 61];

/// Percent of a village that trust and that fear each god, at the end of every year.
type Shares = [[f64; 2]; 2];

#[derive(Default)]
struct Life {
    years: Vec<Shares>,
    /// When each god was forgotten, in years.
    lost: [Option<f64>; 2],
}

/// Seeds 1 to `seeds` of every land for every player, each lived by both models.
pub fn bench(seeds: u32, years: i64, threads: u32) -> Report {
    let lands = Homeland::ALL;
    let each = lands.len() * PLAYERS.len();
    let jobs = seeds as usize * each;
    let next = AtomicUsize::new(0);
    let mut done: Vec<[Life; 2]> = Vec::new();
    done.resize_with(jobs, Default::default);
    let done = Mutex::new(done);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let job = next.fetch_add(1, Ordering::Relaxed);
                    if job >= jobs {
                        break;
                    }
                    let land = lands[job % each / PLAYERS.len()];
                    let player = PLAYERS[job % PLAYERS.len()];
                    let seed = (job / each) as u64 + 1;
                    let both = [
                        full(land, seed, player, years),
                        coarse(land, seed, player, years),
                    ];
                    eprintln!("{land} {seed}, {player:?}: done");
                    done.lock().unwrap_or_else(PoisonError::into_inner)[job] = both;
                }
            });
        }
    });
    let done = done.into_inner().unwrap_or_else(PoisonError::into_inner);

    let mut text = format!(
        "belief in the coarse model against the full one: seeds 1 to {seeds}, {years} years\n\
         percent of a village that believe, full and coarse, by years; +- is the luck of so few\n"
    );
    let (mut met, mut all) = (0, 0);
    for (n, land) in lands.into_iter().enumerate() {
        for (p, player) in PLAYERS.into_iter().enumerate() {
            let runs = || done.iter().skip(n * PLAYERS.len() + p).step_by(each);
            for god in God::ALL {
                for feeling in Feeling::ALL {
                    text += &format!("{land:6} {player:?}, {} of {god}:", feeling.name());
                    for (part, from) in PARTS.into_iter().enumerate() {
                        let to = PARTS
                            .get(part + 1)
                            .map_or(years, |next| (next - 1).min(years));
                        if from > to {
                            break;
                        }
                        let of = |model: usize| {
                            let one = |both: &[Life; 2]| {
                                let years = &both[model].years[from as usize - 1..to as usize];
                                let held = years.iter().map(|y| y[god as usize][feeling as usize]);
                                held.sum::<f64>() / years.len() as f64
                            };
                            mean_and_error(&runs().map(one).collect::<Vec<_>>())
                        };
                        let ([a, e], [b, f]) = (of(0), of(1));
                        let good = (a - b).abs() <= SHARE_WITHIN;
                        (met, all) = (met + i32::from(good), all + 1);
                        let mark = if good { "" } else { " NOT MET" };
                        text += &format!("  {from}-{to} {a:.0} {b:.0} +-{:.0}{mark}", e.hypot(f));
                    }
                    text += "\n";
                }
                let of = |model: usize| -> Vec<f64> {
                    runs()
                        .filter_map(|both| both[model].lost[god as usize])
                        .collect()
                };
                let lost = [of(0), of(1)];
                if lost.iter().all(Vec::is_empty) {
                    continue;
                }
                let [[a, e], [b, f]] = [0, 1].map(|m| mean_and_error(&lost[m]));
                let good = (a - b).abs() <= a * YEARS_WITHIN / 100.0;
                (met, all) = (met + i32::from(good), all + 1);
                text += &format!(
                    "{land:6} {player:?}, {god} forgotten: {} and {} of {seeds}, after {a:.1} and \
                     {b:.1} years +-{:.1} {}\n",
                    lost[0].len(),
                    lost[1].len(),
                    e.hypot(f),
                    if good { "met" } else { "NOT MET" }
                );
            }
        }
    }
    let passed = met == all;
    text += &format!(
        "{}: {met} of {all} shares within {SHARE_WITHIN} points and years within {YEARS_WITHIN} %\n",
        if passed { "met" } else { "NOT MET" }
    );
    Report { text, passed }
}

fn full(land: Homeland, seed: u64, player: Player, years: i64) -> Life {
    let mut sim = Sim::found_among(land, seed, Tradition::Living, WithGods::On);
    let mut life = Life::default();
    for _ in 0..years {
        for _ in 0..YEAR / DAY {
            if let Some(command) = player.acts(sim.world()) {
                sim.apply(command);
            }
            sim.advance(DAY);
        }
        let Some(gods) = &sim.world().gods else { break };
        let heads = gods.faith.len().max(1) as f64;
        life.years.push(God::ALL.map(|god| {
            Feeling::ALL.map(|feeling| {
                let all = gods.faith.values().map(|b| b[god as usize].of(feeling));
                all.filter(|held| *held >= BELIEVES).count() as f64 / heads * 100.0
            })
        }));
    }
    for event in sim.world().events.iter() {
        if let EventKind::GodForgotten { god } = event.kind {
            life.lost[god as usize] = Some(event.tick as f64 / YEAR as f64);
        }
    }
    life
}

fn coarse(land: Homeland, seed: u64, player: Player, years: i64) -> Life {
    let mut counts = Unwatched::founded_among(land, seed, WithGods::On).counts;
    let mut life = Life::default();
    for _ in 0..years {
        for _ in 0..12 {
            // Who answers waits for the prayer, and who strikes does not.
            for first in [true, false] {
                if first == (player == Player::Cruel)
                    && let Some(command) = orders(player, &counts)
                {
                    counts.act(God::You, command, &[]);
                }
                if first {
                    counts.step();
                }
            }
        }
        let Some(belief) = counts.belief() else { break };
        life.years.push(
            God::ALL.map(|god| {
                Feeling::ALL.map(|of| belief.of(god).mood(of).at_least(BELIEVES) * 100.0)
            }),
        );
    }
    for entry in counts.log.entries() {
        if let Told::Forgotten { god } = entry.told {
            life.lost[god as usize] = Some(entry.tick() as f64 / YEAR as f64);
        }
    }
    life
}

/// What the same player orders between two months if the village is only counted.
fn orders(player: Player, counts: &Counts) -> Option<Command> {
    let you = counts.belief()?.of(God::You);
    let held = i64::from(you.hand);
    let can = |c: &Command| held >= price(c);
    match player {
        Player::Kind if you.was_asked() => {
            let grain = Command::GiftGrain {
                tons: (held / 8).clamp(1, 12) as u32,
            };
            let wanted = if counts.market.band != StoreBand::Ample {
                grain
            } else if counts.is_thirsty() {
                Command::Rain {
                    mm: (held / 2).clamp(1, 40) as u32,
                }
            } else {
                match counts.wish() {
                    Some(Wish::Health(person)) => Command::Heal { person },
                    Some(Wish::Silver) => Command::GiftMoney { pounds: 400 },
                    Some(Wish::Bread) | None => grain,
                }
            };
            [wanted, grain].into_iter().find(can)
        }
        Player::Cruel => {
            let fever = Command::Fever { severity: 1 };
            if held >= 3 * price(&fever) {
                return Some(fever);
            }
            Some(Command::Strike { at: Mark::Home(0) }).filter(can)
        }
        _ => None,
    }
}

/// Mean, and how far that of so few may be off by luck alone.
fn mean_and_error(runs: &[f64]) -> [f64; 2] {
    let n = runs.len() as f64;
    let mean = runs.iter().sum::<f64>() / n.max(1.0);
    let squares = runs.iter().map(|r| (r - mean).powi(2)).sum::<f64>();
    [mean, (squares / (n - 1.0).max(1.0) / n.max(1.0)).sqrt()]
}
