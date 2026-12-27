//! What bonds with other settlements ask of the counts, and the same of a full world; and
//! how people live by their trades where nobody beyond the map buys what they make.

use super::log::Told;
use super::{Counts, Home, Soul, trade_slot};
use crate::events::EventKind;
use crate::homeland::Living;
use crate::ids::EventId;
use crate::people::Occupation;
use crate::settlements::Cited;
use crate::world::{StoreBand, World};

/// Whoever comes to rule is the oldest who is not older than this.
const HEIR_MAX_AGE: i32 = 40;
/// The first of [`super::TRADES`] that does not fill the store.
const CRAFTS: usize = 4;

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

    // ---- where nobody beyond the map buys what crafters make --------------------

    /// Whether anybody who lives by a craft alone is without work: nobody beyond the map
    /// buys what they make, and those on the planet too little of it.
    pub(super) fn crafts_do_not_pay(&self) -> bool {
        let crafts = |h: &Home| h.works() && h.hands[..CRAFTS].iter().all(|m| *m == 0);
        self.homes.iter().any(|h| h.workless && crafts(h))
    }

    /// What lacks hands most of all that lives off the land, if there is room for one more.
    pub(super) fn place_on_the_land(&self) -> Option<Occupation> {
        let profile = self.homeland.profile();
        let gains = self.works.gains();
        let room = |l: &Living| (l.trade, self.room_for_hands(l, &gains));
        let livings = profile.livings.iter().filter(|l| l.hands > 0.0);
        let fields = self.arable_ha(&gains) / profile.crop.ha_per_farmer.0;
        std::iter::once((Occupation::Farmer, fields))
            .chain(livings.map(room))
            .filter_map(|(trade, room)| {
                let hands = self.of_trade[trade_slot(trade)?] as f64;
                (hands + 1.0 <= room).then_some((hands / room, trade))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, trade)| trade)
    }

    /// Nobody beyond the map buys what crafters make, and those here do not feed this
    /// home: the eldest of them goes to work on the land, if it lacks hands. Returns
    /// whether anybody did.
    pub(super) fn takes_to_the_land(&mut self, h: usize) -> bool {
        let crafts = |s: &Soul| trade_slot(s.trade).is_some_and(|slot| slot >= CRAFTS);
        let souls = self.homes[h].souls.iter().enumerate();
        let eldest = souls.filter(|(_, s)| crafts(s)).min_by_key(|(_, s)| s.born);
        let Some((n, living)) = eldest.and_then(|(n, _)| Some((n, self.place_on_the_land()?)))
        else {
            return false;
        };
        let home = &mut self.homes[h];
        let old = std::mem::replace(&mut home.souls[n].trade, living);
        for (trade, more) in [(old, -1), (living, 1)] {
            if let Some(slot) = trade_slot(trade) {
                self.of_trade[slot] += more;
            }
        }
        // They wait and see whether it feeds them.
        home.idle_days = 0;
        home.moved = true;
        true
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
