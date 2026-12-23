//! From valley coordinates to render space, in one place.
//!
//! The sim counts metres east and north from the south-west corner. Rendering
//! puts the village square at the origin so that floats are precise where the
//! player looks: x is east, y is up, -z is north, one unit is one metre.

use bevy::prelude::*;
use kepler_sim::valley::Valley;

pub fn ground(valley: &Valley, at: [f32; 2]) -> Vec3 {
    let base = valley.height_at(valley.square);
    flat(valley, at) + Vec3::Y * (valley.height_at(at) - base)
}

/// Same, at the height of the square.
pub fn flat(valley: &Valley, at: [f32; 2]) -> Vec3 {
    Vec3::new(at[0] - valley.square[0], 0.0, valley.square[1] - at[1])
}

pub fn to_valley(valley: &Valley, at: Vec3) -> [f32; 2] {
    [at.x + valley.square[0], valley.square[1] - at.z]
}

/// Ground height in render space below or above a render position.
pub fn height(valley: &Valley, at: Vec3) -> f32 {
    valley.height_at(to_valley(valley, at)) - valley.height_at(valley.square)
}
