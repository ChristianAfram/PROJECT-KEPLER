//! What a story can become where it is told. Everything here looks at the village as
//! it is today, and names the events that made it so. No dice.

use std::collections::BTreeMap;

use super::{before_all, leaves};
use crate::clock::{Date, Tick, YEAR};
use crate::customs::{CustomKind, Form, Lesson};
use crate::events::EventKind;
use crate::gods::{BELIEVES, Faith, Feeling, God};
use crate::ids::{EventId, PersonId};
use crate::people::{HouseholdStatus, Status};
use crate::systems::customs::{leaning, speaks_for};
use crate::tales::{
    About, Crowd, Doer, Facts, Held, Hero, Moral, Named, Scene, Slot, Spot, Tale, Tales, Telling,
    When,
};
use crate::works::{Stage, Work, WorkKind};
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
    if let Some((doer, why)) = behind_it(world, facts.about, &now)
        && now.doer != Some(doer)
    {
        let doer = Some(doer);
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
    if let Some((number, why)) = as_many(world, tales, held, facts) {
        way(Slot::Number, Telling { number, ..now }, vec![why]);
    }
    if let Some((when, last)) = longer_ago(world, now.when, facts.tick) {
        way(Slot::When, Telling { when, ..now }, vec![last]);
    }
    if let Some((spot, why)) = told_there(world, facts.about, tale) {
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
        && now.god() != Some(god)
    {
        let doer = Some(Doer::God(god));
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
    if let Some((spot, why)) = told_there(world, facts.about, tale) {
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
    let there = parents.filter(|p| world.person(*p).is_dead() && !was_born_later(world, *p, when));
    let elder = there.min_by_key(|p| (world.person(*p).born, *p))?;
    Some((elder, *world.events.history(elder).last()?))
}

fn was_born_later(world: &World, who: PersonId, when: When) -> bool {
    let born = Date::at(world.person(who).born).year as i32;
    matches!(when, When::Year(year) if born > year)
}

// ---- doer ------------------------------------------------------------------

/// Share of the village, percent, from which on it holds something of its own.
const HOLDS: usize = 33;
/// Share that has to hold to no god before it is said to have been luck. It weighs half,
/// for nobody has much to tell of luck.
const SOME: usize = 10;
/// What gods and luck count for in what is plainly the work of people, percent.
const IN_OUR_WORK: usize = 33;
/// What an open feud counts for: people sooner blame somebody than luck.
const A_FEUD: usize = 55;
/// What each work is worth to the name of who thought of it.
const A_WORK: usize = 40;
/// How sure those are of themselves who live by what the story teaches, and how much
/// of a bad conscience the others have.
const EARNED: usize = 45;
const AT_FAULT: usize = 45;

/// The god the village holds most to, if a third of it does and clearly more than
/// to the other, and the event that last told of it.
pub fn power_here(world: &World) -> Option<(God, EventId)> {
    let gods = world.gods.as_ref()?;
    let heads = world.residents.len();
    let [you, rival] = God::ALL.map(|g| gods.believers(g));
    let god = if you > rival { God::You } else { God::Rival };
    let (most, other) = (you.max(rival), you.min(rival));
    let clear = most * 100 >= heads * HOLDS && most > other + heads / 10;
    let standing = gods.of(god);
    (clear && standing.lost.is_none()).then_some((god, standing.told.2))
}

/// Who or what people here would say was behind it, and what makes them say so: of a
/// good thing whom they trust, of a bad one whom they fear or are at feud with, and
/// besides somebody great who is dead, luck or themselves. What weighs most, in
/// percent of the village; the first of equals. A people that never knew a god does not
/// ask.
pub fn behind_it(world: &World, about: About, told: &Telling) -> Option<(Doer, EventId)> {
    world.gods.as_ref()?;
    let feeling = leaves(about);
    let gods = gods_behind(world, feeling).map(|(share, doer, why)| match about {
        About::Founding
        | About::Newcomers
        | About::Leaving
        | About::Raised(_)
        | About::Lost(_)
        | About::Way(_) => (share * IN_OUR_WORK / 100, doer, why),
        _ => (share, doer, why),
    });
    let all = gods
        .into_iter()
        .chain(at_feud(world, feeling))
        .chain(great_dead(world, feeling, told))
        .chain(themselves(world, feeling, told.lesson));
    let most = all.reduce(|a, b| if b.0 > a.0 { b } else { a })?;
    Some((most.1, most.2))
}

type Weighed = (usize, Doer, EventId);

/// The god whom most here trust or fear, or luck, by those who hold to no god.
fn gods_behind(world: &World, feeling: Feeling) -> Option<Weighed> {
    let gods = world.gods.as_ref()?;
    let (mut heads, mut godless) = ([0; 2], 0);
    // One pass, for a village is large.
    for faith in gods.faith.values() {
        for (heads, faith) in heads.iter_mut().zip(faith) {
            *heads += usize::from(faith.of(feeling) >= BELIEVES);
        }
        godless += usize::from(!faith.iter().any(Faith::believes));
    }
    let share = |heads: usize| heads * 100 / world.residents.len().max(1);
    let known = God::ALL.into_iter().filter(|g| gods.of(*g).lost.is_none());
    let shares = known.map(|g| (share(heads[g as usize]), g));
    let most = shares.reduce(|a, b| if b.0 > a.0 { b } else { a });
    if let Some((share, god)) = most.filter(|m| m.0 >= HOLDS) {
        return Some((share, Doer::God(god), gods.of(god).told.2));
    }
    // What last moved the village in its faith.
    let last = God::ALL.map(|g| gods.of(g).told.2).into_iter().max()?;
    (share(godless) >= SOME).then_some((share(godless) / 2, Doer::Luck, last))
}

/// Of the two houses at feud since last, the one with fewer people behind it.
fn at_feud(world: &World, feeling: Feeling) -> Option<Weighed> {
    let ties = world.ties.as_ref().filter(|_| feeling == Feeling::Fear)?;
    let here = |p: &PersonId| world.person(*p).is_resident();
    let mut open = ties.feuds.iter().rev();
    let feud = open.find(|f| f.is_open() && f.heads.iter().all(here))?;
    let behind = |p: PersonId| -> i32 {
        let theirs = ties.all().iter().filter(|t| t.to == p);
        theirs.map(|t| t.warmth).sum()
    };
    let alone = feud.heads.into_iter().min_by_key(|p| (behind(*p), *p))?;
    let who = Doer::Somebody(Hero {
        land: world.homeland,
        who: Named::House(world.person(alone).household),
    });
    Some((A_FEUD, who, feud.latest))
}

/// Somebody dead who thought of most of what stands here, or of most of what fell, if
/// they could have been there by what the story says, and it does not name them already.
fn great_dead(world: &World, feeling: Feeling, told: &Telling) -> Option<Weighed> {
    let mut works: BTreeMap<PersonId, (usize, EventId)> = BTreeMap::new();
    for work in &world.works.built {
        let counts = match feeling {
            Feeling::Trust => work.stage == Stage::Standing,
            Feeling::Fear => work.stage == Stage::Ruined,
        };
        if let Some(who) = work.champion.filter(|_| counts) {
            works.entry(who).or_insert((0, work.event)).0 += 1;
        }
    }
    let land = world.homeland;
    let who = |p: PersonId| Hero {
        land,
        who: Named::Person(p),
    };
    let could = works.into_iter().filter(|(p, _)| {
        world.person(*p).is_dead()
            && told.hero != Some(who(*p))
            && !was_born_later(world, *p, told.when)
    });
    let (dead, (works, event)) = could.reduce(|a, b| if b.1.0 > a.1.0 { b } else { a })?;
    Some((works * A_WORK, Doer::Somebody(who(dead)), event))
}

/// The people themselves, if they do as the story teaches and it was good, or have
/// left off doing so and it was bad.
fn themselves(world: &World, feeling: Feeling, lesson: Moral) -> Option<Weighed> {
    let Moral::Keep(form) = lesson else {
        return None;
    };
    let custom = world.customs.get(form.kind());
    let weight = match feeling {
        Feeling::Trust if custom.form == form => EARNED,
        Feeling::Fear if custom.form != form && custom.since > 0 => AT_FAULT,
        _ => return None,
    };
    Some((weight, Doer::Ourselves, custom.event))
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

/// How many it befell, as those tell it who were not there. If the like of it has
/// happened since, as many as then, for that is what they have seen. Else fewer if it
/// has a name in it, for then it is the story of that one, and more if it has none.
fn as_many(world: &World, tales: &Tales, held: &Held, facts: &Facts) -> Option<(Crowd, EventId)> {
    let now = tales.get(held.tale)?.telling;
    let everybody_saw = matches!(
        facts.about,
        About::Founding
            | About::Raised(_)
            | About::Lost(_)
            | About::ShrineRaised(_)
            | About::ShrineLost(_)
            | About::Way(_)
    );
    let lately = |e: &EventId| {
        let event = world.events.get(*e);
        event.is_some_and(|e| world.tick - e.tick < HEARD_OF)
    };
    let like = held.like.filter(|l| !everybody_saw && lately(&l.1));
    if let Some((number, event)) = like {
        return (number != now.number).then_some((number, event));
    }
    let number = match now.hero {
        Some(_) => now.number.fewer(),
        None => now.number.more(),
    };
    // A day that everybody saw was never that of one alone.
    let number = number.filter(|n| *n != Crowd::One || !everybody_saw)?;
    Some((number, teller(world, tales, held, facts.tick)?))
}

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

/// Where people here point to when they tell it. Of a work to its ruin, and else, the
/// first there is: a ruin that such a trouble could have left, the shrine of the god who
/// was behind it, the work that has to do with it, and where people come together.
/// A story from elsewhere first moves to the like of its place in their own village.
fn told_there(world: &World, about: About, tale: &Tale) -> Option<(Spot, Vec<EventId>)> {
    let place = tale.telling.place;
    let works = || world.works.built.iter();
    let standing = |kind| works().find(|w| w.kind == kind && w.stands());
    let fallen = |kind| works().find(|w| w.kind == kind && w.stage == Stage::Ruined);
    let shrines = world.gods.iter().flat_map(|g| &g.shrines);
    let mut shrines = shrines.filter(|s| s.stands());
    if place.land != world.homeland {
        let of = |work: Option<&Work>| work.map(|w| (place.spot, vec![w.event]));
        return match place.spot {
            Spot::Village | Spot::Houses | Spot::Store | Spot::Fields | Spot::River => {
                Some((place.spot, Vec::new()))
            }
            Spot::Work(kind) => of(standing(kind)),
            Spot::Ruin(kind) => of(fallen(kind)),
            Spot::Shrine => shrines.next().map(|s| (place.spot, vec![s.event])),
        };
    }
    let (left, concerned): (&[WorkKind], &[WorkKind]) = match about {
        About::Raised(kind) | About::Lost(kind) => {
            let ruin = fallen(kind).filter(|_| standing(kind).is_none())?;
            let spot = Spot::Ruin(kind);
            return (spot != place.spot).then(|| (spot, vec![ruin.event]));
        }
        About::ShrineRaised(_) | About::ShrineLost(_) => return None,
        About::Hunger => (
            &[WorkKind::Storehouse, WorkKind::Mill, WorkKind::Channel],
            &[WorkKind::Storehouse, WorkKind::Barn],
        ),
        About::Fever => (&[WorkKind::Healer], &[WorkKind::Healer]),
        About::Fire => (&WorkKind::ALL, &[]),
        About::Leaving => (&[WorkKind::Hall, WorkKind::Smithy], &[WorkKind::Hall]),
        About::Gift => (&[], &[WorkKind::Storehouse]),
        About::Founding | About::Newcomers | About::Way(_) => (&[], &[WorkKind::Hall]),
    };
    let ruin = left.iter().find_map(|kind| fallen(*kind));
    let ruin = ruin.map(|w| (Spot::Ruin(w.kind), w.event));
    let shrine = || {
        let god = tale.telling.god()?;
        let shrine = shrines.find(|s| s.god == god)?;
        Some((Spot::Shrine, shrine.event))
    };
    let work = || {
        let work = concerned.iter().find_map(|kind| standing(*kind))?;
        Some((Spot::Work(work.kind), work.event))
    };
    let meeting = || {
        let rest = world.customs.get(CustomKind::Rest);
        let spot = match rest.form {
            Form::Feast => Spot::Store,
            Form::Fireside => Spot::Houses,
            Form::MiddayRest => Spot::River,
            _ => Spot::Village,
        };
        (spot, rest.event)
    };
    // What was given was given at the store, whoever gave it.
    let found = match about {
        About::Gift => ruin.or_else(work).or_else(shrine),
        _ => ruin.or_else(shrine).or_else(work),
    };
    let (spot, why) = found.unwrap_or_else(meeting);
    (spot != place.spot).then(|| (spot, vec![why]))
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
