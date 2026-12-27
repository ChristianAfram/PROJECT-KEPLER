//! One life from the command line: the evening as the one who lives it sees it, and
//! afterwards what became of what they chose.
//!
//! `events`, `why` and the rest show the whole world to whoever asks, a life or not:
//! this is the workbench. A front end to play with shows only what is printed here.

use std::fmt::Write as _;
use std::path::Path;

use kepler_sim::clock::{DAY, Date, HOUR, Tick};
use kepler_sim::life::{self, Larder, Lasting, Met, Moment, Relation, Standing};
use kepler_sim::save::Saved;
use kepler_sim::{EventId, EventKind, Homeland, PersonId, Realm, World, narrate};

use crate::{Head, chain_lines, explain, read, realm, write};

/// How much of their life somebody is reminded of.
const REMEMBERED: usize = 8;

/// The land in which a life is lived.
pub fn land_of(realm: &Realm) -> Option<&World> {
    let mut lands = realm.lands().iter();
    lands.find(|w| life::standing(w) != Standing::God)
}

/// Let time pass until the next evening, this one being over.
pub fn advance(file: &Path, branch: &str, land: Option<Homeland>) -> Result<Head, String> {
    match read(file)? {
        Saved::Land(mut archive) => {
            let mut sim = archive.sim(branch).map_err(|e| explain(e, file))?;
            sim.advance(until_next(sim.world().tick));
            let head = Head::Land(Box::new(sim.clone()));
            head.lived(land)?;
            archive.put(branch, sim).map_err(|e| explain(e, file))?;
            write(&archive, file)?;
            Ok(head)
        }
        Saved::Realm(mut archive) => {
            let mut realm = archive.sim(branch).map_err(|e| explain(e, file))?;
            realm.advance_on(realm::threads(), until_next(realm.tick()));
            let head = Head::Realm(Box::new(realm.clone()));
            head.lived(land)?;
            archive.put(branch, realm).map_err(|e| explain(e, file))?;
            write(&archive, file)?;
            Ok(head)
        }
    }
}

fn until_next(now: Tick) -> Tick {
    let mut next = life::next_evening(now);
    if next <= now {
        next = life::next_evening(next + DAY);
    }
    next - now
}

pub fn evening(world: &World) -> String {
    let named = |p: PersonId| format!("{} ({p})", world.person(p).name());
    let mut out = format!("{}\n", Date::at(world.tick));
    let _ = match life::standing(world) {
        Standing::God => writeln!(out, "nobody's life is lived"),
        Standing::Lives(_) => Ok(()),
        Standing::Away(p) => writeln!(out, "{} is far from the village", named(p)),
        Standing::Waits { dead, heir } => writeln!(
            out,
            "{} is dead; {} will go on with the life when they are grown",
            named(dead),
            named(heir)
        ),
    };
    let Some(known) = life::known(world) else {
        return out;
    };
    let me = &known.who;
    let _ = writeln!(
        out,
        "{} ({}), {}, {}",
        me.name,
        me.id,
        me.age,
        me.trade.name()
    );
    let larder = match known.larder {
        Larder::Bare => "there is not enough for tomorrow",
        Larder::Days => "there is food for a few days",
        Larder::Full => "there is enough to eat",
    };
    let _ = writeln!(out, "at home {larder}, and {} pence", known.silver);
    let _ = writeln!(out, "the common store: {:?}", known.store);
    if !known.decided.is_empty() {
        let held: Vec<String> = known.decided.iter().map(ToString::to_string).collect();
        let _ = writeln!(out, "holds to: {}", held.join(", "));
    }
    if !known.stories.is_empty() {
        let _ = writeln!(out, "stories they know:");
    }
    for story in &known.stories {
        let words = narrate::telling(world, story.about, &story.told);
        let _ = writeln!(out, "  {} {words}", story.tale);
    }
    let last = known.remembers.len().saturating_sub(REMEMBERED);
    for past in &known.remembers[last..] {
        let _ = writeln!(
            out,
            "  year {}: {}",
            Date::at(past.tick).year,
            told(past.what, &named)
        );
    }
    let Some(evening) = life::evening(world) else {
        let next = Date::at(life::next_evening(world.tick));
        let _ = writeln!(out, "the next evening to decide anything on: {next}");
        return out;
    };
    let _ = writeln!(out, "beside them:");
    for other in &evening.beside {
        let _ = writeln!(out, "  {}", seen(other, known.who.age));
    }
    let left = (evening.until - evening.free_at) as f64 / HOUR as f64;
    let _ = writeln!(out, "{left:.1} hours are left, for:");
    for open in &evening.open {
        let to = open
            .to
            .map(|p| format!(", with {}", world.person(p).name()));
        let _ = writeln!(
            out,
            "  {} ({} min{})",
            open.choice,
            open.minutes,
            to.unwrap_or_default()
        );
    }
    out
}

/// Of anybody young, or to them, nothing is said that could be read as courting: who
/// is not family is a neighbour.
fn seen(other: &Met, mine: i32) -> String {
    let young = other.age < life::ADULT_FROM || mine < life::ADULT_FROM;
    let relation = match other.is {
        Relation::Partner
        | Relation::Love
        | Relation::Friend
        | Relation::Grudge
        | Relation::Liked
        | Relation::Disliked
        | Relation::Known
        | Relation::Stranger
            if young =>
        {
            "a neighbour"
        }
        Relation::Partner => "married to them",
        Relation::Parent => "their parent",
        Relation::Child => "their child",
        Relation::Sibling => "their brother or sister",
        Relation::Kin => "of their kin",
        Relation::Love => "whom they love",
        Relation::Friend => "their friend",
        Relation::Grudge => "whom they have a grudge against",
        Relation::Liked => "whom they like",
        Relation::Disliked => "whom they do not like",
        Relation::Known => "whom they know",
        Relation::Stranger => "whom they hardly know",
    };
    let mut line = format!(
        "{} ({}), {}, {}, {relation}",
        other.name,
        other.id,
        other.age,
        other.trade.name()
    );
    if other.married && other.is != Relation::Partner {
        line += ", married";
    }
    if other.feud {
        line += ", of a house at feud with theirs";
    }
    if other.in_need {
        line += ", whose house goes short";
    }
    line
}

fn told(what: Moment, named: &dyn Fn(PersonId) -> String) -> String {
    match what {
        Moment::Born => "born".into(),
        Moment::Came => "came to the village".into(),
        Moment::Took(trade) => format!("became a {}", trade.name()),
        Moment::Married(who) => format!("married {}", named(who)),
        Moment::ParentOf(who) => format!("{} was born to them", named(who)),
        Moment::Lost(who) => format!("{} died", named(who)),
        Moment::FedBy(who) => format!("was fed by {}", named(who)),
        Moment::Fed(who) => format!("fed {}", named(who)),
        Moment::RefusedBy(who) => format!("was refused food by {}", named(who)),
        Moment::Refused(who) => format!("refused {} food", named(who)),
        Moment::FellOutWith(who) => format!("fell out with {}", named(who)),
        Moment::FeudWith(who) => format!("was at feud with the house of {}", named(who)),
        Moment::PeaceWith(who) => format!("made peace with the house of {}", named(who)),
        Moment::Chose(choice) => format!("chose to {choice}"),
        Moment::Asked { choice, of, yes } => {
            let answer = if yes { "yes" } else { "no" };
            format!("{} said {answer} to: {choice}", named(of))
        }
    }
}

/// Who still lives learns nothing of it.
fn is_open(world: &World, by: PersonId) -> bool {
    matches!(life::standing(world), Standing::Lives(p) | Standing::Away(p) if p == by)
}

pub fn choices(world: &World) -> String {
    let all = life::choices(world, None).into_iter();
    let over = all.filter(|(_, by, _)| !is_open(world, *by));
    over.map(|(event, ..)| narrate::line(world, event) + "\n")
        .collect()
}

pub fn became(world: &World, choice: EventId, first: usize) -> Result<String, String> {
    let by = chosen(world, choice)?;
    if is_open(world, by) {
        return Err(format!(
            "what became of {choice} is learnt when that life is over"
        ));
    }
    let mut out = narrate::line(world, choice) + "\n";
    let all = life::became(world, choice);
    if all.is_empty() {
        out += "nothing came of it\n";
    }
    for became in all.iter().take(first) {
        let what = match became.what {
            Lasting::Kept(..) => "kept to this day",
            Lasting::Forgotten(_) => "nobody believes in that god any more",
            Lasting::Stands(_) => "stands to this day",
            Lasting::Home(_) => "a house that is lived in today",
            Lasting::Feud(_) => "a feud that goes on",
            Lasting::People(n) => {
                let _ = writeln!(
                    out,
                    "\n{n} people live here because of it, the last of them:"
                );
                out += &chain_lines(world, &became.chain);
                continue;
            }
            Lasting::Over => "long over",
        };
        let _ = writeln!(out, "\n{what}:");
        out += &chain_lines(world, &became.chain);
    }
    if all.len() > first {
        let _ = writeln!(out, "\n... and {} more", all.len() - first);
    }
    Ok(out)
}

/// The morning of the day on which something was chosen.
pub fn day_of(world: &World, choice: EventId) -> Result<Tick, String> {
    chosen(world, choice)?;
    let tick = world.events.get(choice).map_or(0, |e| e.tick);
    Ok(tick - tick % DAY)
}

fn chosen(world: &World, choice: EventId) -> Result<PersonId, String> {
    match world.events.get(choice) {
        Some(e) if matches!(e.kind, EventKind::Chosen { .. }) => Ok(e.people[0]),
        _ => Err(format!("{choice} is not a choice; `became` lists them")),
    }
}
