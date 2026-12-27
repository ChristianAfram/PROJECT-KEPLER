//! Crafts between the villages of a planet, at the turn of each year: everybody sees
//! what stands where it had to do with somebody ([`crate::ages::crafts`]).
//!
//! Each village decides by itself, from what all others were at the end of the year,
//! so any thread may ask it. What it learned from another is told afterwards, in the
//! order of their numbers, because both histories name it.

use super::Continent;
use crate::ages::crafts::{Board, Crafts};
use crate::coarse::crafts::{Roads, Seen};
use crate::ids::SettlementId;
use crate::planet::SiteId;
use crate::planet::lode::Lodes;
use crate::planet::ways::Grade;
use crate::settlements::{Crew, Settlement};

impl Continent {
    /// The first villages begin with what lies around them and know nothing.
    pub(super) fn begin_crafts(&mut self) {
        let lodes = Lodes::new(&self.planet);
        for n in 0..self.villages().len() {
            let site = self.villages()[n].site;
            let things = self.planet.site(site).map(|s| lodes.at(&self.planet, s));
            let crafts = Crafts::new(things.unwrap_or_default(), Default::default());
            let village = self.villages.get_mut(SettlementId(n as u32));
            if let Some(counts) = village.and_then(Settlement::counted_mut) {
                counts.begin_crafts(crafts);
            }
        }
        self.lodes = Some(lodes);
    }

    /// What founders from `mother` will know and find at `site`.
    pub(super) fn crafts_for(&self, mother: SettlementId, site: SiteId) -> Option<Crafts> {
        let (lodes, place) = (self.lodes.as_ref()?, self.planet.site(site)?);
        let uses = self.villages.get(mother)?.board().uses;
        Some(Crafts::new(lodes.at(&self.planet, place), uses))
    }

    pub(super) fn turn_crafts(&mut self, crew: &mut Crew) {
        let board: Vec<Board> = self.villages.see(crew, Settlement::board);
        let (ways, planet) = (&self.ways, &self.planet);
        let mut seen: Vec<Vec<Seen>> = Vec::new();
        seen.resize_with(board.len(), Vec::new);
        self.villages
            .each(crew, seen.iter_mut().collect(), |village, seen| {
                let site = planet.site(village.site).filter(|_| village.over.is_none());
                if let (Some(site), Some(counts)) = (site, village.counted_mut()) {
                    let meet = |least| ways.ways_at(planet, site.cell, least);
                    let roads = Roads {
                        path: meet(Grade::Path) > 0,
                        meeting: meet(Grade::Track) >= 3,
                    };
                    *seen = counts.turn_crafts(&board, roads);
                }
            });
        for (n, seen) in seen.iter().enumerate() {
            for seen in seen {
                let by = self.villages.get_mut(seen.at);
                let by = by.and_then(|v| v.shows(seen.craft));
                let here = self.villages.get_mut(SettlementId(n as u32));
                if let (Some(by), Some(counts)) = (by, here.and_then(Settlement::counted_mut)) {
                    counts.take_up(seen, by);
                }
            }
        }
    }

    /// For the proof that needs matter: this village finds crafts from now on as if
    /// these events had never been.
    pub fn forget_for_crafts(&mut self, village: SettlementId, events: &[crate::EventId]) {
        let village = self.villages.get_mut(village);
        if let Some(counts) = village.and_then(Settlement::counted_mut) {
            counts.forget_for_crafts(events);
        }
    }
}

impl Settlement {
    fn board(&self) -> Board {
        let counts = self.counted().filter(|_| self.over.is_none());
        counts.map_or(Board::default(), |c| c.board())
    }
}
