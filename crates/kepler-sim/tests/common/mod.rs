//! Two switches for the gates that are older than gods and ties between people.
//!
//! `KEPLER_GODS=on KEPLER_TIES=on cargo test --release` founds the worlds of these
//! gates with gods and with ties; without them they are as they were. What is cheap
//! goes through [`BOTH`] every time. The gates of belief, which are younger than gods,
//! choose their gods themselves and take only the ties from here.

#![allow(dead_code)]

use kepler_sim::{Bonds, Realm, Sim, WithGods};

pub const BOTH: [Bonds; 2] = [Bonds::Off, Bonds::On];

pub trait Gated: Sized {
    /// This founding, with or without gods and ties as the switches say.
    fn gated(self) -> Self;
    /// The same for a gate about powers that have to be carried out: without gods
    /// whatever is asked, because where there are gods powers cost favour, and at the
    /// founding no god has enough for a drought. Payment and refusal are gate B1. Also
    /// for a founding that has its gods, or none, by itself.
    fn ordered(self) -> Self;
}

impl Gated for Sim {
    fn gated(self) -> Self {
        self.with_gods(gods()).with_ties(bonds())
    }

    fn ordered(self) -> Self {
        self.with_ties(bonds())
    }
}

impl Gated for Realm {
    fn gated(self) -> Self {
        self.with_gods(gods()).with_ties(bonds())
    }

    fn ordered(self) -> Self {
        self.with_ties(bonds())
    }
}

pub fn bonds() -> Bonds {
    asked("KEPLER_TIES")
}

pub fn gods() -> WithGods {
    asked("KEPLER_GODS")
}

/// On or off, and off if nothing is asked.
fn asked<T: std::str::FromStr + Default>(switch: &str) -> T {
    match std::env::var(switch) {
        Ok(asked) => asked
            .parse()
            .unwrap_or_else(|_| panic!("{switch} is on or off")),
        Err(_) => T::default(),
    }
}
