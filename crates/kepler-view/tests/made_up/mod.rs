//! TEST FIXTURE. Invented histories of settlements that no simulation has lived, to
//! try the drawing of cities on before `kepler-sim` fills a `Growth`. Lies outside
//! the crates, so the game cannot reach it.
//!
//! Each is a curve of heads, some ways and some blows of fate. Houses are built when
//! heads want them, quarters begin when no room is left, and who leaves empties the
//! outermost first.

#![allow(dead_code)]

use kepler_sim::Homeland;
use kepler_sim::growth::{
    Arm, By, Era, Grown, Growth, MOST_QUARTERS, Mark, MarkKind, NEVER, bearing,
};
use kepler_sim::planet::ways::Grade;
use kepler_sim::valley::Valley;

pub struct Past {
    pub name: &'static str,
    pub seed: u64,
    pub land: Homeland,
    /// Heads in a year; between two years they change evenly in proportion.
    pub heads: Vec<(u16, f64)>,
    pub eras: Vec<(u16, Era)>,
    pub arms: Vec<Arm>,
    pub marks: Vec<Mark>,
    /// Year, quarter, and share of it that burns.
    pub fires: Vec<(u16, usize, f64)>,
    /// Share of the houses without a quarter's need, once people go: how many years
    /// an empty house stands.
    pub stands: f64,
}

fn arm(to: u32, since: u16, towards: f32, loads: u16) -> Arm {
    Arm {
        to,
        since,
        left: NEVER,
        bearing: bearing(towards),
        loads,
        days: 3,
        grade: if loads > 400 {
            Grade::Road
        } else {
            Grade::Path
        },
        by: By::Land,
    }
}

fn rail(to: u32, since: u16, towards: f32) -> Arm {
    Arm {
        by: By::Rail,
        grade: Grade::Road,
        ..arm(to, since, towards, 9_000)
    }
}

fn mark(kind: MarkKind, of: u8, since: u16, towards: f32, metres: u16) -> Mark {
    Mark {
        kind,
        of,
        since,
        bearing: bearing(towards),
        metres,
    }
}

/// Puts bridge and quays where the valley has its water, and has the way over the
/// bridge lead there: a history made up for another valley knows nothing of it.
pub fn at_water(mut past: Past) -> Past {
    let valley = Valley::generate_in(past.land, past.seed);
    let (x, y) = (valley.square[0], valley.square[1]);
    let mut near: Option<[f32; 2]> = None;
    for s in valley.river.windows(2) {
        for k in 0..20 {
            let t = k as f32 / 20.0;
            let at = [
                s[0][0] + (s[1][0] - s[0][0]) * t - x,
                s[0][1] + (s[1][1] - s[0][1]) * t - y,
            ];
            if near.is_none_or(|b| at[0].hypot(at[1]) < b[0].hypot(b[1])) {
                near = Some(at);
            }
        }
    }
    let Some(near) = near else { return past };
    past.marks.sort_by_key(|m| m.since);
    let (towards, metres) = (near[1].atan2(near[0]), near[0].hypot(near[1]) as u16);
    for m in &mut past.marks {
        if matches!(m.kind, MarkKind::Bridge | MarkKind::Quay) {
            (m.bearing, m.metres) = (bearing(towards), metres);
        }
        if m.kind == MarkKind::Bridge {
            past.arms[usize::from(m.of)].bearing = bearing(towards);
        }
    }
    past
}

const STEP: u16 = 5;

fn heads_per_house(era: Era) -> f64 {
    match era {
        Era::Wood => 5.0,
        Era::Stone => 6.0,
        Era::Brick => 10.0,
        Era::Rail => 15.0,
        Era::Wires => 32.0,
    }
}

fn at_year<T: Copy>(list: &[(u16, T)], year: u16) -> Option<T> {
    list.iter().rev().find(|e| e.0 <= year).map(|e| e.1)
}

impl Past {
    fn heads_in(&self, year: u16) -> f64 {
        let after = self.heads.iter().position(|h| h.0 > year);
        match after {
            None => self.heads[self.heads.len() - 1].1,
            Some(0) => self.heads[0].1,
            Some(i) => {
                let ((y0, a), (y1, b)) = (self.heads[i - 1], self.heads[i]);
                a * (b / a).powf(f64::from(year - y0) / f64::from(y1 - y0))
            }
        }
    }

    /// The counts of a year, by living all years before it.
    pub fn growth(&self, until: u16) -> Growth {
        let mut g = Growth {
            quarters: vec![Grown {
                left: NEVER,
                burnt: NEVER,
                to_m: 460,
                ..Grown::default()
            }],
            ..Growth::default()
        };
        let mut year = 0;
        loop {
            self.live(&mut g, year);
            if year + STEP > until {
                break;
            }
            year += STEP;
        }
        g.year = until;
        g
    }

    fn live(&self, g: &mut Growth, year: u16) {
        g.arms = self
            .arms
            .iter()
            .filter(|a| a.since <= year)
            .copied()
            .collect();
        g.marks = self
            .marks
            .iter()
            .filter(|m| m.since <= year)
            .copied()
            .collect();
        let era = at_year(&self.eras, year).unwrap_or_default();
        for q in &mut g.quarters {
            // Old houses are taken down for new ones, faster near the middle.
            if q.lived_in > 0 && (q.era < era || q.renewed > 0 && q.renewed < 255) {
                if q.era < era && (q.renewed == 255 || q.renewed == 0) {
                    q.era = Era::ALL[q.era as usize + 1];
                    q.renewed = 0;
                }
                let speed = if q.from_m < 1_500 { 9 } else { 5 };
                q.renewed = q.renewed.saturating_add(speed);
            }
            // An empty house stands so many years, then it falls in.
            let fall = f64::from(q.empty) * f64::from(STEP) / self.stands;
            if q.empty > 8 {
                q.empty -= (fall.ceil() as u16).min(q.empty - 8);
            }
        }
        for &(when, at, share) in &self.fires {
            if when >= year && when < year + STEP && at < g.quarters.len() {
                let q = &mut g.quarters[at];
                q.burnt = when;
                q.burnt_share = (share * 255.0) as u8;
                q.lived_in -= (f64::from(q.lived_in) * share) as u16;
            }
        }
        let recent = |q: &Grown| q.burnt != NEVER && year < q.burnt + 12;
        let want = self.heads_in(year);
        let holds = |q: &Grown| f64::from(q.lived_in) * per_house(q);
        let mut have: f64 = g.quarters.iter().map(holds).sum();
        if have > want {
            // The poorest and outermost quarter empties first.
            for i in (0..g.quarters.len()).rev() {
                let q = &mut g.quarters[i];
                let go = ((have - want) / per_house(q)).max(0.0);
                let go = go.min(f64::from(q.lived_in) * if i < 3 { 0.25 } else { 0.7 }) as u16;
                let go = if q.lived_in - go < 9 && i > 0 {
                    q.lived_in
                } else {
                    go
                };
                have -= f64::from(go) * per_house(q);
                q.lived_in -= go;
                q.empty += go;
                if q.lived_in == 0 && q.left == NEVER {
                    q.left = year;
                }
            }
        }
        let mut turns = 0;
        while have < want && turns < 40 {
            turns += 1;
            let mut free = 0.0;
            for q in &mut g.quarters {
                if recent(q) {
                    continue;
                }
                let need = ((want - have) / per_house(q)).ceil().max(0.0);
                let back = need.min(f64::from(q.empty)) as u16;
                q.empty -= back;
                q.lived_in += back;
                let need = need - f64::from(back);
                // On fallen ground first, then on new ground. Older quarters fill
                // slowly: room between houses is not for everybody.
                let open = q.fallen() + (q.room().min(65_000) as u16).saturating_sub(q.houses);
                let share = match q.id {
                    0 if q.houses < 120 => 1.0,
                    0 => 0.02,
                    _ => 0.3,
                };
                let built = need.min((f64::from(open) * share).ceil()) as u16;
                let on_old = built.min(q.fallen());
                q.lived_in += built;
                q.houses += built - on_old;
                if built > 0 {
                    q.left = NEVER;
                }
                have += f64::from(back + built) * per_house(q);
                if q.id > 0 || q.houses < 120 {
                    free += f64::from(open - built) * per_house(q);
                }
                if have >= want {
                    break;
                }
            }
            if have < want && free < 1.2 * (want - have) && g.quarters.len() < MOST_QUARTERS {
                // As much again as a fifth of what stands.
                let houses = (g.houses() / 5).clamp(130, 14_000);
                let mut next = g.next_quarter(year, era, houses);
                next.poor = 90;
                next.rich = 40;
                g.quarters.push(next);
            }
        }
        for q in &mut g.quarters {
            q.heads = (f64::from(q.lived_in) * per_house(q)).round() as u32;
            q.halls = if q.first >= Era::Rail {
                (q.houses / 90).min(30) as u8
            } else {
                0
            };
        }
    }
}

fn per_house(q: &Grown) -> f64 {
    let new = f64::from(q.renewed) / 255.0;
    let old = if q.era == Era::Wood {
        Era::Wood
    } else {
        Era::ALL[q.era as usize - 1]
    };
    let old = old.max(q.first);
    let full = heads_per_house(q.era) * new + heads_per_house(old) * (1.0 - new);
    // Old small houses cannot hold what new ones hold.
    if q.first < Era::Rail {
        full.min(17.0)
    } else {
        full
    }
}

/// A village of 300 that never was more.
pub fn village() -> Past {
    Past {
        name: "village",
        seed: 7,
        land: Homeland::Valley,
        heads: vec![(0, 170.0), (120, 300.0), (400, 310.0)],
        eras: vec![(0, Era::Wood)],
        arms: vec![arm(4, 60, 0.4, 30), arm(9, 110, 3.6, 12)],
        marks: vec![],
        fires: vec![],
        stands: 30.0,
    }
}

/// 6,000 heads where the way comes over the river.
pub fn town() -> Past {
    at_water(Past {
        name: "town",
        seed: 11,
        land: Homeland::Valley,
        heads: vec![
            (0, 170.0),
            (150, 420.0),
            (380, 1_100.0),
            (640, 4_200.0),
            (800, 6_200.0),
        ],
        eras: vec![(0, Era::Wood), (420, Era::Stone)],
        arms: vec![
            arm(4, 60, 2.4, 1_300),
            arm(9, 110, 5.5, 900),
            arm(12, 200, 0.9, 420),
            arm(17, 420, 3.7, 260),
        ],
        marks: vec![
            mark(MarkKind::Quay, 0, 130, 0.0, 0),
            mark(MarkKind::Bridge, 0, 330, 2.4, 700),
            mark(MarkKind::Shrine, 1, 450, 1.0, 520),
            mark(MarkKind::Wall, 0, 560, 0.0, 0),
        ],
        fires: vec![],
        stands: 30.0,
    })
}

/// 70,000 heads, a river port; its third quarter burnt eight years ago.
pub fn city() -> Past {
    at_water(Past {
        name: "city",
        seed: 3,
        land: Homeland::Valley,
        heads: vec![
            (0, 180.0),
            (150, 480.0),
            (400, 2_500.0),
            (700, 11_000.0),
            (900, 26_000.0),
            (1_100, 52_000.0),
            (1_240, 72_000.0),
        ],
        eras: vec![(0, Era::Wood), (330, Era::Stone), (930, Era::Brick)],
        arms: vec![
            arm(4, 50, 0.7, 2_600),
            arm(9, 90, 3.3, 3_400),
            arm(12, 160, 5.0, 1_500),
            arm(17, 300, 2.0, 900),
            arm(21, 520, 4.2, 700),
        ],
        marks: vec![
            mark(MarkKind::Quay, 0, 130, 0.0, 0),
            mark(MarkKind::Bridge, 1, 260, 3.3, 700),
            mark(MarkKind::Shrine, 1, 380, 0.4, 560),
            mark(MarkKind::Wall, 0, 520, 0.0, 0),
            mark(MarkKind::Quay, 0, 420, 0.0, 0),
            mark(MarkKind::Quay, 0, 700, 0.0, 0),
            mark(MarkKind::Palace, 0, 760, 1.4, 1_100),
            mark(MarkKind::WallDown, 0, 960, 0.0, 0),
            mark(MarkKind::Wall, 0, 961, 0.0, 0),
        ],
        fires: vec![(1_232, 9, 0.62)],
        stands: 30.0,
    })
}

/// Ten million heads with rail and wires.
pub fn mega() -> Past {
    at_water(Past {
        name: "mega",
        seed: 3,
        land: Homeland::Valley,
        heads: vec![
            (0, 180.0),
            (150, 480.0),
            (400, 2_500.0),
            (700, 11_000.0),
            (900, 26_000.0),
            (1_240, 72_000.0),
            (1_500, 210_000.0),
            (1_640, 900_000.0),
            (1_760, 3_800_000.0),
            (1_880, 10_000_000.0),
        ],
        eras: vec![
            (0, Era::Wood),
            (330, Era::Stone),
            (930, Era::Brick),
            (1_520, Era::Rail),
            (1_720, Era::Wires),
        ],
        arms: vec![
            arm(4, 50, 0.7, 2_600),
            arm(9, 90, 3.3, 3_400),
            arm(12, 160, 5.0, 1_500),
            arm(17, 300, 2.0, 900),
            arm(21, 520, 4.2, 700),
            rail(4, 1_530, 0.55),
            rail(9, 1_545, 3.1),
            rail(12, 1_560, 5.2),
            rail(17, 1_600, 1.8),
        ],
        marks: vec![
            mark(MarkKind::Quay, 0, 130, 0.0, 0),
            mark(MarkKind::Bridge, 1, 260, 3.3, 700),
            mark(MarkKind::Shrine, 1, 380, 0.4, 560),
            mark(MarkKind::Wall, 0, 520, 0.0, 0),
            mark(MarkKind::Quay, 0, 420, 0.0, 0),
            mark(MarkKind::Quay, 0, 700, 0.0, 0),
            mark(MarkKind::Palace, 0, 760, 1.4, 1_100),
            mark(MarkKind::WallDown, 0, 960, 0.0, 0),
            mark(MarkKind::Wall, 0, 961, 0.0, 0),
            mark(MarkKind::WallDown, 0, 1_570, 0.0, 0),
        ],
        fires: vec![(1_232, 9, 0.62)],
        stands: 30.0,
    })
}

/// Once 40,000, when its ways were cut it fell to a third in two lifetimes.
pub fn fallen() -> Past {
    at_water(Past {
        name: "fallen",
        seed: 5,
        land: Homeland::Valley,
        heads: vec![
            (0, 180.0),
            (150, 500.0),
            (400, 3_500.0),
            (750, 24_000.0),
            (900, 40_000.0),
            (930, 38_000.0),
            (980, 22_000.0),
            (1_060, 13_500.0),
        ],
        eras: vec![(0, Era::Wood), (300, Era::Stone)],
        arms: vec![
            arm(4, 50, 1.1, 200),
            arm(9, 90, 4.0, 1_400),
            Arm {
                left: 930,
                ..arm(12, 160, 5.6, 0)
            },
            Arm {
                left: 955,
                ..arm(17, 300, 2.7, 0)
            },
        ],
        marks: vec![
            mark(MarkKind::Quay, 0, 130, 0.0, 0),
            mark(MarkKind::Bridge, 1, 260, 4.0, 700),
            mark(MarkKind::Shrine, 1, 380, 0.4, 560),
            mark(MarkKind::Wall, 0, 480, 0.0, 0),
            mark(MarkKind::Palace, 0, 700, 1.4, 900),
            mark(MarkKind::WallDown, 0, 720, 0.0, 0),
            mark(MarkKind::Wall, 0, 830, 0.0, 0),
        ],
        fires: vec![(941, 6, 0.8)],
        stands: 34.0,
    })
}

pub fn all() -> Vec<Past> {
    vec![village(), town(), city(), mega(), fallen()]
}
