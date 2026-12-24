//! KEPLER: a headless, deterministic simulation of one settlement and
//! its land, in one of four homelands.
//!
//! Everything outside this crate reads the world through [`Sim::world`] and
//! changes it only by advancing time or issuing a [`Command`]. There is no
//! other mutable access, which is how law V4 is enforced by the type system:
//!
//! ```compile_fail
//! let mut sim = kepler_sim::Sim::new(1);
//! sim.world().tick = 5; // cannot assign through a shared reference
//! ```

pub mod clock;
pub mod commands;
pub mod customs;
pub mod dice;
pub mod events;
pub mod homeland;
pub mod ids;
pub mod ledger;
pub mod narrate;
pub mod people;
pub mod save;
pub mod sim;
pub mod systems;
pub mod valley;
pub mod world;

pub use commands::Command;
pub use customs::Tradition;
pub use events::{Event, EventKind};
pub use homeland::Homeland;
pub use ids::{EventId, HouseholdId, PersonId};
pub use sim::Sim;
pub use world::{StateHash, World};
