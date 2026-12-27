//! What sets the place of one village apart from the land its people know.
//!
//! A homeland's [`Profile`](crate::homeland::Profile) is the land as its people have it
//! in mind: one climate, one soil. A [`Locale`] is where a village really stands on the
//! planet: warmer or drier, on better or poorer ground, at a brook or a great river.
//! Weather, crops, herds and forest then behave differently because the numbers
//! differ, in the full model and in the counted one alike. A world that stands on no
//! planet has none and lives by its profile alone.
//!
//! `approximate`: only [`SHARE`] of what differs counts. A profile is a whole of
//! numbers that were weighed against each other for one climate, and the planet's
//! belts are far wider than what its crops would bear: people sow what suits the
//! place, and that is all of the difference that is left. The weather comes by
//! regions with sharp edges.

use serde::{Deserialize, Serialize};

use crate::events::FoodSource;
use crate::homeland::{Climate, Drinks, Homeland, Living, Winter};
use crate::planet::Site;
use crate::planet::local::winter;
use crate::planet::sites::{Reason, worth};
use crate::planet::sphere::{Dir, dot};
use crate::world::Land;

/// The share of what a place has other than its homeland that its weather keeps. With
/// more, a valley's grain no longer ripens in the hot half of its belt; with less, all
/// places are alike.
const SHARE: f64 = 0.4;
/// The same for soil, water and wood.
const GROUND: f64 = 0.5;
const MOST_FOREST_PERMILLE: i32 = 950;
/// Places over the planet from which the weather is dealt out, some 360 km apart.
const REGIONS: u32 = 96;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Locale {
    /// What the dice of the weather are thrown by: one for all of a region, so that
    /// neighbours have their droughts together.
    pub sky: u64,
    /// Added to the mean of the year and to half its span, degrees C.
    pub warmer_c: f64,
    pub swing_c: f64,
    /// Factor on the rain of a year, and what each season's share has more.
    pub rain: f64,
    pub season_rain: [f64; 4],
    /// Factors on what a field bears, on the water that comes from afar and what
    /// lives in it, and on the forest.
    pub soil: f64,
    pub water: f64,
    pub wood: f64,
    /// Days on which winter ends and begins, where it rules the year.
    pub winter: Option<(i32, i32)>,
}

/// What a good place of each land has of water, soil and wood, 0 to 1: that is what
/// its profile stands for.
fn usual(homeland: Homeland) -> [f64; 3] {
    match homeland {
        Homeland::Valley => [0.9, 0.9, 0.4],
        Homeland::Desert => [0.95, 0.75, 1.0],
        Homeland::Woods => [0.9, 0.85, 0.85],
        Homeland::Snow => [0.9, 0.2, 0.7],
    }
}

impl Locale {
    pub fn of(site: &Site, planet: u64) -> Self {
        let off = &site.climate.off;
        let (usual, worth) = (usual(site.homeland), worth(site.homeland));
        let factor = |n: usize, reason: Reason| {
            let here = f64::from(site.reasons.get(reason)) / worth[n];
            1.0 + GROUND * (here / usual[n] - 1.0)
        };
        let usual_climate = &site.homeland.profile().climate;
        let (warmer_c, swing_c) = (SHARE * off.warmer_c, SHARE * off.swing_c);
        let (mean_c, year_swing_c) = year(usual_climate, warmer_c, swing_c);
        Self {
            sky: region(site.place, planet),
            warmer_c,
            swing_c,
            winter: (usual_climate.winter.as_ref()).and_then(|_| winter(mean_c, year_swing_c)),
            rain: off.rain.powf(SHARE),
            season_rain: off.season_rain.map(|s| SHARE * s),
            soil: factor(1, Reason::Soil),
            water: factor(0, Reason::Water),
            wood: factor(2, Reason::Wood),
        }
    }

    pub fn climate(&self, usual: &Climate) -> Climate {
        let (mean_c, year_swing_c) = year(usual, self.warmer_c, self.swing_c);
        let mut season_rain = usual.season_rain;
        for (rain, more) in season_rain.iter_mut().zip(self.season_rain) {
            *rain += more;
        }
        Climate {
            normal_year_um: usual.normal_year_um * self.rain,
            season_rain,
            mean_c,
            year_swing_c,
            winter: self.winter.map(|(ends, begins)| Winter { ends, begins }),
            ..*usual
        }
    }

    pub fn land(&self, usual: Land) -> Land {
        let forest = f64::from(usual.forest_permille) * self.wood;
        let forest_permille = (forest.round() as i32).min(MOST_FOREST_PERMILLE);
        // As in `Valley::land`: woodland holds the rain.
        let held = (forest_permille - usual.forest_permille) / 5;
        Land {
            forest_permille,
            runoff_permille: (usual.runoff_permille - held).clamp(200, 320),
            ..usual
        }
    }

    /// Factor on how much of a wild stock or grove the place can hold.
    pub fn holds(&self, living: &Living) -> f64 {
        if living.source == FoodSource::Fish || living.drinks == Drinks::River {
            self.water
        } else {
            1.0
        }
    }
}

/// The mean of the year and half its span.
fn year(usual: &Climate, warmer_c: f64, swing_c: f64) -> (f64, f64) {
    let swing = (usual.year_swing_c + swing_c).max(0.0);
    (usual.mean_c + warmer_c, swing)
}

/// The dice of the region in which a place lies.
fn region(place: Dir, planet: u64) -> u64 {
    // Points on a spiral from pole to pole, which lie evenly.
    const GOLDEN: f64 = 2.399_963_229_728_653;
    let point = |n: &u32| {
        let z = 1.0 - (2.0 * f64::from(*n) + 1.0) / f64::from(REGIONS);
        let (sin, cos) = (GOLDEN * f64::from(*n)).sin_cos();
        let round = (1.0 - z * z).sqrt();
        dot([round * cos, round * sin, z], place)
    };
    let nearest = (0..REGIONS).max_by(|a, b| point(a).total_cmp(&point(b)));
    let mut hash = blake3::Hasher::new();
    hash.update(b"weather region");
    hash.update(&planet.to_le_bytes());
    hash.update(&nearest.unwrap_or_default().to_le_bytes());
    let mut seed = [0; 8];
    hash.finalize_xof().fill(&mut seed);
    u64::from_le_bytes(seed) >> 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::MONTH;
    use crate::coarse::log::Told;
    use crate::coarse::look::Unwatched;
    use crate::gods::WithGods;
    use crate::planet::Planet;

    /// Nothing that differs.
    const PLAIN: Locale = Locale {
        sky: 5,
        warmer_c: 0.0,
        swing_c: 0.0,
        rain: 1.0,
        season_rain: [0.0; 4],
        soil: 1.0,
        water: 1.0,
        wood: 1.0,
        winter: None,
    };

    /// What a hectare bears in the mean of 60 years, permille of what a perfect one
    /// of the homeland does.
    fn crop(homeland: Homeland, locale: Locale) -> f64 {
        let mut counts = Unwatched::first(homeland, 3, locale, WithGods::Off).counts;
        counts.step_months(12 * 60, &mut Default::default());
        let of = |told: &Told| match told {
            Told::Harvest { permille, .. } => Some(f64::from(*permille)),
            _ => None,
        };
        let years: Vec<f64> = (counts.log.entries().iter())
            .filter_map(|e| of(&e.told))
            .collect();
        locale.soil * years.iter().sum::<f64>() / years.len().max(1) as f64
    }

    #[test]
    fn a_place_like_its_homeland_has_its_climate_and_its_land() {
        for homeland in Homeland::ALL {
            let usual = &homeland.profile().climate;
            let winter = usual.winter.map(|w| (w.ends, w.begins));
            let here = Locale { winter, ..PLAIN }.climate(usual);
            assert_eq!(format!("{here:?}"), format!("{usual:?}"));
            let land = crate::valley::Valley::generate_in(homeland, 3).land();
            assert_eq!(PLAIN.land(land), land);
        }
    }

    #[test]
    fn crops_follow_the_place() {
        let valley = crop(Homeland::Valley, PLAIN);
        let dry = Locale { rain: 0.5, ..PLAIN };
        let poor = Locale { soil: 0.6, ..PLAIN };
        assert!(crop(Homeland::Valley, dry) < 0.9 * valley);
        assert!(crop(Homeland::Valley, poor) < 0.7 * valley);
        let winter = Homeland::Woods.profile().climate.winter;
        let woods = Locale {
            winter: winter.map(|w| (w.ends, w.begins)),
            ..PLAIN
        };
        let cold = Locale {
            warmer_c: -3.0,
            ..woods
        };
        assert!(crop(Homeland::Woods, cold) < 0.9 * crop(Homeland::Woods, woods));
    }

    #[test]
    fn the_first_villages_stay_near_what_their_people_know() {
        for seed in 1..=3 {
            let planet = Planet::new(seed);
            for site in planet.first_sites().expect("room for four") {
                let here = Locale::of(&site, seed);
                let winter = site.homeland.profile().climate.winter;
                let plain = Locale {
                    sky: here.sky,
                    winter: winter.map(|w| (w.ends, w.begins)),
                    ..PLAIN
                };
                let share = crop(site.homeland, here) / crop(site.homeland, plain);
                assert!((0.75..1.7).contains(&share), "{seed} {site:?}: {share}");
            }
        }
    }

    #[test]
    fn neighbours_have_the_same_weather_and_far_places_another() {
        let planet = Planet::new(2);
        let sites = planet.all_sites();
        let skies: Vec<u64> = sites.iter().map(|s| Locale::of(s, 2).sky).collect();
        let mut different = skies.clone();
        different.sort_unstable();
        different.dedup();
        assert!(different.len() > 10, "{}", different.len());
        let (mut near, mut alike) = (0, 0);
        for (n, a) in sites.iter().enumerate().step_by(7) {
            for (m, b) in sites.iter().enumerate() {
                let closer = dot(a.place, b.place) > (50.0_f64 / 1000.0).cos();
                if n != m && closer {
                    near += 1;
                    alike += usize::from(skies[n] == skies[m]);
                }
            }
        }
        assert!(alike * 10 > near * 7, "{alike} of {near}");
    }

    #[test]
    fn whoever_looks_finds_the_same_weather_as_who_counts() {
        let planet = Planet::new(2);
        for site in planet.first_sites().expect("room for four") {
            let far = Unwatched::first(site.homeland, 2, Locale::of(&site, 2), WithGods::Off);
            let (mut sim, mut counts) = (far.clone().look(), far.counts);
            for _ in 0..24 {
                sim.advance(MONTH);
                counts.step_months(1, &mut Default::default());
                assert_eq!(sim.world().weather.regime, counts.sky.regime);
            }
            assert_eq!(sim.world().locale, Some(Locale::of(&site, 2)));
            let again = Unwatched::leave(sim).look();
            assert_eq!(again.world().locale, Some(Locale::of(&site, 2)));
        }
    }
}
