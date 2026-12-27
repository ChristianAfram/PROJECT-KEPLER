//! KEPLER: a headless, deterministic simulation of one settlement and
//! its land, in one of four homelands ([`Sim`]), or of all four joined by roads
//! ([`Realm`]).
//!
//! Everything outside this crate reads the world through [`Sim::world`] and
//! changes it only by advancing time or issuing a [`Command`]. There is no
//! other mutable access, which is how law V4 is enforced by the type system:
//!
//! ```compile_fail
//! let mut sim = kepler_sim::Sim::new(1);
//! sim.world().tick = 5; // cannot assign through a shared reference
//! ```

pub mod annals;
pub mod chronicle;
pub mod clock;
pub mod coarse;
pub mod commands;
pub mod continent;
pub mod customs;
pub mod dice;
pub mod events;
pub mod gods;
pub mod growth;
pub mod homeland;
pub mod ids;
pub mod ledger;
pub mod locale;
pub mod names;
pub mod narrate;
mod parts;
pub mod people;
pub mod planet;
pub mod realm;
pub mod road;
pub mod rules;
pub mod save;
pub mod settlements;
pub mod sim;
pub mod stories;
pub mod systems;
pub mod ties;
pub mod valley;
pub mod works;
pub mod world;

pub use commands::{Command, Mark};
pub use customs::Tradition;
pub use events::{Event, EventKind, Far};
pub use gods::{God, WithGods};
pub use homeland::Homeland;
pub use ids::{EventId, HouseholdId, PersonId};
pub use realm::Realm;
pub use road::Roads;
pub use sim::Sim;
pub use ties::Bonds;
pub use works::WorkKind;
pub use world::{StateHash, World};
