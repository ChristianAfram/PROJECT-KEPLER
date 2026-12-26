//! Customs as data: what a people holds to, since when and because of what.
//!
//! A custom is one [`Form`] of a [`CustomKind`]. The numbers a form stands for
//! are here and nowhere else; the systems read them and ask neither for the form
//! nor for the homeland. Every homeland is founded with [`FOUNDERS`], whose
//! numbers are those the systems were first written with. How customs change is
//! up to `systems::customs`.

use serde::{Deserialize, Serialize};

use crate::clock::Tick;
use crate::ids::EventId;

/// Whether what people live through changes their customs. Chosen at the founding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tradition {
    #[default]
    Living,
    /// Customs stay as the founders had them.
    Fixed,
}

impl std::fmt::Display for Tradition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Living => "living",
            Self::Fixed => "fixed",
        })
    }
}

impl std::str::FromStr for Tradition {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "living" => Ok(Self::Living),
            "fixed" => Ok(Self::Fixed),
            _ => Err("expected living or fixed".into()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CustomKind {
    /// Who gets what when food is scarce.
    Sharing,
    /// How much the village keeps before it sells, and buys to have in hand.
    Stores,
    /// How large a household grows before the young move out.
    Hearth,
    Newcomers,
    /// When people rest and come together.
    Rest,
    /// How much of a wild stock or herd is left alone.
    Sparing,
}

impl CustomKind {
    pub const ALL: [Self; 6] = [
        Self::Sharing,
        Self::Stores,
        Self::Hearth,
        Self::Newcomers,
        Self::Rest,
        Self::Sparing,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Sharing => "sharing",
            Self::Stores => "stores",
            Self::Hearth => "hearth",
            Self::Newcomers => "newcomers",
            Self::Rest => "rest",
            Self::Sparing => "sparing",
        }
    }
}

/// All forms of all kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Form {
    HandsFirst,
    ByPurse,
    PoorHelped,
    ByHead,

    SoldSoon,
    SomeSpare,
    DeepStores,
    TwoHarvests,

    OwnHearth,
    UnderOneRoof,
    GreatHouse,

    KinOnly,
    Welcome,
    SentFor,

    WeeklyDay,
    MiddayRest,
    Fireside,
    Feast,

    TakesFreely,
    SparesSome,
    SparesMuch,
}

/// What every people starts from, in the order of `CustomKind::ALL`.
pub const FOUNDERS: [Form; 6] = [
    Form::ByPurse,
    Form::SomeSpare,
    Form::OwnHearth,
    Form::Welcome,
    Form::WeeklyDay,
    Form::SparesSome,
];

impl Form {
    pub fn kind(self) -> CustomKind {
        match self {
            Self::HandsFirst | Self::ByPurse | Self::PoorHelped | Self::ByHead => {
                CustomKind::Sharing
            }
            Self::SoldSoon | Self::SomeSpare | Self::DeepStores | Self::TwoHarvests => {
                CustomKind::Stores
            }
            Self::OwnHearth | Self::UnderOneRoof | Self::GreatHouse => CustomKind::Hearth,
            Self::KinOnly | Self::Welcome | Self::SentFor => CustomKind::Newcomers,
            Self::WeeklyDay | Self::MiddayRest | Self::Fireside | Self::Feast => CustomKind::Rest,
            Self::TakesFreely | Self::SparesSome | Self::SparesMuch => CustomKind::Sparing,
        }
    }

    /// What people do, to follow "the village" or stand alone.
    pub fn practice(self) -> &'static str {
        match self {
            Self::HandsFirst => {
                "gives the old and the orphaned no more than the other poor when food is scarce"
            }
            Self::ByPurse => "sells its scarce food to those who can pay and gives the poor half",
            Self::PoorHelped => {
                "feeds the poor nearly as well as those who can pay when food is scarce"
            }
            Self::ByHead => "shares its store by head",
            Self::SoldSoon => "sells what it does not need within fifteen months",
            Self::SomeSpare => "sells only what would last beyond twenty months",
            Self::DeepStores => "keeps two years of food before it sells any",
            Self::TwoHarvests => "keeps two and a half years of food before it sells any",
            Self::OwnHearth => "gives every young couple a house of its own",
            Self::UnderOneRoof => {
                "keeps young couples under their parents' roof, up to eight people"
            }
            Self::GreatHouse => "lives in great houses of up to twelve people",
            Self::KinOnly => "turns strangers away and takes back only its own",
            Self::Welcome => "lets newcomers settle as they come",
            Self::SentFor => "sends for settlers",
            Self::WeeklyDay => "rests every seventh day",
            Self::MiddayRest => "rests through the midday heat and works into the evening",
            Self::Fireside => "stops work early in the frost and gathers by the fire",
            Self::Feast => "feasts for three days when the year's food is in",
            Self::TakesFreely => "takes mothers and young too from the wild and the herds",
            Self::SparesSome => "leaves the wild and the herds what they need to come back",
            Self::SparesMuch => "leaves more of the wild and the herds alone",
        }
    }

    /// The same of a time that is over.
    pub fn practised(self) -> &'static str {
        match self {
            Self::HandsFirst => {
                "gave the old and the orphaned no more than the other poor when food was scarce"
            }
            Self::ByPurse => "sold its scarce food to those who could pay and gave the poor half",
            Self::PoorHelped => {
                "fed the poor nearly as well as those who could pay when food was scarce"
            }
            Self::ByHead => "shared its store by head",
            Self::SoldSoon => "sold what it did not need within fifteen months",
            Self::SomeSpare => "sold only what would last beyond twenty months",
            Self::DeepStores => "kept two years of food before it sold any",
            Self::TwoHarvests => "kept two and a half years of food before it sold any",
            Self::OwnHearth => "gave every young couple a house of its own",
            Self::UnderOneRoof => {
                "kept young couples under their parents' roof, up to eight people"
            }
            Self::GreatHouse => "lived in great houses of up to twelve people",
            Self::KinOnly => "turned strangers away and took back only its own",
            Self::Welcome => "let newcomers settle as they came",
            Self::SentFor => "sent for settlers",
            Self::WeeklyDay => "rested every seventh day",
            Self::MiddayRest => "rested through the midday heat and worked into the evening",
            Self::Fireside => "stopped work early in the frost and gathered by the fire",
            Self::Feast => "feasted for three days when the year's food was in",
            Self::TakesFreely => "took mothers and young too from the wild and the herds",
            Self::SparesSome => "left the wild and the herds what they needed to come back",
            Self::SparesMuch => "left more of the wild and the herds alone",
        }
    }
}

/// One custom in force.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Custom {
    pub form: Form,
    pub since: Tick,
    /// The `CustomChanged` that set it, or the founding.
    pub event: EventId,
}

/// Something lived through that can speak for or against a custom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lesson {
    StoreLow,
    StoreEmpty,
    /// The store ran low because many had come.
    Crowded,
    /// A store run low was filled again.
    Refilled,
    /// So much food that its price fell below normal.
    Glut,
    HungerKilled,
    /// It did although the wild or the herds were plentiful.
    HungerAmidPlenty,
    LeftHungry,
    LeftWorkless,
    /// Orphans or old people were left alone.
    LeftAlone,
    Heat,
    Frost,
    StockScarce,
    /// Newcomers from another land kept to a way of their own.
    Shown,
    /// Two in three or more thanked a god for something, or blamed one.
    Blessed,
    Dreaded,
    /// Children were brought up on a story that says so.
    Taught,
    /// Somebody spoke for a way, and was listened to.
    Urged,
}

impl Lesson {
    pub(crate) const COUNT: usize = Self::Urged as usize + 1;

    /// To follow "after two years" or "after a year".
    pub fn lived(self) -> &'static str {
        match self {
            Self::StoreLow => "in which the store ran low",
            Self::StoreEmpty => "in which the store ran bare",
            Self::Crowded => "in which many had come and the store ran low",
            Self::Refilled => "in which a low store was filled again",
            Self::Glut => "with more food than anyone would buy",
            Self::HungerKilled => "in which hunger killed",
            Self::HungerAmidPlenty => "in which people starved beside plenty of animals",
            Self::LeftHungry => "in which people left hungry",
            Self::LeftWorkless => "in which people left for want of work",
            Self::LeftAlone => "in which orphans or old people were left alone",
            Self::Heat => "of great heat",
            Self::Frost => "of hard frost",
            Self::StockScarce => "in which the animals grew scarce",
            Self::Shown => "in which newcomers showed another way",
            Self::Blessed => "in which most thanked a god",
            Self::Dreaded => "in which most blamed a god",
            Self::Taught => "in which children learnt it from an old story",
            Self::Urged => "in which somebody spoke for another way",
        }
    }
}

/// One lesson of one year. A year teaches the same thing only once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    pub lesson: Lesson,
    pub tick: Tick,
    pub event: EventId,
    /// What else it took: the land for its climate, the haul that showed plenty.
    pub with: Option<EventId>,
}

/// Written by the customs system.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Customs {
    pub tradition: Tradition,
    /// In the order of `CustomKind::ALL`.
    pub held: [Custom; 6],
    /// What people remember, oldest first.
    pub memories: Vec<Memory>,
    /// Events of the log already taken in.
    pub(crate) heard: usize,
}

/// Free grain for who cannot pay, up to this share of need, permille.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Relief {
    /// To households with a worker, while the store is ample and while it is not.
    pub ample: i64,
    pub scarce: i64,
    /// To households without one, while the store is not ample.
    pub workerless: i64,
}

impl Customs {
    pub(crate) fn founded(tradition: Tradition, founding: EventId) -> Self {
        let held = FOUNDERS.map(|form| Custom {
            form,
            since: 0,
            event: founding,
        });
        Self {
            tradition,
            held,
            memories: Vec::new(),
            heard: 0,
        }
    }

    pub fn get(&self, kind: CustomKind) -> &Custom {
        &self.held[kind as usize]
    }

    pub fn form(&self, kind: CustomKind) -> Form {
        self.get(kind).form
    }

    pub fn forms(&self) -> [Form; 6] {
        self.held.map(|c| c.form)
    }

    /// The event that set this custom, unless it is the founders' way. For what
    /// happens only because people do not do as the founders did.
    pub(crate) fn departure(&self, kind: CustomKind) -> Option<EventId> {
        let custom = self.get(kind);
        (custom.form != FOUNDERS[kind as usize]).then_some(custom.event)
    }

    // ---- the numbers -------------------------------------------------------

    pub(crate) fn relief(&self) -> Relief {
        let (ample, scarce, workerless) = match self.form(CustomKind::Sharing) {
            Form::HandsFirst => (900, 500, 500),
            Form::PoorHelped => (900, 860, 1000),
            Form::ByHead => (1000, 1000, 1000),
            _ => (900, 500, 1000),
        };
        Relief {
            ample,
            scarce,
            workerless,
        }
    }

    /// Days of need the village keeps before it sells.
    pub(crate) fn sell_above_days(&self) -> i64 {
        match self.form(CustomKind::Stores) {
            Form::SoldSoon => 450,
            Form::DeepStores => 750,
            Form::TwoHarvests => 900,
            _ => 600,
        }
    }

    /// Days beyond the next haul for which it buys from caravans.
    pub(crate) fn spare_days(&self) -> i64 {
        match self.form(CustomKind::Stores) {
            Form::SoldSoon => 15,
            Form::DeepStores => 70,
            Form::TwoHarvests => 90,
            _ => 30,
        }
    }

    /// Most people in a house that a young couple still joins.
    pub(crate) fn roof(&self) -> usize {
        match self.form(CustomKind::Hearth) {
            Form::UnderOneRoof => 8,
            Form::GreatHouse => 12,
            _ => 0,
        }
    }

    /// Chance that someone settles, percent of what plenty and work make it.
    pub(crate) fn welcome_percent(&self) -> i64 {
        match self.form(CustomKind::Newcomers) {
            Form::SentFor => 140,
            _ => 100,
        }
    }

    pub(crate) fn takes_strangers(&self) -> bool {
        self.form(CustomKind::Newcomers) != Form::KinOnly
    }

    /// Share of a full stock that is left alone, where the founders left `share`.
    pub(crate) fn spared(&self, share: f64) -> f64 {
        match self.form(CustomKind::Sparing) {
            Form::TakesFreely => share * 0.6,
            Form::SparesMuch => share + (1.0 - share) * 0.2,
            _ => share,
        }
    }

    /// Factor on what an hour brings in: who takes mothers and young finds more.
    pub(crate) fn easy_take(&self) -> f64 {
        match self.form(CustomKind::Sparing) {
            Form::TakesFreely => 1.3,
            _ => 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn founders_hold_one_form_of_every_kind_with_the_first_numbers() {
        for (kind, form) in CustomKind::ALL.into_iter().zip(FOUNDERS) {
            assert_eq!(form.kind(), kind);
            assert_eq!(CustomKind::ALL[kind as usize], kind);
        }
        let c = Customs::founded(Tradition::Living, EventId(0));
        let r = c.relief();
        assert_eq!((r.ample, r.scarce, r.workerless), (900, 500, 1000));
        assert_eq!(
            (c.sell_above_days(), c.spare_days(), c.roof()),
            (600, 30, 0)
        );
        assert_eq!((c.welcome_percent(), c.spared(0.45)), (100, 0.45));
        assert!(c.takes_strangers());
    }
}
