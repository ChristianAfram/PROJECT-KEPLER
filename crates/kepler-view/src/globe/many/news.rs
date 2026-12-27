//! What of the villages' own annals is worth telling to somebody who watches the
//! whole world, and what one village's page says of them. The events, the names and
//! the numbers are the simulation's; which of them are told first is the viewer's.

use kepler_sim::annals::{Annals, Great, What, Whither};
use kepler_sim::clock::{Tick, YEAR};
use kepler_sim::coarse::found::Why;
use kepler_sim::continent::Continent;
use kepler_sim::continent::names as sim;
use kepler_sim::events::LeaveReason;
use kepler_sim::ids::SettlementId;

use super::living::News;

/// Entries of the news that are kept, how many years back they reach, and how many
/// are of one year.
const KEPT: usize = 40;
const REACH: Tick = 80 * YEAR;
const A_YEAR: usize = 2;
/// Up to so many villages everything that matters to one is news.
const FEW: usize = 24;
/// How much a small thing matters at most.
const SMALL: u32 = 25;
/// Great events on a village's page, and the years in its curve.
const ON_PAGE: usize = 6;
const POINTS: i64 = 300;

/// How much it matters to somebody far off. `None` for what is told elsewhere.
fn matters(news: &sim::News) -> Option<u32> {
    let weight = news.great.weight();
    match news.great.what {
        // The founding of the daughter tells it.
        What::Daughter { .. } => None,
        What::Founded { why: None, .. } => None,
        What::Founded { why: Some(why), .. } => Some(match why {
            _ if milestone(news.village) => 90,
            Why::Hunger | Why::Quarrel => 45,
            _ => 30,
        }),
        What::Over { .. } => Some(70),
        what if is_small(&what) => Some(weight.min(SMALL)),
        _ => Some(weight),
    }
}

/// The 10th, 25th, 50th and every hundredth village.
fn milestone(id: SettlementId) -> bool {
    let nth = id.index() + 1;
    matches!(nth, 10 | 25 | 50) || nth.is_multiple_of(100)
}

/// The latest last.
pub fn latest(continent: &Continent) -> Vec<News> {
    let least = if continent.villages().len() > FEW {
        40
    } else {
        20
    };
    let all = continent.news(continent.tick() - REACH);
    let mut told: Vec<(u32, sim::News)> = all
        .into_iter()
        .filter_map(|n| Some((matters(&n).filter(|m| *m >= least)?, n)))
        .collect();
    let mut news = Vec::new();
    while let Some((_, last)) = told.last() {
        let year = (last.great.tick - 1).div_euclid(YEAR);
        let from = told.partition_point(|(_, n)| (n.great.tick - 1).div_euclid(YEAR) < year);
        let mut of_year = told.split_off(from);
        of_year.sort_by_key(|(matters, n)| (std::cmp::Reverse(*matters), n.village));
        of_year.truncate(A_YEAR);
        of_year.sort_by_key(|(_, n)| (std::cmp::Reverse(n.great.tick), n.village));
        news.extend(of_year.iter().map(|(_, n)| News {
            tick: n.great.tick,
            village: n.village.0,
            words: words(continent, n),
        }));
        if news.len() >= KEPT {
            break;
        }
    }
    news.truncate(KEPT);
    news.reverse();
    news
}

fn words(continent: &Continent, news: &sim::News) -> String {
    let village = &continent.villages()[news.village.index()];
    let then = news.great.tick;
    let called = |id: SettlementId| {
        let of = continent.villages().get(id.index());
        of.map_or("", |v| v.annals().name_at(then))
    };
    let name = called(village.id);
    let mother = village.mother.map_or("", called);
    match news.great.what {
        What::Founded { .. } if milestone(village.id) => {
            format!("{name}, the {}th village", village.id.index() + 1)
        }
        What::Founded { why, .. } => match why {
            Some(Why::Hunger) => format!("Hunger drove people of {mother} to found {name}"),
            Some(Why::Quarrel) => format!("A quarrel in {mother}: some left and founded {name}"),
            _ => format!("{name} founded from {mother}"),
        },
        What::Over { .. } => format!("{name} stands empty"),
        _ => format!("{name}: {}", continent.tell_news(news)),
    }
}

/// What stands out in what a village remembers, oldest first, besides its founding and
/// its daughters, which its page has already: of every kind of event the weightiest,
/// among equals the first, and the years that cost it the most people. Only then more
/// of the same kind, and never one burnt house after another.
pub fn remembered(continent: &Continent, id: SettlementId) -> Vec<(Tick, String)> {
    let Some(village) = continent.villages().get(id.index()) else {
        return Vec::new();
    };
    let told_above = |what: &What| {
        matches!(
            what,
            What::Founded { .. } | What::Daughter { .. } | What::Over { .. }
        )
    };
    let great = village.annals().great().iter();
    let mut great: Vec<_> = great.filter(|g| !told_above(&g.what)).copied().collect();
    great.sort_by_key(|g| (std::cmp::Reverse(g.weight()), g.tick));
    let (mut first, mut more) = (Vec::new(), Vec::new());
    for great in great {
        let kind = std::mem::discriminant(&great.what);
        let is_known = |g: &&Great| std::mem::discriminant(&g.what) == kind;
        if !first.iter().any(|g| is_known(&g)) {
            first.push(great);
        } else if !is_small(&great.what) {
            more.push(great);
        }
    }
    let worst = worst(continent, id);
    first.extend(more);
    first.truncate(ON_PAGE - usize::from(worst.is_some()));
    let told = first.into_iter().map(|great| {
        let news = sim::News { village: id, great };
        (
            great.tick,
            super::living::capitalised(&continent.tell_news(&news)),
        )
    });
    let mut told: Vec<_> = told.chain(worst).collect();
    told.sort_by_key(|t| t.0);
    told
}

fn is_small(what: &What) -> bool {
    matches!(what, What::Fire { houses: 0 | 1, .. })
}

/// The last minute of a year that was counted at its end.
fn end_of(year: i64) -> Tick {
    (year * YEAR - 1).max(0)
}

/// When there were the most people, and how many.
pub fn most(annals: &Annals) -> Option<(Tick, u32)> {
    let most = annals.people().max_by_key(|(year, n)| (*n, -year))?;
    Some((end_of(most.0), most.1))
}

/// Between which two counts it lost the most people, if that was a tenth of them. Who
/// left to found a village counts if it was out of hunger or after a quarrel.
fn worst(continent: &Continent, id: SettlementId) -> Option<(Tick, String)> {
    let villages = continent.villages();
    let counts: Vec<(i64, u32)> = villages.get(id.index())?.annals().people().collect();
    let daughters: Vec<(Tick, bool, i64)> = villages
        .iter()
        .filter(|v| v.mother == Some(id))
        .filter_map(|v| v.founded.as_deref())
        .map(|f| (f.tick, is_bad(f.why), f.people().count() as i64))
        .collect();
    let founders = |w: &[(i64, u32)], bad: bool| -> i64 {
        let (from, to) = (w[0].0 * YEAR, w[1].0 * YEAR);
        let left = daughters.iter().filter(|d| from < d.0 && d.0 <= to);
        left.filter(|d| d.1 == bad).map(|d| d.2).sum()
    };
    let loss = |w: &[(i64, u32)]| i64::from(w[0].1) - i64::from(w[1].1) - founders(w, false);
    let (lost, w) = counts
        .windows(2)
        .map(|w| (loss(w), w))
        .max_by_key(|(lost, w)| (*lost, -w[0].0))?;
    let (years, before) = (w[1].0 - w[0].0, i64::from(w[0].1));
    if lost < 5 || lost * 10 < before {
        return None;
    }
    let which = match years {
        1 => "The worst year".into(),
        n => format!("The worst {n} years"),
    };
    let mut words = format!("{which}: {lost} people fewer, of {before}");
    let founders = founders(w, true);
    if founders > 0 {
        words += &format!("; {founders} left to found villages");
    }
    Some((end_of(w[1].0), words))
}

fn is_bad(why: Why) -> bool {
    matches!(why, Why::Hunger | Why::Quarrel)
}

/// Who left for where, in one sentence. `None` if nobody ever did.
pub fn left(annals: &Annals) -> Option<String> {
    let sum = |of: &dyn Fn(&Whither) -> bool| -> u32 {
        let of = annals.left().iter().filter(|(w, _)| of(w));
        of.map(|(_, heads)| *heads).sum()
    };
    let parts = [
        (
            sum(&|w| matches!(w, Whither::Founded(_) | Whither::Others)),
            "to found other villages",
        ),
        (sum(&|w| *w == Whither::Married), "to marry elsewhere"),
        (
            sum(&|w| *w == Whither::Beyond(LeaveReason::Hunger)),
            "out of hunger",
        ),
        (
            sum(&|w| *w == Whither::Beyond(LeaveReason::NoWork)),
            "for want of work",
        ),
    ];
    let told: Vec<String> = parts
        .iter()
        .filter(|(heads, _)| *heads > 0)
        .map(|(heads, words)| format!("{heads} {words}"))
        .collect();
    let (last, rest) = told.split_last()?;
    let told = if rest.is_empty() {
        format!("Left so far: {last}.")
    } else {
        format!("Left so far: {} and {last}.", rest.join(", "))
    };
    Some(match sum(&|w| *w == Whither::Moved) {
        0 => told,
        moved => format!("{told} Of these {moved} found a place in other villages."),
    })
}

/// People from year to year, evenly spaced: what lies between two numbers that are
/// kept is drawn as a straight line.
pub fn curve(annals: &Annals) -> Vec<u32> {
    let kept: Vec<(i64, u32)> = annals.people().collect();
    let (Some(first), Some(last)) = (kept.first(), kept.last()) else {
        return Vec::new();
    };
    let years = last.0 - first.0;
    let step = (years / POINTS + 1) as usize;
    // From the end back, so that the last is always there.
    let mut curve: Vec<u32> = (0..=years)
        .rev()
        .step_by(step)
        .map(|since| {
            let year = first.0 + since;
            let after = kept.partition_point(|k| k.0 < year).min(kept.len() - 1);
            let (to, heads) = kept[after];
            let (from, before) = kept[after.saturating_sub(1)];
            if to == year || to == from {
                return heads;
            }
            let share = (year - from) as f64 / (to - from) as f64;
            (f64::from(before) + (f64::from(heads) - f64::from(before)) * share).round() as u32
        })
        .collect();
    curve.reverse();
    curve
}
