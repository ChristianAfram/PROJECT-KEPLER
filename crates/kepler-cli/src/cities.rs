//! `cities`: how large the villages of a planet grow, what a hand earns in small ones
//! and in large ones, who makes what for whom, and who moved why.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use kepler_sim::WithGods;
use kepler_sim::clock::{Tick, YEAR};
use kepler_sim::coarse::Counts;
use kepler_sim::coarse::log::Told;
use kepler_sim::continent::bonds::{STATE, What};
use kepler_sim::continent::goods::Rank;
use kepler_sim::continent::{Continent, Far};
use kepler_sim::events::LeaveReason;
use kepler_sim::ids::SettlementId;
use kepler_sim::people::Occupation;
use kepler_sim::planet::sites::Reason;
use kepler_sim::planet::ways::Grade;
use kepler_sim::planet::{CellId, Planet};
use kepler_sim::rules::Rules;
use kepler_sim::settlements::{Life, Settlement};

/// Water beside a place of which W5 says that it is well placed, cubic metres a second.
const GREAT_RIVER: f64 = 500.0;
/// Years over which food and people are summed up.
const LATELY: u32 = 10;
/// Lines that tell why the largest place grew.
const WHY_LINES: usize = 16;

fn counts(village: &Settlement) -> Option<&Counts> {
    match &village.life {
        Life::Coarse(far) => Some(&far.counts),
        Life::Full(_) => None,
    }
}

/// Grams won at home, from beyond, come by loads, and gone.
type Food = [i64; 4];

fn food(c: &Counts) -> Food {
    let f = &c.food;
    [f.harvested + f.won, f.bought, f.received, f.sent]
}

pub fn show(
    seed: u64,
    years: u32,
    every: u32,
    rules: Rules,
    threads: usize,
) -> Result<String, String> {
    let land = Continent::by(Planet::new(seed), WithGods::Off, rules);
    let mut land = land.ok_or("no continent has room for four villages")?;
    let mut text = String::new();
    let mut before: BTreeMap<SettlementId, Food> = BTreeMap::new();
    let mut was = Census::of(&land);
    for year in 1..=years {
        land.advance_years(1, threads);
        if year % every == (every - LATELY) % every {
            let of = |v: &Settlement| Some((v.id, food(counts(v)?)));
            before = land.living().filter_map(of).collect();
        }
        if year % every == 0 {
            table(&mut text, &land, (seed, year), &before);
            let now = Census::of(&land);
            now.tell(&mut text, &land, &was, every);
            was = now;
        }
    }
    let wrong = land.audit();
    let audit = if wrong.is_empty() {
        "clean".to_string()
    } else {
        wrong.join("; ")
    };
    let _ = writeln!(text, "audit: {audit}\nstate hash: {}", land.hash());
    Ok(text)
}

/// What became of all people since the beginning, and how many there are.
struct Census {
    heads: i64,
    born: i64,
    died: i64,
    starved: i64,
    lost: i64,
}

impl Census {
    fn of(land: &Continent) -> Self {
        let sum = |of: fn(&Counts) -> i64| land.villages().iter().filter_map(counts).map(of).sum();
        Self {
            heads: land.living().map(|v| v.life.residents()).sum(),
            born: sum(|c| c.census.born),
            died: sum(|c| c.census.died),
            starved: sum(|c| c.census.starved),
            lost: sum(|c| c.census.away_died + c.census.away_lost),
        }
    }

    /// Whether there are few villages because people are few, or because nobody goes.
    fn tell(&self, text: &mut String, land: &Continent, was: &Self, years: u32) {
        let lived = (self.heads + was.heads) as f64 / 2.0 * f64::from(years);
        let a_year = |now: i64, was: i64| 1000.0 * (now - was) as f64 / lived.max(1.0);
        let mut founded: BTreeMap<String, u32> = BTreeMap::new();
        let since = land.tick() - Tick::from(years) * YEAR;
        for entry in land.villages().iter().filter_map(counts) {
            let entries = entry.log.entries().iter().rev();
            for entry in entries.take_while(|e| e.tick() > since) {
                if let Told::Founders { why, .. } = entry.told {
                    *founded.entry(format!("{why:?}")).or_insert(0) += 1;
                }
            }
        }
        let wishes = land
            .living()
            .filter_map(counts)
            .map(|c| (c, c.who_would_go()));
        let (mut would, mut could) = (0, 0);
        for (c, wish) in wishes.filter_map(|(c, w)| Some((c, w?))) {
            would += 1;
            could += u32::from(c.can_provide(&wish, c.homeland));
        }
        let mut homes = [0; 4];
        let mut idle = 0.0;
        for c in land.living().filter_map(counts) {
            idle += c.idle_land();
            for home in &c.homes {
                let made =
                    |t: Occupation| matches!(t, Occupation::Crafter | Occupation::Woodcutter);
                let gathers = home.souls.iter().any(|s| s.trade.works() && !made(s.trade));
                let at = 2 * usize::from(gathers) + usize::from(home.workless);
                homes[at] += i32::from(home.souls.iter().any(|s| s.trade.works()));
            }
        }
        let percent = |of: [i32; 2]| 100 * of[1] / (of[0] + of[1]).max(1);
        let [crafts, gathers] = [[homes[0], homes[1]], [homes[2], homes[3]]];
        let _ = writeln!(
            text,
            "  people: of 1000 in a year {:.1} are born, {:.1} die, {:.1} of them of hunger, and {:.1} \
             leave for good; villages founded for {founded:?}; {would} would found one now and {could} \
             have the food; of {} homes that live by crafts alone {} % are without work, of {} \
             others {} %; {:.0} % of the land has no hands",
            a_year(self.born, was.born),
            a_year(self.died, was.died),
            a_year(self.starved, was.starved),
            a_year(self.lost, was.lost),
            crafts[0] + crafts[1],
            percent(crafts),
            gathers[0] + gathers[1],
            percent(gathers),
            100.0 * idle / land.living().count().max(1) as f64,
        );
    }
}

/// Sums over some villages, each of them counting alike.
#[derive(Default)]
struct Means {
    villages: f64,
    sums: [f64; 14],
}

impl Means {
    fn add(&mut self, land: &Continent, village: &Settlement, before: &Food) {
        let Some(c) = counts(village) else { return };
        let souls = || c.homes.iter().flat_map(|h| &h.souls);
        let hands = souls().filter(|s| s.trade.works()).count().max(1) as f64;
        let makes = |t| matches!(t, Occupation::Crafter | Occupation::Woodcutter);
        let craft = souls().filter(|s| makes(s.trade)).count() as f64;
        let fed = |rank: Rank| {
            let shops = land.goods().shops.iter();
            let own = shops.filter(|s| s.home == village.id && s.good.rank() == rank);
            own.map(|s| s.fed).sum::<f64>()
        };
        let homes = c.homes.len().max(1) as f64;
        let share = |of: fn(&kepler_sim::coarse::Home) -> bool| {
            c.homes.iter().filter(|h| of(h)).count() as f64 / homes
        };
        let pay = c.homes.iter().map(|h| h.income).sum::<i64>() as f64 / hands;
        let price = c.market.price as f64;
        let need = (c.people_need() * YEAR / kepler_sim::clock::DAY) as f64 * f64::from(LATELY);
        // By homes, since only they have an income: where at least half of the hands
        // work at a craft, and the others.
        let of_kind = |craft: bool| {
            let (mut pence, mut hands) = (0, 0usize);
            for home in &c.homes {
                let all = home.souls.iter().filter(|s| s.trade.works()).count();
                let own = home.souls.iter().filter(|s| makes(s.trade)).count();
                if all > 0 && (own * 2 >= all) == craft {
                    pence += home.income;
                    hands += all;
                }
            }
            1000.0 * pence as f64 / hands.max(1) as f64 / price
        };
        let (served, cost) = land.goods().served(village.id);
        let more = [
            c.heads() as f64,
            pay,
            1000.0 * pay / price,
            price,
            100.0 * share(|h| h.short),
            100.0 * share(|h| h.workless),
            100.0 * craft / hands,
            fed(Rank::Everyday),
            fed(Rank::Town) + fed(Rank::Rare),
            100.0 * (food(c)[2] - before[2]) as f64 / need.max(1.0),
            of_kind(false),
            of_kind(true),
            100.0 * served,
            100.0 * cost,
        ];
        self.villages += 1.0;
        for (sum, more) in self.sums.iter_mut().zip(more) {
            *sum += more;
        }
    }

    fn tell(&self, text: &mut String, whose: &str) {
        let m = self.sums.map(|s| s / self.villages.max(1.0));
        let _ = writeln!(
            text,
            "  {whose:<22} {:4} villages, {:5.0} people: a hand earns {:3.0} pence and buys {:4.0} g at {:3.0} \
             ({:4.0} g by the land, {:4.0} g by a craft); {:3.0} % of the goods wished are within reach at {:3.0} pence \
             for 100 minutes; \
             homes short {:2.0} %, workless {:2.0} %; crafts {:2.0} % of hands, everyday goods feed {:4.1}, \
             better ones {:5.1}; {:2.0} % of the food by loads",
            self.villages,
            m[0],
            m[1],
            m[2],
            m[3],
            m[10],
            m[11],
            m[12],
            m[13],
            m[4],
            m[5],
            m[6],
            m[7],
            m[8],
            m[9],
        );
    }
}

fn table(
    text: &mut String,
    land: &Continent,
    (seed, year): (u64, u32),
    before: &BTreeMap<SettlementId, Food>,
) {
    let mut all: Vec<_> = land.living().map(|v| (v.life.residents(), v)).collect();
    all.sort_by_key(|(heads, v)| (*heads, v.id));
    let Some((largest, first)) = all.last().copied() else {
        return;
    };
    let at = |share: f64| all[((all.len() - 1) as f64 * share).round() as usize].0;
    let people: i64 = all.iter().map(|a| a.0).sum();
    let _ = writeln!(
        text,
        "seed {seed} year {year}: {} settlements, {people} people; middle {}, 99th percentile {}, \
         largest {largest} ({:.1} times the middle), tenth largest {}",
        all.len(),
        at(0.5),
        at(0.99),
        largest as f64 / at(0.5).max(1) as f64,
        all[all.len().saturating_sub(10)].0,
    );
    let site = |v: &Settlement| land.planet().site(v.site);
    let well = |v: &Settlement| {
        site(v).is_some_and(|s| s.river_m3_s >= GREAT_RIVER || s.reasons.get(Reason::Harbour) > 0)
    };
    let none = [0; 4];
    let was = |v: &Settlement| before.get(&v.id).unwrap_or(&none);
    let n = all.len();
    for k in 0..5 {
        let mut by_place = [Means::default(), Means::default()];
        for (_, v) in &all[n * k / 5..n * (k + 1) / 5] {
            by_place[usize::from(well(v))].add(land, v, was(v));
        }
        by_place[0].tell(text, &format!("fifth {}, elsewhere", k + 1));
        by_place[1].tell(text, &format!("fifth {}, by water", k + 1));
    }
    let mut own = Means::default();
    own.add(land, first, was(first));
    own.tell(text, &format!("the largest, {}", first.id));
    gates(text, land, &all, before);
    silver(text, land);
    if land.rules().bonds {
        bonds(text, land);
    }
    shops(text, land);
    who_moved(text, land);
    why_there(text, land, first);
}

/// What a town is: so many people, under half of the hands in the fields and a third of
/// the food from others, by the last ten years.
const TOWN: i64 = 2_000;

/// The numbers that gates W5 and C5 ask for.
fn gates(
    text: &mut String,
    land: &Continent,
    all: &[(i64, &Settlement)],
    before: &BTreeMap<SettlementId, Food>,
) {
    let mut roads: BTreeMap<CellId, usize> = BTreeMap::new();
    let ways = land.ways().history().ways.iter();
    for ((a, b), _) in ways.filter(|(_, w)| w.grade == Grade::Road) {
        *roads.entry(*a).or_insert(0) += 1;
        *roads.entry(*b).or_insert(0) += 1;
    }
    let well = |v: &Settlement| {
        land.planet().site(v.site).is_some_and(|s| {
            s.river_m3_s >= GREAT_RIVER
                || s.reasons.get(Reason::Harbour) > 0
                || roads.get(&s.cell).is_some_and(|n| *n >= 3)
        })
    };
    let share = |some: &[(i64, &Settlement)]| {
        let of = some.iter().filter(|(_, v)| well(v)).count();
        100.0 * of as f64 / some.len().max(1) as f64
    };
    let is_town = |(heads, v): &(i64, &Settlement)| {
        let Some(c) = counts(v).filter(|_| *heads >= TOWN) else {
            return false;
        };
        let hands = || {
            c.homes
                .iter()
                .flat_map(|h| &h.souls)
                .filter(|s| s.trade.works())
        };
        let fields = hands().filter(|s| s.trade.feeds()).count();
        let was = before.get(&v.id).unwrap_or(&[0; 4]);
        let need = c.people_need() * YEAR / kepler_sim::clock::DAY * i64::from(LATELY);
        fields * 2 < hands().count() && (food(c)[2] - was[2]) * 3 >= need
    };
    let towns = all.iter().filter(|a| is_town(a)).count();
    let tenth = all.len().div_ceil(10);
    let _ = writeln!(
        text,
        "  gates: {towns} towns; {:.0} % of the largest tenth are well placed and {:.0} % of all",
        share(&all[all.len() - tenth..]),
        share(all),
    );
}

/// Whether there is enough of it to pay with.
fn silver(text: &mut String, land: &Continent) {
    let (mut held, mut heads, mut earned, mut spent) = (0, 0, 0, 0);
    let (mut sold, mut bought) = (0, 0);
    for v in land.villages() {
        let Some(c) = counts(v) else { continue };
        let m = &c.money;
        held += m.opening + m.earned + m.received - m.spent - m.founders - m.sent;
        heads += c.heads();
        earned += m.earned;
        spent += m.spent;
        sold += c.food.sold;
        bought += c.food.bought;
    }
    if land.rules().bonds {
        let lodes = land.silver().lodes.iter();
        let settled = lodes.filter(|(_, l)| l.left < l.full).count();
        let _ = writeln!(
            text,
            "  silver: {} pence a head; since the beginning {earned} dug in {settled} places and {spent} \
             worn away or lost with people",
            held / heads.max(1),
        );
        return;
    }
    let _ = writeln!(
        text,
        "  silver: {} pence a head; since the beginning {earned} from beyond the map and {spent} gone there; \
         food {} t gone there and {} t from there",
        held / heads.max(1),
        sold / 1_000_000,
        bought / 1_000_000,
    );
}

fn bonds(text: &mut String, land: &Continent) {
    let bonds = land.realms();
    let mut states = land.states();
    states.sort_by_key(|(id, n, _)| (std::cmp::Reverse(*n), *id));
    let people: i64 = land.living().map(|v| v.life.residents()).sum();
    let bound = land.living().filter(|v| v.ties.bond.is_some()).count();
    let most = states.iter().map(|s| s.2).max().unwrap_or(0);
    let of = |n: &[u32]| {
        let some = What::ALL.into_iter().zip(n).filter(|(_, n)| **n > 0);
        some.map(|(what, n)| format!("{what:?} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let largest = states.iter().take(5);
    let largest: Vec<_> = largest
        .map(|(id, n, heads)| format!("{id} {n} with {heads}"))
        .collect();
    let _ = writeln!(
        text,
        "  bonds: {bound} settlements are bound; {} states of 5 or more, one holds {:.0} % of all people; \
         largest {}; {} lasted 50 years, {} fell; knelt: {}; broke away: {}",
        states.iter().filter(|s| s.1 >= STATE).count(),
        100.0 * most as f64 / people.max(1) as f64,
        largest.join(", "),
        bonds.lasted.len(),
        bonds.falls.len(),
        of(&bonds.knelt),
        of(&bonds.broke),
    );
}

fn shops(text: &mut String, land: &Continent) {
    let goods = land.goods();
    for rank in Rank::ALL {
        let of = goods.shops.iter().filter(|s| s.good.rank() == rank);
        let mut homes: BTreeMap<SettlementId, usize> = BTreeMap::new();
        let mut fed = 0.0;
        for shop in of {
            *homes.entry(shop.home).or_insert(0) += 1;
            fed += shop.fed;
        }
        let [opened, closed] = goods.ever[rank as usize];
        let most = homes.values().max().unwrap_or(&0);
        let _ = writeln!(
            text,
            "  {rank:?} goods: {} workshops in {} villages, at most {most} in one, feed {fed:.0} hands; \
             {opened} opened and {closed} closed since the beginning",
            homes.values().sum::<usize>(),
            homes.len(),
        );
    }
}

fn who_moved(text: &mut String, land: &Continent) {
    let since = land.tick() - 100 * YEAR;
    let mut left = [0u32; 2];
    let mut found: BTreeMap<String, u32> = BTreeMap::new();
    let mut over = 0;
    for v in land.villages() {
        let Some(c) = counts(v) else { continue };
        over += u32::from(v.over.is_some_and(|end: Tick| end >= since));
        for entry in c.log.entries().iter().rev() {
            if entry.tick() < since {
                break;
            }
            match entry.told {
                Told::Left { heads, reason } => {
                    left[usize::from(reason == LeaveReason::NoWork)] += u32::from(heads);
                }
                Told::WentTo { heads, draw, .. } => {
                    *found.entry(format!("{draw:?}")).or_insert(0) += heads;
                }
                Told::CameBack { heads } => {
                    *found.entry("home again".into()).or_insert(0) += heads;
                }
                _ => {}
            }
        }
    }
    let _ = writeln!(
        text,
        "  in the last 100 years: {} left for hunger, {} for want of work; found places {found:?}; \
         {over} villages given up",
        left[0], left[1],
    );
}

/// The last who came to live in the largest place, and what led to it.
fn why_there(text: &mut String, land: &Continent, village: &Settlement) {
    let Some(c) = counts(village) else { return };
    let came = |t: &Told| matches!(t, Told::CameFrom { .. });
    let last = c.log.entries().iter().rposition(|e| came(&e.told));
    let Some(nth) = last else { return };
    let past = kepler_sim::settlements::Place::Counts(kepler_sim::EventId(nth as u32));
    let far = Far {
        village: village.id,
        past,
    };
    let mut lines = WHY_LINES;
    trace(text, land, far, 0, &mut lines);
}

fn trace(text: &mut String, land: &Continent, far: Far, depth: usize, lines: &mut usize) {
    if *lines == 0 || depth > 6 {
        return;
    }
    *lines -= 1;
    if let Some((tick, words)) = land.tell(far) {
        let year = tick / YEAR + 1;
        let _ = writeln!(
            text,
            "    {}{} in the year {year}: {words}",
            "  ".repeat(depth),
            far.village
        );
    }
    for cause in land.causes(far) {
        trace(text, land, cause, depth + 1, lines);
    }
}
