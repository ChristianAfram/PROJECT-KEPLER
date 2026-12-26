//! What of the villages' own annals is worth telling to somebody who watches the
//! whole world, and what one village's page says of them. The events, the names and
//! the numbers are the simulation's; which of them are told first is the viewer's.

use kepler_sim::annals::{Annals, What, Whither};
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

/// The weightiest of what a village remembers besides its founding and its daughters,
/// which its page has already, oldest first.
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
    great.sort_by_key(|g| (std::cmp::Reverse(g.weight()), std::cmp::Reverse(g.tick)));
    great.truncate(ON_PAGE);
    great.sort_by_key(|g| g.tick);
    let told = great.into_iter().map(|great| {
        let news = sim::News { village: id, great };
        (
            great.tick,
            super::living::capitalised(&continent.tell_news(&news)),
        )
    });
    told.collect()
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
    Some(if rest.is_empty() {
        format!("Left so far: {last}.")
    } else {
        format!("Left so far: {} and {last}.", rest.join(", "))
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
