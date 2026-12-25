//! Caravans: traders from beyond the map who sell grain to a village that needs
//! it, where the homeland has them. Part of the food economy, which calls
//! [`visit`] daily and counts on [`expected`] when it plans.
//!
//! One comes on the first day of each month in which the way is open. The
//! treasury buys what the store lacks to last until the next haul, as far as the
//! load and a share of the treasury go: `Hinterland`'s grain enters as `Bought`,
//! the money goes `Treasury -> Hinterland`. `CaravanCame` cites the open low or
//! empty store or, if that is well, the haul that did not suffice alone, and a
//! custom of keeping more than the founders did. That the
//! traders always have a load to sell at one price is `approximate`.

use crate::clock::{DAY, Date, MONTH};
use crate::commands::Recent;
use crate::customs::CustomKind;
use crate::events::EventKind;
use crate::homeland::Caravans;
use crate::ledger::{Food, Money};
use crate::systems::economy::{SPARE_DAYS, main_haul};
use crate::systems::works::makers;
use crate::works::WorkKind;
use crate::world::{StoreBand, World};

/// Grams the treasury can and may pay for at one visit.
fn affordable(world: &World, caravans: &Caravans) -> i64 {
    let purse = world.money.balance(Money::Treasury) * caravans.purse_percent / 100;
    (purse * 1000 / caravans.price).min(caravans.load_g)
}

/// Buy what is lacking, `lacking` being grams.
pub(super) fn visit(world: &mut World, lacking: i64, to_the_hall: bool) {
    let Some(caravans) = &world.homeland.profile().caravans else {
        return;
    };
    let date = Date::at(world.tick);
    if date.day != 1 || !(caravans.months.0..=caravans.months.1).contains(&date.month) {
        return;
    }
    let wanted = affordable(world, caravans).min(lacking);
    if wanted <= 0 {
        return;
    }
    let grams = world.food.transfer(Food::Bought, Food::Granary, wanted);
    let pence = world.money.transfer(
        Money::Treasury,
        Money::Hinterland,
        grams * caravans.price / 1000,
    );
    let cause = match world.economy.store_band {
        StoreBand::Ample => main_haul(world),
        _ => world.economy.store_event,
    };
    let mut causes = vec![cause];
    if world.customs.spare_days() > SPARE_DAYS {
        // The founders would have bought less.
        causes.extend(world.customs.departure(CustomKind::Stores));
    }
    if to_the_hall {
        causes.extend(makers(world, &[WorkKind::Hall]));
    }
    let event = world.emit(EventKind::CaravanCame { grams, pence }, &causes);
    world.livings.hauls.push(Recent {
        tick: world.tick,
        amount: grams,
        event,
    });
}

/// What the visits of the next `days` can bring at what the treasury holds now.
pub(super) fn expected(world: &World, days: i64) -> i64 {
    let Some(caravans) = &world.homeland.profile().caravans else {
        return 0;
    };
    let month = world.tick / MONTH;
    let last = (world.tick + days * DAY) / MONTH;
    let open = |m: &i64| {
        let of_year = (m.rem_euclid(12) + 1) as u8;
        (caravans.months.0..=caravans.months.1).contains(&of_year)
    };
    let visits = (month + 1..=last).filter(open).count() as i64;
    visits * affordable(world, caravans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EventId;
    use crate::works::{Stage, WHOLE, Work};
    use crate::{Homeland, Sim};

    #[test]
    fn a_caravan_is_paid_for_what_it_leaves_and_no_more_than_the_purse_allows() {
        let mut world = Sim::found(Homeland::Desert, 3).world().clone();
        let caravans = world.homeland.profile().caravans.as_ref().unwrap();
        let treasury = world.money.balance(Money::Treasury);
        let store = world.food.balance(Food::Granary);
        visit(&mut world, i64::MAX, false);
        let grams = world.food.balance(Food::Granary) - store;
        let paid = treasury - world.money.balance(Money::Treasury);
        assert!(grams > 0 && grams <= caravans.load_g);
        assert_eq!(paid, grams * caravans.price / 1000);
        assert!(paid <= treasury * caravans.purse_percent / 100);

        let events = world.events.len();
        visit(&mut world, 0, false);
        assert_eq!(
            world.events.len(),
            events,
            "nothing lacking, nothing bought"
        );
    }

    #[test]
    fn the_caravan_that_a_hall_draws_names_it() {
        let mut world = Sim::found(Homeland::Desert, 3).world().clone();
        let finished = EventKind::WorkFinished {
            work: WorkKind::Hall,
            nth: 0,
            days: 1,
        };
        let hall = world.emit(finished, &[EventId(0)]);
        // What is told of it later is not what made it.
        let worn = EventKind::WorkWorn {
            work: WorkKind::Hall,
            nth: 0,
        };
        let worn = world.emit(worn, &[EventId(0)]);
        world.works.built.push(Work {
            kind: WorkKind::Hall,
            nth: 0,
            stage: Stage::Standing,
            since: 0,
            condition: WHOLE,
            done: 1,
            wanted: 1,
            champion: None,
            begun: hall,
            event: worn,
        });
        visit(&mut world, 1_000, false);
        visit(&mut world, 1_000, true);
        let mut came = world.events.iter().rev();
        let second = came.next().expect("it came");
        let first = came.next().expect("it came");
        assert_eq!(second.causes.last(), Some(&hall));
        assert_eq!(second.causes.len(), first.causes.len() + 1);
    }

    #[test]
    fn no_caravan_comes_to_the_valley_or_through_the_snow() {
        for homeland in [Homeland::Valley, Homeland::Snow] {
            let mut world = Sim::found(homeland, 3).world().clone();
            let store = world.food.balance(Food::Granary);
            visit(&mut world, i64::MAX, false);
            assert_eq!(world.food.balance(Food::Granary), store, "{homeland}");
        }
    }
}
