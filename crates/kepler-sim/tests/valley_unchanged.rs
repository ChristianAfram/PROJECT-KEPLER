//! Gate L4: the homelands changed nothing about the valley. The digests below
//! were recorded from commit 1412e2e, before a world had a homeland. They cover
//! what a world of that time held, so the state may gain fields without them.
//!
//! Customs that people change make another history, as they should. These worlds
//! are therefore founded with customs fixed, which are the ways of that time.

use kepler_sim::ledger::{Account, Book, Food, Money, Water};
use kepler_sim::valley::Valley;
use kepler_sim::{Command, Homeland, Sim, Tradition, World};

const YEARS: i64 = 50;

/// Accounts of the time, by name: books may have gained some since.
const FOOD: [Food; 10] = [
    Food::Founding,
    Food::Harvest,
    Food::Gift,
    Food::CarriedIn,
    Food::Eaten,
    Food::Spoiled,
    Food::Sown,
    Food::Exported,
    Food::CarriedOut,
    Food::Granary,
];
const WATER: [Water; 9] = [
    Water::Founding,
    Water::Sky,
    Water::Summoned,
    Water::Evaporated,
    Water::Outflow,
    Water::Falling,
    Water::Soil,
    Water::Groundwater,
    Water::River,
];
const MONEY: [Money; 3] = [Money::Founding, Money::Hinterland, Money::Treasury];

fn balances<A: Account>(book: &Book<A>, accounts: &[A]) -> Vec<i64> {
    accounts.iter().map(|a| book.balance(*a)).collect()
}

fn digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex()[..16].to_string()
}

fn world_digest(w: &World) -> String {
    let purses: Vec<(i64, i64)> = w
        .households
        .iter()
        .map(|h| {
            let pantry = w.food.balance(Food::Pantry(h.id));
            (pantry, w.money.balance(Money::Purse(h.id)))
        })
        .collect();
    let homes: Vec<_> = w
        .households
        .iter()
        .map(|h| (h.id, &h.surname, &h.members, h.status, h.plot, h.income))
        .collect();
    let books = (
        balances(&w.food, &FOOD),
        balances(&w.water, &WATER),
        balances(&w.money, &MONEY),
        purses,
    );
    // The chain covers every event with its causes.
    let all = (
        w.events.len(),
        w.events.chain(),
        &w.people,
        homes,
        books,
        &w.months,
    );
    digest(&postcard::to_stdvec(&all).expect("serialises"))
}

fn map_digest(v: &Valley) -> String {
    let mut bytes = Vec::new();
    let mut put = |x: f32| bytes.extend_from_slice(&x.to_bits().to_le_bytes());
    v.heights.iter().for_each(|h| put(*h));
    v.cover.iter().for_each(|c| put(*c as u8 as f32));
    for points in [&v.river, &v.homes, &v.workshops, &v.forest_sites] {
        points.iter().flatten().for_each(|c| put(*c));
    }
    v.square.iter().for_each(|c| put(*c));
    for f in &v.fields {
        f.centre.iter().chain(&f.size).for_each(|c| put(*c));
        put(f.angle);
    }
    digest(&bytes)
}

fn lived(seed: u64, commands: &[(i64, Command)]) -> String {
    let mut sim = Sim::found_with(Homeland::Valley, seed, Tradition::Fixed);
    let mut year = 0;
    for (at, command) in commands {
        sim.advance_years(at - year);
        sim.apply(*command);
        year = *at;
    }
    sim.advance_years(YEARS - year);
    world_digest(sim.world())
}

#[test]
fn l4_the_valley_lives_as_it_did() {
    let commands = [
        (5, Command::Drought { years: 3 }),
        (7, Command::GiftGrain { tons: 20 }),
        (20, Command::Rain { mm: 90 }),
    ];
    let got: Vec<String> = std::thread::scope(|s| {
        let plain: Vec<_> = (1..=5)
            .map(|seed| s.spawn(move || lived(seed, &[])))
            .collect();
        let commanded = s.spawn(|| lived(7, &commands));
        let runs = plain.into_iter().chain([commanded]);
        runs.map(|h| h.join().expect("a run panicked")).collect()
    });
    let recorded = [
        "3079afd907495b38",
        "251851bc1199b5cc",
        "f4ca1e8a9dcec961",
        "148bf701dca3a715",
        "ca3c3ceade143565",
        "48c429814f19fde5",
    ];
    assert_eq!(got, recorded, "seeds 1..=5, then seed 7 with commands");
}

#[test]
fn l4_the_valley_looks_as_it_did() {
    let got: Vec<String> = [1, 2, 3, 7, 11]
        .map(|seed| map_digest(&Valley::generate(seed)))
        .to_vec();
    let recorded = [
        "5d180dcc60b022f0",
        "dc27617aa7968689",
        "4964a336f4bd277b",
        "198a5feaf7d90bab",
        "5435343c8c333cc7",
    ];
    assert_eq!(got, recorded, "maps of seeds 1, 2, 3, 7 and 11");
}
