//! What people later called the times they had lived through.
//!
//! An age is a name and nothing else. It is given afterwards, from the histories that
//! the villages have told: nothing in the simulation reads it, waits for it or gets
//! anything from it. So the ages of a planet come in the order in which its people came
//! to live so, and one that nobody lived in is not there.
//!
//! `approximate`: of a village that somebody has looked at since only what was told
//! after it was left again is counted.

pub mod crafts;

use std::collections::BTreeMap;

use crate::clock::YEAR;
use crate::coarse::Counts;
use crate::coarse::log::Told;
use crate::continent::Continent;
use crate::works::WorkKind;

/// All there are. The names are fixed; which come, and in what order, is not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Age {
    /// Half of all people live where one of these stands:
    Clay,
    Iron,
    Wheels,
    Sails,
    Walls,
    Letters,
    /// Half of them live under a bond.
    Lords,
    /// A third of the food comes by road.
    Cities,
    /// One settlement in ten marched within ten years.
    War,
    /// A fifth fewer people than fifty years ago.
    Silence,
}

impl Age {
    pub const ALL: [Self; 10] = [
        Self::Clay,
        Self::Iron,
        Self::Wheels,
        Self::Sails,
        Self::Walls,
        Self::Letters,
        Self::Lords,
        Self::Cities,
        Self::War,
        Self::Silence,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Clay => "clay",
            Self::Iron => "iron",
            Self::Wheels => "wheels",
            Self::Sails => "sails",
            Self::Walls => "walls",
            Self::Letters => "letters",
            Self::Lords => "lords",
            Self::Cities => "cities",
            Self::War => "war",
            Self::Silence => "silence",
        }
    }
}

/// The first six ages, by the work that stands for each.
const WORKS: [WorkKind; 6] = [
    WorkKind::Kiln,
    WorkKind::Smithy,
    WorkKind::CartShed,
    WorkKind::Boatyard,
    WorkKind::Walls,
    WorkKind::TallyHouse,
];
/// Years looked back on for the silence.
const LONG_AGO: usize = 50;

/// What the histories say of one year, all villages together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Year {
    /// At its end.
    pub people: i64,
    /// Of those, who live where each of [`WORKS`] stands.
    pub with: [i64; 6],
    /// Kilograms that came by road, and all that was eaten.
    pub by_road: i64,
    pub eaten: i64,
}

/// A time that has a name, in years from the founding, the last one included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chapter {
    pub age: Age,
    pub from: usize,
    pub to: usize,
}

/// Year by year what the villages told, the first year first.
pub fn years(land: &Continent) -> Vec<Year> {
    let mut all = vec![Year::default(); (land.tick() / YEAR) as usize];
    for village in land.villages() {
        if let Some(counts) = village.counted() {
            add(&mut all, counts);
        }
    }
    all
}

/// One village's history, added to the years.
fn add(all: &mut [Year], counts: &Counts) {
    let entries = counts.log.entries();
    let (mut heads, mut stands) = (0i64, [false; 6]);
    let mut next = 0;
    // Founded at the turn of a year, it is there at the end of the one before.
    let first = entries.first().map_or(0, |e| (e.tick() - 1).max(0) / YEAR) as usize;
    for (n, year) in all.iter_mut().enumerate().skip(first) {
        // What is told at the turn of a year belongs to the year that ends.
        let end = (n as i64 + 1) * YEAR;
        while let Some(entry) = entries.get(next).filter(|e| e.tick() <= end) {
            next += 1;
            heads += came(&entry.told);
            let work = |kind: WorkKind| WORKS.iter().position(|w| *w == kind);
            match entry.told {
                Told::Over { .. } => heads = 0,
                Told::Finished { work: kind, .. } => {
                    if let Some(n) = work(kind) {
                        stands[n] = true;
                    }
                }
                Told::Ruined { work: kind, .. } => {
                    if let Some(n) = work(kind) {
                        stands[n] = false;
                    }
                }
                Told::LoadsCame { kg, .. } => year.by_road += i64::from(kg),
                Told::Kept { eaten, .. } => year.eaten += i64::from(eaten),
                _ => {}
            }
        }
        year.people += heads;
        for (with, stands) in year.with.iter_mut().zip(stands) {
            *with += if stands { heads } else { 0 };
        }
    }
}

/// How many more live there after this.
fn came(told: &Told) -> i64 {
    match *told {
        Told::TakenOver { residents, .. } => i64::from(residents),
        Told::Born { heads } | Told::WedHere { heads, .. } | Told::Came { heads, .. } => {
            i64::from(heads)
        }
        Told::CameFrom { heads, .. } | Told::CameBack { heads } => i64::from(heads),
        Told::Died { heads }
        | Told::Starved { heads }
        | Told::Left { heads, .. }
        | Told::Founders { heads, .. }
        | Told::WedAway { heads } => -i64::from(heads),
        Told::Fever { died, .. } => -i64::from(died),
        _ => 0,
    }
}

/// The names, in the order in which each first came. A time that comes again has the
/// same name again.
pub fn name(years: &[Year]) -> Vec<Chapter> {
    let mut open: BTreeMap<Age, usize> = BTreeMap::new();
    let mut told = Vec::new();
    for (n, year) in years.iter().enumerate() {
        for age in Age::ALL {
            let before = n.checked_sub(LONG_AGO).map(|b| years[b].people);
            let holds = match age {
                Age::Cities => year.eaten > 0 && 3 * year.by_road >= year.eaten,
                Age::Silence => before.is_some_and(|b| 5 * year.people <= 4 * b && b > 0),
                // Nobody has bonds to break or marches yet.
                Age::Lords | Age::War => false,
                _ => year.people > 0 && 2 * year.with[age as usize] >= year.people,
            };
            if holds {
                open.entry(age).or_insert(n);
            } else if let Some(from) = open.remove(&age) {
                told.push(Chapter {
                    age,
                    from,
                    to: n - 1,
                });
            }
        }
    }
    let last = years.len().saturating_sub(1);
    let open = open.into_iter();
    told.extend(open.map(|(age, from)| Chapter {
        age,
        from,
        to: last,
    }));
    told.sort_by_key(|c| (c.from, c.age));
    told
}

/// Each age once, as it first came.
pub fn order(chapters: &[Chapter]) -> Vec<Age> {
    let mut order = Vec::new();
    for chapter in chapters {
        if !order.contains(&chapter.age) {
            order.push(chapter.age);
        }
    }
    order
}

/// How unlike two orders are, 0 to 1: of all pairs of names, the share that came the
/// other way round, or came in only one of the two. A pair of which one order says
/// nothing at all counts half.
pub fn unlike(a: &[Age], b: &[Age]) -> f64 {
    let place = |order: &[Age], age: Age| order.iter().position(|x| *x == age);
    let (mut off, mut pairs) = (0.0, 0.0);
    for (n, x) in Age::ALL.into_iter().enumerate() {
        for y in &Age::ALL[n + 1..] {
            // Who is first of the two. What never came is after all that did.
            let first = |order: &[Age]| match (place(order, x), place(order, *y)) {
                (None, None) => 0,
                (Some(_), None) => 1,
                (None, Some(_)) => -1,
                (Some(x), Some(y)) => {
                    if x < y {
                        1
                    } else {
                        -1
                    }
                }
            };
            let (a, b): (i32, i32) = (first(a), first(b));
            if a != 0 || b != 0 {
                pairs += 1.0;
                off += f64::from((a - b).abs()) / 2.0;
            }
        }
    }
    if pairs == 0.0 { 0.0 } else { off / pairs }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn year(people: i64, kiln: i64) -> Year {
        Year {
            people,
            with: [kiln, 0, 0, 0, 0, 0],
            by_road: 0,
            eaten: 1,
        }
    }

    #[test]
    fn an_age_is_there_while_half_of_all_live_so() {
        let mut all = vec![year(100, 0); 10];
        all.extend(vec![year(100, 50); 5]);
        all.extend(vec![year(100, 49); 60]);
        all.push(year(80, 0));
        let told = name(&all);
        let clay = Chapter {
            age: Age::Clay,
            from: 10,
            to: 14,
        };
        let silence = Chapter {
            age: Age::Silence,
            from: 75,
            to: 75,
        };
        assert_eq!(told, [clay, silence]);
        assert_eq!(order(&told), [Age::Clay, Age::Silence]);
    }

    #[test]
    fn orders_are_as_unlike_as_they_look() {
        use Age::{Clay, Iron, Sails, Wheels};
        let a = [Clay, Iron, Wheels];
        assert!(unlike(&a, &a).abs() < 1e-9);
        assert!(
            (unlike(&a, &[Wheels, Iron, Clay]) - unlike(&[Wheels, Iron, Clay], &a)).abs() < 1e-9
        );
        assert!(unlike(&a, &[Clay, Wheels, Iron]) < unlike(&a, &[Wheels, Iron, Clay]));
        assert!(unlike(&a, &[Clay, Iron]) < unlike(&a, &[Sails]));
    }
}
