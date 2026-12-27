//! What a story can become where it is told. Everything here looks at the village as
//! it is today, and names the events that made it so. No dice.

use std::collections::BTreeMap;

use super::before_all;
use crate::clock::{Date, Tick, YEAR};
use crate::customs::{CustomKind, Lesson};
use crate::events::EventKind;
use crate::gods::God;
use crate::ids::{EventId, PersonId};
use crate::people::{HouseholdStatus, Status};
use crate::systems::customs::{leaning, speaks_for};
use crate::tales::{
    About, Held, Hero, Moral, Named, Scene, Slot, Spot, Tale, Tales, Telling, When,
};
use crate::works::Stage;
use crate::world::World;

/// From this age on somebody remembers whom they knew as a child.
const KNEW_AT: Tick = 6 * YEAR;
/// So long after, nobody is left who heard of it from one who was there.
const HEARD_OF: Tick = 45 * YEAR;
/// Who tells a story to the village is at least so old.
const TELLER_AGE: i32 = 14;
/// In so many stories and works here somebody has to have a part before a story that
/// names nobody is told of them.
const GREAT: usize = 2;
/// A name that is in so many stories already takes no more: people know one from the
/// other.
const EVERYWHERE: usize = 3;
/// Weight of the last years from which they teach something.
const LEANS: i64 = 3;

/// One thing a story can become today, and what makes it possible.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    pub slot: Slot,
    pub telling: Telling,
    pub because: Vec<EventId>,
}

/// Everything a story held here can become now, at most one thing for each slot.
pub fn possible(world: &World, tales: &Tales, held: &Held) -> Vec<Way> {
    let found = tales.get(held.tale);
    let Some((tale, facts)) = found.and_then(|t| Some((t, tales.facts(t)?))) else {
        return Vec::new();
    };
    let now = tale.telling;
    let mut ways = Vec::new();
    let mut way = |slot, telling, because| {
        ways.push(Way {
            slot,
            telling,
            because,
        });
    };
    if let Some((god, why)) = power_here(world)
        && now.doer != Some(god)
    {
        let doer = Some(god);
        way(Slot::Doer, Telling { doer, ..now }, vec![why]);
    }
    if let Some(last) = unknown_since(world, now.hero, facts.tick)
        && let Some((hero, why)) = great_name(world, tales, Some(held))
        && now.hero != Some(hero)
    {
        let hero = Some(hero);
        let because = [why].into_iter().chain(last).collect();
        way(Slot::Hero, Telling { hero, ..now }, because);
    }
    if let Some(number) = now.number.more()
        && let Some(teller) = teller(world, tales, held, facts.tick)
    {
        way(Slot::Number, Telling { number, ..now }, vec![teller]);
    }
    if let Some((when, last)) = longer_ago(world, now.when, facts.tick) {
        way(Slot::When, Telling { when, ..now }, vec![last]);
    }
    if let Some((spot, why)) = told_there(world, tale) {
        let place = Scene {
            land: world.homeland,
            spot,
        };
        way(Slot::Place, Telling { place, ..now }, why);
    }
    if let Some((lesson, because)) = lesson_here(world, facts.about, now.lesson) {
        way(Slot::Lesson, Telling { lesson, ..now }, because);
    }
    ways
}

/// Everything one person could make of a story they know, at most one thing for each
/// slot. Only out of what they know themselves: the god they hold to, a parent of
/// theirs who is dead, and what everybody sees and remembers.
pub(super) fn by_one(world: &World, tales: &Tales, held: &Held, who: PersonId) -> Vec<Way> {
    let found = tales.get(held.tale);
    let Some((tale, facts)) = found.and_then(|t| Some((t, tales.facts(t)?))) else {
        return Vec::new();
    };
    let now = tale.telling;
    let mut ways = Vec::new();
    let mut way = |slot, telling, because| {
        ways.push(Way {
            slot,
            telling,
            because,
        });
    };
    if let Some((god, why)) = own_god(world, who)
        && now.doer != Some(god)
    {
        let doer = Some(god);
        way(
            Slot::Doer,
            Telling { doer, ..now },
            why.into_iter().collect(),
        );
    }
    if let Some((parent, why)) = dead_parent(world, who, now.when) {
        let hero = Some(Hero {
            land: world.homeland,
            who: Named::Person(parent),
        });
        if now.hero != hero {
            way(Slot::Hero, Telling { hero, ..now }, vec![why]);
        }
    }
    if let Some(number) = now.number.more() {
        way(Slot::Number, Telling { number, ..now }, Vec::new());
    }
    if let Some((when, last)) = longer_ago(world, now.when, facts.tick) {
        way(Slot::When, Telling { when, ..now }, vec![last]);
    }
    if let Some((spot, why)) = told_there(world, tale) {
        let place = Scene {
            land: world.homeland,
            spot,
        };
        way(Slot::Place, Telling { place, ..now }, why);
    }
    if let Some((lesson, because)) = lesson_here(world, facts.about, now.lesson) {
        way(Slot::Lesson, Telling { lesson, ..now }, because);
    }
    ways
}

/// The god somebody believes in most, and why if it was here.
fn own_god(world: &World, who: PersonId) -> Option<(God, Option<EventId>)> {
    let gods = world.gods.as_ref()?;
    let believes = |god: God| {
        let faith = gods.faith(who, god).filter(|f| f.believes())?;
        let why = faith.why(faith.strongest());
        let here = (why.land == world.homeland).then_some(why.event);
        Some((faith.trust.max(faith.fear), god, here))
    };
    let all = God::ALL.into_iter().filter_map(believes);
    // The first of equals.
    let most = all.reduce(|a, b| if b.0 > a.0 { b } else { a })?;
    Some((most.1, most.2))
}

/// The elder of somebody's parents who lived here and is dead, if they could have been
/// there by what the story says of when it was. With the last that was heard of them.
fn dead_parent(world: &World, who: PersonId, when: When) -> Option<(PersonId, EventId)> {
    let who = world.person(who);
    let parents = [who.mother, who.father].into_iter().flatten();
    let there = parents.filter(|p| {
        let person = world.person(*p);
        let born = Date::at(person.born).year as i32;
        person.is_dead() && !matches!(when, When::Year(year) if born > year)
    });
    let elder = there.min_by_key(|p| (world.person(*p).born, *p))?;
    Some((elder, *world.events.history(elder).last()?))
}

// ---- doer ------------------------------------------------------------------

/// The god the village holds most to, if a third of it does and clearly more than
/// to the other, and the event that last told of it.
pub fn power_here(world: &World) -> Option<(God, EventId)> {
    let gods = world.gods.as_ref()?;
    let heads = world.residents.len();
    let [you, rival] = God::ALL.map(|g| gods.believers(g));
    let god = if you > rival { God::You } else { God::Rival };
    let (most, other) = (you.max(rival), you.min(rival));
    let clear = most * 3 >= heads && most > other + heads / 10;
    let standing = gods.of(god);
    (clear && standing.lost.is_none()).then_some((god, standing.told.2))
}

// ---- hero ------------------------------------------------------------------

/// If nobody here ever knew them: what took them from here, if it is in the log. If
/// nobody is named yet, the same once nobody is left who was there.
fn unknown_since(world: &World, hero: Option<Hero>, tick: Tick) -> Option<Option<EventId>> {
    let Some(hero) = hero else {
        return before_all(world, tick).then_some(None);
    };
    if hero.land != world.homeland {
        return Some(None);
    }
    let (until, last) = match hero.who {
        Named::Person(id) => {
            let until = match world.people.get(id.index())?.status {
                Status::Resident => return None,
                Status::Dead { at } | Status::Moved { at, .. } => at,
                Status::Away { since } => since,
            };
            (until, world.events.history(id).last().copied())
        }
        Named::House(id) => match world.households.get(id.index())?.status {
            HouseholdStatus::Resident => return None,
            HouseholdStatus::Away { since } => (since, None),
            HouseholdStatus::Dissolved { at } => (at, None),
        },
    };
    before_all(world, until - KNEW_AT).then_some(last)
}

/// The greatest name here: of whoever has a part in most of the stories told and
/// works that stand, and in more than the one whom this story names. With the best
/// known story or the first work that says so. Nobody takes over more than
/// [`EVERYWHERE`] stories. Always of somebody real.
pub(super) fn great_name(
    world: &World,
    tales: &Tales,
    than: Option<&Held>,
) -> Option<(Hero, EventId)> {
    let own = than.and_then(|h| tales.get(h.tale)?.telling.hero);
    let others = tales.held.iter().filter(|h| Some(*h) != than);
    let told = others.filter_map(|h| {
        let tale = tales.get(h.tale)?;
        Some((tale.telling.hero?, tales.knowing(h.seat), tale.event))
    });
    let standing = world.works.built.iter().filter(|w| w.stands());
    let made = standing.filter_map(|w| {
        let who = Named::Person(w.champion?);
        let land = world.homeland;
        Some((Hero { land, who }, 0, w.begun))
    });
    // How many parts each has, and the best known of them.
    let mut names: BTreeMap<Hero, (usize, usize, EventId)> = BTreeMap::new();
    for (hero, known, event) in told.chain(made) {
        let name = names.entry(hero).or_insert((0, known, event));
        name.0 += 1;
        if known > name.1 {
            (name.1, name.2) = (known, event);
        }
    }
    let least = own.map_or(GREAT, |h| names.get(&h).map_or(0, |n| n.0) + 1);
    let in_stories = |hero: &Hero| {
        let tales = tales.held.iter().filter_map(|h| tales.get(h.tale));
        tales.filter(|t| t.telling.hero == Some(*hero)).count()
    };
    let great = names
        .iter()
        .filter(|(h, n)| Some(**h) != own && n.0 >= least && in_stories(h) < EVERYWHERE);
    // The first of equals.
    let greatest = great.reduce(|a, b| {
        if (b.1.0, b.1.1) > (a.1.0, a.1.1) {
            b
        } else {
            a
        }
    });
    greatest.map(|(hero, name)| (*hero, name.2))
}

// ---- number and when -------------------------------------------------------

/// The oldest of those who know the story and were not there, by what brought them
/// into the world or into the village.
fn teller(world: &World, tales: &Tales, held: &Held, tick: Tick) -> Option<EventId> {
    let tellers = world.residents.iter().map(|p| world.person(*p));
    let tellers = tellers.filter(|p| {
        p.born > tick && p.age(world.tick) >= TELLER_AGE && tales.knows(p.id, held.seat)
    });
    let oldest = tellers.min_by_key(|p| (p.born, p.id))?;
    Some(oldest.origin)
}

/// How long ago it seems once the last who could tell better is gone, and that end.
fn longer_ago(world: &World, now: When, tick: Tick) -> Option<(When, EventId)> {
    let (until, when) = match now {
        When::Year(_) => (tick, When::Grandparents),
        When::Grandparents => (tick + HEARD_OF, When::LongAgo),
        When::LongAgo => return None,
    };
    if !before_all(world, until) {
        return None;
    }
    let mut lately = world.events.iter().rev();
    let last = lately.find(|e| {
        let ends = matches!(e.kind, EventKind::Died { .. } | EventKind::Left { .. });
        let mut who = e.people.iter();
        ends && !e.approximate && who.any(|p| world.person(*p).born <= until)
    })?;
    Some((when, last.id))
}

// ---- place -----------------------------------------------------------------

/// Where people here point to when they tell it: a story from elsewhere to the like
/// of its place in their own village; their own of a work to its ruin, and one with a
/// god in it, if it was not about a work, to the shrine of that god.
fn told_there(world: &World, tale: &Tale) -> Option<(Spot, Vec<EventId>)> {
    let place = tale.telling.place;
    let works = world.works.built.iter();
    let shrines = world.gods.iter().flat_map(|g| &g.shrines);
    let mut shrines = shrines.filter(|s| s.stands());
    if place.land != world.homeland {
        let mut there = |spot| match spot {
            Spot::Village | Spot::Houses | Spot::Store | Spot::Fields | Spot::River => {
                Some((spot, Vec::new()))
            }
            Spot::Work(kind) => works
                .clone()
                .find(|w| w.kind == kind && w.stands())
                .map(|w| (spot, vec![w.event])),
            Spot::Ruin(kind) => works
                .clone()
                .find(|w| w.kind == kind && w.stage == Stage::Ruined)
                .map(|w| (spot, vec![w.event])),
            Spot::Shrine => shrines.next().map(|s| (spot, vec![s.event])),
        };
        return there(place.spot);
    }
    match place.spot {
        Spot::Ruin(_) | Spot::Shrine => None,
        Spot::Work(kind) => {
            let mut lost = works.filter(|w| w.stage == Stage::Ruined);
            let ruin = lost.find(|w| w.kind == kind)?;
            Some((Spot::Ruin(kind), vec![ruin.event]))
        }
        Spot::Village | Spot::Houses | Spot::Store | Spot::Fields | Spot::River => {
            let doer = tale.telling.doer?;
            let shrine = shrines.find(|s| s.god == doer)?;
            Some((Spot::Shrine, vec![shrine.event]))
        }
    }
}

// ---- lesson ----------------------------------------------------------------

/// The customs that a story of this kind has something to say about.
fn speaks_of(about: About) -> &'static [CustomKind] {
    use CustomKind::{Hearth, Newcomers, Rest, Sharing, Sparing, Stores};
    match about {
        About::Founding => &CustomKind::ALL,
        About::Hunger => &[Sharing, Stores, Sparing, Newcomers],
        About::Fever => &[Newcomers, Hearth, Rest],
        About::Fire => &[Hearth, Sharing, Rest],
        About::Gift => &[Rest, Sharing, Stores, Newcomers],
        About::Newcomers => &[Newcomers, Hearth, Sharing],
        About::Leaving => &[Hearth, Newcomers, Sharing],
        About::Raised(_) | About::Lost(_) => &[Stores, Hearth, Sparing, Rest],
        About::ShrineRaised(_) | About::ShrineLost(_) => &[Rest, Sharing],
        About::Way(form) => match form.kind() {
            Sharing => &[Sharing],
            Stores => &[Stores],
            Hearth => &[Hearth],
            Newcomers => &[Newcomers],
            Rest => &[Rest],
            Sparing => &[Sparing],
        },
    }
}

/// What the last 12 years here speak for more than for the lesson it has now, and the
/// events that did most to say so. How a custom came about says only that it is good,
/// whatever the years are like, as long as people keep to it.
pub fn lesson_here(world: &World, about: About, now: Moral) -> Option<(Moral, Vec<EventId>)> {
    if matches!(about, About::Way(form) if world.customs.form(form.kind()) == form) {
        return None;
    }
    let (form, weight, because) = leaning(world, speaks_of(about))?;
    let held = match now {
        Moral::Keep(form) => speaks_for(world, form),
        Moral::Nothing | Moral::Shun(_) => 0,
    };
    let lesson = Moral::Keep(form);
    (weight >= LEANS && weight > held && lesson != now).then_some((lesson, because))
}

/// What people take from it on the first day.
pub(super) fn first_lesson(world: &World, about: About, at: EventId) -> (Moral, Vec<EventId>) {
    match about {
        About::Lost(work) => (Moral::Shun(work), vec![at]),
        About::Way(form) => (Moral::Keep(form), vec![at]),
        _ => lesson_here(world, about, Moral::Nothing).unwrap_or((Moral::Nothing, Vec::new())),
    }
}

// ---- finds -----------------------------------------------------------------

/// What people take an old ruin for: what the best known story that would explain one
/// tells of, else the trouble they remember. With the telling, if it is a story, and
/// what it comes from.
pub(super) fn reading(world: &World, tales: &Tales) -> Option<(About, Option<Telling>, EventId)> {
    let explains = |about: &About| {
        matches!(
            about,
            About::Hunger | About::Fever | About::Fire | About::Leaving
        )
    };
    let told = tales.held.iter().filter_map(|h| {
        let tale = tales.get(h.tale)?;
        let about = tales.facts(tale)?.about;
        explains(&about).then_some((tales.knowing(h.seat), about, tale))
    });
    // The first of equals.
    if let Some((_, about, tale)) = told.reduce(|a, b| if b.0 > a.0 { b } else { a }) {
        return Some((about, Some(tale.telling), tale.event));
    }
    world.customs.memories.iter().rev().find_map(|m| {
        let about = match m.lesson {
            Lesson::HungerKilled | Lesson::StoreEmpty => About::Hunger,
            Lesson::LeftHungry | Lesson::LeftWorkless => About::Leaving,
            _ => return None,
        };
        Some((about, None, m.event))
    })
}
