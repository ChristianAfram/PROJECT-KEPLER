//! Workshops that open and close by what people near by spend, by the rule of goods
//! that is still on trial: the books of both sides, what is cited, and what is left of
//! it when somebody looks.

use std::sync::OnceLock;

use kepler_sim::coarse::log::Told;
use kepler_sim::continent::goods::Rank;
use kepler_sim::continent::{Continent, Far};
use kepler_sim::gods::WithGods;
use kepler_sim::ids::{EventId, SettlementId};
use kepler_sim::planet::Planet;
use kepler_sim::rules::Rules;
use kepler_sim::settlements::{Cited, Life, Order, Place};

const NOTHING: Vec<String> = Vec::new();

fn begin() -> Continent {
    let rules = Rules {
        moves: true,
        goods: true,
        ..Rules::default()
    };
    Continent::by(Planet::new(2), WithGods::Off, rules).expect("room for four villages")
}

/// A continent on which workshops have opened and closed for five centuries.
fn lively() -> &'static Continent {
    static LAND: OnceLock<Continent> = OnceLock::new();
    LAND.get_or_init(|| {
        let mut land = begin();
        land.advance_years(500, 2);
        land
    })
}

fn told(land: &Continent) -> Vec<(Far, Told)> {
    let mut all = Vec::new();
    for village in land.villages() {
        let Life::Coarse(far) = &village.life else {
            panic!("somebody looks at {}", village.id);
        };
        for (entry, n) in far.counts.log.entries().iter().zip(0..) {
            let at = Far {
                village: village.id,
                past: Place::Counts(EventId(n)),
            };
            all.push((at, entry.told));
        }
    }
    all
}

#[test]
fn silver_for_goods_is_on_both_books() {
    let land = lively();
    assert_eq!(land.audit(), NOTHING);
    let (mut sent, mut received) = (0, 0);
    for village in land.villages() {
        let Life::Coarse(far) = &village.life else {
            panic!("somebody looks at {}", village.id);
        };
        sent += far.counts.money.sent;
        received += far.counts.money.received;
    }
    assert_eq!(sent, received);
    let sold = |t: &Told| matches!(t, Told::GoodsSold { .. });
    assert!(told(land).iter().any(|(_, t)| sold(t)));
}

#[test]
fn what_opened_and_closed_a_workshop_is_cited() {
    let land = lively();
    let cited = |of: Far, other: Option<Cited>| {
        let Some(other) = other else { return };
        let far = land.find(other).expect("found again");
        assert_eq!(land.causes(of)[0], far);
    };
    let (mut opened, mut closed, mut rivals) = (0, 0, 0);
    for (at, event) in told(land) {
        match event {
            Told::ShopOpened {
                buyers, called_by, ..
            } => {
                opened += 1;
                assert!(buyers > 0);
                cited(at, called_by);
                assert!(!land.causes(at).is_empty());
            }
            Told::ShopClosed { good, lost } => {
                closed += 1;
                rivals += u32::from(lost.is_some());
                cited(at, lost);
                // Its own opening, of the same trade, is among the causes.
                let own = land
                    .causes(at)
                    .into_iter()
                    .filter(|c| c.village == at.village);
                let mut own = own.filter_map(|c| land.tell(c));
                assert!(own.any(|(_, w)| w.contains(good.maker()) && w.contains("opened")));
            }
            Told::GoodsSold { called_by, .. } => cited(at, Some(called_by)),
            Told::GoodsBought { made_by, .. } => {
                cited(at, Some(made_by));
                let maker = land.find(made_by).and_then(|f| land.tell(f));
                assert!(maker.expect("told").1.contains("opened"));
            }
            _ => {}
        }
    }
    let goods = land.goods();
    assert_eq!(opened, goods.ever.iter().map(|e| e[0]).sum::<u32>());
    // Those of a village that was given up are gone without a word of their own.
    assert!(closed <= goods.ever.iter().map(|e| e[1]).sum::<u32>());
    let open = goods.ever.iter().map(|e| e[0] - e[1]).sum::<u32>();
    assert_eq!(open as usize, goods.shops.len());
    assert!(closed > 20 && rivals > 0, "{closed}, {rivals}");
    let town = goods.shops.iter().filter(|s| s.good.rank() == Rank::Town);
    assert!(town.clone().all(|s| !s.for_whom.is_empty()));
}

#[test]
fn the_books_stay_right_where_somebody_looks() {
    let mut land = lively().clone();
    let shops = land.goods().shops.iter();
    let most = shops.max_by_key(|s| s.best.values().sum::<i64>());
    let id: SettlementId = most.expect("a workshop").home;
    let heads = |land: &Continent| land.villages()[id.index()].life.residents();
    let before = heads(&land);
    assert!(land.apply(Order::Look(id)));
    assert_eq!(heads(&land), before);
    assert_eq!(land.audit(), NOTHING);
    land.advance_months(14, 2);
    assert_eq!(land.audit(), NOTHING);
    assert!(land.apply(Order::LookAway(id)));
    land.advance_years(10, 2);
    assert_eq!(land.audit(), NOTHING);
}

#[test]
fn goods_are_the_same_on_one_thread_and_on_four() {
    let (mut one, mut four) = (begin(), begin());
    one.advance_years(120, 1);
    four.advance_years(120, 4);
    assert_eq!(one.hash(), four.hash());
    assert!(!one.goods().shops.is_empty());
}
