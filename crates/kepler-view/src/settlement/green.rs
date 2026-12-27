//! The middle of the village: what feet have worn bare, and what has been paved.
//!
//! There is no plaza in the sim, only people, houses and years. So in the first
//! years the ground is bare where people stand and where wheels pass, with grass
//! between; later the village lays stones, from the well outwards and along the
//! ways that see the most traffic. Which stone lies where is decoration; how much
//! is trodden and paved follows the sim, see [`Green::of`].

use bevy::prelude::*;
use kepler_sim::World;
use kepler_sim::clock::YEAR;
use kepler_sim::valley::Valley;
use kepler_sim::works::{Stage, WorkKind};

use super::mesh::noise;
use super::plan::{self, SQUARE_R, Track};

/// Nobody lays stones before the houses are warm and the fields bear.
const FIRST_YEARS: i64 = 4;
/// Square metres a household lays in a year: some handcarts from the river.
const PAVED_BY_HOUSE: f32 = 0.35;
/// What the building of a hall adds, square metres.
const HALL_FORECOURT: f32 = 300.0;
const MOST_PAVED: f32 = 2_400.0;
/// The map is drawn anew when so much has been added, square metres.
const PAVING_STEP: f32 = 40.0;
/// Of the paving, the share that lies about the well; the rest follows the ways.
const CORE_SHARE: f32 = 0.55;
/// Paving follows a way this far beyond the square before the next has its turn.
const BEYOND_M: f32 = 22.0;
/// With so many people for so many years the ground is as bare as it gets.
const CROWD: f32 = 260.0;
const TROD_YEARS: f32 = 14.0;
/// Steps in which the bare ground grows.
const TROD_STEPS: f32 = 8.0;
/// Two ways that come in closer together than this share the last stretch.
const JOIN: f32 = 0.62;
/// How close to the well wheels come.
const WELL_M: f32 = 3.4;

/// How far the middle of the village has come, in steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Green {
    trod: u8,
    paved: u8,
}

impl Green {
    /// By the people here, the houses ever built, the years and the hall.
    pub fn of(world: &World, built: usize) -> Self {
        let years = world.tick / YEAR;
        let hall = world
            .works
            .built
            .iter()
            .any(|w| w.kind == WorkKind::Hall && w.stage != Stage::Building);
        Self::after(world.residents.len(), built, years, hall)
    }

    pub(crate) fn after(people: usize, built: usize, years: i64, hall: bool) -> Self {
        let crowd = (people as f32 / CROWD).min(1.0).sqrt();
        let worn = 0.35 + 0.65 * (years as f32 / TROD_YEARS).min(1.0);
        let laid = built as f32 * (years - FIRST_YEARS).max(0) as f32 * PAVED_BY_HOUSE;
        let area = laid + if hall { HALL_FORECOURT } else { 0.0 };
        Self {
            trod: (crowd * worn * TROD_STEPS).round() as u8,
            paved: (area.min(MOST_PAVED) / PAVING_STEP) as u8,
        }
    }

    /// Whether the village has got as far as laying stones, or would have.
    pub fn settled(self) -> bool {
        self.paved > 0
    }

    fn area(self) -> f32 {
        f32::from(self.paved) * PAVING_STEP
    }

    /// Radius of the paving about the well, metres.
    pub fn core_m(self) -> f32 {
        (self.area() * CORE_SHARE / std::f32::consts::PI).sqrt()
    }

    /// The bare places, each with its radius: about the well, and where people
    /// stand together (the crowd's fourteen places).
    pub fn bare(self, valley: &Valley) -> Vec<([f32; 2], f32)> {
        let share = f32::from(self.trod) / TROD_STEPS;
        let knot = 2.5 + 3.4 * share;
        plan::knots(valley)
            .into_iter()
            .map(|at| (at, knot))
            .chain([(valley.square, 5.0 + 4.0 * share)])
            .collect()
    }

    /// Stretches of paving, each a line with half its width.
    pub fn stones(self, valley: &Valley, ways: &[Way]) -> Vec<(Vec<Vec2>, f32)> {
        let core = self.core_m();
        if core <= 0.0 {
            return Vec::new();
        }
        let well = Vec2::from(valley.square);
        let mut out = vec![(vec![well, well + Vec2::X * 0.1], core)];
        let mut left = self.area() * (1.0 - CORE_SHARE);
        for way in ways {
            let half = way.half + 0.35;
            let most = left / (2.0 * half);
            if most < 1.0 {
                break;
            }
            let from = core * 0.8;
            let line = stretch(&way.line, from, from + most.min(SQUARE_R + BEYOND_M - from));
            left -= length(&line) * 2.0 * half;
            out.push((line, half));
        }
        out
    }
}

/// A way from the well out of the square.
#[derive(Clone, Debug)]
pub struct Way {
    /// From the well outwards.
    pub line: Vec<Vec2>,
    pub half: f32,
    /// Where it joins another before the well, metres along it.
    trunk: bool,
}

fn length(line: &[Vec2]) -> f32 {
    line.windows(2).map(|s| s[0].distance(s[1])).sum()
}

/// The part of a line between two distances along it.
fn stretch(line: &[Vec2], from: f32, to: f32) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::new();
    let mut run = 0.0;
    for s in line.windows(2) {
        let long = s[0].distance(s[1]).max(1e-3);
        let (a, b) = ((from - run) / long, (to - run) / long);
        if b > 0.0 && a < 1.0 {
            if out.is_empty() {
                out.push(s[0].lerp(s[1], a.max(0.0)));
            }
            out.push(s[0].lerp(s[1], b.min(1.0)));
        }
        run += long;
    }
    out
}

/// The ways over the square, the busiest first. `ends` are other paths that
/// begin at its edge.
pub fn ways(valley: &Valley, built: usize, ends: &[[f32; 2]]) -> Vec<Way> {
    let well = Vec2::from(valley.square);
    let mut spokes = plan::spokes(valley, built);
    spokes.extend(ends.iter().map(|end| plan::Spoke {
        edge: *end,
        beyond: *end,
        traffic: 1,
    }));
    spokes.sort_by_key(|s| std::cmp::Reverse(s.traffic));
    let mut out: Vec<(f32, Way)> = Vec::new();
    for (nth, spoke) in spokes.iter().enumerate() {
        let edge = Vec2::from(spoke.edge);
        let angle = (edge - well).to_angle();
        let half = 0.85 + (spoke.traffic as f32).sqrt().min(6.0) * 0.2;
        let apart = |a: f32| {
            let d = (a - angle).rem_euclid(std::f32::consts::TAU);
            d.min(std::f32::consts::TAU - d)
        };
        let beside = out
            .iter()
            .filter(|(a, way)| way.trunk && apart(*a) < JOIN)
            .min_by(|a, b| apart(a.0).total_cmp(&apart(b.0)));
        // One that comes in beside a busier one falls in with it half-way.
        let start = beside.map(|(_, way)| {
            *stretch(&way.line, 0.0, SQUARE_R * 0.45)
                .last()
                .unwrap_or(&well)
        });
        let trunk = start.is_none();
        let start = start.unwrap_or(well + (edge - well).normalize_or(Vec2::X) * WELL_M);
        let mut line = crate::worn::wander(
            &Track {
                from: start.to_array(),
                to: spoke.edge,
                width: half * 2.0,
            },
            nth,
        );
        let beyond = Vec2::from(spoke.beyond);
        if beyond.distance(edge) > 0.5 {
            line.push(beyond);
        }
        out.push((angle, Way { line, half, trunk }));
    }
    out.into_iter().map(|(_, way)| way).collect()
}

/// How far an edge at `p` lies out of its true line, metres: nobody drew it.
pub fn ragged(p: Vec2) -> f32 {
    1.5 * noise(p.x / 5.3, p.y / 5.3) + 0.7 * noise(p.x / 1.9 + 40.0, p.y / 1.9)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kepler_sim::Homeland;

    fn paved(green: Green, valley: &Valley) -> f32 {
        let ways = ways(valley, 60, &[]);
        let stones = green.stones(valley, &ways);
        stones
            .iter()
            .skip(1)
            .map(|(line, half)| length(line) * half * 2.0)
            .sum::<f32>()
            + green.core_m().powi(2) * std::f32::consts::PI
    }

    #[test]
    fn stones_come_with_years_and_houses_and_first_about_the_well() {
        let young = Green::after(214, 52, 2, false);
        assert_eq!(young.paved, 0, "nobody paves in the second year");
        let grown = Green::after(207, 69, 20, false);
        let old = Green::after(392, 120, 60, true);
        assert!(young.trod < grown.trod && grown.trod <= old.trod);
        assert!(0 < grown.paved && grown.paved < old.paved);
        assert_eq!(
            Green::after(100, 60, 20, true).paved,
            Green::after(300, 60, 20, true).paved,
            "stones stay when people leave"
        );
        let more = Green::after(207, 69, 20, true);
        assert!(more.paved > grown.paved, "a hall has its forecourt");
        for land in Homeland::ALL {
            let valley = Valley::generate_in(land, 7);
            assert!(young.stones(&valley, &ways(&valley, 52, &[])).is_empty());
            for green in [grown, old] {
                let laid = paved(green, &valley);
                assert!(laid <= green.area() * 1.1, "{land}: {laid}");
                assert!(laid > green.area() * 0.6, "{land}: {laid}");
                assert!(green.core_m() < SQUARE_R, "{land}");
            }
        }
    }

    #[test]
    fn every_way_out_of_the_square_reaches_the_well_or_a_busier_one() {
        for land in Homeland::ALL {
            let valley = Valley::generate_in(land, 7);
            let well = Vec2::from(valley.square);
            let ways = ways(&valley, 60, &[plan::polar(valley.square, 26.0, 1.0)]);
            assert!(ways.len() > 2, "{land}: {} ways", ways.len());
            for (n, way) in ways.iter().enumerate() {
                let from = way.line[0];
                let joins = ways[..n].iter().any(|w| {
                    w.line
                        .windows(2)
                        .any(|s| plan::off_segment(from.into(), s[0].into(), s[1].into()) < 0.5)
                });
                assert!(
                    from.distance(well) < WELL_M + 0.1 || joins,
                    "{land} way {n}"
                );
            }
        }
    }

    #[test]
    fn a_stretch_is_as_long_as_asked() {
        let line = [Vec2::ZERO, Vec2::X * 10.0, Vec2::new(10.0, 10.0)];
        assert!((length(&stretch(&line, 4.0, 15.0)) - 11.0).abs() < 1e-3);
        assert!(stretch(&line, 30.0, 40.0).is_empty());
    }
}
