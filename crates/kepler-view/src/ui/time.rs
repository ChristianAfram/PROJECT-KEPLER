//! Date, vital signs and time controls.
//!
//! CONTRACT. Fills `Slot::Top` and `Slot::Bottom`.
//! - Top bar, one line, readable at a glance: date as "14 March, year 12" with hour,
//!   season; weather (sun, cloud, rain, drought) and temperature; then residents,
//!   granary in days of food, price, hungry count, each with a small trend mark
//!   against a month ago and coloured only when something is wrong. A click on
//!   the residents figure selects `Selection::Village`.
//! - Bottom bar: Pause, 1x, 5x, 25x, 100x from `bridge::SPEEDS` with the current one
//!   `Active`; next to them the rate in words, computed from the multiplier:
//!   "25x: 1 sim day a minute", "paused". Then "+1 day", "+1 month", "+1 year",
//!   which call `Timeline::skip` (same systems, run headless) and then show for a
//!   few seconds what changed (deaths, births, left, harvest).
//! - Keys: Space toggles pause, 1-4 choose speeds.
//! - Text updates only when its value changes.

use bevy::prelude::*;

pub struct TimePlugin;

impl Plugin for TimePlugin {
    fn build(&self, _app: &mut App) {}
}
