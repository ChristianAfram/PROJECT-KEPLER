//! Where things stand on the ground: a map of the shade and the dirt that
//! gather at the foot of walls and fences, which `scans/land.wesl` and the grass
//! read. One texel a metre, about the village square. The houses it shows are
//! those the worn map's yards are of.

use bevy::prelude::*;
use kepler_sim::valley::Valley;

use super::plan::{self, Shape, Square};
use super::props::{PANEL_M, Prop};
use super::yard;

/// The map is a square this wide about the village square, as `scans/land.wesl`
/// and `terrain/grass.wesl` have it.
pub const SPAN_M: f32 = 1_024.0;
pub const SIDE: usize = SPAN_M as usize;
/// How far from a wall and from a fence the ground still shows it, metres.
const WALL_REACH_M: f32 = 2.6;
const FENCE_REACH_M: f32 = 1.3;
/// A fence lets light through: its share of a wall's shade.
const FENCE_SHARE: f32 = 0.6;

/// 1 against what stands, 0 from `reach` away, soft between.
fn shade(outside_m: f32, reach_m: f32) -> f32 {
    let near = 1.0 - (outside_m / reach_m).clamp(0.0, 1.0);
    near * near
}

/// Metres outside a rectangle with half sizes `half`, at `local` from its middle.
fn outside(local: Vec2, half: Vec2) -> f32 {
    let q = local.abs() - half;
    q.max(Vec2::ZERO).length() + q.max_element().min(0.0)
}

struct Map {
    texels: Vec<u8>,
    corner: Vec2,
}

impl Map {
    fn mark(&mut self, centre: Vec2, round: f32, value: impl Fn(Vec2) -> f32) {
        let low = (centre - round - self.corner).max(Vec2::ZERO).as_uvec2();
        let high = (centre + round - self.corner + 1.0)
            .clamp(Vec2::ZERO, Vec2::splat(SPAN_M))
            .as_uvec2();
        for j in low.y..high.y {
            for i in low.x..high.x {
                let p = self.corner + Vec2::new(i as f32, j as f32) + 0.5;
                let texel = &mut self.texels[j as usize * SIDE + i as usize];
                *texel = (*texel).max((value(p) * 255.0) as u8);
            }
        }
    }

    /// A building, its front to the square.
    fn walls(&mut self, at: Vec2, front: Vec2, half: Vec2) {
        let side = Vec2::new(-front.y, front.x);
        self.mark(at, half.length() + WALL_REACH_M, |p| {
            let d = p - at;
            let local = Vec2::new(d.dot(side), d.dot(front));
            shade(outside(local, half), WALL_REACH_M)
        });
    }

    fn fence(&mut self, from: Vec2, to: Vec2) {
        let middle = (from + to) * 0.5;
        self.mark(middle, from.distance(to) * 0.5 + FENCE_REACH_M, |p| {
            let off = plan::off_segment(p.into(), from.into(), to.into());
            FENCE_SHARE * shade(off, FENCE_REACH_M)
        });
    }
}

/// The map's texels, its south-west corner first.
pub fn draw(valley: &Valley, built: usize) -> Vec<u8> {
    let square = Vec2::from(valley.square);
    let mut map = Map {
        texels: vec![0; SIDE * SIDE],
        corner: square - SPAN_M * 0.5,
    };
    let front = |at: Vec2| (square - at).normalize_or(Vec2::Y);
    let ground = yard::Ground::new(valley, built);
    for (plot, &home) in valley.homes.iter().take(built).enumerate() {
        let shape = Shape::of(plot, Some(0));
        let (at, front) = (Vec2::from(home), front(Vec2::from(home)));
        let side = Vec2::new(-front.y, front.x);
        map.walls(at, front, shape.half());
        for item in yard::layout(shape, plot) {
            if !matches!(item.prop, Prop::Fence | Prop::BrokenFence) {
                continue;
            }
            let middle = at + side * item.at.x + front * item.at.y;
            if !ground.clear(valley, plot, middle.to_array(), PANEL_M * 0.5) {
                continue;
            }
            let along = side * item.yaw.cos() - front * item.yaw.sin();
            map.fence(
                middle - along * PANEL_M * 0.5,
                middle + along * PANEL_M * 0.5,
            );
        }
    }
    let halls = Square::new(valley);
    let others = valley.workshops.iter().map(|w| (*w, plan::WORKSHOP_HALF));
    let others = others.chain([(halls.barn, plan::WORKSHOP_HALF)]);
    for (at, half) in others.chain([(halls.silo, Vec2::splat(2.0))]) {
        let at = Vec2::from(at);
        map.walls(at, front(at), half);
    }
    map.texels
}

#[cfg(test)]
mod tests {
    use super::*;
    use kepler_sim::Homeland;

    #[test]
    fn shade_gathers_at_the_walls_of_what_is_built() {
        assert_eq!(shade(-1.0, 2.0), 1.0);
        assert!(shade(1.0, 2.0) < 0.3 && shade(3.0, 2.0) == 0.0);
        assert!(outside(Vec2::new(3.0, 0.0), Vec2::new(2.0, 1.0)) == 1.0);
        let valley = Valley::generate_in(Homeland::Valley, 7);
        let map = draw(&valley, 10);
        let at = |p: [f32; 2]| {
            let q = Vec2::from(p) - Vec2::from(valley.square) + SPAN_M * 0.5;
            map[q.y as usize * SIDE + q.x as usize]
        };
        assert_eq!(at(valley.homes[3]), 255);
        assert_eq!(at(valley.square), 0);
        assert!(at(valley.homes[40]) < 255, "not built yet");
    }
}
