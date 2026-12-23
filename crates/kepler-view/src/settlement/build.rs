//! Every mesh, made from coloured boxes, roofs and drums.

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use kepler_sim::valley::Valley;

use super::plan::{self, Shape, Square};
use crate::space;

pub const STORE_HEIGHT: f32 = 12.0;
/// How far the grain column floats above the ground, on its stone base.
pub const STORE_BASE: f32 = 0.7;
pub const LAMP_HEIGHT: f32 = 3.5;
pub const WORKSHOP_CHIMNEY: Vec3 = Vec3::new(-3.4, 7.2, -1.4);
/// How far foundations reach into the ground.
const SINK_M: f32 = 1.8;

const WALLS: [(f32, f32, f32); 3] = [(0.95, 0.85, 0.64), (0.91, 0.65, 0.38), (0.94, 0.92, 0.84)];
const ROOFS: [(f32, f32, f32); 3] = [(0.74, 0.28, 0.15), (0.50, 0.23, 0.16), (0.78, 0.55, 0.20)];
const GREY_WALL: (f32, f32, f32) = (0.48, 0.49, 0.50);
const GREY_ROOF: (f32, f32, f32) = (0.27, 0.29, 0.32);
const STONE: (f32, f32, f32) = (0.52, 0.47, 0.40);
const TIMBER: (f32, f32, f32) = (0.36, 0.23, 0.13);
const TRIM: (f32, f32, f32) = (0.97, 0.94, 0.86);
const DIRT: (f32, f32, f32) = (0.63, 0.50, 0.32);

#[derive(Clone)]
pub struct HouseMeshes {
    pub body: Handle<Mesh>,
    pub glass: Handle<Mesh>,
}

pub struct House {
    pub body: Mesh,
    pub glass: Mesh,
}

impl House {
    pub fn add_to(self, meshes: &mut Assets<Mesh>) -> HouseMeshes {
        HouseMeshes {
            body: meshes.add(self.body),
            glass: meshes.add(self.glass),
        }
    }
}

fn linear((r, g, b): (f32, f32, f32)) -> [f32; 4] {
    Color::srgb(r, g, b).to_linear().to_f32_array()
}

fn shade((r, g, b): (f32, f32, f32), by: f32) -> (f32, f32, f32) {
    (r * by, g * by, b * by)
}

#[derive(Default)]
struct Shell {
    at: Vec<[f32; 3]>,
    normal: Vec<[f32; 3]>,
    colour: Vec<[f32; 4]>,
    index: Vec<u32>,
}

impl Shell {
    /// A flat face, corners counter-clockwise seen from outside.
    fn face<const N: usize>(&mut self, corners: [Vec3; N], colour: (f32, f32, f32)) {
        let normal = (corners[1] - corners[0])
            .cross(corners[N - 1] - corners[0])
            .normalize_or(Vec3::Y);
        self.fan(corners.map(|c| (c, linear(colour))), normal);
    }

    fn fan<const N: usize>(&mut self, corners: [(Vec3, [f32; 4]); N], normal: Vec3) {
        let first = self.at.len() as u32;
        for (at, colour) in corners {
            self.at.push(at.to_array());
            self.normal.push(normal.to_array());
            self.colour.push(colour);
        }
        for k in 1..N as u32 - 1 {
            self.index.extend([first, first + k, first + k + 1]);
        }
    }

    /// An upright rectangle facing the horizontal direction `out`.
    fn pane(&mut self, centre: Vec3, out: Vec3, w: f32, h: f32, colour: (f32, f32, f32)) {
        let (x, y) = (Vec3::Y.cross(out) * w * 0.5, Vec3::Y * h * 0.5);
        self.face(
            [
                centre - x - y,
                centre + x - y,
                centre + x + y,
                centre - x + y,
            ],
            colour,
        );
    }

    /// A box without its bottom.
    fn block(&mut self, min: Vec3, max: Vec3, colour: (f32, f32, f32)) {
        let (mid, size) = ((min + max) * 0.5, max - min);
        for (out, deep, wide) in [
            (Vec3::Z, size.z, size.x),
            (Vec3::NEG_Z, size.z, size.x),
            (Vec3::X, size.x, size.z),
            (Vec3::NEG_X, size.x, size.z),
        ] {
            self.pane(mid + out * deep * 0.5, out, wide, size.y, colour);
        }
        self.face(
            [
                Vec3::new(min.x, max.y, max.z),
                max,
                Vec3::new(max.x, max.y, min.z),
                Vec3::new(min.x, max.y, min.z),
            ],
            colour,
        );
    }

    /// A box of `size` standing on `foot`.
    fn stand(&mut self, foot: Vec3, size: Vec3, colour: (f32, f32, f32)) {
        let half = Vec3::new(size.x, 0.0, size.z) * 0.5;
        self.block(foot - half, foot + half + Vec3::Y * size.y, colour);
    }

    /// A round or many-sided column, its radius going from `r0` to `r1`.
    fn drum(&mut self, foot: Vec3, r0: f32, r1: f32, h: f32, sides: u32, colour: (f32, f32, f32)) {
        let ring = |k: u32, r: f32, y: f32| {
            let a = k as f32 / sides as f32 * TAU;
            foot + Vec3::new(a.cos() * r, y, -a.sin() * r)
        };
        for k in 0..sides {
            self.face(
                [
                    ring(k, r0, 0.0),
                    ring(k + 1, r0, 0.0),
                    ring(k + 1, r1, h),
                    ring(k, r1, h),
                ],
                colour,
            );
            if r1 > 0.05 {
                self.face(
                    [foot + Vec3::Y * h, ring(k, r1, h), ring(k + 1, r1, h)],
                    colour,
                );
            }
        }
    }

    /// A pitched roof with its ridge along x over walls `w` by `d` that end
    /// at height `eave`, with the gable triangles.
    fn roof(
        &mut self,
        (w, d): (f32, f32),
        eave: f32,
        rise: f32,
        roof: (f32, f32, f32),
        wall: (f32, f32, f32),
    ) {
        const OVER: f32 = 0.5;
        let (x, z) = (w * 0.5 + OVER, d * 0.5 + OVER);
        let low = eave + 0.15 - OVER * rise / (d * 0.5);
        let top = eave + rise + 0.15;
        for side in [1.0, -1.0] {
            let corners = [
                Vec3::new(-x * side, low, z * side),
                Vec3::new(x * side, low, z * side),
                Vec3::new(x * side, top, 0.0),
                Vec3::new(-x * side, top, 0.0),
            ];
            self.face(corners, roof);
            let [a, b, c, e] = corners;
            self.face([e, c, b, a], shade(roof, 0.55));
            let end = w * 0.5 * side;
            self.face(
                [
                    Vec3::new(end, eave, d * 0.5 * side),
                    Vec3::new(end, eave, -d * 0.5 * side),
                    Vec3::new(end, eave + rise, 0.0),
                ],
                wall,
            );
        }
        self.stand(
            Vec3::new(0.0, top - 0.12, 0.0),
            Vec3::new(x * 2.0, 0.28, 0.4),
            shade(roof, 0.75),
        );
    }

    fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.at)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normal)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colour)
        .with_inserted_indices(Indices::U32(self.index))
    }
}

/// A window: frame on the body, pane on the glass mesh, boards if empty.
fn window(body: &mut Shell, glass: &mut Shell, at: Vec3, out: Vec3, lived: bool) {
    let frame = if lived { TRIM } else { (0.36, 0.36, 0.36) };
    body.pane(at + out * 0.03, out, 1.6, 1.5, frame);
    glass.pane(at + out * 0.07, out, 1.3, 1.2, (1.0, 1.0, 1.0));
    if !lived {
        body.pane(at + out * 0.11, out, 1.3, 1.2, (0.24, 0.22, 0.20));
        for y in [-0.28, 0.28] {
            body.pane(
                at + out * 0.14 + Vec3::Y * y,
                out,
                1.5,
                0.17,
                (0.42, 0.39, 0.35),
            );
        }
    }
}

pub fn house(shape: Shape) -> House {
    let (mut body, mut glass) = (Shell::default(), Shell::default());
    let [w, d, wall_h, rise] = shape.measures();
    let lived = shape.lived();
    let (wall, roof) = if lived {
        (WALLS[shape.wall], ROOFS[shape.roof])
    } else {
        (GREY_WALL, GREY_ROOF)
    };
    let base = if lived { STONE } else { shade(GREY_WALL, 0.7) };
    let timber = if lived { TIMBER } else { (0.28, 0.27, 0.26) };
    let (hw, hd) = (w * 0.5, d * 0.5);

    body.block(
        Vec3::new(-hw - 0.2, -SINK_M, -hd - 0.2),
        Vec3::new(hw + 0.2, 0.4, hd + 0.2),
        base,
    );
    body.block(Vec3::new(-hw, 0.4, -hd), Vec3::new(hw, wall_h, hd), wall);
    for x in [-hw, hw] {
        for z in [-hd, hd] {
            body.stand(
                Vec3::new(x, 0.4, z),
                Vec3::new(0.28, wall_h - 0.4, 0.28),
                timber,
            );
        }
    }
    body.roof((w, d), wall_h, rise, roof, wall);

    // Door and doorstep, to the square.
    body.pane(Vec3::new(0.0, 1.55, hd + 0.04), Vec3::Z, 1.55, 2.4, timber);
    let door = if lived {
        (0.52, 0.30, 0.14)
    } else {
        (0.33, 0.31, 0.29)
    };
    body.pane(Vec3::new(0.0, 1.47, hd + 0.08), Vec3::Z, 1.2, 2.15, door);
    body.stand(
        Vec3::new(0.0, -SINK_M, hd + 0.45),
        Vec3::new(1.8, SINK_M + 0.22, 0.7),
        base,
    );

    let storeys: &[f32] = if wall_h > 4.0 { &[1.7, 3.7] } else { &[1.85] };
    for &y in storeys {
        for x in [-w * 0.3, w * 0.3] {
            window(&mut body, &mut glass, Vec3::new(x, y, hd), Vec3::Z, lived);
            window(
                &mut body,
                &mut glass,
                Vec3::new(x, y, -hd),
                Vec3::NEG_Z,
                lived,
            );
        }
        window(
            &mut body,
            &mut glass,
            Vec3::new(-hw, y, 0.0),
            Vec3::NEG_X,
            lived,
        );
        if shape.size.unwrap_or(0) == 0 {
            window(&mut body, &mut glass, Vec3::new(hw, y, 0.0), Vec3::X, lived);
        }
    }

    let top = shape.chimney();
    let stack = if lived {
        (0.62, 0.34, 0.24)
    } else {
        shade(GREY_WALL, 0.75)
    };
    body.stand(
        Vec3::new(top.x, wall_h, top.z),
        Vec3::new(0.8, top.y - wall_h - 0.2, 0.8),
        stack,
    );
    body.stand(
        Vec3::new(top.x, top.y - 0.2, top.z),
        Vec3::new(1.0, 0.2, 1.0),
        STONE,
    );

    if shape.size.is_some_and(|s| s >= 1) {
        // A wing for a large family.
        let (long, deep, high) = (4.0, d - 1.4, 2.7);
        let mid = hw + long * 0.5;
        body.block(
            Vec3::new(hw, -SINK_M, -deep * 0.5),
            Vec3::new(hw + long, high, deep * 0.5),
            shade(wall, 0.95),
        );
        let mut top = Shell::default();
        top.roof((long, deep), high, 1.7, roof, wall);
        body.append(top, Vec3::X * mid);
        window(
            &mut body,
            &mut glass,
            Vec3::new(mid, 1.6, deep * 0.5),
            Vec3::Z,
            lived,
        );
        window(
            &mut body,
            &mut glass,
            Vec3::new(hw + long, 1.6, 0.0),
            Vec3::X,
            lived,
        );
    }
    if shape.size.is_some_and(|s| s >= 2) {
        // And a shed.
        let foot = Vec3::new(-hw - 2.3, 0.0, -1.4);
        body.block(
            foot + Vec3::new(-1.4, -SINK_M, -1.5),
            foot + Vec3::new(1.4, 2.1, 1.5),
            (0.55, 0.38, 0.22),
        );
        let mut top = Shell::default();
        top.roof((2.8, 3.0), 2.1, 0.9, shade(roof, 0.85), timber);
        body.append(top, foot);
        body.pane(foot + Vec3::new(0.0, 0.9, 1.54), Vec3::Z, 1.0, 1.7, timber);
    }
    House {
        body: body.mesh(),
        glass: glass.mesh(),
    }
}

impl Shell {
    fn append(&mut self, other: Shell, shift: Vec3) {
        let first = self.at.len() as u32;
        self.at
            .extend(other.at.iter().map(|p| (Vec3::from(*p) + shift).to_array()));
        self.normal.extend(other.normal);
        self.colour.extend(other.colour);
        self.index.extend(other.index.iter().map(|i| i + first));
    }

    fn place(&mut self, other: Shell, at: Transform) {
        let first = self.at.len() as u32;
        self.at.extend(
            other
                .at
                .iter()
                .map(|p| at.transform_point((*p).into()).to_array()),
        );
        self.normal.extend(
            other
                .normal
                .iter()
                .map(|n| (at.rotation * Vec3::from(*n)).to_array()),
        );
        self.colour.extend(other.colour);
        self.index.extend(other.index.iter().map(|i| i + first));
    }
}

/// Light falling on the ground round a house with lit windows.
pub fn spill() -> Mesh {
    const SIDES: u32 = 20;
    let mut s = Shell::default();
    // White: the material gives the colour.
    let warm = |alpha: f32| [1.0, 1.0, 1.0, alpha];
    let ring = |k: u32, r: f32| {
        let a = k as f32 / SIDES as f32 * TAU;
        Vec3::new(a.cos() * r, 0.2, -a.sin() * r)
    };
    for k in 0..SIDES {
        for (r0, a0, r1, a1) in [
            (0.5, 0.9, 5.0, 0.5),
            (5.0, 0.5, 8.0, 0.14),
            (8.0, 0.14, 12.0, 0.0),
        ] {
            s.fan(
                [
                    (ring(k, r0), warm(a0)),
                    (ring(k, r1), warm(a1)),
                    (ring(k + 1, r1), warm(a1)),
                    (ring(k + 1, r0), warm(a0)),
                ],
                Vec3::Y,
            );
        }
    }
    s.mesh()
}

pub fn workshop(kind: usize) -> Mesh {
    let mut s = Shell::default();
    let half = plan::WORKSHOP_HALF;
    let wall = [(0.62, 0.45, 0.28), (0.66, 0.60, 0.50)][kind];
    let roof = [(0.30, 0.40, 0.52), (0.28, 0.43, 0.40)][kind];
    let (hw, hd) = (half.x, half.y);
    s.block(
        Vec3::new(-hw - 0.2, -SINK_M, -hd - 0.2),
        Vec3::new(hw + 0.2, 1.1, hd + 0.2),
        STONE,
    );
    s.block(Vec3::new(-hw, 1.1, -hd), Vec3::new(hw, 4.0, hd), wall);
    s.roof((hw * 2.0, hd * 2.0), 4.0, 2.2, roof, wall);
    // A raised vent along the ridge.
    s.block(Vec3::new(-2.0, 5.8, -0.7), Vec3::new(2.0, 6.7, 0.7), wall);
    s.block(
        Vec3::new(-2.4, 6.7, -1.0),
        Vec3::new(2.4, 7.0, 1.0),
        shade(roof, 0.8),
    );
    // Wide double doors.
    for x in [-0.75, 0.75] {
        s.pane(Vec3::new(x, 1.5, hd + 0.25), Vec3::Z, 1.4, 2.9, TIMBER);
    }
    for x in [-3.4, 3.4] {
        s.pane(
            Vec3::new(x, 2.5, hd + 0.05),
            Vec3::Z,
            1.6,
            1.0,
            (0.14, 0.17, 0.22),
        );
    }
    let chimney = WORKSHOP_CHIMNEY;
    s.stand(
        Vec3::new(chimney.x, 4.0, chimney.z),
        Vec3::new(1.0, chimney.y - 4.0, 1.0),
        STONE,
    );
    // The yard: a log pile, crates and a rail.
    for (row, n) in [3, 2, 1].into_iter().enumerate() {
        for k in 0..n {
            let x = hw + 1.0 + k as f32 * 0.7 + row as f32 * 0.35;
            s.stand(
                Vec3::new(x, row as f32 * 0.55 - 0.1, 0.0),
                Vec3::new(0.6, 0.6, 4.0),
                shade((0.68, 0.48, 0.28), 1.0 - 0.1 * ((k + row) % 2) as f32),
            );
        }
    }
    for (x, z, size) in [(-6.3, 1.8, 1.2), (-6.0, 0.3, 0.9), (-6.6, -1.2, 1.0)] {
        s.stand(Vec3::new(x, -0.1, z), Vec3::splat(size), (0.62, 0.46, 0.24));
    }
    for k in 0..6 {
        let z = -hd + k as f32 * 1.4;
        s.stand(Vec3::new(-7.6, -0.4, z), Vec3::new(0.2, 1.4, 0.2), TIMBER);
    }
    s.block(
        Vec3::new(-7.65, 0.7, -hd),
        Vec3::new(-7.55, 0.85, hd),
        TIMBER,
    );
    s.mesh()
}

/// The paving, following the ground.
pub fn square(valley: &Valley) -> Mesh {
    const SECTORS: u32 = 56;
    let rings = [
        0.0,
        3.5,
        7.5,
        11.5,
        15.5,
        19.5,
        23.5,
        plan::SQUARE_R - 1.0,
        plan::SQUARE_R,
    ];
    let at = |r: f32, k: u32| {
        let p = plan::polar(valley.square, r, k as f32 / SECTORS as f32 * TAU);
        space::ground(valley, p) + Vec3::Y * 0.16
    };
    let mut s = Shell::default();
    for (n, pair) in rings.windows(2).enumerate() {
        for k in 0..SECTORS {
            let vary = ((k * 7 + n as u32 * 13) % 5) as f32 * 0.025;
            let edge = if n == rings.len() - 2 {
                0.72
            } else {
                0.94 + vary
            };
            s.face(
                [
                    at(pair[0], k),
                    at(pair[1], k),
                    at(pair[1], k + 1),
                    at(pair[0], k + 1),
                ],
                shade((0.74, 0.66, 0.52), edge),
            );
        }
    }
    s.mesh()
}

pub fn well() -> Mesh {
    let mut s = Shell::default();
    s.drum(Vec3::Y * -0.5, 1.9, 1.8, 1.6, 12, STONE);
    s.drum(Vec3::Y * 1.1, 1.3, 1.3, 0.03, 12, (0.10, 0.22, 0.34));
    for x in [-1.65, 1.65] {
        s.stand(Vec3::new(x, 0.0, 0.0), Vec3::new(0.25, 3.3, 0.25), TIMBER);
    }
    s.roof((3.4, 2.4), 3.2, 1.3, ROOFS[0], TIMBER);
    s.mesh()
}

/// The barn and the open frame that holds the grain column, in render space.
pub fn granary(valley: &Valley, square: &Square) -> Mesh {
    let mut s = Shell::default();
    let mut barn = Shell::default();
    let (w, d, high) = (10.0, 7.5, 5.2);
    let red = (0.68, 0.26, 0.17);
    barn.block(
        Vec3::new(-w * 0.5 - 0.3, -SINK_M, -d * 0.5 - 0.3),
        Vec3::new(w * 0.5 + 0.3, 1.0, d * 0.5 + 0.3),
        STONE,
    );
    barn.block(
        Vec3::new(-w * 0.5, 1.0, -d * 0.5),
        Vec3::new(w * 0.5, high, d * 0.5),
        red,
    );
    barn.roof((w, d), high, 4.6, (0.88, 0.66, 0.24), red);
    barn.pane(Vec3::new(0.0, 2.6, d * 0.5 + 0.05), Vec3::Z, 3.4, 3.6, TRIM);
    for x in [-0.78, 0.78] {
        barn.pane(
            Vec3::new(x, 2.5, d * 0.5 + 0.09),
            Vec3::Z,
            1.45,
            3.3,
            TIMBER,
        );
    }
    barn.pane(
        Vec3::new(0.0, high + 1.3, d * 0.5 - 0.02),
        Vec3::Z,
        1.4,
        1.4,
        TIMBER,
    );
    s.place(
        barn,
        plan::facing_square(valley, square.barn, Vec2::new(w, d) * 0.5),
    );

    let foot = space::ground(valley, square.silo);
    s.drum(
        foot - Vec3::Y * SINK_M,
        4.1,
        4.1,
        SINK_M + STORE_BASE,
        16,
        STONE,
    );
    let post = |k: u32| {
        let a = k as f32 / 6.0 * TAU;
        foot + Vec3::new(a.cos() * 3.5, 0.0, -a.sin() * 3.5)
    };
    let top = STORE_BASE + STORE_HEIGHT;
    for k in 0..6 {
        s.stand(post(k), Vec3::new(0.35, top, 0.35), TIMBER);
        // Marks at each quarter of a year's food.
        for quarter in 1..=4 {
            let y = Vec3::Y * (STORE_BASE + STORE_HEIGHT * quarter as f32 / 4.0);
            let (a, b) = (post(k) + y, post(k + 1) + y);
            let lift = Vec3::Y * 0.22;
            s.face([a, b, b + lift, a + lift], TRIM);
            s.face([b, a, a + lift, b + lift], TRIM);
        }
    }
    s.drum(foot + Vec3::Y * (top + 0.2), 4.6, 0.0, 3.2, 12, ROOFS[0]);
    s.mesh()
}

/// The grain itself, one metre high; the viewer scales it to the store.
pub fn store_column() -> Mesh {
    let mut s = Shell::default();
    s.drum(Vec3::ZERO, 3.1, 3.1, 1.0, 16, (1.0, 1.0, 1.0));
    s.mesh()
}

pub fn lamp_post() -> Mesh {
    let mut s = Shell::default();
    s.stand(
        Vec3::Y * -0.5,
        Vec3::new(0.22, LAMP_HEIGHT + 0.25, 0.22),
        TIMBER,
    );
    s.stand(
        Vec3::Y * (LAMP_HEIGHT + 0.35),
        Vec3::new(0.85, 0.15, 0.85),
        TIMBER,
    );
    s.mesh()
}

pub fn lamp_head() -> Mesh {
    let mut s = Shell::default();
    s.stand(
        Vec3::Y * (LAMP_HEIGHT - 0.25),
        Vec3::splat(0.6),
        (1.0, 1.0, 1.0),
    );
    s.mesh()
}

/// Height of the deck above the ground, `s` metres from mid-river: level
/// with the banks at both ends and just clear of normal water between.
pub fn deck_lift(s: f32) -> f32 {
    let t = ((plan::BRIDGE_HALF_M - s.abs()) / 14.0).clamp(0.0, 1.0);
    0.14 + 0.56 * t * t * (3.0 - 2.0 * t)
}

pub fn bridge(valley: &Valley, bridge: &plan::Bridge) -> Mesh {
    const STEP: f32 = 2.5;
    const HALF_WIDE: f32 = 3.0;
    let side = bridge.across.perp();
    let at = |s: f32, off: f32, lift: f32| {
        let p = Vec2::from(bridge.at(s)) + side * off;
        space::ground(valley, p.to_array()) + Vec3::Y * lift
    };
    let mut shell = Shell::default();
    let count = (2.0 * plan::BRIDGE_HALF_M / STEP) as i32;
    for i in 0..count {
        let s0 = -plan::BRIDGE_HALF_M + i as f32 * STEP;
        let s1 = s0 + STEP;
        let (y0, y1) = (deck_lift(s0), deck_lift(s1));
        let wood = shade((0.66, 0.46, 0.26), if i % 2 == 0 { 1.0 } else { 0.86 });
        // Seen from above, `side` is to the left of `across`.
        shell.face(
            [
                at(s0, -HALF_WIDE, y0),
                at(s1, -HALF_WIDE, y1),
                at(s1, HALF_WIDE, y1),
                at(s0, HALF_WIDE, y0),
            ],
            wood,
        );
        for edge in [-HALF_WIDE, HALF_WIDE] {
            let mut skirt = [
                at(s0, edge, y0 - 0.35),
                at(s1, edge, y1 - 0.35),
                at(s1, edge, y1),
                at(s0, edge, y0),
            ];
            if edge > 0.0 {
                skirt.reverse();
            }
            shell.face(skirt, TIMBER);
            let rail = [
                at(s0, edge, y0 + 1.0),
                at(s1, edge, y1 + 1.0),
                at(s1, edge, y1 + 1.2),
                at(s0, edge, y0 + 1.2),
            ];
            shell.face(rail, TIMBER);
            shell.face([rail[1], rail[0], rail[3], rail[2]], TIMBER);
            if i % 2 == 0 {
                shell.stand(
                    at(s0, edge, -1.0),
                    Vec3::new(0.35, 1.0 + y0 + 1.2, 0.35),
                    TIMBER,
                );
            }
        }
    }
    shell.mesh()
}

/// Soft dirt strips draped over the ground.
pub fn lanes(valley: &Valley, built: usize) -> Mesh {
    const STEP: f32 = 7.0;
    const LIFT: f32 = 0.11;
    let ground = |p: Vec2, lift: f32| space::ground(valley, p.to_array()) + Vec3::Y * lift;
    let mut s = Shell::default();
    for (n, track) in plan::tracks(valley, built).iter().enumerate() {
        let (from, to) = (Vec2::from(track.from), Vec2::from(track.to));
        let length = from.distance(to);
        if length < 0.5 {
            continue;
        }
        let side = (to - from).perp() / length;
        let steps = (length / STEP).ceil() as u32;
        // A gentle wander, none at the ends so that tracks meet.
        let sway = (length * 0.04).min(1.2) * if n % 2 == 0 { 1.0 } else { -1.0 };
        let point = |i: u32| {
            let t = i as f32 / steps as f32;
            from.lerp(to, t) + side * sway * (t * std::f32::consts::PI).sin()
        };
        // Tracks on top of one another must not fight for the same depth.
        let lift = LIFT + (n % 5) as f32 * 0.004;
        let half = side * track.width * 0.5;
        for i in 0..steps {
            let (a, b) = (point(i), point(i + 1));
            s.face(
                [
                    ground(a - half, lift),
                    ground(b - half, lift),
                    ground(b + half, lift),
                    ground(a + half, lift),
                ],
                DIRT,
            );
        }
        // Round off the joint.
        let r = track.width * 0.55;
        let rim = |k: u32| {
            ground(
                to + Vec2::from_angle(k as f32 / 8.0 * TAU) * r,
                lift + 0.002,
            )
        };
        for k in 0..8 {
            s.face([ground(to, lift + 0.002), rim(k), rim(k + 1)], DIRT);
        }
    }
    s.mesh()
}
