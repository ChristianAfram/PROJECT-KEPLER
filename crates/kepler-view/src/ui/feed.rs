//! The event feed: what is happening in the valley.
//!
//! CONTRACT. Fills `Slot::Right`.
//! - Newest first, date and sentence (`narrate::describe`), a coloured dot by kind
//!   (weather, food, hunger and death, birth and marriage, migration, player).
//! - Curated: always the weather, harvests, granary and big price moves, deaths,
//!   births, marriages, departures, arrivals, returns, commands. Group what floods:
//!   "5 households went short of food" for the same kind within one day; the group
//!   opens the first event. Leave out hunger starting and ending for single persons,
//!   soil and river flicker, coming of age, retiring.
//! - Filter buttons: All, People, Food, Weather, Player.
//! - A click selects `Selection::Event(id)`, which the inspector explains.
//! - Reads only events newer than the last one seen. Keeps at most 200 rows, and
//!   survives a skip of a year or more (thousands of new events) without a hitch:
//!   build rows only for what is shown. Scrollable; new rows do not move the view if
//!   the player has scrolled down.

use bevy::prelude::*;

pub struct FeedPlugin;

impl Plugin for FeedPlugin {
    fn build(&self, _app: &mut App) {}
}
