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
    /// The villages of a planet live off each other alone: nothing is bought or sold
    /// beyond it, those who are good to others are knelt to, and dues go up to them. The
    /// other two are part of it.
    pub bonds: bool,
}

impl Rules {
    /// With those that others need.
    pub(crate) fn whole(self) -> Self {
        Self {
            moves: self.moves || self.bonds,
            goods: self.goods || self.bonds,
            ..self
        }
    }

    /// As files have them, which are older than the rule of bonds: that is told by what
    /// it brings.
    pub(crate) fn tried(self) -> (bool, bool) {
        (self.moves, self.goods)
    }

    pub(crate) fn of((moves, goods): (bool, bool), bonds: bool) -> Self {
        Self {
            moves,
            goods,
            bonds,
        }
    }
}
