//! Crowd: people as dots following their routines.
//!
//! CONTRACT.
//! - One entity per resident, carrying `PersonMark(PersonId)` (public component).
//!   Spawned, kept and removed as `world.residents` changes (births, deaths,
//!   leaving, returning), never recreated for the same person while resident.
//! - Body: a simple rounded peg with a head, colour by occupation (farmer, wood-
//!   cutter, crafter, child smaller, elder greyer); `hungry` people paler, `weak` ones
//!   stooped or slower. Never let them vanish when the camera is far: scale up with
//!   `Rig::distance` so that each stays a visible dot at village view, and fade the
//!   crowd out beyond about 6 km.
//! - Place to position, stable per person and per day (derive jitter from ids, not
//!   from randomness at spawn): Home = by the door of their home plot, or hidden
//!   indoors when Sleeping or Eating; Fields = spread over a field assigned by id,
//!   shifting every hour; Forest = around a `forest_sites` entry; Workshop = one of the
//!   workshops; Square = around the well.
//! - When `place` changes they walk there in a straight line with a little sway
//!   over the ground, at a pace that is steady in *sim* time and gets them there
//!   within about half a sim hour, however fast the clock runs. Paused time freezes
//!   them. At 25x and more they may glide. Never slide through the river: route
//!   over one bridge point if the straight line crosses it.
//! - Families leaving or arriving walk out or in along the valley road over a few
//!   hundred metres, if it can be done simply.
//! - Cheap: a few meshes and materials shared, no per-frame allocation.

use bevy::prelude::*;
use kepler_sim::PersonId;

/// Which person this entity shows.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PersonMark(pub PersonId);

pub struct CrowdPlugin;

impl Plugin for CrowdPlugin {
    fn build(&self, _app: &mut App) {}
}
