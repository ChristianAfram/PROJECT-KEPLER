//! Interventions and the "what if" comparison.
//!
//! CONTRACT. Fills `Slot::Corner`.
//! - Three interventions, each a row with a stepper for the amount and a button:
//!   Drought (1-5 years, start 3), Rain (20-200 mm, start 60), Gift of grain (5-100 t,
//!   start 20). The button calls `Timeline::command`, then selects the event.
//! - Each row also has "What if?", which calls `WhatIf::start` with the same command
//!   and a chosen horizon (5, 10 or 20 years), leaving the live world alone. While
//!   running show that it is.
//! - The result panel (above the rows, closable) compares both branches from
//!   `WhatIf::result`: title in words ("If the drought comes, 10 years on"), two
//!   small line charts, residents and granary, untouched and changed branch overlaid
//!   in two clearly different colours with a legend, and a table: residents, granary,
//!   price at the end; deaths by hunger, departures, arrivals in total, each with
//!   the difference. One sentence on what the sim says happened, computed from the
//!   numbers, never invented.
//! - State plainly that this is a branch: "Your valley is untouched."

use bevy::prelude::*;

pub struct ActionsPlugin;

impl Plugin for ActionsPlugin {
    fn build(&self, _app: &mut App) {}
}
