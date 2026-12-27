//! How a settlement looks that has outgrown its village, out of its counts.
//!
//! The plan comes first and knows no engine: [`plan`] lays ways, fields and quarters
//! in the order in which they came, [`lots`] the streets and house places in them.
//! [`draw`] turns that into pieces and surfaces, [`picture`] into what a graphics
//! card takes, and [`view`] keeps it on screen. [`spread`] is all that is left of it
//! from orbit.

pub mod clutter;
pub mod draw;
pub mod faces;
pub mod geo;
pub mod lights;
pub mod looks;
pub mod lots;
pub mod passers;
pub mod paving;
pub mod picture;
pub mod pieces;
pub mod plan;
mod raise;
pub mod spread;
pub mod view;
mod washing;
pub mod woods;
