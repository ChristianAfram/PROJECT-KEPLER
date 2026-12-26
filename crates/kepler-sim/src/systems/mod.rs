//! The systems, the one trait they implement, and the order they run in.
//!
//! A system owns the part of the world its file names and may read everything.
//! Goods move only through `Book::transfer`; people move only through the
//! operations on `World`. Whoever changes something notable emits an event
//! whose causes are the events that *actually* drove the change, taken from the
//! `*_event` / `*_causes` fields of the state it read. Never cite an event the
//! computation did not depend on.
//!
//! `run` is called at tick T and accounts for the period that just ended.

use crate::clock::Tick;
use crate::world::World;

pub mod agriculture;
mod caravans;
pub mod customs;
pub mod demography;
pub mod economy;
pub mod faith;
pub mod fever;
pub mod fire;
pub mod hydrology;
pub mod life;
pub mod livings;
pub mod migration;
pub mod people;
pub mod rival;
pub mod shrines;
pub mod tales;
pub mod ties;
pub mod weather;
pub mod works;

pub trait System {
    const NAME: &'static str;
    /// Ticks between runs. Must be a multiple of `HOUR`.
    const PERIOD: Tick;
    fn run(world: &mut World);
}

/// A system as the scheduler sees it.
#[derive(Clone, Copy)]
pub struct Scheduled {
    pub name: &'static str,
    pub period: Tick,
    pub run: fn(&mut World),
}

const fn schedule<S: System>() -> Scheduled {
    assert!(S::PERIOD > 0 && S::PERIOD % crate::clock::HOUR == 0);
    Scheduled {
        name: S::NAME,
        period: S::PERIOD,
        run: S::run,
    }
}

/// Fixed for good: causes run before effects within one tick.
pub const ORDER: [Scheduled; 18] = [
    schedule::<weather::Weather>(),
    schedule::<hydrology::Hydrology>(),
    schedule::<agriculture::Agriculture>(),
    schedule::<livings::Livings>(),
    schedule::<economy::Economy>(),
    schedule::<people::People>(),
    schedule::<fire::Fire>(),
    schedule::<fever::Fever>(),
    schedule::<demography::Demography>(),
    schedule::<migration::Migration>(),
    schedule::<works::Works>(),
    schedule::<customs::Customs>(),
    schedule::<faith::Faith>(),
    schedule::<shrines::Shrines>(),
    schedule::<rival::Rival>(),
    schedule::<ties::TiesSystem>(),
    schedule::<tales::TalesSystem>(),
    schedule::<life::Life>(),
];
