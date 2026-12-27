//! Rules of life between villages that are still on trial. All are off unless somebody
//! asks for them, and then only villages on a planet live by them.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    /// Who has no work marries later, and who leaves goes to live in another village
    /// instead of beyond the map.
    pub moves: bool,
    /// Goods are paid by those who buy them, in all villages, and no longer beyond the
    /// map.
    pub goods: bool,
    /// Only what people know how to make is built: they find it out of need, are shown
    /// it, bring it along and forget it. Files say it by keeping what is known.
    #[serde(skip)]
    pub crafts: bool,
}
