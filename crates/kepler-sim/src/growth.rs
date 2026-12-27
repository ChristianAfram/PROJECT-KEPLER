//! What is known of a settlement's growth, for whoever draws it.
//!
//! Pure data, made by the simulation out of its books and read by nobody in it:
//! where each quarter began and in which direction it lies, how many houses it has
//! and how many are lived in, which ways lead out, and the few things that stand
//! apart. No name of a size (village, town, city) is in here, and nothing here
//! gives anybody anything.
//!
//! The numbers of one quarter fall into two kinds. What says *where* it lies
//! ([`Grown::founded`], `bearing`, `from_m`, `to_m`, `along`, `first`) is written
//! once, when it begins, and never again: the houses that stand follow from it, and
//! nobody's house moves because a neighbour builds. The rest are counts of the day.
//!
//! [`Growth::of`] makes it. `approximate`: a quarter is counted, its houses are drawn
//! from the counts.

mod books;

use serde::{Deserialize, Serialize};

use crate::planet::ways::Grade;

/// A year that has not come: not left, never burnt, still used.
pub const NEVER: u16 = u16::MAX;
/// As many as one settlement can have of each.
pub const MOST_QUARTERS: usize = 64;
pub const MOST_ARMS: usize = 16;
pub const MOST_MARKS: usize = 32;
/// How far from the square the village of the founders reaches, metres.
pub const VILLAGE_M: u16 = 460;

/// How the houses of a time are built. The land says with what in particular.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum Era {
    /// As the founders built, of what lay about.
    #[default]
    Wood,
    /// Masons and tilers; houses wall to wall where room is dear.
    Stone,
    /// Brick by the thousand, streets drawn with a line.
    Brick,
    /// Where the rail stands: whole fields built over at once.
    Rail,
    /// Where the wires stand: tall houses with lifts, and wide green edges.
    Wires,
}

impl Era {
    pub const ALL: [Self; 5] = [
        Self::Wood,
        Self::Stone,
        Self::Brick,
        Self::Rail,
        Self::Wires,
    ];

    /// Houses that find room on a hectare, streets and all. The plan has room for
    /// at least as many.
    pub fn houses_per_ha(self) -> f32 {
        match self {
            Self::Wood => 24.0,
            Self::Stone => 30.0,
            Self::Brick => 30.0,
            Self::Rail => 19.0,
            Self::Wires => 6.0,
        }
    }
}

/// One quarter. Years are counted from the first of the world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grown {
    /// Its number for good, in the order of founding. 0 is the founders' village.
    pub id: u16,
    pub founded: u16,
    /// When the last left, or [`NEVER`].
    pub left: u16,
    /// Its last great fire, or [`NEVER`].
    pub burnt: u16,
    /// Where it lies from the square: see [`bearing`].
    pub bearing: u16,
    /// Its nearest and farthest ground, metres from the square.
    pub from_m: u16,
    pub to_m: u16,
    /// House places ever built on. Those neither lived in nor empty are fallen in,
    /// burnt down or gone.
    pub houses: u16,
    pub lived_in: u16,
    pub empty: u16,
    pub heads: u32,
    /// The arm it grew along, by its place in [`Growth::arms`].
    pub along: u8,
    /// Shares of the poor and rich bands in 255 parts; the rest is middling.
    pub poor: u8,
    pub rich: u8,
    /// How they built when it began, which laid its streets, and how they build now.
    pub first: Era,
    pub era: Era,
    /// Share of the houses built or rebuilt in the way of [`Self::era`], 255 parts.
    /// The rest are of the era before it, or of `first`: a quarter goes on to the
    /// next era only when it is rebuilt in this one.
    pub renewed: u8,
    /// Share of the houses that the last fire took, 255 parts.
    pub burnt_share: u8,
    /// Mill halls at work.
    pub halls: u8,
}

impl Grown {
    /// Ground it was given when it began.
    pub fn hectares(&self) -> f32 {
        let across = f32::from(self.to_m.saturating_sub(self.from_m));
        std::f32::consts::FRAC_PI_4 * across * across / 10_000.0
    }

    /// As many houses as surely find room in it. Beyond it a new quarter begins.
    pub fn room(&self) -> u32 {
        if self.id == 0 {
            return 600;
        }
        let most = self.hectares() * self.first.houses_per_ha();
        (most as u32).min(u32::from(u16::MAX))
    }

    /// The era of the houses not yet built in the newest.
    pub fn older(&self) -> Era {
        Era::ALL[(self.era as usize).saturating_sub(1)].max(self.first)
    }

    /// Its middle and half its width, metres from the square.
    fn disc(&self) -> (f32, f32) {
        let (from, to) = (f32::from(self.from_m), f32::from(self.to_m));
        ((from + to) / 2.0, (to - from) / 2.0)
    }

    /// Houses fallen in, burnt down or gone.
    pub fn fallen(&self) -> u16 {
        self.houses
            .saturating_sub(self.lived_in)
            .saturating_sub(self.empty)
    }
}

/// By what a way goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum By {
    #[default]
    Land,
    Water,
    Rail,
}

/// A way that is really gone, out of the settlement to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arm {
    /// The site at the other end.
    pub to: u32,
    pub since: u16,
    /// Since when nobody goes it any more, or [`NEVER`].
    pub left: u16,
    pub bearing: u16,
    /// Loads on it in a year, as of late.
    pub loads: u16,
    /// How long it is on foot, days.
    pub days: u16,
    pub grade: Grade,
    pub by: By,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum MarkKind {
    /// A wall round all that stood in that year.
    Wall,
    /// The wall before it is taken down, and people walk where it stood.
    WallDown,
    /// Boats land along the bank of its quarter.
    Quay,
    /// In place of the ford or ferry.
    Bridge,
    /// Where the rail stops. Its place is the arm's.
    Stop,
    Shrine,
    Palace,
}

/// A thing that stands apart from the houses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub kind: MarkKind,
    /// The quarter it belongs to, or the arm for a bridge or stop.
    pub of: u8,
    pub since: u16,
    pub bearing: u16,
    pub metres: u16,
}

/// All that is drawn of a settlement that nobody looks at closely.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Growth {
    /// The year these counts are of.
    pub year: u16,
    /// In the order of founding, at most [`MOST_QUARTERS`].
    pub quarters: Vec<Grown>,
    /// In the order of their first use, at most [`MOST_ARMS`].
    pub arms: Vec<Arm>,
    /// By year, at most [`MOST_MARKS`].
    pub marks: Vec<Mark>,
}

/// An angle as the types here keep it: 0 is east, a quarter turn is north.
pub fn bearing(radians: f32) -> u16 {
    let turns = radians / std::f32::consts::TAU;
    ((turns - turns.floor()) * 65_536.0) as u32 as u16
}

/// The angle in radians, 0 to a full turn.
pub fn radians(bearing: u16) -> f32 {
    f32::from(bearing) / 65_536.0 * std::f32::consts::TAU
}

/// How much sooner people settle by a busy way than between two.
const PULL: f32 = 0.42;
/// Directions looked at for a new quarter, besides those of the arms.
const ROUND: usize = 24;
/// As far from the square people still move to where boats land or the way crosses
/// the water, metres.
const TO_WATER_M: f32 = 1_500.0;
/// Of 37 points of its ground, how many may be built on when a quarter begins.
const MOST_TAKEN: usize = 11;

impl Growth {
    pub fn houses(&self) -> u32 {
        self.quarters.iter().map(|q| u32::from(q.houses)).sum()
    }

    pub fn heads(&self) -> u64 {
        self.quarters.iter().map(|q| u64::from(q.heads)).sum()
    }

    /// How far the quarters reach in a direction, metres from the square.
    pub fn front(&self, towards: f32) -> f32 {
        let mut front = f32::from(VILLAGE_M);
        for q in self.quarters.iter().skip(1) {
            let (middle, half) = q.disc();
            let (sin, cos) = (radians(q.bearing) - towards).sin_cos();
            let aside = middle * sin.abs();
            if cos > 0.0 && aside < half {
                front = front.max(middle * cos + (half * half - aside * aside).sqrt());
            }
        }
        front
    }

    /// The nearest ground in a direction where a quarter so wide finds room. It may
    /// reach round what stands: a quarter fills the gaps that others left.
    fn free(&self, towards: f32, across: f32) -> f32 {
        let discs: Vec<([f32; 2], f32)> = (self.quarters.iter().skip(1))
            .map(|q| {
                let (at, half) = q.disc();
                let (sin, cos) = radians(q.bearing).sin_cos();
                ([at * cos, at * sin], half)
            })
            .chain([([0.0, 0.0], f32::from(VILLAGE_M) * 0.9)])
            .collect();
        let is_taken = |x: f32, y: f32| {
            let within = |(at, half): &([f32; 2], f32)| (at[0] - x).hypot(at[1] - y) < *half;
            discs.iter().any(within)
        };
        let (sin, cos) = towards.sin_cos();
        let mut from = f32::from(VILLAGE_M);
        for _ in 0..400 {
            let middle = from + across / 2.0;
            // A middle and three rings of points stand for its ground.
            let taken = (0..37).filter(|k| {
                let ring = (*k as f32 / 12.0).ceil();
                let (s, c) = (*k as f32 * std::f32::consts::TAU / 12.0 + ring).sin_cos();
                let r = ring / 3.3 * across / 2.0;
                is_taken(middle * cos + r * c, middle * sin + r * s)
            });
            if taken.count() <= MOST_TAKEN {
                break;
            }
            from += (across / 10.0).max(40.0);
        }
        from
    }

    /// Direction and distance of the first landing or crossing that nobody lives at.
    fn lonely_water(&self) -> Option<(f32, f32)> {
        let water = |m: &&Mark| matches!(m.kind, MarkKind::Bridge | MarkKind::Quay);
        let mut there = self.marks.iter().filter(water).filter_map(|m| {
            let (towards, metres) = (radians(m.bearing), f32::from(m.metres));
            (f32::from(VILLAGE_M)..TO_WATER_M)
                .contains(&metres)
                .then_some((towards, metres))
        });
        there.find(|(towards, metres)| self.front(*towards) < metres - 60.0)
    }

    /// The next quarter, for so many houses built as they build now: at the water if
    /// it is near and nobody lives there yet, else at the end of the busiest arm, or
    /// between two when the arms have run far ahead. The counts are empty.
    pub fn next_quarter(&self, year: u16, era: Era, houses: u32) -> Grown {
        let across = (houses as f32 / era.houses_per_ha() * 10_000.0 / std::f32::consts::FRAC_PI_4)
            .sqrt()
            .max(120.0);
        let arms: Vec<(u8, &Arm)> = (0..)
            .zip(&self.arms)
            .filter(|(_, a)| a.left == NEVER && a.by != By::Water)
            .collect();
        let most = arms.iter().map(|(_, a)| a.loads).max().unwrap_or(0).max(1);
        let apart = |a: &Arm, towards: f32| {
            let turn = (radians(a.bearing) - towards).rem_euclid(std::f32::consts::TAU);
            turn.min(std::f32::consts::TAU - turn)
        };
        // Direction, and how far off it feels.
        let mut best: Option<(f32, f32)> = None;
        let round = (0..ROUND).map(|k| k as f32 / ROUND as f32 * std::f32::consts::TAU);
        for towards in arms.iter().map(|(_, a)| radians(a.bearing)).chain(round) {
            let pull = arms.iter().map(|(_, a)| {
                let near = (-(apart(a, towards) / 0.22).powi(2)).exp();
                PULL * near * (f32::from(a.loads) / f32::from(most)).sqrt()
            });
            let pull = pull.fold(0.0, f32::max);
            let felt = (self.free(towards, across) + across / 2.0) * (1.0 - pull);
            if best.is_none_or(|b| felt < b.1) {
                best = Some((towards, felt));
            }
        }
        let water = self.lonely_water();
        let towards = water.or(best).map_or(0.0, |b| b.0);
        let near = arms
            .iter()
            .min_by(|(_, a), (_, b)| apart(a, towards).total_cmp(&apart(b, towards)));
        let along = near.map_or(0, |(i, _)| *i);
        let from = match water {
            Some((_, metres)) => (metres - across).max(f32::from(VILLAGE_M) * 0.8),
            None => self.free(towards, across),
        };
        let from = from.min(f32::from(u16::MAX) - across);
        Grown {
            id: self.quarters.len() as u16,
            founded: year,
            left: NEVER,
            burnt: NEVER,
            bearing: bearing(towards),
            from_m: from as u16,
            to_m: (from + across) as u16,
            along,
            first: era,
            era,
            ..Grown::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arm(bearing: u16, loads: u16) -> Arm {
        Arm {
            to: 0,
            since: 0,
            left: NEVER,
            bearing,
            loads,
            days: 2,
            grade: Grade::Road,
            by: By::Land,
        }
    }

    #[test]
    fn a_full_growth_stays_within_its_bytes() {
        assert_eq!(size_of::<Grown>(), 32);
        assert_eq!(size_of::<Arm>(), 16);
        assert_eq!(size_of::<Mark>(), 8);
        let all = size_of::<Growth>()
            + MOST_QUARTERS * size_of::<Grown>()
            + MOST_ARMS * size_of::<Arm>()
            + MOST_MARKS * size_of::<Mark>();
        assert!(all <= 26 * 1024 / 10, "{all} bytes");
    }

    #[test]
    fn the_first_quarter_goes_to_the_water_and_the_next_elsewhere() {
        let mut growth = Growth {
            arms: vec![arm(0, 900)],
            marks: vec![Mark {
                kind: MarkKind::Quay,
                of: 0,
                since: 90,
                bearing: 20_000,
                metres: 700,
            }],
            ..Growth::default()
        };
        growth.quarters.push(Grown::default());
        let first = growth.next_quarter(100, Era::Wood, 150);
        assert_eq!(first.bearing, bearing(radians(20_000)));
        assert!(first.from_m <= 700 && first.to_m >= 640);
        growth.quarters.push(first);
        assert_eq!(growth.next_quarter(120, Era::Wood, 150).bearing, 0);
    }

    #[test]
    fn it_survives_being_written_and_read() {
        let growth = Growth {
            year: 700,
            quarters: vec![Grown {
                heads: 512,
                houses: 120,
                ..Grown::default()
            }],
            arms: vec![arm(9_000, 300)],
            marks: vec![Mark {
                kind: MarkKind::Bridge,
                of: 0,
                since: 512,
                bearing: 9_000,
                metres: 700,
            }],
        };
        let bytes = postcard::to_stdvec(&growth).unwrap();
        assert_eq!(postcard::from_bytes::<Growth>(&bytes), Ok(growth));
    }

    #[test]
    fn bearings_come_back() {
        for turn in [0.0f32, 1.0, 3.2, 6.2] {
            assert!((radians(bearing(turn)) - turn).abs() < 0.001);
        }
        assert_eq!(bearing(-0.5), bearing(std::f32::consts::TAU - 0.5));
    }

    #[test]
    fn quarters_begin_at_the_busiest_arm_and_then_all_round() {
        let mut growth = Growth {
            arms: vec![arm(0, 40), arm(20_000, 900), arm(45_000, 100)],
            quarters: vec![Grown::default()],
            ..Growth::default()
        };
        let first = growth.next_quarter(300, Era::Wood, 200);
        assert_eq!(
            (first.bearing, first.along, first.id),
            (bearing(radians(20_000)), 1, 1)
        );
        assert!(
            first.from_m >= VILLAGE_M && first.room() >= 199,
            "{first:?}"
        );
        for _ in 0..30 {
            let next = growth.next_quarter(300, Era::Stone, 300);
            growth.quarters.push(next);
        }
        // No side is left out, and the busiest reaches farthest.
        let fronts: Vec<f32> = (0..16)
            .map(|k| growth.front(k as f32 / 16.0 * std::f32::consts::TAU))
            .collect();
        assert!(fronts.iter().all(|f| *f > 700.0), "{fronts:?}");
        let busiest = growth.front(radians(20_000));
        assert!(busiest > growth.front(radians(0)), "{fronts:?}");
    }
}
