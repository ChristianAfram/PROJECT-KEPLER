//! Law 3, conservation, enforced by types.
//!
//! Food, water and money exist only as balances in a double-entry [`Book`].
//! Balances are private: the single way to change one is [`Book::transfer`],
//! which takes from one named account exactly what it gives to another. A
//! `Source` names a mechanism that creates (a harvest), a `Sink` one that
//! destroys (being eaten). The sum over all accounts is therefore always zero.

use serde::{Deserialize, Serialize};

use crate::ids::HouseholdId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Goods enter the valley here. Balance is minus everything ever created.
    Source,
    /// Goods leave the valley here. Balance is everything ever destroyed.
    Sink,
    /// Goods that exist now. Never negative.
    Stock,
    /// An outside party that both gives and takes.
    External,
}

pub enum Slot {
    Fixed(usize),
    Household(HouseholdId),
}

pub trait Account: Copy + std::fmt::Debug + 'static {
    /// Every account that is not kept per household, in slot order.
    const FIXED: &'static [Self];
    /// How many at the end of them a book gets only when they are first used, so that
    /// the books of worlds that have no use for them are what they always were.
    const LATER: usize;
    fn slot(self) -> Slot;
    fn role(self) -> Role;
}

macro_rules! accounts {
    ($(#[$doc:meta])* $name:ident {
        $($(#[$vdoc:meta])* $variant:ident: $role:ident),+ $(,)?
    } $(per_household $hh:ident)? $(later $later:literal)?) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name {
            $($(#[$vdoc])* $variant,)+
            $(/// One stock per household.
            $hh(HouseholdId),)?
        }

        impl Account for $name {
            const FIXED: &'static [Self] = &[$(Self::$variant),+];
            const LATER: usize = 0 $(+ $later)?;

            fn slot(self) -> Slot {
                match self {
                    $(Self::$hh(h) => Slot::Household(h),)?
                    _ => Slot::Fixed(
                        Self::FIXED.iter().position(|a| *a == self).expect("listed account"),
                    ),
                }
            }

            fn role(self) -> Role {
                match self {
                    $(Self::$variant => Role::$role,)+
                    $(Self::$hh(_) => Role::Stock,)?
                }
            }
        }
    };
}

accounts! {
    /// Food accounts, in grams of grain equivalent.
    Food {
        /// Stock the founders arrived with.
        Founding: Source,
        Harvest: Source,
        /// Player command `gift-grain`.
        Gift: Source,
        /// Carried in by arriving households.
        CarriedIn: Source,
        Eaten: Sink,
        Spoiled: Sink,
        /// Used as seed.
        Sown: Sink,
        /// Sold to the hinterland.
        Exported: Sink,
        /// Taken along by departing households.
        CarriedOut: Sink,
        /// The village store.
        Granary: Stock,
        /// Game killed in the forest.
        Hunted: Source,
        /// Nuts, berries and honey from the forest.
        Gathered: Source,
        Fished: Source,
        /// Animals of the herds, once slaughtered.
        Slaughtered: Source,
        /// Picked from the palms.
        Dates: Source,
        /// Grain that caravans from beyond the map sold to the village.
        Bought: Source,
        /// The road to other lands: what it was given, less what it brought.
        Road: External,
        /// Lost in a fire.
        Burnt: Sink,
        /// Given to a god: burned, poured out or left at a shrine.
        Offered: Sink,
        /// What goes to those who rule, less what came from those who are ruled. The
        /// other side is in the book of the other settlement.
        Dues: External,
    } per_household Pantry later 2
}

accounts! {
    /// Water accounts, in micrometres of depth over the whole catchment.
    /// Storage buckets are lumped, not spatial: `approximate` in STATUS.md.
    Water {
        Founding: Source,
        /// Natural rain.
        Sky: Source,
        /// Player command `rain`.
        Summoned: Source,
        Evaporated: Sink,
        /// Left the valley down the river.
        Outflow: Sink,
        /// Rain that has fallen but that hydrology has not yet routed.
        Falling: Stock,
        Soil: Stock,
        Groundwater: Stock,
        River: Stock,
        /// Melt and springs from mountains beyond the map.
        Mountains: Source,
        /// Snow that lies until the thaw.
        Snowpack: Stock,
    }
}

accounts! {
    /// Money accounts, in pence.
    Money {
        Founding: Source,
        /// The world beyond the valley, as a trading partner.
        Hinterland: External,
        /// The village treasury: takes in grain sales, pays out farm wages.
        Treasury: Stock,
        /// The road to other lands: what it was given, less what it brought.
        Road: External,
        /// Player command `gift-money`.
        Gift: Source,
        /// As [`Food::Dues`].
        Dues: External,
        /// Dug out of the ground.
        Ore: Source,
        /// Coins and spoons are worn away and lost.
        Worn: Sink,
    } per_household Purse later 3
}

accounts! {
    /// What people's belief is worth to one god in one land.
    Favour {
        /// What the god came with.
        Founding: Source,
        Prayer: Source,
        Thanks: Source,
        Offering: Source,
        /// What powers cost, see [`crate::gods::price`].
        Powers: Sink,
        /// To be spent.
        Held: Stock,
        /// The other villages that a god knows: what they lent, less what they were lent.
        Elsewhere: External,
    } later 1
}

accounts! {
    /// Food on the road between lands, grams.
    RoadFood {
        /// All lands together, as the other side of their `Food::Road`.
        Lands: External,
        /// On the backs of animals and people, now.
        Carried: Stock,
        /// By travellers.
        Eaten: Sink,
    }
}

accounts! {
    /// Money on the road between lands, pence.
    RoadMoney {
        /// All lands together, as the other side of their `Money::Road`.
        Lands: External,
        Carried: Stock,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Book<A> {
    fixed: Vec<i64>,
    households: Vec<i64>,
    #[serde(skip)]
    _account: std::marker::PhantomData<A>,
}

impl<A: Account> Default for Book<A> {
    fn default() -> Self {
        Self {
            fixed: vec![0; A::FIXED.len() - A::LATER],
            households: Vec::new(),
            _account: std::marker::PhantomData,
        }
    }
}

impl<A: Account> Book<A> {
    pub fn balance(&self, account: A) -> i64 {
        match account.slot() {
            Slot::Fixed(i) => self.fixed.get(i).copied().unwrap_or(0),
            Slot::Household(h) => self.households.get(h.index()).copied().unwrap_or(0),
        }
    }

    /// Everything a source ever created, or a sink ever destroyed.
    pub fn volume(&self, account: A) -> i64 {
        self.balance(account).abs()
    }

    /// Move up to `amount` and return what actually moved. A stock can never be
    /// overdrawn: if it holds less than `amount`, all of it moves.
    pub(crate) fn transfer(&mut self, from: A, to: A, amount: i64) -> i64 {
        assert!(amount >= 0, "negative transfer {from:?} -> {to:?}");
        assert!(from.role() != Role::Sink, "{from:?} is a sink");
        assert!(to.role() != Role::Source, "{to:?} is a source");
        let moved = match from.role() {
            Role::Stock => amount.min(self.balance(from)),
            _ => amount,
        };
        *self.cell(from) -= moved;
        *self.cell(to) += moved;
        moved
    }

    /// Give a book from an older save the accounts added since, all of them new
    /// and empty. Accounts are only ever added at the end.
    pub(crate) fn add_new_accounts(&mut self) {
        let every = A::FIXED.len() - A::LATER;
        if self.fixed.len() < every {
            self.fixed.resize(every, 0);
        }
    }

    /// For loading: every account is there, and no stock is below
    /// nothing. `transfer` keeps it so.
    pub(crate) fn is_possible(&self) -> bool {
        (A::FIXED.len() - A::LATER..=A::FIXED.len()).contains(&self.fixed.len())
            && self.households.iter().all(|held| *held >= 0)
            && A::FIXED
                .iter()
                .all(|a| a.role() != Role::Stock || self.balance(*a) >= 0)
    }

    /// What `transfer` refuses, for tests.
    #[cfg(test)]
    pub(crate) fn overdraw(&mut self, from: A, to: A) {
        let all = self.balance(from) + 1;
        *self.cell(from) -= all;
        *self.cell(to) += all;
    }

    fn cell(&mut self, account: A) -> &mut i64 {
        match account.slot() {
            Slot::Fixed(i) => {
                if self.fixed.len() <= i {
                    self.fixed.resize(i + 1, 0);
                }
                &mut self.fixed[i]
            }
            Slot::Household(h) => {
                if self.households.len() <= h.index() {
                    self.households.resize(h.index() + 1, 0);
                }
                &mut self.households[h.index()]
            }
        }
    }

    /// Goods that exist right now, all stocks together.
    pub fn in_stock(&self) -> i64 {
        self.sum(Role::Stock) + self.households.iter().sum::<i64>()
    }

    /// Everything ever created minus everything ever destroyed.
    pub fn net_created(&self) -> i64 {
        -(self.sum(Role::Source) + self.sum(Role::Sink) + self.sum(Role::External))
    }

    /// Zero, always. Anything else is a leak.
    pub fn error(&self) -> i64 {
        self.in_stock() - self.net_created()
    }

    fn sum(&self, role: Role) -> i64 {
        A::FIXED
            .iter()
            .filter(|a| a.role() == role)
            .map(|a| self.balance(*a))
            .sum()
    }
}

/// Head count, kept separately from the person list so the two can be checked
/// against each other.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Census {
    pub(crate) founders: i64,
    pub(crate) hinterland_founders: i64,
    pub(crate) births: i64,
    pub(crate) deaths: i64,
    /// Nameless people beyond the valley.
    pub(crate) hinterland_pool: i64,
}

impl Census {
    pub fn births(&self) -> i64 {
        self.births
    }
    pub fn deaths(&self) -> i64 {
        self.deaths
    }
    pub fn hinterland_pool(&self) -> i64 {
        self.hinterland_pool
    }
    /// How many people there must be, valley and hinterland together.
    pub fn expected_total(&self) -> i64 {
        self.founders + self.hinterland_founders + self.births - self.deaths
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfers_balance_and_never_overdraw() {
        let mut book = Book::<Food>::default();
        let pantry = Food::Pantry(HouseholdId(3));
        book.transfer(Food::Harvest, Food::Granary, 100);
        assert_eq!(book.transfer(Food::Granary, pantry, 70), 70);
        assert_eq!(book.transfer(Food::Granary, pantry, 70), 30);
        assert_eq!(book.transfer(pantry, Food::Eaten, 40), 40);
        assert_eq!(book.in_stock(), 60);
        assert_eq!(book.volume(Food::Harvest), 100);
        assert_eq!(book.error(), 0);
    }

    #[test]
    fn a_later_account_is_there_once_it_is_used() {
        let mut book = Book::<Food>::default();
        let before = book.clone();
        assert_eq!(book.balance(Food::Offered), 0);
        assert_eq!(book, before);
        book.transfer(Food::Harvest, Food::Offered, 7);
        assert_eq!((book.balance(Food::Offered), book.error()), (7, 0));
        assert!(before.is_possible() && book.is_possible());
    }

    #[test]
    #[should_panic(expected = "is a sink")]
    fn nothing_comes_back_from_a_sink() {
        Book::<Food>::default().transfer(Food::Eaten, Food::Granary, 1);
    }
}
