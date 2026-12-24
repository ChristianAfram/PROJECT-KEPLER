//! What stands round a house: fences, wood, barrels, beds, and weeds where
//! nobody lives. Which thing stands where is decoration, fixed by the plot; it
//! never stands on a lane, a neighbour or the square.

use bevy::prelude::*;
use kepler_sim::valley::Valley;

use super::mesh::hash;
use super::plan::{self, Shape, Square};
use super::props::{PANEL_M, Prop};
use crate::worn;

/// How close to another building's centre nothing is put, metres.
const HOME_KEEP_M: f32 = 8.5;
const SHOP_KEEP_M: f32 = 10.0;
const HALL_KEEP_M: f32 = 9.0;

/// One thing, in its house's own frame.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub prop: Prop,
    pub at: Vec2,
    pub yaw: f32,
}

/// Where things may stand.
pub struct Ground {
    /// The village's age these lanes are of, in plots built.
    pub built: usize,
    /// Every lane as a run of points with half a width.
    lanes: Vec<(Vec<Vec2>, f32)>,
    square: Square,
}

impl Ground {
    /// The lanes the worn map paints when `built` plots have ever been built.
    pub fn new(valley: &Valley, built: usize) -> Self {
        let lanes = plan::tracks(valley, built)
            .iter()
            .enumerate()
            .map(|(nth, track)| (worn::wander(track, nth), track.width * 0.5))
            .collect();
        Self {
            built,
            lanes,
            square: Square::new(valley),
        }
    }

    /// Whether a thing of radius `r` may stand at `p`, by the house on `plot`.
    pub fn clear(&self, valley: &Valley, plot: usize, p: [f32; 2], r: f32) -> bool {
        let apart = |o: &[f32; 2], keep: f32| plan::distance(*o, p) >= keep;
        let others = valley.homes.iter().enumerate();
        apart(&valley.square, plan::SQUARE_R + r)
            && apart(&self.square.barn, HALL_KEEP_M)
            && apart(&self.square.silo, HALL_KEEP_M)
            && valley.workshops.iter().all(|w| apart(w, SHOP_KEEP_M))
            && others
                .filter(|(i, _)| *i != plot)
                .all(|(_, h)| apart(h, HOME_KEEP_M))
            && self.lanes.iter().all(|(points, half)| {
                points
                    .windows(2)
                    .all(|s| plan::off_segment(p, s[0].into(), s[1].into()) >= half + r * 0.8)
            })
    }
}

/// Everything that would stand round this house if there were room.
pub fn layout(shape: Shape, plot: usize) -> Vec<Item> {
    let [w, d, ..] = shape.measures();
    let (hw, hd) = (w * 0.5, d * 0.5);
    let roll = |n: i32| hash(plot as i32, n + 100);
    let mut items = Vec::new();
    let lived = shape.lived();

    // A paling fence round the back and sides, open to the lane.
    let (left, back) = (-hw - 3.8, -hd - 5.2);
    let prop = if lived {
        Prop::Fence
    } else {
        Prop::BrokenFence
    };
    enclose(&mut items, shape, plot, prop);
    let mut put = |prop, x: f32, z: f32, yaw: f32| {
        items.push(Item {
            prop,
            at: Vec2::new(x, z),
            yaw,
        });
    };

    if !lived {
        for k in 0..28 {
            let (a, b) = (roll(500 + k), roll(540 + k));
            // Thickest along the foot of the walls.
            let (x, z) = match k % 4 {
                0 => ((a - 0.5) * w, hd + 0.35 + b * 0.5),
                1 => ((a - 0.5) * w, -hd - 0.4 - b),
                2 => (hw + 0.4 + b, (a - 0.5) * d),
                _ => ((a - 0.5) * (w + 6.0), (b - 0.5) * (d + 7.0)),
            };
            if k % 4 == 3 && x.abs() < hw + 0.5 && z.abs() < hd + 0.5 {
                continue;
            }
            put(Prop::Weeds, x, z, a * 6.3);
        }
        return items;
    }

    let size = shape.size.unwrap_or(0);
    put(Prop::Woodstack, 0.0, -hd - 0.75, (roll(3) - 0.5) * 0.1);
    put(Prop::ChoppingBlock, 2.0, -hd - 1.5, roll(4) * 6.3);
    let corner = if roll(5) < 0.5 { -1.0 } else { 1.0 };
    put(Prop::Barrel, corner * (hw - 0.3), hd + 0.45, roll(6) * 6.3);
    if roll(7) < 0.55 {
        put(Prop::Bench, -corner * (hw * 0.62), hd + 0.42, 0.0);
    }
    for k in 0..3 {
        if roll(8 + k) < 0.65 {
            let x = -hw - 0.6 + 3.1 * k as f32;
            put(Prop::VegBed, x, -hd - 3.4, (roll(20 + k) - 0.5) * 0.12);
        }
    }
    if roll(12) < 0.4 {
        put(Prop::Haycock, left + 1.5, -hd - 1.4, roll(13) * 6.3);
    }
    if roll(14) < 0.35 {
        put(Prop::Trough, -hw - 2.3, 1.2, std::f32::consts::FRAC_PI_2);
    }
    if size == 0 && roll(15) < 0.6 {
        put(Prop::Crate, hw + 0.55, roll(16) * 1.4 - 0.2, roll(17));
    }
    if size == 0 && roll(18) < 0.45 {
        put(Prop::Sacks, hw + 0.6, -1.4, roll(19) * 6.3);
    }
    if roll(30) < 0.5 {
        put(Prop::Weeds, left + 0.6, back + 0.7, 0.0);
    }
    items
}

/// A run of panels round the back and sides of a yard, open to the lane, with
/// gaps in it, more when nobody mends it.
pub(super) fn enclose(items: &mut Vec<Item>, shape: Shape, plot: usize, prop: Prop) {
    let [w, d, ..] = shape.measures();
    let (hw, hd) = (w * 0.5, d * 0.5);
    let roll = |n: i32| hash(plot as i32, n + 100);
    let (left, right, back) = (-hw - 3.8, hw + 4.9, -hd - 5.2);
    let side_end = hd + 0.8;
    let lost = if shape.lived() { 0.97 } else { 0.55 };
    let mut run = |from: Vec2, to: Vec2, salt: i32| {
        let n = (from.distance(to) / PANEL_M).round() as i32;
        let step = (to - from) / n as f32;
        let yaw = (-step.y).atan2(step.x);
        for k in 0..n {
            if roll(salt + k) <= lost {
                let at = from + step * (k as f32 + 0.5);
                items.push(Item { prop, at, yaw });
            }
        }
    };
    if roll(1) < 0.85 {
        run(Vec2::new(left, back), Vec2::new(right, back), 200);
        run(Vec2::new(left, side_end), Vec2::new(left, back), 300);
    }
    if roll(2) < 0.7 {
        run(Vec2::new(right, back), Vec2::new(right, side_end), 400);
    }
}
