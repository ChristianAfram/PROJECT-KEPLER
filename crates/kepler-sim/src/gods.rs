//! Gods as data: what people believe of them, the favour that belief brings and
//! the powers it pays for, and the shrines that stand to them.
//!
//! A world may have none ([`World::gods`] is `None`) and is then the world of
//! version 1.1 to the last bit. With gods there are always both, and what holds for
//! one holds for the other: the same powers at the same prices, out of an account
//! that only people fill.
//!
//! Each land keeps a [`Gods`] of its own. What more than one system needs is here
//! and nowhere else:
//! - Favour changes only together with an event that says so. [`EventKind::favour`]
//!   reads the amount back, so the log is the account.
//! - Trust and fear change only through `World::sway_all`, which wants the event that
//!   did it and tells when somebody begins or ceases to believe.
//! - [`Gods::faith`] lists the residents and nobody else. People on the road take
//!   what they believe along, see [`crate::realm`].
//!
//! Who blames whom, what the rival wants and when a shrine is built is up to
//! `systems::faith`, `systems::rival` and `systems::shrines`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize};

use crate::clock::{MONTH, Tick, YEAR};
use crate::coarse::belief::Creed;
use crate::commands::Command;
use crate::dice::Dice;
use crate::events::{EventKind, EventLog, Far};
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::ledger::{Book, Favour, Food};
use crate::people::MAX;
use crate::works::{Stage, WHOLE};
use crate::world::{World, note_cause};

/// Whoever trusts or fears a god at least this much believes in it, permille.
pub const BELIEVES: i32 = 300;
/// A god in whom nobody has believed for so long is forgotten, and has lost.
pub const FORGOTTEN_AFTER: Tick = YEAR;
/// What each god has in each land at the founding: a good deed or two.
pub const FIRST_FAVOUR: i64 = 300;
/// One in so many has to begin or cease to believe at once to be news.
const NEWS_PART: usize = 20;
/// How far the mean trust or fear of a village moves before it is told again.
pub const TOLD_STEP: i32 = 100;

/// Most that founders trust and fear either god, permille. Half of them believe.
const FOUNDERS: (f64, f64) = (600.0, 200.0);
/// The same for strangers from beyond the map, who have heard tales at most.
const STRANGERS: (f64, f64) = (200.0, 200.0);
/// Share of their parents' trust and fear that children are brought up with.
const HANDED_DOWN: i32 = 700;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum God {
    /// The player.
    You,
    Rival,
}

impl God {
    pub const ALL: [Self; 2] = [Self::You, Self::Rival];

    pub fn other(self) -> Self {
        match self {
            Self::You => Self::Rival,
            Self::Rival => Self::You,
        }
    }

    /// As people in the log are told of them, to stand anywhere in a sentence.
    pub fn title(self) -> &'static str {
        match self {
            Self::You => "the player",
            Self::Rival => "the rival god",
        }
    }
}

impl std::fmt::Display for God {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::You => "you",
            Self::Rival => "rival",
        })
    }
}

/// Whether a world has gods who live on belief. Chosen at the founding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WithGods {
    On,
    /// Powers are free and nobody believes anything, as in version 1.1.
    #[default]
    Off,
}

impl std::fmt::Display for WithGods {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::On => "on",
            Self::Off => "off",
        })
    }
}

impl std::str::FromStr for WithGods {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "on" => Ok(Self::On),
            "off" => Ok(Self::Off),
            _ => Err("expected on or off".into()),
        }
    }
}

/// The two ways to believe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Feeling {
    Trust,
    Fear,
}

impl Feeling {
    pub const ALL: [Self; 2] = [Self::Trust, Self::Fear];

    /// "trust" or "fear", as a noun.
    pub fn name(self) -> &'static str {
        match self {
            Self::Trust => "trust",
            Self::Fear => "fear",
        }
    }
}

/// What people make of something they credit to a god.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    Thanks,
    Blame,
}

/// What one person holds of one god, both 0..=1000. `why` is the event that last
/// raised it, or the one with which this life or this stay began: the reason they
/// hold it. Any event may lie in the log of another land if they brought it with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Faith {
    pub trust: i32,
    pub fear: i32,
    pub trust_why: Far,
    pub fear_why: Far,
    /// By `Feeling as usize`: what last lowered it since, as long as such losses
    /// outweigh what merely faded.
    lost: [Option<Far>; 2],
    /// By how much such losses still outweigh it.
    outweighs: [i32; 2],
    /// What they no longer believe out of it for, if they once did and something
    /// took it from them. What only fades leaves nothing here.
    ended: [Option<Far>; 2],
}

impl Faith {
    /// Somebody who begins with this.
    pub fn new(trust: i32, fear: i32, why: Far) -> Self {
        Self {
            trust,
            fear,
            trust_why: why,
            fear_why: why,
            lost: [None; 2],
            outweighs: [0; 2],
            ended: [None; 2],
        }
    }

    /// What somebody holds by now, of whom only that was counted. `before` is what they
    /// held when last seen. `raised` and `lowered` are what moved it since, if anything
    /// did.
    pub(crate) fn counted(
        before: Self,
        held: [i32; 2],
        raised: [Option<Far>; 2],
        lowered: [Option<Far>; 2],
    ) -> Self {
        let mut now = before;
        [now.trust, now.fear] = held;
        now.trust_why = raised[0].unwrap_or(now.trust_why);
        now.fear_why = raised[1].unwrap_or(now.fear_why);
        for (n, feeling) in Feeling::ALL.into_iter().enumerate() {
            if raised[n].is_some() || lowered[n].is_some() {
                now.lost[n] = lowered[n];
                let less = before.of(feeling) - held[n];
                now.outweighs[n] = lowered[n].map_or(0, |_| less.clamp(1, MAX));
            }
            if held[n] >= BELIEVES {
                now.ended[n] = None;
            } else if before.of(feeling) >= BELIEVES {
                now.ended[n] = now.lost[n];
            }
        }
        now
    }

    pub fn of(&self, feeling: Feeling) -> i32 {
        match feeling {
            Feeling::Trust => self.trust,
            Feeling::Fear => self.fear,
        }
    }

    pub fn why(&self, feeling: Feeling) -> Far {
        match feeling {
            Feeling::Trust => self.trust_why,
            Feeling::Fear => self.fear_why,
        }
    }

    /// The event that last lowered it since it last rose. `None` if it rose since, or
    /// if more of it has faded than was taken: then a small old loss is not why.
    pub fn lost(&self, feeling: Feeling) -> Option<Far> {
        self.lost[feeling as usize]
    }

    /// What took from them the belief they once had out of this feeling.
    pub fn ended(&self, feeling: Feeling) -> Option<Far> {
        self.ended[feeling as usize]
    }

    /// Every event it refers to.
    pub fn reasons(&self) -> impl Iterator<Item = Far> {
        let since = self.lost.into_iter().chain(self.ended).flatten();
        [self.trust_why, self.fear_why].into_iter().chain(since)
    }

    fn change(&mut self, feeling: Feeling, by: i32, why: Option<Far>) {
        let (held, cited) = match feeling {
            Feeling::Trust => (&mut self.trust, &mut self.trust_why),
            Feeling::Fear => (&mut self.fear, &mut self.fear_why),
        };
        let was = *held;
        *held = was.saturating_add(by).clamp(0, MAX);
        let (lost, outweighs, ended) = (
            &mut self.lost[feeling as usize],
            &mut self.outweighs[feeling as usize],
            &mut self.ended[feeling as usize],
        );
        if *held > was {
            *cited = why.unwrap_or(*cited);
            (*lost, *outweighs) = (None, 0);
            if *held >= BELIEVES {
                *ended = None;
            }
        } else if *held < was {
            let less = was - *held;
            if why.is_some() {
                (*lost, *outweighs) = (why, *outweighs + less);
            } else if *outweighs > less {
                *outweighs -= less;
            } else {
                (*lost, *outweighs) = (None, 0);
            }
            if was >= BELIEVES && *held < BELIEVES {
                *ended = *lost;
            }
        }
    }

    pub fn believes(&self) -> bool {
        self.trust >= BELIEVES || self.fear >= BELIEVES
    }

    /// The stronger of the two, trust if they are equal.
    pub fn strongest(&self) -> Feeling {
        if self.fear > self.trust {
            Feeling::Fear
        } else {
            Feeling::Trust
        }
    }
}

/// Something that moves what one resident holds of a god.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub person: PersonId,
    pub god: God,
    pub feeling: Feeling,
    pub by: i32,
    /// The event that did it. `None` for what only fades.
    pub why: Option<EventId>,
}

/// What one person holds of both gods, in the order of `God::ALL`.
pub type Beliefs = [Faith; 2];

/// What versions of saves before 9 held of a [`Faith`]: not by how much a loss outweighs
/// what faded since.
#[derive(Deserialize)]
struct OldFaith {
    trust: i32,
    fear: i32,
    trust_why: Far,
    fear_why: Far,
    lost: [Option<Far>; 2],
    ended: [Option<Far>; 2],
}

impl From<OldFaith> for Faith {
    fn from(old: OldFaith) -> Self {
        Self {
            trust: old.trust,
            fear: old.fear,
            trust_why: old.trust_why,
            fear_why: old.fear_why,
            lost: old.lost,
            // Nobody wrote down how much it was: it stays why until the year fades.
            outweighs: old.lost.map(|lost| i32::from(lost.is_some())),
            ended: old.ended,
        }
    }
}

#[derive(Deserialize)]
struct OldGods {
    standing: [Standing; 2],
    faith: BTreeMap<PersonId, [OldFaith; 2]>,
    shrines: Vec<Shrine>,
    judged: u32,
}

/// Read the gods of a land as version 8 of saves wrote them.
pub(crate) fn read_old<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Gods>, D::Error> {
    let old = Option::<OldGods>::deserialize(from)?;
    Ok(old.map(|old| Gods {
        standing: old.standing,
        faith: brought_up(old.faith),
        shrines: old.shrines,
        judged: old.judged,
        one_of_many: false,
    }))
}

/// The same for what travellers hold.
pub(crate) fn read_old_beliefs<'de, K, D>(from: D) -> Result<BTreeMap<K, Beliefs>, D::Error>
where
    K: Ord + Deserialize<'de>,
    D: Deserializer<'de>,
{
    BTreeMap::deserialize(from).map(brought_up)
}

fn brought_up<K: Ord>(old: BTreeMap<K, [OldFaith; 2]>) -> BTreeMap<K, Beliefs> {
    let held = old.into_iter();
    held.map(|(who, held)| (who, held.map(Faith::from)))
        .collect()
}

/// How one god stands in one land.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Standing {
    /// What people gave and powers took. See [`Standing::held`].
    pub favour: Book<Favour>,
    /// The last midnight at which somebody here believed in it.
    pub last_believed: Tick,
    /// The latest event told of that cost it believers, or its coming. That which
    /// cost it the last one is always told.
    pub last_loss: EventId,
    /// Its latest deed: when, and the `Command` or `RivalDeed`.
    pub last_deed: Option<(Tick, EventId)>,
    /// The `GodForgotten`. It has lost, and nothing brings it back.
    pub lost: Option<EventId>,
    /// Mean trust and fear of the village when they were last told, and the
    /// event of it: a `VillageFaithTurned`, or its coming.
    pub told: (i32, i32, EventId),
}

impl Standing {
    /// Favour it can spend now.
    pub fn held(&self) -> i64 {
        self.favour.balance(Favour::Held)
    }
}

/// A shrine, or what is left of one. Each god has a site for one of trust and one of
/// fear, so `god` and `built_of` name it, and a new one rises on the ruins of the
/// old: see [`crate::valley::Valley::shrine`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shrine {
    pub god: God,
    pub built_of: Feeling,
    pub stage: Stage,
    /// When it was last begun.
    pub begun: Tick,
    /// When the present stage began.
    pub since: Tick,
    /// 0..=[`WHOLE`], as for a work.
    pub condition: i32,
    /// Minutes of work done, and wanted in all, while it is being built.
    pub done: i64,
    pub wanted: i64,
    /// When somebody last prayed or feasted there, or built on it.
    pub last_visit: Tick,
    /// The latest `ShrineBegun`.
    pub begun_by: EventId,
    /// The latest event that changed its stage, or its being sound.
    pub event: EventId,
    /// What last took somebody from here who came to it, since it was begun.
    pub parted: Option<EventId>,
}

impl Shrine {
    pub fn stands(&self) -> bool {
        self.stage == Stage::Standing
    }

    /// How far the building has got, 0..=1000.
    pub fn progress(&self) -> i32 {
        match self.stage {
            Stage::Building => {
                let done = self.done.clamp(0, self.wanted);
                (done * 1000 / self.wanted.max(1)) as i32
            }
            Stage::Standing => 1000,
            Stage::Ruined => 0,
        }
    }
}

/// Both gods in one land.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gods {
    /// In the order of `God::ALL`. See [`Gods::of`].
    pub standing: [Standing; 2],
    /// Everybody who lives here, and nobody else. (Those who leave this land by the
    /// road stay listed until the exchange at the end of that same tick.)
    pub faith: BTreeMap<PersonId, Beliefs>,
    /// In the order in which they were first begun. A shrine never leaves the list,
    /// so its index names it for good. No two have both god and feeling in common.
    pub shrines: Vec<Shrine>,
    /// Events from this number on have not been judged by `systems::faith` yet.
    pub judged: u32,
    /// Whether they know other villages, see [`crate::settlements`]: then nobody here
    /// can tell that a god is forgotten.
    #[serde(skip)]
    pub(crate) one_of_many: bool,
}

impl Gods {
    pub fn of(&self, god: God) -> &Standing {
        &self.standing[god as usize]
    }

    pub(crate) fn of_mut(&mut self, god: God) -> &mut Standing {
        &mut self.standing[god as usize]
    }

    /// What a resident holds of a god. `None` for anybody else.
    pub fn faith(&self, person: PersonId, god: God) -> Option<&Faith> {
        self.faith.get(&person).map(|b| &b[god as usize])
    }

    /// How many residents believe in a god. Somebody can believe in both.
    pub fn believers(&self, god: God) -> usize {
        let of_god = self.faith.values().map(|b| &b[god as usize]);
        of_god.filter(|f| f.believes()).count()
    }

    /// Mean trust and fear of the residents, permille.
    pub fn mean(&self, god: God) -> (i32, i32) {
        let heads = self.faith.len().max(1) as i64;
        let sum = |feeling| -> i64 {
            let held = self.faith.values().map(|b| b[god as usize].of(feeling));
            held.map(i64::from).sum()
        };
        let mean = |feeling| (sum(feeling) / heads) as i32;
        (mean(Feeling::Trust), mean(Feeling::Fear))
    }

    /// Whether a god can use this power now. A forgotten one can do nothing.
    pub fn can_afford(&self, god: God, command: &Command) -> bool {
        self.of(god).lost.is_none() && self.of(god).held() >= price(command)
    }

    /// Index and shrine of a god that is built of this, in whatever stage.
    pub fn shrine(&self, god: God, built_of: Feeling) -> Option<(usize, &Shrine)> {
        let mut all = self.shrines.iter().enumerate();
        all.find(|(_, s)| (s.god, s.built_of) == (god, built_of))
    }

    /// For loading: what the rest of the crate counts on.
    pub(crate) fn is_possible(&self, world: &World) -> bool {
        let event = |e: EventId| e.index() < world.events.len();
        let past = |t: Tick| (0..=world.tick).contains(&t);
        let felt = |f: i32| (0..=MAX).contains(&f);
        self.faith.keys().eq(&world.residents)
            && self.faith.values().flatten().all(|f| {
                let here = |why: Far| why.land != world.homeland || event(why.event);
                let weighed =
                    |(lost, by): (&Option<Far>, i32)| felt(by) && lost.is_some() == (by > 0);
                felt(f.trust)
                    && felt(f.fear)
                    && f.reasons().all(here)
                    && f.lost.iter().zip(f.outweighs).all(weighed)
            })
            && self.standing.iter().all(|s| {
                s.favour.is_possible()
                    && past(s.last_believed)
                    && event(s.last_loss)
                    && s.last_deed.is_none_or(|(t, e)| past(t) && event(e))
                    && s.lost.is_none_or(event)
                    && felt(s.told.0)
                    && felt(s.told.1)
                    && event(s.told.2)
            })
            && self.shrines.iter().enumerate().all(|(i, s)| {
                let twin = |o: &Shrine| (o.god, o.built_of) == (s.god, s.built_of);
                !self.shrines[..i].iter().any(twin)
                    && [s.begun, s.since, s.last_visit].into_iter().all(past)
                    && (0..=WHOLE).contains(&s.condition)
                    && s.done >= 0
                    && s.wanted >= 0
                    && event(s.begun_by)
                    && event(s.event)
                    && s.parted.is_none_or(event)
            })
            && self.judged as usize <= world.events.len()
    }
}

/// What a power costs either god, in favour. The one table of prices, for the
/// player, the rival and whoever shows them. An amount above the maximum costs what
/// the maximum does, for that is what is given, and an amount of 0 costs nothing.
/// What it is aimed at does not matter: lightning into open ground is paid for too.
///
/// | Power | Favour |
/// |---|---|
/// | drought, cold | 250 a year |
/// | fair weather | 300 a year |
/// | rain | 2 a millimetre |
/// | gift of grain | 8 a tonne |
/// | open stores | 25 a month |
/// | gift of silver | 1 for 5 pounds, begun ones in full |
/// | settlers | 120 a household |
/// | fever | 200, 400 or 600 by severity |
/// | lightning | 120 |
/// | healing | 40 |
/// | an idea | 80 |
pub fn price(command: &Command) -> i64 {
    match command.bounded() {
        Command::Drought { years } | Command::Cold { years } => 250 * i64::from(years),
        Command::Fair { years } => 300 * i64::from(years),
        Command::Rain { mm } => 2 * i64::from(mm),
        Command::GiftGrain { tons } => 8 * i64::from(tons),
        Command::OpenStores { months } => 25 * i64::from(months),
        Command::GiftMoney { pounds } => i64::from(pounds.div_ceil(5)),
        Command::Settlers { households } => 120 * i64::from(households),
        Command::Fever { severity } => 200 * i64::from(severity),
        Command::Strike { .. } => 120,
        Command::Heal { .. } => 40,
        Command::Inspire { .. } => 80,
    }
}

/// How long the hand of a god is still in what came of its deed. In the end
/// everything goes back to everything.
pub const HAND_FELT: Tick = YEAR;

/// Whether a god had a hand in it: among all that led to `what` within
/// [`HAND_FELT`] is a deed of that god, or one that lasted until then. What led to
/// a deed does not count, for that is the doing of whoever did it. Both gods can
/// have had a hand in one thing. Knows only what this land's log knows.
pub fn did(events: &EventLog, what: EventId, god: God) -> bool {
    let Some(what) = events.get(what) else {
        return false;
    };
    let since = what.tick - HAND_FELT;
    let mut seen = BTreeSet::from([what.id]);
    let mut open = vec![what];
    while let Some(event) = open.pop() {
        if let Some((by, command)) = event.kind.deed() {
            if by == god && event.tick + lasts(&command) >= since {
                return true;
            }
            continue;
        }
        let causes = event.causes.iter().filter_map(|c| events.get(*c));
        let recent = causes.filter(|c| c.tick >= since || c.kind.deed().is_some());
        for cause in recent {
            if seen.insert(cause.id) {
                open.push(cause);
            }
        }
    }
    false
}

/// How long a power goes on by itself.
pub(crate) fn lasts(command: &Command) -> Tick {
    match command.bounded() {
        Command::Drought { years } | Command::Cold { years } | Command::Fair { years } => {
            Tick::from(years) * YEAR
        }
        Command::OpenStores { months } => Tick::from(months) * MONTH,
        _ => 0,
    }
}

/// Beliefs drawn for somebody who holds nothing yet, with the same luck for both
/// gods. `most` is what they can hold of trust and of fear.
fn drawn(most: (f64, f64), why: Far, dice: &mut Dice) -> Beliefs {
    God::ALL.map(|_| {
        let trust = dice.range(0.0, most.0) as i32;
        Faith::new(trust, dice.range(0.0, most.1) as i32, why)
    })
}

impl World {
    /// Both gods come to this land, at its founding.
    pub(crate) fn gods_come(&mut self) {
        let founding = EventId(0);
        let standing = God::ALL.map(|god| {
            let favour = FIRST_FAVOUR;
            let event = self.emit(EventKind::GodCame { god, favour }, &[founding]);
            let mut book = Book::default();
            book.transfer(Favour::Founding, Favour::Held, favour);
            Standing {
                favour: book,
                last_believed: self.tick,
                last_loss: event,
                last_deed: None,
                lost: None,
                told: (0, 0, event),
            }
        });
        let mut dice = self.dice("faith of founders");
        let why = self.here(founding);
        let residents = self.residents.iter();
        let faith = residents.map(|p| (*p, drawn(FOUNDERS, why, &mut dice)));
        let mut gods = Gods {
            standing,
            faith: faith.collect(),
            shrines: Vec::new(),
            judged: self.events.len() as u32,
            one_of_many: false,
        };
        for god in God::ALL {
            let (trust, fear) = gods.mean(god);
            let told = &mut gods.of_mut(god).told;
            (told.0, told.1) = (trust, fear);
        }
        self.gods = Some(gods);
    }

    /// Founders from another village bring the gods they had there, who can spend what
    /// they are given anywhere, and get nothing for a new village.
    pub(crate) fn gods_follow(&mut self, creed: &Creed) {
        let founding = EventId(0);
        let standing = God::ALL.map(|god| {
            let lost = creed.is_lost(god);
            let event = if lost {
                self.emit(EventKind::GodForgotten { god }, &[founding])
            } else {
                self.emit(EventKind::GodCame { god, favour: 0 }, &[founding])
            };
            Standing {
                favour: Book::default(),
                last_believed: self.tick,
                last_loss: event,
                last_deed: None,
                lost: lost.then_some(event),
                told: (0, 0, event),
            }
        });
        let why = self.here(founding);
        // Who of them holds how much nobody counted.
        let mut dice = self.dice("faith of founders");
        let mut held: BTreeMap<PersonId, [[i32; 2]; 2]> = BTreeMap::new();
        for god in God::ALL {
            for feeling in Feeling::ALL {
                let residents = self.residents.iter();
                let mut lots: Vec<_> = residents.map(|p| (dice.below(1 << 30), *p)).collect();
                lots.sort_unstable();
                let much = creed.drawn(god, feeling, lots.len());
                for ((_, person), much) in lots.into_iter().zip(much) {
                    held.entry(person).or_default()[god as usize][feeling as usize] = much;
                }
            }
        }
        let faith = held.into_iter();
        let faith = faith.map(|(p, held)| (p, held.map(|[t, f]| Faith::new(t, f, why))));
        let mut gods = Gods {
            standing,
            faith: faith.collect(),
            shrines: Vec::new(),
            judged: self.events.len() as u32,
            one_of_many: true,
        };
        for god in God::ALL {
            let (trust, fear) = gods.mean(god);
            let told = &mut gods.of_mut(god).told;
            (told.0, told.1) = (trust, fear);
        }
        self.gods = Some(gods);
    }

    fn here(&self, event: EventId) -> Far {
        Far {
            land: self.homeland,
            event,
        }
    }

    // ---- who is listed -----------------------------------------------------

    /// A child is brought up with some of what its parents hold.
    pub(crate) fn raise_in_faith(&mut self, child: PersonId, born: EventId) {
        let why = self.here(born);
        let parents = [self.person(child).mother, self.person(child).father];
        let Some(gods) = &mut self.gods else { return };
        let parents = parents.into_iter().flatten();
        let parents: Vec<Beliefs> = parents
            .filter_map(|p| gods.faith.get(&p).copied())
            .collect();
        let share = |god: God, feeling: Feeling| {
            let held = parents.iter().map(|b| b[god as usize].of(feeling));
            held.sum::<i32>() / (parents.len().max(1) as i32) * HANDED_DOWN / 1000
        };
        let faith = God::ALL.map(|god| {
            let [trust, fear] = Feeling::ALL.map(|f| share(god, f));
            Faith::new(trust, fear, why)
        });
        gods.faith.insert(child, faith);
    }

    /// People come in from beyond the map, for the first time or again.
    pub(crate) fn greet_in_faith(&mut self, home: HouseholdId, came: EventId) {
        if self.gods.is_none() {
            return;
        }
        let why = self.here(came);
        let mut dice = self.dice(&format!("faith of {home}"));
        let members = self.household(home).members.clone();
        let Some(gods) = &mut self.gods else { return };
        for p in members {
            // Who is called back on the day they left has not been gone.
            let told = drawn(STRANGERS, why, &mut dice);
            gods.faith.entry(p).or_insert(told);
        }
    }

    /// Somebody no longer lives here because of `event`: they died, left, or took
    /// the road. Returns what they held.
    pub(crate) fn part_with(&mut self, person: PersonId, event: EventId) -> Option<Beliefs> {
        let gods = self.gods.as_mut()?;
        let held = gods.faith.remove(&person)?;
        for god in God::ALL {
            if held[god as usize].believes() {
                gods.of_mut(god).last_loss = event;
            }
        }
        for shrine in &mut gods.shrines {
            if held[shrine.god as usize].of(shrine.built_of) >= BELIEVES {
                shrine.parted = Some(event);
            }
        }
        Some(held)
    }

    /// Once a day: note in whom somebody believes. True for a god in whom nobody
    /// here has believed for [`FORGOTTEN_AFTER`] and who has not lost yet.
    pub(crate) fn watch_believers(&mut self) -> [bool; 2] {
        let now = self.tick;
        let Some(gods) = &mut self.gods else {
            return [false; 2];
        };
        God::ALL.map(|god| {
            let believed = gods.believers(god) > 0;
            let standing = gods.of_mut(god);
            if believed {
                standing.last_believed = now;
            }
            standing.is_forgotten(now)
        })
    }

    /// Nobody believes in this god any more, here or in any other land.
    pub(crate) fn forget_god(&mut self, god: God) {
        let Some(gods) = &self.gods else { return };
        let cause = gods.of(god).last_loss;
        let event = self.emit(EventKind::GodForgotten { god }, &[cause]);
        if let Some(gods) = &mut self.gods {
            gods.of_mut(god).lost = Some(event);
        }
    }
}

impl Standing {
    /// Let it have so much to spend here, at the cost of the other villages it knows.
    pub(crate) fn hand(&mut self, favour: i64) {
        let more = favour - self.held();
        if more > 0 {
            self.favour.transfer(Favour::Elsewhere, Favour::Held, more);
        } else if more < 0 {
            self.favour.transfer(Favour::Held, Favour::Elsewhere, -more);
        }
    }

    pub(crate) fn is_forgotten(&self, now: Tick) -> bool {
        self.lost.is_none() && now - self.last_believed >= FORGOTTEN_AFTER
    }
}

/// What the systems change of the gods, each with the event that says so. All of it
/// does nothing in a world without them.
impl World {
    /// Log an event that brings or costs favour and move as much. The only way to
    /// change an account. Panics if the kind says nothing of favour, or if it takes
    /// more than there is: ask [`Gods::can_afford`] first.
    pub(crate) fn emit_favour(
        &mut self,
        kind: EventKind,
        causes: &[EventId],
        people: &[PersonId],
        household: Option<HouseholdId>,
    ) -> Option<EventId> {
        let gods = self.gods.as_mut()?;
        let (god, amount) = kind.favour().expect("an event of favour");
        let book = &mut gods.of_mut(god).favour;
        let account = match kind {
            EventKind::Prayed { .. } => Favour::Prayer,
            EventKind::Thanked { .. } => Favour::Thanks,
            EventKind::OfferingMade { .. } => Favour::Offering,
            _ => Favour::Powers,
        };
        if amount < 0 {
            let paid = book.transfer(Favour::Held, account, -amount);
            assert_eq!(paid, -amount, "{god} paid with favour it does not have");
        } else {
            book.transfer(account, Favour::Held, amount);
        }
        let (tick, log) = (self.tick, &mut self.events);
        Some(log.push(tick, kind, causes, people, household, false))
    }

    /// A household gives `grams` of its own food to a god, who gets `favour` for it, or
    /// what it has and as much less. `None` if that comes to nothing.
    pub(crate) fn offer_food(
        &mut self,
        home: HouseholdId,
        god: God,
        grams: i64,
        favour: i64,
        causes: &[EventId],
    ) -> Option<EventId> {
        self.gods.as_ref()?;
        let pantry = Food::Pantry(home);
        let wanted = grams.max(1);
        let grams = wanted.min(self.food.balance(pantry));
        let favour = favour * grams / wanted;
        if favour <= 0 {
            return None;
        }
        self.food.transfer(pantry, Food::Offered, grams);
        let members = self.household(home).members.clone();
        let kind = EventKind::OfferingMade { god, grams, favour };
        self.emit_favour(kind, causes, &members, Some(home))
    }

    /// A person, or with nobody named the whole village, holds that a god is behind
    /// `what`. Whether it is so is written down for the player, and nobody in the
    /// sim may ask. Changes no faith: `sway_all` with this event as the reason does.
    pub(crate) fn credit(
        &mut self,
        what: EventId,
        god: God,
        verdict: Verdict,
        by: &[PersonId],
    ) -> Option<EventId> {
        self.gods.as_ref()?;
        let right = did(&self.events, what, god);
        let kind = EventKind::Credited {
            what,
            god,
            verdict,
            right,
        };
        let (tick, log) = (self.tick, &mut self.events);
        Some(log.push(tick, kind, &[what], by, None, false))
    }

    /// Change what residents hold of the gods. Those who begin or cease to believe
    /// with all of it are told of together, one event for each god and turn, which
    /// cites what moved them. Too few to matter to the village are not told of,
    /// except the last to cease; what moved them is still kept with what they hold.
    pub(crate) fn sway_all(&mut self, changes: &[Change]) -> Vec<EventId> {
        let mut before: BTreeMap<(PersonId, God), Faith> = BTreeMap::new();
        let homeland = self.homeland;
        for change in changes {
            let why = change.why.map(|e| self.here(e));
            let Some(held) = self
                .gods
                .as_mut()
                .and_then(|g| g.faith.get_mut(&change.person))
            else {
                continue;
            };
            let faith = &mut held[change.god as usize];
            let was = *faith;
            // What fades on the day of a loss does not outweigh that loss yet.
            let today = |loss: &Far| {
                let event = self.events.get(loss.event);
                loss.land == homeland && event.is_some_and(|e| e.tick == self.tick)
            };
            let fresh = was.lost(change.feeling).filter(today);
            if why.is_none() && change.by < 0 && fresh.is_some() {
                faith.change(change.feeling, change.by, fresh);
                faith.outweighs = was.outweighs;
            } else {
                faith.change(change.feeling, change.by, why);
            }
            if *faith == was {
                continue;
            }
            before.entry((change.person, change.god)).or_insert(was);
        }
        // To belief out of this feeling, or away from it: who, and because of what.
        type Turned = (Vec<PersonId>, Vec<EventId>);
        let mut turned: BTreeMap<(God, Option<Feeling>), Turned> = BTreeMap::new();
        for ((person, god), was) in before {
            let believed = was.believes();
            let faith = self.gods.as_ref().and_then(|g| g.faith(person, god));
            let Some(faith) = faith.filter(|f| f.believes() != believed) else {
                continue;
            };
            let turn = (!believed).then(|| faith.strongest());
            // What they believed out of is what they have less of now: that is due to
            // what last lowered it, or else it faded since what last raised it.
            let of = if believed { was } else { *faith }.strongest();
            let lost = faith.lost(of).filter(|_| believed);
            let why = lost.unwrap_or(faith.why(of));
            let why = if why.land == homeland {
                why.event
            } else {
                self.person(person).origin
            };
            let (people, causes) = turned.entry((god, turn)).or_default();
            people.push(person);
            note_cause(causes, why);
        }
        let mut told = Vec::new();
        for ((god, turn), (people, causes)) in turned {
            let few = people.len() * NEWS_PART < self.residents.len();
            let was_last =
                turn.is_none() && self.gods.as_ref().is_some_and(|g| g.believers(god) == 0);
            if few && !was_last {
                continue;
            }
            let kind = match turn {
                Some(feeling) => EventKind::CameToBelieve { god, feeling },
                None => EventKind::LostFaith { god },
            };
            let event = match people[..] {
                [person] => self.emit_person(kind, &causes, person),
                _ => {
                    let (tick, log) = (self.tick, &mut self.events);
                    log.push(tick, kind, &causes, &people, None, false)
                }
            };
            if turn.is_none()
                && let Some(gods) = &mut self.gods
            {
                gods.of_mut(god).last_loss = event;
            }
            told.push(event);
        }
        told
    }

    /// The same for one resident and one reason.
    // For `shrines`, which moves the faith of few at a time.
    #[allow(dead_code)]
    pub(crate) fn sway(
        &mut self,
        person: PersonId,
        god: God,
        feeling: Feeling,
        by: i32,
        why: EventId,
    ) -> Option<EventId> {
        let why = Some(why);
        let change = Change {
            person,
            god,
            feeling,
            by,
            why,
        };
        self.sway_all(&[change]).first().copied()
    }

    /// Tell how the village as a whole holds with a god, if that has moved by
    /// [`TOLD_STEP`] since it was last told. `causes` are what moved it most.
    pub(crate) fn tell_of_faith(&mut self, god: God, causes: &[EventId]) -> Option<EventId> {
        let gods = self.gods.as_ref()?;
        let (trust, fear) = gods.mean(god);
        let told = gods.of(god).told;
        if (trust - told.0).abs().max((fear - told.1).abs()) < TOLD_STEP {
            return None;
        }
        let believers = gods.believers(god) as i32;
        let kind = EventKind::VillageFaithTurned {
            god,
            trust,
            fear,
            believers,
        };
        let event = self.emit(kind, causes);
        self.gods.as_mut()?.of_mut(god).told = (trust, fear, event);
        Some(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::act;
    use crate::customs::Tradition;
    use crate::homeland::Homeland;
    use crate::sim::Sim;

    const FOUNDING: EventId = EventId(0);

    fn world() -> World {
        let sim = Sim::found_among(Homeland::Valley, 1, Tradition::Living, WithGods::On);
        sim.into_world()
    }

    fn gods(world: &World) -> &Gods {
        world.gods.as_ref().expect("gods")
    }

    #[test]
    fn the_rival_pays_the_same_and_has_its_reasons() {
        let mut w = world();
        let gift = Command::GiftGrain { tons: 5 };
        let deed = act(&mut w, God::Rival, gift, &[FOUNDING]);
        let event = w.events.get(deed).expect("logged");
        assert_eq!(event.kind, EventKind::RivalDeed(gift));
        assert_eq!(event.causes, [FOUNDING]);
        assert_eq!(w.food.volume(Food::Gift), 5_000_000);
        assert_eq!(gods(&w).of(God::Rival).held(), FIRST_FAVOUR - price(&gift));
        assert_eq!(gods(&w).of(God::Rival).last_deed, Some((0, deed)));
        assert_eq!(gods(&w).of(God::You).held(), FIRST_FAVOUR);
        // It is no order of the player, and a chain of causes ends with it.
        assert!(w.commands.is_empty());
        assert_eq!(w.events.chain_to_outside_force(deed), Some(vec![deed]));
        assert!(did(&w.events, deed, God::Rival) && !did(&w.events, deed, God::You));
        // Beyond its means it is refused like anybody.
        let fever = Command::Fever { severity: 3 };
        let refused = act(&mut w, God::Rival, fever, &[deed]);
        let refused = &w.events.get(refused).expect("logged").kind;
        assert!(matches!(refused, EventKind::PowerRefused { .. }));
        assert!(w.powers.fevers.is_empty());
        assert_eq!(w.audit(), Vec::<String>::new());
    }

    #[test]
    fn what_people_give_brings_favour_and_costs_them_food() {
        let mut w = world();
        let home = w.households[0].id;
        let before = w.food.balance(Food::Pantry(home));
        let given = w.offer_food(home, God::You, 3_500, 6, &[FOUNDING]);
        let given = w.events.get(given.expect("given")).expect("logged");
        assert_eq!(given.kind.favour(), Some((God::You, 6)));
        assert_eq!(w.food.balance(Food::Pantry(home)), before - 3_500);
        assert_eq!(w.food.volume(Food::Offered), 3_500);
        // What one person eats in a day counts too.
        let day = w.offer_food(home, God::You, 900, 3, &[FOUNDING]);
        let day = w.events.get(day.expect("given")).expect("logged");
        assert_eq!(day.kind.favour(), Some((God::You, 3)));
        assert_eq!(w.offer_food(home, God::You, 900, 0, &[FOUNDING]), None);
        // Who has not so much gives what is there, and gets as much less for it.
        let left = w.food.balance(Food::Pantry(home));
        let half = w.offer_food(home, God::Rival, 2 * left, 8, &[FOUNDING]);
        let half = w.events.get(half.expect("given")).expect("logged");
        assert_eq!(half.kind.favour(), Some((God::Rival, 4)));
        let (god, heads, favour) = (God::Rival, 9, 9);
        for kind in [
            EventKind::Prayed { god, heads, favour },
            EventKind::Thanked { god, heads, favour },
        ] {
            assert!(w.emit_favour(kind, &[FOUNDING], &[], None).is_some());
        }
        assert_eq!(gods(&w).of(God::You).held(), FIRST_FAVOUR + 9);
        assert_eq!(gods(&w).of(God::Rival).held(), FIRST_FAVOUR + 22);
        assert_eq!(w.audit(), Vec::<String>::new());
    }

    #[test]
    fn faith_changes_for_a_reason_and_belief_is_told() {
        let mut w = world();
        let p = w.residents[0];
        let (god, trust) = (God::Rival, Feeling::Trust);
        w.sway(p, god, trust, -MAX, FOUNDING);
        w.sway(p, god, Feeling::Fear, -MAX, FOUNDING);
        let deed = act(&mut w, god, Command::Rain { mm: 9 }, &[FOUNDING]);
        let thanks = w.credit(deed, god, Verdict::Thanks, &[p]).expect("gods");
        let told = &w.events.get(thanks).expect("logged").kind;
        assert!(matches!(told, EventKind::Credited { right: true, .. }));
        let wrong = w.credit(FOUNDING, god, Verdict::Blame, &[]).expect("gods");
        let told = &w.events.get(wrong).expect("logged").kind;
        assert!(matches!(told, EventKind::Credited { right: false, .. }));

        // One of so many is no news, but what moved them is kept.
        assert_eq!(w.sway(p, god, trust, BELIEVES, thanks), None);
        let faith = *gods(&w).faith(p, god).expect("a resident");
        assert!(faith.believes());
        assert_eq!((faith.trust, faith.trust_why), (BELIEVES, w.here(thanks)));
        assert_eq!(faith.fear_why, w.here(FOUNDING));

        let kind = |w: &World, e: EventId| w.events.get(e).expect("logged").kind.clone();
        let all = |w: &World, by: i32, why: EventId| -> Vec<Change> {
            let others = w.residents.iter().filter(|r| **r != p);
            let of = |r: &PersonId| Change {
                person: *r,
                god,
                feeling: trust,
                by,
                why: Some(why),
            };
            others.map(of).collect()
        };
        for feeling in Feeling::ALL {
            for person in w.residents.clone().into_iter().filter(|r| *r != p) {
                w.sway(person, god, feeling, -MAX, FOUNDING);
            }
        }
        assert!(w.sway_all(&all(&w, BELIEVES - 1, thanks)).is_empty());
        let came = w.sway_all(&all(&w, 1, thanks));
        let feeling = trust;
        assert_eq!(kind(&w, came[0]), EventKind::CameToBelieve { god, feeling });
        assert_eq!(w.events.get(came[0]).expect("logged").causes, [thanks]);
        let lost = w.sway_all(&all(&w, -1, wrong));
        assert_eq!(kind(&w, lost[0]), EventKind::LostFaith { god });
        assert_eq!(gods(&w).of(god).last_loss, lost[0]);
        // The last to turn away is always told of.
        let last = w.sway(p, god, trust, -1, wrong).expect("the last");
        assert_eq!(kind(&w, last), EventKind::LostFaith { god });
        assert_eq!(gods(&w).of(god).last_loss, last);
        assert_eq!(w.sway(p, god, trust, 0, wrong), None);
    }

    #[test]
    fn who_turns_away_cites_what_they_have_less_of() {
        let mut w = world();
        let (god, all) = (God::You, w.residents.clone());
        let deed = act(&mut w, god, Command::Rain { mm: 9 }, &[FOUNDING]);
        let thanks = w.credit(deed, god, Verdict::Thanks, &[]).expect("gods");
        let blame = w.credit(deed, god, Verdict::Blame, &[]).expect("gods");
        let sway = |w: &mut World, feeling, by, why| {
            let change = |person: &PersonId| Change {
                person: *person,
                god,
                feeling,
                by,
                why,
            };
            let changes: Vec<_> = all.iter().map(change).collect();
            w.sway_all(&changes)
        };
        for (feeling, to) in [(Feeling::Trust, 0), (Feeling::Fear, 0)] {
            sway(&mut w, feeling, -MAX, Some(FOUNDING));
            sway(&mut w, feeling, to, Some(FOUNDING));
        }
        // They fear it a little for one thing and trust it for another.
        sway(&mut w, Feeling::Fear, BELIEVES - 1, Some(blame));
        sway(&mut w, Feeling::Trust, BELIEVES, Some(thanks));
        w.tick += 3 * YEAR;
        let faded = sway(&mut w, Feeling::Trust, -9, None);
        let lost = w.events.get(faded[0]).expect("logged").clone();
        assert_eq!(lost.kind, EventKind::LostFaith { god });
        assert_eq!(lost.causes, [thanks], "not what they fear it for");
        let told = crate::narrate::describe(&w, &lost);
        assert!(told.contains("had seen nothing since year 1"), "{told}");

        sway(&mut w, Feeling::Trust, 9, Some(thanks));
        let today = w.credit(deed, god, Verdict::Blame, &[]).expect("gods");
        let shaken = sway(&mut w, Feeling::Trust, -9, Some(today));
        let lost = w.events.get(shaken[0]).expect("logged").clone();
        assert_eq!(lost.causes, [today]);
        let told = crate::narrate::describe(&w, &lost);
        assert!(!told.contains("nothing"), "{told}");
    }

    #[test]
    fn a_god_has_a_hand_in_all_that_its_deeds_led_to_for_a_year() {
        let mut w = world();
        let gift = Command::GiftGrain { tons: 1 };
        let rain = w.emit(EventKind::GranaryEmpty, &[FOUNDING]);
        let first = act(&mut w, God::You, gift, &[]);
        let answer = act(&mut w, God::Rival, gift, &[first]);
        // The second cause of a cause.
        let step = w.emit(EventKind::GranaryEmpty, &[rain, first]);
        let what = w.emit(EventKind::GranaryEmpty, &[rain, step]);
        assert!(did(&w.events, what, God::You) && !did(&w.events, what, God::Rival));
        // Who answers a deed did it all the same.
        assert!(did(&w.events, answer, God::Rival) && !did(&w.events, answer, God::You));
        let dry = act(&mut w, God::Rival, Command::Drought { years: 1 }, &[first]);
        w.tick += HAND_FELT + 1;
        let late = w.emit(EventKind::GranaryEmpty, &[step, first, dry]);
        assert!(!did(&w.events, late, God::You), "that was long ago");
        assert!(did(&w.events, late, God::Rival), "the drought went on");
    }

    #[test]
    fn a_forgotten_god_can_do_nothing() {
        for god in God::ALL {
            let mut w = world();
            w.forget_god(god);
            let held = gods(&w).of(god).held();
            let refused = act(&mut w, god, Command::Rain { mm: 1 }, &[FOUNDING]);
            let refused = w.events.get(refused).expect("logged");
            assert!(matches!(refused.kind, EventKind::PowerRefused { .. }));
            assert_eq!(gods(&w).of(god).held(), held);
            assert_eq!(gods(&w).of(god).last_deed, None);
        }
    }

    #[test]
    fn the_mood_of_a_village_is_told_only_when_it_has_moved() {
        let mut w = world();
        let (god, everybody) = (God::You, w.residents.clone());
        assert_eq!(w.tell_of_faith(god, &[FOUNDING]), None);
        for p in everybody {
            w.sway(p, god, Feeling::Fear, TOLD_STEP, FOUNDING);
        }
        assert!(w.tell_of_faith(god, &[FOUNDING]).is_some());
        assert_eq!(w.tell_of_faith(god, &[FOUNDING]), None);
    }

    #[test]
    fn prices_go_by_what_is_given() {
        let gift = |tons| price(&Command::GiftGrain { tons });
        assert_eq!((gift(0), gift(5)), (0, 40));
        assert_eq!(gift(u32::MAX), gift(crate::commands::MAX_GIFT_TONS));
        let silver = |pounds| price(&Command::GiftMoney { pounds });
        assert_eq!((silver(1), silver(5), silver(6)), (1, 1, 2));
    }

    #[test]
    fn a_belief_that_cites_what_never_happened_is_refused() {
        let mut w = world();
        assert!(gods(&w).is_possible(&w));
        let never = Far {
            land: w.homeland,
            event: EventId(w.events.len() as u32),
        };
        let person = w.residents[0];
        for forge in [
            |f: &mut Faith, why| (f.lost[0], f.outweighs[0]) = (why, 1),
            |f: &mut Faith, why| f.ended[1] = why,
        ] {
            let held = &mut w.gods.as_mut().expect("gods").faith;
            let faith = &mut held.get_mut(&person).expect("a resident")[0];
            let before = *faith;
            forge(faith, Some(never));
            assert!(!gods(&w).is_possible(&w));
            let held = &mut w.gods.as_mut().expect("gods").faith;
            held.get_mut(&person).expect("a resident")[0] = before;
        }
        // Nor can a loss outweigh anything that nothing took.
        let held = &mut w.gods.as_mut().expect("gods").faith;
        held.get_mut(&person).expect("a resident")[0].outweighs[0] = 1;
        assert!(!gods(&w).is_possible(&w));
    }

    #[test]
    fn a_small_old_loss_is_not_blamed_for_years_of_fading() {
        let at = |n: u32| Far {
            land: Homeland::Valley,
            event: EventId(n),
        };
        let trust = Feeling::Trust;
        let mut faith = Faith::new(800, 0, at(0));
        faith.change(trust, -30, Some(at(1)));
        faith.change(trust, -20, None);
        assert_eq!(faith.lost(trust), Some(at(1)));
        faith.change(trust, -20, None);
        assert_eq!(faith.lost(trust), None);
        // What fades below belief leaves no reason, what is taken does.
        faith.change(trust, -500, None);
        assert_eq!((faith.believes(), faith.ended(trust)), (false, None));
        let mut faith = Faith::new(800, 0, at(0));
        faith.change(trust, -450, Some(at(2)));
        faith.change(trust, -60, None);
        assert_eq!((faith.believes(), faith.ended(trust)), (false, Some(at(2))));
    }
}
