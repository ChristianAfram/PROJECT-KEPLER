//! How much is falling, and as what. The shader (`air.wesl`) draws it as
//! streaks with depth; it falls only while the sim says something is falling.

use kepler_sim::Homeland;

use super::sun::smooth;
use crate::scans::biome::Biome;

/// Share of the streaks of the lightest drizzle.
const FEWEST: f32 = 0.25;
/// Rate at which all streaks show, micrometres per hour.
const POURING: f32 = 6_000.0;
/// Below this it is snow, degrees C; blended over a degree.
const SNOW_BELOW_C: f32 = 0.5;

/// Share of all streaks or flakes that show at a rate, 0..=1.
pub fn share(rain_um_h: f32) -> f32 {
    if rain_um_h < 1.0 {
        return 0.0;
    }
    let share = (rain_um_h / POURING).sqrt().min(1.0);
    FEWEST + (1.0 - FEWEST) * share
}

/// 1 when it is cold enough for snow, in a land that knows snow. The sim only
/// says how much water falls; showing it as snow when freezing is the viewer's
/// reading of the temperature, not something the sim simulates.
pub fn snowiness(land: Homeland, temperature_c: f64) -> f32 {
    if Biome::of(land).snowless.is_none() {
        return 0.0;
    }
    1.0 - smooth(SNOW_BELOW_C - 0.5, SNOW_BELOW_C + 0.5, temperature_c as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaks_follow_the_sim() {
        assert_eq!(share(0.0), 0.0);
        assert!(share(200.0) >= 0.25);
        assert!(share(1_500.0) < share(4_000.0));
        assert_eq!(share(50_000.0), 1.0);
        let at = |c| snowiness(Homeland::Valley, c);
        assert!(at(-3.0) == 1.0 && at(4.0) == 0.0);
        assert_eq!(snowiness(Homeland::Desert, -3.0), 0.0);
    }
}
