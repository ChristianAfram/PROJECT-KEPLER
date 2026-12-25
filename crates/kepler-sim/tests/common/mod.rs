//! One switch for the gates that are older than ties between people.
//!
//! `KEPLER_TIES=on cargo test --release` founds the worlds of these gates with ties;
//! without it they are as they were. What is cheap goes through [`BOTH`] every time.

#![allow(dead_code)]

use kepler_sim::{Bonds, Realm, Sim};

pub const BOTH: [Bonds; 2] = [Bonds::Off, Bonds::On];

pub trait Gated {
    /// This founding, with or without ties as the switch says.
    fn gated(self) -> Self;
}

impl Gated for Sim {
    fn gated(self) -> Self {
        self.with_ties(asked())
    }
}

impl Gated for Realm {
    fn gated(self) -> Self {
        self.with_ties(asked())
    }
}

fn asked() -> Bonds {
    match std::env::var("KEPLER_TIES") {
        Ok(bonds) => bonds.parse().expect("KEPLER_TIES is on or off"),
        Err(_) => Bonds::Off,
    }
}
