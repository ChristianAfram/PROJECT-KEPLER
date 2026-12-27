//! One continent of the planet, and the villages that found each other on it.
//!
//! Year 0 has the four first villages, one in each kind of land, and nobody else
//! lives there. From then on every village comes from another: at the turn of each
//! year those who would go ([`crate::coarse::found`]) look for the best free place
//! that somebody at home knows of, and if there is one they go there with their share
//! of what the village has. A village whose last people die or give up is over, and
//! its place is free again.
//!
//! What happens within the month touches one village alone, so any thread may live it.
//! What touches several is done here: loads of food at the end of each month
//! ([`trade`]), all else once a year, in the order of their numbers.
//!
//! `approximate`: whoever leaves a village alone or in need is gone beyond what is
//! simulated, though the next village may have room; strangers who come are of those
//! who once left. What a place looks like when somebody looks, its hills and its river,
//! belongs to its number and not to the globe ([`Locale`] is of the globe). What
//! founders and those who marry hold of the gods is as much, and as unlike, as in the
//! village they leave.

mod crafts;
pub mod goods;
pub mod keep;
pub mod moves;
pub mod names;
pub mod trade;

use std::collections::BTreeMap;
use std::sync::Arc;

use self::goods::Goods;
use self::moves::Moves;
use self::trade::{Reach, Store, Trade};
use crate::clock::{DAY, Tick, YEAR};
use crate::coarse::found::{Why, Wish};
use crate::coarse::goods::FAIR_DAYS;
use crate::gods::WithGods;
use crate::homeland::Homeland;
use crate::ids::SettlementId;
use crate::locale::Locale;
use crate::planet::lode::Lodes;
use crate::planet::ways::Ways;
use crate::planet::{Planet, Site, SiteId};
use crate::rules::Rules;
use crate::settlements::{
    Cited, Crew, LoggedOrder, Order, Place, Settlement, Settlements, Settling, Turn, crew,
};
use crate::ties::Bonds;
use crate::world::StateHash;

/// How far people know the land around their village, days on foot.
pub const KNOWN_DAYS: f64 = 2.5;
/// What a day more of the way takes off a place, in points of `Site::score`.
const DAY_COSTS: f64 = 40.0;
/// What it is worth that people know how to live in such a land.
const OWN_KIND: f64 = 100.0;
/// Points by which a place must be better than home to draw people who lack nothing.
const BETTER_BY: f64 = 60.0;

/// How far away the young look for somebody to marry, days on foot.
const COURTING_DAYS: f64 = 2.0;

/// Something in the history of one of the villages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Far {
    pub village: SettlementId,
    pub past: Place,
}

/// The number from which the hills and the river of a place are made. Those of the four
/// first villages are made from the planet's own.
pub fn seed_at(planet: u64, site: SiteId) -> u64 {
    let mut hash = blake3::Hasher::new();
    hash.update(&planet.to_le_bytes());
    hash.update(&site.0.to_le_bytes());
    let mut seed = [0; 8];
    hash.finalize_xof().fill(&mut seed);
    // Half of them all, so that a few can be added to it.
    u64::from_le_bytes(seed) >> 1
}

#[derive(Clone, Debug)]
pub struct Continent {
    planet: Planet,
    ways: Ways,
    villages: Settlements,
    /// Who lives on which site.
    at: BTreeMap<SiteId, SettlementId>,
    trade: Trade,
    moves: Moves,
    goods: Goods,
    /// Follows from the ways. Forgotten when they change.
    reach: Reach,
    /// The rock of the planet, by the rule of crafts.
    lodes: Option<Lodes>,
    /// Sets the throws that concern people apart from those of the same planet with
    /// another. 0 is the first.
    luck: u64,
}

/// Two who marry: one goes to live where the other stays.
struct Match {
    from: SettlementId,
    to: SettlementId,
    goes: u32,
    stays: u32,
    /// In which it lies where they will live.
    land: Homeland,
}

impl Continent {
    /// The first four villages. `None` if no continent has room for them.
    pub fn new(planet: Planet) -> Option<Self> {
        Self::among(planet, WithGods::Off)
    }

    /// The same, with or without gods who live on what people believe.
    pub fn among(planet: Planet, gods: WithGods) -> Option<Self> {
        Self::by(planet, gods, Rules::default())
    }

    /// The same, where people live by some of the rules on trial.
    pub fn by(planet: Planet, gods: WithGods, rules: Rules) -> Option<Self> {
        let first = planet.first_sites()?;
        let mut ways = Ways::new(&planet);
        for site in &first {
            ways.settle(&planet, site.id, 0);
        }
        let sites = first.map(|s| (s.id, s.homeland, Locale::of(&s, planet.seed)));
        let mut villages = Settlements::first(planet.seed, &sites, gods);
        villages.rules = rules;
        let mut continent = Self {
            villages,
            at: first
                .iter()
                .map(|s| s.id)
                .zip((0..).map(SettlementId))
                .collect(),
            ways,
            trade: Trade::default(),
            moves: Moves::default(),
            goods: Goods::default(),
            reach: Reach::default(),
            lodes: None,
            luck: 0,
            planet,
        };
        continent.name_villages();
        if rules.crafts {
            continent.begin_crafts();
        }
        Some(continent)
    }

    /// The same founding, with or without ties between people.
    ///
    /// `approximate`: whoever goes to another village, to found it, to marry or to live
    /// there, brings none but those to the people of the same house.
    pub fn with_ties(mut self, bonds: Bonds) -> Self {
        self.villages = self.villages.with_ties(bonds);
        self
    }

    pub fn bonds(&self) -> Bonds {
        self.villages.bonds()
    }

    /// The same planet under the same sky, where people have other luck. Before any time
    /// has passed.
    pub fn with_luck(mut self, luck: u64) -> Self {
        self.luck = luck;
        for n in 0..self.villages().len() {
            let village = self.villages.get_mut(SettlementId(n as u32));
            if let Some(counts) = village.and_then(Settlement::counted_mut) {
                counts.set_luck(luck);
            }
        }
        self
    }

    pub fn planet(&self) -> &Planet {
        &self.planet
    }

    pub fn ways(&self) -> &Ways {
        &self.ways
    }

    /// All that ever were, by number.
    pub fn villages(&self) -> &[Settlement] {
        self.villages.all()
    }

    /// Those where somebody lives.
    pub fn living(&self) -> impl Iterator<Item = &Settlement> {
        self.villages().iter().filter(|v| v.over.is_none())
    }

    pub fn tick(&self) -> Tick {
        self.villages.tick()
    }

    /// See [`Settlements::apply`].
    pub fn apply(&mut self, order: Order) -> bool {
        self.villages.apply(order)
    }

    pub fn orders(&self) -> &[LoggedOrder] {
        self.villages.orders()
    }

    /// See [`Settlements::run_ahead`].
    pub fn run_ahead(&mut self, id: SettlementId, minutes: Tick) -> bool {
        self.villages.run_ahead(id, minutes)
    }

    /// The land and the number from which the hills and the river of a village are made.
    pub fn ground_of(&self, id: SettlementId) -> Option<(Homeland, u64)> {
        let village = self.villages.get(id)?;
        let seed = match village.mother {
            Some(_) => self.seed_of(village.site),
            None => self.planet.seed,
        };
        Some((village.life.homeland(), seed))
    }

    /// Hash of the complete state, history and annals included.
    pub fn hash(&self) -> StateHash {
        let mut all = blake3::Hasher::new();
        all.update(&self.villages.hash().0);
        all.update(&self.ways.hash().0);
        all.update(&postcard::to_stdvec(&self.trade).expect("trade serialises"));
        for village in self.villages() {
            all.update(&postcard::to_stdvec(village.annals()).expect("annals serialise"));
        }
        let rules = self.villages.rules;
        if rules != Rules::default() {
            let more = (rules.moves, rules.goods, &self.moves, &self.goods);
            all.update(&postcard::to_stdvec(&more).expect("moves serialise"));
        }
        if self.luck != 0 {
            all.update(&self.luck.to_le_bytes());
        }
        StateHash(*all.finalize().as_bytes())
    }

    // ---- time --------------------------------------------------------------

    /// Let so many months pass, on so many threads. How a span is cut up and how many
    /// threads there are never matters.
    pub fn advance_months(&mut self, months: u32, threads: usize) {
        let mut crew = crew(threads);
        // Who goes at the turn of a year settles down while the others live on.
        let mut new = Vec::new();
        for _ in 0..months {
            let coming = std::mem::take(&mut new);
            let seen = self.villages.advance_and_see(&mut crew, coming, Store::of);
            self.send_loads(&mut crew, seen);
            if self.villages.rules.moves {
                self.find_places();
            }
            if self.villages.rules.goods && self.tick() % (FAIR_DAYS * DAY) == 0 {
                self.hold_fair();
                if self.tick() % YEAR == 0 {
                    self.turn_shops();
                }
            }
            if self.tick() % YEAR == 0 {
                self.turn_ways();
                if self.villages.rules.crafts {
                    self.turn_crafts(&mut crew);
                }
                new = self.turn_of_the_year(&mut crew);
                self.turn_annals(&mut crew);
                self.name_those_who_go(&mut new);
            }
        }
        self.villages.settle(new, &mut crew);
    }

    pub fn advance_years(&mut self, years: u32, threads: usize) {
        self.advance_months(12 * years, threads);
    }

    /// Returns those who go to found a village.
    fn turn_of_the_year(&mut self, crew: &mut Crew) -> Vec<Settling> {
        let now = self.tick();
        self.marry_between(crew);
        // Whatever one village does here leaves the others as they are, but for the
        // place that is taken or free again.
        let turns = self.villages.see(crew, Settlement::turn);
        let known = turns.len();
        let mut new = Vec::new();
        for (n, turn) in turns.into_iter().enumerate() {
            let village = &self.villages.all()[n];
            let (id, site) = (village.id, village.site);
            let (wish, provided) = match turn {
                None => continue,
                Some(Turn::Fails) => {
                    self.villages.end(id);
                    if self.villages.all()[n].over.is_some() {
                        self.ways.abandon(site);
                        self.at.remove(&site);
                    }
                    continue;
                }
                Some(Turn::Wishes(wish, provided)) => (wish, provided),
            };
            let place = place_for(&mut self.ways, &self.planet, site, &wish, provided);
            let Some(place) = place.copied() else {
                continue;
            };
            let next = SettlementId((known + new.len()) as u32);
            let founding = self.villages.send(id, wish, next, place.homeland);
            if let Some((founding, sent_by)) = founding
                && self.ways.settle(&self.planet, place.id, now)
            {
                self.at.insert(place.id, next);
                let crafts = self.crafts_for(id, place.id).map(Box::new);
                new.push(Settling {
                    site: place.id,
                    land: place.homeland,
                    seed: self.seed_of(place.id),
                    locale: Locale::of(&place, self.planet.seed),
                    founding: Arc::new(founding),
                    sent_by,
                    bonds: self.villages.bonds(),
                    name: String::new(),
                    crafts,
                    luck: self.luck,
                });
            }
        }
        new
    }

    /// Whoever finds nobody to marry at home finds somebody in a village near by, the
    /// eldest first and the nearest village first. She goes to him if there is room for
    /// two, else he to her.
    fn marry_between(&mut self, crew: &mut Crew) {
        let matches = self.find_matches(crew);
        let wed = self.villages.pairwise(
            crew,
            matches.iter().map(|m| (m.from, m.to)).collect(),
            |n, from, to| {
                let m = &matches[n];
                let party = from.wed_away(m.goes, m.land);
                if let Some((party, creed)) = party {
                    to.wed_here(party, creed.as_ref(), m.stays);
                    return true;
                }
                false
            },
        );
        let mut moved = vec![(0u16, 0u16); self.villages().len()];
        for (m, _) in matches
            .iter()
            .zip(wed)
            .filter(|(_, wed)| *wed == Some(true))
        {
            moved[m.from.index()].0 += 1;
            moved[m.to.index()].1 += 1;
        }
        self.villages.each(crew, moved, |village, (went, came)| {
            village.tell_weddings(went, came);
        });
    }

    fn find_matches(&self, crew: &mut Crew) -> Vec<Match> {
        let mut seekers = self.villages.see(crew, Settlement::seekers);
        let mut matches = Vec::new();
        for hers in 0..seekers.len() {
            let site = self.villages()[hers].site;
            for woman in std::mem::take(&mut seekers[hers][0]) {
                let near = self.ways.neighbours(site, COURTING_DAYS).iter();
                let found = near.filter_map(|n| self.at.get(&n.site)).find_map(|his| {
                    let men = &seekers[his.index()][1];
                    Some((his.index(), men.iter().position(|m| m.suits(&woman))?))
                });
                let Some((his, man)) = found else {
                    continue;
                };
                let man = seekers[his][1].remove(man);
                let (from, to, goes, stays) = if man.has_room {
                    (hers, his, woman.number, man.number)
                } else {
                    (his, hers, man.number, woman.number)
                };
                let id = |n: usize| SettlementId(n as u32);
                let Some(site) = self.planet.site(self.villages()[to].site) else {
                    continue;
                };
                matches.push(Match {
                    from: id(from),
                    to: id(to),
                    goes,
                    stays,
                    land: site.homeland,
                });
            }
        }
        matches
    }

    /// A place keeps its hills and its river, whoever settles there and when.
    fn seed_of(&self, site: SiteId) -> u64 {
        seed_at(self.planet.seed, site)
    }

    // ---- why ---------------------------------------------------------------

    /// The direct causes, that in another village first, else most important first.
    pub fn causes(&self, of: Far) -> Vec<Far> {
        let Some(village) = self.villages.get(of.village) else {
            return Vec::new();
        };
        let far = village.elsewhere(of.past).and_then(|c| self.find(c));
        let near = village.causes(of.past).into_iter().map(|past| Far {
            village: of.village,
            past,
        });
        far.into_iter().chain(near).collect()
    }

    /// Where the event that was cited is told now.
    pub fn find(&self, cited: Cited) -> Option<Far> {
        let past = self.villages.get(cited.home)?.place(cited.nth)?;
        Some(Far {
            village: cited.home,
            past,
        })
    }

    /// How a village came to be, first the founding, then its causes back to where no
    /// other is known.
    pub fn how_founded(&self, id: SettlementId) -> Vec<Far> {
        let Some(village) = self.villages.get(id) else {
            return Vec::new();
        };
        let mut at = Far {
            village: id,
            past: village.beginning(),
        };
        let mut chain = vec![at];
        // A cause is always older, so this ends.
        while let Some(cause) = self.causes(at).first() {
            chain.push(*cause);
            at = *cause;
        }
        chain
    }

    /// When and what, in words.
    pub fn tell(&self, far: Far) -> Option<(Tick, String)> {
        self.villages.get(far.village)?.tell(far.past)
    }

    // ---- law 3 -------------------------------------------------------------

    /// Violations of law 3 and of the register of places. Empty when healthy.
    pub fn audit(&self) -> Vec<String> {
        let mut wrong = self.villages.audit();
        // Every founder, and all they took, is on the books of both villages; so is
        // whoever married into another.
        let mut founded = [0; 3];
        let mut by_mother: BTreeMap<SettlementId, [i64; 3]> = BTreeMap::new();
        for founding in self.villages().iter().filter_map(|v| v.founded.as_ref()) {
            let heads = founding.people().count() as i64;
            let sums = by_mother.entry(founding.mother).or_default();
            for (n, more) in [heads, founding.food(), founding.money()]
                .into_iter()
                .enumerate()
            {
                sums[n] += more;
                founded[n] += more;
            }
        }
        let mut sent = [0; 3];
        for village in self.villages() {
            let net = village.sent();
            for (sum, more) in sent.iter_mut().zip([net.heads, net.food, net.money]) {
                *sum += more;
            }
            let given = by_mother.remove(&village.id).unwrap_or_default();
            if village.gave_founders().is_some_and(|gave| gave != given) {
                wrong.push(format!(
                    "{} has not given what its daughters have",
                    village.id
                ));
            }
        }
        if sent != founded {
            wrong.push(format!(
                "the villages sent {sent:?} in all and founded {founded:?}"
            ));
        }
        wrong.extend(self.audit_loads());
        let mut lived_in: Vec<SiteId> = self.living().map(|v| v.site).collect();
        lived_in.sort_unstable();
        if !self.ways.history().settled.keys().eq(&lived_in) {
            wrong.push("the villages are not where the map has them".into());
        }
        wrong
    }
}

/// The best place that those at `home` know of and can live to see the first harvest
/// in, by the kinds of land for which they have food. Poor ones only when no good one
/// is free, and only for those who must go.
fn place_for<'p>(
    ways: &mut Ways,
    planet: &'p Planet,
    home: SiteId,
    wish: &Wish,
    provided: [bool; 4],
) -> Option<&'p Site> {
    let own = planet.site(home)?;
    let worth = |site: &Site, days: f64| {
        let kind = f64::from(u8::from(site.homeland == own.homeland));
        f64::from(site.score()) + kind * OWN_KIND - days * DAY_COSTS
    };
    let least = if wish.why == Why::BetterPlace {
        f64::from(own.score()) + OWN_KIND + BETTER_BY
    } else {
        f64::NEG_INFINITY
    };
    let free = ways.free_sites(planet, home, KNOWN_DAYS);
    let fit = free
        .iter()
        .filter(|f| worth(f.site, f.days) >= least && provided[f.site.homeland as usize]);
    fit.max_by(|a, b| {
        let good = b.site.is_poor().cmp(&a.site.is_poor());
        let (x, y) = (worth(a.site, a.days), worth(b.site, b.days));
        good.then(x.total_cmp(&y)).then(b.site.id.cmp(&a.site.id))
    })
    .map(|f| f.site)
}
