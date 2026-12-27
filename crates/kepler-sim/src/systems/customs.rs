//! Customs: how people come to do things differently from their forebears.
//!
//! Owns `world.customs`. Runs monthly, last of all, and does nothing where the
//! founding fixed them.
//! - Hearing. New events that people learn from become memories, one per lesson
//!   and calendar year, so that weight is a number of years. Heat and frost have
//!   no event of their own everywhere: the month's end is looked at, and the
//!   winter or the regime that made it so is remembered, with the founding, which
//!   chose the land; ordinary heat is owed to the land alone, and never enough
//!   for a change without a hot regime. Memories fade after 12 years.
//! - Weighing. A custom holds for 6 years at least. After that, what was lived
//!   through *since it was set* counts for and against each form that people could
//!   turn to. Graded customs move by one step, up or down; how people rest is a
//!   choice between unlike forms. The form whose reasons exceed what it needs by
//!   most is taken up. A new custom starts with nothing against it, so it turns
//!   back only if life under it, for years, speaks against it.
//! - `CustomChanged` cites the memories that spoke for the change, those of the
//!   lesson that counted most first, then the latest. What spoke against it is no cause.
//!
//! - Learning from others. Families that come over the road from another land keep
//!   to a way of their own (`WayShown`). A year in which they did counts for the
//!   step that leads towards that way, like a lesson of weight one, and the change
//!   cites their arrival. So it takes many families, or lessons that point there
//!   already.
//!
//! - Teachings. A story children are brought up on counts three for every step
//!   towards the form it speaks for and against every step away from it, for as long
//!   as it is renewed. If it is the story of how that very custom came about, it counts
//!   more the older it is, up to a bound, and once however often it was renewed.
//!   Where people would have turned to something else but for a teaching or a word,
//!   `CustomKept` says so and cites it.
//! - Listening. A word that somebody who is lived in spoke for a form, and that found
//!   an ear, counts for the step towards it in the same way, but for more. One can also
//!   speak for what the village does, when something speaks against it.
//!
//! - Gods. A year in which all thanked a god, or all blamed one, is a lesson too.
//!
//! No rule asks for the homeland. Peoples differ because different things happen
//! to them, and no dice are thrown.

use std::cmp::Reverse;

use crate::clock::{MONTH, Tick, YEAR};
use crate::customs::{Custom, CustomKind, Form, Lesson, Memory, Tradition};
use crate::events::{DeathReason, Event, EventKind, LeaveReason, StockBand};
use crate::gods::Verdict;
use crate::homeland::Way;
use crate::ids::EventId;
use crate::life::Choice;
use crate::systems::{System, tales, weather};
use crate::tales::Moral;
use crate::world::{BASE_PRICE, World};

/// How long a lesson is remembered.
const MEMORY: Tick = 12 * YEAR;
/// How long a custom holds at least.
const LEAST_HOLD: Tick = 6 * YEAR;
/// Most lessons cited for one change.
const MAX_LESSONS_CITED: usize = 6;
/// Running mean of the temperature from which a month is hot, and to which it is
/// one of hard frost, degrees C.
const HEAT_C: f64 = 26.0;
const HARD_FROST_C: f64 = -6.0;
/// Share of a full stock from which it is plentiful, permille.
const PLENTIFUL_PERMILLE: i32 = 600;

/// What a word for a form counts towards it that people listened to.
const A_WORD: i64 = 2;

const FOUNDING: EventId = EventId(0);

/// What newcomers who keep to a form count for it, and what a teaching does.
const SHOWN_WEIGHS: i64 = 1;
const TAUGHT_WEIGHS: i64 = 3;
/// A story of how a custom came about counts one more for every generation it has been
/// told, but no more than so much: what five bad years in twelve say is stronger.
const A_GENERATION: Tick = 22 * YEAR;
const MOST_TAUGHT_WEIGHS: i64 = 8;
/// Most events named for what the last years speak for.
const MOST_NAMED: usize = 3;

/// Weight of one year of each lesson.
type Reasons = &'static [(Lesson, i64)];

enum Rule {
    /// Forms in order. `up` speaks for the next one and `down` for the one before.
    Graded {
        forms: &'static [Form],
        up: Reasons,
        down: Reasons,
        needs: i64,
    },
    /// Unlike forms, each with what speaks for it. What speaks for the one held
    /// speaks against all others.
    Choice {
        forms: &'static [(Form, Reasons)],
        needs: i64,
    },
}

fn rule(kind: CustomKind) -> Rule {
    use Lesson as L;
    match kind {
        CustomKind::Sharing => Rule::Graded {
            forms: &[
                Form::HandsFirst,
                Form::ByPurse,
                Form::PoorHelped,
                Form::ByHead,
            ],
            up: &[(L::HungerKilled, 2), (L::LeftHungry, 1)],
            // With nothing in store, or no wages, there is nothing to share.
            down: &[(L::StoreEmpty, 2), (L::LeftWorkless, 1)],
            needs: 5,
        },
        CustomKind::Stores => Rule::Graded {
            forms: &[
                Form::SoldSoon,
                Form::SomeSpare,
                Form::DeepStores,
                Form::TwoHarvests,
            ],
            up: &[(L::StoreEmpty, 2), (L::StoreLow, 1)],
            down: &[(L::Glut, 1)],
            needs: 5,
        },
        CustomKind::Hearth => Rule::Graded {
            forms: &[Form::OwnHearth, Form::UnderOneRoof, Form::GreatHouse],
            up: &[(L::Frost, 2), (L::LeftAlone, 1)],
            down: &[(L::LeftWorkless, 2), (L::LeftHungry, 1), (L::Glut, 1)],
            needs: 6,
        },
        CustomKind::Newcomers => Rule::Graded {
            forms: &[Form::KinOnly, Form::Welcome, Form::SentFor],
            up: &[(L::Glut, 1), (L::LeftHungry, 1)],
            down: &[(L::Crowded, 2)],
            needs: 4,
        },
        CustomKind::Rest => Rule::Choice {
            forms: &[
                // Who dreads a god keeps its day, and who has much to thank for feasts.
                (
                    Form::WeeklyDay,
                    &[(L::HungerKilled, 1), (L::StoreEmpty, 1), (L::Dreaded, 3)],
                ),
                (Form::MiddayRest, &[(L::Heat, 1)]),
                (Form::Fireside, &[(L::Frost, 1)]),
                (Form::Feast, &[(L::Refilled, 1), (L::Blessed, 2)]),
            ],
            needs: 4,
        },
        CustomKind::Sparing => Rule::Graded {
            forms: &[Form::TakesFreely, Form::SparesSome, Form::SparesMuch],
            up: &[(L::StockScarce, 4)],
            down: &[(L::HungerAmidPlenty, 1)],
            needs: 3,
        },
    }
}

pub struct Customs;

impl System for Customs {
    const NAME: &'static str = "customs";
    const PERIOD: Tick = MONTH;

    fn run(world: &mut World) {
        if world.customs.tradition == Tradition::Fixed {
            return;
        }
        let now = world.tick;
        world.customs.memories.retain(|m| now - m.tick < MEMORY);
        hear(world);
        feel_the_season(world);
        for kind in CustomKind::ALL {
            if now - world.customs.get(kind).since < LEAST_HOLD {
                continue;
            }
            if let Some(turn) = drawn_to(world, kind, true) {
                change(world, kind, &turn);
            } else if let Some(turn) = drawn_to(world, kind, false) {
                keep(world, kind, &turn);
            }
        }
    }
}

// ---- hearing ---------------------------------------------------------------

fn hear(world: &mut World) {
    let heard = std::mem::replace(&mut world.customs.heard, world.events.len());
    let mut news = Vec::new();
    for event in world.events.iter().skip(heard) {
        teach(world, event, &mut |lesson, with| {
            news.push(Memory {
                lesson,
                tick: event.tick,
                event: event.id,
                with,
            });
        });
    }
    for memory in news {
        remember(world, memory);
    }
}

fn remember(world: &mut World, new: Memory) {
    let year = |m: &Memory| m.tick.div_euclid(YEAR);
    let way = shown(world, &new);
    let known =
        |m: &Memory| m.lesson == new.lesson && year(m) == year(&new) && shown(world, m) == way;
    if !world.customs.memories.iter().rev().any(known) {
        world.customs.memories.push(new);
    }
}

/// A memory and what it counts for a step.
type Weighed<'a> = (i64, &'a Memory);

/// The way that newcomers showed, somebody spoke for or a story teaches, if that is
/// what is remembered.
fn shown(world: &World, memory: &Memory) -> Option<Form> {
    if !matches!(
        memory.lesson,
        Lesson::Shown | Lesson::Taught | Lesson::Urged
    ) {
        return None;
    }
    let kind = &world.events.get(memory.event)?.kind;
    match kind {
        EventKind::WayShown { form, .. }
        | EventKind::Answered {
            choice: Choice::SpeakForCustom(form),
            ..
        } => Some(*form),
        _ => taught_form(world, kind),
    }
}

/// The form that a teaching speaks for. One can also speak against a work.
fn taught_form(world: &World, kind: &EventKind) -> Option<Form> {
    let (EventKind::TaleTaught { tale }
    | EventKind::TeachingRenewed { tale }
    | EventKind::TeachingSplit { tale, .. }) = kind
    else {
        return None;
    };
    match world.tales.as_ref()?.get(tale.nth)?.telling.lesson {
        Moral::Keep(form) => Some(form),
        Moral::Nothing | Moral::Shun(_) => None,
    }
}

/// What a form that was shown, urged or taught counts for a step towards it.
fn example(world: &World, memory: &Memory) -> i64 {
    match memory.lesson {
        Lesson::Shown => SHOWN_WEIGHS,
        Lesson::Taught => {
            let told_for = tales::told_for(world, memory.event).unwrap_or(0);
            (TAUGHT_WEIGHS + told_for / A_GENERATION).min(MOST_TAUGHT_WEIGHS)
        }
        Lesson::Urged => A_WORD,
        _ => 0,
    }
}

/// What people learn from an event, if anything.
fn teach(world: &World, event: &Event, learn: &mut dyn FnMut(Lesson, Option<EventId>)) {
    match event.kind {
        EventKind::GranaryLow { .. } => {
            learn(Lesson::StoreLow, None);
            if let Some(many) = event.causes.iter().find(|c| is_arrival(world, **c)) {
                learn(Lesson::Crowded, Some(*many));
            }
        }
        EventKind::GranaryEmpty => learn(Lesson::StoreEmpty, None),
        EventKind::GranaryRecovered { .. } => learn(Lesson::Refilled, None),
        EventKind::PriceFell { to, .. } if to < BASE_PRICE => learn(Lesson::Glut, None),
        EventKind::Died {
            reason: DeathReason::Starvation | DeathReason::Weakness,
            ..
        } => {
            learn(Lesson::HungerKilled, None);
            if let Some(haul) = plentiful_stock(world) {
                learn(Lesson::HungerAmidPlenty, Some(haul));
            }
        }
        EventKind::Left { reason } => learn(
            match reason {
                LeaveReason::Hunger => Lesson::LeftHungry,
                LeaveReason::NoWork => Lesson::LeftWorkless,
                // Nothing was wrong with the village.
                LeaveReason::OwnWill => return,
            },
            None,
        ),
        EventKind::TakenIn => learn(Lesson::LeftAlone, None),
        EventKind::StockTurned {
            band: StockBand::Scarce,
            ..
        } => learn(Lesson::StockScarce, None),
        EventKind::WayShown { .. } => learn(Lesson::Shown, event.causes.first().copied()),
        EventKind::TaleTaught { .. }
        | EventKind::TeachingRenewed { .. }
        | EventKind::TeachingSplit { .. }
            if taught_form(world, &event.kind).is_some() =>
        {
            learn(Lesson::Taught, None)
        }
        EventKind::Answered {
            choice: Choice::SpeakForCustom(_),
            yes: true,
            ..
        } => learn(Lesson::Urged, None),
        // What one house alone holds a god to is no lesson for the others.
        EventKind::Credited { verdict, .. } if event.people.is_empty() => learn(
            match verdict {
                Verdict::Thanks => Lesson::Blessed,
                Verdict::Blame => Lesson::Dreaded,
            },
            None,
        ),
        _ => {}
    }
}

fn is_arrival(world: &World, id: EventId) -> bool {
    let kind = world.events.get(id).map(|e| &e.kind);
    matches!(
        kind,
        Some(EventKind::Arrived { .. } | EventKind::Returned { .. } | EventKind::Settled { .. })
    )
}

/// The last season of animals that people live off, if it left plenty of them.
fn plentiful_stock(world: &World) -> Option<EventId> {
    let livings = world.homeland.profile().livings.iter();
    livings
        .zip(&world.livings.stocks)
        .filter(|(living, _)| matches!(living.way, Way::Breeds(_)))
        .filter_map(|(_, stock)| stock.last_won)
        .find(|won| {
            matches!(
                world.events.get(*won).map(|e| &e.kind),
                Some(EventKind::FoodWon { permille, .. }) if *permille >= PLENTIFUL_PERMILLE
            )
        })
}

/// Heat and frost of the month that ended.
fn feel_the_season(world: &mut World) {
    let climate = &world.homeland.profile().climate;
    let now = &world.weather;
    let off_season_c = weather::warmth(climate, now.regime);
    let felt = if now.mean_c >= HEAT_C {
        // Without a warm regime it is the land alone that is hot.
        let warm = (off_season_c > 0.0).then_some(now.regime_event);
        Some((Lesson::Heat, warm.unwrap_or(FOUNDING)))
    } else if now.mean_c <= HARD_FROST_C {
        // Where winter does not rule the year, frost is owed to the regime.
        let cold = (off_season_c < 0.0).then_some(now.regime_event);
        now.winter_event.or(cold).map(|e| (Lesson::Frost, e))
    } else {
        None
    };
    if let Some((lesson, event)) = felt {
        let tick = world.tick;
        let with = Some(FOUNDING);
        remember(
            world,
            Memory {
                lesson,
                tick,
                event,
                with,
            },
        );
    }
}

// ---- weighing --------------------------------------------------------------

/// The forms people would listen to somebody about: the ones a step away from what they
/// do for which something they remember speaks already, and what they do itself if that
/// is so. With the latest that raises the question.
pub(super) fn talked_of(world: &World) -> Vec<(Form, EventId)> {
    let memories = &world.customs.memories;
    let latest = |because: Reasons| {
        let speaks = |m: &&Memory| m.event != FOUNDING && weight_of(m.lesson, because) > 0;
        memories.iter().rev().find(speaks).map(|m| m.event)
    };
    let mut talked = Vec::new();
    for kind in CustomKind::ALL {
        let held = world.customs.form(kind);
        let mut note = |form: Form, because: Reasons| {
            let Some(event) = latest(because) else { return };
            talked.push((form, event));
            if !talked.iter().any(|(f, _)| *f == held) {
                talked.push((held, event));
            }
        };
        match rule(kind) {
            Rule::Graded {
                forms, up, down, ..
            } => {
                let at = forms.iter().position(|f| *f == held).unwrap_or(0);
                if let Some(next) = forms.get(at + 1) {
                    note(*next, up);
                }
                if let Some(before) = at.checked_sub(1) {
                    note(forms[before], down);
                }
            }
            Rule::Choice { forms, .. } => {
                for (form, because) in forms.iter().filter(|(f, _)| *f != held) {
                    note(*form, because);
                }
            }
        }
    }
    talked
}

/// Whether this is the story of how a custom came about, and it has been taught anew
/// since.
fn is_said_again(world: &World, memory: &Memory) -> bool {
    if memory.lesson != Lesson::Taught || tales::told_for(world, memory.event).is_none() {
        return false;
    }
    let form = shown(world, memory);
    let mut later = world.customs.memories.iter().filter(|m| {
        m.tick > memory.tick
            && m.lesson == Lesson::Taught
            && tales::told_for(world, m.event).is_some()
    });
    later.any(|m| shown(world, m) == form)
}

struct Turn {
    to: Form,
    /// What counted most, and in how many years.
    lesson: Lesson,
    years: i32,
    causes: Vec<EventId>,
}

/// Whether they have it from children's stories or from somebody's word.
fn is_told(lesson: Lesson) -> bool {
    matches!(lesson, Lesson::Taught | Lesson::Urged)
}

/// What people turn to, if anything, with or without what they are told to hold to.
fn drawn_to(world: &World, kind: CustomKind, told: bool) -> Option<Turn> {
    let held = world.customs.get(kind);
    let lived: Vec<&Memory> = world
        .customs
        .memories
        .iter()
        .filter(|m| m.tick > held.since && !is_said_again(world, m))
        .collect();
    // What each memory counts for a step that leads to any of the forms `towards`.
    let speaks = |m: &Memory, because: Reasons, towards: &[Form]| {
        let leads_there = shown(world, m).is_some_and(|f| towards.contains(&f));
        weight_of(m.lesson, because) + if leads_there { example(world, m) } else { 0 }
    };
    // A teaching holds people back from what leads away from it. So does a word for what
    // they do, once however often it is said, or no famine would ever break it.
    let is_for_this = |m: &&Memory| m.lesson == Lesson::Urged && shown(world, m) == Some(held.form);
    let word = lived.iter().copied().rfind(is_for_this);
    let word = word.map_or(0, |m| example(world, m));
    let holds_back = |towards: &[Form]| {
        if !told {
            return 0;
        }
        let taught = lived.iter().filter(|m| m.lesson == Lesson::Taught);
        let away = taught.filter(|m| {
            let form = shown(world, m);
            form.is_some_and(|f| f.kind() == kind && !towards.contains(&f))
        });
        away.map(|m| example(world, m)).sum::<i64>() + word
    };
    let mut best: Option<(i64, Form, Vec<Weighed>)> = None;
    let mut consider = |to: Form, towards: &[Form], because, against: Reasons, needs: i64| {
        let counted = lived.iter().map(|m| (speaks(m, because, towards), *m));
        let counted: Vec<_> = counted.filter(|(weight, _)| *weight > 0).collect();
        let speaks_for: i64 = counted.iter().map(|(weight, _)| weight).sum();
        let excess = speaks_for - weight(&lived, against) - holds_back(towards) - needs;
        // The land alone changes nothing: something must have happened.
        let happened = counted.iter().any(|(_, m)| m.event != FOUNDING);
        if excess >= 0 && happened && best.as_ref().is_none_or(|b| excess > b.0) {
            best = Some((excess, to, counted));
        }
    };
    match rule(kind) {
        Rule::Graded {
            forms,
            up,
            down,
            needs,
        } => {
            let at = forms.iter().position(|f| *f == held.form)?;
            if let Some(next) = forms.get(at + 1) {
                consider(*next, &forms[at + 1..], up, down, needs);
            }
            if let Some(before) = at.checked_sub(1) {
                consider(forms[before], &forms[..at], down, up, needs);
            }
        }
        Rule::Choice { forms, needs } => {
            let (_, against) = forms.iter().find(|(f, _)| *f == held.form)?;
            for (form, because) in forms.iter().filter(|(f, _)| *f != held.form) {
                consider(*form, &[*form], because, against, needs);
            }
        }
    }
    let (_, to, counted) = best?;
    Some(turn(to, counted))
}

/// How much what is remembered speaks for a form over the one that is held, teachings
/// aside.
pub fn speaks_for(world: &World, form: Form) -> i64 {
    Remembered::of(world).speaks_for(world, form)
}

/// What is remembered, counted once for many questions.
struct Remembered {
    years: [i64; Lesson::COUNT],
    shown: Vec<Form>,
}

impl Remembered {
    fn of(world: &World) -> Self {
        let mut all = Self {
            years: [0; Lesson::COUNT],
            shown: Vec::new(),
        };
        for memory in &world.customs.memories {
            all.years[memory.lesson as usize] += 1;
            if memory.lesson == Lesson::Shown {
                all.shown.extend(shown(world, memory));
            }
        }
        all
    }

    fn speaks_for(&self, world: &World, form: Form) -> i64 {
        let held = world.customs.form(form.kind());
        if form == held {
            return 0;
        }
        let (because, against) = reasons(form, held);
        let sum = |reasons: Reasons| -> i64 {
            let weights = reasons.iter().map(|(l, w)| self.years[*l as usize] * w);
            weights.sum()
        };
        let shown = self.shown.iter().filter(|f| **f == form).count() as i64;
        sum(because) - sum(against) + shown * SHOWN_WEIGHS
    }
}

/// What speaks for one form and what for the other of the same kind.
fn reasons(form: Form, held: Form) -> (Reasons, Reasons) {
    match rule(form.kind()) {
        Rule::Graded {
            forms, up, down, ..
        } => {
            let at = |f| forms.iter().position(|g| *g == f);
            if at(form) > at(held) {
                (up, down)
            } else {
                (down, up)
            }
        }
        Rule::Choice { forms, .. } => {
            let of = |f| forms.iter().find(|(g, _)| *g == f).map_or(&[][..], |r| r.1);
            (of(form), of(held))
        }
    }
}

/// What one memory counts for this form, less than nothing if against it.
fn weight_for(world: &World, memory: &Memory, form: Form) -> i64 {
    let held = world.customs.form(form.kind());
    if form == held || memory.lesson == Lesson::Taught {
        return 0;
    }
    let (because, against) = reasons(form, held);
    let example = i64::from(shown(world, memory) == Some(form)) * example(world, memory);
    weight_of(memory.lesson, because) - weight_of(memory.lesson, against) + example
}

/// The form of one of these kinds for which what is remembered speaks most, one step
/// from what is held, how much, and the latest that does so.
pub(crate) fn leaning(world: &World, kinds: &[CustomKind]) -> Option<(Form, i64, Vec<EventId>)> {
    let remembered = Remembered::of(world);
    let mut best: Option<(Form, i64)> = None;
    for kind in kinds {
        let held = world.customs.form(*kind);
        let next: Vec<Form> = match rule(*kind) {
            Rule::Graded { forms, .. } => {
                let at = forms.iter().position(|f| *f == held)?;
                let around = [at.checked_sub(1), Some(at + 1)].into_iter().flatten();
                around.filter_map(|n| forms.get(n).copied()).collect()
            }
            Rule::Choice { forms, .. } => forms.iter().map(|(f, _)| *f).collect(),
        };
        for form in next {
            let weight = remembered.speaks_for(world, form);
            if weight > best.map_or(0, |b| b.1) {
                best = Some((form, weight));
            }
        }
    }
    let (form, weight) = best?;
    let latest = world.customs.memories.iter().rev();
    // The land itself is no news.
    let says_so = latest.filter(|m| m.event != FOUNDING && weight_for(world, m, form) > 0);
    let because: Vec<EventId> = says_so.take(MOST_NAMED).map(|m| m.event).collect();
    (!because.is_empty()).then_some((form, weight, because))
}

fn weight_of(lesson: Lesson, reasons: Reasons) -> i64 {
    let row = reasons.iter().find(|(l, _)| *l == lesson);
    row.map_or(0, |(_, weight)| *weight)
}

fn weight(lived: &[&Memory], reasons: Reasons) -> i64 {
    lived.iter().map(|m| weight_of(m.lesson, reasons)).sum()
}

/// `counted` holds what spoke for it, oldest first, each with its weight.
fn turn(to: Form, mut counted: Vec<Weighed>) -> Turn {
    let of = |lesson| counted.iter().filter(move |(_, m)| m.lesson == lesson);
    let mut sums = [(0, 0); Lesson::COUNT];
    for (_, m) in &counted {
        sums[m.lesson as usize] = (
            of(m.lesson).map(|(weight, _)| weight).sum(),
            of(m.lesson).count(),
        );
    }
    counted.sort_by_key(|(_, m)| {
        let (sum, _): (i64, usize) = sums[m.lesson as usize];
        (Reverse(sum), m.lesson as u8, Reverse(m.event))
    });
    counted.truncate(MAX_LESSONS_CITED);
    let told: Vec<&Memory> = counted.into_iter().map(|(_, m)| m).collect();
    let lesson = told[0].lesson;
    let mut causes: Vec<EventId> = told.iter().map(|m| m.event).collect();
    causes.extend(told.iter().filter_map(|m| m.with));
    // The land is named after what the weather did with it.
    causes.sort_by_key(|c| *c == FOUNDING);
    Turn {
        to,
        lesson,
        years: sums[lesson as usize].1 as i32,
        causes,
    }
}

fn change(world: &mut World, kind: CustomKind, turn: &Turn) {
    let kind_changed = EventKind::CustomChanged {
        kind,
        from: world.customs.form(kind),
        to: turn.to,
        lesson: turn.lesson,
        years: turn.years,
    };
    let event = world.emit(kind_changed, &turn.causes);
    world.customs.held[kind as usize] = Custom {
        form: turn.to,
        since: world.tick,
        event,
    };
}

/// The times would have had people do otherwise, and what their children are taught or
/// somebody's word kept them to it. Logged once for each that is the latest to do so.
fn keep(world: &mut World, kind: CustomKind, turn: &Turn) {
    let custom = *world.customs.get(kind);
    let tells = |m: &&Memory| {
        m.tick > custom.since && is_told(m.lesson) && shown(world, m) == Some(custom.form)
    };
    let latest = world.customs.memories.iter().rev().find(tells);
    let Some(told) = latest.map(|m| m.event) else {
        return;
    };
    let mut since = world.events.iter().rev();
    let mut since = since.by_ref().take_while(|e| e.id > told);
    let is_kept =
        |e: &Event| matches!(e.kind, EventKind::CustomKept { form, .. } if form == custom.form);
    if since.any(is_kept) {
        return;
    }
    let kept = EventKind::CustomKept {
        form: custom.form,
        lesson: turn.lesson,
        years: turn.years,
    };
    world.emit(kept, &[told]);
}

/// Why a custom is kept: the last time a teaching or a word held people to it against
/// the times, or else what set it.
pub fn kept_for(world: &World, kind: CustomKind) -> EventId {
    let custom = world.customs.get(kind);
    let since = world.events.iter().rev();
    let mut since = since.take_while(|e| e.id > custom.event);
    let kept =
        since.find(|e| matches!(e.kind, EventKind::CustomKept { form, .. } if form == custom.form));
    kept.map_or(custom.event, |e| e.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{DAY, Date, HOUR};
    use crate::homeland::Homeland;
    use crate::ledger::Food;
    use crate::people::Activity;
    use crate::sim::Sim;
    use crate::tales::{
        About, Crowd, Facts, Root, Scene, Spot, Tale, TaleId, Telling, When, WithMyths,
    };

    const SEEDS: std::ops::RangeInclusive<u64> = 1..=8;
    const YEARS_BEFORE: i64 = 10;
    const YEARS_AFTER: i64 = 20;

    /// The number a custom is about.
    #[derive(Clone, Copy, Debug)]
    enum Measure {
        FoodInStore,
        PeopleToAHouse,
        Arrivals,
        KilledByHunger,
        /// Hours worked on the days for which the form has something to say.
        HoursInSeason,
        WildStock,
    }

    /// The number, summed over the years after the custom was set.
    fn measure(world: World, what: Measure) -> f64 {
        let start = world.tick;
        let mut sim = Sim::from_world(world);
        let mut sum = 0.0;
        let years = match what {
            Measure::HoursInSeason => 1,
            _ => YEARS_AFTER,
        };
        while sim.world().tick < start + years * YEAR {
            if let Measure::HoursInSeason = what {
                sim.advance(HOUR);
                sum += workers_in_season(sim.world());
                continue;
            }
            sim.advance(DAY);
            let w = sim.world();
            sum += match what {
                Measure::FoodInStore => w.food.balance(Food::Granary) as f64,
                Measure::PeopleToAHouse => {
                    w.residents.len() as f64 / w.resident_households().count().max(1) as f64
                }
                Measure::WildStock => w.livings.stocks.iter().map(|s| s.grams).sum(),
                Measure::Arrivals | Measure::KilledByHunger | Measure::HoursInSeason => 0.0,
            };
        }
        if let Measure::Arrivals = what {
            let news = sim.world().events.iter().filter(|e| e.tick > start);
            let came = news.filter(|e| matches!(e.kind, EventKind::Arrived { .. }));
            sum = came.map(|e| e.people.len() as f64).sum();
        }
        if let Measure::KilledByHunger = what {
            let news = sim.world().events.iter().filter(|e| e.tick > start);
            let hunger = |e: &&Event| {
                matches!(
                    e.kind,
                    EventKind::Died {
                        reason: DeathReason::Starvation | DeathReason::Weakness,
                        ..
                    }
                )
            };
            sum = news.filter(hunger).count() as f64;
        }
        sum
    }

    fn workers_in_season(w: &World) -> f64 {
        let closes = w.homeland.profile().haul.closes;
        let day = i64::from(Date::at(w.tick - 1).day_of_year());
        let mean_c = w.weather.mean_c;
        let in_season = match w.homeland {
            Homeland::Desert => mean_c >= 24.0,
            Homeland::Snow => mean_c < 0.0,
            _ => (closes..closes + 30).contains(&day),
        };
        let working = |p: &&crate::ids::PersonId| w.person(**p).activity == Activity::Working;
        if in_season {
            w.residents.iter().filter(working).count() as f64
        } else {
            0.0
        }
    }

    /// The same worlds from year 10, once with customs fixed and once with each
    /// form: how much the number changes, permille.
    fn effects(land: Homeland, what: Measure, forms: &[Form]) -> Vec<i64> {
        let of_seed = |seed: u64| -> Vec<f64> {
            let mut sim = Sim::found_with(land, seed, Tradition::Fixed);
            sim.advance_years(YEARS_BEFORE);
            let fixed = sim.world();
            let changed = forms.iter().map(|form| {
                let mut world = fixed.clone();
                world.customs.held[form.kind() as usize].form = *form;
                world
            });
            let worlds = std::iter::once(fixed.clone()).chain(changed);
            worlds.map(|w| measure(w, what)).collect()
        };
        let runs: Vec<Vec<f64>> = std::thread::scope(|s| {
            let runs: Vec<_> = SEEDS.map(|seed| s.spawn(move || of_seed(seed))).collect();
            runs.into_iter().map(|r| r.join().expect("ran")).collect()
        });
        let total = |n: usize| runs.iter().map(|r| r[n]).sum::<f64>();
        let change = |n: usize| ((total(n) / total(0) - 1.0) * 1000.0) as i64;
        (1..=forms.len()).map(change).collect()
    }

    /// Whether a people that was taught for so long why it feeds its poor stops doing so
    /// after so many years in which the store ran bare and people left for want of work, if
    /// somebody spoke for it in each of so many years.
    fn gives_in(told_for: Tick, times_taught: i64, words: i64, bad_years: i64) -> bool {
        let sim = Sim::found_with(Homeland::Valley, 1, Tradition::Living);
        let mut world = sim.with_myths(WithMyths::On).into_world();
        let form = Form::PoorHelped;
        world.tick = 700 * YEAR;
        let now = world.tick;
        let id = TaleId {
            home: Homeland::Valley,
            nth: 0,
        };
        let telling = Telling {
            doer: None,
            hero: None,
            number: Crowd::All,
            when: When::LongAgo,
            place: Scene {
                land: Homeland::Valley,
                spot: Spot::Village,
            },
            lesson: Moral::Keep(form),
        };
        let last_taught = now - YEAR;
        let facts = Facts {
            root: Root::Lived,
            about: About::Way(form),
            at: world.here(FOUNDING),
            tick: last_taught - told_for,
            truly: None,
            first: telling,
        };
        let tales = world.tales.as_mut().expect("tales");
        tales.facts.insert(id, facts);
        tales.made.push(Tale {
            event: FOUNDING,
            from: [None, None],
            first: id,
            telling,
        });
        world.customs.held[CustomKind::Sharing as usize] = Custom {
            form,
            since: now - 30 * YEAR,
            event: FOUNDING,
        };
        let mut lived = |lesson, tick, event| {
            world.customs.memories.push(Memory {
                lesson,
                tick,
                event,
                with: None,
            });
        };
        for n in (0..times_taught).rev() {
            let tick = last_taught - n * YEAR;
            let kind = EventKind::TeachingRenewed { tale: id };
            let taught = world.events.push(tick, kind, &[FOUNDING], &[], None, false);
            lived(Lesson::Taught, tick, taught);
        }
        for n in (0..words).rev() {
            let tick = now - n * YEAR;
            let choice = Choice::SpeakForCustom(form);
            let kind = EventKind::Answered {
                choice,
                yes: true,
                reason: crate::events::Reason::Unmoved,
            };
            let asked = world.events.push(tick, kind, &[FOUNDING], &[], None, false);
            lived(Lesson::Urged, tick, asked);
        }
        for n in 0..bad_years {
            // Any event that is not the founding.
            lived(Lesson::StoreEmpty, now - n * YEAR, EventId(1));
            lived(Lesson::LeftWorkless, now - n * YEAR, EventId(1));
        }
        let gives_in = drawn_to(&world, CustomKind::Sharing, true).is_some();
        let from = world.events.len();
        Customs::run(&mut world);
        let kept = world.events.iter().skip(from).find(
            |e| matches!(e.kind, EventKind::CustomKept { form, .. } if form == Form::PoorHelped),
        );
        // It is said when it is the teaching or the word that does it, and which.
        let tempted = 3 * bad_years >= 5;
        assert_eq!(
            kept.is_some(),
            tempted && !gives_in,
            "{bad_years} bad years"
        );
        if let Some(kept) = kept {
            let why = world.events.get(kept.causes[0]).expect("logged");
            let is_word = matches!(why.kind, EventKind::Answered { .. });
            assert_eq!(is_word, words > 0);
            assert_eq!(kept_for(&world, CustomKind::Sharing), kept.id);
            let events = world.events.len();
            Customs::run(&mut world);
            assert_eq!(world.events.len(), events, "said once");
        }
        gives_in
    }

    #[test]
    fn a_story_of_how_it_came_about_holds_a_custom_until_the_fifth_bad_year() {
        // How many bad years in the last twelve it takes.
        let takes = |told_for, times, words| {
            let mut years = 1..=12;
            years.find(|bad| gives_in(told_for, times, words, *bad))
        };
        assert_eq!(takes(0, 0, 0), Some(2));
        assert_eq!(takes(0, 1, 0), Some(3));
        assert_eq!(takes(60 * YEAR, 1, 0), Some(4));
        // A word for it helps, as much as one word does.
        assert_eq!(takes(0, 0, 1), Some(3));
        assert_eq!(takes(0, 0, 12), Some(3));
        assert_eq!(takes(600 * YEAR, 2, 12), Some(5));
        // And no more, however old it is and however often it was renewed.
        for age in [110, 200, 600] {
            assert_eq!(takes(age * YEAR, 1, 0), Some(5));
            assert_eq!(takes(age * YEAR, 2, 0), Some(5));
        }
    }

    #[test]
    fn l2_every_form_moves_the_number_it_is_about() {
        use Form as F;
        use Homeland::{Desert, Snow, Valley, Woods};
        use Measure as M;
        // Forms that should raise the number, and forms that should lower it.
        let expected: [(Homeland, Measure, &[Form], &[Form]); 15] = [
            (Valley, M::FoodInStore, &[], &[F::SoldSoon]),
            (
                Desert,
                M::FoodInStore,
                &[F::DeepStores, F::TwoHarvests],
                &[],
            ),
            (Woods, M::PeopleToAHouse, &[F::UnderOneRoof], &[]),
            (Snow, M::PeopleToAHouse, &[F::GreatHouse], &[]),
            (Desert, M::Arrivals, &[], &[F::KinOnly]),
            (Valley, M::Arrivals, &[F::SentFor], &[]),
            (Desert, M::HoursInSeason, &[], &[F::MiddayRest]),
            (Snow, M::HoursInSeason, &[], &[F::Fireside]),
            (Valley, M::HoursInSeason, &[], &[F::Feast]),
            (Woods, M::WildStock, &[], &[F::TakesFreely]),
            (Snow, M::WildStock, &[F::SparesMuch], &[]),
            (
                Valley,
                M::KilledByHunger,
                &[F::HandsFirst],
                &[F::PoorHelped, F::ByHead],
            ),
            (
                Desert,
                M::KilledByHunger,
                &[F::HandsFirst],
                &[F::PoorHelped, F::ByHead],
            ),
            (
                Woods,
                M::KilledByHunger,
                &[F::HandsFirst],
                &[F::PoorHelped, F::ByHead],
            ),
            (
                Snow,
                M::KilledByHunger,
                &[F::HandsFirst],
                &[F::PoorHelped, F::ByHead],
            ),
        ];
        let mut failed = Vec::new();
        for (land, what, more, less) in expected {
            let forms = [more, less].concat();
            for (n, permille) in effects(land, what, &forms).into_iter().enumerate() {
                let form = forms[n];
                let way = if n < more.len() { 1 } else { -1 };
                println!(
                    "{form:?} in {land}: {what:?} {:+.1} %",
                    permille as f64 / 10.0
                );
                if permille * way < 50 {
                    failed.push((form, land));
                }
            }
        }
        assert!(failed.is_empty(), "too little effect: {failed:?}");
    }
}
