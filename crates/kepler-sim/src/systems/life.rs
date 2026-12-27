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
use crate::customs::Form;
use crate::customs::Tradition;
use crate::events::{DeathReason, EventKind, Reason, Refusal};
use crate::gods::God;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::ledger::{Food, Money};
use crate::life::{self, ADULT_FROM, Choice, LIVED_FROM, Lives, Passing, Will};
use crate::people::{Occupation, Person, Status};
use crate::systems::{System, customs, demography, migration, tales, works};
use crate::ties::{TieKind, Trait};
use crate::works::WorkKind;
use crate::world::{StoreBand, World};

/// How long somebody holds to what they decided before they ask themselves again.
const AGAIN_AFTER: Tick = YEAR;
/// Most houses asked to come along.
const ASKED_ALONG: usize = 4;
/// How far an evening with somebody is remembered before the next one counts.
const COMPANY_APART: Tick = MONTH;

// How readily people agree with a stranger, permille.
const TO_COURT: i32 = 430;
const TO_TEACH: i32 = 530;
const TO_PEACE: i32 = 460;
const TO_A_WORD: i32 = 500;
const TO_LEAVE: i32 = 470;
/// The odds are even where all that is weighed comes to this, and each point away
/// from it counts so many times: luck decides only what is close.
const EVEN: i32 = 500;
/// From what weight on somebody knows how they are thought of.
const TOLD_STANDING: i32 = 60;
const DECIDED: i32 = 3;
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

// What somebody's own situation adds or takes, see `situation`.
const STRANGER: i32 = -150;
/// Days of food, the silver counted as what it would buy, under which a house is
/// careful, and from which it has plenty.
pub(crate) const LOW_DAYS: i64 = 60;
const PLENTY_DAYS: i64 = 180;
const LARDER_LOW: i32 = -250;
const LARDER_FULL: i32 = 120;
const GAIN: i32 = 220;
const TAKES_WORK: i32 = -220;
const GRIEF: i32 = -250;
const NEWBORN: i32 = -180;
const OWED: i32 = 320;
const OLD_FROM: i32 = 55;
const YOUNG_UNDER: i32 = 30;
const OF_AGE: i32 = 160;
/// How long a death weighs, and how long help and need are remembered.
const MOURNING: Tick = YEAR;
const REMEMBERED: Tick = 12 * YEAR;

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
            EventKind::LifeHandedOn { by: heir.by },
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
    let warmth = |p: PersonId| felt(p).map_or(0, |t| t.warmth);
    let liked_best = |of: &[PersonId]| {
        let of = of.iter().copied();
        of.max_by_key(|p| (warmth(*p), std::cmp::Reverse(*p)))
    };
    let listener = liked_best(&others);
    // Nobody young is asked to stand behind anything: the word goes to the grown.
    let grown_up = |p: &PersonId| world.person(*p).age(world.tick) >= ADULT_FROM;
    let adults: Vec<PersonId> = others.iter().copied().filter(grown_up).collect();
    let backer = liked_best(&adults);
    if backer.is_some() && world.customs.tradition == Tradition::Living {
        for (work, because) in works::talked_of(world) {
            ask(Choice::SpeakForWork(work), backer, Some(because));
        }
        for (form, because) in customs::talked_of(world) {
            ask(Choice::SpeakForCustom(form), backer, Some(because));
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
        if let Some(first) = adults.first() {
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

/// What their standing weighs with anybody whom they ask to stand behind something.
fn followed(world: &World, who: PersonId) -> i32 {
    (behind(world, who) / 20).clamp(-LOOKED_UP_TO, LOOKED_UP_TO)
}

/// Their standing in the village, where it is enough for them to tell it themselves:
/// whether it is good.
pub(crate) fn standing_of(world: &World, who: PersonId) -> Option<bool> {
    let followed = followed(world, who);
    (followed.abs() >= TOLD_STANDING).then_some(followed > 0)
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
                let goes = world.person(p).age(world.tick) >= ADULT_FROM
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
    let said = answer(world, asked, me, choice);
    let mut causes = vec![chosen];
    for cause in [said.tie, said.cause].into_iter().flatten() {
        if !causes.contains(&cause) {
            causes.push(cause);
        }
    }
    let kind = EventKind::Answered {
        choice,
        yes: said.yes,
        reason: said.reason,
    };
    let answered = log(world, kind, &causes, &[asked, me]);
    said.yes.then_some(answered)
}

struct Said {
    yes: bool,
    /// The tie, if a stranger would have heard something else.
    tie: Option<EventId>,
    reason: Reason,
    /// What the reason points at.
    cause: Option<EventId>,
}

/// One thing that makes a yes likelier or less likely.
#[derive(Clone, Copy, Debug)]
struct Term {
    reason: Reason,
    weight: i32,
    cause: Option<EventId>,
}

/// What they weigh: the odds anybody would have, and all that moves them from
/// there.
struct Weighed {
    base: i32,
    terms: Vec<Term>,
}

impl Weighed {
    fn new(base: i32) -> Self {
        Self {
            base,
            terms: Vec::new(),
        }
    }

    fn when(&mut self, holds: bool, reason: Reason, weight: i32, cause: Option<EventId>) {
        if holds && weight != 0 {
            self.terms.push(Term {
                reason,
                weight,
                cause,
            });
        }
    }

    fn leans(&self) -> i32 {
        self.base + self.terms.iter().map(|t| t.weight).sum::<i32>()
    }
}

/// All that they weigh when this one asks it.
fn weighed_up(
    world: &World,
    asked: PersonId,
    me: PersonId,
    choice: Choice,
) -> Result<Weighed, (Reason, Option<EventId>)> {
    let mut w = weigh(world, asked, me, choice)?;
    let (times, last) = asked_before(world, asked, me);
    let patience = (times * ASKED_AGAIN).max(LEAST_PATIENCE);
    w.when(true, Reason::AskedAgain, patience, last);
    let tie = world.ties.as_ref().and_then(|t| t.get(asked, me));
    let felt = tie.map_or(0, |t| t.warmth) * FOR_TIES / 1000;
    let toward = if felt > 0 {
        Reason::Likes
    } else {
        Reason::Dislikes
    };
    w.when(true, toward, felt, tie.map(|t| t.why));
    w.when(tie.is_none(), Reason::Stranger, STRANGER, None);
    situation(world, asked, me, choice, &mut w);
    Ok(w)
}

/// The odds of a yes, permille.
fn odds(leans: i32) -> i32 {
    (EVEN + (leans - EVEN) * DECIDED).clamp(LEAST, MOST)
}

/// What somebody says to it, and why.
fn answer(world: &World, asked: PersonId, me: PersonId, choice: Choice) -> Said {
    let weighed = match weighed_up(world, asked, me, choice) {
        Ok(weighed) => weighed,
        Err((reason, cause)) => {
            return Said {
                yes: false,
                tie: None,
                reason,
                cause,
            };
        }
    };
    let tie = world.ties.as_ref().and_then(|t| t.get(asked, me));
    let felt = tie.map_or(0, |t| t.warmth) * FOR_TIES / 1000;
    let mut dice = world.dice(&format!("answer {asked} {choice}"));
    let luck = dice.below(1000) as i32;
    let yes = |leans: i32| luck < odds(leans);
    let says = yes(weighed.leans());
    let because = tie.filter(|_| says != yes(weighed.leans() - felt));
    let tipped = heaviest(&weighed, says, yes);
    Said {
        yes: says,
        tie: because.map(|t| t.why),
        reason: tipped.map_or(Reason::Unmoved, |t| t.reason),
        cause: tipped.and_then(|t| t.cause),
    }
}

/// What weighed most. Of the things that spoke for the answer that was given: the
/// heaviest of those without which it would have been the other, or else the heaviest
/// of all. None where nothing spoke for it.
fn heaviest(weighed: &Weighed, says: bool, yes: impl Fn(i32) -> bool) -> Option<Term> {
    let spoke = |t: &&Term| (t.weight > 0) == says;
    let for_it = weighed.terms.iter().filter(spoke);
    let alone = for_it
        .clone()
        .filter(|t| yes(weighed.leans() - t.weight) != says);
    let pick = |t: &&Term| t.weight.abs();
    alone.max_by_key(pick).or(for_it.max_by_key(pick)).copied()
}

// ---- their own situation ---------------------------------------------------

/// Days of food that a house has: what is in its pantry and what its silver would buy.
pub(crate) fn days_of_food(world: &World, home: HouseholdId) -> i64 {
    let need = world.household_need(home).max(1);
    let silver = world.money.balance(Money::Purse(home));
    let bought = silver * 1000 / world.economy.price.max(1);
    (world.food.balance(Food::Pantry(home)) + bought) / need
}

/// The last death in this house within a year, and when.
pub(crate) fn mourns(world: &World, home: HouseholdId) -> Option<(EventId, Tick)> {
    let dead = world.people.iter().filter_map(|p| match p.status {
        Status::Dead { at } if p.household == home && world.tick - at < MOURNING => {
            Some((at, p.id))
        }
        _ => None,
    });
    let (at, who) = dead.max()?;
    let mut log = world.events.history(who).iter().rev();
    let died = log.find(|e| {
        let kind = world.events.get(**e).map(|e| &e.kind);
        matches!(kind, Some(EventKind::Died { .. }))
    });
    Some((*died?, at))
}

/// The youngest child under one in this house, by the event of their birth.
pub(crate) fn newborn(world: &World, home: HouseholdId) -> Option<(EventId, Tick)> {
    let members = world.household(home).members.iter();
    let babies = members.map(|p| world.person(*p));
    let babies = babies.filter(|p| p.age(world.tick) == 0);
    let youngest = babies.max_by_key(|p| (p.born, p.id))?;
    Some((youngest.origin, youngest.born))
}

/// The last time within twelve years that the house of `me` fed that of `other`, or
/// turned it away: whether it fed, the event, and when.
pub(crate) fn owed(world: &World, me: PersonId, other: PersonId) -> Option<(bool, EventId, Tick)> {
    let (mine, theirs) = (world.person(me).household, world.person(other).household);
    if mine == theirs {
        return None;
    }
    let members = world.household(theirs).members.iter();
    let last = members.filter_map(|p| {
        let log = world.events.history(*p).iter().rev();
        let log = log.filter_map(|e| world.events.get(*e));
        let mut lately = log.take_while(|e| world.tick - e.tick < REMEMBERED);
        lately.find_map(|e| {
            let fed = match e.kind {
                EventKind::FoodShared { .. } => true,
                EventKind::FoodRefused => false,
                _ => return None,
            };
            let by_us = e
                .people
                .first()
                .is_some_and(|p| world.person(*p).household == mine);
            (by_us && e.household == Some(theirs)).then_some((e.id, fed, e.tick))
        })
    });
    let (event, fed, at) = last.max_by_key(|l| l.0)?;
    Some((fed, event, at))
}

/// The last time within twelve years that this house went short.
fn went_short(world: &World, who: PersonId) -> Option<EventId> {
    let home = world.person(who).household;
    let log = world.events.history(who).iter().rev();
    let log = log.filter_map(|e| world.events.get(*e));
    let mut lately = log.take_while(|e| world.tick - e.tick < REMEMBERED);
    let short = lately
        .find(|e| e.household == Some(home) && matches!(e.kind, EventKind::HouseholdShort { .. }));
    short.map(|e| e.id)
}

/// A death of a child, or of anybody by fever, in this house within twelve years.
fn lost_to_sickness(world: &World, home: HouseholdId) -> Option<EventId> {
    let dead = world.people.iter().filter(|p| {
        p.household == home
            && matches!(p.status, Status::Dead { at } if world.tick - at < REMEMBERED)
    });
    let deaths = dead.filter_map(|p| {
        let log = world.events.history(p.id).iter().rev();
        let mut log = log.filter_map(|e| world.events.get(*e));
        log.find_map(|e| match e.kind {
            EventKind::Died { reason, age } => {
                (age < LIVED_FROM || reason == DeathReason::Fever).then_some(e.id)
            }
            _ => None,
        })
    });
    deaths.max()
}

/// Why a work would be to their good, if it would: it helps their trade where the
/// village has lived through what the work is for, or their house has.
fn gains_by(world: &World, asked: PersonId, work: WorkKind) -> Option<EventId> {
    use Occupation as O;
    let person = world.person(asked);
    match work {
        WorkKind::Healer => return lost_to_sickness(world, person.household),
        WorkKind::Storehouse => return went_short(world, asked),
        _ => {}
    }
    let helps = match work {
        WorkKind::Channel | WorkKind::Mill => person.occupation == O::Farmer,
        WorkKind::Smithy | WorkKind::Hall => person.occupation == O::Crafter,
        WorkKind::Barn => matches!(person.occupation, O::Herder | O::Farmer),
        WorkKind::Clearing => matches!(person.occupation, O::Farmer | O::Woodcutter),
        WorkKind::Healer | WorkKind::Storehouse => false,
    };
    helps.then(|| works::lived_for(world, work)).flatten()
}

/// What their own house and life say to it, each from what is in the state.
fn situation(world: &World, asked: PersonId, me: PersonId, choice: Choice, w: &mut Weighed) {
    let person = world.person(asked);
    let home = world.household(person.household);
    let born = Some(person.origin);

    // What costs food, silver or days, and what is a help to give.
    let costs = matches!(
        choice,
        Choice::Court(_)
            | Choice::Trade(_)
            | Choice::SpeakForWork(_)
            | Choice::SpeakForCustom(_)
            | Choice::LeadOut
    );
    let helps = matches!(
        choice,
        Choice::Trade(_) | Choice::SpeakForWork(_) | Choice::SpeakForCustom(_)
    );
    let days = days_of_food(world, home.id);
    let want = home.short.or(home.workless);
    let why = want.or(Some(world.economy.price_event));
    w.when(costs && days < LOW_DAYS, Reason::LarderLow, LARDER_LOW, why);
    let plenty = days >= PLENTY_DAYS && world.economy.store_band == StoreBand::Ample;
    let store = Some(world.economy.store_event);
    w.when(helps && plenty, Reason::LarderFull, LARDER_FULL, store);

    let gain = match choice {
        Choice::SpeakForWork(work) => gains_by(world, asked, work),
        Choice::SpeakForCustom(Form::PoorHelped | Form::ByHead) => went_short(world, asked),
        Choice::Trade(trade) => {
            demography::short_handed(world).and_then(|(t, why)| (t == trade).then_some(why))
        }
        _ => None,
    };
    w.when(gain.is_some(), Reason::Gain, GAIN, gain);
    if let Choice::Trade(_) = choice {
        let workless = home.workless;
        w.when(workless.is_some(), Reason::TakesWork, TAKES_WORK, workless);
    }

    // Whatever takes evenings or days.
    if costs {
        let grief = mourns(world, home.id);
        w.when(grief.is_some(), Reason::Grief, GRIEF, grief.map(|g| g.0));
        let child = newborn(world, home.id);
        w.when(
            child.is_some(),
            Reason::Newborn,
            NEWBORN,
            child.map(|c| c.0),
        );
    }

    if let Some((fed, event, _)) = owed(world, me, asked) {
        let (reason, weight) = if fed {
            (Reason::Helped, OWED)
        } else {
            (Reason::TurnedThemAway, -OWED)
        };
        w.when(true, reason, weight, Some(event));
    }

    if matches!(choice, Choice::SpeakForCustom(_) | Choice::LeadOut) {
        let age = person.age(world.tick);
        w.when(age >= OLD_FROM, Reason::Old, -OF_AGE, born);
        w.when(age < YOUNG_UNDER, Reason::Young, OF_AGE, born);
    }
}

/// How often this was asked of them by this person lately, and the last time.
fn asked_before(world: &World, asked: PersonId, me: PersonId) -> (i32, Option<EventId>) {
    let log = world.events.history(asked).iter().rev();
    let log = log.filter_map(|e| world.events.get(*e));
    let lately = log.take_while(|e| world.tick - e.tick < REMEMBERS_ASKING);
    let mut before = lately
        .filter(|e| matches!(e.kind, EventKind::Answered { .. }) && e.people[..] == [asked, me]);
    let last = before.next().map(|e| e.id);
    let times = i32::from(last.is_some()) + before.count() as i32;
    (times, last)
}

/// What they would weigh if a stranger asked, or why nothing could move them.
fn weigh(
    world: &World,
    asked: PersonId,
    me: PersonId,
    choice: Choice,
) -> Result<Weighed, (Reason, Option<EventId>)> {
    let other = world.person(asked);
    let ties = world.ties.as_ref();
    let is = |wanted: Trait| ties.is_some_and(|t| t.nature(asked).is(wanted));
    let born = Some(other.origin);
    let homes = (other.household, world.person(me).household);
    let feud = ties.and_then(|t| {
        let at = t.feud_between(world, homes.0, homes.1)?;
        t.feuds.get(at).map(|f| f.latest)
    });
    let at_feud = |w: &mut Weighed| w.when(feud.is_some(), Reason::Feud, AT_FEUD, feud);
    Ok(match choice {
        Choice::Court(_) => {
            let loves = ties.iter().flat_map(|t| t.of(asked));
            let mut loves = loves.filter(|t| t.kind == TieKind::Love);
            let another = loves.find(|t| t.to != me && world.person(t.to).is_resident());
            if let Some((refused, why)) = life::why_will_not_have(world, asked, me) {
                let reason = if refused {
                    Reason::Refused
                } else {
                    Reason::Promised
                };
                return Err((reason, Some(why)));
            }
            let mut w = Weighed::new(TO_COURT);
            let why = another.map(|t| t.why);
            w.when(why.is_some(), Reason::LovesAnother, ELSEWHERE, why);
            at_feud(&mut w);
            w.when(is(Trait::Proud), Reason::Proud, PROUD, born);
            w
        }
        Choice::Trade(trade) => {
            let mut w = Weighed::new(TO_TEACH);
            let crowded = demography::crowded(world, trade);
            w.when(crowded, Reason::NoRoom, NO_ROOM, None);
            at_feud(&mut w);
            w.when(is(Trait::Generous), Reason::Generous, GENEROUS, born);
            w
        }
        // The stubborn make no peace.
        Choice::Forgive(_) if is(Trait::Stubborn) => {
            return Err((Reason::TooStubborn, born));
        }
        Choice::Forgive(_) => {
            let mut w = Weighed::new(TO_PEACE);
            w.when(is(Trait::Generous), Reason::Generous, GENEROUS, born);
            w.when(is(Trait::Proud), Reason::Proud, PROUD, born);
            w
        }
        Choice::SpeakForWork(_) | Choice::SpeakForCustom(_) | Choice::Tell { .. } => {
            let mut w = Weighed::new(TO_A_WORD);
            let followed = followed(world, me);
            let regard = if followed > 0 {
                Reason::Regarded
            } else {
                Reason::LittleRegard
            };
            w.when(true, regard, followed, None);
            at_feud(&mut w);
            w
        }
        Choice::LeadOut => {
            let home = world.household(other.household);
            let trouble = home.short.or(home.workless);
            if let Some(why) = life::why_house_stays(world, home.id) {
                return Err((Reason::HouseStays, Some(why)));
            }
            let mut w = Weighed::new(TO_LEAVE);
            w.when(is(Trait::Restless), Reason::Restless, RESTLESS, born);
            w.when(trouble.is_some(), Reason::Trouble, IN_TROUBLE, trouble);
            w
        }
        _ => return Err((Reason::Unmoved, None)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::customs::Tradition;
    use crate::gods::WithGods;
    use crate::homeland::Homeland;
    use crate::life::{Heir, Standing};
    use crate::life::{Lately, Toward};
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
            heir: Some(Heir {
                person,
                tie: None,
                by: crate::life::HeirBy::Only,
            }),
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
        let handed = handed.find(|e| matches!(e.kind, EventKind::LifeHandedOn { .. }));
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
            // A stranger hardly ever takes another's telling: let them be friends.
            let now = world.tick;
            let ties = world.ties.as_mut().expect("ties");
            for other in &beside {
                ties.add(*other, me, 500, EventId(0), now);
            }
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
            let agreed = matches!(answer.kind, EventKind::Answered { yes: true, .. });
            if !agreed {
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
    #[test]
    fn the_reason_named_is_the_one_that_tipped_it() {
        let w = |terms: &[(Reason, i32)]| {
            let mut weighed = Weighed::new(350);
            for &(reason, weight) in terms {
                weighed.when(true, reason, weight, None);
            }
            weighed
        };
        let said = |weighed: &Weighed, luck: i32| {
            let yes = |leans: i32| luck < leans.clamp(LEAST, MOST);
            let says = yes(weighed.leans());
            (says, heaviest(weighed, says, yes).map(|t| t.reason))
        };
        // A feud and a little pride: without the feud it would have been yes.
        let both = w(&[(Reason::Proud, -100), (Reason::Feud, -400)]);
        assert_eq!(said(&both, 200), (false, Some(Reason::Feud)));
        // The heavier term spoke for yes and is not why it was no.
        let mixed = w(&[(Reason::Likes, 300), (Reason::AskedAgain, -260)]);
        assert_eq!(said(&mixed, 500), (false, Some(Reason::AskedAgain)));
        // It would have been no anyway: the largest of what spoke for no.
        assert_eq!(said(&both, 900), (false, Some(Reason::Feud)));
        // Only together: the heavier of the two.
        let each = w(&[(Reason::Proud, -100), (Reason::Dislikes, -120)]);
        assert_eq!(said(&each, 200), (false, Some(Reason::Dislikes)));
        assert_eq!(said(&each, 340), (false, Some(Reason::Dislikes)));
        // Of yes the same: what carried it over, or else the largest.
        let warm = w(&[(Reason::Likes, 200)]);
        assert_eq!(said(&warm, 400), (true, Some(Reason::Likes)));
        assert_eq!(said(&warm, 100), (true, Some(Reason::Likes)));
        // Nothing where nothing spoke for it.
        assert_eq!(said(&w(&[(Reason::Proud, -100)]), 100), (true, None));
    }

    #[test]
    fn what_is_answered_says_why_and_cites_it() {
        let mut heard = std::collections::BTreeMap::new();
        for years in 4..24 {
            let mut world = village(years);
            let (me, _) = alone_with_a_story(&mut world);
            let beside = life::beside(&world, me, world.tick);
            for asked in beside {
                for choice in [Choice::Forgive(asked), Choice::Trade(Occupation::Farmer)] {
                    let said = answer(&world, asked, me, choice);
                    let again = ask(&mut world, asked, me, choice, EventId(0));
                    let logged = world.events.iter().last().expect("logged");
                    let EventKind::Answered { yes, reason, .. } = logged.kind else {
                        panic!("an answer");
                    };
                    assert_eq!(yes, again.is_some());
                    assert!(said.cause.is_none() || reason != Reason::Unmoved);
                    if let Some(cause) = logged.causes.get(1) {
                        assert!(world.events.get(*cause).is_some());
                    }
                    *heard.entry(format!("{reason:?}")).or_insert(0) += 1;
                }
            }
        }
        assert!(heard.len() > 2, "{heard:?}");
    }

    #[test]
    fn nobody_under_18_is_asked_to_stand_behind_anything() {
        let (mut asked, mut with_young) = (0, 0);
        for years in 4..24 {
            let world = village(years);
            let age = |p: PersonId| world.person(p).age(world.tick);
            for &me in world.residents.iter().filter(|p| age(**p) >= LIVED_FROM) {
                let beside = life::beside(&world, me, world.tick);
                with_young += usize::from(beside.iter().any(|p| age(*p) < ADULT_FROM));
                for q in questions(&world, me, &beside) {
                    let backs = matches!(
                        q.choice,
                        Choice::SpeakForWork(_) | Choice::SpeakForCustom(_) | Choice::LeadOut
                    );
                    if let Some(to) = q.to.filter(|_| backs) {
                        assert!(age(to) >= ADULT_FROM, "{:?} of {to}", q.choice);
                        asked += 1;
                    }
                }
            }
        }
        assert!(asked > 0 && with_young > 0, "{asked} {with_young}");
    }

    #[test]
    fn over_two_hundred_asked_the_reason_named_is_the_one_that_counted() {
        let sim = Sim::found_among(Homeland::Woods, 3, Tradition::Living, WithGods::On);
        let mut sim = sim.with_ties(Bonds::On).with_myths(WithMyths::On);
        sim.advance_years(10);
        let world = sim.into_world();
        let grown: Vec<PersonId> = world
            .residents
            .iter()
            .copied()
            .filter(|p| world.person(*p).age(world.tick) >= LIVED_FROM)
            .collect();
        let choices = [
            Choice::Trade(Occupation::Crafter),
            Choice::Forgive(grown[0]),
            Choice::SpeakForWork(WorkKind::Mill),
            Choice::SpeakForCustom(Form::Feast),
            Choice::LeadOut,
        ];
        let (mut asked_of, mut unmoved, mut guessed, mut before) = (0, 0, 0, 0);
        for (n, me) in grown.iter().enumerate() {
            for (m, asked) in grown.iter().enumerate().skip(n % 7).step_by(7) {
                let choice = choices[(n + m) % choices.len()];
                if world.person(*asked).household == world.person(*me).household {
                    continue;
                }
                let Ok(weighed) = weighed_up(&world, *asked, *me, choice) else {
                    continue;
                };
                let said = answer(&world, *asked, *me, choice);
                let luck = world.dice(&format!("answer {asked} {choice}")).below(1000) as i32;
                let yes = |leans: i32| luck < odds(leans);
                assert_eq!(said.yes, yes(weighed.leans()));
                let spoke: Vec<&Term> = weighed
                    .terms
                    .iter()
                    .filter(|t| (t.weight > 0) == said.yes)
                    .collect();
                let flips: Vec<&&Term> = spoke
                    .iter()
                    .filter(|t| yes(weighed.leans() - t.weight) != said.yes)
                    .collect();
                let most = |of: &mut dyn Iterator<Item = &&Term>| of.map(|t| t.weight.abs()).max();
                let named = spoke.iter().find(|t| t.reason == said.reason);
                match named {
                    None => {
                        assert!(spoke.is_empty(), "{:?}", weighed.terms);
                        assert_eq!(said.reason, Reason::Unmoved);
                        unmoved += 1;
                    }
                    Some(named) => {
                        let weight = Some(named.weight.abs());
                        if flips.is_empty() {
                            assert_eq!(weight, most(&mut spoke.iter()));
                        } else {
                            assert_eq!(weight, most(&mut flips.iter().copied()));
                        }
                    }
                }
                asked_of += 1;
                guessed += usize::from(said.yes == (weighed.leans() >= EVEN));
                // The same with no more than the list shows before asking.
                let seen = life::shown_of(&world, *me, *asked);
                let knows = |reason| match reason {
                    // Age and how one stands to them are in their line.
                    Reason::Stranger | Reason::Feud | Reason::Old | Reason::Young => true,
                    Reason::Likes => seen.toward == Some(Toward::Warm),
                    Reason::Dislikes => seen.toward == Some(Toward::Cold),
                    Reason::Helped => seen.lately.iter().any(|l| matches!(l, Lately::Fed(_))),
                    Reason::TurnedThemAway => {
                        let turned = |l: &Lately| matches!(l, Lately::TurnedAway(_));
                        seen.lately.iter().any(turned)
                    }
                    Reason::Grief => seen.lately.contains(&Lately::Mourning),
                    Reason::Newborn => seen.lately.contains(&Lately::Newborn),
                    Reason::LarderLow => seen.in_need || seen.lately.contains(&Lately::LarderLow),
                    _ => false,
                };
                let word = matches!(choice, Choice::SpeakForWork(_) | Choice::SpeakForCustom(_));
                let regard = standing_of(&world, *me).filter(|_| word);
                let shown = weighed.terms.iter().filter(|t| {
                    let told = matches!(t.reason, Reason::Regarded | Reason::LittleRegard);
                    knows(t.reason) || told && regard.is_some()
                });
                let leans = weighed.base + shown.map(|t| t.weight).sum::<i32>();
                before += usize::from(said.yes == (leans >= EVEN));
            }
        }
        println!("{asked_of} asked, {unmoved} unmoved, {guessed} guessed, {before} before");
        assert!(asked_of >= 200, "{asked_of}");
        assert!(unmoved * 10 <= asked_of, "{unmoved} of {asked_of}");
        assert!(guessed * 100 >= asked_of * 72, "{guessed} of {asked_of}");
        assert!(before * 100 >= asked_of * 70, "{before} of {asked_of}");
    }
}
