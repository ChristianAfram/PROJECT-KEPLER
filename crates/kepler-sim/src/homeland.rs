//! The four homelands a world can be founded in, as plain data.
//!
//! A homeland is a [`Profile`]: numbers for the same systems. No system asks
//! which land it is in; it reads the profile and behaves differently because
//! the numbers differ. The valley's numbers are those the systems were first
//! written with, and gate L4 holds them to it.
//!
//! [`crate::world::Land`] is something else: the physical facts of the terrain
//! that one seed gave.

use serde::{Deserialize, Serialize};

use crate::events::FoodSource;
use crate::people::Occupation;
use crate::works::WorkKind;
use crate::world::Regime;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Homeland {
    #[default]
    Valley,
    Desert,
    Woods,
    Snow,
}

impl Homeland {
    pub const ALL: [Self; 4] = [Self::Valley, Self::Desert, Self::Woods, Self::Snow];

    pub fn profile(self) -> &'static Profile {
        match self {
            Self::Valley => &VALLEY,
            Self::Desert => &DESERT,
            Self::Woods => &WOODS,
            Self::Snow => &SNOW,
        }
    }
}

impl std::fmt::Display for Homeland {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.profile().name)
    }
}

impl std::str::FromStr for Homeland {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let found = Self::ALL.into_iter().find(|h| h.profile().name == s);
        found.ok_or_else(|| "expected valley, desert, woods or snow".to_string())
    }
}

/// Everything that sets one homeland apart.
#[derive(Debug)]
pub struct Profile {
    pub name: &'static str,
    /// What its people call it, as in "left the valley".
    pub place: &'static str,
    pub climate: Climate,
    pub waters: Waters,
    pub terrain: Terrain,
    pub crop: Crop,
    /// Ways of getting food besides the fields. Those of one trade are listed
    /// in the order in which its people turn to them.
    pub livings: &'static [Living],
    pub haul: Haul,
    pub caravans: Option<Caravans>,
    pub trades: Trades,
    pub founding: Founding,
    pub building: Building,
}

impl Profile {
    /// Whether anybody here can be of this occupation.
    pub fn has_trade(&self, trade: Occupation) -> bool {
        !trade.works() || self.trades.of_ten.iter().any(|(t, _)| *t == trade)
    }
}

// ---- climate and water -----------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct RegimeRow {
    pub regime: Regime,
    /// Long-run share of the time. 0 comes only by command.
    pub share: f64,
    /// Factor on rain, and on what far mountains send.
    pub rain: f64,
    /// Added to the temperature, degrees C.
    pub warmth_c: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Climate {
    pub regimes: [RegimeRow; 5],
    /// The regime under which the land yields most food, or as much as under any
    /// other. Checked in `tests/powers.rs`.
    pub fair: Regime,
    /// Rain of a year in which the regime is always Normal, micrometres.
    pub normal_year_um: f64,
    /// Share of days that are wet in the Normal regime.
    pub wet_day_share: f64,
    /// Factors on wet-day depth, spring first. They average 1.
    pub season_rain: [f64; 4],
    /// A day's rain beyond this is logged as `HeavyRain`, micrometres.
    pub heavy_rain_um: i64,
    /// Temperature, degrees C: yearly mean, and half the span of year and day.
    pub mean_c: f64,
    pub year_swing_c: f64,
    pub day_swing_c: f64,
    /// Where winter rules the year and its coming and going are events.
    pub winter: Option<Winter>,
}

/// Days of the year (0-based) on which the running mean usually crosses 0 C.
#[derive(Clone, Copy, Debug)]
pub struct Winter {
    pub ends: i32,
    pub begins: i32,
}

#[derive(Debug)]
pub struct Waters {
    /// `level_mm^2 / stock_um` of the river: a narrower bed stands higher.
    pub rating_mm2_per_um: i64,
    /// Whether frost keeps what falls as snow until it thaws.
    pub snow_lies: bool,
    /// Water from mountains beyond the map.
    pub mountains: Option<Mountains>,
    /// Levels the founders found.
    pub soil_permille: i64,
    pub groundwater_um: i64,
    pub river_um: i64,
}

#[derive(Debug)]
pub struct Mountains {
    /// In a year in which the regime is always Normal, micrometres.
    pub year_um: f64,
    /// Snowmelt: how far the peak (late spring) stands above the mean, 0..=1.
    pub melt_swing: f64,
    /// Share that sinks in and comes up in springs months later, permille.
    pub springs_permille: i64,
}

/// What a growing thing drinks from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drinks {
    Soil,
    River,
}

/// Growth by temperature: none at the first, full from the second, degrees C.
pub type Warmth = (f64, f64);

// ---- food ------------------------------------------------------------------

#[derive(Debug)]
pub struct Crop {
    pub drinks: Drinks,
    /// `None`: summers are never too cold for it.
    pub warmth: Option<Warmth>,
    /// Water led onto the fields from the river, micrometres of depth per day.
    pub irrigation_um: f64,
    /// Grain standing on a hectare after a perfect season, grams.
    pub perfect_g_per_ha: f64,
    /// What a hectare gives in a middling year beyond its own seed, grams.
    pub net_middling_g_per_ha: f64,
    /// First and last month of sowing. The harvest opens mid month 8 everywhere.
    pub sow_months: (u8, u8),
    /// Hectares a farmer needs at least to be worth his keep, and at most.
    pub ha_per_farmer: (f64, f64),
}

/// A finite wild stock, herd or grove that people live off.
#[derive(Debug)]
pub struct Living {
    pub source: FoodSource,
    /// Who works it. Farmers have only the time the fields leave them.
    pub trade: Occupation,
    /// How many of that trade it can use.
    pub hands: f64,
    /// Food in a full stock or a perfect season, grams. For what lives in the
    /// forest this holds where all is forest; less forest holds less.
    pub full_g: f64,
    pub of_forest: bool,
    /// Whether more of it can live where the village clears land.
    pub of_the_land: bool,
    /// Brought in per minute of work, from a full stock, grams.
    pub g_per_min: f64,
    pub warmth: Warmth,
    pub drinks: Drinks,
    /// First and last month in which it is taken. Hunger breaks the season of
    /// what breeds, never that of what ripens.
    pub months: (u8, u8),
    pub way: Way,
}

#[derive(Debug)]
pub enum Way {
    Breeds(Breeds),
    /// Ripens once a year between these months; what nobody picks is lost.
    Ripens {
        from: u8,
        until: u8,
    },
}

/// Animals that eat, breed and starve. Shares are of a full stock.
#[derive(Debug)]
pub struct Breeds {
    /// Share of the stock born and dying in a year when well fed.
    pub births: f64,
    pub deaths: f64,
    /// Share of the unfed that dies per day.
    pub starve: f64,
    /// Feed that grows on the best day, in days of a full stock's need.
    pub feed_growth: f64,
    /// Most feed that can stand, in the same measure.
    pub feed_max: f64,
    /// Extra appetite per degree of frost.
    pub frost_appetite: f64,
    /// Whether it gets harder to find the fewer there are.
    pub hides: bool,
    /// Factor on the take while the frost holds.
    pub in_frost: f64,
    /// Shares below which people leave it alone: while the store is ample, when it
    /// just runs low, and when nothing is left in it.
    pub spare: [f64; 3],
    /// Shares at which it counts as scarce, and as recovered.
    pub scarce: (f64, f64),
}

/// The one time of year that fills the store, days of the year (0-based).
#[derive(Debug)]
pub struct Haul {
    /// First day on which it may come in, the day it is expected, and the day by
    /// which it is over at the latest.
    pub opens: i64,
    pub expected: i64,
    pub closes: i64,
    /// Whether it is the grain harvest, which can be over early.
    pub is_harvest: bool,
}

/// Traders from beyond the map who sell grain.
#[derive(Debug)]
pub struct Caravans {
    /// First and last month in which the way is open. One visit a month.
    pub months: (u8, u8),
    /// Most grain one brings, grams.
    pub load_g: i64,
    /// Pence per kilogram.
    pub price: i64,
    /// Most of the treasury spent on one, percent.
    pub purse_percent: i64,
}

// ---- people ----------------------------------------------------------------

#[derive(Debug)]
pub struct Trades {
    /// What ten new adults take up when nothing else decides.
    pub of_ten: &'static [(Occupation, usize)],
    /// Trades with room for everybody, paid from beyond the map.
    pub open: &'static [Occupation],
}

impl Trades {
    /// The trade of the `n`th of ten.
    pub fn nth(&self, mut n: usize) -> Occupation {
        for (trade, count) in self.of_ten {
            if n < *count {
                return *trade;
            }
            n -= count;
        }
        Occupation::Crafter
    }
}

#[derive(Debug)]
pub struct Founding {
    pub households: usize,
    /// Fewest children of a young couple, and how many counts are possible.
    pub children: (usize, usize),
    /// Most children strangers bring.
    pub newcomer_children: usize,
    pub grain_months: i64,
    pub treasury: i64,
}

/// What it takes here to build a work (`works::WorkKind`), and to think of one.
#[derive(Debug)]
pub struct Building {
    /// Of what stone and iron, and digging and hauling, cost in an easy land,
    /// percent.
    pub pence_percent: i64,
    pub toil_percent: i64,
    /// How much people have to live through that speaks for a work before one of
    /// them thinks of it, in the order of `WorkKind::ALL`. Low where the land asks
    /// for that work, high where it would be of little use.
    pub needs: [i64; WorkKind::ALL.len()],
}

// ---- terrain ---------------------------------------------------------------

/// Ranges are drawn from per seed. Lengths are metres.
#[derive(Debug)]
pub struct Terrain {
    /// Highest point minus lowest.
    pub relief: (f64, f64),
    /// Distance from the axis to the foot of the hills.
    pub floor_half: (f64, f64),
    /// Height of the swells or dunes on the floor away from the river.
    pub swell: f64,
    /// Samples nearer the river than this are water. Less than the flat bed.
    pub water_half: f64,
    /// Rise above the river bed where bare rock begins.
    pub rock_rise: f32,
    /// How far the open ground tends to forest, and how far the lower slopes do.
    pub woodiness: (f64, f64),
    pub wooded_slopes: f64,
    /// Beyond this distance from the river nothing green grows.
    pub green_half: Option<f32>,
    pub arable_ha: (f32, f32),
    /// Gentle share of the land around the village at which arable is lowest and
    /// highest.
    pub gentle_share: (f32, f32),
    /// Fewest fields, and how many counts are possible.
    pub fields: (usize, usize),
}

// ---- the four --------------------------------------------------------------

const fn regime(regime: Regime, share: f64, rain: f64, warmth_c: f64) -> RegimeRow {
    RegimeRow {
        regime,
        share,
        rain,
        warmth_c,
    }
}

static VALLEY: Profile = Profile {
    name: "valley",
    place: "the valley",
    climate: Climate {
        regimes: [
            regime(Regime::Drought, 0.06, 0.25, 0.0),
            regime(Regime::Dry, 0.22, 0.65, 0.0),
            regime(Regime::Normal, 0.50, 1.00, 0.0),
            regime(Regime::Wet, 0.22, 1.45, 0.0),
            regime(Regime::Cold, 0.0, 1.00, -4.0),
        ],
        fair: Regime::Wet,
        normal_year_um: 800_000.0,
        wet_day_share: 0.40,
        season_rain: [0.95, 0.80, 1.15, 1.10],
        heavy_rain_um: 40_000,
        mean_c: 9.0,
        year_swing_c: 9.0,
        day_swing_c: 4.0,
        winter: None,
    },
    waters: Waters {
        rating_mm2_per_um: 95,
        snow_lies: false,
        mountains: None,
        soil_permille: 650,
        groundwater_um: 80_000,
        river_um: 2_000,
    },
    terrain: Terrain {
        relief: (950.0, 1_450.0),
        floor_half: (6_000.0, 10_000.0),
        swell: 7.0,
        water_half: 180.0,
        rock_rise: 720.0,
        woodiness: (-0.16, 0.06),
        wooded_slopes: 0.75,
        green_half: None,
        arable_ha: (150.0, 190.0),
        gentle_share: (0.46, 0.66),
        fields: (28, 10),
    },
    crop: Crop {
        drinks: Drinks::Soil,
        warmth: None,
        irrigation_um: 0.0,
        perfect_g_per_ha: 640_000.0,
        net_middling_g_per_ha: 350_000.0,
        sow_months: (3, 4),
        ha_per_farmer: (2.2, 3.4),
    },
    livings: &[],
    haul: GRAIN_HARVEST,
    caravans: None,
    trades: Trades {
        of_ten: &[
            (Occupation::Farmer, 6),
            (Occupation::Woodcutter, 2),
            (Occupation::Crafter, 2),
        ],
        open: &[Occupation::Woodcutter, Occupation::Crafter],
    },
    founding: Founding {
        households: 50,
        children: (1, 4),
        newcomer_children: 3,
        grain_months: 14,
        treasury: 2_000_000,
    },
    building: Building {
        pence_percent: 100,
        toil_percent: 100,
        // storehouse, channel, mill, smithy, clearing, healer, barn, hall
        needs: [6, 9, 9, 9, 15, 8, 10, 9],
    },
};

/// Expected mid month 9; coming in from mid month 8 to the end of month 10.
const GRAIN_HARVEST: Haul = Haul {
    opens: 225,
    expected: 255,
    closes: 300,
    is_harvest: true,
};

/// Hardly any rain. A small river from far mountains waters gardens and palms;
/// workshops earn the grain that caravans bring.
static DESERT: Profile = Profile {
    name: "desert",
    place: "the oasis",
    climate: Climate {
        regimes: [
            regime(Regime::Drought, 0.08, 0.20, 1.5),
            regime(Regime::Dry, 0.24, 0.60, 0.5),
            regime(Regime::Normal, 0.46, 1.00, 0.0),
            regime(Regime::Wet, 0.22, 1.40, 0.0),
            regime(Regime::Cold, 0.0, 1.00, -4.0),
        ],
        fair: Regime::Normal,
        normal_year_um: 60_000.0,
        wet_day_share: 0.05,
        season_rain: [1.1, 0.2, 0.9, 1.8],
        heavy_rain_um: 20_000,
        mean_c: 22.0,
        year_swing_c: 9.0,
        day_swing_c: 10.0,
        winter: None,
    },
    waters: Waters {
        rating_mm2_per_um: 950,
        snow_lies: false,
        mountains: Some(Mountains {
            year_um: 36_000.0,
            melt_swing: 0.35,
            springs_permille: 500,
        }),
        soil_permille: 60,
        groundwater_um: 5_000,
        river_um: 600,
    },
    terrain: Terrain {
        relief: (450.0, 850.0),
        floor_half: (9_000.0, 13_000.0),
        swell: 30.0,
        water_half: 180.0,
        rock_rise: 220.0,
        woodiness: (-9.0, -8.0),
        wooded_slopes: 0.0,
        green_half: Some(950.0),
        arable_ha: (42.0, 54.0),
        gentle_share: (0.16, 0.32),
        fields: (18, 7),
    },
    crop: Crop {
        drinks: Drinks::River,
        warmth: None,
        irrigation_um: 9_000.0,
        perfect_g_per_ha: 1_150_000.0,
        net_middling_g_per_ha: 750_000.0,
        sow_months: (3, 4),
        ha_per_farmer: (1.1, 1.6),
    },
    livings: &[Living {
        source: FoodSource::Dates,
        trade: Occupation::Farmer,
        hands: 0.0,
        full_g: 20_000_000.0,
        of_forest: false,
        of_the_land: true,
        g_per_min: 40.0,
        warmth: (12.0, 20.0),
        drinks: Drinks::River,
        months: (9, 11),
        way: Way::Ripens { from: 4, until: 8 },
    }],
    haul: GRAIN_HARVEST,
    caravans: Some(Caravans {
        months: (1, 12),
        load_g: 2_000_000,
        price: 130,
        purse_percent: 25,
    }),
    trades: Trades {
        of_ten: &[(Occupation::Farmer, 5), (Occupation::Crafter, 5)],
        open: &[Occupation::Crafter],
    },
    founding: Founding {
        households: 44,
        children: (1, 4),
        newcomer_children: 3,
        grain_months: 14,
        treasury: 2_000_000,
    },
    building: Building {
        pence_percent: 120,
        toil_percent: 100,
        // storehouse, channel, mill, smithy, clearing, healer, barn, hall
        needs: [6, 6, 11, 10, 13, 8, 12, 8],
    },
};

/// Cool and wet. Game, nuts and honey from a forest that can be emptied, small
/// clearings, and timber to sell.
static WOODS: Profile = Profile {
    name: "woods",
    place: "the woods",
    climate: Climate {
        regimes: [
            regime(Regime::Drought, 0.03, 0.30, 1.0),
            regime(Regime::Dry, 0.17, 0.70, 0.5),
            regime(Regime::Normal, 0.51, 1.00, 0.0),
            regime(Regime::Wet, 0.17, 1.30, -1.0),
            regime(Regime::Cold, 0.12, 1.35, -5.5),
        ],
        fair: Regime::Normal,
        normal_year_um: 950_000.0,
        wet_day_share: 0.48,
        season_rain: [0.95, 0.95, 1.10, 1.00],
        heavy_rain_um: 40_000,
        mean_c: 6.0,
        year_swing_c: 10.0,
        day_swing_c: 4.0,
        winter: None,
    },
    waters: Waters {
        rating_mm2_per_um: 95,
        snow_lies: true,
        mountains: None,
        soil_permille: 700,
        groundwater_um: 90_000,
        river_um: 3_000,
    },
    terrain: Terrain {
        relief: (420.0, 800.0),
        floor_half: (5_000.0, 9_000.0),
        swell: 8.0,
        water_half: 180.0,
        rock_rise: 900.0,
        woodiness: (0.42, 0.62),
        wooded_slopes: 0.75,
        green_half: None,
        arable_ha: (30.0, 40.0),
        gentle_share: (0.46, 0.66),
        fields: (10, 5),
    },
    crop: Crop {
        drinks: Drinks::Soil,
        warmth: Some((5.0, 13.0)),
        irrigation_um: 0.0,
        perfect_g_per_ha: 560_000.0,
        net_middling_g_per_ha: 330_000.0,
        sow_months: (3, 4),
        ha_per_farmer: (2.2, 3.4),
    },
    livings: &[
        Living {
            source: FoodSource::Nuts,
            trade: Occupation::Hunter,
            hands: 0.0,
            full_g: 20_000_000.0,
            of_forest: true,
            of_the_land: true,
            g_per_min: 40.0,
            warmth: (5.0, 13.0),
            drinks: Drinks::Soil,
            months: (9, 11),
            way: Way::Ripens { from: 4, until: 8 },
        },
        Living {
            source: FoodSource::Game,
            trade: Occupation::Hunter,
            hands: 42.0,
            full_g: 150_000_000.0,
            of_forest: true,
            of_the_land: true,
            g_per_min: 6.0,
            warmth: (5.0, 13.0),
            drinks: Drinks::Soil,
            months: (1, 12),
            way: Way::Breeds(Breeds {
                births: 0.55,
                deaths: 0.15,
                starve: 0.004,
                feed_growth: 2.8,
                feed_max: 230.0,
                frost_appetite: 0.04,
                hides: true,
                in_frost: 1.0,
                spare: [0.45, 0.35, 0.10],
                scarce: (0.40, 0.55),
            }),
        },
    ],
    haul: Haul {
        opens: 240,
        expected: 255,
        closes: 300,
        is_harvest: false,
    },
    caravans: Some(Caravans {
        months: (4, 11),
        load_g: 3_000_000,
        price: 140,
        purse_percent: 40,
    }),
    trades: Trades {
        of_ten: &[
            (Occupation::Farmer, 1),
            (Occupation::Woodcutter, 3),
            (Occupation::Crafter, 1),
            (Occupation::Hunter, 5),
        ],
        open: &[Occupation::Woodcutter, Occupation::Crafter],
    },
    founding: Founding {
        households: 46,
        children: (1, 3),
        newcomer_children: 3,
        grain_months: 14,
        treasury: 2_000_000,
    },
    building: Building {
        pence_percent: 90,
        toil_percent: 90,
        // storehouse, channel, mill, smithy, clearing, healer, barn, hall
        needs: [6, 10, 10, 7, 9, 8, 6, 8],
    },
};

/// Winter most of the year. Herds that must live through it on what one short
/// summer grew, and fish from a wide river, under the ice too.
static SNOW: Profile = Profile {
    name: "snow",
    place: "the fells",
    climate: Climate {
        regimes: [
            regime(Regime::Drought, 0.03, 0.30, 0.0),
            regime(Regime::Dry, 0.17, 0.65, 0.0),
            regime(Regime::Normal, 0.53, 1.00, 0.0),
            regime(Regime::Wet, 0.15, 1.40, 0.5),
            regime(Regime::Cold, 0.12, 1.10, -5.5),
        ],
        fair: Regime::Wet,
        normal_year_um: 500_000.0,
        wet_day_share: 0.40,
        season_rain: [0.85, 1.20, 1.10, 0.85],
        heavy_rain_um: 30_000,
        mean_c: -1.5,
        year_swing_c: 13.0,
        day_swing_c: 4.0,
        winter: Some(Winter {
            ends: 120,
            begins: 280,
        }),
    },
    waters: Waters {
        rating_mm2_per_um: 95,
        snow_lies: true,
        mountains: None,
        soil_permille: 700,
        groundwater_um: 90_000,
        river_um: 3_000,
    },
    terrain: Terrain {
        relief: (900.0, 1_450.0),
        floor_half: (5_000.0, 8_000.0),
        swell: 7.0,
        water_half: 330.0,
        rock_rise: 330.0,
        woodiness: (-0.30, -0.12),
        wooded_slopes: 0.55,
        green_half: None,
        arable_ha: (10.0, 16.0),
        gentle_share: (0.46, 0.66),
        fields: (5, 4),
    },
    crop: Crop {
        drinks: Drinks::Soil,
        warmth: Some((2.0, 10.0)),
        irrigation_um: 0.0,
        perfect_g_per_ha: 450_000.0,
        net_middling_g_per_ha: 200_000.0,
        sow_months: (5, 5),
        ha_per_farmer: (2.2, 3.4),
    },
    livings: &[
        Living {
            source: FoodSource::Herd,
            trade: Occupation::Herder,
            hands: 30.0,
            full_g: 130_000_000.0,
            of_forest: false,
            of_the_land: true,
            g_per_min: 60.0,
            warmth: (3.0, 10.0),
            drinks: Drinks::Soil,
            months: (10, 11),
            way: Way::Breeds(Breeds {
                births: 0.50,
                deaths: 0.08,
                starve: 0.003,
                feed_growth: 3.9,
                feed_max: 260.0,
                frost_appetite: 0.02,
                hides: false,
                in_frost: 1.0,
                spare: [0.60, 0.45, 0.10],
                scarce: (0.40, 0.55),
            }),
        },
        Living {
            source: FoodSource::Fish,
            trade: Occupation::Fisher,
            hands: 26.0,
            full_g: 70_000_000.0,
            of_forest: false,
            of_the_land: false,
            g_per_min: 7.0,
            warmth: (-2.0, 6.0),
            drinks: Drinks::River,
            months: (1, 12),
            way: Way::Breeds(Breeds {
                births: 0.75,
                deaths: 0.20,
                starve: 0.003,
                feed_growth: 3.2,
                feed_max: 260.0,
                frost_appetite: 0.0,
                hides: true,
                in_frost: 0.6,
                spare: [0.40, 0.30, 0.10],
                scarce: (0.35, 0.50),
            }),
        },
    ],
    haul: Haul {
        opens: 270,
        expected: 300,
        closes: 330,
        is_harvest: false,
    },
    caravans: Some(Caravans {
        months: (4, 10),
        load_g: 4_000_000,
        price: 150,
        purse_percent: 40,
    }),
    trades: Trades {
        of_ten: &[
            (Occupation::Farmer, 1),
            (Occupation::Woodcutter, 1),
            (Occupation::Crafter, 2),
            (Occupation::Fisher, 3),
            (Occupation::Herder, 3),
        ],
        open: &[Occupation::Crafter, Occupation::Woodcutter],
    },
    founding: Founding {
        households: 42,
        children: (1, 4),
        newcomer_children: 3,
        grain_months: 11,
        treasury: 2_000_000,
    },
    building: Building {
        pence_percent: 110,
        toil_percent: 115,
        // storehouse, channel, mill, smithy, clearing, healer, barn, hall
        needs: [6, 12, 11, 7, 8, 8, 5, 8],
    },
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_parse_back_and_shares_add_up() {
        for land in Homeland::ALL {
            assert_eq!(land.to_string().parse(), Ok(land));
            let p = land.profile();
            let shares: f64 = p.climate.regimes.iter().map(|r| r.share).sum();
            assert!((shares - 1.0).abs() < 1e-9, "{land}: {shares}");
            assert_eq!(p.trades.of_ten.iter().map(|t| t.1).sum::<usize>(), 10);
            let rain: f64 = p.climate.season_rain.iter().sum();
            assert!((rain - 4.0).abs() < 1e-9, "{land}: {rain}");
        }
        assert!("tundra".parse::<Homeland>().is_err());
    }
}
