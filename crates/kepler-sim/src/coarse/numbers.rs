//! The numbers and tables the coarse model shares with the full systems.
//!
//! They are private to the systems, so they are copied here line by line, and the
//! test below fails as soon as a system says something else. Every module is named
//! after the system it is copied from; what each number means is said there.

pub(super) mod weather {
    pub(crate) const REGIME_STAY: f64 = 0.65;
    pub(crate) const STORM_SHARE: f64 = 0.04;
    pub(crate) const STORM_FACTOR: f64 = 4.0;
    pub(crate) const SHOWER_MIN_H: usize = 2;
    pub(crate) const SHOWER_MAX_H: usize = 5;
    pub(crate) const SECOND_SHOWER_SHARE: f64 = 0.35;
    pub(crate) const TEMP_NOISE_C: f64 = 2.0;
    pub(crate) const COLDEST_DAY_OF_YEAR: f64 = 15.0;
    pub(crate) const COLDEST_HOUR: f64 = 5.0;
    pub(crate) const MEAN_SHARE: f64 = 1.0 / 240.0;
    pub(crate) const FROST_MARGIN_C: f64 = 0.5;
}

pub(super) mod hydrology {
    pub(crate) const SATURATING_PERMILLE: i64 = 800;
    pub(crate) const FULL_SOIL_RUNOFF_PERMILLE: i64 = 800;
    pub(crate) const EVAPORATION_BASE_UM: f64 = 250.0;
    pub(crate) const EVAPORATION_PER_C_UM: f64 = 110.0;
    pub(crate) const EVAPORATION_FULL_PERMILLE: i64 = 700;
    pub(crate) const FOREST_EVAPORATION_PERMILLE: i64 = 100;
    pub(crate) const PERCOLATION_FROM_PERMILLE: i64 = 600;
    pub(crate) const PERCOLATION_PERMILLE: i64 = 60;
    pub(crate) const BASEFLOW_PERMILLE: i64 = 10;
    pub(crate) const OUTFLOW_PERMILLE: i64 = 150;
    pub(crate) const MELT_UM_PER_C: f64 = 4_000.0;
    pub(crate) const MELT_PEAK_DAY: f64 = 150.0;
    pub(crate) const CATCHMENT_HA: f64 = 409_600.0;
    pub(crate) const LOW_BELOW_MM: i32 = 500;
    pub(crate) const LOW_END_MM: i32 = 650;
    pub(crate) const FLOOD_ABOVE_MM: i32 = 1600;
    pub(crate) const FLOOD_END_MM: i32 = 1200;
}

pub(super) mod agriculture {
    pub(crate) const SOW_MIN_PER_HA: f64 = 9_000.0;
    pub(crate) const SEED_G_PER_HA: f64 = 90_000.0;
    pub(crate) const GROWN_BY_DAY: f64 = 225.0;
    pub(crate) const FIELD_MIN_PER_HA_DAY: f64 = 200.0;
    pub(crate) const UNWEEDED_FACTOR: f64 = 0.8;
    pub(crate) const MOISTURE_CURVE: [(f64, f64); 5] = [
        (0.0, 0.0),
        (100.0, 0.1),
        (450.0, 1.0),
        (850.0, 1.0),
        (930.0, 0.7),
    ];
    pub(crate) const RIVER_CURVE: [(f64, f64); 3] = [(0.0, 0.0), (300.0, 0.1), (750.0, 1.0)];
    pub(crate) const FLOOD_LOSS: f64 = 0.05;
    pub(crate) const HARVEST_G_PER_MIN: i64 = 100;
    pub(crate) const FALLOW_MIN_PER_DAY: i64 = 4_000;
    pub(crate) const HARVEST_START_DAY: u8 = 16;
    pub(crate) const SOWING_MIN_PER_FARMER_DAY: f64 = 540.0;
}

pub(super) mod economy {
    use crate::world::BASE_PRICE;
    pub(crate) const PAYOUT_DIVISOR: i64 = 45;
    pub(crate) const CRAFT_PENCE_PER_100_MIN: i64 = 45;
    pub(crate) const INCOME_DAYS: i64 = 30;
    pub(crate) const SPOIL_DIVISOR: i64 = 3_000;
    pub(crate) const EXPORT_PERCENT: i64 = 2;
    pub(crate) const HARVEST_SEASON_DAYS: i64 = 120;
    pub(crate) const MIN_HORIZON_DAYS: i64 = 30;
    pub(crate) const CHECK_DAYS: i64 = 10;
    pub(crate) const FORESIGHT_PERCENT: i64 = 90;
    pub(crate) const RESTOCKED_DAYS: i64 = 30;
    pub(crate) const GLUT_FROM_DAYS: i64 = 240;
    pub(crate) const GLUT_FULL_DAYS: i64 = 480;
    pub(crate) const PRICE_MAX: i64 = 6 * BASE_PRICE;
    pub(crate) const PRICE_MIN: i64 = BASE_PRICE * 6 / 10;
    pub(crate) const PRICE_STEP_PERCENT: i64 = 5;
    pub(crate) const PRICE_LOG_PERCENT: i64 = 25;
    pub(crate) const MOUTHS_PERCENT: i64 = 5;
    pub(crate) const PANTRY_DAYS: i64 = 7;
    pub(crate) const RATION_FLOOR: i64 = 600;
    pub(crate) const RELIEF_KEPT: i64 = 1000;
    pub(crate) const SHORT_BELOW: i64 = 850;
    pub(crate) const FED_FROM: i64 = 880;
    pub(crate) const SHORT_AFTER_DAYS: i32 = 3;
    pub(crate) const STOCKED_DAYS: i64 = 3;
    pub(crate) const SAVINGS_DAYS: i64 = 60;
    pub(crate) const GOODS_PERCENT: i64 = 1;
    pub(crate) const WORK_SCARCE_AFTER_DAYS: i32 = 45;
    pub(crate) const WORK_RETURNED_PERCENT: i64 = 130;
}

pub(super) mod people {
    pub(crate) const MEAL_HOURS: [i64; 3] = [6, 12, 18];
    pub(crate) const DAYS_PER_WEEK: i64 = 7;
    pub(crate) const MIDDAY_HOURS: std::ops::Range<i64> = 13..15;
    pub(crate) const HEARTH_HOUR: i64 = 15;
    pub(crate) const FEAST_DAYS: i64 = 3;
    pub(crate) const HOT_C: f64 = 24.0;
    pub(crate) const HEAVY_RAIN_UM_H: i64 = 4_000;
    pub(crate) const MINUTES_PER_HOUR: i64 = 60;
    pub(crate) const SUBSISTENCE_PERMILLE: i64 = 600;
    pub(crate) const HUNGER_PER_DAY: i64 = 40;
    pub(crate) const HUNGER_TARGET_SPAN: i64 = 1_200;
    pub(crate) const HUNGER_RELIEF_PERMILLE: i32 = 130;
    pub(crate) const HARMFUL_HUNGER: i32 = 500;
    pub(crate) const HEALTH_LOSS_PER_MEAL: i32 = 9;
    pub(crate) const RECOVERY_HUNGER: i32 = 300;
    pub(crate) const HEALTH_GAIN_PER_DAY: i64 = 8;
    pub(crate) const AGEING_AGE: i32 = 50;
    pub(crate) const CEILING_LOSS_PER_YEAR: i32 = 6;
    pub(crate) const CEILING_FLOOR: i32 = 650;
    pub(crate) const FED_BELOW: i32 = 100;
    pub(crate) const WEAK_AT: i32 = 450;
    pub(crate) const REGAINED_AT: i32 = 600;
}

pub(super) mod demography {
    pub(crate) const INFANT_RISK: f64 = 0.06;
    pub(crate) const INFANT_UNTIL: i32 = 2;
    pub(crate) const CHILD_RISK: f64 = 0.008;
    pub(crate) const ADULT_RISK: f64 = 0.006;
    pub(crate) const AGEING_FROM: i32 = 40;
    pub(crate) const RISK_DOUBLING_YEARS: f64 = 9.0;
    pub(crate) const FRAIL_HEALTH: i32 = 500;
    pub(crate) const FRAIL_MAX_FACTOR: f64 = 12.0;
    pub(crate) const FAMINE_RISK: f64 = 0.25;
    pub(crate) const OLD_AGE: i32 = 60;
    pub(crate) const ADULT_AGE: i32 = 14;
    pub(crate) const RETIREMENT_AGE: i32 = 62;
    pub(crate) const PARENT_TRADE_CHANCE: f64 = 0.8;
    pub(crate) const UNDERWORKED_SHARE: f64 = 0.8;
    pub(crate) const SHORT_HANDED_SHARE: f64 = 0.5;
    pub(crate) const BIRTH_CHANCE: f64 = 1.0 / 50.0;
    pub(crate) const MOTHER_AGES: (i32, i32) = (18, 42);
    pub(crate) const FERTILITY_DECLINES_AFTER: i32 = 32;
    pub(crate) const BIRTH_HUNGER: (i32, i32) = (100, 500);
    pub(crate) const MARRYING_AGES: (i32, i32) = (18, 45);
    pub(crate) const MARRIAGE_AGE_GAP: i32 = 10;
    pub(crate) const WEDDING_CHANCE: f64 = 0.08;
    pub(crate) const SHORT_STORE_FACTOR: f64 = 0.4;
    pub(crate) const HUNGRY_FACTOR: f64 = 0.3;
    pub(crate) const CROWDED_ROOF: usize = 8;
    pub(crate) const LONE_ELDER_AGE: i32 = 70;
    pub(crate) const FULL_HOUSE: usize = 500;
}

pub(super) mod migration {
    use crate::clock::{Tick, YEAR};
    pub(crate) const ADULT_AGE: i32 = 18;
    pub(crate) const CHILD_UNDER_AGE: i32 = 14;
    pub(crate) const LONE_LEAVER_MAX_AGE: i32 = 30;
    pub(crate) const HUNGER_AFTER_DAYS: i32 = 10;
    pub(crate) const HUNGER_FULL_DAYS: i32 = 180;
    pub(crate) const HUNGER_LEAVE_MIN: f64 = 0.04;
    pub(crate) const HUNGER_LEAVE_MAX: f64 = 0.35;
    pub(crate) const ENOUGH_SHARE: f64 = 0.85;
    pub(crate) const HOPELESS_SHARE: f64 = 0.5;
    pub(crate) const WEIGHT_DAYS: f64 = 0.4;
    pub(crate) const WEIGHT_HUNGRY: f64 = 0.35;
    pub(crate) const WEIGHT_GRANARY: f64 = 0.25;
    pub(crate) const IDLE_AFTER_DAYS: i32 = 90;
    pub(crate) const LONE_LEAVE: f64 = 0.05;
    pub(crate) const IDLE_HOUSEHOLD_LEAVE: f64 = 0.02;
    pub(crate) const ARRIVE_FOR_PLENTY: f64 = 0.125;
    pub(crate) const ARRIVE_FOR_WORK: f64 = 0.4;
    pub(crate) const PROVISIONS_SPARE_DAYS: i64 = 30;
    pub(crate) const RETURN_SHARE: f64 = 0.6;
    pub(crate) const DREADS: i32 = 500;
    pub(crate) const DREADS_FOR: Tick = YEAR;
    pub(crate) const FLEES: f64 = 3.0;
    pub(crate) const COUPLE_SHARE: f64 = 0.75;
}

pub(super) mod fire {
    pub(crate) const REBUILD_MINUTES: i64 = 2 * 60 * 500;
    pub(crate) const IN_DROUGHT: f64 = 0.95;
    pub(crate) const IN_DRY_SPELL: f64 = 0.8;
    pub(crate) const WHEN_SODDEN: f64 = 0.25;
    pub(crate) const USUALLY: f64 = 0.55;
    pub(crate) const DAMPED: f64 = 0.25;
    pub(crate) const NIGHT_TOLL: i32 = 150;
    pub(crate) const STORM_CHANCE: f64 = 0.45;
    pub(crate) const WARM_MONTHS: std::ops::RangeInclusive<u8> = 4..=9;
    pub(crate) const ON_HOUSES: f64 = 0.7;
    pub(crate) const ON_WORKS: f64 = 0.15;
    pub(crate) const DAMAGE: (i32, usize) = (300, 401);
    pub(crate) const STORE_LOSS: (i64, usize) = (5, 21);
}

pub(super) mod customs {
    use crate::customs::{CustomKind, Form, Lesson};
    /// Weight of one year of each lesson.
    pub(crate) type Reasons = &'static [(Lesson, i64)];
    pub(crate) const HEAT_C: f64 = 26.0;
    pub(crate) const HARD_FROST_C: f64 = -6.0;
    pub(crate) const PLENTIFUL_PERMILLE: i32 = 600;
    pub(crate) enum Rule {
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
    pub(crate) fn rule(kind: CustomKind) -> Rule {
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
                    // Who dreads a god keeps its day, and who has much to thank for feasts,
                    // but one god's gifts do not outweigh what the land asks every year.
                    (
                        Form::WeeklyDay,
                        &[(L::HungerKilled, 2), (L::StoreEmpty, 2), (L::Dreaded, 2)],
                    ),
                    (Form::MiddayRest, &[(L::Heat, 2)]),
                    (Form::Fireside, &[(L::Frost, 2)]),
                    (Form::Feast, &[(L::Refilled, 2), (L::Blessed, 1)]),
                ],
                needs: 8,
            },
            CustomKind::Sparing => Rule::Graded {
                forms: &[Form::TakesFreely, Form::SparesSome, Form::SparesMuch],
                up: &[(L::StockScarce, 4)],
                down: &[(L::HungerAmidPlenty, 1)],
                needs: 3,
            },
        }
    }
}

pub(super) mod faith {
    use crate::clock::{DAY, Tick};
    use crate::gods::Feeling;
    pub(crate) const FADES: [(Feeling, i32); 2] = [(Feeling::Trust, 60), (Feeling::Fear, 135)];
    pub(crate) const THANKFUL: i32 = 210;
    pub(crate) const AFRAID: i32 = 420;
    pub(crate) const FORSAKEN: i32 = 350;
    pub(crate) const CALMED: i32 = 200;
    pub(crate) const WON_OVER: i32 = 120;
    pub(crate) const UNGUARDED: i32 = 100;
    pub(crate) const CLEAR: usize = 67;
    pub(crate) const HOLD_OUT: usize = 20;
    pub(crate) const USED_TO: i32 = 4;
    pub(crate) const PLEASED: i32 = 350;
    pub(crate) const ALARMED: i32 = 550;
    pub(crate) const PRAYER_LASTS: Tick = 12 * DAY;
    pub(crate) const PRAYED: i32 = 1500;
    pub(crate) const AIMED: i32 = 1300;
    pub(crate) const KNOWN_FOR: i32 = 800;
    pub(crate) const KNOWN_BY: usize = 4;
    pub(crate) const DREADED: i32 = 250;
    pub(crate) const UNKNOWN: i32 = 60;
    pub(crate) const FEW: usize = 10;
}

pub(super) mod worship {
    pub(crate) const PRAYER: i64 = 10;
    pub(crate) const PLEA: i64 = 3;
    pub(crate) const THANKS: i64 = 4;
    pub(crate) const HELP: i32 = 750;
    pub(crate) const LEAST: i64 = 3;
    pub(crate) const SATED: i64 = 600;
    pub(crate) const UNHEARD: i32 = 50;
    pub(crate) const OFFERING: i64 = 6;
    pub(crate) const GIVES_DAYS: i64 = 1;
    pub(crate) const KEEPS_DAYS: i64 = 2;
}

pub(super) mod seen {
    pub(crate) const POOR_HARVEST: i32 = 600;
    pub(crate) const RICH_HARVEST: i32 = 800;
    pub(crate) const NOTICED: i32 = 60;
    pub(crate) const HARD_WINTER_DAYS: i32 = 12;
}

pub(super) mod fever {
    pub(crate) const COURSE_DAYS: (usize, usize) = (14, 15);
    pub(crate) const SHARE: [f64; 3] = [0.25, 0.45, 0.65];
    pub(crate) const TOLL: [i32; 3] = [12, 20, 30];
    pub(crate) const RISK: [f64; 3] = [0.001_6, 0.003_0, 0.006_0];
    pub(crate) const RISK_BY_AGE: [(i32, f64); 5] =
        [(2, 10.0), (5, 7.0), (10, 2.5), (50, 0.8), (60, 3.0)];
    pub(crate) const RISK_OF_THE_OLD: f64 = 10.0;
    pub(crate) const RISK_OF_THE_STARVED: f64 = 3.0;
}

pub(super) mod shrines {
    use crate::clock::{Tick, YEAR};
    pub(crate) const DEVOUT: i32 = 400;
    pub(crate) const DEVOUT_PERCENT: usize = 45;
    pub(crate) const FOR_A_SHRINE: usize = 20;
    pub(crate) const FEWEST: usize = 30;
    pub(crate) const WORK_DAYS: i64 = 1_500;
    pub(crate) const WORKING_DAY: i64 = 540;
    pub(crate) const RUIN_PERCENT: i64 = 60;
    pub(crate) const MOURNED: Tick = YEAR;
    pub(crate) const VISITED_PERCENT: usize = 10;
    pub(crate) const TENDED_A_DAY: i32 = 2;
    pub(crate) const MENDED: i32 = 750;
    pub(crate) const SITE_DECAY: i32 = 2;
    pub(crate) const GIVEN_UP: Tick = 5 * YEAR;
}

pub(super) mod rival {
    pub(crate) const REPEATS: usize = 6;
    pub(crate) const DREAD: i32 = 550;
    pub(crate) const SELDOM: u64 = 4;
    pub(crate) const OPPOSED: usize = 10;
    pub(crate) const URGENT: u32 = 700;
    pub(crate) const ANSWERING: f64 = 0.08;
    pub(crate) const FOR_A_PRAYER: i64 = 100;
    pub(crate) const RICH: i64 = 250;
    pub(crate) const PLENTY: i64 = 2;
    pub(crate) const SMALL: usize = 250;
    pub(crate) const FRIGHTENED: usize = 60;
    pub(crate) const FEVERED: usize = 150;
    pub(crate) const FAVOUR_PER_TONNE: i64 = 8;
    pub(crate) const POUNDS_PER_FAVOUR: i64 = 5;
    pub(crate) const RELIEF_DAYS: i64 = 30;
    pub(crate) const LEAST_GIFT: i64 = 48;
    pub(crate) const MOST_GRAIN: i64 = 8;
    pub(crate) const MOST_SILVER: i64 = 500;
    pub(crate) const PRESENT_DAYS: i64 = 10;
    pub(crate) const SILVER_EACH: i64 = 1;
}

pub(super) mod works {
    pub use crate::systems::works::Lived;

    use crate::customs::Lesson;
    use crate::works::WorkKind;
    /// Weight of one year of each.
    pub(crate) type Reasons = &'static [(Lived, i64)];
    pub(crate) const PURSES: i64 = 3;
    pub(crate) const MANY_SHORT: usize = 15;
    pub(crate) const FEWEST: usize = 60;
    pub(crate) const PEOPLE_PER_WORK: usize = 36;
    pub(crate) const RUIN_PERCENT: i64 = 60;
    pub(crate) const WEAR_DAYS: i64 = 5;
    pub(crate) const MENDED_A_DAY: i32 = 2;
    pub(crate) const MEND_MINUTES: i64 = 400;
    pub(crate) const MEND_PENCE: i64 = 10;
    pub(crate) const SITE_DECAY: i32 = 2;
    pub(crate) const MENDED: i32 = 750;
    pub(crate) const CHILD_UNDER_AGE: i32 = 5;
    pub(crate) const HARD_WINTER_DAYS: i32 = 6;
    pub(crate) fn reasons(kind: WorkKind) -> Reasons {
        use Lesson as L;
        use Lived::{
            AllSown, ChildDied, Cold, Drought, FeverKilled, Learnt, TradersCame, WentShort,
        };
        match kind {
            WorkKind::Storehouse => &[
                (Learnt(L::StoreEmpty), 2),
                (Learnt(L::StoreLow), 1),
                (WentShort, 1),
            ],
            WorkKind::Channel => &[(Drought, 1), (Learnt(L::Heat), 1)],
            WorkKind::Mill => &[(Learnt(L::Glut), 2), (Learnt(L::Refilled), 1)],
            WorkKind::Smithy => &[
                (Learnt(L::LeftWorkless), 1),
                (Learnt(L::HungerAmidPlenty), 2),
                (Learnt(L::Glut), 1),
            ],
            WorkKind::Clearing => &[
                (AllSown, 1),
                (WentShort, 1),
                (Learnt(L::Crowded), 2),
                (Learnt(L::LeftHungry), 1),
                (Learnt(L::StockScarce), 2),
            ],
            WorkKind::Healer => &[(ChildDied, 1), (FeverKilled, 3)],
            WorkKind::Barn => &[
                (Cold, 1),
                (Learnt(L::Frost), 1),
                (Learnt(L::StockScarce), 1),
            ],
            WorkKind::Hall => &[
                (TradersCame, 1),
                (Learnt(L::LeftWorkless), 1),
                (Learnt(L::LeftAlone), 1),
                (Learnt(L::Shown), 2),
            ],
            _ => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    const SYSTEMS: [(&str, &str); 15] = [
        ("weather", include_str!("../systems/weather.rs")),
        ("hydrology", include_str!("../systems/hydrology.rs")),
        ("agriculture", include_str!("../systems/agriculture.rs")),
        ("economy", include_str!("../systems/economy.rs")),
        ("people", include_str!("../systems/people.rs")),
        ("demography", include_str!("../systems/demography.rs")),
        ("migration", include_str!("../systems/migration.rs")),
        ("fire", include_str!("../systems/fire.rs")),
        ("customs", include_str!("../systems/customs.rs")),
        ("faith", include_str!("../systems/faith.rs")),
        ("worship", include_str!("../systems/faith/worship.rs")),
        ("seen", include_str!("../systems/faith/seen.rs")),
        ("fever", include_str!("../systems/fever.rs")),
        ("shrines", include_str!("../systems/shrines.rs")),
        ("rival", include_str!("../systems/rival.rs")),
    ];
    const WORKS: (&str, &str) = ("works", include_str!("../systems/works.rs"));

    /// Without white space, and without who may see it, which differs here.
    fn squeezed(code: &str) -> String {
        let seen = code
            .replace("pub(crate) ", "")
            .replace("pub(super) ", "")
            .replace("pub ", "");
        let mut tight: String = seen.split_whitespace().collect();
        // Longer lines break elsewhere, and then end in a comma.
        for close in [")", "]", "}"] {
            tight = tight.replace(&format!(",{close}"), close);
        }
        tight
    }

    #[test]
    fn every_number_is_the_one_the_full_system_uses() {
        let own = include_str!("numbers.rs");
        let mut compared = 0;
        for (name, theirs) in SYSTEMS.into_iter().chain([WORKS]) {
            let from = own.find(&format!("pub(super) mod {name} {{")).expect(name);
            let to = from + own[from..].find("\n}\n").expect("a module ends");
            let theirs = squeezed(theirs);
            // One item at a time, each beginning at the margin of the module.
            for item in own[from..to].split("\n    pub(crate) ").skip(1) {
                let item = item.split("\n    #[").next().unwrap_or(item);
                let item = item.split("\n    ///").next().unwrap_or(item);
                if item.starts_with("type ") {
                    continue;
                }
                assert!(theirs.contains(&squeezed(item)), "{name}: {item}");
                compared += 1;
            }
        }
        assert!(compared > 150, "{compared}");
    }
}
