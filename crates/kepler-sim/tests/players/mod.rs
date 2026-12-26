//! Three scripted players of the game of faith. They look at a village once a day and
//! see only what a player sees: the feed, the people's pages and the favour they
//! have. What the log says of who was right they do not read.

use kepler_sim::clock::{DAY, MONTH, Tick};
use kepler_sim::commands::Mark;
use kepler_sim::events::Event;
use kepler_sim::gods::{God, Gods, price};
use kepler_sim::people::Person;
use kepler_sim::{Command, EventKind, World};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Player {
    /// Answers prayers, and does something nice when nobody needs anything.
    Kind,
    /// Strikes whoever holds with the other god, and sends fevers.
    Cruel,
    /// Does nothing.
    Absent,
}

/// Cruel ones strike when nobody has prayed to them for so long: who has just turned
/// to a god looks elsewhere for who struck them.
const OUT_OF_MIND: Tick = 10 * DAY;
/// Kind gods answer within so many days, while people remember that they prayed.
const ANSWERS_WITHIN: Tick = 4 * DAY;

impl Player {
    /// What this player orders today, if anything.
    pub fn acts(self, world: &World) -> Option<Command> {
        let gods = world.gods.as_ref()?;
        match self {
            Self::Kind => help(world, gods),
            Self::Cruel => harm(world, gods),
            Self::Absent => None,
        }
    }
}

fn lately(world: &World, within: Tick) -> impl Iterator<Item = &Event> {
    let events = world.events.iter().rev();
    events.take_while(move |e| world.tick - e.tick < within)
}

fn acted(world: &World, within: Tick) -> bool {
    let last = world.gods.as_ref().and_then(|g| g.of(God::You).last_deed);
    last.is_some_and(|(at, _)| world.tick - at < within)
}

fn residents(world: &World) -> impl Iterator<Item = &Person> {
    world.residents.iter().map(|p| world.person(*p))
}

/// One good deed for each prayer, for what it was about.
fn help(world: &World, gods: &Gods) -> Option<Command> {
    let prayer = lately(world, ANSWERS_WITHIN)
        .find(|e| matches!(e.kind, EventKind::Prayed { god: God::You, .. }))?;
    if acted(world, world.tick - prayer.tick + 1) {
        return None;
    }
    let held = gods.of(God::You).held();
    let about = &world.events.get(*prayer.causes.first()?)?.kind;
    let grain = Command::GiftGrain {
        tons: (held / 8).clamp(1, 12) as u32,
    };
    let wanted = match about {
        EventKind::FellIll | EventKind::Weakened | EventKind::WentHungry => {
            let trusts = |p: &Person| gods.faith(p.id, God::You).map_or(0, |f| f.trust);
            let ill = |p: &&Person| p.weak.is_some() || world.powers.illness(p.id).is_some();
            let worst = residents(world)
                .filter(ill)
                .max_by_key(|p| (trusts(p), p.id));
            worst.map_or(grain, |p| Command::Heal { person: p.id })
        }
        EventKind::SoilTurned { .. } => Command::Rain {
            mm: (held / 2).clamp(1, 40) as u32,
        },
        EventKind::HouseBurned | EventKind::WorkScarce => Command::GiftMoney { pounds: 400 },
        _ => grain,
    };
    let can = |c: &Command| gods.can_afford(God::You, c);
    [wanted, grain].into_iter().find(can)
}

/// Lightning out of a clear sky on those who hold with the other god, and a fever
/// when there is enough for one.
fn harm(world: &World, gods: &Gods) -> Option<Command> {
    let stormy = lately(world, 3 * DAY).any(|e| matches!(e.kind, EventKind::HeavyRain { .. }));
    let to_you = |e: &Event| matches!(e.kind, EventKind::Prayed { god: God::You, .. });
    let in_mind = lately(world, OUT_OF_MIND).any(to_you);
    if stormy || in_mind || acted(world, MONTH) {
        return None;
    }
    let fever = Command::Fever { severity: 1 };
    let forgotten = gods.of(God::You).lost.is_some();
    if !forgotten && gods.of(God::You).held() >= 3 * price(&fever) {
        return Some(fever);
    }
    let holds = |p: &Person, god| gods.faith(p.id, god).map_or(0, |f| f.trust + f.fear);
    let against = |p: &Person| holds(p, God::Rival) - holds(p, God::You);
    let homes = world.resident_households().filter_map(|h| {
        let members = h.members.iter().map(|p| world.person(*p));
        let against = members.map(against).sum::<i32>() / h.members.len().max(1) as i32;
        Some((against, h.plot?))
    });
    let at = Mark::Home(homes.max()?.1);
    let strike = Command::Strike { at };
    gods.can_afford(God::You, &strike).then_some(strike)
}
