//! What a village tells of its past: how stories come about, spread, change, teach
//! and are forgotten.
//!
//! Owns [`crate::tales::Tales`]. Runs once a year, last but for the life the player
//! lives, and does nothing in a world without myths. What happens, in this order:
//! - Telling. Whoever knows a story may tell it at home, and children learn it there;
//!   few forget. A story is told less once it is [`FRESH`] old, unless it is taught or
//!   the like of it has happened since. Which of the stories somebody knows is a bit
//!   each. A story that the last who knew it took with them is gone.
//! - Changing, in `change`. What the village is today says what a story can become:
//!   whom it fears, thanks and is at feud with says who was behind it, where it meets
//!   and what lies in ruins says where it was, and the last time the like of it
//!   happened how many it befell. Of several the one that weighs most;
//!   dice say only whether it does, one slot at a time and at most once in 10 years.
//!   A teaching changes a tenth as often.
//! - Two stories of one kind may run together.
//! - A new one, in `news`: the greatest thing of the year that a tenth of the village
//!   lived through, unless it is told already. With [`MOST_HELD`] told, it is told
//!   only if more people lived through it than know the least known, which is
//!   forgotten for it.
//!   How a custom came about is such a thing if it was somebody's doing more than that
//!   of the times. That story stays fresh and says the same for as long as people keep
//!   to the custom.
//! - Old ruins, of which nobody knows the end, are read by the story that people know
//!   best, or by what they remember. A custom so old that nobody saw it begin may be
//!   given a story that never was.
//! - Teaching. What most know, and what is told at a standing shrine, children are
//!   brought up on, first of all that of which the like happened last:
//!   `systems::customs` counts it and `systems::works` begins nothing that is
//!   shunned. How a custom that is kept came about is taught at home, by doing so,
//!   and needs no shrine. A teaching has to be renewed within 12 years or it lapses,
//!   which is not logged.
//! - Told by one person, when the player who lives their life decides so ([`tell`]).
//!   Those they stand beside know the story from then on, and it is fresh again. They
//!   can have it another way, out of what they know themselves (`change::by_one`), and
//!   the village has it so from then on if who they said it to agrees.
//!
//! Stories go over the road with families and with caravans that sold something: see
//! [`carried`] and `World::hear_tale`, which [`crate::realm`] calls. What a story does
//! for the gods in it is one number, [`Keepers::keeps`], which slows how trust and fear fade.
//!
//! `approximate`: who told whom is not logged, only what became of the story.

mod change;
mod news;

pub use change::{behind_it, lesson_here, possible, power_here};

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::clock::{DAY, Tick, YEAR};
use crate::customs::CustomKind;
use crate::events::{EventKind, Find};
use crate::gods::{Feeling, God, did};
use crate::homeland::Homeland;
use crate::ids::{EventId, PersonId};
use crate::people::Status;
use crate::systems::System;
use crate::tales::{
    About, Crowd, Doer, Facts, Held, Hero, Known, MOST_HELD, Moral, Root, Scene, Slot, Spot, Tale,
    TaleId, Tales, Telling, When,
};
use crate::ties;
use crate::works::{Stage, WorkKind};
use crate::world::World;

/// From this age on people know stories.
const LISTENS_AT: i32 = 6;
/// Chances in 256 that somebody learns a story within a year if it is told at home,
/// that they pick it up elsewhere if everybody else knows it, and that they forget
/// it, a teaching or a story with a god in it more rarely.
const LEARNT_AT_HOME: u32 = 70;
const LEARNT_OUTSIDE: u32 = 40;
/// The same once it is not fresh any more, and how long it is.
const OLD_AT_HOME: u32 = 2;
const OLD_OUTSIDE: u32 = 1;
const FRESH: Tick = 30 * YEAR;
const FORGOTTEN: u32 = 12;
const HOLY_FORGOTTEN: u32 = 6;
/// The last few who know a story hold on to it.
const LAST_FEW: usize = 3;
/// How long people on the road are still listed with what they knew at home.
const ON_THE_WAY: Tick = 90 * DAY;

/// Least time between two changes of one story.
pub const BETWEEN_CHANGES: Tick = 10 * YEAR;
/// Chance a year that a story changes then if it can, and how much rarer that is
/// with a teaching.
const CHANGES: f64 = 0.3;
const TEACHING_CHANGES: f64 = CHANGES / 10.0;
/// Chance a year that two stories of one kind run together.
const MERGES: f64 = 0.15;
/// A story of the same kind is not told anew before the old one is so old.
const RETOLD: Tick = 25 * YEAR;

/// Age of a ruin from which people come upon it, and the chance a year that they do.
const OLD_RUIN: Tick = 40 * YEAR;
const FINDS: f64 = 0.08;
/// Age of a custom from which people ask where it comes from, the chance a year that
/// somebody has an answer, and from what age on they are believed.
const OLD_CUSTOM: Tick = 60 * YEAR;
const EXPLAINS: f64 = 0.02;
const ELDER: i32 = 50;

/// Share of the village that has to know a story before it is taught, percent, and
/// most teachings at a time.
const TAUGHT_AT: usize = 60;
const MOST_TAUGHT: usize = 2;
/// How often a teaching is renewed: in the last year in which customs still remember
/// it, so that nothing slips in between.
pub const RENEWED: Tick = 11 * YEAR;
/// Share of a year's fading of trust or fear that a story with that god in it makes
/// good, permille.
const KEEPS: i32 = 300;

/// Chances that a listener in the village picks up a story that somebody brought.
const LISTENS: f64 = 0.5;

/// How many of those who know a story longest are asked besides a dreamer.
const ELDERS_ASKED: usize = 3;

pub struct TalesSystem;

impl System for TalesSystem {
    const NAME: &'static str = "tales";
    const PERIOD: Tick = YEAR;

    fn run(world: &mut World) {
        let Some(mut tales) = world.tales.take() else {
            return;
        };
        let news = news::since(world, tales.heard);
        let listening = tell_at_home(world, &mut tales);
        if !world.residents.is_empty() {
            change_some(world, &mut tales);
            run_together(world, &mut tales);
            tell_of(world, &mut tales, news);
            find(world, &mut tales);
            explain(world, &mut tales);
            teach(world, &mut tales, listening);
        }
        tales.heard = world.events.len();
        world.tales = Some(tales);
    }
}

// ---- who knows it ----------------------------------------------------------

fn listeners(world: &World) -> impl Iterator<Item = PersonId> {
    // Asked of everybody every year, so without counting anybody's years.
    let born_by = world.tick - Tick::from(LISTENS_AT) * YEAR;
    let old_enough = move |p: &PersonId| world.person(*p).born <= born_by;
    world.residents.iter().copied().filter(old_enough)
}

/// Returns how many are old enough to know a story.
fn tell_at_home(world: &mut World, tales: &mut Tales) -> usize {
    let now = world.tick;
    // Whoever came back still knows what they knew.
    for (p, known) in std::mem::take(&mut tales.away) {
        match world.person(p).status {
            Status::Resident => tales.known.set(p, tales.known.of(p) | known),
            Status::Away { since } | Status::Moved { at: since, .. }
                if now - since < ON_THE_WAY =>
            {
                tales.away.insert(p, known);
            }
            _ => {}
        }
    }
    // What the last who knew a story did here, if they are gone.
    let mut gone: [Option<EventId>; MOST_HELD] = [None; MOST_HELD];
    let here = |p: PersonId| world.person(p).is_resident();
    let left: Vec<(PersonId, u8)> = tales.known.people().filter(|(p, _)| !here(*p)).collect();
    for (p, known) in left {
        tales.known.set(p, 0);
        if !matches!(world.person(p).status, Status::Dead { .. }) {
            tales.away.insert(p, known);
        }
        let last = world.events.history(p).last().copied();
        for (seat, gone) in gone.iter_mut().enumerate() {
            if known >> seat & 1 != 0 {
                *gone = (*gone).max(last);
            }
        }
    }
    let mut listeners = Vec::with_capacity(world.residents.len());
    listeners.extend(self::listeners(world).map(|p| (p, world.person(p).household)));
    let mut homes = vec![0_u8; world.households.len()];
    for (p, home) in &listeners {
        homes[home.index()] |= tales.known.of(*p);
    }
    // The chances for each seat: to forget, to learn at home and to learn elsewhere.
    let mut chances = [[0_u8; MOST_HELD]; 3];
    for held in &tales.held {
        let seat = usize::from(held.seat);
        let holy = held.taught.is_some() || god_in(tales, held).is_some();
        let heads = tales.knowing(held.seat);
        let forgets = match heads {
            0..=LAST_FEW => 0,
            _ if holy => HOLY_FORGOTTEN,
            _ => FORGOTTEN,
        };
        let (inside, outside) = match held.taught {
            None if now - held.fresh >= FRESH => (OLD_AT_HOME, OLD_OUTSIDE),
            _ => (LEARNT_AT_HOME, LEARNT_OUTSIDE),
        };
        let outside = outside * heads as u32 / (listeners.len() as u32).max(1);
        for (chances, one) in chances.iter_mut().zip([forgets, inside + outside, outside]) {
            chances[seat] = one as u8;
        }
    }
    let chances = chances.map(u64::from_le_bytes);
    let mut dice = world.dice("tales at home");
    for (p, home) in &listeners {
        let luck = dice.bytes();
        let (known, home) = (tales.known.of(*p), homes[home.index()]);
        let turns = turned(luck, known, home, chances);
        if turns != 0 {
            tales.known.set(*p, known ^ turns);
        }
    }
    tales.known.trim();
    for held in tales.held.clone() {
        if tales.knowing(held.seat) == 0 {
            let last = gone[usize::from(held.seat)];
            forget(world, tales, held.seat, last);
        }
    }
    listeners.len()
}

fn god_in(tales: &Tales, held: &Held) -> Option<God> {
    tales.get(held.tale)?.telling.god()
}

/// The seats in which luck is below the chance: to forget what they know, to learn what
/// is known at home, or what is not. All eight at once, a byte each, for everybody is
/// asked every year. No chance is above 127.
fn turned(luck: [u8; 8], known: u8, home: u8, [forget, inside, outside]: [u64; 3]) -> u8 {
    const HIGH: u64 = 0x8080_8080_8080_8080;
    // Each bit as a whole byte.
    let spread = |bits: u8| {
        let bits = (u64::from(bits) * 0x0101_0101_0101_0101) & 0x8040_2010_0804_0201;
        (((bits + !HIGH) & HIGH) >> 7) * 0xff
    };
    let (known, home) = (spread(known), spread(home));
    let chances = (forget & known) | (inside & home & !known) | (outside & !home & !known);
    let luck = u64::from_le_bytes(luck);
    let below = !((luck & !HIGH) + (HIGH - chances)) & !luck & HIGH;
    ((below >> 7).wrapping_mul(0x0102_0408_1020_4080) >> 56) as u8
}

/// Nobody tells the story in this seat any more, because of what is named, and of
/// what it was.
fn forget(world: &mut World, tales: &mut Tales, seat: u8, why: Option<EventId>) {
    let Some(at) = tales.held.iter().position(|h| h.seat == seat) else {
        return;
    };
    let held = tales.held.remove(at);
    let Some(tale) = tales.get(held.tale) else {
        return;
    };
    let causes: Vec<EventId> = why.into_iter().chain([tale.event]).collect();
    let tale = id(world, held.tale);
    world.emit(EventKind::TaleForgotten { tale }, &causes);
    tales.clear(seat);
}

fn id(world: &World, nth: u32) -> TaleId {
    TaleId {
        home: world.homeland,
        nth,
    }
}

fn next_id(world: &World, tales: &Tales) -> TaleId {
    id(world, tales.made.len() as u32)
}

// ---- changing --------------------------------------------------------------

/// Put this telling, which `event` made, in the place of what is held at `at`.
fn retell(world: &World, tales: &mut Tales, at: usize, tale: Tale, slots: &[Slot]) {
    tales.made.push(tale);
    let held = &mut tales.held[at];
    held.tale = tales.made.len() as u32 - 1;
    held.changed = world.tick;
    // Another lesson has to be taught anew.
    if slots.iter().any(|s| matches!(s, Slot::Lesson | Slot::Doer)) {
        held.taught = None;
    }
}

fn change_some(world: &mut World, tales: &mut Tales) {
    let mut dice = world.dice("tales changed");
    for at in 0..tales.held.len() {
        let held = tales.held[at];
        let chance = match held.taught {
            Some(_) => TEACHING_CHANGES,
            None => CHANGES,
        };
        if world.tick - held.changed < BETWEEN_CHANGES || !dice.chance(chance) {
            continue;
        }
        let ways = change::possible(world, tales, &held);
        if !ways.is_empty() {
            let way = dice.pick(&ways);
            change(world, tales, at, way.slot, way.telling, &way.because);
        }
    }
}

/// One slot of the story held at `at` is told otherwise, first of all because of
/// `because` if it was a dream, else because of the telling before.
fn change(
    world: &mut World,
    tales: &mut Tales,
    at: usize,
    slot: Slot,
    telling: Telling,
    because: &[EventId],
) {
    let old = tales.held[at].tale;
    let Some(before) = tales.get(old).copied() else {
        return;
    };
    let tale = next_id(world, tales);
    let causes: Vec<EventId> = [before.event]
        .into_iter()
        .chain(because.iter().copied())
        .collect();
    let event = world.emit(EventKind::TaleChanged { tale, slot }, &causes);
    let new = Tale {
        event,
        from: [Some(id(world, old)), None],
        first: before.first,
        telling,
    };
    retell(world, tales, at, new, &[slot]);
}

fn run_together(world: &mut World, tales: &mut Tales) {
    let about = |tales: &Tales, h: &Held| {
        let tale = tales.get(h.tale)?;
        Some(tales.facts(tale)?.about)
    };
    let held = tales.held.clone();
    let twins = held.iter().enumerate().find_map(|(i, a)| {
        let kind = about(tales, a);
        let mut later = held.iter().skip(i + 1);
        Some((a, later.find(|b| about(tales, b) == kind)?))
    });
    let Some((a, b)) = twins else { return };
    if !world.dice("tales merged").chance(MERGES) {
        return;
    }
    // Of equals the older one.
    let (main, other) = if tales.knowing(b.seat) > tales.knowing(a.seat) {
        (*b, *a)
    } else {
        (*a, *b)
    };
    let of = |h: &Held| tales.get(h.tale).copied();
    let (Some(x), Some(y)) = (of(&main), of(&other)) else {
        return;
    };
    let telling = x.telling.merged(&y.telling);
    let tale = next_id(world, tales);
    let event = world.emit(EventKind::TalesMerged { tale }, &[x.event, y.event]);
    let new = Tale {
        event,
        from: [Some(id(world, main.tale)), Some(id(world, other.tale))],
        first: x.first,
        telling,
    };
    let slots: Vec<Slot> = x.telling.differs(&telling).collect();
    tales.join(other.seat, main.seat);
    tales.held.retain(|h| h.seat != other.seat);
    tales.clear(other.seat);
    let at = tales.held.iter().position(|h| h.seat == main.seat);
    let at = at.unwrap_or(0);
    retell(world, tales, at, new, &slots);
    tales.held[at].fresh = main.fresh.max(other.fresh);
}

// ---- new ones --------------------------------------------------------------

/// Whether people live today as this story says they came to.
fn is_lived_by(world: &World, tales: &Tales, held: &Held) -> bool {
    let facts = tales.get(held.tale).and_then(|t| tales.facts(t));
    let about = facts.map(|f| f.about);
    matches!(about, Some(About::Way(form)) if world.customs.form(form.kind()) == form)
}

/// A free seat for a story that so many know, if need be that of the least known,
/// which is still held then. Why they live as they do people do not forget for news.
fn seat_for(world: &World, tales: &Tales, heads: usize) -> Option<u8> {
    let taken = |seat: &u8| tales.held.iter().any(|h| h.seat == *seat);
    let free = (0..MOST_HELD as u8).find(|s| !taken(s));
    free.or_else(|| {
        let others = tales.held.iter().filter(|h| !is_lived_by(world, tales, h));
        let known = others.map(|h| (tales.knowing(h.seat), h.seat));
        let (least, seat) = known.min()?;
        (least < heads).then_some(seat)
    })
}

/// The village begins to tell a story, which `event` made and these people know.
fn begin(world: &mut World, tales: &mut Tales, seat: u8, tale: Tale, knowing: &[PersonId]) {
    forget(world, tales, seat, Some(tale.event));
    tales.made.push(tale);
    tales.held.push(Held {
        tale: tales.made.len() as u32 - 1,
        seat,
        changed: world.tick,
        fresh: world.tick,
        taught: None,
        like: None,
    });
    for p in knowing {
        tales.known.learn(*p, seat);
    }
}

/// The story of this kind that is told here.
fn told_of(tales: &Tales, about: About) -> Option<(&Held, &Tale)> {
    let held = tales.held.iter().filter_map(|h| {
        let tale = tales.get(h.tale)?;
        (tales.facts(tale)?.about == about).then_some((h, tale))
    });
    held.max_by_key(|(h, _)| tales.knowing(h.seat))
}

fn tell_of(world: &mut World, tales: &mut Tales, mut news: Vec<news::Happening>) {
    let now = world.tick;
    for at in 0..tales.held.len() {
        let tale = tales.get(tales.held[at].tale);
        let about = tale.and_then(|t| Some(tales.facts(t)?.about));
        // Whoever does as they were shown is told why.
        let lived_by = is_lived_by(world, tales, &tales.held[at]);
        let like = news.iter().find(|new| Some(new.about) == about);
        if lived_by || like.is_some() {
            tales.held[at].fresh = now;
        }
        if let Some(like) = like {
            tales.held[at].like = Some((like.number, like.at));
        }
    }
    news.retain(|new| {
        told_of(tales, new.about).is_none_or(|(_, old)| {
            let since = tales.facts(old).map_or(0, |f| f.tick);
            now - since >= RETOLD && new.number > old.telling.number
        })
    });
    // The first of equals.
    let greatest = news.into_iter().rev().max_by_key(|n| n.share);
    let Some(new) = greatest else { return };
    let knowing = new.witnesses(world);
    let Some(seat) = seat_for(world, tales, knowing.len()).filter(|_| !knowing.is_empty()) else {
        return;
    };
    let land = world.homeland;
    let (lesson, taught_by) = change::first_lesson(world, new.about, new.at);
    let year = crate::clock::Date::at(new.tick).year;
    let telling = Telling {
        doer: new.credited.map(|c| Doer::God(c.0)),
        hero: new.hero.map(|(who, _)| Hero { land, who }),
        number: new.number,
        when: When::Year(year as i32),
        place: Scene {
            land,
            spot: new.spot,
        },
        lesson,
    };
    let tale = next_id(world, tales);
    let causes: Vec<EventId> = [new.at]
        .into_iter()
        .chain(new.credited.map(|c| c.1))
        .chain(new.hero.map(|h| h.1))
        .chain(taught_by)
        .collect();
    let facts = Facts {
        root: Root::Lived,
        about: new.about,
        at: world.here(new.at),
        tick: new.tick,
        truly: who_did(world, new.at, telling.god()),
        first: telling,
    };
    let event = world.emit(EventKind::TaleBorn { tale }, &causes);
    tales.facts.insert(tale, facts);
    begin(world, tales, seat, first(event, tale, telling), &knowing);
}

fn first(event: EventId, first: TaleId, telling: Telling) -> Tale {
    Tale {
        event,
        from: [None, None],
        first,
        telling,
    }
}

/// The god who had a hand in it, by the log: whom people name, if that one had.
fn who_did(world: &World, what: EventId, named: Option<God>) -> Option<God> {
    let had = |g: &God| did(&world.events, what, *g);
    named.filter(had).or_else(|| God::ALL.into_iter().find(had))
}

// ---- finds, and what is made up --------------------------------------------

/// What ended a work, as the log has it.
fn end_of(world: &World, ruined: EventId) -> About {
    let causes = world.events.get(ruined).map_or(&[][..], |e| &e.causes);
    let causes = causes.iter().filter_map(|c| world.events.get(*c));
    let mut ends = causes.filter_map(|cause| match cause.kind {
        EventKind::LightningStruck { .. } => Some(About::Fire),
        EventKind::GranaryLow { .. } | EventKind::GranaryEmpty => Some(About::Hunger),
        EventKind::Died { reason, .. } => Some(match reason {
            crate::events::DeathReason::Fever => About::Fever,
            crate::events::DeathReason::Starvation | crate::events::DeathReason::Weakness => {
                About::Hunger
            }
            _ => About::Leaving,
        }),
        EventKind::Left { .. } => Some(About::Leaving),
        _ => None,
    });
    ends.next().unwrap_or(About::Leaving)
}

/// Whether nobody who lives here was born before then.
fn before_all(world: &World, tick: Tick) -> bool {
    world.residents.iter().all(|p| world.person(*p).born > tick)
}

fn grown(world: &World, from: i32) -> Vec<PersonId> {
    let old = listeners(world).filter(|p| world.person(*p).age(world.tick) >= from);
    old.collect()
}

/// People come upon an old ruin and tell what they make of it.
fn find(world: &mut World, tales: &mut Tales) {
    let now = world.tick;
    let told = |event| {
        let mut held = tales.held.iter().filter_map(|h| tales.get(h.tale));
        held.any(|t| tales.facts(t).is_some_and(|f| f.at == world.here(event)))
    };
    let old = world.works.built.iter().enumerate().find(|(_, w)| {
        let gone = w.stage == Stage::Ruined && now - w.since >= OLD_RUIN;
        gone && !told(w.event) && before_all(world, w.since)
    });
    let Some((index, work)) = old else { return };
    let work = *work;
    if !world.dice("ruins found").chance(FINDS) {
        return;
    }
    let Some((read_as, like, because)) = change::reading(world, tales) else {
        return;
    };
    let knowing = grown(world, ELDER);
    let Some(seat) = seat_for(world, tales, knowing.len()) else {
        return;
    };
    let find = Find::Work(index as u32);
    let right = read_as == end_of(world, work.event);
    let found = EventKind::RuinFound {
        find,
        read_as,
        right,
    };
    let found = world.emit(found, &[work.event, because]);
    let telling = Telling {
        doer: like.and_then(|t| t.doer),
        hero: None,
        number: Crowd::Many,
        when: When::Grandparents,
        place: Scene {
            land: world.homeland,
            spot: Spot::Ruin(work.kind),
        },
        lesson: like.map_or(Moral::Shun(work.kind), |t| t.lesson),
    };
    let facts = Facts {
        root: Root::Found,
        about: read_as,
        at: world.here(work.event),
        tick: work.since,
        truly: who_did(world, work.event, telling.god()),
        first: telling,
    };
    let tale = next_id(world, tales);
    let event = world.emit(EventKind::TaleBorn { tale }, &[found, work.event]);
    tales.facts.insert(tale, facts);
    begin(world, tales, seat, first(event, tale, telling), &knowing);
}

/// What a story that explains a custom of this kind is about.
fn explained_by(kind: CustomKind) -> About {
    match kind {
        CustomKind::Sharing | CustomKind::Stores | CustomKind::Sparing => About::Hunger,
        CustomKind::Hearth => About::Leaving,
        CustomKind::Newcomers => About::Newcomers,
        CustomKind::Rest => About::Gift,
    }
}

/// Somebody has an answer to why people do as they do.
fn explain(world: &mut World, tales: &mut Tales) {
    let now = world.tick;
    let explained = |c: &crate::customs::Custom| {
        let mut told = tales.held.iter().filter_map(|h| tales.get(h.tale));
        told.any(|t| t.telling.lesson == Moral::Keep(c.form))
            || told_of(tales, explained_by(c.form.kind())).is_some()
    };
    let old = world
        .customs
        .held
        .iter()
        .find(|c| now - c.since >= OLD_CUSTOM && before_all(world, c.since) && !explained(c));
    let Some(&custom) = old else { return };
    if tales.held.len() == MOST_HELD || !world.dice("tales made up").chance(EXPLAINS) {
        return;
    }
    let knowing = grown(world, ELDER);
    let Some(seat) = seat_for(world, tales, knowing.len()).filter(|_| !knowing.is_empty()) else {
        return;
    };
    let power = change::power_here(world);
    let name = change::great_name(world, tales, None);
    let telling = Telling {
        doer: power.map(|p| Doer::God(p.0)),
        hero: name.map(|n| n.0),
        number: Crowd::Many,
        when: When::LongAgo,
        place: Scene {
            land: world.homeland,
            spot: Spot::Village,
        },
        lesson: Moral::Keep(custom.form),
    };
    let facts = Facts {
        root: Root::MadeUp,
        about: explained_by(custom.form.kind()),
        at: world.here(custom.event),
        tick: custom.since,
        truly: None,
        first: telling,
    };
    let causes = [Some(custom.event), power.map(|p| p.1), name.map(|n| n.1)];
    let causes: Vec<EventId> = causes.into_iter().flatten().collect();
    let tale = next_id(world, tales);
    let event = world.emit(EventKind::TaleMadeUp { tale }, &causes);
    tales.facts.insert(tale, facts);
    begin(world, tales, seat, first(event, tale, telling), &knowing);
}

// ---- teaching --------------------------------------------------------------

fn teach(world: &mut World, tales: &mut Tales, listening: usize) {
    let Some(gods) = &world.gods else { return };
    let standing = gods.shrines.iter().filter(|s| s.stands());
    let shrines: Vec<(God, EventId)> = standing.map(|s| (s.god, s.event)).collect();
    let still = |held: &Held| {
        let last = held.taught.and_then(|e| world.events.get(e));
        last.is_some_and(|e| world.tick - e.tick < RENEWED)
    };
    let lesson = |held: &Held| Some(tales.get(held.tale)?.telling.lesson);
    let going_on = || tales.held.iter().filter(|h| still(h));
    let mut taught: Vec<Moral> = going_on().filter_map(lesson).collect();
    let at_shrines = going_on().filter(|h| !is_lived_by(world, tales, h));
    let mut at_shrines = at_shrines.count();
    let mut due: Vec<usize> = (0..tales.held.len())
        .filter(|at| !still(&tales.held[*at]))
        .collect();
    // Of equals one that is taught already.
    due.sort_by_key(|at| {
        let held = &tales.held[*at];
        let lived_by = is_lived_by(world, tales, held);
        (!lived_by, Reverse(held.fresh), held.taught.is_none())
    });
    for at in due {
        let held = tales.held[at];
        let Some(tale) = tales.get(held.tale).copied() else {
            continue;
        };
        // At the shrine of the god in it, if that one stands.
        let of_doer = shrines.iter().find(|s| Some(s.0) == tale.telling.god());
        let shrine = of_doer.or(shrines.first()).map(|s| s.1);
        // Why people live as they do is taught by living so.
        let lived_by = is_lived_by(world, tales, &held);
        let place = if lived_by {
            Some(None)
        } else {
            shrine.filter(|_| at_shrines < MOST_TAUGHT).map(Some)
        };
        let most = tales.knowing(held.seat) * 100 >= listening * TAUGHT_AT;
        let room = !taught.iter().any(|t| same_matter(*t, tale));
        let teachable = most && room && tale.telling.lesson != Moral::Nothing;
        let Some(shrine) = place.filter(|_| teachable) else {
            tales.held[at].taught = None;
            continue;
        };
        taught.push(tale.telling.lesson);
        at_shrines += usize::from(!lived_by);
        let causes: Vec<EventId> = [tale.event]
            .into_iter()
            .chain(shrine)
            .chain(held.taught)
            .collect();
        let tale = id(world, held.tale);
        let kind = match held.taught {
            None => EventKind::TaleTaught { tale },
            Some(_) => EventKind::TeachingRenewed { tale },
        };
        tales.held[at].taught = Some(world.emit(kind, &causes));
    }
}

/// Whether a lesson speaks of the same custom or work as this story.
fn same_matter(lesson: Moral, tale: Tale) -> bool {
    match (lesson, tale.telling.lesson) {
        (Moral::Keep(a), Moral::Keep(b)) => a.kind() == b.kind(),
        (a, b) => a == b,
    }
}

/// How long a story that this teaching is about has been told, if it says how the
/// custom came about that it speaks for.
pub(super) fn told_for(world: &World, taught: EventId) -> Option<Tick> {
    let taught = world.events.get(taught)?;
    let (EventKind::TaleTaught { tale }
    | EventKind::TeachingRenewed { tale }
    | EventKind::TeachingSplit { tale, .. }) = taught.kind
    else {
        return None;
    };
    let tales = world.tales.as_ref()?;
    let tale = tales.get(tale.nth)?;
    let facts = tales.facts(tale)?;
    match (facts.about, tale.telling.lesson) {
        (About::Way(way), Moral::Keep(form)) if way == form => Some(taught.tick - facts.tick),
        _ => None,
    }
}

/// Whether children are brought up here on that this work brings no luck.
pub fn shunned(world: &World, work: WorkKind) -> bool {
    let tales = world.tales.iter();
    let mut taught = tales.flat_map(|t| {
        let taught = t.held.iter().filter(|h| h.taught.is_some());
        taught.filter_map(|h| t.get(h.tale))
    });
    taught.any(|t| t.telling.lesson == Moral::Shun(work))
}

/// Which stories make somebody hold on to what they feel for a god.
pub(super) struct Keepers<'a> {
    known: Option<&'a Known>,
    /// The seats of those for each god and each of what they leave people with.
    seats: BTreeMap<(God, Feeling), u8>,
}

impl<'a> Keepers<'a> {
    pub fn of(world: &'a World) -> Self {
        let mut seats: BTreeMap<_, u8> = BTreeMap::new();
        for (tales, held) in world
            .tales
            .iter()
            .flat_map(|t| t.held.iter().map(move |h| (t, h)))
        {
            let tale = tales.get(held.tale);
            let of_god = tale.and_then(|t| Some((t.telling.god()?, leaves(tales.facts(t)?.about))));
            if let Some(of) = of_god {
                *seats.entry(of).or_default() |= 1 << held.seat;
            }
        }
        let known = world.tales.as_ref().map(|t| &t.known);
        Self { known, seats }
    }

    /// Share of a year's fading that the stories somebody knows make good, permille.
    /// Always less than all of it.
    pub fn keeps(&self, person: PersonId, god: God, feeling: Feeling) -> i32 {
        let known = self.known.map_or(0, |k| k.of(person));
        match self.seats.get(&(god, feeling)) {
            Some(seats) if known & seats != 0 => KEEPS,
            _ => 0,
        }
    }
}

/// What it leaves people with towards the god who did it.
pub fn leaves(about: About) -> Feeling {
    match about {
        About::Founding
        | About::Gift
        | About::Newcomers
        | About::Raised(_)
        | About::ShrineRaised(_)
        | About::Way(_) => Feeling::Trust,
        About::Hunger
        | About::Fever
        | About::Fire
        | About::Leaving
        | About::Lost(_)
        | About::ShrineLost(_) => Feeling::Fear,
    }
}

// ---- over the road ---------------------------------------------------------

/// A story on its way to another land.
pub(crate) struct Carried {
    from: Homeland,
    /// Its number there, and what made that telling.
    tale: TaleId,
    told: EventId,
    first: TaleId,
    telling: Telling,
    facts: Facts,
    /// What the people in it are called.
    names: Vec<(Hero, String)>,
}

/// The story that most of these people know, as it was told when they set out.
pub(crate) fn carried(world: &World, by: &[PersonId], set_out: Tick) -> Option<Carried> {
    let tales = world.tales.as_ref()?;
    let knowing = |h: &Held| by.iter().filter(|p| tales.knew(**p, h.seat)).count();
    let known = tales.held.iter().map(|h| (knowing(h), h));
    let known = known.filter(|(heads, _)| *heads > 0);
    // Of equals the one told longest.
    let (_, held) = known.rev().max_by_key(|(heads, _)| *heads)?;
    let mut nth = held.tale;
    let mut tale = tales.get(nth)?;
    // What it became after they left they cannot know.
    while world.events.get(tale.event)?.tick > set_out {
        nth = tale.from[0].filter(|t| t.home == world.homeland)?.nth;
        tale = tales.get(nth)?;
    }
    let facts = *tales.facts(tale)?;
    let heroes = tale.telling.names().chain(facts.first.names());
    let named = |h: Hero| (h, crate::narrate::hero_name(world, tales, h));
    Some(Carried {
        from: world.homeland,
        tale: id(world, nth),
        told: tale.event,
        first: tale.first,
        telling: tale.telling,
        facts,
        names: heroes.map(named).collect(),
    })
}

impl World {
    /// `tellers`, who came with the event `came`, tell a story they brought.
    pub(crate) fn hear_tale(&mut self, brought: Carried, came: EventId, tellers: &[PersonId]) {
        let Some(mut tales) = self.tales.take() else {
            return;
        };
        let known = tales.held.iter().find(|h| {
            let here = tales.get(h.tale);
            here.is_some_and(|t| t.first == brought.first)
        });
        if let Some(known) = known.copied() {
            // They learn how it is told here.
            for p in tellers {
                tales.known.learn(*p, known.seat);
            }
        } else {
            let mut dice = self.dice(&format!("told by e{}", came.0));
            let mut knowing: Vec<PersonId> = listeners(self).collect();
            knowing.retain(|p| dice.chance(LISTENS) || tellers.contains(p));
            if let Some(seat) =
                seat_for(self, &tales, knowing.len()).filter(|_| !knowing.is_empty())
            {
                let tale = next_id(self, &tales);
                let heard = EventKind::TaleHeard {
                    tale,
                    from: brought.from,
                    told: brought.told,
                };
                let event = self.emit(heard, &[came]);
                tales.facts.insert(brought.first, brought.facts);
                let names = brought.names.into_iter();
                tales
                    .names
                    .extend(names.filter(|(h, _)| h.land != self.homeland));
                let new = Tale {
                    event,
                    from: [Some(brought.tale), None],
                    first: brought.first,
                    telling: brought.telling,
                };
                begin(self, &mut tales, seat, new, &knowing);
            }
        }
        self.tales = Some(tales);
    }
}

// ---- told by one person ----------------------------------------------------

fn seat_of(world: &World, who: PersonId, tale: TaleId) -> Option<(usize, Held)> {
    let (at, _) = held_here(world, tale)?;
    let tales = world.tales.as_ref()?;
    let held = tales.held[at];
    tales.knows(who, held.seat).then_some((at, held))
}

/// What somebody could tell this evening: every story they know as it is told, and
/// with each slot as they might have it, if people have not only just got used to
/// another one. With the event that made the story what it is.
pub(super) fn to_tell(world: &World, who: PersonId) -> Vec<(TaleId, Option<Slot>, EventId)> {
    let Some(tales) = &world.tales else {
        return Vec::new();
    };
    let mut all = Vec::new();
    for held in tales.held.iter().filter(|h| tales.knows(who, h.seat)) {
        let Some(tale) = tales.get(held.tale) else {
            continue;
        };
        let nth = id(world, held.tale);
        all.push((nth, None, tale.event));
        if world.tick - held.changed >= BETWEEN_CHANGES {
            let ways = change::by_one(world, tales, held, who);
            all.extend(ways.iter().map(|w| (nth, Some(w.slot), tale.event)));
        }
    }
    all
}

/// Somebody tells a story to those they stand beside. Who cannot bear them does not
/// listen. A story that has just been told so is fresh again.
pub(super) fn tell(world: &mut World, who: PersonId, tale: TaleId, to: &[PersonId]) {
    let Some((at, held)) = seat_of(world, who, tale) else {
        return;
    };
    let listens = |p: &PersonId| {
        let felt = world.ties.as_ref().map_or(0, |t| t.warmth(*p, who));
        felt >= 0 && world.person(*p).age(world.tick) >= LISTENS_AT
    };
    let hearing: Vec<PersonId> = to.iter().copied().filter(listens).collect();
    let now = world.tick;
    if let Some(tales) = &mut world.tales {
        hearing
            .iter()
            .for_each(|p| tales.known.learn(*p, held.seat));
        tales.held[at].fresh = now;
    }
}

/// The village has it as this person told it, because of the word of who agreed.
pub(super) fn retell_as(
    world: &mut World,
    who: PersonId,
    tale: TaleId,
    slot: Slot,
    agreed: EventId,
) {
    let Some((at, held)) = seat_of(world, who, tale) else {
        return;
    };
    let Some(mut tales) = world.tales.take() else {
        return;
    };
    let mut ways = change::by_one(world, &tales, &held, who).into_iter();
    if let Some(way) = ways.find(|w| w.slot == slot) {
        let because: Vec<EventId> = [agreed].into_iter().chain(way.because).collect();
        change(world, &mut tales, at, slot, way.telling, &because);
    }
    world.tales = Some(tales);
}

// ---- dreams ----------------------------------------------------------------

/// What a story becomes in a dream that this god sends: a slot as it was first told,
/// or as doer whoever it was. Where that was the other god, the sender.
fn dreamt(facts: &Facts, now: &Telling, god: God, slot: Slot) -> Telling {
    match slot {
        Slot::Doer => Telling {
            doer: facts.truly.map(|_| Doer::God(god)),
            ..*now
        },
        _ => now.with(slot, &facts.first),
    }
}

/// The place of a story among those held here, and the telling.
fn held_here(world: &World, tale: TaleId) -> Option<(usize, &Tale)> {
    let tales = world.tales.as_ref()?;
    let here = tale.home == world.homeland;
    let mut held = tales.held.iter();
    let at = held.position(|h| here && h.tale == tale.nth)?;
    Some((at, tales.get(tale.nth)?))
}

/// Whether a dream of this god would put something in this story that is not there.
/// `None` if it is not told here.
pub(crate) fn dream_changes(world: &World, god: God, tale: TaleId, slot: Slot) -> Option<bool> {
    let (_, held) = held_here(world, tale)?;
    let facts = world.tales.as_ref()?.facts(held)?;
    Some(dreamt(facts, &held.telling, god, slot) != held.telling)
}

/// Somebody has dreamt how it was, because of the deed. The village tells it so from
/// now on if it is them it listens to, and not one of the elders who know the story.
pub(crate) fn dream(
    world: &mut World,
    god: God,
    person: PersonId,
    tale: TaleId,
    slot: Slot,
    deed: EventId,
) {
    let Some((at, _)) = held_here(world, tale) else {
        return;
    };
    let Some(mut tales) = world.tales.take() else {
        return;
    };
    let held = tales.held[at];
    let found = tales.get(held.tale).copied();
    let found = found.and_then(|t| Some((t, *tales.facts(&t)?)));
    if let Some((before, facts)) = found {
        let mut elders: Vec<PersonId> = listeners(world)
            .filter(|p| *p != person && tales.knows(*p, held.seat))
            .collect();
        elders.sort_by_key(|p| (world.person(*p).born, *p));
        elders.truncate(ELDERS_ASKED);
        let could: Vec<PersonId> = [person].into_iter().chain(elders).collect();
        let (followed, tie) = ties::spokesman(world, &could).unwrap_or((person, Vec::new()));
        tales.known.learn(person, held.seat);
        if followed == person {
            let telling = dreamt(&facts, &before.telling, god, slot);
            let because: Vec<EventId> = [deed].into_iter().chain(tie).collect();
            change(world, &mut tales, at, slot, telling, &because);
        } else {
            let kind = EventKind::DreamPassedOver { tale, slot };
            let home = Some(world.person(person).household);
            let causes: Vec<EventId> = [deed].into_iter().chain(tie).collect();
            let tick = world.tick;
            let people = [person, followed];
            world.events.push(tick, kind, &causes, &people, home, false);
        }
    }
    world.tales = Some(tales);
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::customs::{Custom, Form, Lesson, Memory, Tradition};
    use crate::gods::WithGods;
    use crate::life::Choice;
    use crate::sim::Sim;
    use crate::tales::{Named, WithMyths};
    use crate::ties::{Bonds, Feud};
    use crate::works::{Idea, WHOLE, Work};

    fn world(years: i64) -> World {
        let land = Homeland::Valley;
        let sim = Sim::found_among(land, 5, Tradition::Living, WithGods::On);
        let mut sim = sim.with_ties(Bonds::On).with_myths(WithMyths::On);
        sim.advance_years(years);
        sim.into_world()
    }

    #[test]
    fn eight_seats_at_once_are_as_one_after_the_other() {
        let chances = [
            [12, 6, 0, 127, 1, 12, 70, 2],
            [110; 8],
            [3, 0, 40, 1, 2, 5, 9, 127],
        ];
        let packed = chances.map(u64::from_le_bytes);
        let mut draw = crate::dice::Dice::new(1, "seats", 0);
        for _ in 0..10_000 {
            let (luck, bits) = (draw.bytes(), draw.bytes());
            let (known, home) = (bits[0], bits[1]);
            let one = |seat: usize| {
                let which = match (known >> seat & 1, home >> seat & 1) {
                    (1, _) => 0,
                    (_, 1) => 1,
                    _ => 2,
                };
                u8::from(luck[seat] < chances[which][seat]) << seat
            };
            let each = (0..8).fold(0, |turns, seat| turns | one(seat));
            assert_eq!(turned(luck, known, home, packed), each);
        }
    }

    /// Everybody knows a story of this kind, with this lesson.
    fn told(world: &mut World, about: About, lesson: Moral) -> usize {
        let mut tales = world.tales.take().unwrap();
        let tale = next_id(world, &tales);
        let telling = Telling {
            doer: None,
            hero: None,
            number: Crowd::Many,
            when: When::LongAgo,
            place: Scene {
                land: world.homeland,
                spot: Spot::Village,
            },
            lesson,
        };
        let root = EventId(0);
        let facts = Facts {
            root: Root::Lived,
            about,
            at: world.here(root),
            tick: 0,
            truly: None,
            first: telling,
        };
        let event = world.emit(EventKind::TaleBorn { tale }, &[root]);
        tales.facts.insert(tale, facts);
        let knowing: Vec<PersonId> = listeners(world).collect();
        let seat = seat_for(world, &tales, knowing.len()).unwrap();
        begin(
            world,
            &mut tales,
            seat,
            first(event, tale, telling),
            &knowing,
        );
        world.tales = Some(tales);
        world.tales.as_ref().unwrap().held.len() - 1
    }

    /// The village turns to a form because of these, of which that lesson counts most.
    fn turn_to(world: &mut World, form: Form, lesson: Lesson, causes: &[EventId]) -> EventId {
        let kind = form.kind();
        let changed = EventKind::CustomChanged {
            kind,
            from: world.customs.form(kind),
            to: form,
            lesson,
            years: 2,
        };
        let event = world.emit(changed, causes);
        world.customs.held[kind as usize] = Custom {
            form,
            since: world.tick,
            event,
        };
        event
    }

    #[test]
    fn how_a_custom_came_about_is_told_if_it_was_somebodys_doing() {
        let form = Form::PoorHelped;
        let choice = Choice::SpeakForCustom(form);
        let answered = EventKind::Answered { choice, yes: true };
        let shown = EventKind::WayShown {
            from: Homeland::Snow,
            form,
            kept: EventId(0),
        };
        let settled = EventKind::Settled {
            from: Homeland::Snow,
            set_out: EventId(0),
        };
        for (lesson, spoken) in [
            (Lesson::Urged, true),
            (Lesson::Shown, false),
            (Lesson::LeftHungry, true),
        ] {
            let mut world = world(1);
            let (asked, asker) = (world.residents[3], world.residents[5]);
            let home = world.person(asker).household;
            let heard = world.events.len();
            let now = world.tick;
            let deed = if spoken {
                let who = [asked, asker];
                let events = &mut world.events;
                events.push(now, answered.clone(), &[EventId(0)], &who, None, false)
            } else {
                let (causes, home) = (&[EventId(0)], Some(home));
                let came = world
                    .events
                    .push(now, settled.clone(), causes, &[], home, false);
                world.emit(shown.clone(), &[came])
            };
            let changed = turn_to(&mut world, form, lesson, &[deed]);
            let mut tales = world.tales.take().unwrap();
            let news = news::since(&world, heard);
            tell_of(&mut world, &mut tales, news);
            let told = told_of(&tales, About::Way(form)).map(|(_, t)| *t);
            if lesson == Lesson::LeftHungry {
                assert_eq!(told, None, "the times did it");
                continue;
            }
            let told = told.expect("told");
            let who = if spoken {
                Named::Person(asker)
            } else {
                Named::House(home)
            };
            assert_eq!(told.telling.hero.map(|h| h.who), Some(who));
            assert_eq!(told.telling.lesson, Moral::Keep(form));
            assert_eq!(world.events.get(told.event).unwrap().causes[0], changed);
            // It says the same, whatever the years say, until they do otherwise.
            for (n, lesson) in [Lesson::StoreEmpty; 6].into_iter().enumerate() {
                world.customs.memories.push(Memory {
                    lesson,
                    tick: now - n as Tick * YEAR,
                    event: deed,
                    with: None,
                });
            }
            let about = About::Way(form);
            assert_eq!(lesson_here(&world, about, told.telling.lesson), None);
            turn_to(&mut world, Form::ByPurse, Lesson::StoreEmpty, &[deed]);
            let turned = lesson_here(&world, about, told.telling.lesson);
            assert_eq!(turned.map(|l| l.0), Some(Moral::Keep(Form::HandsFirst)));
        }
    }

    #[test]
    fn a_ruin_is_read_as_each_people_knows_trouble() {
        for about in [About::Hunger, About::Fever, About::Fire, About::Leaving] {
            let mut world = world(0);
            told(&mut world, about, Moral::Nothing);
            let read = change::reading(&world, world.tales.as_ref().unwrap());
            assert_eq!(read.map(|r| r.0), Some(about));
        }
    }

    #[test]
    fn what_children_are_taught_to_shun_nobody_begins() {
        let mut world = world(0);
        let at = told(
            &mut world,
            About::Lost(WorkKind::Mill),
            Moral::Shun(WorkKind::Mill),
        );
        assert!(!shunned(&world, WorkKind::Mill), "told, but not taught");
        let taught = world.emit(EventKind::Founding, &[]);
        world.tales.as_mut().unwrap().held[at].taught = Some(taught);
        assert!(shunned(&world, WorkKind::Mill) && !shunned(&world, WorkKind::Smithy));
        let mut waits = |kind| {
            world.works.idea = Some(Idea {
                kind,
                person: world.residents[0],
                since: 0,
                event: EventId(0),
            });
            crate::systems::works::waits_for(&world)
        };
        assert_eq!(waits(WorkKind::Mill), Some(crate::works::Wait::Shunned));
        assert_ne!(waits(WorkKind::Smithy), Some(crate::works::Wait::Shunned));
    }

    /// A mill that lightning burnt long before anybody here was born.
    fn old_ruin(world: &mut World) {
        let struck = EventKind::LightningStruck {
            mark: crate::commands::Mark::Work(0),
        };
        let struck = world.emit(struck, &[EventId(0)]);
        let event = fallen(world, struck, world.tick - 200 * YEAR);
        assert_eq!(end_of(world, event), About::Fire);
    }

    fn fallen(world: &mut World, why: EventId, since: Tick) -> EventId {
        let work = WorkKind::Mill;
        let event = world.emit(EventKind::WorkRuined { work, nth: 0 }, &[why]);
        world.works.built.push(Work {
            kind: work,
            nth: 0,
            stage: Stage::Ruined,
            since,
            condition: WHOLE,
            done: 1,
            wanted: 1,
            champion: None,
            begun: event,
            event,
        });
        event
    }

    #[test]
    fn an_old_ruin_is_found_once_and_read_rightly_or_wrongly() {
        for (about, rightly) in [(About::Fire, true), (About::Hunger, false)] {
            let mut world = world(0);
            told(&mut world, about, Moral::Nothing);
            old_ruin(&mut world);
            let mut tales = world.tales.take().unwrap();
            let before = world.events.len();
            for _ in 0..200 {
                world.tick += DAY;
                find(&mut world, &mut tales);
            }
            let new: Vec<_> = world.events.iter().skip(before).collect();
            let [found, born] = new[..] else {
                panic!("{new:?}");
            };
            let EventKind::RuinFound { read_as, right, .. } = found.kind else {
                panic!("{found:?}");
            };
            assert_eq!((read_as, right), (about, rightly));
            assert!(born.causes.contains(&found.id));
            let told = tales.get(tales.held[1].tale).unwrap();
            assert_eq!(tales.facts(told).unwrap().root, Root::Found);
        }
    }

    #[test]
    fn who_leaves_no_longer_counts_but_takes_the_story_along() {
        let mut world = world(0);
        told(&mut world, About::Fire, Moral::Nothing);
        let mut tales = world.tales.take().unwrap();
        let gone = world.residents.remove(0);
        world.people[gone.index()].status = Status::Away { since: world.tick };
        tell_at_home(&mut world, &mut tales);
        assert!(!tales.knows(gone, 0) && tales.knew(gone, 0));
        assert!(tales.knowing(0) <= world.residents.len());
        world.tick += ON_THE_WAY;
        tell_at_home(&mut world, &mut tales);
        assert!(!tales.knew(gone, 0));
        // An empty village tells nothing.
        world.residents.clear();
        for person in &mut world.people {
            person.status = Status::Away { since: world.tick };
        }
        tell_at_home(&mut world, &mut tales);
        assert!(tales.held.is_empty());
        let last = world.events.iter().last().unwrap();
        assert!(matches!(last.kind, EventKind::TaleForgotten { .. }));
    }

    /// Two villages alike but for one work that fell, and the same story in both.
    #[test]
    fn a_story_changes_as_the_village_that_tells_it_allows() {
        let mut here = world(0);
        told(&mut here, About::Raised(WorkKind::Mill), Moral::Nothing);
        let tales = here.tales.as_mut().unwrap();
        tales.made[0].telling.place.spot = Spot::Work(WorkKind::Mill);
        let mut there = here.clone();
        let now = there.tick;
        let event = fallen(&mut there, EventId(0), now);
        let place = |world: &World| {
            let tales = world.tales.as_ref().unwrap();
            let ways = possible(world, tales, &tales.held[0]);
            let way = ways.into_iter().find(|w| w.slot == Slot::Place);
            way.map(|w| (w.telling.place.spot, w.because))
        };
        assert_eq!(place(&here), None);
        assert_eq!(
            place(&there),
            Some((Spot::Ruin(WorkKind::Mill), vec![event]))
        );
    }

    /// The same hunger in villages that differ in one thing each.
    #[test]
    fn whom_people_blame_depends_on_the_village() {
        let mut plain = world(0);
        told(&mut plain, About::Hunger, Moral::Keep(Form::PoorHelped));
        let blamed = |world: &World, about| {
            let tales = world.tales.as_ref().unwrap();
            let told = tales.get(tales.held[0].tale).unwrap().telling;
            behind_it(world, about, &told).map(|b| b.0)
        };
        let feared = |world: &mut World, fear| {
            let gods = world.gods.as_mut().unwrap();
            gods.standing[God::You as usize].told = (0, 0, EventId(0));
            gods.standing[God::Rival as usize].told = (0, fear, EventId(0));
        };
        feared(&mut plain, 0);
        assert_eq!(blamed(&plain, About::Hunger), Some(Doer::Luck));

        let mut godly = plain.clone();
        feared(&mut godly, 900);
        let rival = Some(Doer::God(God::Rival));
        assert_eq!(blamed(&godly, About::Hunger), rival);
        assert_ne!(blamed(&godly, About::Gift), rival, "nobody trusts it");

        // They fed their poor once.
        let mut ashamed = plain.clone();
        ashamed.customs.held[CustomKind::Sharing as usize].since = 1;
        feared(&mut ashamed, 200);
        assert_eq!(blamed(&ashamed, About::Hunger), Some(Doer::Ourselves));

        let heads = [plain.residents[0], plain.residents[9]];
        let home = plain.person(heads[0]).household;
        plain.ties.as_mut().unwrap().feuds.push(Feud {
            heads,
            first: heads,
            since: 0,
            began: EventId(0),
            latest: EventId(0),
            ended: None,
        });
        let who = Hero {
            land: Homeland::Valley,
            who: Named::House(home),
        };
        assert_eq!(blamed(&plain, About::Hunger), Some(Doer::Somebody(who)));
        assert_ne!(blamed(&plain, About::Gift), Some(Doer::Somebody(who)));
    }

    /// The least of many tries, so that a busy machine does not count.
    #[test]
    fn a_year_of_stories_costs_no_more_than_the_limit() {
        let mut world = world(60);
        assert!(!world.tales.as_ref().unwrap().held.is_empty());
        let year_ago = world.tick - YEAR;
        let since = world.events.iter().filter(|e| e.tick <= year_ago).count();
        world.tales.as_mut().unwrap().heard = since;
        let least = (0..200).map(|_| {
            let mut world = world.clone();
            // A fresh copy has no room in its log, and the first event would move it all.
            world.emit(EventKind::HungerEnded, &[EventId(0)]);
            let started = Instant::now();
            TalesSystem::run(&mut world);
            started.elapsed()
        });
        let least = least.min().unwrap();
        println!(
            "a year of stories among {} people, with {} events: {least:?}",
            world.residents.len(),
            world.events.len() - since
        );
        assert!(cfg!(debug_assertions) || least <= Duration::from_micros(50));
    }
}
