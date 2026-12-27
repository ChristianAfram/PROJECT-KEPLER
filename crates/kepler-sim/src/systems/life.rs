//! The life the player lives: taking it up, deciding something in it, and in whom it
//! goes on. See [`crate::life`] for what a will is and who comes after.
//!
//! Runs daily, last of all, and does nothing in a world without lives or while nobody
//! is lived in. Everything else here answers a command.
//! - An evening. Once a season there are three hours in which something can be decided,
//!   and every decision takes half an hour of it or more. What can be decided comes
//!   from who stands beside (`questions`). The same thing is not decided twice within a
//!   year, nor while they hold to it. The world never waits for a decision.
//! - Asking. Who courts, wants a trade, offers peace, speaks for something or would lead
//!   others out, or tells a story otherwise than it is told, needs another to agree. They answer (`Answered`) by what they feel for
//!   who asks, by their temper, by how often they were asked and by how things are; luck decides only between. The tie
//!   is a cause of the answer where they would have told a stranger something else.
//! - A choice that needs nobody, or was granted, becomes a will. What comes of it is up
//!   to the system that owns the decision: `demography` for trades and weddings, `ties`
//!   for food, quarrels and peace, `works` and `customs` for what is spoken for,
//!   `faith` for prayer, `migration` for who goes. A story is told at once (`tales`). It cites the `Chosen`, or the
//!   `Answered`.
//! - `KeptCompany`: an evening spent on somebody who did not say no brings the two
//!   closer, once a month.
//! - What it costs the god: while it lives a life it answers no prayer, for to use a
//!   power is to give that life up for good (`commands`).
//! - Death. The heir is found as the dead are let go (`ties`), and lived on in the same
//!   day if grown. Until a child is grown nature lives for them.
//!
//! `approximate`: to lead others out is to leave together, as long as nobody can found a
//! place of their own. While somebody is away from the village their life goes on
//! without the player, and ends or comes back with them.

use crate::clock::{DAY, HOUR, MONTH, Tick, YEAR};
use crate::commands::Command;
use crate::customs::Tradition;
use crate::events::{EventKind, Refusal};
use crate::gods::God;
use crate::ids::{EventId, PersonId};
use crate::life::{self, Choice, LIVED_FROM, Lives, Passing, Will};
use crate::people::{Occupation, Person};
use crate::systems::{System, customs, demography, migration, tales, works};
use crate::ties::{TieKind, Trait};
use crate::world::World;

/// How long somebody holds to what they decided before they ask themselves again.
const AGAIN_AFTER: Tick = YEAR;
/// Most houses asked to come along.
const ASKED_ALONG: usize = 4;
/// How far an evening with somebody is remembered before the next one counts.
const COMPANY_APART: Tick = MONTH;

// How readily people agree with a stranger, permille.
const TO_COURT: i32 = 300;
const TO_TEACH: i32 = 400;
const TO_PEACE: i32 = 350;
const TO_A_WORD: i32 = 350;
const TO_LEAVE: i32 = 200;
/// What wholly loving or hating who asks adds or takes, and the least and most that all
/// of it can come to.
const FOR_TIES: i32 = 700;
const LEAST: i32 = 20;
const MOST: i32 = 950;
/// They love another. Their houses are at feud.
const ELSEWHERE: i32 = -300;
const AT_FEUD: i32 = -400;
const NO_ROOM: i32 = -250;
const GENEROUS: i32 = 150;
const PROUD: i32 = -100;
const RESTLESS: i32 = 250;
const IN_TROUBLE: i32 = 200;
/// The most that it adds to a word to have many behind who speaks it.
const LOOKED_UP_TO: i32 = 200;
/// Who was asked for something by the same person in the last years has less patience
/// for the next, for every time, down to the last.
const ASKED_AGAIN: i32 = -130;
const LEAST_PATIENCE: i32 = -520;
const REMEMBERS_ASKING: Tick = 3 * YEAR;

pub struct Life;

impl System for Life {
    const NAME: &'static str = "life";
    const PERIOD: Tick = DAY;

    fn run(world: &mut World) {
        let Some(lives) = &world.lives else { return };
        if let Some(lived) = lives.lived
            && world.person(lived).is_dead()
        {
            // Without ties nobody was let go, and nobody has looked for an heir yet.
            if lives.course.passing.is_none_or(|p| p.dead != lived) {
                pass_away(world, lived);
            }
            if let Some(lives) = &mut world.lives {
                lives.lived = None;
            }
        }
        hand_on(world);
    }
}

fn is_grown(world: &World, person: &Person) -> bool {
    person.is_resident() && person.age(world.tick) >= LIVED_FROM
}

/// Log something that is there only because somebody is lived in.
fn log(world: &mut World, kind: EventKind, causes: &[EventId], people: &[PersonId]) -> EventId {
    let home = people.first().map(|p| world.person(*p).household);
    let event = world
        .events
        .push(world.tick, kind, causes, people, home, false);
    note_own(world, event);
    event
}

/// See [`World::unlived`].
pub(crate) fn note_own(world: &mut World, event: EventId) {
    if let Some(lives) = &mut world.lives {
        lives.course.own.push(event);
    }
}

// ---- death -----------------------------------------------------------------

/// Whoever was lived in is dead: find in whom they go on.
fn pass_away(world: &mut World, dead: PersonId) {
    let heir = life::heir(world, world.ties.as_ref(), dead);
    let log = world.events.history(dead).iter().rev();
    let died = log.copied().find(|e| {
        let kind = world.events.get(*e).map(|e| &e.kind);
        matches!(kind, Some(EventKind::Died { .. }))
    });
    if let (Some(lives), Some(died)) = (&mut world.lives, died) {
        lives.course.passing = Some(Passing { dead, died, heir });
    }
}

/// The heir is lived on in as soon as they are grown.
fn hand_on(world: &mut World) {
    let passing = |world: &World| world.lives.as_ref().and_then(|l| l.course.passing);
    let Some(Passing { dead, died, heir }) = passing(world) else {
        return;
    };
    let mut heir = heir;
    if heir.is_none_or(|h| !world.person(h.person).is_resident()) {
        // They died or went before they were grown.
        heir = life::heir(world, world.ties.as_ref(), dead);
    }
    let goes_on = heir.filter(|h| is_grown(world, world.person(h.person)));
    if let Some(heir) = goes_on {
        let causes: Vec<EventId> = [died].into_iter().chain(heir.tie).collect();
        log(
            world,
            EventKind::LifeHandedOn,
            &causes,
            &[heir.person, dead],
        );
    } else if heir.is_none() {
        log(world, EventKind::LineEnded, &[died], &[dead]);
    }
    if let Some(lives) = &mut world.lives {
        lives.lived = goes_on.map(|h| h.person).or(lives.lived);
        let waits = heir.filter(|_| goes_on.is_none());
        lives.course.passing = waits.map(|h| Passing {
            dead,
            died,
            heir: Some(h),
        });
    }
}

// ---- commands --------------------------------------------------------------

/// Whether a command is about the life that is lived and no power of a god.
pub(crate) fn is_own(command: &Command) -> bool {
    matches!(
        command,
        Command::Live { .. } | Command::Choose { .. } | Command::LeaveLife
    )
}

/// Why nothing can come of such a command now.
pub(crate) fn refusal(world: &World, command: Command) -> Option<Refusal> {
    let Some(lives) = &world.lives else {
        return Some(Refusal::NoMyths);
    };
    match command {
        Command::Live { person } => {
            let who = world.people.get(person.index());
            if lives.lived.is_some() {
                Some(Refusal::Living)
            } else if !who.is_some_and(|p| is_grown(world, p)) {
                Some(Refusal::NobodyToLive)
            } else {
                let over = lives.course.over.contains(&person);
                over.then_some(Refusal::GivenUp)
            }
        }
        Command::LeaveLife => {
            let nobody = lives.lived.is_none() && lives.course.passing.is_none();
            nobody.then_some(Refusal::NotLiving)
        }
        Command::Choose { choice } => cannot_choose(world, lives, choice),
        _ => None,
    }
}

fn cannot_choose(world: &World, lives: &Lives, choice: Choice) -> Option<Refusal> {
    let Some(me) = lives.lived else {
        return Some(Refusal::NotLiving);
    };
    if !world.person(me).is_resident() {
        return Some(Refusal::FarAway);
    }
    let Some((began, until)) = life::tonight(world.tick) else {
        return Some(Refusal::NoEvening);
    };
    if life::free_at(world, began) + minutes(choice) > until {
        return Some(Refusal::TooLate);
    }
    if decided_lately(world, me, choice) {
        return Some(Refusal::DecidedLately);
    }
    let beside = life::beside(world, me, began);
    let mut open = questions(world, me, &beside).into_iter();
    let arises = open.any(|q| q.choice == choice);
    (!arises).then_some(Refusal::NotNow)
}

/// Live, choose or leave, none of which costs a god anything.
pub(crate) fn obey(world: &mut World, command: Command, event: EventId) {
    match command {
        Command::Live { person } => {
            if let Some(lives) = &mut world.lives {
                lives.lived = Some(person);
                lives.course.passing = None;
            }
            log(world, EventKind::LifeTaken, &[event], &[person]);
        }
        Command::LeaveLife => leave(world, event, false),
        Command::Choose { choice } => choose(world, choice, event),
        _ => {}
    }
}

/// The life ends here. `for_good`: a power was used, and there is no way back.
pub(crate) fn leave(world: &mut World, because: EventId, for_good: bool) {
    let Some(lives) = &mut world.lives else {
        return;
    };
    let passing = lives.course.passing.take();
    let Some(left) = lives.lived.take().or(passing.map(|p| p.dead)) else {
        return;
    };
    if for_good && !lives.course.over.contains(&left) {
        lives.course.over.push(left);
    }
    log(world, EventKind::LifeLeft, &[because], &[left]);
}

/// Who is lived in has gone to live in another land.
pub(crate) fn leave_behind(world: &mut World) {
    let lived = world.lives.as_ref().and_then(|l| l.lived);
    let last = lived.and_then(|p| world.events.history(p).last().copied());
    if let Some(last) = last {
        leave(world, last, false);
    }
}

/// Somebody who was lived in has settled here, and goes on being lived in.
pub(crate) fn arrive(world: &mut World, person: PersonId, settled: EventId) {
    if let Some(lives) = &mut world.lives {
        lives.lived = Some(person);
    }
    log(world, EventKind::LifeTaken, &[settled], &[person]);
}

/// Whether the player lives a life here, or waits for an heir to grow up.
pub(crate) fn is_lived(world: &World) -> bool {
    let lives = world.lives.as_ref();
    lives.is_some_and(|l| l.lived.is_some() || l.course.passing.is_some())
}

// ---- the evening -----------------------------------------------------------

/// Something that can be decided, whether there is time for it or not.
pub(crate) struct Question {
    pub choice: Choice,
    /// Whom it is put to, or about.
    pub to: Option<PersonId>,
    /// What raised it.
    raised: Option<EventId>,
}

/// How long it takes to decide something and see it through.
pub(crate) fn minutes(choice: Choice) -> Tick {
    match choice {
        Choice::Refuse(_)
        | Choice::Give(_)
        | Choice::Deny(_)
        | Choice::Quarrel(_)
        | Choice::Pray(_)
        | Choice::TurnAway(_)
        | Choice::Stay => HOUR / 2,
        Choice::Trade(_)
        | Choice::Court(_)
        | Choice::Forgive(_)
        | Choice::Tell { .. }
        | Choice::Go => HOUR,
        Choice::SpeakForWork(_) | Choice::SpeakForCustom(_) => 3 * HOUR / 2,
        Choice::LeadOut => 2 * HOUR,
    }
}

/// Whether somebody still holds to the same decision, or came to it within a year.
pub(crate) fn decided_lately(world: &World, me: PersonId, choice: Choice) -> bool {
    if life::holds_to(world, me, choice) {
        return true;
    }
    let log = world.events.history(me).iter().rev();
    let log = log.filter_map(|e| world.events.get(*e));
    let mut lately = log.take_while(|e| world.tick - e.tick < AGAIN_AFTER);
    lately.any(|e| e.kind == EventKind::Chosen { choice } && e.people.first() == Some(&me))
}

/// What somebody can decide among those they stand beside.
pub(crate) fn questions(world: &World, me: PersonId, beside: &[PersonId]) -> Vec<Question> {
    let mut all: Vec<Question> = Vec::new();
    let mut ask = |choice: Choice, to: Option<PersonId>, raised: Option<EventId>| {
        if all.iter().all(|q| q.choice != choice) {
            all.push(Question { choice, to, raised });
        }
    };
    let who = world.person(me);
    let grown = |p: &PersonId| world.person(*p).occupation != Occupation::Child;
    let felt = |p: PersonId| world.ties.as_ref().and_then(|t| t.get(me, p));
    let house = |p: PersonId| world.household(world.person(p).household);
    let of_age = who.occupation.works() || who.occupation == Occupation::Child;
    for p in beside.iter().copied().filter(grown) {
        let other = world.person(p);
        let elsewhere = other.household != who.household;
        let trade = other.occupation;
        if of_age && trade.works() && trade != who.occupation {
            let workless = house(me).workless;
            ask(Choice::Trade(trade), Some(p), workless);
        }
        if !elsewhere {
            continue;
        }
        let met = felt(p).map(|t| t.why);
        let free = demography::may_marry(world, who) && demography::may_marry(world, other);
        if free && demography::suits(world, who, other) {
            ask(Choice::Court(p), Some(p), met);
            ask(Choice::Refuse(p), Some(p), met);
        }
        if let Some(short) = house(p).short {
            // Who has nothing has nothing to give.
            if house(me).short.is_none() {
                ask(Choice::Give(other.household), Some(p), Some(short));
            }
            ask(Choice::Deny(other.household), Some(p), Some(short));
        }
        ask(Choice::Quarrel(p), Some(p), met);
        let ties = world.ties.as_ref();
        let homes = (who.household, other.household);
        let feud = ties.and_then(|t| Some(t.feuds[t.feud_between(world, homes.0, homes.1)?]));
        if feud.is_some() || felt(p).is_some_and(|t| t.warmth < 0) {
            let because = feud.map(|f| f.latest).or(met);
            ask(Choice::Forgive(p), Some(p), because);
        }
    }
    let others = beside.iter().copied().filter(grown);
    let others = others.filter(|p| world.person(*p).household != who.household);
    let others: Vec<PersonId> = others.collect();
    // A word is said to whom they like best.
    let listener = others.iter().copied();
    let warmth = |p: PersonId| felt(p).map_or(0, |t| t.warmth);
    let listener = listener.max_by_key(|p| (warmth(*p), std::cmp::Reverse(*p)));
    if listener.is_some() && world.customs.tradition == Tradition::Living {
        for (work, because) in works::talked_of(world, me) {
            ask(Choice::SpeakForWork(work), listener, Some(because));
        }
        for (form, because) in customs::talked_of(world) {
            ask(Choice::SpeakForCustom(form), listener, Some(because));
        }
    }
    if listener.is_some() {
        for (tale, change, because) in tales::to_tell(world, me) {
            ask(Choice::Tell { tale, change }, listener, Some(because));
        }
    }
    for god in God::ALL {
        let gods = world.gods.as_ref();
        if gods.is_some_and(|g| g.of(god).lost.is_none()) {
            ask(Choice::Pray(god), None, None);
            ask(Choice::TurnAway(god), None, None);
        }
    }
    let trouble = house(me).short.or(house(me).workless);
    ask(Choice::Stay, None, trouble);
    if migration::leavers_with(world, me).is_some() {
        ask(Choice::Go, None, trouble);
        if let Some(first) = others.first() {
            ask(Choice::LeadOut, Some(*first), trouble);
        }
    }
    all
}

/// How many stand behind somebody, as the sum of what grown people feel for them.
fn behind(world: &World, who: PersonId) -> i32 {
    let ties = world.ties.iter().flat_map(|t| t.all());
    let theirs = ties.filter(|t| t.to == who && world.person(t.from).is_resident());
    theirs.map(|t| t.warmth).sum()
}

fn choose(world: &mut World, choice: Choice, command: EventId) {
    let Some(me) = world.lives.as_ref().and_then(|l| l.lived) else {
        return;
    };
    let Some((began, _)) = life::tonight(world.tick) else {
        return;
    };
    let beside = life::beside(world, me, began);
    let mut open = questions(world, me, &beside).into_iter();
    let Some(question) = open.find(|q| q.choice == choice) else {
        return;
    };
    let ends = life::free_at(world, began) + minutes(choice);
    if let Some(lives) = &mut world.lives {
        (lives.course.evening, lives.course.spent) = (began, ends - began);
    }
    let causes: Vec<EventId> = [command].into_iter().chain(question.raised).collect();
    let to = question.to;
    // Whom a story was told to is remembered with it.
    let hears = to.filter(|_| matches!(choice, Choice::Tell { .. }));
    let who: Vec<PersonId> = [me].into_iter().chain(hears).collect();
    let chosen = log(world, EventKind::Chosen { choice }, &causes, &who);
    match choice {
        Choice::Court(_)
        | Choice::Trade(_)
        | Choice::SpeakForWork(_)
        | Choice::SpeakForCustom(_)
        | Choice::Forgive(_) => {
            let Some(asked) = to else { return };
            // Peace is made or not, and a word for a custom is heard by `customs`.
            let at_once = matches!(choice, Choice::Forgive(_) | Choice::SpeakForCustom(_));
            let Some(yes) = ask(world, asked, me, choice, chosen) else {
                return;
            };
            if !at_once {
                hold(world, me, choice, yes);
            }
            if choice == Choice::Court(asked) {
                hold(world, asked, Choice::Court(me), yes);
            }
            keep_company(world, me, asked, chosen);
        }
        Choice::LeadOut => {
            let mut homes = Vec::new();
            let mut along = Vec::new();
            for p in beside {
                let (home, own) = (world.person(p).household, world.person(me).household);
                let goes = world.person(p).age(world.tick) >= LIVED_FROM
                    && migration::leavers_with(world, p).is_some();
                if home != own && goes && !homes.contains(&home) && homes.len() < ASKED_ALONG {
                    homes.push(home);
                    along.push(p);
                }
            }
            let mut led = None;
            for p in along {
                if let Some(yes) = ask(world, p, me, choice, chosen) {
                    hold(world, p, choice, yes);
                    led = Some(yes);
                }
            }
            // Nobody sets out to lead nobody.
            if let Some(yes) = led {
                hold(world, me, choice, yes);
            }
        }
        Choice::Give(_) => {
            hold(world, me, choice, chosen);
            if let Some(other) = to {
                keep_company(world, me, other, chosen);
            }
        }
        Choice::Tell { tale, change } => {
            let Some(asked) = to else { return };
            tales::tell(world, me, tale, &beside);
            if let Some(slot) = change
                && let Some(yes) = ask(world, asked, me, choice, chosen)
            {
                tales::retell_as(world, me, tale, slot, yes);
            }
            keep_company(world, me, asked, chosen);
        }
        // Done at once by `ties`.
        Choice::Quarrel(_) => {}
        Choice::Refuse(_)
        | Choice::Deny(_)
        | Choice::Pray(_)
        | Choice::TurnAway(_)
        | Choice::Stay
        | Choice::Go => hold(world, me, choice, chosen),
    }
}

fn hold(world: &mut World, who: PersonId, choice: Choice, event: EventId) {
    let since = world.tick;
    if let Some(lives) = &mut world.lives {
        lives.will(
            who,
            Will {
                choice,
                since,
                event,
            },
        );
    }
}

/// The two grow closer, at most once a month.
fn keep_company(world: &mut World, me: PersonId, other: PersonId, chosen: EventId) {
    let log_of = world.events.history(other).iter().rev();
    let lately = log_of.filter_map(|e| world.events.get(*e));
    let mut lately = lately.take_while(|e| world.tick - e.tick < COMPANY_APART);
    if !lately.any(|e| e.kind == EventKind::KeptCompany && e.people.contains(&me)) {
        log(world, EventKind::KeptCompany, &[chosen], &[me, other]);
    }
}

// ---- asking ----------------------------------------------------------------

/// Put something to somebody. Their answer is logged; it is returned if it was yes.
fn ask(
    world: &mut World,
    asked: PersonId,
    me: PersonId,
    choice: Choice,
    chosen: EventId,
) -> Option<EventId> {
    let (yes, tie) = answer(world, asked, me, choice);
    let causes: Vec<EventId> = [chosen].into_iter().chain(tie).collect();
    let kind = EventKind::Answered { choice, yes };
    let answered = log(world, kind, &causes, &[asked, me]);
    yes.then_some(answered)
}

/// What somebody says to it, and the tie if a stranger would have heard something else.
fn answer(world: &World, asked: PersonId, me: PersonId, choice: Choice) -> (bool, Option<EventId>) {
    let Some(leans) = leans(world, asked, me, choice) else {
        return (false, None);
    };
    let tie = world.ties.as_ref().and_then(|t| t.get(asked, me));
    let felt = tie.map_or(0, |t| t.warmth) * FOR_TIES / 1000;
    let leans = leans + patience(world, asked, me);
    let mut dice = world.dice(&format!("answer {asked} {choice}"));
    let luck = dice.below(1000) as i32;
    let yes = |leans: i32| luck < leans.clamp(LEAST, MOST);
    let says = yes(leans + felt);
    let because = tie.filter(|_| says != yes(leans));
    (says, because.map(|t| t.why))
}

fn patience(world: &World, asked: PersonId, me: PersonId) -> i32 {
    let log = world.events.history(asked).iter().rev();
    let log = log.filter_map(|e| world.events.get(*e));
    let lately = log.take_while(|e| world.tick - e.tick < REMEMBERS_ASKING);
    let before = lately
        .filter(|e| matches!(e.kind, EventKind::Answered { .. }) && e.people[..] == [asked, me]);
    (before.count() as i32 * ASKED_AGAIN).max(LEAST_PATIENCE)
}

/// How readily they would agree if a stranger asked. `None` if nothing could move them.
fn leans(world: &World, asked: PersonId, me: PersonId, choice: Choice) -> Option<i32> {
    let other = world.person(asked);
    let ties = world.ties.as_ref();
    let is = |wanted: Trait| ties.is_some_and(|t| t.nature(asked).is(wanted));
    let when = |holds: bool, by: i32| if holds { by } else { 0 };
    let homes = (other.household, world.person(me).household);
    let feud = ties.is_some_and(|t| t.feud_between(world, homes.0, homes.1).is_some());
    Some(match choice {
        Choice::Court(_) => {
            let loves = ties.iter().flat_map(|t| t.of(asked));
            let mut loves = loves.filter(|t| t.kind == TieKind::Love);
            let another = loves.any(|t| t.to != me && world.person(t.to).is_resident());
            if life::will_not_have(world, asked, me) {
                return None;
            }
            TO_COURT
                + when(another, ELSEWHERE)
                + when(feud, AT_FEUD)
                + when(is(Trait::Proud), PROUD)
        }
        Choice::Trade(trade) => {
            TO_TEACH
                + when(demography::crowded(world, trade), NO_ROOM)
                + when(feud, AT_FEUD)
                + when(is(Trait::Generous), GENEROUS)
        }
        // The stubborn make no peace.
        Choice::Forgive(_) if is(Trait::Stubborn) => return None,
        Choice::Forgive(_) => {
            TO_PEACE + when(is(Trait::Generous), GENEROUS) + when(is(Trait::Proud), PROUD)
        }
        Choice::SpeakForWork(_) | Choice::SpeakForCustom(_) | Choice::Tell { .. } => {
            let followed = behind(world, me) / 20;
            TO_A_WORD + followed.clamp(-LOOKED_UP_TO, LOOKED_UP_TO) + when(feud, AT_FEUD)
        }
        Choice::LeadOut => {
            let home = world.household(other.household);
            let trouble = home.short.is_some() || home.workless.is_some();
            if life::house_stays(world, home.id) {
                return None;
            }
            TO_LEAVE + when(is(Trait::Restless), RESTLESS) + when(trouble, IN_TROUBLE)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::customs::Tradition;
    use crate::gods::WithGods;
    use crate::homeland::Homeland;
    use crate::life::{Heir, Standing};
    use crate::sim::Sim;
    use crate::tales::{Slot, TaleId, WithMyths};
    use crate::ties::Bonds;

    fn village(years: i64) -> World {
        let sim = Sim::found_among(Homeland::Woods, 5, Tradition::Living, WithGods::On);
        let mut sim = sim.with_ties(Bonds::On).with_myths(WithMyths::On);
        sim.advance_years(years);
        sim.into_world()
    }

    fn a_death(world: &World) -> (PersonId, EventId) {
        let died =
            |e: &&crate::events::Event| matches!(e.kind, EventKind::Died { .. }) && !e.approximate;
        let died = world.events.iter().rev().find(died).expect("a death");
        (died.people[0], died.id)
    }

    #[test]
    fn a_child_is_waited_for_until_it_is_grown() {
        let mut world = village(4);
        let (dead, died) = a_death(&world);
        let child = world.residents.iter().copied();
        let child = child.filter(|p| world.person(*p).age(world.tick) == LIVED_FROM - 2);
        let person = child.min().expect("a child of twelve");
        let passing = |person| Passing {
            dead,
            died,
            heir: Some(Heir { person, tie: None }),
        };
        world.lives.as_mut().expect("lives").course.passing = Some(passing(person));
        let mut sim = Sim::from_world(world);
        let waits = Standing::Waits { dead, heir: person };
        while life::standing(sim.world()) == waits {
            assert!(sim.world().person(person).age(sim.world().tick) <= LIVED_FROM);
            sim.advance(DAY);
        }
        let world = sim.world();
        assert_eq!(life::standing(world), Standing::Lives(person));
        assert_eq!(world.person(person).age(world.tick), LIVED_FROM);
        let handed = world.events.history(person).iter().rev();
        let mut handed = handed.filter_map(|e| world.events.get(*e));
        let handed = handed.find(|e| e.kind == EventKind::LifeHandedOn);
        let handed = handed.expect("handed on");
        assert_eq!((&handed.causes[..], handed.people[1]), (&[died][..], dead));
    }

    /// Somebody without kin or partner, on an evening, and a story they know.
    fn alone_with_a_story(world: &mut World) -> (PersonId, TaleId) {
        world.tick = life::next_evening(world.tick);
        let tales = world.tales.as_ref().expect("tales");
        let held = tales.held[0];
        let alone = world.residents.iter().copied().find(|p| {
            let grown = is_grown(world, world.person(*p));
            grown
                && life::heir(world, world.ties.as_ref(), *p).is_none()
                && questions(world, *p, &life::beside(world, *p, world.tick))
                    .iter()
                    .any(|q| matches!(q.choice, Choice::SpeakForWork(_) | Choice::Quarrel(_)))
        });
        let alone = alone.expect("somebody without kin");
        let tales = world.tales.as_mut().expect("tales");
        tales.known.learn(alone, held.seat);
        world.lives.as_mut().expect("lives").lived = Some(alone);
        let tale = TaleId {
            home: world.homeland,
            nth: held.tale,
        };
        (alone, tale)
    }

    #[test]
    fn who_hears_a_story_knows_it_and_who_heard_most_is_the_last_heir() {
        let mut world = village(12);
        let (me, tale) = alone_with_a_story(&mut world);
        let beside = life::beside(&world, me, world.tick);
        let seat = world.tales.as_ref().expect("tales").held[0].seat;
        for p in &beside {
            let tales = world.tales.as_mut().expect("tales");
            tales.known.set(*p, tales.known.of(*p) & !(1 << seat));
        }
        world.tales.as_mut().expect("tales").held[0].fresh = 0;
        let choice = Choice::Tell { tale, change: None };
        assert_eq!(refusal(&world, Command::Choose { choice }), None);
        choose(&mut world, choice, EventId(0));
        let tales = world.tales.as_ref().expect("tales");
        assert!(beside.iter().any(|p| tales.knows(*p, seat)));
        assert_eq!(tales.held[0].fresh, world.tick);
        let kind = EventKind::Chosen { choice };
        let told = world.events.iter().rev().find(|e| e.kind == kind);
        let told = told.expect("logged");
        let heir = life::heir(&world, world.ties.as_ref(), me).expect("an heir");
        assert_eq!((heir.person, heir.tie), (told.people[1], Some(told.id)));
        assert!(tales.knows(heir.person, seat));
    }

    #[test]
    fn a_story_is_told_as_one_person_has_it_if_the_other_agrees() {
        // Until somebody agrees.
        for years in 14..24 {
            let mut world = village(years);
            let (me, _) = alone_with_a_story(&mut world);
            let beside = life::beside(&world, me, world.tick);
            let open = questions(&world, me, &beside).into_iter();
            let mut open = open.map(|q| q.choice);
            let Some(choice) = open.find(|c| {
                matches!(
                    c,
                    Choice::Tell {
                        change: Some(_),
                        ..
                    }
                )
            }) else {
                continue;
            };
            let Choice::Tell { tale, change } = choice else {
                unreachable!("a story");
            };
            choose(&mut world, choice, EventId(0));
            let last = |wanted: fn(&EventKind) -> bool| {
                let event = world.events.iter().rev().find(|e| wanted(&e.kind));
                event.expect("logged")
            };
            let answer = last(|k| matches!(k, EventKind::Answered { .. }));
            let tales = world.tales.as_ref().expect("tales");
            let agreed = EventKind::Answered { choice, yes: true };
            if answer.kind != agreed {
                assert!(tales.held.iter().any(|h| h.tale == tale.nth), "as before");
                continue;
            }
            let new = tales.made.last().expect("told anew");
            assert_eq!(new.from[0], Some(tale));
            let before = tales.get(tale.nth).expect("a telling").telling;
            let slots: Vec<Slot> = before.differs(&new.telling).collect();
            assert_eq!(slots, [change.expect("a slot")]);
            let event = world.events.get(new.event).expect("logged");
            assert!(event.causes.contains(&answer.id), "{event:?}");
            return;
        }
        panic!("nobody agreed");
    }

    #[test]
    fn without_anybody_left_the_line_ends() {
        let mut world = village(4);
        let nobody = |p: &PersonId| life::heir(&world, world.ties.as_ref(), *p).is_none();
        let alone = world.residents.iter().copied().find(nobody);
        let alone = alone.expect("somebody without kin");
        let because = world.person(alone).origin;
        world.lives.as_mut().expect("lives").lived = Some(alone);
        let kind = EventKind::Died {
            reason: crate::events::DeathReason::Misfortune,
            age: 40,
        };
        let died = world
            .events
            .push(world.tick, kind, &[because], &[alone], None, false);
        world.people[alone.index()].status = crate::people::Status::Dead { at: world.tick };
        world.residents.retain(|p| *p != alone);
        Life::run(&mut world);
        assert_eq!(life::standing(&world), Standing::God);
        let last = world.events.iter().last().expect("logged");
        assert_eq!(
            (&last.kind, &last.causes[..]),
            (&EventKind::LineEnded, &[died][..])
        );
    }
}
