//! `ages`: what the people of a planet found out, saw at their neighbours and forgot;
//! the names that their times got from it; and the gates A1 and A2.
//!
//! Every world prints one line. A gate is judged from such lines, so that each world
//! can be lived by a process, or a machine, of its own.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::ops::Range;

use kepler_sim::ages::{self, Age, crafts};
use kepler_sim::clock::YEAR;
use kepler_sim::coarse::Counts;
use kepler_sim::coarse::log::Told;
use kepler_sim::continent::{Continent, Far};
use kepler_sim::ids::SettlementId;
use kepler_sim::planet::Planet;
use kepler_sim::planet::lode::Thing;
use kepler_sim::rules::Rules;
use kepler_sim::settlements::{Life, Place, Settlement};
use kepler_sim::{EventId, WithGods, WorkKind};

use crate::many::cpu_seconds;

/// Years that people look back on.
const MEMORY: i64 = 12;
/// Ages that a planet must pass.
const AGES: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    A1,
    A2,
}

impl std::str::FromStr for Gate {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "a1" => Ok(Self::A1),
            "a2" => Ok(Self::A2),
            _ => Err("expected a1 or a2".into()),
        }
    }
}

pub struct Asked {
    pub planets: Range<u64>,
    pub lucks: Range<u64>,
    pub years: u32,
    pub cases: u32,
    pub threads: usize,
}

const RULES: Rules = Rules {
    moves: true,
    goods: true,
    crafts: true,
};

fn found(planet: u64, luck: u64) -> Result<Continent, String> {
    let land = Continent::by(Planet::new(planet), WithGods::Off, RULES);
    let land = land.ok_or("no continent has room for four villages")?;
    Ok(land.with_luck(luck))
}

fn counts(village: &Settlement) -> Option<&Counts> {
    match &village.life {
        Life::Coarse(far) => Some(&far.counts),
        Life::Full(_) => None,
    }
}

fn year(tick: i64) -> i64 {
    // What is told at the turn of a year belongs to the one that ends.
    (tick - 1).div_euclid(YEAR) + 1
}

// ---- one world ---------------------------------------------------------------

/// A find: who, what, and when.
#[derive(Clone, Copy)]
struct Find {
    village: SettlementId,
    craft: WorkKind,
    event: EventId,
}

fn finds_since(land: &Continent, tick: i64) -> Vec<Find> {
    let mut finds = Vec::new();
    for village in land.villages() {
        let Some(counts) = counts(village) else {
            continue;
        };
        let entries = counts.log.entries().iter().enumerate().rev();
        for (n, entry) in entries.take_while(|(_, e)| e.tick() > tick) {
            if let Told::CraftFound { craft, .. } = entry.told {
                finds.push(Find {
                    village: village.id,
                    craft,
                    event: EventId(n as u32),
                });
            }
        }
    }
    finds
}

/// Of so many finds, how many still come if what they cite had never been, and how many
/// if as much else had not.
#[derive(Default)]
struct Proof {
    tried: u32,
    without: u32,
    others: u32,
}

impl Proof {
    fn ask(&mut self, before: &Continent, after: &Continent, find: Find, threads: usize) {
        let Some(counts) = after.villages().get(find.village.index()).and_then(counts) else {
            return;
        };
        let Some(entry) = counts.log.get(find.event) else {
            return;
        };
        let cited: Vec<EventId> = entry.causes().collect();
        let others = counts.remembers().into_iter().rev();
        let others: Vec<EventId> = others
            .filter(|e| *e < find.event && !cited.contains(e))
            .take(cited.len())
            .collect();
        let comes = |forgotten: &[EventId]| {
            let mut land = before.clone();
            land.forget_for_crafts(find.village, forgotten);
            land.advance_years(1, threads);
            let again = finds_since(&land, before.tick());
            let same = |f: &Find| (f.village, f.craft) == (find.village, find.craft);
            u32::from(again.iter().any(same))
        };
        self.tried += 1;
        let without = comes(&cited);
        if without > 0 {
            // To see what it was that they did not need.
            let far = Far {
                village: find.village,
                past: Place::Counts(find.event),
            };
            let words = after.tell(far).map(|t| t.1).unwrap_or_default();
            eprintln!(
                "came all the same at {} in {}: {words}",
                far.village,
                year(entry.tick())
            );
        }
        self.without += without;
        self.others += comes(&others);
    }
}

/// Lives the world, and on the way asks of a few finds whether they needed their need.
fn live(planet: u64, luck: u64, asked: &Asked) -> Result<(Continent, Proof), String> {
    let mut land = found(planet, luck)?;
    let mut proof = Proof::default();
    for year in 0..asked.years {
        // Spread evenly over the years, each as soon as there is one.
        let due = proof.tried < asked.cases
            && year >= (proof.tried + 1) * asked.years / (asked.cases + 2);
        let before = due.then(|| land.clone());
        land.advance_years(1, asked.threads);
        if let Some(before) = before {
            let finds = finds_since(&land, before.tick());
            if !finds.is_empty() {
                let find = finds[(planet + luck + u64::from(year)) as usize % finds.len()];
                proof.ask(&before, &land, find, asked.threads);
            }
        }
    }
    Ok((land, proof))
}

/// What became of the crafts, over all villages.
#[derive(Default)]
struct Sums {
    /// Found, shown, lost, and lost and found again where one had stood.
    of: BTreeMap<WorkKind, [u32; 4]>,
    /// Finds that cite something too old, or nothing, or a thing that is not there.
    wrong: u32,
    entries: usize,
}

fn sum_up(land: &Continent) -> Sums {
    let mut sums = Sums::default();
    for village in land.villages() {
        let Some(counts) = counts(village) else {
            continue;
        };
        sums.entries += counts.log.entries().len();
        let place = land.planet().things_at(village.site);
        // Whether one has stood, and whether it was lost after that.
        let (mut stood, mut lost) = (vec![false; 16], vec![false; 16]);
        for entry in counts.log.entries() {
            match entry.told {
                Told::Finished { work, .. } => stood[work as usize] = true,
                Told::CraftFound { craft, thing, .. } => {
                    let of = sums.of.entry(craft).or_default();
                    of[0] += 1;
                    of[3] += u32::from(std::mem::take(&mut lost[craft as usize]));
                    let of_the_land = thing < Thing::Herd;
                    let imported = matches!(thing, Thing::Ore | Thing::Salt);
                    let there = !of_the_land || imported || place.has(thing);
                    let mut memories = entry.causes().filter_map(|c| counts.log.get(c));
                    let lately = memories.all(|c| c.tick() > entry.tick() - MEMORY * YEAR);
                    sums.wrong += u32::from(!there || !lately || entry.causes().next().is_none());
                }
                Told::CraftShown { craft, .. } => {
                    sums.of.entry(craft).or_default()[1] += 1;
                    lost[craft as usize] = false;
                }
                Told::CraftLost { craft } => {
                    sums.of.entry(craft).or_default()[2] += 1;
                    lost[craft as usize] = std::mem::take(&mut stood[craft as usize]);
                }
                _ => {}
            }
        }
    }
    sums
}

/// One line for one world, which [`World::read`] reads.
fn tell_world(planet: u64, luck: u64, land: &Continent, proof: &Proof) -> String {
    let chapters = ages::name(&ages::years(land));
    let sums = sum_up(land);
    let of = |n: usize| sums.of.values().map(|s| s[n]).sum::<u32>();
    let order: Vec<&str> = ages::order(&chapters).iter().map(|a| a.name()).collect();
    let people: i64 = land.living().map(|v| v.life.residents()).sum();
    let audit = land.audit().len();
    format!(
        "world {planet} {luck} order {} found {} shown {} lost {} again {} wrong {} tried {} \
         without {} others {} people {people} settlements {} audit {audit} hash {}",
        if order.is_empty() {
            "-".into()
        } else {
            order.join(",")
        },
        of(0),
        of(1),
        of(2),
        of(3),
        sums.wrong,
        proof.tried,
        proof.without,
        proof.others,
        land.living().count(),
        land.hash()
    )
}

pub fn run(asked: &Asked, gate: Option<Gate>) -> Result<String, String> {
    let mut text = String::new();
    for planet in asked.planets.clone() {
        for luck in asked.lucks.clone() {
            let (land, proof) = live(planet, luck, asked)?;
            let line = tell_world(planet, luck, &land, &proof);
            eprintln!("{line}");
            let _ = writeln!(text, "{line}");
        }
    }
    match gate {
        Some(gate) => judge(gate, &text),
        None => Ok(text),
    }
}

/// What the rule of crafts may take of a settlement's year, milliseconds of CPU.
const LIMIT_MS: f64 = 0.03;

/// The first world with the rule and without it, one after the other. People live in
/// other places where they know other things, so it is counted by settlement and year.
pub fn cost(asked: &Asked) -> Result<String, String> {
    let (planet, luck) = (asked.planets.start, asked.lucks.start);
    let mut text = String::new();
    let mut took = Vec::new();
    for crafts in [false, true] {
        let rules = Rules { crafts, ..RULES };
        let land = Continent::by(Planet::new(planet), WithGods::Off, rules);
        let land = land.ok_or("no continent has room for four villages")?;
        let mut land = land.with_luck(luck);
        let before = cpu_seconds().ok_or("this system does not tell CPU time")?;
        let mut lived = 0;
        for _ in 0..asked.years {
            lived += land.living().count();
            land.advance_years(1, asked.threads);
        }
        let cpu = cpu_seconds().unwrap_or(before) - before;
        let ms = 1000.0 * cpu / lived.max(1) as f64;
        took.push(ms);
        let _ = writeln!(
            text,
            "crafts {}: {cpu:.1} s of CPU for {lived} years lived in settlements, {ms:.3} ms each; \
             hash {}",
            if crafts { "on" } else { "off" },
            land.hash()
        );
    }
    let more = took[1] - took[0];
    let _ = writeln!(
        text,
        "{}: {more:.3} ms more for each (limit {LIMIT_MS})",
        verdict(more <= LIMIT_MS)
    );
    Ok(text)
}

// ---- the gates ---------------------------------------------------------------

struct World {
    planet: u64,
    luck: u64,
    order: Vec<Age>,
    found: u32,
    again: u32,
    wrong: u32,
    proof: Proof,
}

impl World {
    /// `None` for a line that tells of none.
    fn read(line: &str) -> Option<Result<Self, String>> {
        let line = &line[line.find("world ")?..];
        let words: Vec<&str> = line.split_whitespace().collect();
        let word = |name: &str| {
            let at = words.iter().position(|w| *w == name);
            let next = at.and_then(|n| words.get(n + 1));
            next.copied().ok_or(format!("no {name} in: {line}"))
        };
        let number = |name: &str| {
            let word = word(name)?;
            word.parse::<u32>()
                .map_err(|e| format!("{name} {word}: {e}"))
        };
        let read = || {
            let named = |name: &str| {
                let age = Age::ALL.into_iter().find(|a| a.name() == name);
                age.ok_or(format!("there is no age of {name}"))
            };
            let order = word("order")?.split(',').filter(|n| *n != "-");
            let id = |n: usize| words.get(n).and_then(|w| w.parse().ok());
            Ok(Self {
                planet: id(1).ok_or("a world without a planet")?,
                luck: id(2).ok_or("a world without a luck")?,
                order: order.map(named).collect::<Result<_, String>>()?,
                found: number("found")?,
                again: number("again")?,
                wrong: number("wrong")?,
                proof: Proof {
                    tried: number("tried")?,
                    without: number("without")?,
                    others: number("others")?,
                },
            })
        };
        Some(read())
    }
}

/// PASS or FAIL, with the numbers. The limits are those of `docs/GATES.md`, as shares
/// where other than the 40 worlds of the gate are judged.
pub fn judge(gate: Gate, lines: &str) -> Result<String, String> {
    let worlds: Result<Vec<World>, String> = lines.lines().filter_map(World::read).collect();
    let mut worlds = worlds?;
    worlds.sort_by_key(|w| (w.planet, w.luck));
    if worlds.is_empty() {
        return Err("there are no worlds to judge".into());
    }
    Ok(match gate {
        Gate::A1 => no_two_alike(&worlds),
        Gate::A2 => born_of_need(&worlds),
    })
}

fn verdict(passed: bool) -> &'static str {
    if passed { "PASS" } else { "FAIL" }
}

fn no_two_alike(worlds: &[World]) -> String {
    let mut planets: BTreeMap<u64, Vec<&World>> = BTreeMap::new();
    for world in worlds {
        planets.entry(world.planet).or_default().push(world);
    }
    let first: Vec<&World> = planets.values().map(|w| w[0]).collect();
    let few = first.iter().filter(|w| w.order.len() < AGES).count();
    let mut alike = 0;
    for (n, a) in first.iter().enumerate() {
        alike += first[n + 1..].iter().filter(|b| b.order == a.order).count();
    }
    // The mean over all pairs of worlds of one planet, and with all others.
    let mean = |of: Vec<f64>| of.iter().sum::<f64>() / of.len().max(1) as f64;
    let mut text = String::new();
    let mut nearer = 0;
    for (planet, own) in &planets {
        let others = worlds.iter().filter(|w| w.planet != *planet);
        let others: Vec<&World> = others.collect();
        let mut within = Vec::new();
        let mut between = Vec::new();
        for (n, a) in own.iter().enumerate() {
            within.extend(
                own[n + 1..]
                    .iter()
                    .map(|b| ages::unlike(&a.order, &b.order)),
            );
            between.extend(others.iter().map(|b| ages::unlike(&a.order, &b.order)));
        }
        let lucks = within.len();
        let (within, between) = (mean(within), mean(between));
        nearer += usize::from(lucks > 0 && within < between);
        let names: Vec<&str> = own[0].order.iter().map(|a| a.name()).collect();
        let _ = writeln!(
            text,
            "planet {planet}: {} ages: {}; its lucks are {within:.2} unlike, other planets {between:.2}",
            names.len(),
            names.join(", ")
        );
    }
    let all = planets.len();
    let passed = few == 0 && alike == 0 && nearer * 10 >= all * 8;
    let _ = writeln!(
        text,
        "A1 {}: {} of {all} planets pass {AGES} ages or more; {alike} pairs in the same order; \
         on {nearer} of {all} the lucks are nearer to each other than to other planets (8 in 10 wanted)",
        verdict(passed),
        all - few,
    );
    text
}

fn born_of_need(worlds: &[World]) -> String {
    let sum = |of: fn(&World) -> u32| worlds.iter().map(of).sum::<u32>();
    let again = worlds.iter().filter(|w| w.again > 0).count();
    let (found, wrong) = (sum(|w| w.found), sum(|w| w.wrong));
    let tried = sum(|w| w.proof.tried);
    let without = sum(|w| w.proof.without);
    let others = sum(|w| w.proof.others);
    let passed =
        found > 0 && wrong == 0 && again * 4 >= worlds.len() * 3 && tried >= 100 && without == 0;
    format!(
        "A2 {}: {found} crafts found, {wrong} of them without a memory under {MEMORY} years old or a \
         thing at hand; in {again} of {} worlds one was lost and found again (3 in 4 wanted); \
         {tried} finds lived again (100 wanted): {without} came without what they cite, {others} \
         without as many other memories\n",
        verdict(passed),
        worlds.len(),
    )
}

// ---- the story -----------------------------------------------------------------

/// Finds told in full for each craft, and lines for each.
const TOLD: usize = 2;
const LINES: usize = 9;

/// What was found where and why, who was shown it, and where it was lost and found.
pub fn story(asked: &Asked, craft: &str) -> Result<String, String> {
    let wanted: Vec<WorkKind> = WorkKind::EVERY
        .into_iter()
        .filter(|k| craft == "all" || k.name() == craft)
        .collect();
    if wanted.is_empty() {
        let names = WorkKind::EVERY.map(WorkKind::name).join(", ");
        return Err(format!("expected all or one of {names}"));
    }
    let (planet, luck) = (asked.planets.start, asked.lucks.start);
    let (land, proof) = live(planet, luck, asked)?;
    let mut text = tell_world(planet, luck, &land, &proof) + "\n";
    let years = ages::years(&land);
    for chapter in ages::name(&years) {
        // What lasted less than this is no more than a bad year.
        if chapter.to - chapter.from >= 10 {
            let _ = writeln!(
                text,
                "the age of {}: years {} to {}",
                chapter.age.name(),
                chapter.from + 1,
                chapter.to + 1
            );
        }
    }
    for craft in wanted {
        of_craft(&mut text, &land, craft);
    }
    Ok(text)
}

fn of_craft(text: &mut String, land: &Continent, craft: WorkKind) {
    // By village: what happened with this craft, in order.
    let mut tales: Vec<(SettlementId, Vec<(EventId, i64)>)> = Vec::new();
    let (mut found, mut shown, mut lost) = (Vec::new(), Vec::new(), 0);
    let (mut uses, mut can, mut speaks) = (0, 0, Vec::new());
    for village in land.villages() {
        let Some(counts) = counts(village) else {
            continue;
        };
        if village.over.is_none() {
            speaks.push(counts.needs()[craft as usize]);
            let things = counts.crafts().map(crafts::Crafts::things);
            can += u32::from(things.is_some_and(|t| crafts::at_hand(craft, t).is_some()));
            uses += u32::from(counts.works.standing().any(|w| w.kind == craft));
        }
        let mut tale = Vec::new();
        for (n, entry) in counts.log.entries().iter().enumerate() {
            let event = EventId(n as u32);
            match entry.told {
                Told::CraftFound { craft: c, .. } if c == craft => {
                    found.push((entry.tick(), village.id, event));
                }
                Told::CraftShown { craft: c, by, .. } if c == craft => {
                    shown.push((entry.tick(), village.id, by.home));
                }
                Told::CraftLost { craft: c } if c == craft => lost += 1,
                Told::Finished { work, .. } | Told::Ruined { work, .. } if work == craft => {}
                _ => continue,
            }
            tale.push((event, entry.tick()));
        }
        tales.push((village.id, tale));
    }
    found.sort_unstable();
    shown.sort_unstable();
    speaks.sort_unstable();
    let of_all = |percent: usize| speaks.get(speaks.len() * percent / 100).copied();
    let (half, tenth) = (of_all(50).unwrap_or(0), of_all(90).unwrap_or(0));
    let lives = speaks.len();
    let need = crafts::usual_need(craft);
    let _ = writeln!(
        text,
        "\n== {}: found {} times, shown {} times, lost {lost} times; it stands in {uses} of {lives} \
         villages, {can} have what it takes; need {need}, unshown {}, in half of them {half}, in one of ten {tenth}",
        craft.title(),
        found.len(),
        shown.len(),
        need * crafts::UNSHOWN
    );
    for (_, village, event) in found.iter().take(TOLD) {
        let far = Far {
            village: *village,
            past: Place::Counts(*event),
        };
        let mut lines = LINES;
        trace(text, land, far, 0, &mut lines);
        // From there on to others, and from those to others.
        let mut had: Vec<SettlementId> = vec![*village];
        let mut went: Vec<String> = Vec::new();
        for (tick, to, from) in &shown {
            if had.contains(from) && !had.contains(to) {
                had.push(*to);
                went.push(format!("{to} in {}", year(*tick)));
            }
        }
        if !went.is_empty() {
            let _ = writeln!(
                text,
                "  from there it went to {} villages, first {}",
                went.len(),
                went[..went.len().min(5)].join(", ")
            );
        }
    }
    // Where it was lost and came back.
    let is_found = |id: SettlementId, e: EventId| {
        let told = land.villages().get(id.index()).and_then(counts);
        let told = told.and_then(|c| c.log.get(e)).map(|e| e.told);
        matches!(told, Some(Told::CraftFound { .. }))
    };
    let is_ruin = |id: SettlementId, e: EventId| {
        let told = land.villages().get(id.index()).and_then(counts);
        let told = told.and_then(|c| c.log.get(e)).map(|e| e.told);
        matches!(told, Some(Told::Ruined { .. }))
    };
    let again = tales.iter().find(|(id, tale)| {
        let ruin = tale.iter().position(|(e, _)| is_ruin(*id, *e));
        ruin.is_some_and(|n| tale[n..].iter().any(|(e, _)| is_found(*id, *e)))
    });
    if let Some((village, tale)) = again {
        let _ = writeln!(text, "  lost and found again at {village}:");
        for (event, _) in tale.iter().take(12) {
            let far = Far {
                village: *village,
                past: Place::Counts(*event),
            };
            let mut lines = 2;
            trace(text, land, far, 1, &mut lines);
        }
    }
}

fn trace(text: &mut String, land: &Continent, far: Far, depth: usize, lines: &mut usize) {
    if *lines == 0 || depth > 4 {
        return;
    }
    *lines -= 1;
    if let Some((tick, mut words)) = land.tell(far) {
        let counts = land.villages().get(far.village.index()).and_then(counts);
        if let (Some(counts), Place::Counts(event)) = (counts, far.past)
            && let Some(Told::Weather { regime }) = counts.log.get(event).map(|e| e.told)
        {
            words = format!(
                "the weather turned {}",
                format!("{regime:?}").to_lowercase()
            );
        }
        let joint = if depth == 0 { "" } else { "because " };
        let _ = writeln!(
            text,
            "  {}{joint}{} in the year {}: {words}",
            "  ".repeat(depth),
            far.village,
            year(tick)
        );
    }
    for cause in land.causes(far) {
        trace(text, land, cause, depth + 1, lines);
    }
}
