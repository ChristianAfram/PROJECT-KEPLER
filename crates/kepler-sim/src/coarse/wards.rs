//! What is asked of "anybody" is asked of a ward, not of a town.
//!
//! In a village one hungry home keeps strangers away, one death by hunger is the lesson
//! of the year and one burnt house comes before every other work. Of a hundred villages
//! in one place some home is always hungry and some house has always burnt, so there the
//! same rules would never let go. They hold for as large a part of the place as has such
//! a home within its ward. Up to one ward that is all or nothing, and no lot is drawn.
//!
//! `approximate`: which home lies in which ward is not known, only how many wards have
//! such a home if they lie anywhere.

use super::{Counts, numbers::fire as f};

/// As many homes as a village has plots.
const WARD: i64 = 120;

/// Whom something befell. Every lesson has to say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Of {
    /// The store, the weather, the price: what all have in common.
    All,
    /// So many homes, each for itself.
    Homes(i64),
}

/// Share of the wards that have at least one of `some` homes, of `all` that there are.
pub(super) fn touched(some: i64, all: i64) -> f64 {
    if some <= 0 {
        return 0.0;
    }
    if all <= WARD {
        return 1.0;
    }
    let elsewhere = 1.0 - WARD as f64 / all as f64;
    1.0 - elsewhere.powi(some.min(i64::from(i32::MAX)) as i32)
}

impl Counts {
    /// Share of the place that has one of so many homes in its ward.
    pub(super) fn share_near(&self, some: i64) -> f64 {
        if some <= 0 {
            return 0.0;
        }
        touched(some, self.houses())
    }

    /// Whether a ward drawn by lot has one of them. The same answer all day.
    pub(super) fn in_ward(&self, what: &str, of: Of) -> bool {
        let Of::Homes(some) = of else {
            return true;
        };
        let share = self.share_near(some);
        share >= 1.0 || share > 0.0 && self.dice(&format!("ward {what}")).chance(share)
    }

    /// Whether houses have to be rebuilt before anything else.
    pub(super) fn rebuilds(&self) -> bool {
        let burnt = self.works.burnt.iter();
        let houses = |left: i64| (left + f::REBUILD_MINUTES - 1) / f::REBUILD_MINUTES;
        let houses = burnt.map(|b| houses(b.left)).sum();
        self.in_ward("burnt", Of::Homes(houses))
    }

    /// How many homes fare like this, by what they stand for.
    pub(super) fn homes_that(&self, fare: impl Fn(&super::Home) -> bool) -> i64 {
        let such = self.homes.iter().filter(|h| fare(h));
        such.map(|h| h.weight).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Homeland, Sim};

    fn town(villages: i64) -> Counts {
        Counts::of(Sim::found(Homeland::Valley, 1).world()).as_large_as(villages)
    }

    #[test]
    fn up_to_a_ward_it_is_all_or_nothing() {
        for all in [1, 40, WARD] {
            assert_eq!([0, 1, all].map(|some| touched(some, all)), [0.0, 1.0, 1.0]);
        }
    }

    #[test]
    fn a_larger_place_is_touched_in_part() {
        // One home of ten wards, a home for each ward, and everybody.
        let all = 10 * WARD;
        assert!((touched(1, all) - 0.1).abs() < 1e-9);
        assert!((touched(10, all) - 0.651).abs() < 1e-3);
        assert!(touched(all, all) > 0.999_999);
        // The same share of a larger place touches as much of it.
        assert!((touched(1_000, 100 * all) - touched(10, all)).abs() < 0.05);
    }

    /// Any world that is simulated in full has the plots of one ward, so the rules of
    /// `systems` may ask for anybody.
    #[test]
    fn a_village_is_one_ward() {
        for land in Homeland::ALL {
            let sim = Sim::found(land, 1);
            assert!(i64::from(sim.world().land.home_plots) <= WARD, "{land}");
        }
    }

    #[test]
    fn a_lesson_of_a_few_homes_is_heard_by_their_share() {
        let mut town = town(32);
        let share = town.share_near(3);
        assert!((0.05..0.6).contains(&share), "{share}");
        let mut heard = 0;
        for day in 0..4_000 {
            town.tick = day * crate::clock::DAY;
            heard += i32::from(town.in_ward("a lesson", Of::Homes(3)));
            assert!(town.in_ward("a drought", Of::All));
            assert!(!town.in_ward("a feast", Of::Homes(0)));
        }
        let heard = f64::from(heard) / 4_000.0;
        assert!((heard - share).abs() < 0.04, "{heard} for {share}");
    }

    /// A lump of many homes counts for all it stands for.
    #[test]
    fn who_lacks_is_counted_by_homes_and_not_by_lumps() {
        let mut lumps = town(32);
        lumps.homes[0].short = true;
        let single = lumps.clone().one_by_one();
        assert_eq!(lumps.homes_that(|h| h.short), 32);
        assert_eq!(single.homes_that(|h| h.short), 32);
        assert_eq!(lumps.share_near(32), single.share_near(32));
    }
}
