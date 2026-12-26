//! Stable identifiers. An id is an index that is never reused, so it stays
//! valid through death, migration, saving and branching.

use serde::{Deserialize, Serialize};

macro_rules! id {
    ($name:ident, $prefix:literal) => {
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        pub struct $name(pub u32);

        impl $name {
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, concat!($prefix, "{}"), self.0)
            }
        }

        impl std::str::FromStr for $name {
            type Err = std::num::ParseIntError;
            /// Accepts both `17` and the prefixed form that `Display` prints.
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                s.strip_prefix($prefix).unwrap_or(s).parse().map(Self)
            }
        }
    };
}

id!(PersonId, "p");
id!(HouseholdId, "h");
id!(EventId, "e");
id!(SettlementId, "v");

/// Somebody, for life and wherever they live: the settlement where they were first
/// entered, and the number they had there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Who {
    pub village: SettlementId,
    pub number: u32,
}
