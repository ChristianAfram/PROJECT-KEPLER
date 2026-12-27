//! What a far village believes of the two gods, what it gives them for it, and what
//! they do to it.
//!
//! The rules and numbers of `systems::faith`, `systems::shrines` and
//! `systems::rival`, reckoned for the village as a whole. Of what people hold of a
//! god only the mean and the spread are kept, for trust and for fear. That says how
//! many believe, and every rule of the full world moves people by a share of the way
//! towards wholly or not at all, which moves a mean and a spread exactly.
//!
//! `approximate`: what one person holds has the shape of a bell over the village, and
//! what they hold of one god says nothing of what they hold of the other. Children
//! begin with some of what any two of the others hold. What only one house lived
//! through moves the village a little and is not told. The rival does at most one deed a month, at its end, and so does
//! the player; if people prayed in that month it is an answer. Nobody holds feasts.
//!
//! Each village has some favour of each god at hand, see [`OfGod::hand`]. Who counts
//! more than one village shares it out anew every month, see [`crate::settlements`].

use serde::{Deserialize, Serialize};

use super::log::Told;
use super::numbers::{faith as f, fire, seen as s, worship as w};
use super::numbers::{migration as m, rival as r, shrines as sh};
use super::sky::HERE;
use super::wards::Of;
use super::{Counts, Home};
use crate::clock::{DAY, MONTH, Tick, YEAR};
use crate::commands::{Command, HeldWeather, Mark, PENCE_PER_POUND};
use crate::customs::Lesson;
use crate::dice::Dice;
use crate::gods::{
    BELIEVES, FORGOTTEN_AFTER, Feeling, God, Gods, HAND_FELT, Shrine, Verdict, lasts, price,
};
use crate::homeland::Drinks;
use crate::ids::{EventId, PersonId};
use crate::people::MAX;
use crate::systems::rival::{Character, kind_of};
use crate::works::{Burnt, Idea, SOUND, Stage, WHOLE, WorkKind};
use crate::world::{BASE_PRICE, FieldStage, Regime, RiverBand, SoilBand, StoreBand, World};

/// Means and spreads are kept in this part of a thousandth.
const PART: f64 = 64.0;
const WHOLLY: f64 = MAX as f64;
/// `gods::HANDED_DOWN`: how much children begin with of what their parents hold.
const HANDED_DOWN: f64 = 0.7;
/// Trust and fear from beyond the map: `gods::STRANGERS`, drawn evenly from nothing on.
const STRANGERS: f64 = 200.0;
/// How far into a month people pray to each god: `worship::day_of`.
const PRAYER_DAYS: [Tick; 2] = [3 * DAY, 3 * DAY + MONTH / 2];
/// Months from one prayer to the next while something is wrong, and else:
/// `worship::PLEAS_APART`, `PRAYERS_APART`.
const PLEAS_APART: i64 = 3;
const PRAYERS_APART: i64 = 6;
/// How fresh a prayer is, permille, when a deed at the end of the month answers it:
/// as it is to who answers on the next day.
const ANSWERED: i32 = 916;
/// `rival::STILL_PRAYED_TO`, `BETWEEN_RELIEFS`, `BETWEEN_HARSH_YEARS`, months.
const STILL_PRAYED_TO: u8 = 7;
const BETWEEN_RELIEFS: u8 = 6;
const BETWEEN_HARSH_YEARS: u8 = 120;
/// `rival::IN_MEMORY`, and `faith::SILENT`, months.
const IN_MEMORY: u8 = 60;
const SILENT: u8 = 12;
/// Days a month on which the rival may think of a deed, and on which it may answer.
const DAYS_TO_ACT: i32 = 28;
const DAYS_TO_ANSWER: i32 = 6;
/// And of a month in which people prayed to the player: `rival::THINK_OF_OTHER`.
const DAYS_TO_PLEASE: i32 = 16;
/// Days from the prayer to the player to that to the rival.
const DAYS_BETWEEN: i32 = 14;
/// By how many spreads a house that a god strikes holds more with the other god than
/// most do. The player picks the one that does so most, the rival any that does.
/// Measured in the full world: 1.1 to 1.3, and 0.3 to 0.6.
const PICKS: [f64; 2] = [1.2, 0.45];
/// So many of its last deeds count when it chooses the next, as long as it did
/// anything within so many months.
const AGAIN: usize = r::REPEATS;
/// It has lost. Fewer are months in which nobody believed in it.
const LOST: u8 = u8::MAX;
/// Months of life before anybody has an opinion of gods: `faith::TALKS_AT`.
const TALKS_AT: i32 = 4 * 12;
/// How many a misfortune in a house touches: those who live there, and kin elsewhere.
const HOUSE: f64 = 6.0;
/// Fewer people than half a person are nobody.
const SOMEBODY: f64 = 0.5;
/// With a spread below this the rounding of the mean could move somebody.
const FINE: f64 = 8.0;

/// How much the people of a village trust a god, or how much they fear it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mood {
    mean: u16,
    spread: u16,
    /// What last raised and what last lowered it, if the counting saw it.
    pub raised: EventId,
    pub lowered: EventId,
}

impl Mood {
    fn new(mean: f64, spread: f64, why: EventId) -> Self {
        let mut mood = Self {
            mean: 0,
            spread: 0,
            raised: why,
            lowered: why,
        };
        mood.set(mean, spread);
        mood
    }

    fn set(&mut self, mean: f64, spread: f64) {
        let kept = |x: f64| (x.clamp(0.0, WHOLLY) * PART).round() as u16;
        (self.mean, self.spread) = (kept(mean), kept(spread));
    }

    /// Permille.
    pub fn mean(&self) -> f64 {
        f64::from(self.mean) / PART
    }

    pub fn spread(&self) -> f64 {
        f64::from(self.spread) / PART
    }

    /// Share of the village that holds at least so much.
    pub fn at_least(&self, much: i32) -> f64 {
        let above = self.mean() - f64::from(much);
        if self.spread == 0 {
            return if above >= 0.0 { 1.0 } else { 0.0 };
        }
        below(above / self.spread())
    }

    /// `share` of the people go this part of the way to holding it wholly.
    fn rise(&mut self, share: f64, by: f64, why: Option<EventId>) {
        self.go(share, WHOLLY, by);
        self.raised = why.unwrap_or(self.raised);
    }

    /// And to not at all.
    fn fall(&mut self, share: f64, by: f64, why: Option<EventId>) {
        self.go(share, 0.0, by);
        self.lowered = why.unwrap_or(self.lowered);
    }

    fn go(&mut self, share: f64, to: f64, by: f64) {
        let (mean, spread) = (self.mean(), self.spread());
        let moved = mean + (to - mean) * by;
        self.mix(share, moved, spread * (1.0 - by));
    }

    /// `share` of the people are now such as hold so much.
    fn mix(&mut self, share: f64, mean: f64, spread: f64) {
        let (own, was) = (self.mean(), self.spread());
        let apart = share * (1.0 - share) * (mean - own).powi(2);
        let squares = share * spread.powi(2) + (1.0 - share) * was.powi(2) + apart;
        self.set(own + (mean - own) * share, squares.sqrt());
    }

    /// As many of these as hold it now go on holding it when they are counted, and
    /// drawn, and counted again.
    fn of(held: &[i32], why: EventId) -> Self {
        let n = held.len().max(1) as f64;
        let mean = held.iter().map(|h| f64::from(*h)).sum::<f64>() / n;
        let squares = held.iter().map(|h| (f64::from(*h) - mean).powi(2));
        let spread = (squares.sum::<f64>() / n).sqrt();
        let believing = held.iter().filter(|h| **h >= BELIEVES).count() as f64;
        let line = f64::from(BELIEVES);
        // So far above the line, in spreads, is the mean of a bell of which as many are.
        let least = SOMEBODY / 2.0 / n;
        let off = quantile((believing / n).clamp(least, 1.0 - least));
        let all_or_none = believing == 0.0 || believing == n;
        let fits = (mean - line) / off;
        let fitted = if all_or_none && fits > spread {
            Self::new(mean, spread, why)
        } else if fits.is_finite() && fits >= spread / 2.0 && (all_or_none || fits <= spread * 2.0)
        {
            Self::new(mean, fits, why)
        } else {
            let spread = spread.max(FINE);
            Self::new(line + off * spread, spread, why)
        };
        debug_assert_eq!((fitted.at_least(BELIEVES) * n).round(), believing);
        fitted
    }

    /// What each of so many hold, least first.
    pub(super) fn drawn(&self, heads: usize) -> Vec<i32> {
        let n = heads as f64;
        let believing = (self.at_least(BELIEVES) * n).round() as usize;
        let one = |i: usize| {
            let held = self.mean() + self.spread() * quantile((i as f64 + 0.5) / n);
            let held = held.round().clamp(0.0, WHOLLY) as i32;
            if i + believing < heads {
                held.min(BELIEVES - 1)
            } else {
                held.max(BELIEVES)
            }
        };
        (0..heads).map(one).collect()
    }
}

/// Share of a bell below `x` spreads above its middle.
fn below(x: f64) -> f64 {
    // Abramowitz and Stegun 26.2.17, good to seven digits.
    let t = 1.0 / (1.0 + 0.231_641_9 * x.abs());
    let sum = [
        1.330_274_429,
        -1.821_255_978,
        1.781_477_937,
        -0.356_563_782,
        0.319_381_530,
    ];
    let sum = sum.iter().fold(0.0, |sum, c| (sum + c) * t);
    let tail = density(x) * sum;
    if x < 0.0 { tail } else { 1.0 - tail }
}

fn density(x: f64) -> f64 {
    (-x * x / 2.0).exp() / std::f64::consts::TAU.sqrt()
}

/// The inverse of [`below`].
fn quantile(share: f64) -> f64 {
    let (mut low, mut high) = (-6.0, 6.0);
    for _ in 0..50 {
        let middle = (low + high) / 2.0;
        if below(middle) < share {
            low = middle;
        } else {
            high = middle;
        }
    }
    (low + high) / 2.0
}

/// Mean and spread of the greater of two, which have nothing to do with each other.
fn greater((a, s): (f64, f64), (b, t): (f64, f64)) -> (f64, f64) {
    let apart = (s * s + t * t).sqrt().max(1.0);
    let x = (a - b) / apart;
    let (first, tail) = (below(x), apart * density(x));
    let mean = a * first + b * (1.0 - first) + tail;
    let squares = (a * a + s * s) * first + (b * b + t * t) * (1.0 - first) + (a + b) * tail;
    (mean, (squares - mean * mean).max(0.0).sqrt())
}

/// Favour that people gave in the year so far, and kilograms of food.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Gave {
    pub prayed: u16,
    pub thanked: u16,
    pub offered: u16,
    pub kg: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfGod {
    pub trust: Mood,
    pub fear: Mood,
    /// Favour that it can spend here.
    pub hand: i32,
    pub(super) gave: Gave,
    /// Kindnesses many thanked it for in each of the last four quarters of a year, four
    /// bits each, the present one lowest.
    kindnesses: u16,
    /// Whether many have thanked it since they last prayed to it.
    heard: bool,
    /// How often the village as one has thanked and blamed it, as far as that matters.
    thanked: u8,
    blamed: u8,
    /// Months since they last prayed to it, and since its last deed.
    prayed: u8,
    acted: u8,
    /// Months in which nobody believed in it, or [`LOST`].
    empty: u8,
}

impl OfGod {
    pub fn mood(&self, feeling: Feeling) -> &Mood {
        match feeling {
            Feeling::Trust => &self.trust,
            Feeling::Fear => &self.fear,
        }
    }

    /// Nobody has believed in it for a year, and nothing brings it back.
    pub fn is_lost(&self) -> bool {
        self.empty == LOST
    }

    /// Favour that people gave and the log does not tell of yet.
    pub(super) fn untold(&self) -> i64 {
        let gave = [self.gave.prayed, self.gave.thanked, self.gave.offered];
        gave.map(i64::from).iter().sum()
    }

    /// Whether people have prayed to it in the month that just ended.
    pub fn was_asked(&self) -> bool {
        self.prayed == 0
    }

    /// For how long nobody has believed in it. `None` if it has lost.
    pub(super) fn empty_months(&self) -> Option<u8> {
        (!self.is_lost()).then_some(self.empty)
    }

    /// Share of the village that believes in it, out of either feeling.
    pub fn believing(&self) -> f64 {
        let [trust, fear] = Feeling::ALL.map(|of| self.mood(of).at_least(BELIEVES));
        1.0 - (1.0 - trust) * (1.0 - fear)
    }

    /// How often many thanked it for something within a year.
    fn kindnesses(&self) -> i64 {
        (0..4)
            .map(|q| i64::from(self.kindnesses >> (4 * q) & 15))
            .sum()
    }

    fn thank(&mut self, quarters_ago: u16) {
        if self.kindnesses >> (4 * quarters_ago) & 15 < 15 {
            self.kindnesses += 1 << (4 * quarters_ago);
        }
    }

    /// Favour for a god that holds some already: `worship::welcome`.
    fn welcome(&self, favour: i64) -> i64 {
        favour * w::SATED / (w::SATED + i64::from(self.hand))
    }

    fn can_afford(&self, command: &Command) -> bool {
        !self.is_lost() && i64::from(self.hand) >= price(command)
    }
}

/// What things people tell apart when they ask who did it: `seen::alike`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Harvest,
    Ground,
    WinterCame,
    WinterEnded,
    StoreEmpty,
    StoreFilled,
    Lightning,
    Work,
    Settlers,
    Fever,
    Healing,
    Grain,
    Silver,
    OpenStores,
    Rain,
    Death,
}

const KINDS: usize = Kind::Death as usize + 1;

/// Which god the last few things of a kind were put down to, a bit for each, set for
/// the rival, and above them how many there were.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct KnownFor(u8);

impl KnownFor {
    fn add(&mut self, god: God) {
        let last = (self.0 << 1 | god as u8) & 0b1111;
        let many = (self.0 >> 4).saturating_add(1).min(f::KNOWN_BY as u8);
        self.0 = many << 4 | last;
    }

    /// Permille.
    fn permille(self) -> [i32; 2] {
        let many = self.0 >> 4;
        let rival = (self.0 & ((1 << many) - 1)).count_ones() as i32;
        let each = MAX / f::KNOWN_BY as i32;
        [(i32::from(many) - rival) * each, rival * each]
    }
}

/// Something that touched the village: `seen::Happening`.
#[derive(Clone, Copy, Debug)]
struct Happening {
    what: EventId,
    /// Whose doing it is, if it is one that is told as such.
    deed_of: Option<God>,
    kind: Kind,
    /// Whether it is the same for everybody and not only seen by all.
    for_all: bool,
    good: bool,
    hard: i32,
    odd: i32,
    /// Whether it picked out one house.
    aimed: bool,
    price: i64,
}

impl Happening {
    fn of_nature(what: EventId, kind: Kind, good: bool, hard: i32, odd: i32) -> Self {
        Self {
            what,
            deed_of: None,
            kind,
            for_all: true,
            good,
            hard,
            odd,
            aimed: false,
            price: 0,
        }
    }
}

/// What people hold who go from one village to another: as much, and as unlike each
/// other, as those who stay.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Creed {
    /// In the order of `God::ALL`: trust and fear, and whether it is forgotten.
    gods: [([Mood; 2], bool); 2],
}

impl Creed {
    /// What so many of them hold of a god, those who hold least first.
    pub(crate) fn drawn(&self, god: God, feeling: Feeling, heads: usize) -> Vec<i32> {
        self.gods[god as usize].0[feeling as usize].drawn(heads)
    }

    pub(crate) fn is_lost(&self, god: God) -> bool {
        self.gods[god as usize].1
    }
}

/// See the module.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Belief {
    /// In the order of `God::ALL`.
    pub gods: [OfGod; 2],
    /// By [`Kind`].
    known: [KnownFor; KINDS],
    /// Months for which a god still keeps the stores open.
    pub(super) open_stores: u8,
    /// Rain that a god sends tomorrow, millimetres.
    pub rain_mm: u16,
    /// Months since the rival last sent grain, and since it last sent a hard year.
    relieved: u8,
    harsh: u8,
    /// What the last prayer to it brought.
    brought: u16,
    /// The powers it used last, by `rival::kind_of` and one more, four bits each, the
    /// latest lowest. None is nothing.
    lately: u32,
    /// Whether this is not the only village the gods know: then whoever counts them all
    /// sees whether a god is forgotten.
    pub(crate) one_of_many: bool,
    /// House misfortunes of this month that somebody asks about: heads, times how hard
    /// it hit.
    mourned: u16,
    /// As in the full world. Their events are those of the counts.
    shrines: Vec<Shrine>,
}

impl Belief {
    /// Every entry of the log that it cites.
    pub(super) fn reasons(&self) -> impl Iterator<Item = EventId> {
        let moods = self.gods.iter().flat_map(|g| [g.trust, g.fear]);
        let shrines = self.shrines.iter();
        moods
            .flat_map(|m| [m.raised, m.lowered])
            .chain(shrines.flat_map(|s| {
                [Some(s.begun_by), Some(s.event), s.parted]
                    .into_iter()
                    .flatten()
            }))
    }

    pub fn of(&self, god: God) -> &OfGod {
        &self.gods[god as usize]
    }

    fn of_mut(&mut self, god: God) -> &mut OfGod {
        &mut self.gods[god as usize]
    }

    /// The god whom the village trusts or fears most.
    fn foremost(&self) -> God {
        let held = |god: God| {
            let most = Feeling::ALL.map(|of| self.of(god).mood(of).mean() as i32);
            most[0].max(most[1])
        };
        // As in the full model the rival is it if both are held alike.
        let [you, rival] = God::ALL;
        if held(you) > held(rival) { you } else { rival }
    }

    pub fn shrines(&self) -> &[Shrine] {
        &self.shrines
    }

    /// Other villages lend it favour, or it lends them some.
    pub(crate) fn hand(&mut self, god: God, favour: i64) {
        self.of_mut(god).hand = i32::try_from(favour).unwrap_or(i32::MAX);
    }

    fn building(&mut self) -> Option<&mut Shrine> {
        self.shrines.iter_mut().find(|s| s.stage == Stage::Building)
    }

    pub(super) fn builds(&self) -> bool {
        self.shrines().iter().any(|s| s.stage == Stage::Building)
    }

    /// What is left of a day's work at the building sites.
    pub(super) fn build(&mut self, labour: i64) {
        if let Some(shrine) = self.building() {
            shrine.done += labour;
        }
    }

    /// Another month begins.
    pub(super) fn next_month(&mut self, month: Tick) {
        for god in &mut self.gods {
            for months in [&mut god.prayed, &mut god.acted] {
                *months = months.saturating_add(1);
            }
            if month % 3 == 0 {
                god.kindnesses <<= 4;
            }
        }
        for months in [&mut self.relieved, &mut self.harsh] {
            *months = months.saturating_add(1);
        }
    }

    pub(super) fn counted(world: &World, gods: &Gods, origin: EventId) -> Self {
        let ago = |tick: Tick| ((world.tick - tick) / MONTH).clamp(0, 254) as u8;
        let of_god = |god: God| {
            let held = |of: Feeling| -> Vec<i32> {
                let all = gods.faith.values();
                all.map(|b| b[god as usize].of(of)).collect()
            };
            let mood = |of: Feeling| Mood::of(&held(of), origin);
            let standing = gods.of(god);
            let hand = i32::try_from(standing.held()).unwrap_or(i32::MAX);
            let empty = if standing.lost.is_some() {
                LOST
            } else {
                ago(standing.last_believed)
            };
            OfGod {
                trust: mood(Feeling::Trust),
                fear: mood(Feeling::Fear),
                hand,
                gave: Gave::default(),
                kindnesses: 0,
                heard: false,
                thanked: 0,
                blamed: 0,
                prayed: u8::MAX,
                acted: standing.last_deed.map_or(u8::MAX, |(tick, _)| ago(tick)),
                empty,
            }
        };
        let mut belief = Self {
            gods: God::ALL.map(of_god),
            known: [KnownFor::default(); KINDS],
            open_stores: 0,
            relieved: u8::MAX,
            harsh: u8::MAX,
            brought: 0,
            lately: 0,
            rain_mm: 0,
            one_of_many: gods.one_of_many,
            mourned: 0,
            shrines: gods.shrines.clone(),
        };
        for shrine in &mut belief.shrines {
            (shrine.begun_by, shrine.event, shrine.parted) = (origin, origin, None);
        }
        let open = world.powers.open_stores.last();
        let left = open.map_or(0, |o| (o.until - world.tick).max(0) / MONTH);
        belief.open_stores = left as u8;
        belief.recall(world);
        belief
    }

    /// What the log still says of who did what.
    fn recall(&mut self, world: &World) {
        use crate::events::EventKind as E;
        let kind_of_event = |what: EventId| match &world.events.get(what)?.kind {
            E::HarvestDone { .. } => Some(Kind::Harvest),
            E::SoilTurned { .. } => Some(Kind::Ground),
            E::WinterCame { .. } => Some(Kind::WinterCame),
            E::WinterEnded { .. } => Some(Kind::WinterEnded),
            E::GranaryEmpty => Some(Kind::StoreEmpty),
            E::GranaryRecovered { .. } => Some(Kind::StoreFilled),
            E::LightningStruck { .. } => Some(Kind::Lightning),
            E::WorkFinished { .. } => Some(Kind::Work),
            E::SettlersCame { .. } => Some(Kind::Settlers),
            E::FellIll => Some(Kind::Fever),
            E::Healed => Some(Kind::Healing),
            E::Died { .. } => Some(Kind::Death),
            kind => kind.deed().and_then(|(_, command)| kind_of_deed(command)),
        };
        let few = world.residents.len() * f::HOLD_OUT / 100;
        for event in world.events.iter() {
            let ago = world.tick - event.tick;
            let months = (ago / MONTH).min(254) as u8;
            match event.kind {
                E::Credited {
                    what, god, verdict, ..
                } => {
                    if let Some(kind) = kind_of_event(what) {
                        self.known[kind as usize].add(god);
                    }
                    let (all, many) = (event.people.is_empty(), event.people.len() >= few);
                    let of_god = self.of_mut(god);
                    let count = match verdict {
                        Verdict::Thanks => &mut of_god.thanked,
                        Verdict::Blame => &mut of_god.blamed,
                    };
                    *count = count.saturating_add(u8::from(all));
                    if verdict == Verdict::Thanks && (all || many) && ago < YEAR {
                        of_god.thank((ago / (YEAR / 4)) as u16);
                    }
                }
                E::Counted(Told::Credited {
                    god,
                    verdict: Verdict::Thanks,
                    ..
                }) if ago < YEAR => {
                    self.of_mut(god).thank((ago / (YEAR / 4)) as u16);
                }
                E::Prayed { god, .. } => self.of_mut(god).prayed = months,
                E::RivalDeed(command)
                | E::Counted(Told::Deed {
                    god: God::Rival,
                    command,
                }) => {
                    if ago < Tick::from(IN_MEMORY) * MONTH {
                        self.remember(command);
                    }
                    match command {
                        Command::GiftGrain { .. } => self.relieved = months,
                        c if is_harsh(c) => self.harsh = months,
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn remember(&mut self, deed: Command) {
        let all = self.lately << 4 | (kind_of(deed) as u32 + 1);
        self.lately = all & ((1 << (4 * AGAIN)) - 1);
    }

    /// How many of the rival's last deeds were of the same kind.
    fn seen_lately(&self, deed: Command) -> u64 {
        if self.of(God::Rival).acted >= IN_MEMORY {
            return 0;
        }
        let kind = kind_of(deed) as u32 + 1;
        let same = |n: &usize| self.lately >> (4 * n) & 15 == kind;
        (0..AGAIN).filter(same).count() as u64
    }

    /// Share of the village that would name this god when something comes. One who does
    /// nothing and in whom few believe is a tale: only they think of it.
    fn thinks_of(&self, god: God) -> f64 {
        let (own, believing) = (self.of(god), self.of(god).believing());
        let tale = own.acted >= SILENT && believing * (f::FEW as f64) < 1.0;
        match (own.is_lost(), tale) {
            (true, _) => 0.0,
            (_, true) => believing,
            _ => 1.0,
        }
    }

    /// Mean over the people of what each holds most of.
    fn devotion(&self) -> f64 {
        let all = self.gods.iter().flat_map(|g| [g.trust, g.fear]);
        let all = all.map(|m| (m.mean(), m.spread()));
        all.reduce(greater).map_or(0.0, |(mean, _)| mean)
    }

    /// Chance that people take it for the doing of a god: doubters shrug at what
    /// believers wonder about, but not at a wonder.
    fn wonders(&self, good: bool, odd: i32) -> f64 {
        let fear = self.gods.iter().map(|g| g.fear.mean()).fold(0.0, f64::max);
        let dread = if good {
            0.0
        } else {
            fear * f64::from(f::DREADED) / WHOLLY
        };
        let odd = ((f64::from(odd) + dread) / WHOLLY).min(1.0);
        let doubt = (1.0 - odd) * (1.0 - self.devotion() / WHOLLY);
        odd * (1.0 - doubt)
    }

    /// What it does to a share of the people that they hold a god to it: `faith::moved`.
    fn sway(&mut self, god: God, good: bool, share: f64, hard: f64, event: EventId) {
        let part = |of: i32| f64::from(of) / WHOLLY * hard;
        let why = Some(event);
        let other = *self.of(god.other());
        let own = self.of_mut(god);
        if good {
            let doubts = 1.0 - other.trust.mean() / WHOLLY / 2.0;
            own.trust.rise(share, part(f::THANKFUL) * doubts, why);
            own.fear.fall(share, part(f::CALMED), why);
            let other = self.of_mut(god.other());
            other.trust.fall(share, part(f::WON_OVER), why);
        } else {
            let doubts = 1.0 - other.fear.mean() / WHOLLY / 2.0;
            own.fear.rise(share, part(f::AFRAID) * doubts, why);
            own.trust.fall(share, part(f::FORSAKEN), why);
            // The other one did not guard them.
            let other = self.of_mut(god.other());
            other.trust.fall(share, part(f::UNGUARDED), why);
        }
    }

    /// What the misfortunes of single houses did to the village this month.
    fn grieve(&mut self, heads: f64, why: EventId) {
        let mourned = f64::from(std::mem::take(&mut self.mourned)) / WHOLLY;
        if mourned == 0.0 || heads == 0.0 {
            return;
        }
        let seen = Happening::of_nature(why, Kind::Death, false, 0, 0);
        let named = self.named(&seen, [0; 2]);
        for god in God::ALL {
            let share = (mourned * HOUSE / heads * named[god as usize]).min(1.0);
            if share > 0.0 {
                let raised = self.of(god).fear.raised;
                let lowered = God::ALL.map(|g| self.of(g).trust.lowered);
                self.sway(god, false, share, 1.0, why);
                // It is no reason for the village.
                self.of_mut(god).fear.raised = raised;
                for (g, was) in God::ALL.into_iter().zip(lowered) {
                    self.of_mut(g).trust.lowered = was;
                }
            }
        }
    }

    /// How much each god gets of what is put down to one of them, 0..1: `Signs::name`.
    fn named(&self, seen: &Happening, prayed: [i32; 2]) -> [f64; 2] {
        let known = self.known[seen.kind as usize].permille();
        let speaks = |god: God| {
            let g = god as usize;
            let (own, other) = (self.of(god), self.of(god.other()));
            let (trust, fear) = (own.trust.mean(), own.fear.mean());
            let voice = if seen.good {
                trust + fear / 4.0
            } else {
                fear + (WHOLLY - trust) / 10.0
            };
            // Good comes from whom they prayed to, and bad from the other one.
            let asked = if seen.good { god } else { god.other() };
            let line = f64::from(BELIEVES);
            let asks = self.of(asked).trust.mean().min(line) / line;
            let prayed = f64::from(prayed[asked as usize]) * asks;
            let ahead = trust - other.trust.mean();
            let apart = own.trust.spread().hypot(other.trust.spread());
            let apart = apart * seen.deed_of.map_or(0.0, |by| PICKS[by as usize]);
            let aimed = match (seen.aimed, seen.good) {
                (false, _) => 0.0,
                (true, true) => ahead,
                (true, false) if seen.deed_of == Some(god) => apart - ahead,
                (true, false) => -ahead - apart,
            };
            let aimed = aimed.clamp(0.0, WHOLLY);
            let sum = f64::from(f::UNKNOWN)
                + voice
                + (prayed * f64::from(f::PRAYED)
                    + f64::from(known[g]) * f64::from(f::KNOWN_FOR)
                    + aimed * f64::from(f::AIMED))
                    / WHOLLY;
            sum * sum * self.thinks_of(god)
        };
        let [you, rival] = God::ALL.map(speaks);
        let both = you + rival;
        if both == 0.0 {
            return [0.0; 2];
        }
        [you / both, rival / both]
    }
}

fn kind_of_deed(command: Command) -> Option<Kind> {
    match command {
        Command::Rain { .. } => Some(Kind::Rain),
        Command::GiftGrain { .. } => Some(Kind::Grain),
        Command::GiftMoney { .. } => Some(Kind::Silver),
        Command::OpenStores { .. } => Some(Kind::OpenStores),
        _ => None,
    }
}

/// Favour from people who hold so much together: `worship::worth`.
fn worth(held: f64, rate: i64) -> i64 {
    rate * (held as i64 * 10).isqrt() / 100
}

/// What it sends once in many years.
fn is_harsh(command: Command) -> bool {
    harms(command) && !matches!(command, Command::Strike { .. })
}

fn harms(command: Command) -> bool {
    matches!(
        command,
        Command::Drought { .. }
            | Command::Cold { .. }
            | Command::Fever { .. }
            | Command::Strike { .. }
    )
}

/// What a village asks a god for when nothing is wrong with all of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    /// For this one, who is weak.
    Health(PersonId),
    Bread,
    /// Somebody has no roof or no work.
    Silver,
}

impl Counts {
    fn talkers(&self) -> f64 {
        let old_enough = |born: i32| self.months() - born >= TALKS_AT;
        let souls = self.homes.iter().flat_map(|h| &h.souls);
        souls.filter(|s| old_enough(s.born)).count() as f64
    }

    /// Share of the people who would rather live elsewhere for fear of a god, and what
    /// it did within the last year: `migration::dread`.
    pub(super) fn dread(&self) -> Option<(f64, EventId)> {
        let belief = self.belief.as_ref()?;
        let of = |god: God| {
            let own = belief.of(god);
            let deed = self.log.get(own.fear.raised)?;
            let blamed = matches!(
                deed.told,
                Told::Credited {
                    verdict: Verdict::Blame,
                    ..
                }
            );
            if !blamed || self.tick - deed.tick() > m::DREADS_FOR {
                return None;
            }
            let (trust, fear) = (own.trust, own.fear);
            let apart = trust.spread().hypot(fear.spread()).max(1.0);
            let more = below((fear.mean() - trust.mean()) / apart);
            Some((fear.at_least(m::DREADS).min(more), fear.raised))
        };
        let both = God::ALL.into_iter().filter_map(of);
        both.max_by(|a, b| a.0.total_cmp(&b.0))
    }

    // ---- who did it --------------------------------------------------------

    pub(super) fn happens(&mut self, what: EventId, kind: Kind, good: bool, hard: i32, odd: i32) {
        self.ask_who(Happening::of_nature(what, kind, good, hard, odd));
    }

    /// The village asks which god did it, and holds it to that one, or is divided over
    /// it: `faith::judge`.
    fn ask_who(&mut self, seen: Happening) {
        if seen.hard < s::NOTICED || self.homes.is_empty() {
            return;
        }
        let Some(mut belief) = self.belief.take() else {
            return;
        };
        let camps = self.who_did_it(&belief, &seen);
        let first = usize::from(camps[1] > camps[0]);
        for god in [God::ALL[first], God::ALL[1 - first]] {
            let camp = camps[god as usize];
            if camp > 0.0 {
                self.hold_to(&mut belief, &seen, god, camp);
            }
        }
        self.belief = Some(belief);
    }

    /// Share of the village that names each god.
    fn who_did_it(&self, belief: &Belief, seen: &Happening) -> [f64; 2] {
        let mut dice = self.dice(&format!("who did {} {}", seen.what, seen.kind as u8));
        let known = God::ALL.map(|god| belief.thinks_of(god));
        if dice.unit() >= belief.wonders(seen.good, seen.odd) * known[0].max(known[1]) {
            return [0.0; 2];
        }
        let [you, rival] = belief.named(seen, self.prayed_lately(belief, seen));
        if you + rival == 0.0 {
            return [0.0; 2];
        }
        // Every house makes up its own mind, and a few are talked round.
        let luck = (you * rival / self.homes.len() as f64).sqrt() * dice.bell();
        let you = (you + luck).clamp(0.0, 1.0);
        let few = f::HOLD_OUT as f64 / 100.0;
        if you < few {
            [0.0, 1.0]
        } else if 1.0 - you < few {
            [1.0, 0.0]
        } else {
            [you, 1.0 - you]
        }
    }

    /// How fresh the last prayer to each god is, permille.
    fn prayed_lately(&self, belief: &Belief, seen: &Happening) -> [i32; 2] {
        God::ALL.map(|god| {
            if belief.of(god).prayed > 0 {
                return 0;
            }
            let since = match seen.deed_of {
                Some(by) if by == god => {
                    // Who strikes waits until nobody thinks of a prayer.
                    return if seen.good { ANSWERED } else { 0 };
                }
                // The rival answers on the day after, and strikes before it is asked.
                Some(God::Rival) if seen.good => PRAYER_DAYS[1] - PRAYER_DAYS[0] + DAY,
                Some(God::Rival) => Tick::from(DAYS_BETWEEN) * DAY / 2,
                Some(God::You) if seen.good => return 0,
                Some(God::You) => MONTH - PRAYER_DAYS[1],
                None => self.tick.rem_euclid(MONTH) - PRAYER_DAYS[god as usize],
            };
            let left = if since < 0 {
                0
            } else {
                f::PRAYER_LASTS - since
            };
            (left.max(0) * Tick::from(MAX) / f::PRAYER_LASTS) as i32
        })
    }

    /// `camp` of the village holds it to this god: `faith::hold_to`.
    fn hold_to(&mut self, belief: &mut Belief, seen: &Happening, god: God, camp: f64) {
        let before = belief.of(god).kindnesses();
        let used_to = i64::from(f::USED_TO);
        let mut hard = f64::from(seen.hard) / WHOLLY;
        if seen.good {
            hard *= used_to as f64 / (used_to + before) as f64;
        }
        if !seen.for_all {
            let near = if seen.good { f::PLEASED } else { f::ALARMED };
            hard *= f64::from(near) / WHOLLY;
        }
        let verdict = if seen.good {
            Verdict::Thanks
        } else {
            Verdict::Blame
        };
        let told = Told::Credited {
            god,
            verdict,
            right: self.did(seen.what, god),
            percent: (camp * 100.0).round() as u8,
        };
        let event = self.tell(told, &[seen.what]);
        let everybody = camp * 100.0 >= f::CLEAR as f64;
        belief.known[seen.kind as usize].add(god);
        // Small children have no opinion of gods.
        let share = camp * self.talkers() / self.heads().max(1) as f64;
        belief.sway(god, seen.good, share, hard, event);
        let own = belief.of_mut(god);
        if seen.good {
            own.thank(0);
            own.heard = true;
            own.thanked = own.thanked.saturating_add(u8::from(everybody));
            self.thank(own, seen, camp, before);
        } else {
            own.blamed = own.blamed.saturating_add(u8::from(everybody));
        }
        // Of two gods only the one they hold with most tells them how to live.
        if everybody && belief.foremost() == god {
            let lesson = match verdict {
                Verdict::Thanks => Lesson::Blessed,
                Verdict::Blame => Lesson::Dreaded,
            };
            self.learn(lesson, event, Of::All);
        }
    }

    /// `worship::give_thanks`.
    fn thank(&self, god: &mut OfGod, seen: &Happening, camp: f64, before: i64) {
        if seen.hard < w::HELP {
            return;
        }
        let trust = camp * self.talkers() * god.trust.mean();
        let gives = worth(trust, w::THANKS) * i64::from(seen.hard) / i64::from(MAX);
        let most = (seen.price as f64 * camp) as i64;
        let used_to = i64::from(f::USED_TO);
        let favour = god.welcome(gives.min(most) * used_to / (used_to + before));
        if favour >= w::LEAST {
            god.hand += favour as i32;
            god.gave.thanked += favour as u16;
        }
    }

    /// Whether a god had a hand in it: `gods::did`, as far as is counted.
    fn did(&self, what: EventId, god: God) -> bool {
        let since = self.tick - HAND_FELT;
        let mut open = vec![what];
        while let Some(entry) = open.pop().and_then(|e| self.log.get(e)) {
            if let Told::Deed { god: by, command } = entry.told {
                if by == god && entry.tick() + lasts(&command) >= since {
                    return true;
                }
                continue;
            }
            open.extend(entry.causes().filter(|c| {
                let cause = self.log.get(*c);
                cause.is_some_and(|c| c.tick() >= since || matches!(c.told, Told::Deed { .. }))
            }));
        }
        false
    }

    /// Somebody died before their time, of whom only their house asks why.
    pub(super) fn mourn(&mut self, heads: u16, hard: i32, odd: i32) {
        if let Some(belief) = &mut self.belief {
            let asks = belief.wonders(false, odd) * f64::from(hard) * f64::from(heads);
            belief.mourned = belief.mourned.saturating_add(asks.round() as u16);
        }
    }

    /// Children begin with some of what their parents hold.
    pub(super) fn bring_up(&mut self, born: u16) {
        if born == 0 {
            return;
        }
        let share = f64::from(born) / self.heads().max(1) as f64;
        for god in self.belief.iter_mut().flat_map(|b| &mut b.gods) {
            for mood in [&mut god.trust, &mut god.fear] {
                // Two together are nearer to the mean than one.
                let spread = mood.spread() * HANDED_DOWN / 2f64.sqrt();
                mood.mix(share, mood.mean() * HANDED_DOWN, spread);
            }
        }
    }

    /// Strangers hold what they have heard.
    pub(super) fn greet(&mut self, heads: usize) {
        let share = heads as f64 / self.heads().max(1) as f64;
        for god in self.belief.iter_mut().flat_map(|b| &mut b.gods) {
            for mood in [&mut god.trust, &mut god.fear] {
                mood.mix(share, STRANGERS / 2.0, STRANGERS / 12f64.sqrt());
            }
        }
    }

    /// What somebody takes along who goes to another village.
    pub(super) fn creed(&self) -> Option<Creed> {
        let belief = self.belief.as_ref()?;
        let of_god = |god| {
            let own = belief.of(god);
            (Feeling::ALL.map(|f| *own.mood(f)), own.is_lost())
        };
        Some(Creed {
            gods: God::ALL.map(of_god),
        })
    }

    /// So many came from another village with what is held there.
    pub(super) fn listen_to(&mut self, creed: &Creed, heads: usize) {
        let share = heads as f64 / self.heads().max(1) as f64;
        let gods = self.belief.iter_mut().flat_map(|b| &mut b.gods);
        for (own, (theirs, _)) in gods.zip(&creed.gods) {
            for (mood, held) in [&mut own.trust, &mut own.fear].into_iter().zip(theirs) {
                mood.mix(share, held.mean(), held.spread());
            }
        }
    }

    // ---- what they give ----------------------------------------------------

    /// People pray to each god on its own day of every third month.
    pub(super) fn pray_today(&mut self) {
        let into = self.tick.rem_euclid(PLEAS_APART * MONTH);
        let Some(n) = PRAYER_DAYS.iter().position(|d| *d == into) else {
            return;
        };
        let Some(mut belief) = self.belief.take() else {
            return;
        };
        let god = &mut belief.gods[n];
        if !god.is_lost() {
            let season = (self.tick / MONTH) % PRAYERS_APART == 0;
            let favour = self.pray(god, season);
            if n == God::Rival as usize && favour > 0 {
                belief.brought = favour;
            }
        }
        self.belief = Some(belief);
    }

    /// `worship::pray`. Returns what it brings the god.
    fn pray(&self, god: &mut OfGod, season: bool) -> u16 {
        let trouble = self.trouble();
        if let Some(trouble) = trouble {
            let began = self.log.get(trouble).map_or(0, |e| e.tick());
            let asked = i64::from(god.prayed) == PLEAS_APART;
            if asked && !god.heard && self.tick - began >= PLEAS_APART * MONTH {
                let by = f64::from(w::UNHEARD) / WHOLLY;
                god.trust.fall(1.0, by, Some(trouble));
            }
        } else if !season {
            return 0;
        }
        let trust = self.talkers() * god.trust.mean();
        let mut favour = if season { worth(trust, w::PRAYER) } else { 0 };
        if trouble.is_some() {
            favour += worth(trust, w::PLEA);
        }
        let favour = god.welcome(favour);
        if favour < w::LEAST {
            return 0;
        }
        god.hand += favour as i32;
        god.gave.prayed += favour as u16;
        (god.prayed, god.heard) = (0, false);
        favour as u16
    }

    /// What is wrong with the whole village now: `worship::trouble`.
    fn trouble(&self) -> Option<EventId> {
        if self.market.band != StoreBand::Ample {
            return Some(self.market.band_event);
        }
        self.is_thirsty().then_some(self.sky.regime_event)
    }

    /// What somebody among them would have a god put right: `worship::wish`.
    pub fn wish(&self) -> Option<Wish> {
        let souls = || self.homes.iter().flat_map(|h| &h.souls);
        let near = |what: &str, fare: fn(&Home) -> bool| {
            self.in_ward(what, Of::Homes(self.homes_that(fare)))
        };
        let weakest = souls().filter(|s| s.weak).min_by_key(|s| s.health);
        if let Some(soul) = weakest
            && near("weak", |h| h.souls.iter().any(|s| s.weak))
        {
            return Some(Wish::Health(PersonId(soul.id)));
        }
        if near("hungry", |h| h.souls.iter().any(|s| s.hungry)) {
            return Some(Wish::Bread);
        }
        let poor = self.rebuilds() || near("workless", |h| h.workless);
        poor.then_some(Wish::Silver)
    }

    /// Whether the fields lack water that a god could send them.
    pub fn is_thirsty(&self) -> bool {
        let growing = self.fields.stage == FieldStage::Growing;
        growing && self.drinks() == Drinks::Soil && self.is_dry()
    }

    fn drinks(&self) -> Drinks {
        self.homeland.profile().crop.drinks
    }

    fn is_dry(&self) -> bool {
        match self.drinks() {
            Drinks::Soil => matches!(self.waters.soil_band, SoilBand::Parched | SoilBand::Dry),
            Drinks::River => self.waters.river_band == RiverBand::Low,
        }
    }

    /// One of those who fear a god puts out food for it in the name of all:
    /// `worship::offer`.
    fn offer(&mut self, own: &mut OfGod, dice: &mut Dice) {
        let (trust, fear) = (own.trust, own.fear);
        let apart = (trust.spread().powi(2) + fear.spread().powi(2))
            .sqrt()
            .max(1.0);
        let more = below((fear.mean() - trust.mean()) / apart);
        let afraid = fear.at_least(BELIEVES).min(more) * self.talkers();
        if own.is_lost() || afraid < SOMEBODY {
            return;
        }
        let days = w::GIVES_DAYS + w::KEEPS_DAYS;
        let spares = |h: &&mut Home| !h.short && h.pantry >= days * h.need;
        let able = self.homes.iter_mut().filter(|h| spares(h)).count();
        if able == 0 {
            return;
        }
        let nth = dice.below(able);
        let Some(home) = self.homes.iter_mut().filter(|h| spares(h)).nth(nth) else {
            return;
        };
        let kg = w::GIVES_DAYS * home.need / 1000;
        home.pantry -= kg * 1000;
        home.settled = false;
        self.food.carried_out += kg * 1000;
        let held = afraid * fear.mean().max(f64::from(BELIEVES));
        let favour = own.welcome(worth(held, w::OFFERING)).max(1);
        own.hand += favour as i32;
        own.gave.offered += favour as u16;
        own.gave.kg += kg as u16;
    }

    // ---- the month and the year ----------------------------------------------

    pub(super) fn month_of_belief(&mut self) {
        let Some(mut belief) = self.belief.take() else {
            return;
        };
        belief.open_stores = belief.open_stores.saturating_sub(1);
        let month = self.tick / MONTH;
        let heads = self.heads();
        if (month - 1) % PLEAS_APART == 0 && heads > 0 {
            let mut dice = self.dice("offerings");
            for god in &mut belief.gods {
                self.offer(god, &mut dice);
            }
        }
        belief.grieve(heads as f64, self.origin);
        if self.builds() {
            self.tend_shrines(&mut belief);
            self.begin_shrine(&mut belief);
        }
        for god in &mut belief.gods {
            if !god.is_lost() {
                let nobody = god.believing() * (heads as f64) < SOMEBODY;
                god.empty = if nobody {
                    (god.empty + 1).min(LOST - 1)
                } else {
                    0
                };
            }
        }
        let alone = !belief.one_of_many;
        self.belief = Some(belief);
        if alone {
            for god in God::ALL {
                if self.is_empty_of(god) {
                    self.forget(god);
                }
            }
        }
        if self.tick % YEAR == 0 {
            self.year_of_belief();
        }
        self.rival();
    }

    /// Whether nobody here has believed in this god for a year, or it has lost.
    pub(crate) fn is_empty_of(&self, god: God) -> bool {
        let months = (FORGOTTEN_AFTER / MONTH) as u8;
        self.belief
            .as_ref()
            .is_none_or(|b| b.of(god).empty >= months)
    }

    /// Nobody believes in this god any more, here or anywhere.
    pub(crate) fn forget(&mut self, god: God) {
        let Some(own) = self.belief.as_mut().map(|b| b.of_mut(god)) else {
            return;
        };
        if own.is_lost() {
            return;
        }
        own.empty = LOST;
        let because = [own.trust.lowered, own.fear.lowered];
        self.tell(Told::Forgotten { god }, &because);
    }

    /// What nothing renewed has faded, and what they gave is told.
    fn year_of_belief(&mut self) {
        for god in self.belief.iter_mut().flat_map(|b| &mut b.gods) {
            for (feeling, share) in f::FADES {
                let mood = match feeling {
                    Feeling::Trust => &mut god.trust,
                    Feeling::Fear => &mut god.fear,
                };
                mood.fall(1.0, f64::from(share) / WHOLLY, None);
            }
        }
        self.tell_gifts();
    }

    /// What people gave to the gods since it was last told.
    pub(super) fn tell_gifts(&mut self) {
        for god in God::ALL {
            let Some(own) = self.belief.as_mut().map(|b| b.of_mut(god)) else {
                return;
            };
            let gave = std::mem::take(&mut own.gave);
            if gave == Gave::default() {
                continue;
            }
            let because = [own.trust.raised, own.fear.raised];
            let told = Told::Gave {
                god,
                prayed: gave.prayed,
                thanked: gave.thanked,
                offered: gave.offered,
                kg: gave.kg,
            };
            self.tell(told, &because);
        }
    }

    // ---- shrines -----------------------------------------------------------

    /// A month of `shrines::tend`.
    fn tend_shrines(&mut self, belief: &mut Belief) {
        let mut shrines = std::mem::take(&mut belief.shrines);
        let days = (MONTH / DAY) as i32;
        let now = self.tick;
        let pressed = self.is_pressed();
        for (n, shrine) in shrines.iter_mut().enumerate() {
            if shrine.stage == Stage::Ruined {
                continue;
            }
            let (nth, god, built_of) = (n as u8, shrine.god, shrine.built_of);
            let mood = *belief.of(god).mood(built_of);
            let visited = mood.at_least(BELIEVES) * 100.0 >= sh::VISITED_PERCENT as f64;
            if visited {
                shrine.last_visit = now;
            }
            let told = self.log.get(shrine.event).map(|e| e.told);
            let worn = matches!(told, Some(Told::ShrineWorn { .. }));
            let ruined = Told::ShrineRuined { nth, god, built_of };
            let mut news = None;
            if shrine.stage == Stage::Building {
                let stuck = !visited || pressed || now - shrine.begun > sh::GIVEN_UP;
                let by = if stuck {
                    -sh::SITE_DECAY
                } else {
                    sh::SITE_DECAY
                };
                shrine.condition = (shrine.condition + by * days).min(WHOLE);
                if shrine.condition <= 0 {
                    let why = if pressed {
                        self.market.band_event
                    } else {
                        mood.lowered
                    };
                    news = Some((ruined, [why, shrine.begun_by], Stage::Ruined));
                } else if shrine.done >= shrine.wanted {
                    (shrine.done, shrine.condition) = (shrine.wanted, WHOLE);
                    let told = Told::ShrineFinished { nth, god, built_of };
                    news = Some((told, [shrine.begun_by; 2], Stage::Standing));
                }
            } else if visited {
                shrine.condition = (shrine.condition + sh::TENDED_A_DAY * days).min(WHOLE);
                if worn && shrine.condition >= sh::MENDED {
                    shrine.event = shrine.begun_by;
                }
            } else {
                shrine.condition -= days;
                let causes = [mood.lowered, shrine.event];
                if shrine.condition <= 0 {
                    news = Some((ruined, causes, Stage::Ruined));
                } else if !worn && shrine.condition < SOUND {
                    let told = Told::ShrineWorn { nth, god, built_of };
                    news = Some((told, causes, Stage::Standing));
                }
            }
            shrine.condition = shrine.condition.max(0);
            if let Some((told, causes, stage)) = news {
                shrine.event = self.tell(told, &causes);
                if shrine.stage != stage {
                    shrine.since = now;
                }
                shrine.stage = stage;
            }
        }
        belief.shrines = shrines;
    }

    fn is_pressed(&self) -> bool {
        self.pressed(self.short_houses())
    }

    /// `shrines::begin`.
    fn begin_shrine(&mut self, belief: &mut Belief) {
        let (now, enough) = (self.tick, sh::FOR_A_SHRINE as u8);
        // What is asked first is what is mostly missing.
        let likely = belief
            .gods
            .iter()
            .any(|g| g.thanked >= enough || g.blamed >= enough);
        let free = likely
            && now >= YEAR
            && self.heads() >= sh::FEWEST as i64
            && self.works.under_way().is_none()
            && !belief.builds()
            && !self.rebuilds()
            && !self.is_pressed();
        if !free {
            return;
        }
        let find = |(god, of): (God, Feeling)| {
            let all = belief.shrines().iter();
            all.enumerate()
                .find(move |(_, s)| (s.god, s.built_of) == (god, of))
        };
        let mut best: Option<(f64, (God, Feeling))> = None;
        for god in God::ALL {
            let own = belief.of(god);
            for (of, times) in [(Feeling::Trust, own.thanked), (Feeling::Fear, own.blamed)] {
                let open = find((god, of))
                    .is_none_or(|(_, s)| s.stage == Stage::Ruined && now - s.since >= sh::MOURNED);
                let devout = own.mood(of).at_least(sh::DEVOUT);
                if open
                    && times >= enough
                    && !own.is_lost()
                    && devout * 100.0 >= sh::DEVOUT_PERCENT as f64
                    && best.is_none_or(|b| devout > b.0)
                {
                    best = Some((devout, (god, of)));
                }
            }
        }
        let Some((_, (god, built_of))) = best else {
            return;
        };
        let old = find((god, built_of)).map(|(n, s)| (n, s.event));
        let index = old.map_or(belief.shrines().len(), |o| o.0);
        let mut causes = vec![belief.of(god).mood(built_of).raised];
        causes.extend(old.map(|o| o.1));
        let nth = index as u8;
        let event = self.tell(Told::ShrineBegun { nth, god, built_of }, &causes);
        let toil = self.homeland.profile().building.toil_percent;
        let of_new = if old.is_some() { sh::RUIN_PERCENT } else { 100 };
        let new = Shrine {
            god,
            built_of,
            stage: Stage::Building,
            begun: now,
            since: now,
            condition: WHOLE,
            done: 0,
            wanted: sh::WORK_DAYS * sh::WORKING_DAY * toil * of_new / 10_000,
            last_visit: now,
            begun_by: event,
            event,
            parted: None,
        };
        match belief.shrines.get_mut(index) {
            Some(ruin) => *ruin = new,
            None => belief.shrines.push(new),
        }
    }

    // ---- what the gods do ----------------------------------------------------

    /// A god uses a power on the village at the end of a month, at its price. `false`,
    /// and nothing is told, if it cannot. In a village without gods nobody does.
    pub fn act(&mut self, god: God, command: Command, causes: &[EventId]) -> bool {
        let command = command.bounded();
        let price = price(&command);
        let Some(own) = self.belief.as_mut().map(|b| b.of_mut(god)) else {
            return false;
        };
        if price == 0 || !own.can_afford(&command) {
            return false;
        }
        own.hand -= price as i32;
        own.acted = 0;
        let deed = self.tell(Told::Deed { god, command }, causes);
        // How things stood before is what tells how much it meant.
        let seen = self.plain(command);
        let came = self.bring_about(command, deed);
        if let Some((kind, good, hard, odd)) = seen.or(came) {
            let for_all = !matches!(kind, Kind::Lightning | Kind::Healing);
            let aimed = match command {
                Command::Heal { .. } => true,
                Command::Strike { at } => matches!(at, Mark::Home(_)),
                _ => false,
            };
            self.ask_who(Happening {
                what: deed,
                deed_of: Some(god),
                kind,
                for_all,
                good,
                hard: hard.min(i64::from(MAX)) as i32,
                odd,
                aimed,
                price: if good { price } else { 0 },
            });
        }
        true
    }

    /// `seen::plain`: what is there out of nowhere, for all to see.
    fn plain(&self, command: Command) -> Option<(Kind, bool, i64, i32)> {
        match command {
            Command::GiftGrain { tons } => {
                let days = i64::from(tons) * 1_000_000 / self.need.max(1);
                let in_want = self.market.band != StoreBand::Ample;
                Some((Kind::Grain, true, days * if in_want { 16 } else { 10 }, MAX))
            }
            Command::GiftMoney { pounds } => {
                let pence = i64::from(pounds) * PENCE_PER_POUND / self.heads().max(1);
                Some((Kind::Silver, true, pence * 200 / BASE_PRICE, MAX))
            }
            Command::OpenStores { .. } => {
                let short = self.share_near(self.homes_that(|h| h.short));
                let hard = 150 + (250.0 * short).round() as i64;
                Some((Kind::OpenStores, true, hard, 700))
            }
            Command::Rain { mm } => {
                let mm = i64::from(mm);
                let waters = &self.waters;
                Some(
                    if matches!(waters.soil_band, SoilBand::Parched | SoilBand::Dry) {
                        (Kind::Rain, true, mm * 16, 900)
                    } else if waters.river_band == RiverBand::Flood
                        || waters.soil_band == SoilBand::Waterlogged
                    {
                        (Kind::Rain, false, mm * 5, 700)
                    } else {
                        (Kind::Rain, true, mm * 4, 700)
                    },
                )
            }
            _ => None,
        }
    }

    /// What a deed does. Returns what people see of it, where that is told by what
    /// came of it.
    fn bring_about(&mut self, command: Command, deed: EventId) -> Option<(Kind, bool, i64, i32)> {
        let mut dice = self.dice(&format!("deed {deed}"));
        match command {
            Command::Drought { years } => self.hold(Regime::Drought, years, deed),
            Command::Cold { years } => self.hold(Regime::Cold, years, deed),
            Command::Fair { years } => {
                self.hold(self.homeland.profile().climate.fair, years, deed);
            }
            Command::Rain { mm } => {
                if let Some(belief) = &mut self.belief {
                    belief.rain_mm += mm as u16;
                }
            }
            Command::GiftGrain { tons } => {
                let grams = i64::from(tons) * 1_000_000;
                self.market.store_g += grams;
                self.food.carried_in += grams;
            }
            Command::OpenStores { months } => {
                if let Some(belief) = &mut self.belief {
                    belief.open_stores = belief.open_stores.saturating_add(months as u8);
                }
            }
            Command::GiftMoney { pounds } => {
                let pence = i64::from(pounds) * PENCE_PER_POUND;
                let homes = self.homes.len() as i64;
                let share = pence.checked_div(homes).unwrap_or(0);
                for home in &mut self.homes {
                    home.purse += share;
                }
                self.market.treasury += pence - share * homes;
                self.money.earned += pence;
            }
            Command::Settlers { households } => {
                let came = self.send_settlers(households, deed, &mut dice);
                return Some((Kind::Settlers, true, 160 * came, 300));
            }
            Command::Fever { severity } => {
                let ill = self.fever(severity, deed, &mut dice);
                return (ill > 0).then_some((Kind::Fever, false, 600, 700));
            }
            Command::Strike { at } => {
                let harm = self.strike(at, deed, &mut dice);
                return Some((Kind::Lightning, false, harm, MAX));
            }
            Command::Heal { person } => {
                let saved = self.heal(person.0);
                return Some((Kind::Healing, true, saved, MAX));
            }
            Command::Inspire { work, .. } => self.inspire(work, deed),
        }
        None
    }

    fn hold(&mut self, regime: Regime, years: u32, deed: EventId) {
        let from = self.sky.held.last().map_or(0, |h| h.until);
        self.sky.held.push(HeldWeather {
            regime,
            until: from.max(self.tick) + Tick::from(years) * YEAR,
            event: EventId(deed.0 | HERE),
        });
    }

    /// Full health and a full stomach. Returns what that saved them from.
    fn heal(&mut self, id: u32) -> i64 {
        for home in &mut self.homes {
            let Some(soul) = home.souls.iter_mut().find(|s| s.id == id) else {
                continue;
            };
            let saved = match (soul.weak, soul.hungry) {
                (true, _) => i64::from(MAX),
                (false, true) => 500,
                (false, false) => 0,
            };
            (soul.health, soul.hunger) = (MAX as i16, 0);
            (soul.weak, soul.hungry) = (false, false);
            (home.settled, home.moved) = (false, true);
            self.recount(false);
            return saved;
        }
        0
    }

    fn inspire(&mut self, work: WorkKind, deed: EventId) {
        if self.heads() == 0 || !self.can_have(work) {
            return;
        }
        let event = self.tell(Told::Idea { work }, &[deed]);
        self.thought_of[work as usize] = self.tick;
        self.works.idea = Some(Idea {
            kind: work,
            person: PersonId(0),
            since: self.tick,
            event,
        });
    }

    /// `systems::fire::strike`. Returns how bad it was.
    fn strike(&mut self, at: Mark, deed: EventId, dice: &mut Dice) -> i64 {
        let nobody_hurt = 600;
        match at {
            Mark::Home(n) if !self.homes.is_empty() => {
                // Who lives on which plot is not counted.
                let n = n as usize % self.homes.len();
                if !dice.chance(self.tinder(false)) {
                    return nobody_hurt;
                }
                let home = &mut self.homes[n];
                self.food.burnt += std::mem::take(&mut home.pantry);
                let spared = super::numbers::demography::FRAIL_HEALTH as i16;
                for soul in &mut home.souls {
                    let left = soul.health - fire::NIGHT_TOLL as i16;
                    soul.health = left.max(soul.health.min(spared));
                }
                (home.settled, home.moved) = (false, true);
                self.recount(false);
                let event = self.tell(Told::HouseBurned, &[deed]);
                self.works.burnt.push(Burnt {
                    plot: n as u32,
                    left: fire::REBUILD_MINUTES,
                    event,
                });
                i64::from(MAX)
            }
            Mark::Work(n) if self.can_be_struck(n as usize) => {
                self.damage(n as usize, dice);
                700
            }
            Mark::Store => {
                self.burn_store(deed, dice);
                900
            }
            _ => nobody_hurt,
        }
    }

    // ---- the rival ---------------------------------------------------------

    /// What `systems::rival` would do in a month: at most one deed, for what came
    /// first. People pray to the player before they pray to it.
    fn rival(&mut self) {
        let prayed = |g: &OfGod| g.prayed == 0;
        let both = self
            .belief
            .as_ref()
            .is_some_and(|b| b.gods.iter().all(prayed));
        if !both || !self.rival_moves(true) {
            self.rival_moves(false);
        }
    }

    /// Whether it did something. `early`: while people think of their prayer to the
    /// player and not of one to the rival.
    fn rival_moves(&mut self, early: bool) -> bool {
        let Some(belief) = &self.belief else {
            return false;
        };
        let own = belief.of(God::Rival);
        if own.is_lost() || self.homes.is_empty() || i64::from(own.hand) < price(&RIVALS_LEAST) {
            return false;
        }
        // With hardly anybody left to win and a shrine of its own it does a deed a year.
        let unopposed = belief.of(God::You).believing() * (r::OPPOSED as f64) < 1.0;
        let honoured = |s: &Shrine| s.god == God::Rival && s.stage == Stage::Standing;
        let content = unopposed && own.believing() >= 0.5 && belief.shrines.iter().any(honoured);
        if content && own.acted < 12 {
            return false;
        }
        let character = Character::of(self.seed);
        let cruel = character.is_cruel();
        let mut dice = self.dice(if early { "rival, early" } else { "rival" });
        let you = belief.of(God::You);
        let asked = own.prayed == 0 && !early;
        let answers = you.acted <= 2 && you.acted > 0 && own.acted >= you.acted;
        // Whoever answered the last prayer to them has just answered this one too.
        let answered = early && you.acted <= STILL_PRAYED_TO;
        let eager = if asked {
            character.heeds()
        } else if answers || answered {
            character.eagerness.max(r::ANSWERING)
        } else {
            character.eagerness
        };
        // Whether there is a day for it among so many.
        let luck = dice.unit();
        let stirs = |days: i32| luck < 1.0 - (1.0 - eager).powi(days);
        let (to_please, to_harm) = match (asked, you.prayed) {
            _ if early => (0, DAYS_BETWEEN),
            (true, _) => (DAYS_TO_ANSWER, DAYS_TO_ANSWER),
            (false, 0) => (DAYS_TO_PLEASE, DAYS_TO_ACT),
            (false, _) => (DAYS_TO_ACT, DAYS_TO_ACT),
        };
        let (to_please, to_harm) = (stirs(to_please), stirs(to_harm));
        let losing = own.believing() < you.believing();
        let mut reserve = if losing { 0 } else { character.reserve };
        let saves = !cruel && !asked && own.prayed < STILL_PRAYED_TO;
        if saves {
            reserve = reserve.max(r::FOR_A_PRAYER);
        }
        let rich = i64::from(own.hand) >= r::RICH;
        let taken = !rich && (early || losing && saves);
        let brought = if early { belief.brought } else { 0 };
        let held = i64::from(own.hand) - i64::from(brought);
        let mut wants = self.look_round(belief, &character, asked, &mut dice);
        wants.retain(|want| {
            let urgent = want.score >= r::URGENT;
            let spare = if urgent { 0 } else { reserve };
            let bad = harms(want.command);
            let costs = price(&want.command);
            (urgent || if bad { to_harm } else { to_please })
                && (!taken || bad)
                && (!bad || cruel || costs * r::PLENTY <= held)
                && costs > 0
                && costs <= held - spare
        });
        // Who would rather be dreaded gives only to those who pray.
        if cruel && !asked && wants.iter().any(|w| harms(w.command)) {
            wants.retain(|w| harms(w.command));
        }
        for first in [Why::Prayer, Why::Answer] {
            if wants.iter().any(|w| w.why == first) {
                wants.retain(|w| w.why == first);
                break;
            }
        }
        // The same again is less of a wonder, the more so the oftener they saw it.
        let weights: Vec<u64> = wants
            .iter()
            .map(|w| {
                let seen = 1 + belief.seen_lately(w.command);
                let weight = u64::from(w.score) * character.taste(w.command) * 1000;
                let seldom = cruel && !harms(w.command);
                weight / (seen * seen) / if seldom { r::SELDOM } else { 1 }
            })
            .collect();
        let total: u64 = weights.iter().sum();
        let mut drawn = (dice.unit() * total as f64) as u64;
        for (want, weight) in wants.into_iter().zip(weights) {
            if drawn >= weight {
                drawn -= weight;
                continue;
            }
            if self.act(God::Rival, want.command, &want.causes)
                && let Some(belief) = &mut self.belief
            {
                belief.remember(want.command);
                match want.command {
                    Command::GiftGrain { .. } => belief.relieved = 0,
                    c if is_harsh(c) => belief.harsh = 0,
                    _ => {}
                }
            }
            return true;
        }
        false
    }

    /// Everything there is a reason for this month: `rival::look`.
    fn look_round(
        &self,
        belief: &Belief,
        character: &Character,
        asked: bool,
        dice: &mut Dice,
    ) -> Vec<Want> {
        let mut wants = Vec::new();
        let (own, you) = (belief.of(God::Rival), belief.of(God::You));
        let moods = [you.trust.raised, own.trust.raised];
        let heads = self.heads();
        let homes = self.homes.len();
        let short = self.homes.iter().filter(|h| h.short).count();
        let band = self.market.band;
        let in_want = short * 15 > homes;
        let presents = self.presents(belief, character, asked);
        let open = self.an_idea(dice);
        let mut want = |command, score, why, causes: &[EventId]| {
            wants.push(Want {
                command,
                score,
                why,
                causes: causes.to_vec(),
            });
        };
        let trouble = self.trouble();
        if asked {
            let why = Why::Prayer;
            match trouble {
                Some(store) if band != StoreBand::Ample => {
                    // Bread, or what buys it, or what lets more of it grow.
                    want(self.bread(own), 600, why, &[store]);
                    for present in &presents {
                        if !matches!(present, Command::GiftGrain { .. }) {
                            want(*present, 600, why, &[store]);
                        }
                    }
                }
                Some(dry) => want(Command::Rain { mm: 40 }, 600, why, &[dry]),
                None => match self.wish() {
                    Some(Wish::Health(person)) => {
                        want(Command::Heal { person }, 650, why, &[self.origin]);
                    }
                    Some(Wish::Bread) => want(self.bread(own), 600, why, &[self.origin]),
                    Some(Wish::Silver) => {
                        let burnt = self.works.burnt.first().map(|b| b.event);
                        want(presents[0], 600, why, &[burnt.unwrap_or(self.origin)]);
                    }
                    None => {
                        for present in presents.iter().chain(&open) {
                            want(*present, 400, why, &[moods[1]]);
                        }
                    }
                },
            }
        }
        if belief.relieved >= BETWEEN_RELIEFS && (band != StoreBand::Ample || in_want) {
            let score = match band {
                StoreBand::Empty => 900,
                _ if in_want => 750,
                _ => 450,
            };
            let causes = [self.market.band_event];
            want(self.bread(own), score, Why::Other, &causes);
            if band == StoreBand::Ample && belief.open_stores == 0 {
                want(
                    Command::OpenStores { months: 3 },
                    score,
                    Why::Other,
                    &causes,
                );
            }
        }
        let weak = || {
            self.homes
                .iter()
                .flat_map(|h| h.souls.iter().filter(|s| s.weak))
        };
        if let Some(soul) = weak().next() {
            let score = if weak().count() as i64 * 10 > heads {
                800
            } else {
                350
            };
            let person = PersonId(soul.id);
            want(
                Command::Heal { person },
                score,
                Why::Other,
                &[self.market.band_event],
            );
        }
        if self.is_dry() {
            let parched = self.waters.soil_band == SoilBand::Parched;
            let score = if parched { 750 } else { 400 };
            want(
                Command::Rain { mm: 40 },
                score,
                Why::Other,
                &[self.sky.regime_event],
            );
        }
        let answers = you.acted <= 2 && you.acted > 0 && own.acted >= you.acted;
        let rich = i64::from(own.hand) >= r::RICH;
        let left_alone = own.prayed >= STILL_PRAYED_TO;
        if answers && left_alone {
            for present in &presents {
                let score = 500 + character.kindness / 4;
                want(*present, score, Why::Answer, &moods);
            }
        }
        // What the player is thanked for it can do as well.
        if answers && let Some((deed, command)) = self.last_of_the_player() {
            let thanked = matches!(
                command,
                Command::Rain { .. }
                    | Command::OpenStores { .. }
                    | Command::Settlers { .. }
                    | Command::Fair { .. }
            );
            if thanked {
                want(command.bounded(), 500, Why::Answer, &[deed]);
            }
        }
        let weak = you.believing() < 0.5;
        let score = if weak { 450 } else { 150 };
        if rich || left_alone {
            for present in &presents {
                want(*present, score, Why::Other, &moods);
            }
        }
        let plots = i64::from(self.land.home_plots) - homes as i64;
        let at_work = self.homes.iter().all(|h| !h.short && !h.workless);
        if heads < r::SMALL as i64 && at_work && plots > 2 && band == StoreBand::Ample {
            let settlers = Command::Settlers { households: 1 };
            want(settlers, score / 2, Why::Other, &moods);
        }
        if let Some(inspire) = open {
            want(inspire, score, Why::Other, &moods);
        }
        // It frightens those who follow the player and do not hold with it yet, and a
        // cruel one all who do not dread it.
        let cruel = character.is_cruel();
        let followers = if cruel {
            1.0 - own.fear.at_least(r::DREAD)
        } else {
            you.trust.at_least(BELIEVES) * (1.0 - own.believing())
        };
        let full = band == StoreBand::Ample;
        let fed = full || cruel && band == StoreBand::Low;
        let at_ease = fed && heads >= r::FRIGHTENED as i64;
        if at_ease && !self.rebuilds() && followers >= 0.2 {
            let cruelty = f64::from(1000 - character.kindness);
            let (why, answering) = if answers {
                (Why::Answer, 150)
            } else {
                (Why::Other, 0)
            };
            let score = (cruelty * (0.5 + followers / 2.0)) as u32 + answering;
            let at = Mark::Home(dice.below(homes) as u32);
            want(Command::Strike { at }, score, why, &moods[..1]);
            let old = self.tick >= Tick::from(BETWEEN_HARSH_YEARS) * MONTH;
            let harsh = belief.harsh >= BETWEEN_HARSH_YEARS && full && old;
            if harsh && heads >= r::FEVERED as i64 {
                want(Command::Fever { severity: 1 }, score, why, &moods[..1]);
            }
            if harsh && self.sky.held.is_empty() {
                want(Command::Drought { years: 1 }, score, why, &moods[..1]);
                want(Command::Cold { years: 1 }, score, why, &moods[..1]);
            }
        }
        wants
    }

    /// `rival::grain`.
    fn bread(&self, own: &OfGod) -> Command {
        let need = self.need * r::RELIEF_DAYS;
        let wanted = ((need + 999_999) / 1_000_000).min(r::MOST_GRAIN);
        let afford = i64::from(own.hand) / r::FAVOUR_PER_TONNE;
        let tons = wanted.min(afford.max((wanted + 3) / 4));
        Command::GiftGrain { tons: tons as u32 }
    }

    /// What the player did last, if that is no older than the rival would answer.
    fn last_of_the_player(&self) -> Option<(EventId, Command)> {
        let lately = self.log.entries().iter().enumerate().rev();
        let mut lately = lately.take_while(|(_, e)| self.tick - e.tick() <= 2 * MONTH);
        lately.find_map(|(n, e)| match e.told {
            Told::Deed {
                god: God::You,
                command,
            } => Some((EventId(n as u32), command)),
            _ => None,
        })
    }

    /// `rival::inspire`: an idea for somebody, where nobody has one and nothing is being
    /// built.
    fn an_idea(&self, dice: &mut Dice) -> Option<Command> {
        if !self.builds() || self.works.idea.is_some() || self.works.under_way().is_some() {
            return None;
        }
        let open: Vec<WorkKind> = WorkKind::ALL
            .into_iter()
            .filter(|k| self.can_have(*k))
            .collect();
        // Whom they listen to in some house.
        let house = &self.homes[dice.below(self.homes.len())].souls;
        let grown = house.iter().find(|s| s.trade.works())?;
        let person = PersonId(grown.id);
        (!open.is_empty()).then(|| Command::Inspire {
            person,
            work: *dice.pick(&open),
        })
    }

    /// `rival::presents`.
    fn presents(&self, belief: &Belief, character: &Character, asked: bool) -> Vec<Command> {
        let own = belief.of(God::Rival);
        let spends = i64::from(own.hand) * character.openhanded / 1000;
        let spends = spends.max(r::LEAST_GIFT);
        let most_grain = r::MOST_GRAIN.max(self.need * r::PRESENT_DAYS / 1_000_000);
        let most_silver = r::MOST_SILVER.max(self.heads() * r::SILVER_EACH);
        let tons = (spends / r::FAVOUR_PER_TONNE).min(most_grain) as u32;
        let pounds = (spends * r::POUNDS_PER_FAVOUR).min(most_silver) as u32;
        let mut presents = vec![Command::GiftMoney { pounds }];
        let full = self.market.band == StoreBand::Ample;
        // Nobody marvels at grain in a full store, unless they have just prayed.
        if !full || asked {
            presents.push(Command::GiftGrain { tons });
        }
        let poor = self.homes.iter().any(|h| h.short || h.workless);
        if poor && full && belief.open_stores == 0 {
            presents.push(Command::OpenStores { months: 3 });
        }
        let dry = matches!(self.waters.soil_band, SoilBand::Dry | SoilBand::Parched);
        if self.fields.stage == FieldStage::Growing && dry {
            presents.push(Command::Rain { mm: 40 });
        }
        presents
    }
}

/// Nothing the rival would do costs less than bread for a month.
const RIVALS_LEAST: Command = Command::GiftGrain { tons: 1 };

/// What comes first when the rival chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    Prayer,
    /// The player did something.
    Answer,
    Other,
}

struct Want {
    command: Command,
    score: u32,
    why: Why,
    causes: Vec<EventId>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Homeland;
    use crate::coarse::look::Unwatched;
    use crate::gods::WithGods;

    fn far(land: Homeland, seed: u64) -> Unwatched {
        Unwatched::founded_among(land, seed, WithGods::On)
    }

    #[test]
    fn as_many_believe_after_they_were_counted_and_drawn_again() {
        let mut dice = Dice::new(1, "moods", 0);
        for round in 0..2000 {
            let heads = 1 + dice.below(400);
            let (low, wide) = (dice.below(1000) as i32, 1 + dice.below(400) as i32);
            let held = |dice: &mut Dice| (low + dice.below(wide as usize) as i32).min(MAX);
            let held: Vec<i32> = (0..heads).map(|_| held(&mut dice)).collect();
            let believing = |h: &[i32]| h.iter().filter(|h| **h >= BELIEVES).count();
            let mood = Mood::of(&held, EventId(0));
            let share = mood.at_least(BELIEVES) * heads as f64;
            assert_eq!(share.round() as usize, believing(&held), "round {round}");
            let drawn = mood.drawn(heads);
            assert_eq!(believing(&drawn), believing(&held), "round {round}");
            assert!(drawn.iter().all(|h| (0..=MAX).contains(h)));
        }
    }

    #[test]
    fn a_bell_is_a_bell() {
        for (x, share) in [
            (0.0, 0.5),
            (1.0, 0.841_345),
            (-1.96, 0.024_998),
            (3.0, 0.998_65),
        ] {
            assert!((below(x) - share).abs() < 1e-5, "{x}");
            assert!((quantile(share) - x).abs() < 1e-3, "{x}");
        }
        let mut mood = Mood::new(400.0, 100.0, EventId(0));
        mood.go(0.5, WHOLLY, 0.5);
        // Half of them now hold 700, 50 apart.
        assert!((mood.mean() - 550.0).abs() < 0.1);
        assert!((mood.spread() - 169.6).abs() < 0.1, "{}", mood.spread());
    }

    /// Gate B1 for one far village: every bit of favour is told of.
    #[test]
    fn favour_is_what_was_given_less_what_was_paid() {
        for land in Homeland::ALL {
            let mut far = far(land, 4);
            let mut deeds = 0;
            for month in 0..40 * 12 {
                far.counts.step();
                let gift = Command::GiftGrain {
                    tons: 1 + month % 9,
                };
                let can = far.counts.belief().is_some_and(|b| {
                    let own = b.of(God::You);
                    !own.is_lost() && i64::from(own.hand) >= price(&gift)
                });
                let did = far.counts.act(God::You, gift, &[]);
                assert_eq!(did, can, "{land}, month {month}");
                deeds += i64::from(did);
                for god in God::ALL {
                    let hand = far.counts.belief().map_or(0, |b| b.of(god).hand);
                    assert_eq!(i64::from(hand), far.told_favour(god), "{land}, {god}");
                }
                assert_eq!(far.counts.audit(), Vec::<String>::new(), "{land}");
            }
            assert!(deeds > 20, "{land}: {deeds}");
        }
    }

    #[test]
    fn what_is_told_of_the_gods_has_causes_and_stays_thin() {
        for land in Homeland::ALL {
            let mut far = far(land, 5);
            far.counts.step_years(150);
            let log = &far.counts.log;
            let of_gods = |told: &Told| {
                use Told as T;
                matches!(
                    told,
                    T::Credited { .. }
                        | T::Gave { .. }
                        | T::Deed { .. }
                        | T::Forgotten { .. }
                        | T::ShrineBegun { .. }
                        | T::ShrineFinished { .. }
                        | T::ShrineWorn { .. }
                        | T::ShrineRuined { .. }
                )
            };
            let told = log.entries().iter().filter(|e| of_gods(&e.told));
            let told: Vec<_> = told.collect();
            for entry in &told {
                assert!(entry.causes().all(|c| log.get(c).is_some()));
                let by_you = matches!(entry.told, Told::Deed { god: God::You, .. });
                assert!(by_you || entry.causes().count() > 0, "{entry:?}");
            }
            assert!(told.len() <= 12 * 150, "{land}: {}", told.len());
        }
    }

    #[test]
    fn belief_takes_little_room() {
        let size = std::mem::size_of::<Belief>();
        println!(
            "{size} bytes, and {} of them for each god",
            std::mem::size_of::<OfGod>()
        );
        assert!(size <= 144);
    }
}
