//! Law 1: causality is data.
//!
//! Every event stores the ids of the events that caused it. Causes always have
//! smaller ids than their effect, so the graph is acyclic by construction.
//! Only the weather, the player and the founding itself may have no cause.

use serde::{Deserialize, Serialize};

use crate::clock::Tick;
use crate::commands::{Command, Mark};
use crate::customs::{CustomKind, Form, Lesson};
use crate::gods::{Feeling, God, Verdict};
use crate::homeland::Homeland;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::ledger::Food;
use crate::life::Choice;
use crate::people::Occupation;
use crate::tales::{About, Slot, TaleId};
use crate::works::WorkKind;
use crate::world::{Regime, RiverBand, SoilBand};

/// An event in the log of one of several lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Far {
    pub land: Homeland,
    pub event: EventId,
}

impl std::fmt::Display for Far {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.land, self.event)
    }
}

impl std::str::FromStr for Far {
    type Err = String;

    /// As `Display` prints it, `woods:e17`.
    fn from_str(s: &str) -> Result<Self, String> {
        let (land, event) = s.split_once(':').ok_or("expected land:event")?;
        Ok(Self {
            land: land.parse()?,
            event: event.parse().map_err(|_| "expected land:event")?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub id: EventId,
    pub tick: Tick,
    pub kind: EventKind,
    /// Direct causes, most important first.
    pub causes: Vec<EventId>,
    /// People this happened to.
    pub people: Vec<PersonId>,
    pub household: Option<HouseholdId>,
    /// Produced by an aggregate model rather than individual simulation.
    pub approximate: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeathReason {
    /// Health destroyed by hunger.
    Starvation,
    /// Weakened by hunger, then taken by something a well-fed person survives.
    Weakness,
    OldAge,
    /// The background risk everybody runs: accident, childbirth, disease.
    Misfortune,
    /// A fever the player sent, or the weakness it left.
    Fever,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LeaveReason {
    Hunger,
    NoWork,
    /// The player decided it for one of them.
    OwnWill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArriveReason {
    /// Drawn by a full granary.
    Plenty,
    /// Drawn by unworked land or good wages.
    Work,
    /// Sent by the player.
    Sent,
}

/// Where food comes from that is not sown. Which of them a village has is up to
/// its homeland.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FoodSource {
    Game,
    /// Nuts, berries and wild honey.
    Nuts,
    Fish,
    Herd,
    Dates,
}

impl FoodSource {
    pub const ALL: [Self; 5] = [Self::Game, Self::Nuts, Self::Fish, Self::Herd, Self::Dates];

    /// The ledger account through which it enters the store.
    pub fn account(self) -> Food {
        match self {
            Self::Game => Food::Hunted,
            Self::Nuts => Food::Gathered,
            Self::Fish => Food::Fished,
            Self::Herd => Food::Slaughtered,
            Self::Dates => Food::Dates,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StockBand {
    Scarce,
    Plenty,
}

/// What happened. Quantities are in the ledger's units.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum EventKind {
    // Roots.
    Founding,
    Command(Command),

    // Weather.
    /// The regime that now drives rainfall. A root unless a command forces it.
    WeatherTurned {
        regime: Regime,
    },
    /// A day of rain heavy enough to matter. A root in a dry regime.
    HeavyRain {
        um: i64,
    },

    // Hydrology.
    SoilTurned {
        band: SoilBand,
        permille: i32,
    },
    RiverTurned {
        band: RiverBand,
        level_mm: i32,
    },

    // Agriculture.
    FieldsSown {
        ha: i32,
        of_ha: i32,
    },
    /// `per_ha_permille` is yield relative to a perfect season.
    HarvestDone {
        grams: i64,
        lost_grams: i64,
        per_ha_permille: i32,
    },

    // Food economy.
    /// The granary will not last until the next harvest.
    GranaryLow {
        days: i32,
    },
    GranaryEmpty,
    GranaryRecovered {
        days: i32,
    },
    PriceRose {
        from: i64,
        to: i64,
    },
    PriceFell {
        from: i64,
        to: i64,
    },
    /// A household can no longer get enough food. `permille` of need obtained.
    HouseholdShort {
        permille: i32,
    },
    HouseholdFed,
    /// A household's work no longer pays for its food.
    WorkScarce,
    WorkReturned,

    // People.
    WentHungry,
    HungerEnded,
    Weakened,
    Regained,

    // Demography.
    Born,
    CameOfAge {
        occupation: Occupation,
    },
    Retired,
    Married,
    /// Orphans or widowed elders move in with another household.
    TakenIn,
    Died {
        reason: DeathReason,
        age: i32,
    },

    // Migration. People keep their id and history.
    Left {
        reason: LeaveReason,
    },
    Arrived {
        reason: ArriveReason,
    },
    Returned {
        reason: ArriveReason,
    },

    // Livings besides the fields.
    /// What a season's work brought into the store. `permille` is the share of a
    /// perfect season for what ripens, of a full stock for what is still there
    /// of animals.
    FoodWon {
        source: FoodSource,
        grams: i64,
        permille: i32,
    },
    /// Game, fish or herd fell below what the land can carry, or recovered.
    StockTurned {
        source: FoodSource,
        band: StockBand,
        permille: i32,
    },
    /// Traders sold grain to the village.
    CaravanCame {
        grams: i64,
        pence: i64,
    },
    /// The lasting frost set in, so many days later than usual.
    WinterCame {
        days_late: i32,
    },
    WinterEnded {
        days_late: i32,
    },

    /// What people lived through made them do something differently.
    CustomChanged {
        kind: CustomKind,
        from: Form,
        to: Form,
        /// What counted most, and in how many years it was lived through.
        lesson: Lesson,
        years: i32,
    },

    // Between lands. The event a field names is in the log of the land named with
    // it, and is a cause of this one: see `far_cause`.
    /// Food went out to be sold. `wages` in pence went to its drivers.
    CaravanSent {
        to: Homeland,
        grams: i64,
        wages: i64,
        /// Why food was dear there.
        called_by: EventId,
    },
    /// A caravan from another land sold what was still wanted.
    CaravanSold {
        from: Homeland,
        grams: i64,
        pence: i64,
        sent: EventId,
    },
    /// It came back with the money and `grams` that nobody bought.
    CaravanHome {
        from: Homeland,
        grams: i64,
        pence: i64,
        sold: EventId,
    },
    /// Those who left took the road to another land.
    SetOut {
        to: Homeland,
        /// What filled the store there.
        called_by: EventId,
    },
    /// They came over the road and stay, for the first time or again.
    Settled {
        from: Homeland,
        set_out: EventId,
    },
    /// They came over the road and found no place. Strangers go back, and are not
    /// in this land's register: `heads` counts them. Its own people go beyond the map.
    TurnedAway {
        from: Homeland,
        heads: i32,
        set_out: EventId,
    },
    /// Newcomers keep to a custom of the land they are from.
    WayShown {
        from: Homeland,
        form: Form,
        /// What set that custom there.
        kept: EventId,
    },

    // What the player's powers bring.
    /// How many of the households that were sent found a place.
    SettlersCame {
        households: i32,
        of: i32,
    },
    FellIll,
    /// The fever is over for this person, and they are not in danger any more.
    Recovered,

    // What a village builds. `nth` counts works of one kind from 0.
    /// Somebody wants the village to build this.
    IdeaCame {
        work: WorkKind,
    },
    /// The village took it up. Names whose idea it was.
    WorkBegun {
        work: WorkKind,
        nth: u32,
        /// Paid at once for stone and iron from beyond the map.
        pence: i64,
    },
    WorkFinished {
        work: WorkKind,
        nth: u32,
        /// Since it was begun.
        days: i32,
    },
    /// For want of upkeep it gives less than it did.
    WorkWorn {
        work: WorkKind,
        nth: u32,
    },
    WorkMended {
        work: WorkKind,
        nth: u32,
    },
    WorkRuined {
        work: WorkKind,
        nth: u32,
    },

    // Fire.
    /// Sent by the player, or out of a storm.
    LightningStruck {
        mark: Mark,
    },
    /// The household's home. They live on with the neighbours until it is rebuilt.
    HouseBurned,
    HouseRebuilt,
    /// Part of the common store was lost in a fire.
    StoreBurned {
        grams: i64,
    },
    /// The player gave them back their health.
    Healed,

    // Gods. Only in a world that has them, see [`crate::gods`]. An event with
    // `favour` moves exactly that much, and nothing else moves any.
    /// A god came with the founders, and with some favour.
    GodCame {
        god: God,
        favour: i64,
    },
    /// Favour out: what a power cost. Its cause is the `Command` or `RivalDeed`.
    PowerPaid {
        god: God,
        favour: i64,
    },
    /// A power that a god had too little favour for. Nothing came of it. A root if
    /// it was the player's.
    PowerRefused {
        god: God,
        command: Command,
        price: i64,
        held: i64,
    },
    /// The rival used a power. What it brings cites this, as it cites the `Command`
    /// of the player. Its causes are what moved the rival, and never none.
    RivalDeed(Command),
    /// Favour in: `heads` people prayed. Of the whole village at most one a week and
    /// god, or the log would hold little else.
    Prayed {
        god: God,
        heads: i32,
        favour: i64,
    },
    /// Favour in: `heads` people gave thanks. The first cause is what for.
    Thanked {
        god: God,
        heads: i32,
        favour: i64,
    },
    /// Favour in: a household gave of its own food.
    OfferingMade {
        god: God,
        grams: i64,
        favour: i64,
    },
    /// People hold that this god is behind `what`, which is also the first cause.
    /// Those named in the event, or if nobody is the whole village.
    Credited {
        what: EventId,
        god: God,
        verdict: Verdict,
        /// Whether it is so, by the log. No person knows this.
        right: bool,
    },
    /// Somebody's trust or fear, whichever it was, grew to belief.
    CameToBelieve {
        god: God,
        feeling: Feeling,
    },
    /// Somebody turned away from this god, and neither trusts nor fears it enough.
    LostFaith {
        god: God,
    },
    /// How the village as a whole holds with a god has moved since it was last told.
    /// Means over all residents, permille.
    VillageFaithTurned {
        god: God,
        trust: i32,
        fear: i32,
        believers: i32,
    },
    /// `shrine` is the index in [`crate::gods::Gods::shrines`].
    ShrineBegun {
        shrine: u32,
        god: God,
        built_of: Feeling,
    },
    ShrineFinished {
        shrine: u32,
        god: God,
        built_of: Feeling,
        /// Since it was begun.
        days: i32,
    },
    /// Hardly anybody comes, and it shows.
    ShrineWorn {
        shrine: u32,
        god: God,
        built_of: Feeling,
    },
    ShrineRuined {
        shrine: u32,
        god: God,
        built_of: Feeling,
    },
    /// The village feasted for a god, on food from the common store.
    FeastHeld {
        god: God,
        heads: i32,
        grams: i64,
        /// Where, if a shrine of that god stands.
        shrine: Option<u32>,
    },
    /// Nobody has believed in this god for a year, in any land. It has lost.
    GodForgotten {
        god: God,
    },

    // Between people. The first in `people` is who acts or feels, the second who it
    // is about. Food is asked for and given on behalf of whole households: the event
    // is about the one in need.
    /// A house shared what is in its pantry with one that could not get enough.
    FoodShared {
        grams: i64,
    },
    FoodRefused,
    /// Who lost their house in a fire sleeps under another roof.
    Sheltered,
    Befriended,
    /// `returned` if both did.
    FellInLove {
        returned: bool,
    },
    /// The first will not forgive the second.
    FellOut,
    /// The house of the first will have nothing to do with that of the second.
    FeudBegan {
        with: HouseholdId,
    },
    /// The first carries on what the one before them left.
    FeudTakenUp {
        with: HouseholdId,
    },
    FeudEnded {
        with: HouseholdId,
        by: FeudEnd,
    },
    /// The first would have spoken for it, but the village listened to the second.
    IdeaPassedOver {
        work: WorkKind,
    },

    // Stories. Only in a world with myths, see [`crate::tales`]. `tale` is the
    // telling that this event made, or that it is about.
    /// The village began to tell of something it lived through, the first cause.
    TaleBorn {
        tale: TaleId,
    },
    /// A story of something that never was, to explain the first cause.
    TaleMadeUp {
        tale: TaleId,
    },
    /// People from another land brought a story. The first cause is their coming.
    TaleHeard {
        tale: TaleId,
        from: Homeland,
        /// What made the telling they knew.
        told: EventId,
    },
    /// The first cause is the telling before, the next what made this possible.
    TaleChanged {
        tale: TaleId,
        slot: Slot,
    },
    /// Two stories of one thing ran together. The causes are the tellings before.
    TalesMerged {
        tale: TaleId,
    },
    /// Most know it and it is told at a shrine: children are brought up on it.
    TaleTaught {
        tale: TaleId,
    },
    TeachingRenewed {
        tale: TaleId,
    },
    /// The same, of a story that others teach with another god or lesson.
    TeachingSplit {
        tale: TaleId,
        from: Homeland,
        /// What made theirs a teaching.
        taught: EventId,
    },
    TaleForgotten {
        tale: TaleId,
    },
    /// People came upon something old and made out what had happened there.
    RuinFound {
        find: Find,
        read_as: About,
        /// Whether it is so, by the log. No person knows this.
        right: bool,
    },

    // One life, see [`crate::life`]. The first in `people` is whose it is.
    LifeTaken,
    LifeLeft,
    /// The second in `people` has died, and the first is lived on in.
    LifeHandedOn {
        by: crate::life::HeirBy,
    },
    /// Nobody was left for the player to live on in.
    LineEnded,
    Chosen {
        choice: Choice,
    },
    /// The two spent an evening together because the first had chosen to.
    KeptCompany,
    /// A command of which nothing can come here. A root.
    CommandRefused {
        command: Command,
        why: Refusal,
    },
    /// The first dreamt how it was, but the village went by what the second says.
    DreamPassedOver {
        tale: TaleId,
        slot: Slot,
    },

    // More of one life, see [`crate::life`].
    /// What the first in `people` said to what the second had chosen to ask of them.
    Answered {
        choice: Choice,
        yes: bool,
        reason: Reason,
    },
    /// Somebody changed their trade.
    TradeTaken {
        from: Occupation,
        to: Occupation,
    },

    /// People would have done otherwise after so many years of this lesson, but for what
    /// their children are taught or somebody had asked, which is the cause.
    CustomKept {
        form: Form,
        lesson: Lesson,
        years: i32,
    },
}

/// What is left of something that ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Find {
    /// By its place in [`crate::works::Works::built`].
    Work(u32),
    /// By its index in [`crate::gods::Gods::shrines`].
    Shrine(u32),
}

/// What weighed most in an answer, of the things that decided it. What it points at
/// is among the causes of the `Answered`, where there is one event to point at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    /// Nothing about them or between the two spoke for it: the odds of asking anybody
    /// for this, and luck. Rare.
    Unmoved,
    /// The two have nothing to do with each other.
    Stranger,
    /// Their house has under two months of food, its silver counted.
    LarderLow,
    /// Their house and the village have plenty.
    LarderFull,
    /// It helps their trade, or a need that they lived through.
    Gain,
    /// It would take work from their house, which has too little.
    TakesWork,
    /// Somebody of their house died within the year.
    Grief,
    /// There is a child under one in their house.
    Newborn,
    /// The house of who asks fed theirs.
    Helped,
    /// The house of who asks turned theirs away.
    TurnedThemAway,
    Old,
    Young,
    /// Their houses are at feud.
    Feud,
    Likes,
    Dislikes,
    /// They love somebody else.
    LovesAnother,
    Proud,
    Generous,
    /// Too many follow that trade already.
    NoRoom,
    /// Who asks is well thought of.
    Regarded,
    /// Who asks is thought little of.
    LittleRegard,
    AskedAgain,
    Restless,
    /// Their house goes short or without work.
    Trouble,
    /// One of the two had made it clear they would not have the other.
    Refused,
    /// One of the two is promised to somebody else.
    Promised,
    TooStubborn,
    /// Somebody of their house has decided that they all stay.
    HouseStays,
}

/// Why nothing can come of a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    /// The world was founded without myths.
    NoMyths,
    /// Nobody grown of that number lives here.
    NobodyThere,
    /// That story, as it was, is not told here today.
    NotTold,
    /// It is told so already.
    AlreadySo,
    /// Only somebody who lives here and is grown can be lived in.
    NobodyToLive,
    /// One life at a time.
    Living,
    /// The player gave this life up for good by using a power.
    GivenUp,
    /// Nobody is lived in.
    NotLiving,
    /// Who is lived in has left the village.
    FarAway,
    /// Things are decided on one evening a season.
    NoEvening,
    /// The evening is too short for it.
    TooLate,
    /// Nobody who stands there, and nothing that happened, raises the question.
    NotNow,
    /// The same was decided within a year.
    DecidedLately,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeudEnd {
    /// Two of these houses married.
    Marriage,
    /// Both went hungry, or lost their homes, at the same time.
    Hardship,
    /// One helped the other in need.
    Gift,
    /// Nobody of one of the houses is left in the village.
    HouseEnded,
    /// One forgave, and the other agreed.
    Forgiven,
}

impl EventKind {
    /// Kinds that may stand without a cause.
    pub fn may_be_root(&self) -> bool {
        matches!(
            self,
            Self::Founding
                | Self::Command(_)
                | Self::PowerRefused { god: God::You, .. }
                | Self::CommandRefused { .. }
                | Self::WeatherTurned { .. }
                | Self::HeavyRain { .. }
        )
    }

    /// The favour this moved, and whose: more than nothing if the god got it, less if
    /// it paid.
    pub fn favour(&self) -> Option<(God, i64)> {
        match self {
            Self::GodCame { god, favour }
            | Self::Prayed { god, favour, .. }
            | Self::Thanked { god, favour, .. }
            | Self::OfferingMade { god, favour, .. } => Some((*god, *favour)),
            Self::PowerPaid { god, favour } => Some((*god, -favour)),
            _ => None,
        }
    }

    /// The power that was used, and by which god. A refused one is no deed, nor is it
    /// one to live somebody's life.
    pub fn deed(&self) -> Option<(God, Command)> {
        match self {
            Self::Command(Command::Live { .. } | Command::Choose { .. } | Command::LeaveLife) => {
                None
            }
            Self::Command(command) => Some((God::You, *command)),
            Self::RivalDeed(command) => Some((God::Rival, *command)),
            _ => None,
        }
    }

    /// The cause that lies in another land, if there is one.
    pub fn far_cause(&self) -> Option<Far> {
        let (land, event) = match self {
            Self::CaravanSent { to, called_by, .. } | Self::SetOut { to, called_by } => {
                (*to, *called_by)
            }
            Self::CaravanSold { from, sent, .. } => (*from, *sent),
            Self::CaravanHome { from, sold, .. } => (*from, *sold),
            Self::Settled { from, set_out } | Self::TurnedAway { from, set_out, .. } => {
                (*from, *set_out)
            }
            Self::WayShown { from, kept, .. } => (*from, *kept),
            Self::TaleHeard { from, told, .. } => (*from, *told),
            Self::TeachingSplit { from, taught, .. } => (*from, *taught),
            _ => return None,
        };
        Some(Far { land, event })
    }

    /// Weather, the player and the rival: what gate G6 calls an ultimate cause.
    pub fn is_outside_force(&self) -> bool {
        matches!(
            self,
            Self::Command(_)
                | Self::RivalDeed(_)
                | Self::PowerRefused { god: God::You, .. }
                | Self::CommandRefused { .. }
                | Self::WeatherTurned { .. }
                | Self::HeavyRain { .. }
        )
    }

    /// Whether a chain of causes that looks for an end stops here. What moved the
    /// rival is in the log, but the choice was its own.
    pub(crate) fn ends_chain(&self, is_end: fn(&Self) -> bool, has_causes: bool) -> bool {
        is_end(self) && (!has_causes || matches!(self, Self::RivalDeed(_)))
    }
}

/// One line of a `why` answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WhyStep {
    pub event: EventId,
    pub depth: usize,
    /// Already explained higher up, so its causes are not repeated.
    pub repeated: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EventLog {
    events: Vec<Event>,
    /// Hash chain over every event, so hashing the world never rereads the log.
    chain: [u8; 32],
    #[serde(skip)]
    by_person: Vec<Vec<EventId>>,
}

impl EventLog {
    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Event> {
        self.events.iter()
    }

    pub fn get(&self, id: EventId) -> Option<&Event> {
        self.events.get(id.index())
    }

    pub fn chain(&self) -> [u8; 32] {
        self.chain
    }

    /// Everything that ever happened to one person, oldest first.
    pub fn history(&self, person: PersonId) -> &[EventId] {
        self.by_person
            .get(person.index())
            .map_or(&[], Vec::as_slice)
    }

    /// Append an event. Duplicate causes are dropped; a missing or impossible
    /// cause is a bug in the calling system and panics.
    pub(crate) fn push(
        &mut self,
        tick: Tick,
        kind: EventKind,
        causes: &[EventId],
        people: &[PersonId],
        household: Option<HouseholdId>,
        approximate: bool,
    ) -> EventId {
        let id = EventId(self.events.len() as u32);
        let mut unique: Vec<EventId> = Vec::with_capacity(causes.len());
        for cause in causes {
            assert!(
                *cause < id,
                "{kind:?} caused by {cause}, which has not happened"
            );
            if !unique.contains(cause) {
                unique.push(*cause);
            }
        }
        assert!(
            !unique.is_empty() || kind.may_be_root() || kind.far_cause().is_some(),
            "{kind:?} at {tick} has no cause"
        );
        let event = Event {
            id,
            tick,
            kind,
            causes: unique,
            people: people.to_vec(),
            household,
            approximate,
        };
        let bytes = postcard::to_stdvec(&event).expect("events serialise");
        let mut h = blake3::Hasher::new();
        h.update(&self.chain);
        h.update(&bytes);
        self.chain = *h.finalize().as_bytes();
        self.index(&event);
        self.events.push(event);
        id
    }

    fn index(&mut self, event: &Event) {
        for p in &event.people {
            if self.by_person.len() <= p.index() {
                self.by_person.resize(p.index() + 1, Vec::new());
            }
            self.by_person[p.index()].push(event.id);
        }
    }

    /// Rebuild what serde skipped. Must follow every deserialisation.
    pub(crate) fn rebuild_index(&mut self) {
        self.by_person.clear();
        let events = std::mem::take(&mut self.events);
        for e in &events {
            self.index(e);
        }
        self.events = events;
    }

    /// Why did this happen? The full cause graph, depth first, effect first.
    /// Every event is expanded once.
    pub fn why(&self, id: EventId) -> Vec<WhyStep> {
        let mut steps = Vec::new();
        let mut seen = vec![false; id.index() + 1];
        let mut stack = vec![(id, 0)];
        while let Some((id, depth)) = stack.pop() {
            let Some(event) = self.get(id) else { continue };
            let repeated = std::mem::replace(&mut seen[id.index()], true);
            steps.push(WhyStep {
                event: id,
                depth,
                repeated,
            });
            if !repeated {
                stack.extend(event.causes.iter().rev().map(|c| (*c, depth + 1)));
            }
        }
        steps
    }

    /// The chain from `id` back to weather or a player command, effect first.
    /// At each step it follows the most important cause, which is listed first,
    /// that leads there. `None` if no cause does.
    pub fn chain_to_outside_force(&self, id: EventId) -> Option<Vec<EventId>> {
        self.chain_to(id, EventKind::is_outside_force)
    }

    /// The same for a custom: back to weather or a command or, if there is no
    /// such chain, to the founding, which chose the land.
    pub fn chain_to_origin(&self, id: EventId) -> Option<Vec<EventId>> {
        self.chain_to_outside_force(id)
            .or_else(|| self.chain_to(id, |k| *k == EventKind::Founding))
    }

    fn chain_to(&self, id: EventId, is_end: fn(&EventKind) -> bool) -> Option<Vec<EventId>> {
        let start = self.get(id)?;
        let mut seen = vec![false; id.index() + 1];
        // The chain so far, and which of its causes each link tries next.
        let mut chain = vec![(start, 0)];
        while let Some((event, next)) = chain.last_mut() {
            if event.kind.ends_chain(is_end, !event.causes.is_empty()) {
                return Some(chain.iter().map(|(e, _)| e.id).collect());
            }
            let Some(cause) = event.causes.get(*next) else {
                chain.pop();
                continue;
            };
            *next += 1;
            if !std::mem::replace(&mut seen[cause.index()], true) {
                chain.push((self.get(*cause)?, 0));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(kinds: &[(EventKind, &[u32])]) -> EventLog {
        let mut log = EventLog::default();
        for (kind, causes) in kinds {
            let causes: Vec<_> = causes.iter().map(|c| EventId(*c)).collect();
            log.push(0, kind.clone(), &causes, &[PersonId(1)], None, false);
        }
        log
    }

    fn famine() -> EventLog {
        log(&[
            (EventKind::Founding, &[]),
            (
                EventKind::WeatherTurned {
                    regime: Regime::Drought,
                },
                &[],
            ),
            (EventKind::GranaryEmpty, &[1, 0]),
            (EventKind::WentHungry, &[2]),
            (EventKind::Weakened, &[3, 2]),
        ])
    }

    #[test]
    fn why_walks_to_the_weather() {
        let log = famine();
        let ids: Vec<_> = log
            .why(EventId(4))
            .iter()
            .map(|s| (s.event.0, s.depth))
            .collect();
        assert_eq!(ids, [(4, 0), (3, 1), (2, 2), (1, 3), (0, 3), (2, 1)]);
        let chain = log.chain_to_outside_force(EventId(4)).unwrap();
        assert_eq!(
            chain,
            [4, 3, 2, 1].map(EventId),
            "the first cause, not a shortcut"
        );
        assert!(log.chain_to_outside_force(EventId(0)).is_none());
    }

    #[test]
    fn index_survives_rebuild_and_chain_depends_on_content() {
        let mut a = famine();
        let before = a.history(PersonId(1)).to_vec();
        assert_eq!(before.len(), 5);
        a.rebuild_index();
        assert_eq!(a.history(PersonId(1)), before);
        assert_ne!(a.chain(), log(&[(EventKind::Founding, &[])]).chain());
    }

    #[test]
    #[should_panic(expected = "has no cause")]
    fn an_unexplained_death_is_a_bug() {
        log(&[(EventKind::GranaryEmpty, &[])]);
    }
}
