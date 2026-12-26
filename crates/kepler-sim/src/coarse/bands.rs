//! What is lost if a village knows its homes only by thirds (`docs/GATES.md`, C1).
//!
//! An experiment, not a model: at the end of each month the poorest third of the homes
//! share what they have and what they suffer, and so do the middling and the rich. The
//! days between are lived by homes, as ever. Only `kepler-cli bench` asks for it.

use super::{Counts, Home};

/// How a band shares its food and silver among its homes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shared {
    /// To every home the same.
    ByHome,
    /// By what those who live there need.
    ByNeed,
}

/// Hand out `all` by weight. Everybody gets the whole part, the first what is left.
fn share(all: i64, weights: &[i64], mut give: impl FnMut(usize, i64)) {
    let sum = i128::from(weights.iter().sum::<i64>().max(1));
    let part = |w: i64| (i128::from(all) * i128::from(w) / sum) as i64;
    let mut left = all - weights.iter().map(|w| part(*w)).sum::<i64>();
    for (n, weight) in weights.iter().enumerate() {
        let one_more = i64::from(left > 0);
        left -= one_more;
        give(n, part(*weight) + one_more);
    }
}

/// Whether at least half of them are.
fn most(are: impl Iterator<Item = bool>) -> bool {
    let (mut yes, mut all) = (0, 0);
    for is in are {
        (yes, all) = (yes + usize::from(is), all + 1);
    }
    2 * yes >= all && all > 0
}

impl Counts {
    /// The same settlement with its homes evened out in so many bands every month.
    pub fn with_bands(mut self, bands: usize, shared: Shared) -> Self {
        self.bands = Some((bands, shared));
        self
    }

    pub(super) fn even_out(&mut self, bands: usize, shared: Shared) {
        // By the days that what they have, and could buy, would last them.
        let price = self.market.price.max(1);
        let days = |h: &Home| (h.pantry + h.purse * 1000 / price) * 1000 / h.need.max(1);
        let mut order: Vec<usize> = (0..self.homes.len()).collect();
        order.sort_by_key(|n| (days(&self.homes[*n]), *n));
        for band in 0..bands {
            let at = |b: usize| b * order.len() / bands;
            self.even_band(&order[at(band)..at(band + 1)], shared);
        }
        self.recount(true);
    }

    fn even_band(&mut self, band: &[usize], shared: Shared) {
        let homes = &mut self.homes;
        let same = vec![1; band.len()];
        let weights: Vec<i64> = match shared {
            Shared::ByHome => same.clone(),
            Shared::ByNeed => band.iter().map(|n| homes[*n].need).collect(),
        };
        let sum = |homes: &[Home], of: fn(&Home) -> i64| band.iter().map(|n| of(&homes[*n])).sum();
        share(sum(homes, |h| h.pantry), &weights, |n, g| {
            homes[band[n]].pantry = g
        });
        share(sum(homes, |h| h.purse), &weights, |n, p| {
            homes[band[n]].purse = p
        });
        let days = sum(homes, |h| i64::from(h.short_days));
        share(days, &same, |n, d| homes[band[n]].short_days = d as i32);
        let days = sum(homes, |h| i64::from(h.idle_days));
        share(days, &same, |n, d| homes[band[n]].idle_days = d as i32);
        let short = most(band.iter().map(|n| homes[*n].short));
        let workless = most(band.iter().map(|n| homes[*n].workless));

        let souls: Vec<(usize, usize)> = band
            .iter()
            .flat_map(|n| (0..homes[*n].souls.len()).map(move |s| (*n, s)))
            .collect();
        let same = vec![1; souls.len()];
        let all = |of: fn(&super::Soul) -> i16| {
            let each = souls
                .iter()
                .map(|(n, s)| i64::from(of(&homes[*n].souls[*s])));
            each.sum::<i64>()
        };
        let (hunger, health) = (all(|s| s.hunger), all(|s| s.health));
        let hungry = most(souls.iter().map(|(n, s)| homes[*n].souls[*s].hungry));
        let weak = most(souls.iter().map(|(n, s)| homes[*n].souls[*s].weak));
        let mut evened = vec![[0; 2]; souls.len()];
        share(hunger, &same, |n, h| evened[n][0] = h as i16);
        share(health, &same, |n, h| evened[n][1] = h as i16);
        for ((home, soul), [hunger, health]) in souls.into_iter().zip(evened) {
            let soul = &mut homes[home].souls[soul];
            (soul.hunger, soul.health) = (hunger, health);
            (soul.hungry, soul.weak) = (hungry, weak);
        }
        for n in band {
            let home = &mut homes[*n];
            (home.short, home.workless) = (short, workless);
            home.settled = false;
        }
    }
}
