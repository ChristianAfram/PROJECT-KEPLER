//! People who live lives: scripts that see what `life::known` and `life::evening` show
//! and nothing else.
#![allow(dead_code)]

use kepler_sim::clock::{HOUR, Tick};
use kepler_sim::customs::Form;
use kepler_sim::life::{self, Choice, Evening, Known, Moment, Relation};
use kepler_sim::people::Occupation;
use kepler_sim::{
    Bonds, Command, EventId, EventKind, Homeland, PersonId, Realm, Roads, Sim, Tradition, WithGods,
    WithMyths, World,
};

/// A world of one land with everything there is.
pub fn found(land: Homeland, seed: u64) -> Sim {
    let sim = Sim::found_among(land, seed, Tradition::Living, WithGods::On);
    sim.with_ties(Bonds::On).with_myths(WithMyths::On)
}

pub fn realm(seed: u64) -> Realm {
    let realm = Realm::found_among(seed, Tradition::Living, Roads::Open, WithGods::On);
    realm.with_ties(Bonds::On).with_myths(WithMyths::On)
}

/// What somebody would decide next this evening, if anything.
pub type Way = fn(&Known, &Evening) -> Option<Choice>;

/// The same of whoever has something in mind.
pub trait Wills: Copy + Fn(&Known, &Evening) -> Option<Choice> {}
impl<T: Copy + Fn(&Known, &Evening) -> Option<Choice>> Wills for T {}

/// The first of what is open that `wanted` ranks highest above nothing.
fn best(evening: &Evening, wanted: impl Fn(Choice) -> i32) -> Option<Choice> {
    let ranked = evening.open.iter().map(|o| (wanted(o.choice), o.choice));
    let ranked = ranked.filter(|(rank, _)| *rank > 0);
    // Of equals the first.
    ranked.rev().max_by_key(|(rank, _)| *rank).map(|r| r.1)
}

/// How somebody stands to who sees them.
fn is(known: &Known, evening: &Evening, who: PersonId) -> Option<(Relation, i32)> {
    let mut all = evening.beside.iter().chain(&known.people);
    all.find(|p| p.id == who).map(|p| (p.is, p.age))
}

/// Whether somebody has decided this before, granted or not.
fn before(known: &Known, choice: Choice) -> bool {
    let mut past = known.remembers.iter();
    past.any(|m| m.what == Moment::Chose(choice))
}

/// Feeds who is in need, makes peace, wants a family and a kinder village.
pub fn peacemaker(known: &Known, evening: &Evening) -> Option<Choice> {
    let me = &known.who;
    best(evening, |choice| match choice {
        Choice::Give(_) => 90,
        Choice::Forgive(_) => 80,
        Choice::Court(who) => match is(known, evening, who) {
            Some((Relation::Love, _)) => 75,
            Some((Relation::Friend | Relation::Liked, _)) => 72,
            Some((Relation::Grudge | Relation::Disliked, _)) | None => 0,
            Some((_, age)) => 70 - (age - me.age).abs(),
        },
        Choice::Stay => 20,
        Choice::SpeakForCustom(Form::PoorHelped | Form::ByHead | Form::Welcome) => 15,
        Choice::SpeakForCustom(Form::Feast | Form::Fireside | Form::WeeklyDay) => 10,
        _ => 0,
    })
}

/// Wants to be somebody: a craft that pays, a name in the village, no beggars.
pub fn climber(known: &Known, evening: &Evening) -> Option<Choice> {
    let me = &known.who;
    best(evening, |choice| match choice {
        Choice::Trade(Occupation::Crafter) => 90,
        Choice::SpeakForWork(_) => 80,
        Choice::Deny(_) => 60,
        Choice::SpeakForCustom(Form::ByPurse | Form::DeepStores | Form::GreatHouse) => 50,
        // Not before there is something to offer.
        Choice::Court(who) if me.age >= 28 => match is(known, evening, who) {
            Some((Relation::Grudge | Relation::Disliked, _)) | None => 0,
            Some((_, age)) => 40 - (age - me.age).abs(),
        },
        Choice::Refuse(_) if me.age < 28 => 30,
        _ => 0,
    })
}

/// Is bound to nobody, quarrels, and would see the world.
pub fn wanderer(known: &Known, evening: &Evening) -> Option<Choice> {
    let me = &known.who;
    best(evening, |choice| match choice {
        Choice::LeadOut if me.age >= 30 => 90,
        Choice::Go if me.age >= 45 => 60,
        Choice::Trade(_) if !before(known, choice) => 50,
        Choice::Court(who) if me.age >= 22 => match is(known, evening, who) {
            Some((Relation::Love | Relation::Friend, _)) => 80,
            _ => 0,
        },
        Choice::Quarrel(who) => match is(known, evening, who) {
            Some((Relation::Disliked | Relation::Grudge, _)) => 40,
            _ => 0,
        },
        Choice::TurnAway(_) => 10,
        _ => 0,
    })
}

/// Would leave the village another than it was, and says or does each thing once.
pub fn founder(known: &Known, evening: &Evening) -> Option<Choice> {
    best(evening, |choice| match choice {
        _ if before(known, choice) => 0,
        Choice::SpeakForCustom(_) => 90,
        Choice::Pray(_) => 80,
        Choice::SpeakForWork(_) => 70,
        Choice::Court(_) => 60,
        Choice::Give(_) | Choice::Forgive(_) => 50,
        _ => 0,
    })
}

/// Speaks for these ways when they come up, one of a kind, every year until the village
/// keeps to it, and again when it might give it up. Lives as anybody does besides.
pub fn devoted(known: &Known, evening: &Evening, to: &[Form]) -> Option<Choice> {
    let spoken = || {
        known.remembers.iter().filter_map(|m| match m.what {
            Moment::Chose(Choice::SpeakForCustom(form)) => Some(form),
            _ => None,
        })
    };
    best(evening, |choice| match choice {
        Choice::SpeakForCustom(form) if spoken().any(|f| f == form) => 90,
        Choice::SpeakForCustom(form)
            if to.contains(&form) && spoken().all(|f| f.kind() != form.kind()) =>
        {
            85
        }
        Choice::SpeakForCustom(_) => 0,
        _ if before(known, choice) => 0,
        Choice::Pray(_) => 80,
        Choice::Court(_) => 60,
        Choice::Give(_) | Choice::Forgive(_) => 50,
        _ => 0,
    })
}

/// Does whatever comes to mind, for as long as there is time.
pub fn restless(known: &Known, evening: &Evening) -> Option<Choice> {
    let mind = known.remembers.len() + evening.beside.len();
    let taken = evening.open.get(mind % evening.open.len().max(1));
    taken.map(|o| o.choice)
}

/// Decides nothing.
pub fn nobody(_: &Known, _: &Evening) -> Option<Choice> {
    None
}

/// A grown villager who has most of their life before them: the unmarried first, and
/// the youngest of them.
pub fn somebody_young(world: &World, nth: usize) -> PersonId {
    let mut grown: Vec<PersonId> = world.residents.clone();
    grown.retain(|p| world.person(*p).age(world.tick) >= life::LIVED_FROM);
    grown.sort_by_key(|p| {
        let p = world.person(*p);
        (p.partner.is_some(), std::cmp::Reverse(p.born), p.id)
    });
    grown[nth]
}

pub fn kind(world: &World, event: EventId) -> &EventKind {
    &world.events.get(event).expect("logged").kind
}

/// Whether the player lives or waits for an heir to grow up.
pub fn goes_on(world: &World) -> bool {
    let ended = |k: &EventKind| matches!(k, EventKind::LineEnded | EventKind::LifeLeft);
    let begun = |k: &EventKind| matches!(k, EventKind::LifeTaken);
    let last = world.events.iter().rev().map(|e| &e.kind);
    let last = last.into_iter().find(|k| ended(k) || begun(k));
    last.is_some_and(begun)
}

/// Live until `end`, or until the line has ended. Everything chosen, in order.
pub fn live(sim: &mut Sim, way: impl Wills, end: Tick) -> Vec<EventId> {
    live_and_look(sim, way, end, None, |_| true)
}

/// The same, but one choice does not come to mind, and somebody looks on at every
/// evening and says whether to go on.
pub fn live_and_look(
    sim: &mut Sim,
    way: impl Wills,
    end: Tick,
    never: Option<Choice>,
    mut look: impl FnMut(&World) -> bool,
) -> Vec<EventId> {
    let mut chosen = Vec::new();
    while sim.world().tick < end && goes_on(sim.world()) {
        let evening = life::next_evening(sim.world().tick);
        if evening >= end {
            break;
        }
        sim.advance(evening - sim.world().tick);
        if !look(sim.world()) {
            return chosen;
        }
        chosen.extend(evening_of(sim, way, never));
        sim.advance(3 * HOUR);
    }
    sim.advance((end - sim.world().tick).max(0));
    chosen
}

/// Decide what there is time for. It is evening.
pub fn evening_of(sim: &mut Sim, way: impl Wills, never: Option<Choice>) -> Vec<EventId> {
    let mut chosen = Vec::new();
    while let Some(choice) = next(sim.world(), way, never) {
        let command = sim.apply(Command::Choose { choice });
        let accepted = EventKind::Command(Command::Choose { choice });
        assert_eq!(*kind(sim.world(), command), accepted);
        chosen.push(EventId(command.0 + 1));
    }
    chosen
}

pub fn next(world: &World, way: impl Wills, never: Option<Choice>) -> Option<Choice> {
    let (known, mut evening) = (life::known(world)?, life::evening(world)?);
    evening.open.retain(|o| Some(o.choice) != never);
    way(&known, &evening)
}
