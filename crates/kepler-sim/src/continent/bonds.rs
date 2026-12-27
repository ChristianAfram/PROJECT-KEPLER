//! What binds one settlement to another, by the rule of bonds that is still on trial:
//! what the others did to it, whom it has put itself under for that, and who rules
//! those under it.
//!
//! All of it belongs to the settlement and not to its counts or its full world, so it
//! is the same whether somebody looks or not. What it rests on is cited, which holds
//! for good (see [`Cited`]).
//!
//! At the turn of the year everybody weighs what others did in the last years. Loads
//! that came when the store was low, people who went to live there and the water that
//! comes down from there speak for a settlement. Whoever owes one enough, and more than
//! that one owes it, kneels to it, and is free again when nothing of it is left. Nothing
//! else decides who rules: no dice, and no wish for states.
//!
//! `approximate`: a settlement remembers and decides as one. What each thing weighs is
//! a guess. Of kin only those count who moved or founded, not those who married. Nobody
//! defends or beats another yet, no god binds, and there are no laws. A village on the
//! same stretch of river as another is neither above nor below it. Who has ruled three
//! others for twelve years with 300 people is taken to keep tallies, and rules farther.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use super::Continent;
use crate::clock::{DAY, Tick, YEAR};
use crate::coarse::log::Told;
use crate::ids::{EventId, SettlementId};
use crate::planet::Flow;
use crate::planet::ways::REACH_DAYS;
use crate::settlements::{Cited, Life, Place, Settlement};

/// What one settlement did to another. The number of a kind goes into the hash and
/// into saves, so whatever is added stands last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum What {
    // For it:
    /// Its loads came when the harvest did not do.
    Fed,
    /// Its people came when others raided. `planned`: nobody raids yet.
    Defended,
    /// It lives up the river and lets the water come down.
    Water,
    /// The greatest shrine of the god most believe in here stands there. `planned`: a
    /// counted settlement does not know the shrines of others yet.
    God,
    /// People from there founded this place or live here, or the other way round.
    Kin,
    /// It was stronger in a war. `planned`: there are none yet.
    Beat,
    // Against it:
    /// It took its dues while people here went short.
    TookWhileShort,
    /// It had to give, and nothing came.
    LeftUsShort,
    /// He to whom it was promised is dead, and the heir is another.
    HeadDied,
    /// The way there is longer than anybody goes for a lord.
    TooFar,
    /// Nobody lives there any more.
    Gone,
}

impl What {
    pub const ALL: [Self; 11] = [
        Self::Fed,
        Self::Defended,
        Self::Water,
        Self::God,
        Self::Kin,
        Self::Beat,
        Self::TookWhileShort,
        Self::LeftUsShort,
        Self::HeadDied,
        Self::TooFar,
        Self::Gone,
    ];
    /// Those from which a bond can come.
    pub const ORIGINS: usize = 6;

    pub fn speaks_for(self) -> bool {
        (self as usize) < Self::ORIGINS
    }

    /// After "the village knelt to v3, which" or "broke away from v3, which".
    pub(crate) fn told(self) -> &'static str {
        match self {
            Self::Fed => "had fed it in bad years",
            Self::Defended => "had defended it",
            Self::Water => "lets it have its water",
            Self::God => "keeps the great shrine of its god",
            Self::Kin => "is of its kin",
            Self::Beat => "had beaten it",
            Self::TookWhileShort => "had taken its dues while people went short",
            Self::LeftUsShort => "had sent nothing when people went short",
            Self::HeadDied => "had lost the head to whom it was promised",
            Self::TooFar => "was too far away to rule it",
            Self::Gone => "was empty",
        }
    }
}

/// Something that another settlement did to this one, as it is remembered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dealing {
    pub who: SettlementId,
    /// Where it is told, here or there.
    pub event: Cited,
    /// The last year in which it happened.
    pub year: u16,
    pub what: What,
    /// How much of it there was in that year, 255 being as much or more. In what it is
    /// counted depends on `what`.
    pub much: u8,
}

/// That a settlement has put itself under another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bond {
    pub to: SettlementId,
    /// Its own [`crate::coarse::log::Told::Knelt`].
    pub knelt: Cited,
    /// Kilograms of dues that it still owes.
    pub arrears: u32,
    pub since: u16,
    /// What weighed most.
    pub what: What,
}

/// How a settlement rules those that are bound to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    /// The number of the one who rules, as [`crate::settlements::Settlement::who`]
    /// knows it.
    pub head: u32,
    /// Those who eat from the dues and do not farm. None, while nobody pays dues.
    pub guards: u32,
    pub since: u16,
    /// Years for which it has been large enough to keep tallies of what others owe it.
    pub tallies: u8,
}

/// Everything between a settlement and the others.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ties {
    /// At most [`Ties::MOST`], one of a kind with each settlement.
    dealings: Vec<Dealing>,
    pub bond: Option<Bond>,
    pub rule: Option<Rule>,
}

impl Ties {
    pub const MOST: usize = 16;

    pub fn dealings(&self) -> &[Dealing] {
        &self.dealings
    }

    /// It takes the place of what is remembered of the same kind with the same
    /// settlement. If there is no room, what weighs least by now is forgotten, so that
    /// founders outlast a chance load for a lifetime, and a good year of loads outlasts
    /// a single traveller. What its lord did only fades, and is never crowded out.
    pub fn remember(&mut self, new: Dealing) {
        let same = |d: &Dealing| (d.who, d.what) == (new.who, new.what);
        if let Some(old) = self.dealings.iter_mut().find(|d| same(d)) {
            *old = new;
            return;
        }
        if self.dealings.len() == Self::MOST {
            let lord = self.bond.map(|b| b.to);
            let weight = |d: &Dealing| (Some(d.who) == lord, d.weight(new.year).abs());
            let less = |a: (bool, f64), b: (bool, f64)| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1));
            let of = |n: &usize| weight(&self.dealings[*n]);
            let least = (0..Self::MOST).min_by(|a, b| less(of(a), of(b)));
            let Some(least) = least.filter(|n| less(of(n), weight(&new)).is_le()) else {
                return;
            };
            self.dealings.remove(least);
        }
        self.dealings.push(new);
    }
}

/// Parts of [`Dealing::much`] in a year in which all food came from there.
const FED_PARTS: f64 = 80.0;
/// So many such years count at most.
const FED_MOST: f64 = 3.0;
/// Of a year's food: less than this is no help, and from this on it saved the year.
const HELP_FROM: f64 = 0.02;
const HELP_FULL: f64 = 0.25;
/// Years after which a third of what people lived through still weighs.
const FADES: f64 = 12.0;
/// Years after which half of those who went there are still kin to somebody here.
const KIN_HALF_LIFE: f64 = 35.0;
/// Kin that weigh half of what any number can.
const KIN_HALF: f64 = 10.0;
/// To the mother village those who left are not as many as she is to them.
const DAUGHTERS_KIN: f64 = 10.0;
/// Less than this is forgotten.
const FORGOTTEN: f64 = 0.02;

/// Guesses, as is what each dealing weighs, from a sketch of a thousand planets' years:
/// what it takes to kneel.
const KNEELS_FROM: f64 = 0.6;
const FED: f64 = 1.0;
const KIN: f64 = 0.6;
const WATER: f64 = 0.4;

/// Days of the way over which anybody rules, without and with a house of tallies.
const REACH: f64 = 2.0;
const TALLIED_REACH: f64 = 4.0;
/// Who has so many people and so many under them, for so many years, keeps tallies.
const TALLY_HEADS: i64 = 300;
const TALLY_MEMBERS: u32 = 3;
const TALLY_YEARS: u8 = 12;
const TALLIES_LAST: u8 = 30;

/// Settlements that make a state worth telling of its fall, the ruling one included.
pub const STATE: u32 = 5;
/// It fell if it lost half of them in so many years.
const FALL_YEARS: usize = 20;
/// Years after which a state has lasted.
const LASTED: u16 = 50;

impl Dealing {
    /// How much of it is left, in what it is counted in.
    fn left(&self, year: u16) -> f64 {
        let (much, years) = (f64::from(self.much), f64::from(year - self.year));
        match self.what {
            What::Kin => much * 0.5f64.powf(years / KIN_HALF_LIFE),
            // It lasts as long as they live there, and is renewed each year.
            What::Water => much * f64::from(u8::from(years == 0.0)),
            _ => much * (-years / FADES).exp(),
        }
    }

    /// What it weighs for a bond, or if it is less than nothing against one.
    pub fn weight(&self, year: u16) -> f64 {
        let left = self.left(year);
        match self.what {
            What::Fed => FED * left / FED_PARTS,
            What::Kin => KIN * left / (left + KIN_HALF),
            What::Water => WATER * left,
            // Nobody does any of these yet.
            What::Defended
            | What::God
            | What::Beat
            | What::TookWhileShort
            | What::LeftUsShort
            | What::HeadDied
            | What::TooFar
            | What::Gone => 0.0,
        }
    }
}

impl Ties {
    /// It happened again: more of it, on top of what is left.
    fn renew(&mut self, year: u16, who: SettlementId, what: What, more: f64, event: Cited) {
        let same = |d: &&Dealing| (d.who, d.what) == (who, what);
        let left = self
            .dealings
            .iter()
            .find(same)
            .map_or(0.0, |d| d.left(year));
        let most = match what {
            What::Fed => FED_MOST * FED_PARTS,
            What::Water => 1.0,
            _ => f64::from(u8::MAX),
        };
        let much = (left + more).min(most).round().max(1.0) as u8;
        self.remember(Dealing {
            who,
            event,
            year,
            what,
            much,
        });
    }

    /// What all that `who` did weighs together.
    fn weigh(&self, who: SettlementId, year: u16) -> f64 {
        let of = self.dealings.iter().filter(|d| d.who == who);
        of.map(|d| d.weight(year)).sum()
    }

    /// Everybody of whom something is remembered, by number, with what it weighs.
    fn others(&self, year: u16) -> Vec<(SettlementId, f64)> {
        let mut all: Vec<_> = self.dealings.iter().map(|d| d.who).collect();
        all.sort_unstable();
        all.dedup();
        all.into_iter().map(|w| (w, self.weigh(w, year))).collect()
    }
}

/// How a settlement was lost to those above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Loss {
    /// Who lost it, itself or from under one of its own.
    lord: SettlementId,
    year: u16,
    heads: i64,
    /// Its own [`Told::BrokeAway`], or its end.
    event: Cited,
}

/// A state that lost half of its settlements within twenty years.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fall {
    pub root: SettlementId,
    pub year: u16,
    pub had: u32,
    pub left: u32,
    /// As told there.
    pub event: Cited,
}

/// One and all who are under it, by years.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Under {
    /// How many there were at the end of each of the last years in which it was under
    /// nobody, itself included.
    counts: VecDeque<u32>,
    /// Since when it has been a state without anybody above it.
    since: Option<u16>,
}

/// What nobody's own ties tell of the bonds between settlements.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Realms {
    /// Loads since the last turn of the year, by who was in need of them and who sent
    /// them: grams, and the last of them.
    helped: BTreeMap<(SettlementId, SettlementId), (i64, Cited)>,
    under: BTreeMap<SettlementId, Under>,
    losses: Vec<Loss>,
    /// How often since the beginning, by what weighed most.
    pub knelt: [u32; What::ALL.len()],
    pub broke: [u32; What::ALL.len()],
    pub falls: Vec<Fall>,
    /// Those who ruled a state for fifty years.
    pub lasted: BTreeSet<SettlementId>,
}

impl Settlement {
    fn enter(&mut self, told: Told, because: &[EventId]) -> Option<Cited> {
        let event = match &mut self.life {
            Life::Full(sim) => sim.tell(|world| world.enter(told, because)),
            Life::Coarse(far) => far.counts.enter(told, because),
        };
        self.cite(event)
    }

    /// Whether what comes now helps against hunger.
    pub(super) fn is_in_need(&self) -> bool {
        match &self.life {
            Life::Full(sim) => sim.world().is_in_need(),
            Life::Coarse(far) => far.counts.is_in_need(),
        }
    }

    /// Grams a day.
    fn need(&self) -> i64 {
        match &self.life {
            Life::Full(sim) => sim.world().daily_need(),
            Life::Coarse(far) => far.counts.people_need(),
        }
    }

    fn heir(&self) -> Option<u32> {
        match &self.life {
            Life::Full(sim) => sim.world().heir(),
            Life::Coarse(far) => far.counts.heir(),
        }
    }

    /// What tells here of something that is told elsewhere.
    fn told_of(&self, elsewhere: Cited) -> Option<EventId> {
        match &self.life {
            Life::Full(sim) => sim.world().told_of(elsewhere),
            Life::Coarse(far) => far.counts.told_of(elsewhere),
        }
    }

    /// Its own event by that number, if it is told where new ones are.
    fn event(&self, own: Cited) -> Option<EventId> {
        match (&self.life, self.place(own.nth)?) {
            (Life::Full(_), Place::World(event)) | (Life::Coarse(_), Place::Counts(event)) => {
                Some(event)
            }
            _ => None,
        }
    }
}

impl Continent {
    pub fn realms(&self) -> &Realms {
        &self.realms
    }

    /// Years since the beginning.
    fn year(&self) -> u16 {
        (self.tick() / YEAR) as u16
    }

    /// Food came to somebody in need.
    pub(super) fn note_help(
        &mut self,
        to: SettlementId,
        from: SettlementId,
        grams: i64,
        sent: Cited,
    ) {
        let help = self.realms.helped.entry((to, from)).or_insert((0, sent));
        *help = (help.0 + grams, sent);
    }

    /// Some of `from` live in another village from now on.
    pub(super) fn note_kin(
        &mut self,
        from: SettlementId,
        to: SettlementId,
        heads: u32,
        came: Cited,
    ) {
        let year = self.year();
        if let Some(village) = self.villages.get_mut(from) {
            let heads = f64::from(heads);
            village.ties.renew(year, to, What::Kin, heads, came);
        }
    }

    /// At the turn of the year everybody thinks about whom to be bound to. Whoever is
    /// bound does it first, then those who are not.
    pub(super) fn turn_bonds(&mut self) {
        let year = self.year();
        self.remember_year(year);
        let mut lords: Vec<Option<SettlementId>> = self
            .villages()
            .iter()
            .map(|v| v.ties.bond.map(|b| b.to))
            .collect();
        self.part(year, &mut lords);
        self.kneel(year, &mut lords);
        self.rule(year, &lords);
    }

    // ---- what is remembered ------------------------------------------------

    fn remember_year(&mut self, year: u16) {
        for ((to, from), (grams, sent)) in std::mem::take(&mut self.realms.helped) {
            let Some(village) = self.villages.get_mut(to).filter(|v| v.over.is_none()) else {
                continue;
            };
            let share = grams as f64 / (village.need() * YEAR / DAY).max(1) as f64;
            if share >= HELP_FROM {
                let parts = (share / HELP_FULL).min(1.0) * FED_PARTS;
                village.ties.renew(year, from, What::Fed, parts, sent);
            }
        }
        let over: Vec<bool> = self.villages().iter().map(|v| v.over.is_some()).collect();
        for n in 0..over.len() {
            let id = SettlementId(n as u32);
            if over[n] {
                continue;
            }
            self.remember_mother(year, id);
            if let Some(above) = self.upstream(id) {
                let village = self.villages.get_mut(above);
                let settled = village.map(|v| v.number(v.beginning()));
                if let (Some(event), Some(village)) = (settled, self.villages.get_mut(id)) {
                    let ties = &mut village.ties;
                    ties.dealings.retain(|d| d.what != What::Water);
                    ties.renew(year, above, What::Water, 1.0, event);
                }
            }
            if let Some(village) = self.villages.get_mut(id) {
                let ties = &mut village.ties;
                let lives = |d: &Dealing| !over[d.who.index()];
                ties.dealings
                    .retain(|d| lives(d) && d.weight(year).abs() >= FORGOTTEN);
            }
        }
    }

    /// In the first year mother and daughter are kin.
    fn remember_mother(&mut self, year: u16, id: SettlementId) {
        let village = &mut self.villages.all_mut()[id.index()];
        let (Some(founding), Some(sent)) = (&village.founded, village.sent_by) else {
            return;
        };
        if founding.tick / YEAR + 1 != Tick::from(year) {
            return;
        }
        let (mother, heads) = (founding.mother, founding.people().count() as f64);
        village.ties.renew(year, mother, What::Kin, heads, sent);
        let founded = village.number(village.beginning());
        if let Some(mother) = self.villages.get_mut(mother) {
            let ties = &mut mother.ties;
            ties.renew(year, id, What::Kin, DAUGHTERS_KIN, founded);
        }
    }

    /// The nearest village above this one on the same water.
    fn upstream(&self, id: SettlementId) -> Option<SettlementId> {
        let here = self.planet.site(self.villages()[id.index()].site)?;
        if !Flow::of(here.river_m3_s).is_river() {
            return None;
        }
        let near = self.ways.neighbours(here.id, REACH).iter();
        let mut near = near.filter_map(|n| self.planet.site(n.site));
        let above = near.find(|there| {
            let runs = Flow::of(there.river_m3_s).is_river() && there.cell != here.cell;
            runs && self.planet.runs_to(there.cell, here.cell)
        });
        self.at.get(&above?.id).copied()
    }

    // ---- bound and free ----------------------------------------------------

    /// Days from one village to another, with loads where any ever went.
    fn days_between(&self, from: SettlementId, to: SettlementId) -> Option<f64> {
        let site = |id: SettlementId| self.villages()[id.index()].site;
        let (from, to) = (site(from), site(to));
        if let Some((days, _)) = self.ways.route(from, to) {
            return Some(days);
        }
        let near = self.ways.neighbours(from, REACH_DAYS);
        near.iter().find(|n| n.site == to).map(|n| n.days)
    }

    fn is_in_reach(&self, of: SettlementId, lord: SettlementId) -> bool {
        let rule = self.villages()[lord.index()].ties.rule;
        let tallies = rule.is_some_and(|r| r.tallies >= TALLY_YEARS);
        let reach = if tallies { TALLIED_REACH } else { REACH };
        self.days_between(of, lord)
            .is_some_and(|days| days <= reach)
    }

    /// Whom nothing binds any more goes, and all who are bound to it with it.
    fn part(&mut self, year: u16, lords: &mut [Option<SettlementId>]) {
        for n in 0..lords.len() {
            let village = &self.villages()[n];
            let Some(bond) = village.ties.bond else {
                continue;
            };
            let id = village.id;
            if let Some(end) = village.end().filter(|_| village.over.is_some()) {
                // It is counted among the losses of those above it, but bound no more.
                let village = &mut self.villages.all_mut()[n];
                village.ties = Ties::default();
                let event = village.number(end);
                self.lose(year, id, event, lords);
                lords[n] = None;
                continue;
            }
            let lord = &self.villages()[bond.to.index()];
            let what = if lord.over.is_some() {
                What::Gone
            } else if !self.is_in_reach(id, bond.to) {
                What::TooFar
            } else if village.ties.weigh(bond.to, year) <= 0.0 {
                bond.what
            } else {
                continue;
            };
            let gone = lord.end().filter(|_| what == What::Gone);
            let gone = gone.map(|end| self.villages.all_mut()[bond.to.index()].number(end));
            let village = &mut self.villages.all_mut()[n];
            let deed = gone.or_else(|| village.elsewhere(village.place(bond.knelt.nth)?));
            let Some(deed) = deed else { continue };
            let because = village.event(bond.knelt);
            let Some(event) = village.enter(Told::BrokeAway { what, deed }, because.as_slice())
            else {
                continue;
            };
            village.ties.bond = None;
            self.realms.broke[what as usize] += 1;
            self.lose(year, id, event, lords);
            lords[n] = None;
        }
    }

    /// All above it lose this village, and with it those under it.
    fn lose(&mut self, year: u16, id: SettlementId, event: Cited, lords: &[Option<SettlementId>]) {
        let heads = self.villages()[id.index()].life.residents();
        let above = std::iter::successors(lords[id.index()], |l| lords[l.index()]);
        self.realms.losses.extend(above.map(|lord| Loss {
            lord,
            year,
            heads,
            event,
        }));
    }

    /// Whoever is free kneels to the one to whom it owes most, if that is enough and
    /// more than that one owes it. Those who owe most do it first.
    fn kneel(&mut self, year: u16, lords: &mut [Option<SettlementId>]) {
        let mut would: Vec<(f64, SettlementId, SettlementId)> = Vec::new();
        for village in self.living().filter(|v| v.ties.bond.is_none()) {
            let id = village.id;
            let others = village.ties.others(year).into_iter();
            let may = others.filter(|(who, weight)| {
                let there = &self.villages()[who.index()];
                *weight >= KNEELS_FROM
                    && there.over.is_none()
                    && *weight > there.ties.weigh(id, year)
                    && self.is_in_reach(id, *who)
            });
            let most = may.max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
            would.extend(most.map(|(who, weight)| (weight, id, who)));
        }
        would.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        for (_, id, lord) in would {
            let mut above = std::iter::successors(Some(lord), |l| lords[l.index()]);
            if above.any(|l| l == id) {
                continue;
            }
            let village = &mut self.villages.all_mut()[id.index()];
            let of = village.ties.dealings.iter().filter(|d| d.who == lord);
            let mut deeds: Vec<(f64, Dealing)> = of.map(|d| (d.weight(year), *d)).collect();
            deeds.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.what.cmp(&b.1.what)));
            let Some(Dealing { what, event, .. }) = deeds.first().map(|d| d.1) else {
                continue;
            };
            // What tells of them here. Of the founding only the other side tells.
            let because = deeds.iter().filter_map(|d| village.told_of(d.1.event));
            let because: Vec<EventId> = because.collect();
            let Some(knelt) = village.enter(Told::Knelt { what, deed: event }, &because) else {
                continue;
            };
            village.ties.bond = Some(Bond {
                to: lord,
                knelt,
                arrears: 0,
                since: year,
                what,
            });
            lords[id.index()] = Some(lord);
            self.realms.knelt[what as usize] += 1;
        }
    }

    // ---- states ------------------------------------------------------------

    fn rule(&mut self, year: u16, lords: &[Option<SettlementId>]) {
        let mut members = vec![0u32; lords.len()];
        let mut under = vec![1u32; lords.len()];
        for lord in lords.iter().flatten() {
            members[lord.index()] += 1;
            for above in std::iter::successors(Some(*lord), |l| lords[l.index()]) {
                under[above.index()] += 1;
            }
        }
        for (n, members) in members.iter().enumerate() {
            let village = &mut self.villages.all_mut()[n];
            if *members == 0 || village.over.is_some() {
                village.ties.rule = None;
                continue;
            }
            let heads = village.life.residents();
            let Some(head) = village.ties.rule.map(|r| r.head).or_else(|| village.heir()) else {
                continue;
            };
            let rule = village.ties.rule.get_or_insert(Rule {
                head,
                guards: 0,
                since: year,
                tallies: 0,
            });
            rule.tallies = if *members >= TALLY_MEMBERS && heads >= TALLY_HEADS {
                (rule.tallies + 1).min(TALLIES_LAST)
            } else {
                rule.tallies.saturating_sub(1)
            };
        }
        self.count_states(year, lords, &under);
    }

    fn count_states(&mut self, year: u16, lords: &[Option<SettlementId>], under: &[u32]) {
        let realms = &mut self.realms;
        realms
            .losses
            .retain(|l| usize::from(year - l.year) < FALL_YEARS);
        for (id, now) in (0..).map(SettlementId).zip(under) {
            if *now > 1 {
                realms.under.entry(id).or_insert(Under {
                    counts: VecDeque::new(),
                    since: None,
                });
            }
        }
        let mut fallen = Vec::new();
        realms.under.retain(|id, state| {
            let now = under[id.index()];
            let stands = now >= STATE && lords[id.index()].is_none();
            state.since = state.since.or(Some(year)).filter(|_| stands);
            if state.since.is_some_and(|since| year - since >= LASTED) {
                realms.lasted.insert(*id);
            }
            let bound = lords[id.index()].is_some();
            if bound && state.counts.is_empty() {
                // Part of another state, and what it loses is that one's loss.
                return now > 1;
            }
            if state.counts.len() == FALL_YEARS {
                state.counts.pop_front();
            }
            state.counts.push_back(now);
            let had = state.counts.iter().copied().max().unwrap_or(now);
            if had >= STATE && now * 2 <= had {
                fallen.push((*id, had, now));
                // Whatever it loses from here on is another fall.
                state.counts = VecDeque::from([now]);
            }
            if bound {
                // It put itself under another this year, whether it had fallen or not.
                state.counts.clear();
                return now > 1;
            }
            had > 1
        });
        for (root, had, left) in fallen {
            let losses = self.realms.losses.iter().filter(|l| l.lord == root);
            let first = losses.max_by_key(|l| (l.heads, Reverse(l.event)));
            let village = &mut self.villages.all_mut()[root.index()];
            let (Some(first), None) = (first.map(|l| l.event), village.over) else {
                continue;
            };
            let told = Told::StateFell {
                had: had - 1,
                left: left - 1,
                first,
            };
            if let Some(event) = village.enter(told, &[]) {
                self.realms.falls.push(Fall {
                    root,
                    year,
                    had,
                    left,
                    event,
                });
            }
        }
    }

    /// That nobody is under himself or bound to a place where nobody lives for longer
    /// than until the next turn of the year.
    pub(super) fn audit_bonds(&self) -> Vec<String> {
        let mut wrong = Vec::new();
        let lord = |id: SettlementId| self.villages()[id.index()].ties.bond.map(|b| b.to);
        let most = self.villages().len();
        for village in self.living() {
            let above = std::iter::successors(lord(village.id), |id| lord(*id));
            if above.take(most).count() == most {
                wrong.push(format!("{} is under itself", village.id));
            }
            let (Some(bond), dealings) = (village.ties.bond, village.ties.dealings()) else {
                continue;
            };
            let end = self.villages()[bond.to.index()].over;
            if end.is_some_and(|end| end < self.tick()) || dealings.len() > Ties::MOST {
                wrong.push(format!("{} is bound to nobody: {bond:?}", village.id));
            }
        }
        wrong
    }

    /// Whether all that a file says of bonds can be: whom it names is there, what it
    /// cites is told, and nothing lies in years to come.
    pub(super) fn has_possible_bonds(&self) -> bool {
        let (year, all) = (self.year(), self.villages());
        let there = |id: SettlementId| id.index() < all.len();
        let told = |cited| self.find(cited).is_some();
        let ties = all.iter().map(|v| &v.ties).all(|ties| {
            let dealings = ties.dealings.iter();
            let mut bonds = ties.bond.iter();
            ties.dealings.len() <= Ties::MOST
                && dealings
                    .into_iter()
                    .all(|d| there(d.who) && d.year <= year && told(d.event))
                && bonds.all(|b| there(b.to) && b.since <= year && told(b.knelt))
                && ties.rule.is_none_or(|r| r.since <= year)
        });
        let Realms {
            helped,
            under,
            losses,
            knelt: _,
            broke: _,
            falls,
            lasted,
        } = &self.realms;
        ties && helped
            .iter()
            .all(|((to, from), (_, sent))| there(*to) && there(*from) && told(*sent))
            && under
                .iter()
                .all(|(id, state)| there(*id) && state.since.is_none_or(|y| y <= year))
            && losses
                .iter()
                .all(|l| there(l.lord) && l.year <= year && told(l.event))
            && falls.iter().all(|f| there(f.root) && told(f.event))
            && lasted.iter().all(|id| there(*id))
    }

    /// Everybody who rules others and is bound to nobody: how many settlements that
    /// makes, itself included, and how many people.
    pub fn states(&self) -> Vec<(SettlementId, u32, i64)> {
        let lord = |id: SettlementId| self.villages()[id.index()].ties.bond.map(|b| b.to);
        let mut states: BTreeMap<SettlementId, (u32, i64)> = BTreeMap::new();
        for village in self.living() {
            let root = std::iter::successors(Some(village.id), |id| lord(*id)).last();
            let state = states.entry(root.unwrap_or(village.id)).or_default();
            *state = (state.0 + 1, state.1 + village.life.residents());
        }
        states.retain(|_, (settlements, _)| *settlements > 1);
        states
            .into_iter()
            .map(|(id, (n, heads))| (id, n, heads))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;

    use super::*;
    use crate::continent::Far;
    use crate::gods::WithGods;
    use crate::planet::Planet;
    use crate::rules::Rules;

    fn dealing(who: u32, what: What, year: u16) -> Dealing {
        let who = SettlementId(who);
        Dealing {
            who,
            event: Cited { home: who, nth: 0 },
            year,
            what,
            much: 7,
        }
    }

    fn bond(to: u32, what: What) -> Bond {
        let (home, nth) = (SettlementId(99), 4);
        Bond {
            to: SettlementId(to),
            knelt: Cited { home, nth },
            arrears: 0,
            since: 12,
            what,
        }
    }

    #[test]
    fn what_is_remembered_takes_little_room() {
        assert!(Ties::MOST * size_of::<Dealing>() <= 256);
        assert!(size_of::<Option<Bond>>() + size_of::<Option<Rule>>() <= 48);
    }

    #[test]
    fn a_dealing_is_renewed_and_the_oldest_forgotten() {
        let mut ties = Ties::default();
        for n in 0..Ties::MOST as u32 {
            ties.remember(dealing(n, What::Fed, 100 + n as u16));
        }
        ties.remember(dealing(0, What::Fed, 200));
        assert_eq!(ties.dealings().len(), Ties::MOST);
        ties.remember(dealing(0, What::Kin, 201));
        assert_eq!(ties.dealings().len(), Ties::MOST);
        // That with the second was the oldest once that with the first was renewed.
        let forgotten = |d: &&Dealing| d.who == SettlementId(1);
        assert_eq!(ties.dealings().iter().find(forgotten), None);
        assert_eq!(ties.dealings()[0], dealing(0, What::Fed, 200));
    }

    #[test]
    fn kin_and_what_bound_it_are_not_forgotten_for_chance_loads() {
        let mut ties = Ties {
            bond: Some(bond(1, What::Water)),
            ..Ties::default()
        };
        let founders = Dealing {
            much: 50,
            ..dealing(0, What::Kin, 100)
        };
        let bound = [dealing(1, What::Water, 100), dealing(1, What::Fed, 1)];
        ties.remember(founders);
        bound.into_iter().for_each(|d| ties.remember(d));
        for n in 0..40 {
            ties.remember(dealing(2 + n, What::Fed, 100 + n as u16));
        }
        assert_eq!(ties.dealings().len(), Ties::MOST);
        assert_eq!(ties.dealings()[0], founders);
        assert_eq!(ties.dealings()[1..3], bound);
    }

    #[test]
    fn a_traveller_pushes_out_neither_founders_nor_a_good_year() {
        let mut ties = Ties::default();
        let kin = |who, much| Dealing {
            much,
            ..dealing(who, What::Kin, 100)
        };
        let fed = Dealing {
            much: 80,
            ..dealing(1, What::Fed, 100)
        };
        ties.remember(kin(0, 50));
        ties.remember(fed);
        for n in 0..30 {
            ties.remember(kin(2 + n, 1));
        }
        assert_eq!(ties.dealings().len(), Ties::MOST);
        assert_eq!(ties.dealings()[..2], [kin(0, 50), fed]);
        // Nor does he take the place of what weighs more than he does.
        let mut full = Ties::default();
        (0..Ties::MOST as u32).for_each(|n| full.remember(kin(n, 9)));
        let before = full.clone();
        full.remember(kin(99, 1));
        assert_eq!(full, before);
    }

    #[test]
    fn a_kind_keeps_its_number_and_ties_can_be_saved() {
        for (n, what) in What::ALL.into_iter().enumerate() {
            assert_eq!(postcard::to_stdvec(&what).expect("saves"), [n as u8]);
        }
        let mut ties = Ties::default();
        ties.remember(dealing(3, What::God, 12));
        ties.bond = Some(bond(3, What::God));
        ties.rule = Some(Rule {
            head: 4,
            guards: 2,
            since: 9,
            tallies: 0,
        });
        let bytes = postcard::to_stdvec(&ties).expect("saves");
        assert_eq!(postcard::from_bytes::<Ties>(&bytes).expect("loads"), ties);
    }

    /// A planet with a state of five, and its root.
    fn realm() -> &'static (Continent, SettlementId) {
        static LAND: OnceLock<(Continent, SettlementId)> = OnceLock::new();
        LAND.get_or_init(|| {
            let rules = Rules {
                bonds: true,
                ..Rules::default()
            };
            let land = Continent::by(Planet::new(11), WithGods::Off, rules);
            let mut land = land.expect("room for four villages");
            land.advance_years(300, 2);
            loop {
                let state = land.states().into_iter().find(|s| s.1 >= STATE);
                if let Some((root, ..)) = state {
                    return (land, root);
                }
                assert!(land.year() < 1000, "no state in a thousand years");
                land.advance_years(1, 2);
            }
        })
    }

    fn bound_to(land: &Continent, lord: SettlementId) -> Vec<SettlementId> {
        let to = |v: &&Settlement| v.ties.bond.is_some_and(|b| b.to == lord);
        land.living().filter(to).map(|v| v.id).collect()
    }

    fn far(land: &Continent, cited: Cited) -> Far {
        land.find(cited).expect("found again")
    }

    #[test]
    fn whoever_kneels_says_for_what() {
        let (land, _) = realm();
        assert_eq!(land.audit(), Vec::<String>::new());
        let mut bonds = 0;
        for (id, bond) in land.living().filter_map(|v| Some((v.id, v.ties.bond?))) {
            bonds += 1;
            assert_eq!(bond.knelt.home, id);
            assert!(bond.what.speaks_for());
            // First the deed itself, as told by who did it or by whom it befell.
            let deed = land.causes(far(land, bond.knelt))[0];
            assert!(land.tell(deed).is_some());
        }
        assert_eq!(bonds, land.states().iter().map(|s| s.1 - 1).sum::<u32>());
    }

    #[test]
    fn a_bond_goes_with_the_deeds_that_made_it() {
        let (land, root) = realm();
        let member = bound_to(land, *root)[0];
        let mut land = land.clone();
        let ties = &mut land.villages.get_mut(member).expect("a member").ties;
        ties.dealings.retain(|d| d.who != *root);
        let year = land.year();
        let mut lords: Vec<_> = land
            .villages()
            .iter()
            .map(|v| v.ties.bond.map(|b| b.to))
            .collect();
        land.part(year, &mut lords);
        let village = &land.villages()[member.index()];
        assert_eq!((village.ties.bond, lords[member.index()]), (None, None));
    }

    #[test]
    fn a_fall_leads_back_to_what_once_bound_them() {
        let (land, root) = realm();
        let mut land = land.clone();
        let falls = land.realms.falls.len();
        // In a turn of the year they forget all that the state ever did for them, the
        // water too, which binds anew each year.
        let year = land.year();
        land.remember_year(year);
        let members = bound_to(&land, *root);
        for member in &members {
            let ties = &mut land.villages.get_mut(*member).expect("a member").ties;
            ties.dealings.retain(|d| d.who != *root);
        }
        let lords = land.villages().iter().map(|v| v.ties.bond.map(|b| b.to));
        let mut lords: Vec<_> = lords.collect();
        land.part(year, &mut lords);
        land.kneel(year, &mut lords);
        land.rule(year, &lords);
        let fall = land.realms.falls[falls..].iter().find(|f| f.root == *root);
        let fall = fall.expect("it fell");
        assert!(fall.had >= STATE && fall.left * 2 <= fall.had);
        let event = far(&land, fall.event);
        assert!(land.tell(event).expect("told").1.contains("fell"));
        // From the fall to who broke away first, to the kneeling, to the deed for which
        // it knelt, and on to where no other cause is known.
        let broke = land.causes(event)[0];
        assert!(members.contains(&broke.village));
        let knelt = land.causes(broke);
        let knelt = knelt.iter().find(|f| f.village == broke.village);
        let deed = land.causes(*knelt.expect("it had knelt"))[0];
        let mut at = deed;
        let mut steps = 0;
        while let Some(cause) = land.causes(at).first() {
            at = *cause;
            steps += 1;
        }
        assert!(steps < 100_000 && land.tell(at).is_some());
        assert_eq!(land.audit(), Vec::<String>::new());
    }
}
