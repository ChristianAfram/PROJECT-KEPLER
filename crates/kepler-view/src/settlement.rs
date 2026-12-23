//! Settlement: homes, workshops, the square.
//!
//! CONTRACT.
//! - Each `valley.homes[plot]` belongs to the household whose `plot` is that index,
//!   if any. A lived-in home is a small stylised house: plastered walls, pitched
//!   roof, door, chimney, 3-4 variants and a small range of roof and wall colours
//!   chosen from the plot index; it faces the lane or the square. A plot never
//!   lived in is empty grass; one whose household left or died out stays as a grey,
//!   shuttered house. Follow the sim on `day_passed`.
//! - Household size shows (a wing or a shed for large families).
//! - Workshops: larger, different roofs, a yard. Square: paved, with a well, and the
//!   granary beside it: a big landmark whose fill (`Food::Granary` balance against
//!   a year's need) can be read from outside, for example as a grain stack or gauge.
//! - Lanes: soft dirt strips linking square, homes and nearest fields.
//! - Life: windows glow from dusk to bedtime when someone is home, and chimneys
//!   smoke around meals (a few soft puffs, pooled entities, cheap). Night lighting by
//!   emissive material, at most a handful of real point lights around the square.
//! - Homes carry `HouseholdMark(HouseholdId)` (public component) on their root for
//!   the inspector, updated when the household changes.
//! - Few meshes and materials, shared handles. All on `space::ground`; a base
//!   that sinks a little into the slope.

use bevy::prelude::*;
use kepler_sim::HouseholdId;

/// Which household lives, or last lived, in this home.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HouseholdMark(pub HouseholdId);

pub struct SettlementPlugin;

impl Plugin for SettlementPlugin {
    fn build(&self, _app: &mut App) {}
}
