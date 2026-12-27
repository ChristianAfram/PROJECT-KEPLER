//! A [`Growth`] out of the books of a settlement on a planet.
//!
//! Only what the books say. Today a settlement has no more houses than its land has
//! places for ([`crate::world::Land::home_plots`]), all in the village of the founders,
//! so there is one quarter and it builds as the founders did. Where further quarters
//! lie has to be written down when they begin, see [`Growth::next_quarter`]: they come
//! with the rule that lets a village outgrow its land, and need a place in its state.
//!
//! `approximate`: while a settlement is counted by household only the houses lived in
//! are known, not which stand empty. A way is as busy as the mean of its last ten years
//! or so, and leaves in the direction of the next cell of the planet. What is not in
//! the books stays at nothing: rich and poor, fires as a share, mill halls, bridges.

use std::collections::BTreeMap;

use super::{Arm, By, Era, Grown, Growth, MOST_ARMS, NEVER, VILLAGE_M, bearing};
use crate::clock::{Tick, YEAR};
use crate::continent::Continent;
use crate::ids::SettlementId;
use crate::planet::SiteId;
use crate::planet::sphere::{Dir, compass, dot};
use crate::planet::ways::{Grade, Route};
use crate::settlements::{Life, Settlement};

/// Years after which a way that nobody went is one that nobody goes any more.
const IDLE_YEARS: Tick = 5;
/// A tenth of a way's use is forgotten every year, so that much is new in each.
const NEW_SHARE: f64 = 0.1;

fn year(tick: Tick) -> u16 {
    u16::try_from(tick.div_euclid(YEAR)).unwrap_or(if tick < 0 { 0 } else { NEVER - 1 })
}

impl Growth {
    /// What the books say of a settlement today. `None` if there never was one.
    pub fn of(continent: &Continent, id: SettlementId) -> Option<Self> {
        let settlement = continent.villages().get(id.0 as usize)?;
        Some(Self {
            year: year(continent.tick()),
            quarters: vec![founders(settlement)],
            arms: arms(continent, settlement.site),
            marks: Vec::new(),
        })
    }
}

/// The village of the founders.
fn founders(settlement: &Settlement) -> Grown {
    let [houses, lived_in, gone] = match &settlement.life {
        Life::Full(sim) => {
            let world = sim.world();
            let held = |plot: &u32| world.last_holder(*plot).is_some();
            let houses = (0..world.land.home_plots).rev().find(held);
            let houses = houses.map_or(0, |last| last + 1);
            let lived_in = world.resident_households();
            let lived_in = lived_in.filter(|h| h.plot.is_some()).count() as u32;
            let burnt = (0..houses).filter(|plot| world.works.is_burnt(*plot));
            [houses, lived_in.min(houses), burnt.count() as u32]
        }
        Life::Coarse(far) => {
            let homes = far.counts.homes.iter();
            let lived_in = homes.filter(|home| !home.souls.is_empty()).count() as u32;
            [lived_in, lived_in, 0]
        }
    };
    let count = |n: u32| u16::try_from(n).unwrap_or(u16::MAX);
    Grown {
        id: 0,
        founded: settlement.founded.as_ref().map_or(0, |f| year(f.tick)),
        left: settlement.over.map_or(NEVER, year),
        burnt: NEVER,
        to_m: VILLAGE_M,
        houses: count(houses),
        lived_in: count(lived_in),
        empty: count(houses.saturating_sub(lived_in + gone)),
        heads: u32::try_from(settlement.life.residents()).unwrap_or(0),
        first: Era::Wood,
        era: Era::Wood,
        renewed: u8::MAX,
        ..Grown::default()
    }
}

/// The angle from east towards north at which one place lies from another.
fn direction(from: Dir, to: Dir) -> u16 {
    let (east, north) = compass(from);
    bearing(dot(to, north).atan2(dot(to, east)) as f32)
}

/// The ways out of a settlement on which something is to be seen: those that begin
/// alike are one, and lead where the first of them went.
fn arms(continent: &Continent, site: SiteId) -> Vec<Arm> {
    let (planet, history) = (continent.planet(), continent.ways().history());
    let Some(here) = planet.site(site) else {
        return Vec::new();
    };
    let is_ours = |(a, b): &(SiteId, SiteId)| *a == site || *b == site;
    // By the next cell, or by the other settlement if it lies in the same one.
    let mut ways: BTreeMap<(Option<_>, SiteId), Vec<(SiteId, &Route)>> = BTreeMap::new();
    for (pair, route) in history.routes.iter().filter(|(pair, _)| is_ours(pair)) {
        let is_first = pair.0 == site;
        let to = if is_first { pair.1 } else { pair.0 };
        let steps = route.cells.len();
        let next = match steps {
            0 | 1 => None,
            _ if is_first => Some(route.cells[1]),
            _ => Some(route.cells[steps - 2]),
        };
        // Whoever shares the first step shares the way.
        let key = (next, if next.is_some() { site } else { to });
        ways.entry(key).or_default().push((to, route));
    }
    let now = continent.tick();
    let mut out: Vec<Arm> = Vec::new();
    for ((next, _), routes) in ways {
        let Some((to, first)) = routes.iter().min_by_key(|(to, r)| (r.opened, *to)) else {
            continue;
        };
        let last_used = routes.iter().map(|(_, r)| r.last_used).max().unwrap_or(0);
        let (used, grade, towards) = if let Some(cell) = next {
            let link = (here.cell.min(cell), here.cell.max(cell));
            let Some(way) = history.ways.get(&link) else {
                continue;
            };
            (way.used, way.grade, planet.sphere.centre(cell))
        } else {
            // No way is kept within a cell: as busy as in the mean of its years.
            let Some(there) = planet.site(*to) else {
                continue;
            };
            let years = ((now - first.opened) / YEAR).max(1) as f64;
            let used = carried(continent, site, *to) / years / NEW_SHARE;
            let worn = |grade: &Grade| used >= grade.takes();
            let grades = [Grade::Road, Grade::Path, Grade::Track];
            let grade = grades.into_iter().find(worn).unwrap_or(Grade::Faint);
            (used, grade, there.place)
        };
        if grade == Grade::Faint {
            continue;
        }
        let is_idle = now - last_used > IDLE_YEARS * YEAR;
        out.push(Arm {
            to: to.0,
            since: year(first.opened),
            left: if is_idle { year(last_used) } else { NEVER },
            bearing: direction(here.place, towards),
            loads: (used * NEW_SHARE).round().min(f64::from(u16::MAX)) as u16,
            days: first.there.ceil().clamp(1.0, f64::from(u16::MAX)) as u16,
            grade,
            by: By::Land,
        });
    }
    out.sort_by_key(|arm| (arm.since, arm.to));
    out.truncate(MOST_ARMS);
    out
}

/// Loads that ever went to and fro between two settlements.
fn carried(continent: &Continent, a: SiteId, b: SiteId) -> f64 {
    let villages = continent.villages();
    let lives_on = |id: SettlementId, site| {
        let village = villages.get(id.0 as usize);
        village.is_some_and(|v| v.site == site)
    };
    let between = |(from, to): (SettlementId, SettlementId)| {
        lives_on(from, a) && lives_on(to, b) || lives_on(from, b) && lives_on(to, a)
    };
    let dealt = continent.trade().dealt.iter();
    let loads = dealt.filter(|(pair, _)| between(**pair));
    loads.map(|(_, dealt)| dealt.loads as f64).sum()
}
