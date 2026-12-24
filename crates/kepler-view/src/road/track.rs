//! Where the three tracks out of a village run.
//!
//! Each leaves the square towards its own land and finds its way round houses,
//! workshops, fields and steep ground, crossing the river, where it must, by a
//! ford as short as the water allows. A pure function of the land and its seed.
//! The sim knows ways as days and not as lines: the course is decoration.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::{Arc, Mutex, PoisonError};

use bevy::prelude::*;
use kepler_sim::Homeland;
use kepler_sim::valley::Valley;

use crate::settlement::plan::{self, SQUARE_R};

/// A track is followed this far from the square, metres.
pub const PATH_M: f32 = 2_300.0;
/// Who travels is drawn on this much of it, metres.
pub const WALK_M: f32 = 1_700.0;
/// Where a track is still sure to run its own way, metres from the square.
const LEAVES_M: f32 = 480.0;
/// Width of the worn earth, metres.
pub const WIDTH_M: f32 = 3.0;
/// Metres between the points of a track.
pub const STEP_M: f32 = 4.0;
/// Within this of the middle of the river is water, metres.
pub const WATER_M: f32 = 40.0;

/// Grid the way is sought on: cell, and half its width, metres.
const CELL_M: f32 = 5.0;
const EXTENT_M: f32 = 2_500.0;
const SIDE: usize = (2.0 * EXTENT_M / CELL_M) as usize + 1;
/// Clearances from the middle of a house plot, a workshop, the barn, the grain
/// store and the footbridge, metres.
const HOME_M: f32 = 9.0;
const SHOP_M: f32 = 11.0;
const BARN_M: f32 = 10.0;
const STORE_M: f32 = 7.0;
const ROOM_M: f32 = 18.0;
const BRIDGE_M: f32 = 75.0;
const FIELD_M: f32 = 1.5;
/// How much dearer a metre of water is than a metre of meadow.
const WADING: f32 = 14.0;
/// Steepest ground a cart is taken up.
const STEEPEST: f32 = 0.3;

/// The direction in which the track of `to` leaves a village of `from`, degrees
/// counter-clockwise from east: roughly where that land lies on the map, and
/// far enough from the other two to be told apart.
pub fn bearing(from: Homeland, to: Homeland) -> f32 {
    use Homeland::{Desert, Snow, Valley, Woods};
    match (from, to) {
        (Valley, Desert) => 250.0,
        (Valley, Woods) => 340.0,
        (Valley, Snow) => 60.0,
        (Desert, Valley) => 115.0,
        (Desert, Woods) => 325.0,
        (Desert, Snow) => 45.0,
        (Woods, Valley) => 165.0,
        (Woods, Desert) => 240.0,
        (Woods, Snow) => 80.0,
        (Snow, Valley) => 170.0,
        (Snow, Desert) => 240.0,
        (Snow, Woods) => 310.0,
        _ => 0.0,
    }
}

/// One track, from beside the well outwards, in valley metres.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub to: Homeland,
    pub points: Vec<Vec2>,
}

impl Track {
    pub fn length(&self) -> f32 {
        (self.points.len() - 1) as f32 * STEP_M
    }

    /// The point `s` metres from the square and the direction outwards there.
    pub fn at(&self, s: f32) -> (Vec2, Vec2) {
        let along = (s / STEP_M).clamp(0.0, (self.points.len() - 1) as f32);
        let i = (along as usize).min(self.points.len() - 2);
        let (a, b) = (self.points[i], self.points[i + 1]);
        // The direction turns smoothly from one piece to the next.
        let dir = |i: usize| {
            let a = self.points[i.saturating_sub(2)];
            let b = self.points[(i + 2).min(self.points.len() - 1)];
            (b - a).normalize_or(Vec2::X)
        };
        let t = along - i as f32;
        (
            a.lerp(b, t),
            dir(i).lerp(dir(i + 1), t).normalize_or(Vec2::X),
        )
    }
}

fn hash(x: i32, y: i32, seed: u64) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ (seed as u32 ^ (seed >> 32) as u32).wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / (1u32 << 24) as f32
}

/// Smooth noise in 0..1, one feature per `scale` metres.
fn noise(p: Vec2, scale: f32, seed: u64) -> f32 {
    let q = p / scale;
    let (i, j) = (q.x.floor() as i32, q.y.floor() as i32);
    let t = q - q.floor();
    let t = t * t * (Vec2::splat(3.0) - 2.0 * t);
    let low = hash(i, j, seed).lerp(hash(i + 1, j, seed), t.x);
    let high = hash(i, j + 1, seed).lerp(hash(i + 1, j + 1, seed), t.x);
    low.lerp(high, t.y)
}

/// What the way is sought over: per cell, how dear a metre is, or barred.
struct Ground {
    corner: Vec2,
    cost: Vec<f32>,
    height: Vec<f32>,
}

impl Ground {
    fn new(valley: &Valley) -> Self {
        let square = Vec2::from(valley.square);
        let corner = square - EXTENT_M;
        let place = |i: usize| corner + Vec2::new((i % SIDE) as f32, (i / SIDE) as f32) * CELL_M;
        let height = (0..SIDE * SIDE)
            .map(|i| valley.height_at(place(i).to_array()))
            .collect();
        // Broad patches that are a little easier or harder going make it bend.
        let cost = (0..SIDE * SIDE)
            .map(|i| {
                let p = place(i);
                1.0 + 0.7 * noise(p, 260.0, valley.seed) + 0.2 * noise(p, 70.0, valley.seed ^ 5)
            })
            .collect();
        let mut ground = Self {
            corner,
            cost,
            height,
        };

        // The river: dear to wade, so it is crossed once and straight.
        let near: Vec<Vec2> = valley.river.iter().map(|p| Vec2::from(*p)).collect();
        for pair in near.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let wet = WATER_M + CELL_M;
            ground.each(a.min(b) - wet, a.max(b) + wet, |p, cost| {
                if plan::off_segment(p.into(), a.into(), b.into()) < wet {
                    *cost = WADING;
                }
            });
        }
        let barred = |ground: &mut Self, at: [f32; 2], r: f32| {
            let at = Vec2::from(at);
            ground.each(at - r, at + r, |p, cost| {
                if p.distance(at) < r {
                    *cost = f32::INFINITY;
                }
            });
        };
        // Better still not to brush past anybody's door.
        for home in &valley.homes {
            let at = Vec2::from(*home);
            ground.each(at - ROOM_M, at + ROOM_M, |p, cost| {
                if p.distance(at) < ROOM_M {
                    *cost += 1.5;
                }
            });
        }
        for home in &valley.homes {
            barred(&mut ground, *home, HOME_M);
        }
        for shop in &valley.workshops {
            barred(&mut ground, *shop, SHOP_M);
        }
        let on_square = plan::Square::new(valley);
        barred(&mut ground, on_square.barn, BARN_M);
        barred(&mut ground, on_square.silo, STORE_M);
        barred(&mut ground, plan::Bridge::new(valley).mid, BRIDGE_M);
        for field in &valley.fields {
            let (centre, half) = (Vec2::from(field.centre), Vec2::from(field.size) * 0.5);
            let back = Vec2::from_angle(-field.angle);
            let round = half.length() + FIELD_M;
            ground.each(centre - round, centre + round, |p, cost| {
                let d = back.rotate(p - centre).abs() - half;
                if d.max_element() < FIELD_M {
                    *cost = f32::INFINITY;
                }
            });
        }
        ground
    }

    fn place(&self, i: usize) -> Vec2 {
        self.corner + Vec2::new((i % SIDE) as f32, (i / SIDE) as f32) * CELL_M
    }

    fn cell(&self, p: Vec2) -> usize {
        let q = ((p - self.corner) / CELL_M)
            .round()
            .clamp(Vec2::ZERO, Vec2::splat((SIDE - 1) as f32));
        q.y as usize * SIDE + q.x as usize
    }

    /// Visit the cells of a box.
    fn each(&mut self, min: Vec2, max: Vec2, mut visit: impl FnMut(Vec2, &mut f32)) {
        let at = |p: Vec2| {
            ((p - self.corner) / CELL_M)
                .clamp(Vec2::ZERO, Vec2::splat((SIDE - 1) as f32))
                .as_uvec2()
        };
        let (low, high) = (at(min), at(max + CELL_M));
        for j in low.y..=high.y {
            for i in low.x..=high.x {
                let n = j as usize * SIDE + i as usize;
                let p = self.place(n);
                // A barred cell stays barred.
                if self.cost[n].is_finite() {
                    visit(p, &mut self.cost[n]);
                }
            }
        }
    }

    /// Nothing is barred at any of the four cells round `p`.
    fn open(&self, p: Vec2) -> bool {
        let low = p - CELL_M * 0.5;
        [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]
            .iter()
            .all(|&(x, y)| self.cost[self.cell(low + Vec2::new(x, y) * CELL_M)].is_finite())
    }

    fn wet(&self, p: Vec2) -> bool {
        self.cost[self.cell(p)] >= WADING
    }

    /// The cheapest way from `from` to `to` (A*), in whole centimetres, so that
    /// it comes out the same everywhere.
    fn way(&self, from: Vec2, to: Vec2) -> Option<Vec<Vec2>> {
        let (start, goal) = (self.cell(from), self.cell(to));
        let left = |i: usize| (self.place(i).distance(to) * 100.0) as u32;
        let mut spent = vec![u32::MAX; SIDE * SIDE];
        let mut before = vec![usize::MAX; SIDE * SIDE];
        let mut queue = BinaryHeap::from([Reverse((left(start), start))]);
        spent[start] = 0;
        while let Some(Reverse((_, i))) = queue.pop() {
            if i == goal {
                let mut path = vec![self.place(i)];
                let mut at = i;
                while at != start {
                    at = before[at];
                    path.push(self.place(at));
                }
                path.reverse();
                return Some(path);
            }
            let (x, y) = ((i % SIDE) as i32, (i / SIDE) as i32);
            // Eight neighbours and the eight knight's moves, for truer angles.
            for (dx, dy) in [
                (1, 0),
                (0, 1),
                (-1, 0),
                (0, -1),
                (1, 1),
                (-1, 1),
                (-1, -1),
                (1, -1),
                (2, 1),
                (1, 2),
                (-1, 2),
                (-2, 1),
                (-2, -1),
                (-1, -2),
                (1, -2),
                (2, -1),
            ] {
                let (u, v) = (x + dx, y + dy);
                if u < 0 || v < 0 || u >= SIDE as i32 || v >= SIDE as i32 {
                    continue;
                }
                let j = v as usize * SIDE + u as usize;
                let cost = self.cost[j];
                let long = i32::abs(dx) + i32::abs(dy) == 3;
                let between = |a: i32, b: i32| self.cost[b as usize * SIDE + a as usize];
                let cut = long && !between(x + dx / 2, y + dy / 2).is_finite();
                if !cost.is_finite() || cut {
                    continue;
                }
                let run = CELL_M * ((dx * dx + dy * dy) as f32).sqrt();
                let grade = (self.height[j] - self.height[i]).abs() / run;
                if grade > STEEPEST {
                    continue;
                }
                let step = run * (cost + 60.0 * grade * grade) * 100.0;
                let total = spent[i].saturating_add(step as u32);
                if total < spent[j] {
                    spent[j] = total;
                    before[j] = i;
                    queue.push(Reverse((total.saturating_add(left(j)), j)));
                }
            }
        }
        None
    }

    /// Take the corners off the grid without moving onto barred ground, and
    /// give the points an even spacing.
    fn smooth(&self, path: Vec<Vec2>) -> Vec<Vec2> {
        let mut line = even(&path);
        for _ in 0..4 {
            let old = line.clone();
            for i in 1..old.len() - 1 {
                let reach = 8.min(i).min(old.len() - 1 - i);
                let sum: Vec2 = old[i - reach..=i + reach].iter().sum();
                let mean = sum / (2 * reach + 1) as f32;
                if self.open(mean) {
                    line[i] = mean;
                }
            }
        }
        even(&line)
    }
}

/// The same line with a point every [`STEP_M`].
fn even(path: &[Vec2]) -> Vec<Vec2> {
    let mut out = vec![path[0]];
    let mut last = path[0];
    for &next in &path[1..] {
        while last.distance(next) >= STEP_M {
            last += (next - last).normalize() * STEP_M;
            out.push(last);
        }
    }
    out
}

fn route(ground: &Ground, square: Vec2, to: Homeland, degrees: f32) -> Track {
    let along = Vec2::from_angle(degrees.to_radians());
    let start = square + along * (SQUARE_R * 0.3);
    // Past the last houses the way it is meant to go, so that it leaves the
    // village in its own direction, then on as the land allows.
    let aim = |far: f32| {
        [
            0.0, 5.0, -5.0, 10.0, -10.0, 18.0, -18.0, 28.0, -28.0, 40.0, -40.0,
        ]
        .into_iter()
        .flat_map(move |turn: f32| {
            let aim = Vec2::from_angle((degrees + turn).to_radians());
            [1.0, 0.92, 1.1, 0.84, 1.2].map(|by| square + aim * (far * by))
        })
        .filter(|at| ground.open(*at))
    };
    let goal = |from: Vec2| aim(PATH_M + 120.0).find_map(|goal| ground.way(from, goal));
    let out = aim(LEAVES_M).find_map(|edge| {
        let mut path = ground.way(start, edge)?;
        path.extend(goal(edge)?.into_iter().skip(1));
        Some(path)
    });
    // A straight line only if the village is walled in, which no seed tried is.
    let path = out
        .or_else(|| goal(start))
        .unwrap_or_else(|| vec![start, square + along * (PATH_M + 120.0)]);
    let mut points = ground.smooth(path);
    points.truncate((PATH_M / STEP_M) as usize + 1);
    // Nobody is left standing in the river where the track is lost to sight.
    while points.len() > 2 && points.last().is_some_and(|p| ground.wet(*p)) {
        points.pop();
    }
    Track { to, points }
}

fn lay(valley: &Valley) -> Vec<Track> {
    let ground = Ground::new(valley);
    let square = Vec2::from(valley.square);
    Homeland::ALL
        .into_iter()
        .filter(|to| *to != valley.homeland)
        .map(|to| route(&ground, square, to, bearing(valley.homeland, to)))
        .collect()
}

type Laid = Vec<((Homeland, u64), Arc<Vec<Track>>)>;

/// The three tracks of a land, in the order of `Homeland::ALL`. The ground, the
/// trees and the travellers all ask, so the last few are remembered.
pub fn tracks(valley: &Valley) -> Arc<Vec<Track>> {
    static LAID: Mutex<Laid> = Mutex::new(Vec::new());
    let key = (valley.homeland, valley.seed);
    let kept = || LAID.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, tracks)) = kept().iter().find(|(k, _)| *k == key) {
        return tracks.clone();
    }
    let tracks = Arc::new(lay(valley));
    let mut kept = kept();
    if kept.len() >= 8 {
        kept.remove(0);
    }
    kept.push((key, tracks.clone()));
    tracks
}

/// Distance from the middle of the river.
pub fn river_distance(valley: &Valley, p: Vec2) -> f32 {
    valley
        .river
        .windows(2)
        .map(|s| plan::off_segment(p.into(), s[0], s[1]))
        .fold(f32::MAX, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn over_field(valley: &Valley, p: Vec2) -> bool {
        valley.fields.iter().any(|f| {
            let back = Vec2::from_angle(-f.angle);
            let d = back.rotate(p - Vec2::from(f.centre)).abs() - Vec2::from(f.size) * 0.5;
            // The margin of grass round a field is not ploughed.
            d.max_element() < -2.0
        })
    }

    #[test]
    fn road_tracks_keep_off_houses_fields_and_water_but_for_a_ford() {
        for seed in 1..=20 {
            for land in Homeland::ALL {
                let valley = Valley::generate_in(land, seed);
                let square = Vec2::from(valley.square);
                let tracks = lay(&valley);
                assert_eq!(tracks.len(), 3);
                let mut out = Vec::new();
                for track in &tracks {
                    let why = format!("seed {seed}, {land} to {}", track.to);
                    assert!(track.length() > WALK_M + 200.0, "{why}: short");
                    let end = track.at(track.length()).0;
                    assert!(
                        end.distance(square) > 1_500.0,
                        "{why}: ends near home {} {} {:?}",
                        end.distance(square),
                        track.length(),
                        (
                            track.at(300.0).0 - square,
                            track.at(900.0).0 - square,
                            track.at(1500.0).0 - square,
                            end - square
                        )
                    );
                    let (mut wet, mut run) = (Vec::new(), 0.0);
                    for p in &track.points {
                        for home in &valley.homes {
                            let gap = p.distance(Vec2::from(*home));
                            assert!(gap > 7.0, "{why}: {gap} m from a plot");
                        }
                        for shop in &valley.workshops {
                            assert!(p.distance(Vec2::from(*shop)) > 7.0, "{why}: a workshop");
                        }
                        assert!(!over_field(&valley, *p), "{why}: in a field");
                        if river_distance(&valley, *p) < WATER_M {
                            run += STEP_M;
                        } else if run > 0.0 {
                            wet.push(run);
                            run = 0.0;
                        }
                    }
                    assert!(run == 0.0, "{why}: ends in the river");
                    assert!(wet.len() <= 1, "{why}: in the water {wet:?}");
                    assert!(wet.iter().all(|m| *m < 180.0), "{why}: wades {wet:?}");
                    for pair in track.points.windows(2) {
                        let rise =
                            valley.height_at(pair[1].into()) - valley.height_at(pair[0].into());
                        assert!(rise.abs() / STEP_M < 0.4, "{why}: steep");
                    }
                    out.push((track.at(250.0).0 - square).to_angle().to_degrees());
                }
                for (i, a) in out.iter().enumerate() {
                    for b in &out[i + 1..] {
                        let apart = (a - b + 540.0).rem_euclid(360.0) - 180.0;
                        assert!(apart.abs() > 30.0, "seed {seed}, {land}: {out:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn road_tracks_are_the_same_for_the_same_seed() {
        for land in Homeland::ALL {
            let valley = Valley::generate_in(land, 7);
            let laid = lay(&valley);
            assert_eq!(laid, lay(&valley), "{land}");
            assert_eq!(laid, *tracks(&valley), "{land}");
            assert_ne!(laid, lay(&Valley::generate_in(land, 8)), "{land}");
        }
    }
}
