//! The clutter of a working village: barrels, crates, wood stacks, hay,
//! benches, troughs, vegetable beds, paling fences, carts and weeds. One mesh
//! each, shared by every place it stands.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::prelude::*;

use super::mesh::{Shell, Surf, hash, noise};
use super::{desert, snow, woods};
use crate::scans::Scan;

/// Length of one fence panel.
pub const PANEL_M: f32 = 1.8;

const WOOD: Surf = Surf::new(Scan::Planks, 1.6, [2.1, 1.8, 1.45]);
const GREY_WOOD: Surf = Surf::new(Scan::Planks, 1.6, [2.3, 2.25, 2.1]);
const HOOP: Surf = Surf::new(Scan::Planks, 1.0, [0.35, 0.3, 0.28]);
const BARK: Surf = Surf::new(Scan::Bark, 0.9, [1.2, 1.15, 1.1]);
const CUT: Surf = Surf::new(Scan::Clay, 0.6, [1.7, 1.9, 2.1]);
const HAY: Surf = Surf::new(Scan::Thatch, 0.9, [2.9, 2.4, 1.3]);
const SOIL: Surf = Surf::new(Scan::Chips, 1.2, [0.9, 0.95, 1.2]);
const LEAF: Surf = Surf::new(Scan::Thatch, 0.7, [0.7, 1.6, 0.45]);
const WEED: Surf = Surf::new(Scan::Thatch, 0.7, [1.3, 1.65, 0.6]);
const DRY_WEED: Surf = Surf::new(Scan::Thatch, 0.7, [2.2, 1.9, 1.0]);
const SACK: Surf = Surf::new(Scan::Clay, 0.6, [2.3, 2.9, 3.6]);
const WATER: Surf = Surf::new(Scan::Clay, 2.0, [0.12, 0.2, 0.25]);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Prop {
    Barrel,
    Crate,
    Woodstack,
    Haycock,
    Bench,
    Trough,
    VegBed,
    Fence,
    BrokenFence,
    Weeds,
    Sacks,
    ChoppingBlock,
    // The oasis.
    MudWall,
    BrokenMudWall,
    Jars,
    PalmShade,
    Brush,
    Drift,
    // The clearing.
    RailFence,
    BrokenRailFence,
    Stump,
    // Below the fells.
    StoneWall,
    BrokenStoneWall,
    FishRack,
    Boat,
    PeatStack,
}

impl Prop {
    /// Radius of the ground it covers.
    pub fn radius(self) -> f32 {
        match self {
            Self::Barrel | Self::Crate | Self::ChoppingBlock => 0.4,
            Self::Sacks | Self::Weeds => 0.6,
            Self::Bench | Self::Fence | Self::BrokenFence => PANEL_M * 0.5,
            Self::Woodstack | Self::Trough => 1.1,
            Self::Haycock => 1.3,
            Self::VegBed => 1.5,
            Self::MudWall | Self::BrokenMudWall => PANEL_M * 0.5,
            Self::RailFence | Self::BrokenRailFence => PANEL_M * 0.5,
            Self::StoneWall | Self::BrokenStoneWall => PANEL_M * 0.5,
            Self::Jars => 0.6,
            Self::Stump | Self::Brush | Self::Drift => 0.9,
            Self::PeatStack => 1.0,
            Self::PalmShade => 1.6,
            Self::FishRack => 1.7,
            Self::Boat => 1.5,
        }
    }

    /// Whether it draws the bounds of a plot, and so is seen from farther off.
    pub fn bounds(self) -> bool {
        matches!(
            self,
            Self::Fence
                | Self::BrokenFence
                | Self::MudWall
                | Self::BrokenMudWall
                | Self::RailFence
                | Self::BrokenRailFence
                | Self::StoneWall
                | Self::BrokenStoneWall
        )
    }

    pub fn shell(self) -> Shell {
        let mut s = Shell::default();
        match self {
            Self::Barrel => barrel(&mut s, Vec3::ZERO),
            Self::Crate => crate_box(&mut s, Vec3::ZERO, 0.62),
            Self::Woodstack => woodstack(&mut s, Vec3::ZERO, 2.1),
            Self::Haycock => haycock(&mut s),
            Self::Bench => bench(&mut s),
            Self::Trough => trough(&mut s),
            Self::VegBed => veg_bed(&mut s),
            Self::Fence => fence(&mut s, false),
            Self::BrokenFence => fence(&mut s, true),
            Self::Weeds => weeds(&mut s),
            Self::Sacks => sacks(&mut s),
            Self::ChoppingBlock => chopping_block(&mut s),
            Self::MudWall => desert::mud_wall(&mut s, false),
            Self::BrokenMudWall => desert::mud_wall(&mut s, true),
            Self::Jars => desert::jars(&mut s),
            Self::PalmShade => desert::palm_shade(&mut s),
            Self::Brush => desert::brush(&mut s),
            Self::Drift => desert::drift(&mut s),
            Self::RailFence => woods::rail_fence(&mut s, false),
            Self::BrokenRailFence => woods::rail_fence(&mut s, true),
            Self::Stump => woods::stump(&mut s),
            Self::StoneWall => snow::stone_wall(&mut s, false),
            Self::BrokenStoneWall => snow::stone_wall(&mut s, true),
            Self::FishRack => snow::fish_rack(&mut s),
            Self::Boat => snow::boat(&mut s),
            Self::PeatStack => snow::peat_stack(&mut s),
        }
        s
    }
}

pub fn barrel(s: &mut Shell, foot: Vec3) {
    let belly = [
        (0.27, 0.0),
        (0.33, 0.2),
        (0.35, 0.42),
        (0.33, 0.64),
        (0.27, 0.84),
    ];
    s.lathe(foot, &belly, 12, WOOD);
    s.lathe(
        foot,
        &[(0.27, 0.84), (0.245, 0.84), (0.0, 0.8)],
        12,
        WOOD.shade(0.7),
    );
    for (y, r) in [(0.07, 0.293), (0.24, 0.336), (0.58, 0.342), (0.75, 0.305)] {
        s.lathe(
            foot,
            &[(r, y), (r + 0.008, y + 0.03), (r - 0.006, y + 0.06)],
            12,
            HOOP,
        );
    }
}

pub fn crate_box(s: &mut Shell, foot: Vec3, size: f32) {
    let h = size * 0.5;
    s.cuboid(
        foot + Vec3::Y * h,
        Vec3::splat(size - 0.04),
        Quat::IDENTITY,
        WOOD.shade(0.6),
    );
    for y in [0.06, size * 0.5, size - 0.06] {
        for (dx, dz, w, d) in [
            (0.0, h, size, 0.03),
            (0.0, -h, size, 0.03),
            (h, 0.0, 0.03, size),
            (-h, 0.0, 0.03, size),
        ] {
            s.cuboid(
                foot + Vec3::new(dx, y, dz),
                Vec3::new(w, 0.12, d),
                Quat::IDENTITY,
                WOOD,
            );
        }
    }
}

/// A round log with pale cut ends, lying from `a` to `b`.
pub fn log(s: &mut Shell, a: Vec3, b: Vec3, r: f32) {
    let along = b - a;
    let long = along.length();
    let mut piece = Shell::default();
    piece.lathe(Vec3::ZERO, &[(r, 0.0), (r * 0.94, long)], 7, BARK);
    piece.lathe(Vec3::ZERO, &[(0.0, -0.001), (r, 0.0)], 7, CUT);
    piece.lathe(Vec3::ZERO, &[(r * 0.94, long), (0.0, long + 0.001)], 7, CUT);
    let turn = Quat::from_rotation_arc(Vec3::Y, along / long.max(1e-3));
    s.place(&piece, Transform::from_translation(a).with_rotation(turn));
}

/// Split logs stacked between two stakes, their ends to the front.
pub fn woodstack(s: &mut Shell, foot: Vec3, long: f32) {
    for row in 0..5 {
        // Seen from the front, the ends make the stack.
        let y = 0.1 + row as f32 * 0.17;
        let n = (long / 0.19) as usize - row % 2;
        for k in 0..n {
            let x = -long * 0.5 + 0.1 + 0.19 * k as f32 + 0.095 * (row % 2) as f32;
            let r = 0.082 + 0.025 * hash(k as i32, row as i32);
            let slip = 0.09 * hash(k as i32 + 40, row as i32);
            let at = foot + Vec3::new(x, y, 0.0);
            log(
                s,
                at - Vec3::Z * (0.34 - slip),
                at + Vec3::Z * (0.3 + slip),
                r,
            );
        }
    }
    for x in [-long * 0.5 - 0.06, long * 0.5 + 0.06] {
        log(
            s,
            foot + Vec3::new(x, -0.3, 0.0),
            foot + Vec3::new(x, 1.05, 0.0),
            0.06,
        );
    }
    // A rough lid of boards against the rain.
    s.cuboid(
        foot + Vec3::new(0.0, 1.04, 0.0),
        Vec3::new(long + 0.3, 0.04, 0.85),
        Quat::from_rotation_x(0.14),
        GREY_WOOD.shade(0.7),
    );
}

fn haycock(s: &mut Shell) {
    const SIDES: usize = 14;
    let rings = [
        (1.05, -0.1),
        (1.2, 0.35),
        (1.08, 0.85),
        (0.75, 1.35),
        (0.36, 1.75),
        (0.02, 1.98),
    ];
    s.sheet(
        (SIDES, rings.len() - 1),
        HAY,
        |i, j| {
            let a = (i % SIDES) as f32 / SIDES as f32 * TAU;
            let (r, y) = rings[j];
            let r = r * (1.0 + 0.12 * noise(a * 2.2, y * 2.4));
            let shade = 0.75 + 0.25 * (y / 2.0) + 0.15 * noise(a * 5.0, y * 3.0);
            (Vec3::new(a.cos() * r, y, -a.sin() * r), Vec3::splat(shade))
        },
        |_, _| false,
    );
    log(
        s,
        Vec3::new(0.0, 1.7, 0.0),
        Vec3::new(0.05, 2.35, 0.03),
        0.04,
    );
}

fn bench(s: &mut Shell) {
    for (z, lift) in [(-0.09, 0.0), (0.09, 0.006)] {
        s.block(
            Vec3::new(-0.75, 0.42, z - 0.085),
            Vec3::new(0.75, 0.47 + lift, z + 0.085),
            GREY_WOOD,
        );
    }
    for x in [-0.55, 0.55] {
        s.block(
            Vec3::new(x - 0.05, -0.1, -0.15),
            Vec3::new(x + 0.05, 0.42, 0.15),
            WOOD,
        );
    }
}

fn trough(s: &mut Shell) {
    let wood = GREY_WOOD.shade(0.7);
    for z in [-0.27, 0.27] {
        s.block(
            Vec3::new(-0.95, 0.18, z - 0.035),
            Vec3::new(0.95, 0.56, z + 0.035),
            wood,
        );
    }
    for x in [-0.95, 0.95] {
        s.block(
            Vec3::new(x - 0.035, 0.18, -0.3),
            Vec3::new(x + 0.035, 0.6, 0.3),
            wood,
        );
    }
    s.block(
        Vec3::new(-0.93, 0.18, -0.25),
        Vec3::new(0.93, 0.46, 0.25),
        WATER,
    );
    for x in [-0.65, 0.65] {
        s.block(
            Vec3::new(x - 0.08, -0.15, -0.33),
            Vec3::new(x + 0.08, 0.2, 0.33),
            wood,
        );
    }
}

/// A tuft of blades, or a rosette of leaves when `broad`.
pub(super) fn tuft(
    s: &mut Shell,
    at: Vec3,
    tall: f32,
    spread: f32,
    blades: i32,
    broad: f32,
    surf: Surf,
    seed: i32,
) {
    for k in 0..blades {
        let r = |n| hash(seed * 61 + k, n);
        let a = r(1) * TAU;
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let side = out.cross(Vec3::Y) * broad * (0.6 + r(2));
        let root = at + out * spread * r(3);
        let mid = root + out * tall * 0.25 * r(4) + Vec3::Y * tall * (0.45 + 0.3 * r(5));
        let tip = mid + out * tall * (0.2 + 0.4 * r(6)) + Vec3::Y * tall * (0.45 * r(7) - 0.1);
        let shade = surf.shade(0.75 + 0.5 * r(8));
        s.leaf(
            [root - side, root + side, mid + side * 0.7, mid - side * 0.7],
            shade,
        );
        s.leaf([mid - side * 0.7, mid + side * 0.7, tip], shade.shade(1.15));
    }
}

fn weeds(s: &mut Shell) {
    for k in 0..7 {
        let r = |n| hash(k, n) - 0.5;
        let at = Vec3::new(r(20) * 1.1, -0.05, r(21) * 1.1);
        let surf = if k % 3 == 0 { DRY_WEED } else { WEED };
        let tall = 0.55 + 0.7 * hash(k, 22);
        tuft(s, at, tall, 0.2, 13, 0.045, surf, k);
    }
    // Docks and nettles among the grass.
    tuft(
        s,
        Vec3::new(0.15, 0.0, 0.2),
        0.45,
        0.2,
        14,
        0.09,
        LEAF.shade(0.8),
        31,
    );
}

/// A dug bed with rows of cabbages and leeks.
fn veg_bed(s: &mut Shell) {
    s.block(
        Vec3::new(-1.35, -0.3, -0.95),
        Vec3::new(1.35, 0.07, 0.95),
        SOIL,
    );
    for row in 0..4 {
        let z = -0.68 + 0.45 * row as f32;
        let ridge = Vec3::new(2.45, 0.1, 0.22);
        s.cuboid(
            Vec3::new(0.0, 0.07, z),
            ridge,
            Quat::IDENTITY,
            SOIL.shade(0.8),
        );
        for k in 0..7 {
            let jitter = hash(k, row) - 0.5;
            let at = Vec3::new(
                -1.08 + 0.36 * k as f32 + jitter * 0.1,
                0.1,
                z + jitter * 0.07,
            );
            if row < 2 {
                tuft(
                    s,
                    at,
                    0.2,
                    0.03,
                    6,
                    0.085,
                    LEAF.shade(0.9 + 0.3 * jitter),
                    k + row * 9,
                );
            } else {
                tuft(
                    s,
                    at,
                    0.3,
                    0.02,
                    4,
                    0.02,
                    LEAF.mul(Vec3::new(1.0, 1.0, 1.4)),
                    k + row * 9,
                );
            }
        }
    }
}

/// A panel of split palings along x, a post at its left end.
fn fence(s: &mut Shell, broken: bool) {
    let half = PANEL_M * 0.5;
    log(
        s,
        Vec3::new(-half, -0.4, 0.0),
        Vec3::new(-half + 0.02, 1.1, 0.01),
        0.065,
    );
    for (y, sag) in [(0.35, 0.02), (0.82, -0.03)] {
        let drop = if broken && y > 0.5 { 0.55 } else { 0.0 };
        s.beam(
            Vec3::new(-half, y + sag, 0.04),
            Vec3::new(half, y - sag - drop, 0.04),
            0.09,
            0.035,
            Vec3::Z,
            GREY_WOOD.shade(0.75),
        );
    }
    let n = 10;
    for k in 0..n {
        if broken && hash(k, 77) > 0.55 {
            continue;
        }
        let x = -half + PANEL_M * (k as f32 + 0.6) / n as f32;
        let high = 0.95 + 0.16 * hash(k, 70);
        let lean = 0.05 * (hash(k, 71) - 0.5)
            + if broken {
                0.3 * (hash(k, 72) - 0.5)
            } else {
                0.0
            };
        let shade = 0.7 + 0.45 * hash(k, 73);
        s.beam(
            Vec3::new(x, -0.15, 0.075),
            Vec3::new(x + lean, high, 0.075),
            0.085,
            0.025,
            Vec3::Z,
            GREY_WOOD.shade(shade),
        );
    }
}

fn sacks(s: &mut Shell) {
    for (x, z, tall, turn) in [
        (-0.22, 0.0, 0.66, 0.2),
        (0.24, 0.08, 0.58, -0.5),
        (0.04, -0.3, 0.5, 1.3),
    ] {
        let belly = [
            (0.2, 0.0),
            (0.25, tall * 0.35),
            (0.21, tall * 0.7),
            (0.06, tall * 0.9),
            (0.1, tall),
            (0.0, tall),
        ];
        s.lathe(
            Vec3::new(x, 0.0, z),
            &belly,
            8,
            SACK.shade(0.9 + 0.2 * turn * turn / 2.0),
        );
    }
}

fn chopping_block(s: &mut Shell) {
    log(s, Vec3::new(0.0, -0.1, 0.0), Vec3::new(0.0, 0.5, 0.0), 0.28);
    // The axe left in it.
    s.beam(
        Vec3::new(0.02, 0.52, 0.0),
        Vec3::new(0.45, 0.95, 0.1),
        0.045,
        0.035,
        Vec3::Z,
        WOOD,
    );
    s.cuboid(
        Vec3::new(0.02, 0.55, 0.0),
        Vec3::new(0.09, 0.14, 0.035),
        Quat::from_rotation_z(-0.75),
        HOOP,
    );
    for k in 0..5 {
        let r = |n| hash(k, n) - 0.5;
        let at = Vec3::new(r(31) * 1.4, 0.05, 0.35 + r(32) * 0.5);
        let dir = Quat::from_rotation_y(r(33) * 6.0) * Vec3::X * 0.18;
        log(s, at - dir, at + dir, 0.06);
    }
}

/// A two-wheeled farm cart, its shafts resting on the ground towards +x.
pub fn cart(s: &mut Shell) {
    let axle = Vec3::new(0.0, 0.62, 0.0);
    for z in [-0.82, 0.82] {
        let hub = axle + Vec3::Z * z;
        let rim = |k: usize| {
            let a = k as f32 / 14.0 * TAU;
            hub + Vec3::new(a.cos(), a.sin(), 0.0) * 0.6
        };
        for k in 0..14 {
            s.beam(rim(k), rim(k + 1), 0.09, 0.08, Vec3::Z, WOOD.shade(0.7));
        }
        for k in 0..7 {
            s.beam(rim(k), rim(k + 7), 0.05, 0.04, Vec3::Z, WOOD);
        }
        s.cuboid(
            hub,
            Vec3::new(0.2, 0.2, 0.2),
            Quat::from_rotation_z(FRAC_PI_2 * 0.5),
            HOOP,
        );
    }
    log(s, axle - Vec3::Z * 0.9, axle + Vec3::Z * 0.9, 0.07);
    s.block(
        Vec3::new(-1.1, 0.74, -0.6),
        Vec3::new(1.0, 0.8, 0.6),
        GREY_WOOD.shade(0.8),
    );
    for z in [-0.62, 0.62] {
        for y in [0.93, 1.12] {
            s.block(
                Vec3::new(-1.1, y - 0.06, z - 0.025),
                Vec3::new(1.0, y + 0.06, z + 0.025),
                WOOD,
            );
        }
        for x in [-1.05, 0.0, 0.95] {
            s.block(
                Vec3::new(x - 0.04, 0.72, z - 0.045),
                Vec3::new(x + 0.04, 1.2, z + 0.045),
                WOOD,
            );
        }
        s.beam(
            Vec3::new(0.8, 0.74, z * 0.8),
            Vec3::new(2.5, 0.06, z * 0.6),
            0.09,
            0.09,
            Vec3::Z,
            WOOD,
        );
    }
}
