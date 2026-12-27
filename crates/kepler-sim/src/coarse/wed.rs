//! Marriages between villages.
//!
//! In a village of fifty most of the young have grown up with nobody to marry. Once a
//! year those who found nobody at home look round the villages near by, and one of the
//! two moves to the other, with a share of what the home has. Without this small
//! villages die out one after the other.
//!
//! `approximate`: only the unmarried without children go, on the day they agree.

use serde::{Deserialize, Serialize};

use super::belief::Creed;
use super::found::{Founder, Party};
use super::kin::{Forebears, are_kin};
use super::log::Told;
use super::look::Unwatched;
use super::numbers::{demography as d, migration as m};
use super::{Counts, Home, Soul, UNSEEN};
use crate::homeland::Homeland;
use crate::ids::Who;
use crate::people::Sex;

/// Somebody who came from another village and is known by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Incomer {
    pub who: Who,
    pub given: String,
    pub surname: String,
}

/// Somebody who found nobody to marry at home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Seeker {
    /// In the village where they live.
    pub number: u32,
    pub born: i32,
    /// Whether two could live here.
    pub has_room: bool,
    pub kin: Forebears,
}

impl Seeker {
    pub fn suits(&self, other: &Self) -> bool {
        (self.born - other.born).abs() <= 12 * d::MARRIAGE_AGE_GAP
            && (self.has_room || other.has_room)
            && !are_kin(&self.kin, &other.kin)
    }
}

impl Counts {
    /// Women and men, the eldest first, who are left when all who suit each other here
    /// are taken as promised.
    pub(crate) fn seekers(&self, who: &dyn Fn(&Self, u32) -> Who) -> [Vec<Seeker>; 2] {
        let now = self.months();
        let plots = self.free_plots() > 0;
        let mut single: [Vec<(Seeker, usize)>; 2] = [Vec::new(), Vec::new()];
        for (h, home) in self.homes.iter().enumerate() {
            let roof = home.souls.len() < self.customs.roof();
            for (n, soul) in home.souls.iter().enumerate() {
                let fit = !soul.wed && !soul.weak && !soul.hungry;
                let age = soul.age(now);
                if fit
                    && (d::MARRYING_AGES.0..=m::LONE_LEAVER_MAX_AGE).contains(&age)
                    && home.movers(n).len() == 1
                    && home.may_travel(&[n], now)
                {
                    let seeker = Seeker {
                        number: soul.id,
                        born: soul.born,
                        has_room: plots || roof,
                        kin: self.forebears_known_as(soul, who),
                    };
                    single[usize::from(soul.sex == Sex::Male)].push((seeker, h));
                }
            }
        }
        for all in &mut single {
            all.sort_unstable_by_key(|(s, _)| (s.born, s.number));
        }
        let [mut women, men] = single;
        let left_over = |(man, home): &(Seeker, usize)| {
            let at = women.iter().position(|(w, h)| h != home && w.suits(man));
            at.map(|at| women.remove(at)).is_none()
        };
        let men: Vec<_> = men.into_iter().filter(left_over).collect();
        [women, men].map(|all| all.into_iter().map(|(seeker, _)| seeker).collect())
    }

    /// Where somebody lives and at which place among those of the home.
    fn find(&self, number: u32) -> Option<(usize, usize)> {
        self.homes.iter().enumerate().find_map(|(h, home)| {
            let at = home.souls.iter().position(|s| s.id == number)?;
            Some((h, at))
        })
    }

    /// Told once for all who went and came in this year.
    pub(crate) fn tell_weddings(&mut self, went: u16, came: u16) {
        let life = [self.origin];
        if went > 0 {
            self.tell(Told::WedAway { heads: went }, &life);
        }
        if came > 0 {
            let first = self.numbered - u32::from(came);
            self.tell(Told::WedHere { heads: came, first }, &life);
        }
        if came > 0 || self.rules.moves && !self.incomers.is_empty() {
            // Who is dead is still known as the parent they were.
            let known = self.on_record();
            self.incomers.retain(|n, _| known.contains(n));
        }
        if went + came > 0 {
            self.forget_empty_homes();
            self.recount(true);
        }
    }

    /// Somebody from another village marries `number` and lives here from now on.
    pub(crate) fn wed_here(&mut self, party: Party, creed: Option<&Creed>, number: u32) {
        let Some(at) = self.find(number) else {
            return;
        };
        self.food.received += party.food;
        self.money.received += party.money;
        let mut guest = Home {
            pantry: party.food,
            purse: party.money,
            ..Home::default()
        };
        for (person, elders) in party.people.into_iter().zip(party.elders) {
            let id = self.number();
            guest.souls.push(person.soul(id, self.homeland));
            self.kin.miss(id, elders);
            self.census.received += 1;
            self.moves.come(1, true);
            let Founder {
                who,
                given,
                surname,
                ..
            } = person;
            self.incomers.insert(
                id,
                Incomer {
                    who,
                    given,
                    surname,
                },
            );
        }
        let heads = guest.souls.len();
        let roof = self.homes[at.0].souls.len() < self.customs.roof() || self.free_plots() == 0;
        self.homes.push(guest);
        let other = (self.homes.len() - 1, 0);
        self.marry(at, other, roof.then_some(at.0));
        self.year.wed += 1;
        if let Some(creed) = creed {
            self.listen_to(creed, heads);
        }
    }
}

impl Unwatched {
    /// `number` goes to a village in a land of this kind, to marry there.
    pub(crate) fn wed_away(
        &mut self,
        number: u32,
        land: Homeland,
        who: &dyn Fn(&Counts, u32) -> Who,
    ) -> Option<(Party, Option<Creed>)> {
        let (h, n) = self.counts.find(number)?;
        let names = self.names_of(&[&self.counts.homes[h].souls[n]]);
        let counts = &mut self.counts;
        let gone = counts.homes[h].split(&[n]);
        for soul in gone.souls.iter().filter(|s| s.id < UNSEEN) {
            counts.fates.moved.push((soul.id, counts.tick, land));
        }
        let people: Vec<Founder> = gone
            .souls
            .iter()
            .map(|soul: &Soul| Founder::of(soul, &names, &|n| who(counts, n)))
            .collect();
        counts.census.sent += people.len() as i64;
        counts.moves.gone(people.len() as i64);
        counts.food.sent += gone.pantry;
        counts.money.sent += gone.purse;
        let elders = gone.souls.iter().map(|s| counts.elders(s, who)).collect();
        let party = Party {
            people,
            elders,
            food: gone.pantry,
            money: gone.purse,
        };
        Some((party, counts.creed()))
    }
}
