//! Who is close kin of whom in a counted village: close kin do not marry.
//!
//! As in `systems::demography`: one is a parent or grandparent of the other, or they have
//! one of these in common, as uncles, aunts and first cousins do. For that a village
//! remembers the parents of all who are parents of somebody here, dead or alive.
//!
//! `approximate`: strangers from beyond the land are no kin of anybody.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{Counts, NOBODY, Soul};
use crate::ids::{SettlementId, Who};

/// Somebody, their parents and their grandparents, as far as they are known.
pub(crate) type Forebears = [Option<Who>; 7];

/// Mother and father, the parents of the mother and those of the father.
pub(crate) type Elders = [Option<Who>; 6];

/// Those of this village by the numbers they have in the counts.
const HERE: SettlementId = SettlementId(u32::MAX);

/// Youngest age at which somebody comes to live elsewhere married, or has a child: in
/// the villages of a planet always, elsewhere before they came.
pub(crate) const WED_FROM: i32 = 19;

/// What the souls themselves do not say of their descent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Kin {
    /// Mother and father of whoever is a parent of somebody here, by number.
    parents: BTreeMap<u32, [u32; 2]>,
    /// The parents and grandparents of those who came from another village.
    pub absent: BTreeMap<u32, Elders>,
}

pub(crate) fn are_kin(a: &Forebears, b: &Forebears) -> bool {
    a.iter().flatten().any(|who| b.contains(&Some(*who)))
}

impl Kin {
    fn parents_of(&self, number: u32, known: [u32; 2]) -> [Option<Who>; 2] {
        let absent = self.absent.get(&number).copied().unwrap_or_default();
        let here = |n: u32| {
            let village = HERE;
            (n != NOBODY).then_some(Who { village, number: n })
        };
        [here(known[0]).or(absent[0]), here(known[1]).or(absent[1])]
    }

    pub(super) fn forebears(&self, soul: &Soul) -> Forebears {
        let of = |who: Option<Who>| {
            let number = who.filter(|w| w.village == HERE).map(|w| w.number);
            number.map_or([None; 2], |n| {
                let known = self.parents.get(&n).copied();
                self.parents_of(n, known.unwrap_or([NOBODY; 2]))
            })
        };
        let me = Who {
            village: HERE,
            number: soul.id,
        };
        let parents = self.parents_of(soul.id, [soul.mother, soul.father]);
        let absent = self.absent.get(&soul.id).copied().unwrap_or_default();
        let ([a, b], [c, d]) = (of(parents[0]), of(parents[1]));
        let elders = [
            a.or(absent[2]),
            b.or(absent[3]),
            c.or(absent[4]),
            d.or(absent[5]),
        ];
        let [a, b, c, d] = elders;
        [Some(me), parents[0], parents[1], a, b, c, d]
    }

    /// They have a child.
    pub(super) fn begets(&mut self, parent: &Soul) {
        self.know(parent.id, [parent.mother, parent.father]);
    }

    pub(super) fn know(&mut self, parent: u32, of: [u32; 2]) {
        if of != [NOBODY; 2] {
            self.parents.insert(parent, of);
        }
    }

    /// The people of a village that others founded, by their place among them.
    pub(crate) fn of_founders(&mut self, elders: Vec<Elders>) {
        for (n, elders) in elders.into_iter().enumerate() {
            self.miss(n as u32, elders);
        }
    }

    /// Somebody came from elsewhere, and has the number `id` here.
    pub(super) fn miss(&mut self, id: u32, elders: Elders) {
        if elders != [None; 6] {
            self.absent.insert(id, elders);
        }
    }

    /// The same by the numbers people get when somebody looks.
    pub(crate) fn renumbered(&self, number: impl Fn(u32) -> Option<u32>) -> Self {
        let known = |who: Who| match who.village {
            HERE => number(who.number).map(|number| Who { number, ..who }),
            _ => Some(who),
        };
        let absent = self.absent.iter();
        let absent = absent.filter_map(|(n, all)| Some((number(*n)?, all.map(|w| known(w?)))));
        Self {
            parents: BTreeMap::new(),
            absent: absent.collect(),
        }
    }
}

impl Counts {
    /// So that others can compare them with those of another village.
    pub(crate) fn forebears_known_as(
        &self,
        soul: &Soul,
        who: &dyn Fn(&Self, u32) -> Who,
    ) -> Forebears {
        let known = |w: Who| {
            if w.village == HERE {
                who(self, w.number)
            } else {
                w
            }
        };
        self.kin.forebears(soul).map(|w| w.map(known))
    }

    /// What whoever goes takes along of it.
    pub(super) fn elders(&self, soul: &Soul, who: &dyn Fn(&Self, u32) -> Who) -> Elders {
        let [_, elders @ ..] = self.forebears_known_as(soul, who);
        elders
    }

    /// Whether these two, each by home and place in it, are close kin.
    pub(super) fn are_kin(&self, [a, b]: [(usize, usize); 2]) -> bool {
        let of = |(h, n): (usize, usize)| self.kin.forebears(&self.homes[h].souls[n]);
        are_kin(&of(a), &of(b))
    }

    /// All who live here or are on the way.
    fn everybody(&self) -> impl Iterator<Item = &Soul> {
        let homes = self.homes.iter().flat_map(|h| &h.souls);
        homes.chain(self.away.iter().flat_map(|g| &g.souls))
    }

    /// All of this village who live or are forebears of somebody who does.
    pub(super) fn on_record(&self) -> BTreeSet<u32> {
        let parents = self.kin.parents.iter();
        let parents = parents.flat_map(|(n, of)| [*n, of[0], of[1]]);
        let absent = self.kin.absent.values().flatten().flatten();
        let absent = absent.filter(|w| w.village == HERE).map(|w| w.number);
        let living = self.everybody().flat_map(|s| [s.id, s.mother, s.father]);
        let all = living.chain(parents).chain(absent);
        all.filter(|n| *n != NOBODY).collect()
    }

    /// Who comes to live where kin of theirs do is known to be the same.
    pub(crate) fn meet_kin(&mut self, who: &dyn Fn(&Self, u32) -> Who) {
        if self.kin.absent.is_empty() {
            return;
        }
        let here = self.on_record().into_iter().map(|number| {
            let village = HERE;
            (who(self, number), Who { village, number })
        });
        let here: BTreeMap<Who, Who> = here.collect();
        for absent in self.kin.absent.values_mut().flatten().flatten() {
            *absent = here.get(absent).copied().unwrap_or(*absent);
        }
    }

    /// Of whom nobody here is a child, only the living matter.
    pub(super) fn forget_lines(&mut self) {
        let mut parents: BTreeSet<u32> = BTreeSet::new();
        let mut living: BTreeSet<u32> = BTreeSet::new();
        for soul in self.everybody() {
            living.insert(soul.id);
            let of = self.kin.parents_of(soul.id, [soul.mother, soul.father]);
            let of = of.into_iter().flatten().filter(|w| w.village == HERE);
            parents.extend(of.map(|w| w.number));
        }
        self.kin.parents.retain(|n, _| parents.contains(n));
        let absent = &mut self.kin.absent;
        absent.retain(|n, _| parents.contains(n) || living.contains(n));
    }
}

impl Soul {
    /// Whether nobody would say that they married too young, once they live elsewhere.
    pub(super) fn may_settle(&self, now: i32) -> bool {
        !self.wed || self.age(now) >= WED_FROM
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::continent::Continent;
    use crate::dice::Dice;
    use crate::homeland::Homeland;
    use crate::people::{Occupation, Sex};
    use crate::planet::Planet;
    use crate::settlements::Settlement;

    /// Who is wed to whom under one roof.
    fn couples(counts: &Counts) -> Vec<[&Soul; 2]> {
        let mut all = Vec::new();
        for home in &counts.homes {
            let wed = || home.souls.iter().filter(|s| s.wed);
            for her in wed().filter(|s| s.sex == Sex::Female) {
                let his = |s: &&Soul| s.sex == Sex::Male && s.family == her.family;
                all.extend(wed().find(his).map(|him| [her, him]));
            }
        }
        all
    }

    /// Parents as they were when somebody was first seen, whoever forgets them since.
    #[derive(Default)]
    struct Register(BTreeMap<Who, [Option<Who>; 2]>);

    impl Register {
        fn read(&mut self, village: &Settlement, counts: &Counts) {
            for soul in counts.everybody() {
                let [_, mother, father, ..] =
                    counts.forebears_known_as(soul, &|_, n| village.who(n));
                let parents = [mother, father];
                let kept = self.0.entry(village.who(soul.id)).or_insert(parents);
                for (kept, now) in kept.iter_mut().zip(parents) {
                    *kept = kept.or(now);
                }
            }
        }

        fn forebears(&self, who: Who) -> Forebears {
            let of = |who: Option<Who>| {
                let known = who.and_then(|w| self.0.get(&w));
                known.copied().unwrap_or_default()
            };
            let parents = of(Some(who));
            let ([a, b], [c, d]) = (of(parents[0]), of(parents[1]));
            [Some(who), parents[0], parents[1], a, b, c, d]
        }
    }

    /// Fifty villages and more, looked at at the end of each of a hundred years.
    #[test]
    fn nobody_marries_a_child_or_close_kin_on_a_whole_planet() {
        let mut now = Continent::new(Planet::new(7)).expect("room for four villages");
        let mut register = Register::default();
        let mut before: BTreeSet<Who> = BTreeSet::new();
        // Who lived in which village a year ago, and when everybody was born.
        let mut lived: BTreeSet<(SettlementId, Who)> = BTreeSet::new();
        let mut born: BTreeMap<Who, i32> = BTreeMap::new();
        let (mut watched, mut weddings, mut arrived, mut births) = (0, 0, 0, 0);
        while watched < 100 {
            now.advance_years(1, 4);
            let full = now.living().count() >= 50;
            watched += i32::from(full || watched > 0);
            let mut wed: BTreeSet<Who> = BTreeSet::new();
            let mut living = BTreeSet::new();
            for village in now.villages() {
                let counts = village.counted().expect("nobody looks");
                register.read(village, counts);
                for soul in counts.everybody() {
                    let who = village.who(soul.id);
                    living.insert((village.id, who));
                    let new = born.insert(who, soul.born).is_none();
                    let [_, mother, father, ..] = register.forebears(who);
                    for parent in [mother, father].into_iter().flatten().filter(|_| new) {
                        // Who died before the first look has no age here.
                        let Some(then) = born.get(&parent) else {
                            continue;
                        };
                        births += 1;
                        let age = (soul.born - then).div_euclid(12);
                        assert!(
                            age >= WED_FROM,
                            "{parent:?} was {age} when {who:?} was born"
                        );
                    }
                }
                for soul in counts.everybody() {
                    let who = village.who(soul.id);
                    let known = counts.forebears_known_as(soul, &|_, n| village.who(n));
                    let year = now.tick() / crate::clock::YEAR;
                    assert_eq!(known, register.forebears(who), "{soul:?} in {year}");
                }
                let month = counts.months();
                let founded = village.founded.as_ref().map(|f| f.tick);
                let begun = founded.is_some_and(|t| now.tick() - t < crate::clock::YEAR);
                for couple in couples(counts) {
                    let ages = couple.map(|s| s.age(month));
                    let who = couple.map(|s| village.who(s.id));
                    assert!(ages.iter().all(|a| *a >= 18), "{who:?} are {ages:?}");
                    // Both new to this village: they came to it married.
                    let both = who.iter().all(|w| !lived.contains(&(village.id, *w)));
                    arrived += i32::from(both && !lived.is_empty());
                    if begun || both {
                        assert!(ages.iter().all(|a| *a >= WED_FROM), "{who:?} are {ages:?}");
                    }
                    wed.extend(who);
                    // Those who are new to each other, not to being married.
                    if who.iter().any(|w| before.contains(w)) {
                        continue;
                    }
                    weddings += 1;
                    let [hers, his] = who.map(|w| register.forebears(w));
                    let known = couple.map(|s| counts.kin.forebears(s));
                    assert!(!are_kin(&hers, &his), "{hers:?}\n{his:?}\n{known:?}");
                }
            }
            before = wed;
            lived = living;
        }
        println!("{weddings} weddings, {arrived} couples arrived, {births} parents of children");
        assert!(weddings > 1000 && arrived > 1000 && births > 10_000);
    }

    #[test]
    fn strangers_had_grown_up_before_they_had_children() {
        for land in Homeland::ALL {
            let mut far = super::super::look::Unwatched::founded(land, 1);
            let now = far.counts.months();
            for n in 0..5_000 {
                let home = far.counts.strangers(&mut Dice::new(n, "strangers", 0), now);
                for soul in &home.souls {
                    assert!(soul.may_settle(now), "{soul:?}");
                    let parents = home.souls.iter();
                    let parents = parents.filter(|p| [soul.mother, soul.father].contains(&p.id));
                    let least = 12 * WED_FROM;
                    assert!(parents.into_iter().all(|p| soul.born - p.born >= least));
                    assert!(!soul.wed || soul.trade != Occupation::Child);
                }
            }
        }
    }
}
