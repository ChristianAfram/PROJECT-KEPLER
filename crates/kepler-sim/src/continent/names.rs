//! What the villages are called, and what they remember, see [`crate::annals`].
//!
//! A village gets its name on the day it is founded and keeps it for ever, unless
//! something happens there for which people call it anew; then the old name stays in its
//! annals with its date. A name that was ever given is not given again as long as others
//! suit. If none does, another village may have it that lies beyond [`REACH_KM`] or is
//! empty.

use std::collections::BTreeSet;

use super::Continent;
use crate::annals::Great;
use crate::clock::Tick;
use crate::coarse::found::Founding;
use crate::homeland::Homeland;
use crate::ids::SettlementId;
use crate::names::places::Naming;
use crate::planet::sphere::distance_km;
use crate::settlements::{Crew, Place, Settlement, Settling, SiteId};

/// Nobody hears of two villages of one name.
pub const REACH_KM: f64 = 600.0;
/// Names from which one is chosen before one is given twice.
const TRIED: usize = 400;
const LONGEST: usize = 40;

/// One of the great events of the villages, for a list of news.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct News {
    pub village: SettlementId,
    pub great: Great,
}

/// Every name there ever was, and those of today with their places.
struct Given {
    ever: BTreeSet<String>,
    now: Vec<(SiteId, String)>,
}

impl Continent {
    /// What a village is called.
    pub fn name(&self, id: SettlementId) -> &str {
        self.villages.get(id).map_or("", |v| v.annals().name())
    }

    /// Those that are there and not named yet, in the order of their numbers.
    pub(super) fn name_villages(&mut self) {
        let mut given = self.given();
        for n in 0..self.villages().len() {
            let village = &self.villages()[n];
            if !village.annals().name().is_empty() {
                continue;
            }
            let (id, now) = (village.id, self.tick());
            let name = self.name_for(id, village.site, village.founded.as_deref(), &mut given);
            if let Some(village) = self.villages.get_mut(id) {
                village.begin_annals(name, now);
            }
        }
    }

    /// Those who are on the way to found a village know already what to call it.
    pub(super) fn name_those_who_go(&self, new: &mut [Settling]) {
        if new.is_empty() {
            return;
        }
        let mut given = self.given();
        for (id, new) in (self.villages().len() as u32..).map(SettlementId).zip(new) {
            new.name = self.name_for(id, new.site, Some(&new.founding), &mut given);
        }
    }

    fn given(&self) -> Given {
        let all = self.villages().iter().flat_map(|v| v.annals().names());
        let now = self
            .living()
            .map(|v| (v.site, v.annals().name().to_string()));
        Given {
            ever: all.map(|n| n.name.clone()).collect(),
            now: now.collect(),
        }
    }

    fn name_for(
        &self,
        id: SettlementId,
        site: SiteId,
        founding: Option<&Founding>,
        given: &mut Given,
    ) -> String {
        let naming = self.naming(id, site, founding);
        let is_new = |n: &String| !given.ever.contains(n);
        let is_free = |name: &String| {
            let mut same = given.now.iter().filter(|(_, n)| n == name);
            same.all(|(there, _)| self.is_far(*there, site))
        };
        let new = naming.suggested().take(TRIED).find(is_new);
        let name = new.or_else(|| naming.suggested().find(is_free));
        let name = name.unwrap_or_default();
        given.ever.insert(name.clone());
        given.now.push((site, name.clone()));
        name
    }

    fn naming<'a>(
        &self,
        id: SettlementId,
        site: SiteId,
        founding: Option<&'a Founding>,
    ) -> Naming<'a> {
        let site = self.planet.site(site);
        let from = match founding.and_then(|f| self.villages.get(f.mother)) {
            // Of the land where the first of its mothers settled.
            Some(mother) => self.first_mother(mother).life.homeland(),
            None => site.map_or(Homeland::Valley, |s| s.homeland),
        };
        let people = founding.into_iter().flat_map(|f| f.people());
        let ground = site.map_or(Vec::new(), |s| s.reasons.for_it());
        let mut dice = blake3::Hasher::new();
        dice.update(b"name");
        dice.update(&self.planet.seed.to_le_bytes());
        dice.update(&id.0.to_le_bytes());
        let mut drawn = [0; 8];
        dice.finalize_xof().fill(&mut drawn);
        Naming {
            from,
            founders: people
                .map(|p| (p.given.as_str(), p.surname.as_str()))
                .collect(),
            why: founding.map(|f| f.why),
            ground: ground.into_iter().map(|(reason, _)| reason).collect(),
            dice: u64::from_le_bytes(drawn),
        }
    }

    /// One of the first villages, from which this one descends.
    pub fn first_mother<'a>(&'a self, village: &'a Settlement) -> &'a Settlement {
        let mut at = village;
        // A mother is always older, so this ends.
        while let Some(mother) = at.mother.and_then(|m| self.villages.get(m)) {
            at = mother;
        }
        at
    }

    /// Whether nobody at one of these places hears of the other.
    fn is_far(&self, a: SiteId, b: SiteId) -> bool {
        let place = |s| self.planet.site(s).map(|s| s.place);
        let ends = place(a).zip(place(b));
        ends.is_none_or(|(a, b)| distance_km(a, b) > REACH_KM)
    }

    /// Whether no other village where anybody lives has this name within reach.
    fn is_free(&self, name: &str, of: &Settlement) -> bool {
        let others = self.living().filter(|v| v.id != of.id);
        let mut same = others.filter(|v| v.annals().name() == name);
        same.all(|v| self.is_far(v.site, of.site))
    }

    /// A village is called anew for something in its history. `false`, and nothing
    /// changes, if nobody lives there, there is no such thing in its history, it has
    /// that name or another within reach does, or it is no name.
    pub fn rename(&mut self, id: SettlementId, name: &str, because: Place) -> bool {
        let name = name.trim();
        let Some(village) = self.villages.get(id) else {
            return false;
        };
        let fits = !name.is_empty()
            && name.chars().count() <= LONGEST
            && !name.chars().any(char::is_control);
        if !fits
            || village.over.is_some()
            || village.annals().name() == name
            || village.tale(because).is_none()
            || !self.is_free(name, village)
        {
            return false;
        }
        let now = self.tick() + village.ahead();
        if let Some(village) = self.villages.get_mut(id) {
            village.annals.rename(name.to_string(), now, because);
        }
        true
    }

    /// At the turn of a year, when all has been told.
    pub(super) fn turn_annals(&mut self, crew: &mut Crew) {
        let now = self.tick();
        let all = vec![(); self.villages().len()];
        self.villages
            .each(crew, all, |village, ()| village.turn_annals(now));
    }

    /// The great events after this moment, the oldest first.
    pub fn news(&self, after: Tick) -> Vec<News> {
        let of = |v: &Settlement| {
            let village = v.id;
            let great = v.annals().great().iter().rev();
            let late = great.take_while(|g| g.tick > after);
            late.map(move |g| News { village, great: *g })
                .collect::<Vec<_>>()
        };
        let mut news: Vec<News> = self.villages().iter().flat_map(of).collect();
        news.sort_by_key(|n| (n.great.tick, n.village));
        news
    }

    /// In words, with villages called as they were then.
    pub fn tell_news(&self, news: &News) -> String {
        let then = news.great.tick;
        let called = |id| {
            let village = self.villages.get(id);
            village.map_or("", |v| v.annals().name_at(then)).to_string()
        };
        news.great.sentence(called)
    }
}
