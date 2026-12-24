//! People and households as data. Their behaviour lives in `systems`.

use serde::{Deserialize, Serialize};

use crate::clock::{Tick, YEAR};
use crate::homeland::Homeland;
use crate::ids::{EventId, HouseholdId, PersonId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sex {
    Female,
    Male,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Occupation {
    /// Under 14.
    Child,
    /// Works the fields; paid from the treasury.
    Farmer,
    /// Works in the forest; paid by the hinterland for timber.
    Woodcutter,
    /// Works in the workshops; paid by the hinterland for goods.
    Crafter,
    /// Too old to work.
    Elder,
    /// Hunts and gathers in the forest; paid from the treasury, as are all who
    /// fill the common store.
    Hunter,
    Fisher,
    Herder,
}

impl Occupation {
    pub fn works(self) -> bool {
        matches!(self, Self::Woodcutter | Self::Crafter) || self.feeds()
    }

    /// Whether the work fills the common store. The rest sell theirs beyond the
    /// map.
    pub fn feeds(self) -> bool {
        matches!(
            self,
            Self::Farmer | Self::Hunter | Self::Fisher | Self::Herder
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    /// Lives in the valley.
    Resident,
    /// Lives in the hinterland, unsimulated except for ageing and death.
    Away {
        since: Tick,
    },
    Dead {
        at: Tick,
    },
    /// Took the road to another land and is entered there, if they arrived.
    /// Also anybody who is known here only as kin of people from there.
    Moved {
        to: Homeland,
        at: Tick,
    },
}

/// Where a person is right now. The viewer turns this into a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    Home,
    Fields,
    Forest,
    Workshop,
    Square,
    /// On the river, or on its ice.
    Shore,
    /// With the herds.
    Pasture,
    /// Where the village is building, or rebuilding a house.
    Site,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Activity {
    Sleeping,
    Eating,
    Working,
    Resting,
    Playing,
    /// Talking on the square.
    Socialising,
}

pub const MAX: i32 = 1000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Person {
    pub id: PersonId,
    pub given: String,
    pub surname: String,
    pub sex: Sex,
    /// May lie before tick 0.
    pub born: Tick,
    pub mother: Option<PersonId>,
    pub father: Option<PersonId>,
    pub partner: Option<PersonId>,
    pub household: HouseholdId,
    pub occupation: Occupation,
    pub status: Status,

    /// 0 = full, 1000 = starving.
    pub hunger: i32,
    /// 0 = dying, 1000 = in full health.
    pub health: i32,
    pub place: Place,
    pub activity: Activity,

    /// The event that opened this life in the valley: founding, birth, arrival.
    pub origin: EventId,
    pub married: Option<EventId>,
    /// Open `WentHungry`, while it lasts.
    pub hungry: Option<EventId>,
    /// Open `Weakened`, while it lasts.
    pub weak: Option<EventId>,
}

impl Person {
    pub fn name(&self) -> String {
        format!("{} {}", self.given, self.surname)
    }

    /// Whole years lived at `tick`. Keeps counting after death; see `status`.
    pub fn age(&self, tick: Tick) -> i32 {
        ((tick - self.born).div_euclid(YEAR)) as i32
    }

    pub fn is_resident(&self) -> bool {
        self.status == Status::Resident
    }

    /// Alive and in the care of this land's register, at home or away. Who moved
    /// to another land is alive there.
    pub fn is_alive(&self) -> bool {
        matches!(self.status, Status::Resident | Status::Away { .. })
    }

    pub fn is_dead(&self) -> bool {
        matches!(self.status, Status::Dead { .. })
    }

    /// Open events that explain why this person is doing badly, worst first.
    pub fn troubles(&self) -> Vec<EventId> {
        self.weak.into_iter().chain(self.hungry).collect()
    }
}

/// Grams of grain equivalent a person needs per day.
pub fn daily_need(age: i32) -> i64 {
    match age {
        ..=3 => 360,
        4..=13 => 620,
        14..=59 => 900,
        _ => 720,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HouseholdStatus {
    Resident,
    Away {
        since: Tick,
    },
    /// Everybody died, moved into another household or to another land.
    Dissolved {
        at: Tick,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Household {
    pub id: HouseholdId,
    pub surname: String,
    /// Living members, in id order.
    pub members: Vec<PersonId>,
    pub status: HouseholdStatus,
    /// Index into `Valley::homes`. Kept while away; freed when dissolved.
    pub plot: Option<u32>,
    pub founded: EventId,

    /// Minutes worked since the economy last paid: for the common store, whether
    /// on the fields or not, and for sale. Written by people, zeroed by the
    /// economy.
    pub farm_minutes: i64,
    pub craft_minutes: i64,

    /// Days in a row this household could not get enough food.
    pub short_days: i32,
    /// Open `HouseholdShort`, while it lasts.
    pub short: Option<EventId>,
    /// Smoothed daily income in pence.
    pub income: i64,
    /// Days in a row income stayed below the cost of food.
    pub idle_days: i32,
    /// Open `WorkScarce`, while it lasts.
    pub workless: Option<EventId>,
}

impl Household {
    pub fn is_resident(&self) -> bool {
        self.status == HouseholdStatus::Resident
    }
}

pub const FEMALE_NAMES: &[&str] = &[
    "Ada", "Agnes", "Alba", "Anwen", "Astrid", "Beatrix", "Berta", "Brisa", "Cecily", "Clara",
    "Dagny", "Della", "Edda", "Edith", "Elin", "Elsbeth", "Emma", "Esme", "Freya", "Greta", "Gwen",
    "Hanna", "Hedda", "Helga", "Ida", "Ilse", "Inga", "Iris", "Isolde", "Johanna", "Kaja", "Karin",
    "Lena", "Linnea", "Liv", "Mabel", "Maren", "Marta", "Maud", "Mila", "Nora", "Oda", "Petra",
    "Ragna", "Rosa", "Runa", "Sanna", "Signe", "Sunniva", "Thea", "Tilda", "Una", "Vera", "Wilma",
    "Ylva",
];

pub const MALE_NAMES: &[&str] = &[
    "Aldo", "Alvin", "Anders", "Arne", "Askel", "Bertil", "Bjorn", "Bram", "Caspar", "Conrad",
    "Dag", "Edmund", "Einar", "Emil", "Erik", "Falk", "Finn", "Folke", "Garrick", "Gregor",
    "Gunnar", "Hakon", "Hans", "Harald", "Henrik", "Hugo", "Ivar", "Jakob", "Joren", "Karl",
    "Kasper", "Kjell", "Lars", "Leif", "Loden", "Magnus", "Matthis", "Nils", "Odd", "Olaf",
    "Oskar", "Otto", "Piet", "Ragnar", "Roald", "Rolf", "Sander", "Sigurd", "Stellan", "Sven",
    "Tor", "Ulrik", "Valdemar", "Viggo", "Willem",
];

pub const SURNAMES: &[&str] = &[
    "Aldermoor",
    "Ashford",
    "Barrow",
    "Birkeland",
    "Blackwood",
    "Brandt",
    "Brook",
    "Calder",
    "Carr",
    "Cobb",
    "Croft",
    "Dahl",
    "Dunmore",
    "Eklund",
    "Fairlie",
    "Fell",
    "Fenner",
    "Fjeld",
    "Garth",
    "Glover",
    "Greave",
    "Hale",
    "Harrow",
    "Hawthorn",
    "Heath",
    "Holm",
    "Holt",
    "Hurst",
    "Ivers",
    "Kettle",
    "Kvist",
    "Langley",
    "Lind",
    "Lund",
    "Marsh",
    "Mercer",
    "Millward",
    "Moen",
    "Nordby",
    "Oakes",
    "Orchard",
    "Pell",
    "Quist",
    "Reed",
    "Ridley",
    "Rowan",
    "Sandvik",
    "Sorrel",
    "Stone",
    "Strand",
    "Tarn",
    "Thorne",
    "Tolliver",
    "Vance",
    "Wade",
    "Weir",
    "Westby",
    "Wold",
    "Wren",
    "Yarrow",
];
