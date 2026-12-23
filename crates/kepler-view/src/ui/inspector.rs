//! The inspector: who or what is selected, with history and causes.
//!
//! CONTRACT. Fills `Slot::Left`; hidden when `Selection::None`.
//! - Click in the world (left button, pointer not on UI, little movement between
//!   press and release): nearest person within 16 px of the pointer via
//!   `Camera::world_to_viewport` on `PersonMark`, else a home via `HouseholdMark`
//!   within 30 px, else the village if within its homes, else nothing. Escape closes.
//! - Person: name, age, occupation, what they are doing now, bars for hunger and
//!   health, household (click), partner, parents and children (click through, the dead
//!   and the departed too), then their history, newest first, from
//!   `events.history`, each line clickable to `Selection::Event`.
//! - Household: members, pantry in days, purse, income against food cost, troubles.
//! - Village: residents, households, workers by trade, granary, price, soil, river,
//!   last harvest; a small line chart of residents and of granary over the last 20
//!   years from `world.months`.
//! - Event: its sentence (`narrate::describe`) and date, then "because", the cause
//!   chain: `events.chain_to_outside_force`, each step a clickable sentence; if
//!   there is none, direct causes. People and household involved clickable. A "back"
//!   button returns to what was selected before.
//! - A small ring or marker on the ground under the selected person or home, and a
//!   "follow" button that keeps `Rig` on a person.
//! - Scrollable (`bevy::ui_widgets::ScrollArea`). Rebuild on selection change and on
//!   `hour_passed`, not every frame; keep the scroll position when only refreshing.

use bevy::prelude::*;

pub struct InspectorPlugin;

impl Plugin for InspectorPlugin {
    fn build(&self, _app: &mut App) {}
}
