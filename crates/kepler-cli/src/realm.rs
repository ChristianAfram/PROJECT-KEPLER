//! What the commands do with a world of all four lands.

use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use kepler_sim::clock::{DAY, Date, Tick, YEAR};
use kepler_sim::customs::{CustomKind, Tradition};
use kepler_sim::gods::God;
use kepler_sim::ledger::Food;
use kepler_sim::road::Load;
use kepler_sim::save::{RealmArchive, SaveError};
use kepler_sim::{
    Bonds, Command, EventId, EventKind, Far, Homeland, Realm, Roads, WithGods, WithMyths, World,
    narrate,
};

use crate::{
    Question, Report, WHY_LINES, YearRow, asked, custom_line, explain, followed, kind_name, life,
    sample, subject, timed, told_diff, tonnes, write,
};

pub const NAME_A_LAND: &str = "this world has four lands; name one with --land";

fn line(realm: &Realm, at: Far) -> String {
    format!(
        "{}:{}",
        at.land,
        narrate::line(realm.land(at.land), at.event)
    )
}

/// As many threads as there are lands, or cores. The result is the same.
pub fn threads() -> usize {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    cores.min(Homeland::ALL.len())
}

pub fn found(
    file: &Path,
    seed: u64,
    customs: Tradition,
    roads: Roads,
    gods: WithGods,
    ties: Bonds,
    myths: WithMyths,
) -> Result<String, String> {
    let realm = Realm::found_among(seed, customs, roads, gods);
    let realm = realm.with_ties(ties).with_myths(myths);
    let mut out = format!(
        "founded {} with seed {seed}, {customs} customs and roads {roads}\n",
        file.display()
    );
    for w in realm.lands() {
        let (people, households) = (w.residents.len(), w.households.len());
        let place = w.homeland.profile().place;
        let _ = writeln!(out, "{place}: {people} people in {households} households");
    }
    let _ = writeln!(out, "state hash: {}", realm.hash());
    write(&RealmArchive::new(realm), file)?;
    Ok(out)
}

pub fn run(
    mut archive: RealmArchive,
    file: &Path,
    branch: &str,
    span: Tick,
) -> Result<String, String> {
    let names = asked(&archive, branch);
    let mut out = String::new();
    for name in &names {
        let mut realm = archive.sim(name).map_err(|e| explain(e, file))?;
        let started = Instant::now();
        let from = realm.tick();
        let mut rows = Vec::new();
        let mut left = span;
        while left > 0 {
            let step = left.min(YEAR);
            rows.push(advance_year(&mut realm, step));
            left -= step;
        }
        let wall = started.elapsed().as_secs_f64();
        if names.len() > 1 {
            let _ = writeln!(out, "branch {name}");
        }
        let _ = writeln!(
            out,
            "year  valley  desert  woods  snow  births  deaths  starved  left  arrived  moved  \
             caravans"
        );
        for i in sample(rows.len()) {
            let (year, residents, r) = &rows[i];
            let _ = writeln!(
                out,
                "{year:>4}  {:>6}  {:>6}  {:>5}  {:>4}  {:>6}  {:>6}  {:>7}  {:>4}  {:>7}  \
                 {:>5}  {:>8}",
                residents[0],
                residents[1],
                residents[2],
                residents[3],
                r.births,
                r.deaths,
                r.starved,
                r.left,
                r.arrived,
                r.moved,
                r.caravans
            );
        }
        let _ = writeln!(
            out,
            "sim time: {} days, from {} to {}\nwall time: {wall:.2} s\nstate hash: {}",
            span / DAY,
            Date::at(from),
            Date::at(realm.tick()),
            realm.hash()
        );
        archive.put(name, realm).map_err(|e| explain(e, file))?;
    }
    write(&archive, file)?;
    Ok(out)
}

/// The year, the residents of each land at its end, and the sums over all.
fn advance_year(realm: &mut Realm, ticks: Tick) -> (i64, Vec<usize>, YearRow) {
    let before: Vec<usize> = realm.lands().iter().map(|w| w.events.len()).collect();
    realm.advance_on(threads(), ticks);
    let mut all = YearRow::default();
    for (world, before) in realm.lands().iter().zip(before) {
        all.add(&YearRow::of(world, before));
    }
    let residents = realm.lands().iter().map(|w| w.residents.len()).collect();
    (Date::at(realm.tick() - 1).year, residents, all)
}

pub fn order(
    mut archive: RealmArchive,
    file: &Path,
    branch: &str,
    command: Command,
    land: Option<Homeland>,
) -> Result<String, String> {
    let mut realm = archive.sim(branch).map_err(|e| explain(e, file))?;
    // What is decided in a life is decided where it is lived.
    let own = matches!(command, Command::Choose { .. } | Command::LeaveLife);
    let there = life::land_of(&realm).filter(|_| own).map(|w| w.homeland);
    let land = land.or(there).ok_or(NAME_A_LAND)?;
    let event = realm.apply(land, command);
    let told: String = followed(realm.land(land), command, event)
        .map(|event| line(&realm, Far { land, event }) + "\n")
        .collect();
    archive.put(branch, realm).map_err(|e| explain(e, file))?;
    write(&archive, file)?;
    Ok(told)
}

pub fn status(realm: &Realm) -> String {
    let audit = realm.audit();
    let audit = if audit.is_empty() {
        "ok".to_string()
    } else {
        format!("FAILED: {}", audit.join("; "))
    };
    let road = realm.road();
    let mut out = format!("date:           {}\n", Date::at(realm.tick()));
    let _ = writeln!(out, "roads:          {}", road.roads);
    let _ = writeln!(
        out,
        "under way:      {} journeys, {} people",
        road.under_way.len(),
        road.people().count()
    );
    for w in realm.lands() {
        let held = |f: fn(&World) -> usize| f(w);
        let short = held(|w| {
            w.resident_households()
                .filter(|h| h.short.is_some())
                .count()
        });
        let _ = writeln!(
            out,
            "{:<15} {} people in {} households, {short} of them short of food; food for {} \
             days, {:.1} t ({:?}); {} pence/kg",
            format!("{}:", w.homeland),
            w.residents.len(),
            held(|w| w.resident_households().count()),
            w.economy.days_of_food,
            tonnes(w.food.balance(Food::Granary)),
            w.economy.store_band,
            w.economy.price
        );
        if let Some(gods) = &w.gods {
            let each = God::ALL.map(|god| {
                let (favour, heads) = (gods.of(god).held(), gods.believers(god));
                format!("{god} {favour} favour and {heads} believers")
            });
            let _ = writeln!(out, "{:<15} {}", "", each.join(", "));
        }
    }
    let _ = writeln!(out, "ledger audit:   {audit}");
    let _ = writeln!(out, "state hash:     {}", realm.hash());
    out
}

/// What is under way, oldest first.
pub fn road(realm: &Realm) -> String {
    let road = realm.road();
    let mut out = String::new();
    for j in &road.under_way {
        let what = match &j.load {
            Load::Caravan { .. } => format!("a caravan with {:.1} t to sell", tonnes(j.food)),
            Load::CaravanHome => format!(
                "a caravan going home with {} pence and {:.1} t",
                j.money,
                tonnes(j.food)
            ),
            Load::Family(f) | Load::FamilyHome(f) => {
                let back = match j.load {
                    Load::FamilyHome(_) => ", turned away,",
                    _ => "",
                };
                format!(
                    "the {} family{back} {} heads with {} kg of food and {} pence",
                    f.surname,
                    f.people.len(),
                    j.food / 1000,
                    j.money
                )
            }
        };
        let since = Far {
            land: j.from,
            event: j.event,
        };
        let _ = writeln!(
            out,
            "{} to {}, day {} of {}: {what} ({since})",
            j.from,
            j.to,
            (realm.tick() - j.set_out) / DAY,
            (j.arrives - j.set_out) / DAY
        );
    }
    match (out.is_empty(), road.roads) {
        (false, _) => out,
        (true, Roads::Open) => "nothing is under way\n".into(),
        (true, Roads::Closed) => "the roads were closed at the founding\n".into(),
    }
}

/// Events of all lands in the order they happened, lands in their fixed order
/// where the time is the same.
fn told(realm: &Realm, last: usize, wanted: impl Fn(&EventKind) -> bool) -> String {
    let mut latest: Vec<(Tick, Homeland, EventId)> = Vec::new();
    for w in realm.lands() {
        let mine = w.events.iter().rev().filter(|e| wanted(&e.kind)).take(last);
        latest.extend(mine.map(|e| (e.tick, w.homeland, e.id)));
    }
    latest.sort_unstable();
    let skip = latest.len().saturating_sub(last);
    let mut out = String::new();
    for (_, land, event) in latest.into_iter().skip(skip) {
        let _ = writeln!(out, "{}", line(realm, Far { land, event }));
    }
    out
}

pub fn events(realm: &Realm, last: usize, kind: Option<&str>) -> String {
    told(realm, last, |k| {
        kind.is_none_or(|name| kind_name(k) == name)
    })
}

pub fn customs(realm: &Realm) -> String {
    let changes = told(realm, usize::MAX, |k| {
        matches!(k, EventKind::CustomChanged { .. })
    });
    if changes.is_empty() {
        return "no custom has changed since the founding\n".into();
    }
    changes
}

/// The works of every land, each under its name.
pub fn works(realm: &Realm) -> String {
    let lands = realm.lands().iter();
    lands
        .map(|w| format!("homeland: {}\n{}", w.homeland, crate::works(w)))
        .collect()
}

/// The stories of every land, each under its name.
pub fn stories(realm: &Realm, first: usize) -> String {
    let lands = realm.lands().iter();
    lands
        .map(|w| {
            format!(
                "homeland: {}\n{}",
                w.homeland,
                crate::told_stories(w, first)
            )
        })
        .collect()
}

/// The stories of every land, each under its name.
pub fn tales(realm: &Realm) -> String {
    let told = |w| crate::told_tales(realm.lands(), w);
    let lands = realm.lands().iter();
    lands
        .map(|w| format!("homeland: {}\n{}", w.homeland, told(w)))
        .collect()
}

/// The gods in every land, each under its name.
pub fn faith(realm: &Realm) -> String {
    let lands = realm.lands().iter();
    lands
        .map(|w| format!("homeland: {}\n{}", w.homeland, crate::faith(w)))
        .collect()
}

pub fn why(
    realm: &Realm,
    land: Option<Homeland>,
    what: Question,
    full: bool,
) -> Result<String, String> {
    let at = match (what, land) {
        (Question::Far(far), _) => realm
            .event(far)
            .map(|_| far)
            .ok_or_else(|| format!("there is no event {far}"))?,
        (Question::Custom, Some(land)) => {
            return Ok(why_customs(realm, land, full));
        }
        (_, None) => return Err(NAME_A_LAND.into()),
        (_, Some(land)) => Far {
            land,
            event: subject(realm.land(land), what)?,
        },
    };
    if full {
        return Ok(tree(realm, at));
    }
    let Some(chain) = realm.chain_to_outside_force(at) else {
        return Ok(format!(
            "no chain from {at} leads to weather or a command; everything that led to it:\n{}",
            tree(realm, at)
        ));
    };
    Ok(chain_lines(realm, chain))
}

/// Each custom in force in one land with what led to it, there or elsewhere.
fn why_customs(realm: &Realm, land: Homeland, full: bool) -> String {
    let mut out = String::new();
    for kind in CustomKind::ALL {
        let custom = realm.land(land).customs.get(kind);
        out += &custom_line(kind, custom);
        let at = Far {
            land,
            event: custom.event,
        };
        out += &if full {
            tree(realm, at)
        } else {
            chain_lines(realm, realm.chain_to_origin(at).unwrap_or_default())
        };
    }
    out
}

fn chain_lines(realm: &Realm, chain: Vec<Far>) -> String {
    let mut out = String::new();
    for (n, step) in chain.into_iter().enumerate() {
        let joint = if n == 0 { "" } else { "because " };
        let _ = writeln!(out, "{joint}{}", line(realm, step));
    }
    out
}

fn tree(realm: &Realm, at: Far) -> String {
    let steps = realm.why(at);
    let mut out = String::new();
    for step in steps.iter().take(WHY_LINES) {
        let again = if step.repeated {
            " (explained above)"
        } else {
            ""
        };
        let told = line(realm, step.event);
        let _ = writeln!(out, "{:indent$}{told}{again}", "", indent = 2 * step.depth);
    }
    if steps.len() > WHY_LINES {
        let _ = writeln!(out, "... {} more lines left out", steps.len() - WHY_LINES);
    }
    out
}

pub fn diff(
    archive: &RealmArchive,
    file: &Path,
    a: &str,
    b: &str,
    land: Option<Homeland>,
) -> Result<String, String> {
    let lands = land.map_or(Homeland::ALL.to_vec(), |l| vec![l]);
    let mut out = String::new();
    for land in lands {
        let diff = archive.diff(a, b, land);
        let diff = diff.map_err(|e: SaveError| explain(e, file))?;
        let _ = writeln!(out, "homeland: {land}");
        out += &told_diff(archive, |realm: &Realm| realm.land(land), &diff, a, b);
    }
    Ok(out)
}

pub fn bench(years: i64, seed: u64) -> Report {
    let mut realm = Realm::found(seed, Tradition::Living, Roads::Open);
    let threads = threads();
    let started = Instant::now();
    realm.advance_on(threads, years * YEAR);
    let wall = started.elapsed().as_secs_f64();
    let what = format!("homelands: all, roads open, {threads} threads");
    timed(&what, years, wall, &realm.hash().to_string())
}
