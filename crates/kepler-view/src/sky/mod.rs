//! Sky: sun, moonlight, cloud, rain and snow, all driven by the sim.
//!
//! CONTRACT.
//! - Sun: a `DirectionalLight` whose direction follows `Timeline::now()` smoothly:
//!   rises in the east about 6, highest in the south at noon, sets in the west about
//!   18; higher and longer days in summer, lower and shorter in winter. Bevy's
//!   `Atmosphere` (see the crate's `examples/3d/atmosphere.rs`) colours the sky.
//!   Cascaded shadows good from doorstep to a few km.
//! - Exposure: the camera uses `ev100: 13`. The probe picture was washed out: tune
//!   illuminance, exposure and haze so noon is bright but saturated, dawn and dusk are
//!   golden, and night is dark blue yet readable (moon light and ambient), with
//!   stars if cheap. You may add components to `MainCamera` and change its
//!   `Exposure` from here; do not edit camera.rs.
//! - Weather: `cloud` dims and greys sun and sky smoothly; `rain_um_h > 0` shows
//!   rain falling near the camera (a few hundred to 2,000 streaks from one shared
//!   mesh, density by intensity, visible from village view) with cooler light and
//!   haze; below about 0.5 C it is snow. No rain in the sim, no rain on screen.
//! - Distance haze that gives the 64 km valley depth without hiding the mountains.
//! - Changes ease over a second or two of real time; at 100x day and night must not
//!   strobe (soften the swing as speed rises).

use bevy::prelude::*;

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, _app: &mut App) {}
}
