//! What should be heard, worked out from what the sim says and where the
//! camera is. Pure: the same [`Ears`] give the same [`Mix`].

use kepler_sim::Homeland;
use kepler_sim::clock::{DAY, HOUR, MONTH};
use kepler_sim::world::Regime;

use crate::screen::Screen;
use crate::settings::Voice;
use crate::sky::{snowiness, sun};

/// A looping bed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    WindOpen,
    WindTrees,
    WindSnow,
    WindDunes,
    RainLight,
    RainHeavy,
    Brook,
    River,
    BirdsMeadow,
    BirdsWoods,
    Crickets,
    InsectsDry,
    Village,
    Fire,
}

impl Layer {
    pub const ALL: [Self; 14] = [
        Self::WindOpen,
        Self::WindTrees,
        Self::WindSnow,
        Self::WindDunes,
        Self::RainLight,
        Self::RainHeavy,
        Self::Brook,
        Self::River,
        Self::BirdsMeadow,
        Self::BirdsWoods,
        Self::Crickets,
        Self::InsectsDry,
        Self::Village,
        Self::Fire,
    ];

    pub fn file(self) -> &'static str {
        match self {
            Self::WindOpen => "wind_open",
            Self::WindTrees => "wind_trees",
            Self::WindSnow => "wind_snow",
            Self::WindDunes => "wind_dunes",
            Self::RainLight => "rain_light",
            Self::RainHeavy => "rain_heavy",
            Self::Brook => "brook",
            Self::River => "river",
            Self::BirdsMeadow => "birds_meadow",
            Self::BirdsWoods => "birds_woods",
            Self::Crickets => "crickets",
            Self::InsectsDry => "insects_dry",
            Self::Village => "village",
            Self::Fire => "fire",
        }
    }

    fn voice(self) -> Voice {
        match self {
            Self::Village | Self::Fire => Voice::Village,
            _ => Voice::Nature,
        }
    }
}

/// A sound heard now and then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Single {
    Thunder,
    Owl,
    Bird,
    Crow,
    Hammer,
    Axe,
    Hoe,
}

impl Single {
    pub const ALL: [Self; 7] = [
        Self::Thunder,
        Self::Owl,
        Self::Bird,
        Self::Crow,
        Self::Hammer,
        Self::Axe,
        Self::Hoe,
    ];

    /// The takes to choose from, each with its length in seconds.
    pub fn files(self) -> &'static [(&'static str, f32)] {
        match self {
            Self::Thunder => &[
                ("thunder_1", 13.0),
                ("thunder_2", 13.6),
                ("thunder_3", 13.6),
            ],
            Self::Owl => &[("owl_1", 3.0), ("owl_2", 2.8)],
            Self::Bird => &[("bird_1", 2.1), ("bird_2", 1.6), ("bird_3", 2.2)],
            Self::Crow => &[("crow_1", 1.1), ("crow_2", 2.0), ("crow_3", 2.0)],
            Self::Hammer => &[("hammer_1", 1.0), ("hammer_2", 1.6), ("hammer_3", 1.1)],
            Self::Axe => &[("axe_1", 0.9), ("axe_2", 1.2), ("axe_3", 0.9)],
            Self::Hoe => &[("hoe_1", 0.7), ("hoe_2", 0.9), ("hoe_3", 0.9)],
        }
    }

    /// Which of [`Ears::workers`] makes it, for the sounds of work.
    pub fn trade(self) -> Option<usize> {
        match self {
            Self::Hoe => Some(0),
            Self::Axe => Some(1),
            Self::Hammer => Some(2),
            _ => None,
        }
    }
}

/// What the mix is made from.
#[derive(Clone, Copy, Debug)]
pub struct Ears {
    pub land: Homeland,
    /// 1 to 12.
    pub month: u8,
    /// 0 to 23.
    pub hour: u8,
    pub rain_um_h: i64,
    pub temperature_c: f64,
    /// 0 to 1.
    pub cloud: f64,
    pub regime: Regime,
    pub river_level_mm: i32,
    /// From the camera, metres.
    pub river_m: f32,
    pub square_m: f32,
    /// Camera above the ground, metres.
    pub height_m: f32,
    /// Residents awake and out of doors.
    pub people_out: u32,
    /// Farmers, woodcutters and crafters at work near the camera.
    pub workers: [u32; 3],
    /// To the nearest house with its fire going.
    pub hearth_m: Option<f32>,
    pub speed: u32,
    pub screen: Screen,
    /// Volume of the nature and village groups, 0 to 1.
    pub nature: f32,
    pub village: f32,
}

/// How often a single is wanted and how loud.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Often {
    pub per_minute: f32,
    pub level: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mix {
    beds: [f32; Layer::ALL.len()],
    singles: [Often; Single::ALL.len()],
}

impl Mix {
    pub fn bed(&self, layer: Layer) -> f32 {
        self.beds[layer as usize]
    }

    pub fn single(&self, single: Single) -> Often {
        self.singles[single as usize]
    }
}

/// Above this the days run by too fast for single sounds.
pub const RACING: u32 = 5;
/// Nothing of the village carries further, metres.
const VILLAGE_M: f32 = 600.0;

/// 0 at `from` and below, 1 at `to` and above.
fn rise(from: f32, to: f32, x: f32) -> f32 {
    sun::smooth(from, to, x)
}

/// How much of the day it is: 0 at night, 1 from dawn to dusk.
fn daylight(month: u8, hour: u8) -> f32 {
    let minutes = (i64::from(month) - 1) * MONTH + 15 * DAY + i64::from(hour) * HOUR;
    let elevation = sun::elevation_deg(sun::sun_direction(minutes as f64));
    rise(-6.0, 3.0, elevation)
}

pub fn mix(ears: &Ears) -> Mix {
    use Homeland::{Desert, Snow, Valley, Woods};
    let mut beds = [0.0; Layer::ALL.len()];
    let mut put = |layer: Layer, level: f32| beds[layer as usize] = level;

    let snow = snowiness(ears.land, ears.temperature_c);
    // Snow falls without a sound.
    let rain = ears.rain_um_h as f32 * (1.0 - snow);
    let downpour = rise(1_500.0, 6_000.0, rain);
    let dry = 1.0 - downpour;
    put(
        Layer::RainLight,
        0.8 * rise(0.0, 1_200.0, rain) * (1.0 - 0.5 * downpour),
    );
    put(Layer::RainHeavy, downpour);

    let day = daylight(ears.month, ears.hour);
    let night = 1.0 - day;
    let warm_half = (4..=9).contains(&ears.month);
    let temperate = matches!(ears.land, Valley | Woods);
    // What is heard close to the ground is lost high above it.
    let low = 1.0 - rise(40.0, 500.0, ears.height_m);
    let high = rise(5.0, 600.0, ears.height_m);

    let weather = match ears.regime {
        Regime::Cold => 1.2,
        Regime::Wet => 1.1,
        Regime::Normal => 1.0,
        Regime::Dry | Regime::Drought => 0.85,
    };
    let blow = weather * (0.7 + 0.3 * ears.cloud as f32);
    let open = blow * (0.25 + 0.55 * high);
    let trees = blow * 0.45 * (1.0 - high);
    match ears.land {
        Valley => {
            put(Layer::WindOpen, open);
            put(Layer::WindTrees, 0.5 * trees);
        }
        Woods => {
            put(Layer::WindOpen, blow * 0.7 * high);
            put(Layer::WindTrees, trees);
        }
        Snow => {
            let frozen = 1.0 - rise(-1.0, 3.0, ears.temperature_c as f32);
            put(Layer::WindSnow, (open + 0.15 * blow) * frozen);
            put(Layer::WindOpen, open * (1.0 - frozen));
        }
        Desert => {
            put(Layer::WindDunes, open + 0.15 * blow);
        }
    }

    // A frozen river hardly murmurs.
    let near_river = 1.0 - rise(60.0, 700.0, ears.river_m);
    let water = near_river * (1.0 - 0.8 * snow);
    let level = ears.river_level_mm as f32;
    let full = rise(500.0, 1_300.0, level);
    let strength = water * (0.35 + 0.65 * rise(100.0, 2_000.0, level));
    put(Layer::Brook, strength * (1.0 - full));
    put(Layer::River, strength * full);

    let birds = if temperate && warm_half {
        day * dry * low
    } else {
        0.0
    };
    match ears.land {
        Valley => {
            put(Layer::BirdsMeadow, 0.6 * birds);
            put(Layer::BirdsWoods, 0.15 * birds);
        }
        Woods => put(Layer::BirdsWoods, 0.8 * birds),
        Desert | Snow => {}
    }

    let warm_night = night * dry * low * rise(8.0, 15.0, ears.temperature_c as f32);
    match ears.land {
        Valley | Woods => put(Layer::Crickets, 0.6 * warm_night),
        Desert => put(Layer::InsectsDry, 0.45 * warm_night),
        Snow => {}
    }

    let near_square = 1.0 - rise(40.0, VILLAGE_M, ears.square_m);
    let crowd = (ears.people_out.min(30) as f32 / 30.0).sqrt();
    put(Layer::Village, 0.7 * near_square * crowd);
    let hearth = ears.hearth_m.map_or(0.0, |m| 1.0 - rise(8.0, 70.0, m));
    put(Layer::Fire, 0.6 * hearth);

    // Time standing still, menus and the title.
    let still = ears.speed == 0 || ears.screen == Screen::Paused;
    let hush = match ears.screen {
        Screen::Title => 0.5,
        // Nothing of a village is heard from orbit.
        Screen::Planet => 0.0,
        _ if still => 0.15,
        _ if ears.speed > RACING => 0.6,
        _ => 1.0,
    };
    for layer in Layer::ALL {
        let gain = match layer.voice() {
            Voice::Village => ears.village,
            _ => ears.nature,
        };
        beds[layer as usize] *= hush * gain;
    }

    let mut singles = [Often::default(); Single::ALL.len()];
    if !still && ears.screen == Screen::Playing && ears.speed <= RACING {
        let mut put = |single: Single, per_minute: f32, level: f32| {
            if per_minute > 0.0 && level > 0.0 {
                singles[single as usize] = Often { per_minute, level };
            }
        };
        let nature = ears.nature;
        let stormy = rain >= 3_000.0 && ears.temperature_c >= 12.0;
        put(Single::Thunder, if stormy { 1.2 } else { 0.0 }, nature);
        let owls = match ears.land {
            Woods => 0.8,
            Valley => 0.35,
            Desert | Snow => 0.0,
        };
        put(Single::Owl, owls * night * dry, 0.8 * low * nature);
        let calls = if temperate && warm_half { 3.0 } else { 0.0 };
        put(Single::Bird, calls * day * dry, 0.6 * low * nature);
        let crows = match ears.land {
            Snow => 1.2,
            Valley | Woods if !warm_half => 0.6,
            _ => 0.0,
        };
        put(Single::Crow, crows * day * dry, 0.6 * low * nature);
        for work in [Single::Hoe, Single::Axe, Single::Hammer] {
            let hands = work.trade().map_or(0, |trade| ears.workers[trade]);
            put(work, (hands as f32 * 4.0).min(24.0), 0.8 * ears.village);
        }
    }
    Mix { beds, singles }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mild spring noon in the valley, at the village.
    fn noon() -> Ears {
        Ears {
            land: Homeland::Valley,
            month: 5,
            hour: 12,
            rain_um_h: 0,
            temperature_c: 16.0,
            cloud: 0.3,
            regime: Regime::Normal,
            river_level_mm: 800,
            river_m: 100.0,
            square_m: 60.0,
            height_m: 20.0,
            people_out: 30,
            workers: [3, 2, 1],
            hearth_m: Some(15.0),
            speed: 1,
            screen: Screen::Playing,
            nature: 1.0,
            village: 1.0,
        }
    }

    fn with(change: impl Fn(&mut Ears)) -> Mix {
        let mut ears = noon();
        change(&mut ears);
        mix(&ears)
    }

    fn rain(m: &Mix) -> f32 {
        m.bed(Layer::RainLight) + m.bed(Layer::RainHeavy)
    }

    fn wind(m: &Mix) -> f32 {
        [
            Layer::WindOpen,
            Layer::WindTrees,
            Layer::WindSnow,
            Layer::WindDunes,
        ]
        .iter()
        .map(|l| m.bed(*l))
        .sum()
    }

    #[test]
    fn sound_rain_rises_with_the_rain_and_snow_is_silent() {
        let heard: Vec<f32> = [0, 200, 800, 2_000, 4_000, 9_000]
            .iter()
            .map(|um| rain(&with(|e| e.rain_um_h = *um)))
            .collect();
        assert_eq!(heard[0], 0.0);
        assert!(heard.windows(2).all(|w| w[0] < w[1]), "{heard:?}");
        let snow = with(|e| {
            (e.land, e.month, e.temperature_c, e.rain_um_h) = (Homeland::Snow, 1, -8.0, 5_000);
        });
        assert_eq!(rain(&snow), 0.0);
        assert!(snow.bed(Layer::WindSnow) > 0.0);
    }

    #[test]
    fn sound_birds_sing_by_day_in_the_warm_half_and_not_in_heavy_rain() {
        let day = mix(&noon());
        assert!(day.bed(Layer::BirdsMeadow) > 0.0);
        assert!(day.single(Single::Bird).per_minute > 0.0);
        for silent in [
            with(|e| e.hour = 1),
            with(|e| e.month = 1),
            with(|e| e.rain_um_h = 8_000),
            with(|e| e.land = Homeland::Desert),
        ] {
            assert_eq!(silent.bed(Layer::BirdsMeadow), 0.0);
            assert_eq!(silent.bed(Layer::BirdsWoods), 0.0);
            assert_eq!(silent.single(Single::Bird).per_minute, 0.0);
        }
    }

    #[test]
    fn sound_insects_on_warm_nights_and_owls_in_woods_and_valley() {
        let night = with(|e| e.hour = 1);
        assert!(night.bed(Layer::Crickets) > 0.0);
        assert_eq!(mix(&noon()).bed(Layer::Crickets), 0.0);
        let cold = with(|e| (e.hour, e.temperature_c) = (1, 2.0));
        assert_eq!(cold.bed(Layer::Crickets), 0.0);
        assert!(night.single(Single::Owl).per_minute > 0.0);
        assert_eq!(mix(&noon()).single(Single::Owl).per_minute, 0.0);
        let desert = with(|e| (e.hour, e.land) = (1, Homeland::Desert));
        assert_eq!(desert.single(Single::Owl).per_minute, 0.0);
        assert!(desert.bed(Layer::InsectsDry) > 0.0 && desert.bed(Layer::WindDunes) > 0.0);
    }

    #[test]
    fn sound_river_follows_its_distance_and_level() {
        let water = |m: &Mix| m.bed(Layer::Brook) + m.bed(Layer::River);
        assert!(water(&mix(&noon())) > water(&with(|e| e.river_m = 400.0)));
        assert_eq!(water(&with(|e| e.river_m = 2_000.0)), 0.0);
        let low = with(|e| e.river_level_mm = 300);
        let high = with(|e| e.river_level_mm = 2_000);
        assert!(water(&high) > water(&low));
        assert!(low.bed(Layer::Brook) > 0.0 && low.bed(Layer::River) == 0.0);
        assert!(high.bed(Layer::River) > 0.0 && high.bed(Layer::Brook) == 0.0);
    }

    #[test]
    fn sound_village_fades_with_distance_and_wind_grows_with_height() {
        let village = |m: f32| with(|e| e.square_m = m).bed(Layer::Village);
        assert!(village(60.0) > village(300.0) && village(300.0) > 0.0);
        assert_eq!(village(1_000.0), 0.0);
        assert_eq!(with(|e| e.people_out = 0).bed(Layer::Village), 0.0);
        assert_eq!(with(|e| e.hearth_m = None).bed(Layer::Fire), 0.0);
        assert!(mix(&noon()).bed(Layer::Fire) > 0.0);
        assert!(wind(&with(|e| e.height_m = 800.0)) > wind(&mix(&noon())));
    }

    #[test]
    fn sound_of_work_only_while_there_is_work() {
        let idle = with(|e| e.workers = [0; 3]);
        for single in [Single::Hammer, Single::Axe, Single::Hoe] {
            assert_eq!(idle.single(single).per_minute, 0.0, "{single:?}");
        }
        let one = with(|e| e.workers = [1, 0, 0]);
        let three = with(|e| e.workers = [3, 0, 0]);
        assert!(one.single(Single::Hoe).per_minute > 0.0);
        assert!(three.single(Single::Hoe).per_minute > one.single(Single::Hoe).per_minute);
        assert_eq!(one.single(Single::Axe).per_minute, 0.0);
    }

    #[test]
    fn sound_thunder_only_in_heavy_warm_rain() {
        let thunder = |m: Mix| m.single(Single::Thunder).per_minute;
        assert!(thunder(with(|e| e.rain_um_h = 6_000)) > 0.0);
        assert_eq!(thunder(with(|e| e.rain_um_h = 1_000)), 0.0);
        assert_eq!(
            thunder(with(|e| (e.rain_um_h, e.temperature_c) = (6_000, 4.0))),
            0.0
        );
    }

    #[test]
    fn sound_racing_and_paused_time_drop_the_singles() {
        let usual = mix(&noon());
        let racing = with(|e| e.speed = 25);
        let paused = with(|e| e.screen = Screen::Paused);
        let stopped = with(|e| e.speed = 0);
        for quiet in [racing, paused, stopped] {
            assert!(
                Single::ALL
                    .iter()
                    .all(|s| quiet.single(*s).per_minute == 0.0)
            );
        }
        assert!(racing.bed(Layer::WindOpen) < usual.bed(Layer::WindOpen));
        assert!(paused.bed(Layer::WindOpen) > 0.0);
        assert!(paused.bed(Layer::WindOpen) < 0.25 * usual.bed(Layer::WindOpen));
        assert_eq!(paused.bed(Layer::WindOpen), stopped.bed(Layer::WindOpen));
        let title = with(|e| e.screen = Screen::Title);
        assert_eq!(title.bed(Layer::WindOpen), 0.5 * usual.bed(Layer::WindOpen));
    }

    #[test]
    fn sound_volume_at_zero_silences_everything() {
        let none = with(|e| (e.nature, e.village, e.rain_um_h) = (0.0, 0.0, 9_000));
        assert_eq!(none, Mix::default());
    }
}
