//! What the screens of a life say. Every word comes from what the person knows
//! ([`kepler_sim::life::known`], [`kepler_sim::life::evening`]), from their own
//! command and what was answered to it, or from their own death. No reason is
//! given that the simulation did not give.

use kepler_sim::clock::{Date, HOUR, Season, Tick};
use kepler_sim::events::{DeathReason, EventKind, Reason};
use kepler_sim::life::{
    self, ADULT_FROM, Choice, Evening, HeirBy, LIVED_FROM, Larder, Lately, Met, OfHouse, Open,
    Relation, Toward,
};
use kepler_sim::narrate;
use kepler_sim::people::{Occupation, Sex, Status};
use kepler_sim::tales::{Slot, TaleId};
use kepler_sim::{Event, God, PersonId, WorkKind, World};

/// Courting is never put on screen where either is younger, nor any word about two
/// people that could be read as courting.
pub const COURTS_FROM: i32 = ADULT_FROM;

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

    /// A story in a few words, as a line of the list of them: what it is of, who,
    /// and when, last.
    pub fn headline(&self, tale: TaleId, change: Option<Slot>) -> Option<String> {
        let told = life::would_tell(self.world, tale, change)?;
        let known = life::known(self.world)?;
        let about = known.stories.iter().find(|s| s.tale == tale)?.about;
        let words = narrate::headline(self.world, about, &told, change);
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

    /// What weighed most, as the simulation logged it with the answer. `asked`
    /// is who answered.
    pub(super) fn why(&self, asked: PersonId, choice: Choice, reason: Reason) -> String {
        // Where either of the two is young, in words that are about a house.
        let age = |p: PersonId| self.world.person(p).age(self.world.tick);
        let mine = life::known(self.world).map(|k| k.who.age);
        let young = age(asked) < ADULT_FROM || mine.is_some_and(|a| a < ADULT_FROM);
        let person = self.world.person(asked);
        let (she, her, herself) = match person.sex {
            Sex::Female => ("She", "her", "she"),
            Sex::Male => ("He", "his", "he"),
        };
        let them = match person.sex {
            Sex::Female => "her",
            Sex::Male => "him",
        };
        let hers = if person.sex == Sex::Female {
            "hers"
        } else {
            "his"
        };
        match reason {
            Reason::Unmoved if young => {
                format!("Nothing spoke for it either way: {herself} simply chose so.")
            }
            Reason::Likes if young => format!("{she} thinks well of you."),
            Reason::Dislikes if young => format!("{she} does not think well of you."),
            Reason::Gain if young => format!("It would do {her} family good."),
            Reason::LovesAnother | Reason::Refused | Reason::Promised if young => {
                "It was not to be.".into()
            }
            Reason::Unmoved => {
                format!("Nothing about the two of you spoke for it: {herself} simply chose so.")
            }
            Reason::Stranger => format!("{she} hardly knows you."),
            Reason::LarderLow => format!("{} larder is low.", capital(her)),
            Reason::LarderFull => format!("{she} has plenty, and so has the store."),
            Reason::Gain => format!("It would do {them} good."),
            Reason::TakesWork => format!("{} house has too little work as it is.", capital(her)),
            Reason::Grief => format!("There has been a death in {her} house."),
            Reason::Newborn => format!("There is a new child in {her} house."),
            Reason::Helped => format!("Your house fed {hers} when it went short."),
            Reason::TurnedThemAway => format!("Your house turned {hers} away."),
            Reason::Old => format!("{she} is old, and set in {her} ways."),
            Reason::Young => format!("{she} is young, and ready for something new."),
            Reason::Feud => format!("Your house and {her} house are at feud."),
            Reason::Likes => format!("{she} is fond of you."),
            Reason::Dislikes => format!("{she} does not care for you."),
            Reason::LovesAnother => format!("{} heart is with somebody else.", capital(her)),
            Reason::Proud => format!("{she} is too proud to be easily asked."),
            Reason::Generous => format!("{she} is open-handed by nature."),
            Reason::NoRoom => match choice {
                Choice::Trade(t) => {
                    format!("There are {} enough already.", trades(t))
                }
                _ => "There is no room for it.".into(),
            },
            Reason::Regarded => "People here think well of you.".into(),
            Reason::LittleRegard => "Your word does not carry far here.".into(),
            Reason::AskedAgain => format!("You have asked {them} often of late."),
            Reason::Restless => format!("{she} was restless already."),
            Reason::Trouble => format!("{} house has been struggling.", capital(her)),
            Reason::Refused => "One of you had made it clear it would not be.".into(),
            Reason::Promised => "One of you is promised to somebody else.".into(),
            Reason::TooStubborn => format!("{she} is too stubborn to make peace."),
            Reason::HouseStays => format!("{} house has decided to stay.", capital(her)),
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
                EventKind::Answered {
                    yes: granted,
                    reason,
                    ..
                } => {
                    let who = event.people.first().map(|p| (*p, *reason));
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
            let named = |all: &[(PersonId, Reason)]| {
                listed(&all.iter().map(|a| self.person(a.0)).collect::<Vec<_>>())
            };
            let said = match choice {
                Choice::LeadOut => {
                    let come = (!yes.is_empty()).then(|| format!("{} will come.", named(&yes)));
                    let stay = no.iter().map(|&(p, why)| {
                        let why = self.why(p, choice, why);
                        format!("{} said no. {why}", self.person(p))
                    });
                    let all: Vec<String> = come.into_iter().chain(stay).collect();
                    return Some(all.join(" "));
                }
                _ if yes.is_empty() => format!("{whom} said no."),
                Choice::Tell { .. } => format!("{whom} will tell it your way now."),
                Choice::Court(_) => format!("{whom} said yes. You are promised to each other."),
                Choice::Trade(t) => format!("{whom} agreed to teach you {}.", to_learn(t)),
                Choice::Forgive(_) => format!("{whom} took your hand. There is peace."),
                Choice::SpeakForWork(work) => format!("{whom} will back {}.", a_work(work)),
                _ => format!("{whom} agreed to stand by you."),
            };
            let first = yes.first().or(no.first());
            let why = first.map(|&(p, why)| self.why(p, choice, why));
            return Some(match why {
                Some(why) => format!("{said} {why}"),
                None => said,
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

fn capital(word: &str) -> String {
    let mut chars = word.chars();
    let first = chars.next().map(|c| c.to_ascii_uppercase());
    first.into_iter().chain(chars).collect()
}

fn trades(trade: Occupation) -> &'static str {
    match trade {
        Occupation::Farmer => "farmers",
        Occupation::Woodcutter => "woodcutters",
        Occupation::Crafter => "crafters",
        Occupation::Hunter => "hunters",
        Occupation::Fisher => "fishers",
        Occupation::Herder => "herders",
        Occupation::Child | Occupation::Elder => "hands",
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
/// Most that are shown beside whoever is lived in.
pub const BESIDE: usize = 8;

/// Those beside who matter most, in the order in which they stand: whom a word can
/// be said to, then by what they are to whoever is lived in.
pub(super) fn those_shown(evening: &Evening) -> Vec<&Met> {
    let listens = |m: &Met| {
        evening
            .open
            .iter()
            .any(|o| o.to == Some(m.id) && Group::of(o.choice).is_some())
    };
    let rank = |m: &Met| match m.is {
        Relation::Partner => 0,
        Relation::Parent | Relation::Child | Relation::Sibling => 1,
        Relation::Love => 2,
        Relation::Friend => 3,
        Relation::Grudge => 4,
        Relation::Kin => 5,
        Relation::Liked => 6,
        Relation::Disliked => 7,
        Relation::Known => 8,
        Relation::Stranger => 9,
    };
    let mut most: Vec<(bool, u8, usize)> = evening
        .beside
        .iter()
        .enumerate()
        .map(|(at, m)| (!listens(m), rank(m), at))
        .collect();
    most.sort_unstable();
    most.truncate(BESIDE);
    most.sort_unstable_by_key(|m| m.2);
    most.into_iter().map(|m| &evening.beside[m.2]).collect()
}

/// What is known of how somebody's house is placed, in one short line.
fn lately(sex: Sex, lately: Lately) -> String {
    let her = match sex {
        Sex::Female => "her",
        Sex::Male => "his",
    };
    let year = |t: Tick| Date::at(t).year;
    match lately {
        Lately::Fed(t) => format!("You fed {her} house in year {}", year(t)),
        Lately::TurnedAway(t) => format!("You turned {her} house away in year {}", year(t)),
        Lately::Mourning => format!("There has been a death in {her} house"),
        Lately::Newborn => format!("There is a new child in {her} house"),
        Lately::LarderLow => format!("{} larder is low", capital(her)),
    }
}

fn relation(is: Relation) -> &'static str {
    match is {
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
    }
}

/// What a young person is in the village, or a grown one to a young one: what they
/// are, and nothing of what anybody feels.
fn as_they_are(sex: Sex, met: &Met) -> String {
    let female = sex == Sex::Female;
    let pick = |she: &'static str, he: &'static str| if female { she } else { he };
    match met.is {
        Relation::Parent => return format!("your {}", pick("mother", "father")),
        Relation::Child => return format!("your {}", pick("daughter", "son")),
        Relation::Sibling => return format!("your {}", pick("sister", "brother")),
        Relation::Kin => return "of your kin".into(),
        _ => {}
    }
    let Some(OfHouse { parent, next_door }) = &met.child else {
        return "a neighbour".into();
    };
    let works = !matches!(met.trade, Occupation::Child | Occupation::Elder);
    let daughter = pick("daughter", "son");
    let house = || {
        if *next_door {
            "from next door".into()
        } else {
            let surname = met.name.rsplit(' ').next().unwrap_or(&met.name);
            format!("of the {surname} house")
        }
    };
    match parent {
        Some((theirs, trade)) if works && *trade == met.trade => {
            let with = match theirs {
                Sex::Female => "mother",
                Sex::Male => "father",
            };
            format!(
                "learns {} with {} {with}",
                to_learn(*trade),
                pick("her", "his")
            )
        }
        _ if works => format!("learns {}", to_learn(met.trade)),
        Some((_, trade)) if !matches!(trade, Occupation::Child | Occupation::Elder) => {
            format!("{}'s {daughter} {}", trade.name(), house())
        }
        Some(_) => format!("a {daughter} {}", house()),
        None => "a neighbour's child".into(),
    }
}

/// Who somebody is to whoever is lived in, who is `mine` years old, and apart from
/// that the few things that are known of how they stand, to be weighed before asking.
pub fn about(world: &World, met: &Met, mine: i32) -> (String, Vec<String>) {
    let sex = world.person(met.id).sex;
    let young = met.age < ADULT_FROM;
    let mut line = if young {
        format!("{}, {}", met.age, as_they_are(sex, met))
    } else {
        let is = if mine < ADULT_FROM {
            as_they_are(sex, met)
        } else {
            relation(met.is).into()
        };
        format!("{}, {is}", age_and_trade(met.age, met.trade))
    };
    if met.married && met.is != Relation::Partner && !young {
        line += ", married";
    }
    let her = match sex {
        Sex::Female => "her",
        Sex::Male => "his",
    };
    let mut known = Vec::new();
    if met.feud {
        known.push(format!("{} house is at feud with yours", capital(her)));
    }
    match met.toward {
        Some(Toward::Warm) => known.push("Warm to you".into()),
        Some(Toward::Cold) => known.push(format!("Keeps {her} distance")),
        None => {}
    }
    let short = |l: &Lately| met.in_need && *l == Lately::LarderLow;
    let lately_of = met.lately.iter().filter(|l| !short(l));
    known.extend(lately_of.map(|l| lately(sex, *l)));
    if met.in_need {
        known.push(format!("{} house goes short", capital(her)));
    }
    known.truncate(KNOWN_LINES);
    (line, known)
}

/// How whoever is lived in is thought of, as they can tell themselves.
pub fn standing(of_them: Toward) -> String {
    match of_them {
        Toward::Warm => "People here think well of you".into(),
        Toward::Cold => "Your word does not carry far here".into(),
    }
}

/// The most that is said of somebody before asking.
const KNOWN_LINES: usize = 3;

/// Kinds of choice that are many, and open a short list of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Tales,
    Works,
    Customs,
}

impl Group {
    pub const ALL: [Self; 3] = [Self::Tales, Self::Works, Self::Customs];

    pub fn of(choice: Choice) -> Option<Self> {
        match choice {
            Choice::Tell { .. } => Some(Self::Tales),
            Choice::SpeakForWork(_) => Some(Self::Works),
            Choice::SpeakForCustom(_) => Some(Self::Customs),
            _ => None,
        }
    }

    /// The one line that opens them.
    pub fn line(self, whom: &str) -> String {
        match self {
            Self::Tales => format!("Tell {whom} a story \u{2026}"),
            Self::Works => format!("Ask {whom} to back a building \u{2026}"),
            Self::Customs => "Speak about how the village lives \u{2026}".into(),
        }
    }
}

/// What is personal comes first: help, quarrel, court, peace, then the rest.
fn weight(choice: Choice) -> u8 {
    match choice {
        Choice::Give(_) => 0,
        Choice::Deny(_) => 1,
        Choice::Quarrel(_) => 2,
        Choice::Court(_) => 3,
        Choice::Refuse(_) => 4,
        Choice::Forgive(_) => 5,
        Choice::Trade(_) => 6,
        Choice::Stay => 7,
        Choice::Go => 8,
        Choice::LeadOut => 9,
        Choice::Pray(_) => 10,
        Choice::TurnAway(_) => 11,
        Choice::Tell { change: None, .. } => 12,
        Choice::Tell { .. } => 13,
        Choice::SpeakForWork(_) => 14,
        Choice::SpeakForCustom(_) => 15,
    }
}

/// The most of a long sentence that is shown until it is looked at: two lines.
const TWO_LINES: usize = 74;

/// A long sentence cut at a word, `None` if it fits.
pub fn cut(words: &str) -> Option<String> {
    let (end, _) = words.char_indices().nth(TWO_LINES)?;
    let head = &words[..end];
    let head = head.rfind(' ').map_or(head, |at| &head[..at]);
    Some(format!(
        "{}\u{2026}",
        head.trim_end_matches([',', ';', ':'])
    ))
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
        // The age never wraps away from its name.
        .map(|p| format!("{}\u{a0}({})", p.given, p.age(world.tick)))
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

/// Why the heir is this one of those who stood as near, where there was a choice.
pub fn why_heir(world: &World, dead: PersonId, heir: PersonId, by: HeirBy) -> Option<String> {
    let name = &world.person(heir).given;
    let her = match world.person(dead).sex {
        Sex::Female => "her",
        Sex::Male => "him",
    };
    let whose = match world.person(dead).sex {
        Sex::Female => "her",
        Sex::Male => "his",
    };
    let others = if child_of(world, heir, dead) {
        "children"
    } else {
        "kin"
    };
    match by {
        HeirBy::Only => None,
        HeirBy::Closest => Some(format!("Of {whose} {others}, {name} was closest to {her}.")),
        HeirBy::Eldest => Some(format!(
            "Of {whose} {others}, none was closer to {her} than {name}, the eldest of those closest."
        )),
        HeirBy::Told => Some(format!(
            "{name} heard more of {whose} stories than anybody else."
        )),
    }
}

/// About as many letters as a line of the quiet page holds.
const LINE: usize = 64;

/// A long sentence broken into lines of about one length, so that no word or two
/// are left alone on the last.
pub fn balanced(text: &str) -> String {
    let length = text.chars().count();
    let lines = length.div_ceil(LINE).max(1);
    let mut out = String::new();
    let (mut at, mut breaks) = (0, 1);
    for word in text.split(' ') {
        let letters = word.chars().count();
        if !out.is_empty() {
            // Break before the word whose middle is past this line's share.
            if breaks < lines && (at + 1 + letters / 2) * lines > length * breaks {
                out.push('\n');
                breaks += 1;
            } else {
                out.push(' ');
            }
            at += 1;
        }
        out.push_str(word);
        at += letters;
    }
    out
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
