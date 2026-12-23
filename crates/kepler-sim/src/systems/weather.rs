//! Weather: seasonal temperature and rainfall with seeded variation.
//!
//! Owns `world.weather`. Runs hourly; the run at tick T simulates the hour that
//! ended at T, and that hour decides which day and month it belongs to.
//! - A regime (Drought, Dry, Normal, Wet) scales rainfall by 0.25, 0.65, 1.0,
//!   1.45. At each month start it either persists or is redrawn from the
//!   long-run shares 6/22/50/22 % (a persistent Markov chain, mean spells of
//!   three to six months), so some years are bad and a few are terrible. A
//!   change emits `WeatherTurned` with no causes, kept in `regime_event`.
//! - While `drought_until > tick` the regime is Drought. The first run after the
//!   command emits `WeatherTurned` caused by it, even if it was Drought already.
//!   Droughts ordered during a drought are appended to it: when the years of one
//!   are over and the next in `droughts` takes over, another `WeatherTurned`
//!   cites that command and the turn before it, without which it would have
//!   ended sooner. So nothing is blamed on a command before or after its years.
//!   When the last one ends a fresh regime is drawn at once, always with a new
//!   uncaused event.
//! - Rain: a normal year brings about 800 mm, more in autumn and winter than in
//!   summer. Days are wet or dry as a whole; a wet day has one or two showers of
//!   a few hours. The day is planned from `Dice::new(seed, "weather-day",
//!   midnight)`, so its 24 runs agree.
//! - Each hour the fallen amount moves `Water::Sky -> Water::Falling` and is
//!   added to `rain_today_um`, which restarts with the first hour of a day: at
//!   the midnight run it still holds the whole day that just ended. `rain_um_h`
//!   is what fell in the hour just simulated.
//! - `HeavyRain`, once per day when `rain_today_um` passes 40 mm; kept in
//!   `heavy_rain`. Caused by `regime_event`, unless that is Dry or Drought: then
//!   it came in spite of the regime and has no cause.
//! - Temperature: yearly wave (0 C mid January, 18 C mid July), daily wave
//!   (coldest at 05:00), day-to-day noise. `cloud` is high when it rains.

use std::f64::consts::TAU;

use crate::clock::{DAY, Date, HOUR, MONTH, Season, Tick, YEAR};
use crate::dice::Dice;
use crate::events::EventKind;
use crate::ledger::Water;
use crate::systems::System;
use crate::world::{Regime, World};

/// Regimes with their long-run shares and rainfall factors, driest first.
const REGIMES: [(Regime, f64, f64); 4] = [
    (Regime::Drought, 0.06, 0.25),
    (Regime::Dry, 0.22, 0.65),
    (Regime::Normal, 0.50, 1.00),
    (Regime::Wet, 0.22, 1.45),
];
/// Chance per month that the regime persists without a redraw.
const REGIME_STAY: f64 = 0.65;

/// Rain of a year in which the regime is always Normal, micrometres.
const NORMAL_YEAR_UM: f64 = 800_000.0;
/// Share of days that are wet in the Normal regime.
const WET_DAY_SHARE: f64 = 0.40;
/// Share of wet days that are storms.
const STORM_SHARE: f64 = 0.04;
/// Mean depth of a storm relative to an ordinary wet day.
const STORM_FACTOR: f64 = 4.0;
/// Seasonal factors on wet-day depth. They average 1.
const SPRING_RAIN: f64 = 0.95;
const SUMMER_RAIN: f64 = 0.80;
const AUTUMN_RAIN: f64 = 1.15;
const WINTER_RAIN: f64 = 1.10;
/// Length of one shower, hours.
const SHOWER_MIN_H: usize = 2;
const SHOWER_MAX_H: usize = 5;
/// Chance that a wet day has a second shower (which may overlap the first).
const SECOND_SHOWER_SHARE: f64 = 0.35;
/// A day's rain beyond this is logged as `HeavyRain`, micrometres.
const HEAVY_RAIN_UM: i64 = 40_000;

/// Temperature, degrees C.
const TEMP_MEAN_C: f64 = 9.0;
const TEMP_YEAR_SWING_C: f64 = 9.0;
const TEMP_DAY_SWING_C: f64 = 4.0;
/// Standard deviation of the offset drawn for each day.
const TEMP_NOISE_C: f64 = 2.0;
const COLDEST_DAY_OF_YEAR: f64 = 15.0;
const COLDEST_HOUR: f64 = 5.0;

/// Cloud cover, 0..=1.
const CLOUD_RAINING: f64 = 0.95;
const CLOUD_WET_DAY: f64 = 0.70;
const CLOUD_DRY_DAY_MAX: f64 = 0.60;

pub struct Weather;

impl System for Weather {
    const NAME: &'static str = "weather";
    const PERIOD: Tick = HOUR;

    fn run(world: &mut World) {
        let start = world.tick - HOUR;
        update_regime(world, start);

        let midnight = start - start.rem_euclid(DAY);
        let hour = ((start - midnight) / HOUR) as usize;
        let plan = DayPlan::draw(world.seed, midnight, world.weather.regime);

        let rain = plan.rain_in(hour);
        fall(world, hour, rain);

        world.weather.temperature_c = temperature(world.tick, plan.temp_offset_c);
        world.weather.cloud = plan.cloud(rain);
    }
}

fn update_regime(world: &mut World, start: Tick) {
    let now = world.tick;
    world.weather.droughts.retain(|d| d.until > now);
    let turned = world.weather.regime_event;
    // Only a command ever causes a regime.
    let forced_by = world
        .events
        .get(turned)
        .and_then(|e| e.causes.first().copied());

    if let Some(drought) = world.weather.droughts.first() {
        let command = drought.event;
        if forced_by.is_none() {
            turn(world, Regime::Drought, &[command]);
        } else if forced_by != Some(command) {
            turn(world, Regime::Drought, &[command, turned]);
        }
        return;
    }
    if world.weather.drought_until.take().is_some() && forced_by.is_some() {
        let regime = draw_regime(&mut world.dice("weather-regime"));
        turn(world, regime, &[]);
        return;
    }

    if start.rem_euclid(MONTH) == 0 {
        let mut dice = world.dice("weather-regime");
        if !dice.chance(REGIME_STAY) {
            let regime = draw_regime(&mut dice);
            if regime != world.weather.regime {
                turn(world, regime, &[]);
            }
        }
    }
}

fn turn(world: &mut World, regime: Regime, causes: &[crate::ids::EventId]) {
    world.weather.regime = regime;
    world.weather.regime_event = world.emit(EventKind::WeatherTurned { regime }, causes);
}

fn draw_regime(dice: &mut Dice) -> Regime {
    let mut left = dice.unit();
    for (regime, share, _) in REGIMES {
        if left < share {
            return regime;
        }
        left -= share;
    }
    Regime::Wet
}

fn rain_factor(regime: Regime) -> f64 {
    REGIMES.iter().find(|r| r.0 == regime).map_or(1.0, |r| r.2)
}

/// Move this hour's rain out of the sky and note it if the day turns heavy.
fn fall(world: &mut World, hour: usize, um: i64) {
    if hour == 0 {
        world.weather.rain_today_um = 0;
    }
    let before = world.weather.rain_today_um;
    let um = world.water.transfer(Water::Sky, Water::Falling, um);
    world.weather.rain_um_h = um;
    world.weather.rain_today_um = before + um;

    if before <= HEAVY_RAIN_UM && before + um > HEAVY_RAIN_UM {
        let cause = match world.weather.regime {
            Regime::Drought | Regime::Dry => None,
            Regime::Normal | Regime::Wet => Some(world.weather.regime_event),
        };
        let kind = EventKind::HeavyRain { um: before + um };
        let event = world.emit(kind, cause.as_slice());
        world.weather.heavy_rain = Some((world.tick, event));
    }
}

/// Everything about one day that its 24 runs must agree on.
struct DayPlan {
    temp_offset_c: f64,
    dry_cloud: f64,
    /// Bit `h` set: it rains in hour `h`.
    wet_hours: u32,
    total_um: i64,
}

impl DayPlan {
    /// The regime scales how often it rains and how hard by the same amount, and
    /// draws nothing differently, so a change at midday keeps the shower times.
    fn draw(seed: u64, midnight: Tick, regime: Regime) -> Self {
        let mut dice = Dice::new(seed, "weather-day", midnight);
        let mut plan = Self {
            temp_offset_c: TEMP_NOISE_C * dice.bell(),
            dry_cloud: dice.range(0.0, CLOUD_DRY_DAY_MAX),
            wet_hours: 0,
            total_um: 0,
        };
        let scale = rain_factor(regime).sqrt();
        if !dice.chance(WET_DAY_SHARE * scale) {
            return plan;
        }

        let storm = if dice.chance(STORM_SHARE) {
            STORM_FACTOR
        } else {
            1.0
        };
        let season = match Date::at(midnight).season() {
            Season::Spring => SPRING_RAIN,
            Season::Summer => SUMMER_RAIN,
            Season::Autumn => AUTUMN_RAIN,
            Season::Winter => WINTER_RAIN,
        };
        // Exponential: many light days, a few very wet ones.
        let depth = -(1.0 - dice.unit()).ln();
        let days = (YEAR / DAY) as f64;
        let ordinary_um =
            NORMAL_YEAR_UM / (days * WET_DAY_SHARE * (1.0 + STORM_SHARE * (STORM_FACTOR - 1.0)));
        plan.total_um = (ordinary_um * storm * season * scale * depth).round() as i64;

        plan.wet_hours = shower(&mut dice);
        if dice.chance(SECOND_SHOWER_SHARE) {
            plan.wet_hours |= shower(&mut dice);
        }
        plan
    }

    /// The day's total spread evenly over its wet hours, exactly.
    fn rain_in(&self, hour: usize) -> i64 {
        if self.wet_hours & (1 << hour) == 0 {
            return 0;
        }
        let hours = i64::from(self.wet_hours.count_ones());
        let first = self.wet_hours.trailing_zeros() as usize;
        let remainder = if hour == first {
            self.total_um % hours
        } else {
            0
        };
        self.total_um / hours + remainder
    }

    fn cloud(&self, rain_um: i64) -> f64 {
        if rain_um > 0 {
            CLOUD_RAINING
        } else if self.wet_hours != 0 {
            CLOUD_WET_DAY
        } else {
            self.dry_cloud
        }
    }
}

/// Hour mask of one shower that ends before midnight.
fn shower(dice: &mut Dice) -> u32 {
    let length = SHOWER_MIN_H + dice.below(SHOWER_MAX_H - SHOWER_MIN_H + 1);
    let from = dice.below(24 - length + 1);
    ((1 << length) - 1) << from
}

fn temperature(tick: Tick, offset_c: f64) -> f64 {
    let day = tick.rem_euclid(YEAR) as f64 / DAY as f64;
    let hour = tick.rem_euclid(DAY) as f64 / HOUR as f64;
    let yearly = (TAU * (day - COLDEST_DAY_OF_YEAR) / (YEAR / DAY) as f64).cos();
    let daily = (TAU * (hour - COLDEST_HOUR) / 24.0).cos();
    TEMP_MEAN_C - TEMP_YEAR_SWING_C * yearly - TEMP_DAY_SWING_C * daily + offset_c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{self, Command};
    use crate::ids::EventId;
    use crate::sim::Sim;
    use crate::valley::Valley;

    fn world(seed: u64) -> World {
        World::found(seed, &Valley::generate(seed))
    }

    /// Weather alone, so that other systems cannot disturb these tests.
    fn step(w: &mut World) {
        w.tick += HOUR;
        Weather::run(w);
    }

    #[test]
    fn a_century_keeps_to_the_shares_and_the_rain() {
        const YEARS: i64 = 100;
        let mut w = world(1);
        let mut hours = [0i64; 4];
        let mut season_um = [0i64; 4];
        let (mut days_um, mut heavy_days, mut wet_days) = (0i64, 0usize, 0i64);
        let started = std::time::Instant::now();
        while w.tick < YEARS * YEAR {
            step(&mut w);
            let regime = w.weather.regime;
            hours[REGIMES.iter().position(|r| r.0 == regime).unwrap()] += 1;
            season_um[Date::at(w.tick - HOUR).season() as usize] += w.weather.rain_um_h;
            if w.tick % DAY == 0 {
                days_um += w.weather.rain_today_um;
                wet_days += i64::from(w.weather.rain_today_um > 0);
                heavy_days += usize::from(w.weather.rain_today_um > HEAVY_RAIN_UM);
            }
        }
        let took = started.elapsed();

        let shares = hours.map(|h| h as f64 / (YEARS * YEAR / HOUR) as f64);
        let mean_mm = days_um as f64 / 1000.0 / YEARS as f64;
        let turns = w
            .events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::WeatherTurned { .. }))
            .count();
        let heavy = w
            .events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::HeavyRain { .. }))
            .count();
        println!(
            "century: {took:?}; shares {shares:.3?}; {mean_mm:.0} mm/year; \
             season mm/year {:?}; wet days/year {}; turns {turns}; heavy {heavy}",
            season_um.map(|um| um / 1000 / YEARS),
            wet_days / YEARS,
        );

        for (got, (regime, want, _)) in shares.iter().zip(REGIMES) {
            assert!((got - want).abs() < want * 0.25 + 0.02, "{regime:?} {got}");
        }
        // 800 mm times the mean regime factor of 0.977.
        assert!((730.0..840.0).contains(&mean_mm), "{mean_mm} mm");
        let [_, summer, autumn, winter] = season_um;
        assert!(autumn > summer && winter > summer);
        assert_eq!(days_um, w.water.volume(Water::Sky));
        assert_eq!(w.water.balance(Water::Falling), days_um);
        assert_eq!(w.water.error(), 0);
        assert_eq!(heavy, heavy_days);
        assert!(heavy > 20, "{heavy} heavy days");
        let spell_months = (YEARS * 12) as f64 / turns as f64;
        assert!((2.5..8.0).contains(&spell_months), "{spell_months}");
    }

    fn cause_of_regime(w: &World) -> Option<EventId> {
        let turned = w.events.get(w.weather.regime_event).unwrap();
        turned.causes.first().copied()
    }

    #[test]
    fn a_drought_command_turns_at_once_and_ends_on_time() {
        let mut w = world(2);
        for _ in 0..1000 {
            step(&mut w);
        }
        let command = commands::apply(&mut w, Command::Drought { years: 2 });
        let end = w.tick + 2 * YEAR;
        step(&mut w);
        assert_eq!(w.weather.regime, Regime::Drought);
        assert_eq!(cause_of_regime(&w), Some(command));
        let turned = w.weather.regime_event;
        while w.tick < end - HOUR {
            step(&mut w);
            assert_eq!(w.weather.regime_event, turned);
        }
        step(&mut w);
        assert_eq!(w.tick, end);
        assert_eq!(w.weather.drought_until, None);
        assert!(w.weather.droughts.is_empty());
        assert_ne!(w.weather.regime_event, turned);
        assert_eq!(cause_of_regime(&w), None);
    }

    #[test]
    fn overlapping_droughts_are_each_cited_for_their_own_years() {
        let mut w = world(2);
        let first = commands::apply(&mut w, Command::Drought { years: 1 });
        step(&mut w);
        let second = commands::apply(&mut w, Command::Drought { years: 1 });
        while w.tick < YEAR - HOUR {
            step(&mut w);
            assert_eq!(cause_of_regime(&w), Some(first));
        }
        let turned = w.weather.regime_event;
        while w.tick < 2 * YEAR - HOUR {
            step(&mut w);
            assert_eq!(w.weather.regime, Regime::Drought);
            let causes = &w.events.get(w.weather.regime_event).unwrap().causes;
            assert_eq!(causes, &[second, turned]);
        }
        step(&mut w);
        assert_eq!(cause_of_regime(&w), None);
        assert_eq!(w.weather.drought_until, None);
    }

    #[test]
    fn two_runs_are_identical() {
        let run = || {
            let mut sim = Sim::new(7);
            sim.apply(Command::Drought { years: 1 });
            let mut w = sim.world().clone();
            for _ in 0..3 * YEAR / HOUR {
                step(&mut w);
            }
            w.hash()
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn temperature_follows_the_year_and_the_day() {
        let january = temperature(15 * DAY + 5 * HOUR, 0.0);
        let july = temperature(195 * DAY + 17 * HOUR, 0.0);
        assert!((january + TEMP_DAY_SWING_C).abs() < 0.1, "{january}");
        assert!((july - 22.0).abs() < 0.1, "{july}");
    }
}
