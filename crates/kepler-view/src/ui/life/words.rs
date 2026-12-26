//! What the screens of a life say. Every word comes from what the person knows
//! ([`kepler_sim::life::known`], [`kepler_sim::life::evening`]), from their own
//! command and what was answered to it, or from their own death. No reason is
//! given that the simulation did not give.

use kepler_sim::clock::{Date, HOUR, Season, Tick};
use kepler_sim::events::{DeathReason, EventKind};
use kepler_sim::life::{self, Choice, Evening, LIVED_FROM, Larder, Met, Open, Relation};
use kepler_sim::narrate;
use kepler_sim::people::{Occupation, Sex, Status};
use kepler_sim::tales::{Slot, TaleId};
use kepler_sim::{Event, God, PersonId, WorkKind, World};

/// Courting is never put on screen where either is younger.
pub const COURTS_FROM: i32 = 18;

/// The first of a name, for a sentence.
pub fn first(name: &str) -> &str {
    name.split(' ').next().unwrap_or(name)
}

fn to_learn(trade: Occupation) -> &'static str {
    match trade {
        Occupation::Farmer => "to farm",
        Occupation::Woodcutter => "to cut wood",
        Occupation::Crafter => "a craft",
        Occupation::Hunter => "to hunt",
        Occupation::Fisher => "to fish",
        Occupation::Herder => "to herd",
        Occupation::Child | Occupation::Elder => "what they know",
    }
}

fn a_work(work: WorkKind) -> String {
    match work {
        WorkKind::Clearing => "clearing more land".into(),
        _ => format!("a {}", work.title()),
    }
}

fn god(god: God) -> &'static str {
    match god {
        God::You => "the old god",
        God::Rival => "the rival god",
    }
}

/// Who a choice is about, as far as it has to be named.
pub struct Names<'a> {
    pub world: &'a World,
}

impl Names<'_> {
    fn person(&self, id: PersonId) -> String {
        self.world.person(id).given.to_string()
    }

    /// A story in words, as the one lived in would tell it. The simulation words
    /// it for a god who reads it: here the god is not "you".
    fn story(&self, tale: TaleId, change: Option<Slot>) -> Option<String> {
        let told = life::would_tell(self.world, tale, change)?;
        let known = life::known(self.world)?;
        let about = known.stories.iter().find(|s| s.tale == tale)?.about;
        let words = narrate::telling(self.world, about, &told);
        Some(words.replace("it was your doing", "it was the old god's doing"))
    }

    /// A choice as something to decide. `to` is who it is put to.
    pub fn choice(&self, choice: Choice, to: Option<PersonId>) -> String {
        let to = to.map_or_else(|| "them".into(), |p| self.person(p));
        match choice {
            Choice::Trade(t) => format!("Ask {to} to teach you {}", to_learn(t)),
            Choice::Court(_) => format!("Ask {to} to marry you"),
            Choice::Refuse(_) => format!("Make clear you will not marry {to}"),
            Choice::Give(_) => format!("Share your food with {to}'s house"),
            Choice::Deny(_) => format!("Give {to}'s house none of your food"),
            Choice::Quarrel(_) => format!("Pick a quarrel with {to}"),
            Choice::Forgive(_) => format!("Offer {to} peace"),
            Choice::SpeakForWork(work) => format!("Ask {to} to back {}", a_work(work)),
            Choice::SpeakForCustom(form) => {
                format!("Tell {to} you want a village that {}", form.practice())
            }
            Choice::Tell { tale, change } => match self.story(tale, change) {
                Some(story) if change.is_some() => {
                    format!("Tell {to} it your way: \u{201c}{story}\u{201d}")
                }
                Some(story) => format!("Tell {to}: \u{201c}{story}\u{201d}"),
                None => format!("Tell {to} a story"),
            },
            Choice::Pray(to) => format!("Pray to {}", god(to)),
            Choice::TurnAway(from) => format!("Turn away from {}", god(from)),
            Choice::Stay => "Decide to stay, whatever comes".into(),
            Choice::Go => "Decide to leave for another land".into(),
            Choice::LeadOut => "Ask those here to leave with you".into(),
        }
    }

    /// What became of a choice, from what was logged by it: the events since its
    /// command was given. `None` if none of them is about it.
    pub fn answer<'e>(
        &self,
        choice: Choice,
        to: Option<PersonId>,
        since: impl Iterator<Item = &'e Event>,
    ) -> Option<String> {
        let (mut yes, mut no, mut chosen) = (Vec::new(), Vec::new(), false);
        for event in since {
            match &event.kind {
                EventKind::CommandRefused { why, .. } => {
                    return Some(format!("Nothing came of it: {}.", why.words()));
                }
                EventKind::Answered { yes: granted, .. } => {
                    let who = event.people.first().map(|p| self.person(*p));
                    let list = if *granted { &mut yes } else { &mut no };
                    list.extend(who);
                }
                EventKind::Chosen { .. } => chosen = true,
                _ => {}
            }
        }
        if !chosen {
            return None;
        }
        let whom = to.map_or_else(|| "them".into(), |p| self.person(p));
        if !yes.is_empty() || !no.is_empty() {
            return Some(match choice {
                Choice::LeadOut => {
                    let come = (!yes.is_empty()).then(|| format!("{} will come.", listed(&yes)));
                    let stay = (!no.is_empty()).then(|| format!("{} said no.", listed(&no)));
                    let both: Vec<String> = come.into_iter().chain(stay).collect();
                    both.join(" ")
                }
                Choice::Tell { .. } if yes.is_empty() => format!("{whom} would not have it so."),
                Choice::Tell { .. } => format!("{whom} will tell it your way now."),
                _ if yes.is_empty() => format!("{whom} said no."),
                Choice::Court(_) => format!("{whom} said yes. You are promised to each other."),
                Choice::Trade(t) => format!("{whom} agreed to teach you {}.", to_learn(t)),
                Choice::Forgive(_) => format!("{whom} took your hand. There is peace."),
                Choice::SpeakForWork(work) => format!("{whom} will back {}.", a_work(work)),
                _ => format!("{whom} agreed to stand by you."),
            });
        }
        Some(match choice {
            Choice::Refuse(_) => format!("You will not marry {whom}."),
            Choice::Give(_) => format!("You have made up your mind to feed {whom}'s house."),
            Choice::Deny(_) => format!("{whom}'s house will have nothing from you."),
            Choice::Quarrel(_) => format!("You quarrelled with {whom}."),
            Choice::Pray(to) => format!("You will pray to {}.", god(to)),
            Choice::TurnAway(from) => format!("You have turned away from {}.", god(from)),
            Choice::Tell { .. } => format!("You told it to {whom}."),
            Choice::Stay => "You will stay.".into(),
            Choice::Go => "You have made up your mind to go.".into(),
            Choice::LeadOut => "Nobody there was ready to leave with you.".into(),
            _ => "It is done.".into(),
        })
    }
}

fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [only] => only.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// How long something takes.
pub fn minutes(minutes: Tick) -> String {
    match minutes {
        30 => "half an hour".into(),
        60 => "1 hour".into(),
        m if m % 60 == 30 => format!("{}½ hours", m / HOUR),
        m if m % 60 == 0 => format!("{} hours", m / HOUR),
        m => format!("{m} minutes"),
    }
}

pub fn hours_left(evening: &Evening) -> String {
    match evening.until - evening.free_at {
        0 => "The evening is over".into(),
        left => format!("{} left this evening", minutes(left)),
    }
}

pub fn when(tick: Tick) -> String {
    let date = Date::at(tick);
    let season = match date.season() {
        Season::Spring => "Spring",
        Season::Summer => "Summer",
        Season::Autumn => "Autumn",
        Season::Winter => "Winter",
    };
    format!("{season}, year {}", date.year)
}

pub fn larder(larder: Larder) -> &'static str {
    match larder {
        Larder::Bare => "Not enough food for tomorrow",
        Larder::Days => "Food for a few days",
        Larder::Full => "Enough to eat at home",
    }
}

pub fn age_and_trade(age: i32, occupation: Occupation) -> String {
    format!("{age}, {}", occupation.name())
}

/// What somebody is to the one who looks at them.
pub fn about(met: &Met) -> String {
    let is = match met.is {
        Relation::Partner => "married to you",
        Relation::Parent => "your parent",
        Relation::Child => "your child",
        Relation::Sibling => "your brother or sister",
        Relation::Kin => "of your kin",
        Relation::Love => "whom you love",
        Relation::Friend => "your friend",
        Relation::Grudge => "you have a grudge against them",
        Relation::Liked => "somebody you like",
        Relation::Disliked => "somebody you do not like",
        Relation::Known => "somebody you know",
        Relation::Stranger => "somebody you hardly know",
    };
    let mut line = format!("{}, {is}", age_and_trade(met.age, met.trade));
    if met.married && met.is != Relation::Partner {
        line += ", married";
    }
    if met.feud {
        line += ". Their house is at feud with yours";
    }
    if met.in_need {
        line += ". Their house goes short";
    }
    line
}

fn weight(choice: Choice) -> u8 {
    match choice {
        Choice::Court(_) => 0,
        Choice::Trade(_) => 1,
        Choice::Give(_) => 2,
        Choice::Tell { change: None, .. } => 3,
        Choice::Forgive(_) => 3,
        Choice::SpeakForWork(_) | Choice::SpeakForCustom(_) => 4,
        Choice::Refuse(_) => 5,
        Choice::Deny(_) => 6,
        Choice::Quarrel(_) => 7,
        Choice::Stay => 8,
        Choice::Go => 9,
        Choice::LeadOut => 10,
        Choice::Pray(_) => 11,
        Choice::TurnAway(_) => 12,
        Choice::Tell { .. } => 13,
    }
}

/// What concerns nobody who stands there in particular.
fn is_own(open: &Open) -> bool {
    open.to.is_none() || open.choice == Choice::LeadOut
}

/// What is open with `person`, or with oneself where that is `me`, in the order
/// it is shown. Only what the evening offers, and no courting of or by anybody
/// too young.
pub fn open_with<'e>(
    world: &World,
    evening: &'e Evening,
    me: PersonId,
    person: PersonId,
) -> Vec<&'e Open> {
    let age = |p: PersonId| world.person(p).age(world.tick);
    let may_court = |other: PersonId| age(me) >= COURTS_FROM && age(other) >= COURTS_FROM;
    let mut all: Vec<&Open> = evening
        .open
        .iter()
        .filter(|o| {
            if person == me {
                is_own(o)
            } else {
                !is_own(o) && o.to == Some(person)
            }
        })
        .filter(|o| match o.choice {
            Choice::Court(other) | Choice::Refuse(other) => may_court(other),
            _ => true,
        })
        .collect();
    all.sort_by_key(|o| weight(o.choice));
    all
}

// ---- death and the heir ----------------------------------------------------

fn she(world: &World, person: PersonId) -> (&'static str, &'static str) {
    match world.person(person).sex {
        Sex::Female => ("She", "her"),
        Sex::Male => ("He", "his"),
    }
}

/// "She died of old age at 72." Only their own history is read.
pub fn death(world: &World, dead: PersonId) -> String {
    let log = world.events.history(dead).iter().rev();
    let died = log
        .filter_map(|e| world.events.get(*e))
        .find_map(|e| match e.kind {
            EventKind::Died { reason, age } => Some((reason, age)),
            _ => None,
        });
    let Some((reason, age)) = died else {
        return format!("{} has died.", she(world, dead).0);
    };
    let how = match reason {
        DeathReason::Starvation => "starved",
        DeathReason::Weakness => "died weakened by hunger",
        DeathReason::OldAge => "died of old age",
        DeathReason::Misfortune => "died of misfortune",
        DeathReason::Fever => "died of the fever",
    };
    format!("{} {how} at {age}.", she(world, dead).0)
}

fn child_of(world: &World, child: PersonId, parent: PersonId) -> bool {
    let child = world.person(child);
    [child.mother, child.father].contains(&Some(parent))
}

/// Whom somebody leaves: who they were married to and their living children.
pub fn leaves(world: &World, dead: PersonId) -> String {
    let lives = |p: &kepler_sim::people::Person| !matches!(p.status, Status::Dead { .. });
    let person = world.person(dead);
    let partner = person.partner.map(|p| world.person(p)).filter(|p| lives(p));
    let children: Vec<String> = world
        .people
        .iter()
        .filter(|p| child_of(world, p.id, dead) && lives(p))
        .map(|p| format!("{} ({})", p.given, p.age(world.tick)))
        .collect();
    let (she, her) = she(world, dead);
    let mut all = Vec::new();
    if let Some(partner) = partner {
        let what = match partner.sex {
            Sex::Female => "wife",
            Sex::Male => "husband",
        };
        all.push(format!("{her} {what} {}", partner.given));
    }
    match children.len() {
        0 => {}
        1 => all.push(format!("a child, {}", children[0])),
        n => all.push(format!("{} children, {}", count(n), listed(&children))),
    }
    if all.is_empty() {
        format!("{she} leaves no husband, wife or child.")
    } else {
        format!("{she} leaves {}.", all.join(" and "))
    }
}

fn count(n: usize) -> String {
    const WORDS: [&str; 7] = ["two", "three", "four", "five", "six", "seven", "eight"];
    let word = n.checked_sub(2).and_then(|at| WORDS.get(at));
    word.map_or_else(|| n.to_string(), |w| (*w).into())
}

/// What the heir was to the dead.
pub fn heir_is(world: &World, dead: PersonId, heir: PersonId) -> &'static str {
    let (a, b) = (world.person(dead), world.person(heir));
    let shared = |x: Option<PersonId>, y: Option<PersonId>| x.is_some() && x == y;
    if child_of(world, heir, dead) {
        "your child"
    } else if a.partner == Some(heir) {
        match b.sex {
            Sex::Female => "your wife",
            Sex::Male => "your husband",
        }
    } else if shared(a.mother, b.mother) || shared(a.father, b.father) {
        "your brother or sister"
    } else {
        "of your kin"
    }
}

pub fn go_on_as(world: &World, dead: PersonId, heir: PersonId) -> String {
    let person = world.person(heir);
    format!(
        "Go on as {}, {}, {}",
        person.given,
        heir_is(world, dead, heir),
        person.age(world.tick)
    )
}

pub fn not_yet_grown(world: &World, dead: PersonId, heir: PersonId) -> String {
    let person = world.person(heir);
    format!(
        "{}, {}, is {}. The years pass until {} is {LIVED_FROM}.",
        person.given,
        heir_is(world, dead, heir),
        person.age(world.tick),
        person.given,
    )
}
