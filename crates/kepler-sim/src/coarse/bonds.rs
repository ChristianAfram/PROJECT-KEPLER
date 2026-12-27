//! What bonds with other settlements ask of the counts, and the same of a full world.

use super::Counts;
use super::log::Told;
use crate::events::EventKind;
use crate::ids::EventId;
use crate::settlements::Cited;
use crate::world::{StoreBand, World};

/// Whoever comes to rule is the oldest who is not older than this.
const HEIR_MAX_AGE: i32 = 40;

impl Counts {
    pub(crate) fn enter(&mut self, told: Told, because: &[EventId]) -> EventId {
        self.tell(told, because)
    }

    /// Whether the store is lower than it should be, so that what comes helps.
    pub(crate) fn is_in_need(&self) -> bool {
        self.market.band != StoreBand::Ample
    }

    /// The number of the one who would rule. `None` if there is no grown one.
    pub(crate) fn heir(&self) -> Option<u32> {
        let now = self.months();
        let all = self.homes.iter().flat_map(|h| &h.souls);
        let may = all.filter(|s| s.trade.works() && s.age(now) <= HEIR_MAX_AGE);
        may.min_by_key(|s| (s.born, s.id)).map(|s| s.id)
    }

    /// What tells here of something that is told elsewhere.
    pub(crate) fn told_of(&self, elsewhere: Cited) -> Option<EventId> {
        self.latest(|told| told.elsewhere() == Some(elsewhere))
    }
}

impl World {
    /// As [`Counts::enter`].
    pub(crate) fn enter(&mut self, told: Told, because: &[EventId]) -> EventId {
        self.emit(EventKind::Counted(told), because)
    }

    /// As [`Counts::is_in_need`].
    pub(crate) fn is_in_need(&self) -> bool {
        self.economy.store_band != StoreBand::Ample
    }

    /// As [`Counts::heir`].
    pub(crate) fn heir(&self) -> Option<u32> {
        let all = self.residents.iter().map(|p| self.person(*p));
        let may = all.filter(|p| p.occupation.works() && p.age(self.tick) <= HEIR_MAX_AGE);
        may.min_by_key(|p| (p.born, p.id)).map(|p| p.id.0)
    }

    /// As [`Counts::told_of`].
    pub(crate) fn told_of(&self, elsewhere: Cited) -> Option<EventId> {
        let is = |kind: &EventKind| matches!(kind, EventKind::Counted(t) if t.elsewhere() == Some(elsewhere));
        self.events.iter().rev().find(|e| is(&e.kind)).map(|e| e.id)
    }
}
