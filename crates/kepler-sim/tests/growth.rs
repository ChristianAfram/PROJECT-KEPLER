//! For gate C8: what is drawn of a settlement is what its books say.

use kepler_sim::continent::Continent;
use kepler_sim::growth::{Era, Growth, NEVER, radians};
use kepler_sim::planet::sphere::{compass, dot};
use kepler_sim::planet::ways::Grade;
use kepler_sim::planet::{Planet, SiteId};
use kepler_sim::settlements::{Life, Order};

#[test]
fn growth_c8_says_of_a_real_settlement_what_its_books_say() {
    let mut land = Continent::new(Planet::new(1)).expect("room for four villages");
    land.advance_years(300, 2);
    let (mut arms, mut most) = (0, (0, 0));
    for village in land.villages() {
        let growth = Growth::of(&land, village.id).expect("it is there");
        assert_eq!(Growth::of(&land, village.id).as_ref(), Some(&growth));
        assert_eq!(growth.year, 300);
        assert_eq!(growth.heads(), village.life.residents() as u64);
        let [quarter] = &growth.quarters[..] else {
            panic!("{}: more than the founders' village", village.id);
        };
        assert_eq!(quarter.left == NEVER, village.over.is_none());
        assert_eq!((quarter.first, quarter.era), (Era::Wood, Era::Wood));
        assert!(u32::from(quarter.houses) <= quarter.room());
        let Life::Coarse(far) = &village.life else {
            panic!("nobody looks");
        };
        let homes = far.counts.homes.iter().filter(|h| !h.souls.is_empty());
        assert_eq!(usize::from(quarter.lived_in), homes.count());

        let here = land.planet().site(village.site).expect("on the planet");
        let mut before = 0;
        for arm in &growth.arms {
            assert!(arm.since >= quarter.founded.max(before), "{arm:?}");
            assert!(arm.grade > Grade::Faint && arm.days > 0, "{arm:?}");
            before = arm.since;
            // It is really gone, and leaves for the half of the land it leads to.
            let pair = |(a, b): (u32, u32)| {
                let other = if a == here.id.0 { b } else { a };
                (a == here.id.0 || b == here.id.0) && other == arm.to
            };
            let routes = &land.ways().history().routes;
            let (_, route) = routes
                .iter()
                .find(|(p, _)| pair((p.0.0, p.1.0)))
                .expect("somebody goes there");
            if route.cells.len() == 2 {
                let there = land.planet().site(SiteId(arm.to));
                let to = land.planet().sphere.centre(there.expect("a site").cell);
                let (east, north) = compass(here.place);
                let angle = f64::from(radians(arm.bearing));
                let along = dot(to, east) * angle.cos() + dot(to, north) * angle.sin();
                assert!(along > 0.0, "{arm:?}");
            }
        }
        arms += growth.arms.len();
        most = most.max((growth.heads(), village.id.0));
    }
    println!(
        "{} settlements, {arms} ways out, the largest has {} people",
        land.villages().len(),
        most.0
    );
    assert!(arms > 0);

    // From close up the same people live there, and the empty houses are known.
    let largest = land.villages()[most.1 as usize].id;
    let far = Growth::of(&land, largest).expect("it is there");
    assert!(land.apply(Order::Look(largest)));
    let near = Growth::of(&land, largest).expect("it is there");
    assert_eq!((near.heads(), &near.arms), (far.heads(), &far.arms));
    let [near, far] = [near.quarters[0], far.quarters[0]];
    assert_eq!(near.lived_in, far.lived_in);
    assert_eq!(near.houses, near.lived_in + near.empty + near.fallen());
    assert!(near.houses >= far.houses);
}
