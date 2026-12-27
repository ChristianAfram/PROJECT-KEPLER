//! The clutter of a working village: barrels, crates, wood stacks, hay,
//! benches, troughs, paling fences, carts and weeds. One mesh each, shared by
//! every place it stands. Gardens, washing and the tools of the trades are in
//! [`tools`].

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::prelude::*;

use super::mesh::{Shell, Surf, hash, noise};
use super::tools::{self, Garden};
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
const LEAF: Surf = Surf::new(Scan::Thatch, 0.7, [0.7, 1.6, 0.45]);
const WEED: Surf = Surf::new(Scan::Thatch, 0.7, [1.3, 1.65, 0.6]);
const DRY_WEED: Surf = Surf::new(Scan::Thatch, 0.7, [2.2, 1.9, 1.0]);
const RUST: Surf = Surf::new(Scan::Thatch, 0.7, [1.5, 0.75, 0.4]);
const BLOSSOM: Surf = Surf::new(Scan::Clay, 0.6, [2.4, 2.9, 3.4]);
const CUT_STONE: Surf = Surf::new(Scan::OldStone, 2.4, [1.15, 1.12, 1.05]);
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
    // On the square, see `square`.
    Stall,
    StoneTrough,
    Kerb,
    Sacks,
    ChoppingBlock,
    // Of every yard, see `tools`.
    Gate,
    Hedge,
    DungHeap,
    Washing,
    Sheets,
    Skeps,
    Plough,
    Tools,
    Handcart,
    Cart,
    Sawhorse,
    Workbench,
    HideFrame,
    Nets,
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
            Self::Woodstack | Self::Trough | Self::StoneTrough => 1.1,
            Self::Stall => 1.5,
            Self::Kerb => 0.2,
            Self::Haycock => 1.3,
            Self::VegBed => 1.6,
            // It hangs at the edge of the path, on purpose.
            Self::Gate => 0.2,
            Self::Hedge => PANEL_M * 0.5,
            Self::DungHeap => 1.4,
            Self::Washing | Self::Sheets => 2.2,
            Self::Skeps | Self::Workbench | Self::HideFrame => 1.0,
            Self::Tools => 0.4,
            Self::Sawhorse => 1.1,
            Self::Plough | Self::Handcart => 1.4,
            Self::Cart => 1.9,
            Self::Nets => 1.6,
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
                | Self::Hedge
        )
    }

    /// Where it has dissolved with distance, metres: bounds last, then what is as
    /// tall as a man, and last what lies about.
    pub fn end_m(self) -> (f32, f32) {
        match self {
            _ if self.bounds() => (380.0, 430.0),
            Self::Haycock
            | Self::PalmShade
            | Self::Boat
            | Self::Cart
            | Self::FishRack
            | Self::Stall => (260.0, 300.0),
            Self::Washing | Self::Sheets | Self::Woodstack | Self::PeatStack => (220.0, 250.0),
            _ => (120.0, 145.0),
        }
    }

    /// Radius of the ground that people wear bare about it, if they do.
    pub fn wears(self) -> Option<f32> {
        match self {
            Self::DungHeap | Self::Cart => Some(1.9),
            Self::Woodstack | Self::PeatStack | Self::Trough | Self::Sawhorse => Some(1.6),
            Self::ChoppingBlock | Self::Workbench | Self::HideFrame | Self::Nets => Some(1.4),
            Self::Washing | Self::Sheets | Self::FishRack | Self::Haycock => Some(1.1),
            _ => None,
        }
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
            Self::Stall => stall(&mut s),
            Self::StoneTrough => stone_trough(&mut s),
            Self::Kerb => kerb(&mut s),
            Self::VegBed => tools::garden(&mut s, Garden::Ripe),
            Self::Fence => fence(&mut s, false),
            Self::BrokenFence => fence(&mut s, true),
            Self::Weeds => weeds(&mut s),
            Self::Sacks => sacks(&mut s),
            Self::ChoppingBlock => chopping_block(&mut s),
            Self::Gate => tools::gate(&mut s),
            Self::Hedge => tools::hedge(&mut s),
            Self::DungHeap => tools::dung_heap(&mut s),
            Self::Washing => tools::washing(&mut s),
            Self::Sheets => tools::sheets(&mut s),
            Self::Skeps => tools::skeps(&mut s),
            Self::Plough => tools::plough(&mut s),
            Self::Tools => tools::tools(&mut s),
            Self::Handcart => tools::handcart(&mut s),
            Self::Cart => cart(&mut s),
            Self::Sawhorse => tools::sawhorse(&mut s),
            Self::Workbench => tools::workbench(&mut s),
            Self::HideFrame => tools::hide_frame(&mut s),
            Self::Nets => tools::nets(&mut s),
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

/// A board on trestles under a cloth, with whatever there is to sell on it. The
/// buyer stands before +z.
fn stall(s: &mut Shell) {
    let (x, front, back) = (1.15, 0.55, -0.6);
    for (px, pz, high) in [
        (-x, front, 1.95),
        (x, front, 2.0),
        (-x, back, 2.3),
        (x, back, 2.25),
    ] {
        log(
            s,
            Vec3::new(px, -0.3, pz),
            Vec3::new(px * 0.98, high, pz),
            0.035,
        );
    }
    for (z, lift) in [(0.14, 0.0), (0.36, 0.008), (0.58, -0.004)] {
        s.block(
            Vec3::new(-x - 0.12, 0.80 + lift, z - 0.105),
            Vec3::new(x + 0.12, 0.84 + lift, z + 0.105),
            GREY_WOOD,
        );
    }
    for px in [-0.8, 0.8] {
        s.block(
            Vec3::new(px - 0.04, -0.1, 0.1),
            Vec3::new(px + 0.04, 0.8, 0.55),
            WOOD.shade(0.8),
        );
    }
    // The cloth hangs between its poles and over the front.
    const ACROSS: usize = 8;
    let cloth = |i: usize, j: usize, under: f32| {
        let u = i as f32 / ACROSS as f32;
        let (z, y) = [
            (back - 0.1, 2.27),
            (0.0, 2.04),
            (front + 0.15, 1.95),
            (front + 0.2, 1.72),
        ][j];
        let sag = 0.13 * (u * PI).sin() + 0.02 * noise(u * 6.0, z * 4.0);
        let hem = if j == 3 { 0.05 * (u * 19.0).sin() } else { 0.0 };
        Vec3::new((u - 0.5) * 2.0 * (x + 0.1), y - sag + hem - under, z)
    };
    let dyed = |i: usize| {
        if i.is_multiple_of(2) {
            Vec3::ONE
        } else {
            Vec3::new(0.95, 0.52, 0.36)
        }
    };
    s.sheet(
        (ACROSS, 3),
        SACK,
        |i, j| (cloth(i, 3 - j, 0.0), dyed(i)),
        |_, _| false,
    );
    s.sheet(
        (ACROSS, 3),
        SACK.shade(0.6),
        |i, j| (cloth(i, j, 0.012), dyed(i)),
        |_, _| false,
    );
    // Two sacks, a crate and some heads of cabbage.
    let mut goods = Shell::default();
    crate_box(&mut goods, Vec3::new(-0.75, 0.84, 0.3), 0.34);
    for (px, pz, r) in [(-0.2, 0.3, 0.13), (0.08, 0.42, 0.12), (0.02, 0.2, 0.12)] {
        let foot = Vec3::new(px, 0.84, pz);
        goods.lathe(
            foot,
            &[
                (r * 0.6, 0.0),
                (r, r * 0.7),
                (r * 0.7, r * 1.5),
                (0.0, r * 1.7),
            ],
            7,
            LEAF,
        );
    }
    for (px, r) in [(0.55, 0.17), (0.92, 0.15)] {
        let foot = Vec3::new(px, 0.84, 0.32);
        goods.lathe(
            foot,
            &[(r, 0.0), (r * 1.1, 0.14), (r * 0.8, 0.28), (0.05, 0.33)],
            8,
            SACK.shade(0.85),
        );
    }
    s.place(&goods, Transform::IDENTITY);
    crate_box(s, Vec3::new(0.7, 0.0, -0.35), 0.45);
}

/// Cut from one block, its rim worn down where the animals drink.
fn stone_trough(s: &mut Shell) {
    let (x, z, wall) = (0.95, 0.36, 0.09);
    for side in [-1.0f32, 1.0] {
        s.block(
            Vec3::new(-x, -0.2, side * (z - 0.5 * wall) - 0.5 * wall),
            Vec3::new(x, 0.52 + 0.02 * side, side * (z - 0.5 * wall) + 0.5 * wall),
            CUT_STONE,
        );
        s.block(
            Vec3::new(side * (x - 0.5 * wall) - 0.5 * wall, -0.2, -z + wall),
            Vec3::new(side * (x - 0.5 * wall) + 0.5 * wall, 0.49, z - wall),
            CUT_STONE.shade(0.94),
        );
    }
    s.block(
        Vec3::new(-x + wall, 0.0, -z + wall),
        Vec3::new(x - wall, 0.44, z - wall),
        WATER,
    );
}

/// Four stones on edge, sunk and tilted by the wheels of years, one half gone.
fn kerb(s: &mut Shell) {
    let mut x = -super::square::KERB_M * 0.5;
    for k in 0..4 {
        let long = 0.30 + 0.13 * hash(k, 91);
        let high = [0.13, 0.10, 0.03, 0.12][k as usize];
        s.cuboid(
            Vec3::new(
                x + long * 0.5,
                high * 0.5 - 0.09,
                0.05 * (hash(k, 92) - 0.5),
            ),
            Vec3::new(long - 0.02, high + 0.18, 0.17 + 0.05 * hash(k, 93)),
            Quat::from_rotation_z(0.10 * (hash(k, 94) - 0.5))
                * Quat::from_rotation_x(0.22 * (hash(k, 95) - 0.5))
                * Quat::from_rotation_y(0.14 * (hash(k, 96) - 0.5)),
            CUT_STONE.shade(0.8 + 0.35 * hash(k, 97)),
        );
        x += long;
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
    let first = s.vertices();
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
    s.lift_since(first);
}

fn weeds(s: &mut Shell) {
    for k in 0..6 {
        let r = |n| hash(k, n) - 0.5;
        let at = Vec3::new(r(20) * 1.2, -0.05, r(21) * 1.2);
        let surf = if k % 3 == 0 { DRY_WEED } else { WEED };
        let tall = 0.35 + 0.75 * hash(k, 22).powi(2);
        drooping(s, at, tall, 9, 0.022 + 0.012 * hash(k, 23), surf, k);
    }
    // Docks and nettles among the grass.
    let dock = Vec3::new(0.15, 0.0, 0.2);
    tuft(s, dock, 0.42, 0.2, 9, 0.085, LEAF.shade(0.8), 31);
    tuft(s, dock + Vec3::Y * 0.3, 0.55, 0.05, 3, 0.03, RUST, 35);
    for (k, at) in [
        (0, Vec3::new(-0.4, 0.0, 0.3)),
        (1, Vec3::new(0.35, 0.0, -0.35)),
    ] {
        umbel(s, at, 0.75 + 0.3 * hash(k, 24), k);
    }
}

/// Grass that has grown long and hangs over: each blade in three pieces, the last
/// of them bent down.
fn drooping(s: &mut Shell, at: Vec3, tall: f32, blades: i32, broad: f32, surf: Surf, seed: i32) {
    let first = s.vertices();
    for k in 0..blades {
        let r = |n| hash(seed * 73 + k, n);
        let a = r(1) * TAU;
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let side = out.cross(Vec3::Y) * broad * (0.6 + r(2));
        let long = tall * (0.55 + 0.6 * r(3));
        let hangs = 0.25 + 0.75 * r(4);
        let root = at + out * 0.16 * r(5);
        let low = root + (out * 0.14 * hangs + Vec3::Y * 0.5) * long;
        let high = low + (out * 0.34 * hangs + Vec3::Y * (0.42 - 0.22 * hangs)) * long;
        let tip = high + (out * 0.34 * hangs + Vec3::Y * (0.24 - 0.5 * hangs)) * long;
        let shade = surf.shade(0.7 + 0.6 * r(6));
        s.leaf(
            [root - side, root + side, low + side, low - side],
            shade.shade(0.7),
        );
        s.leaf(
            [low - side, low + side, high + side * 0.7, high - side * 0.7],
            shade,
        );
        s.leaf(
            [high - side * 0.7, high + side * 0.7, tip],
            shade.shade(1.2),
        );
    }
    s.lift_since(first);
}

/// Cow parsley: a bent stalk that carries small flat plates of white.
fn umbel(s: &mut Shell, foot: Vec3, tall: f32, seed: i32) {
    let first = s.vertices();
    let r = |n| hash(seed, n + 400);
    let top = foot + Vec3::new((r(1) - 0.5) * 0.4, tall, (r(2) - 0.5) * 0.4);
    let side = Vec3::X * 0.008;
    s.leaf([foot - side, foot + side, top], WEED);
    for k in 0..5 {
        let a = k as f32 * 2.4 + r(3);
        let away = 0.035 + 0.075 * (k % 3) as f32 * 0.5;
        let at = top + Vec3::new(a.cos() * away, 0.03 * r(k + 5), a.sin() * away);
        let (x, z) = (Vec3::X * 0.035, Vec3::Z * 0.035);
        s.leaf(
            [at - x, at + z, at + x, at - z],
            BLOSSOM.shade(0.8 + 0.4 * r(k + 9)),
        );
        s.leaf([foot.lerp(top, 0.8), at, at + side], WEED);
    }
    s.lift_since(first);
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

// What goes on the road, see `crate::road`. A handcart is pulled from between
// its shafts towards +x, its axle above the origin.

/// Height of a handcart's axle and reach of its wheels, metres.
pub const WHEEL_M: f32 = 0.5;
/// How far before the axle whoever pulls it walks, metres.
pub const SHAFT_M: f32 = 1.75;
/// How far a wheel stands from the middle of the cart, metres.
const WHEEL_OUT_M: f32 = 0.66;

const IRON: Surf = Surf::new(Scan::Planks, 1.0, [0.22, 0.2, 0.19]);
const BURLAP: Surf = Surf::new(Scan::Thatch, 0.45, [1.55, 1.45, 1.2]);
const BLANKET: Surf = Surf::new(Scan::Thatch, 0.3, [0.75, 0.55, 0.45]);
const CORD: Surf = Surf::new(Scan::Planks, 0.5, [0.45, 0.36, 0.26]);

/// Both wheels and the axle, to turn about the z axis.
pub fn handcart_wheels() -> Shell {
    let mut s = Shell::default();
    for z in [-WHEEL_OUT_M, WHEEL_OUT_M] {
        let hub = Vec3::Z * z;
        let rim = |k: usize, r: f32| {
            let a = k as f32 / 16.0 * TAU;
            hub + Vec3::new(a.cos(), a.sin(), 0.0) * r
        };
        for k in 0..16 {
            let felloe = WOOD.shade(0.5 + 0.12 * hash(k as i32, 3));
            s.beam(
                rim(k, 0.455),
                rim(k + 1, 0.455),
                0.065,
                0.06,
                Vec3::Z,
                felloe,
            );
            s.beam(
                rim(k, 0.495),
                rim(k + 1, 0.495),
                0.016,
                0.062,
                Vec3::Z,
                IRON,
            );
        }
        for k in 0..6 {
            let spoke = k as f32 / 6.0 * TAU;
            let out = hub + Vec3::new(spoke.cos(), spoke.sin(), 0.0) * 0.44;
            s.beam(hub, out, 0.04, 0.032, Vec3::Z, WOOD.shade(0.7));
        }
        let half = Vec3::Z * 0.09;
        log(&mut s, hub - half, hub + half, 0.085);
    }
    log(&mut s, Vec3::Z * -WHEEL_OUT_M, Vec3::Z * WHEEL_OUT_M, 0.035);
    s
}

/// The bed, sides and shafts.
pub fn handcart() -> Shell {
    let mut s = Shell::default();
    let plank = |k: i32| GREY_WOOD.shade(0.55 + 0.2 * hash(k, 11));
    for k in 0..6 {
        let z = -0.475 + 0.19 * k as f32;
        s.block(
            Vec3::new(-0.72, 0.58, z - 0.088),
            Vec3::new(0.62, 0.62, z + 0.088),
            plank(k),
        );
    }
    for z in [-0.52, 0.52] {
        for (k, y) in [0.7, 0.86].into_iter().enumerate() {
            s.block(
                Vec3::new(-0.72, y - 0.06, z - 0.018),
                Vec3::new(0.62, y + 0.06, z + 0.018),
                plank(k as i32 + 7),
            );
        }
        for x in [-0.69, -0.05, 0.59] {
            s.block(
                Vec3::new(x - 0.028, 0.52, z - 0.034),
                Vec3::new(x + 0.028, 0.95, z + 0.034),
                WOOD.shade(0.6),
            );
        }
        s.beam(
            Vec3::new(-0.72, 0.55, z * 0.78),
            Vec3::new(0.62, 0.55, z * 0.78),
            0.07,
            0.07,
            Vec3::Z,
            WOOD.shade(0.6),
        );
        // The shafts, rising to the hands.
        s.beam(
            Vec3::new(0.5, 0.57, z * 0.78),
            Vec3::new(SHAFT_M + 0.32, 0.9, z * 0.66),
            0.055,
            0.05,
            Vec3::Z,
            WOOD.shade(0.8),
        );
    }
    for x in [-0.72, 0.62] {
        s.block(
            Vec3::new(x - 0.018, 0.62, -0.5),
            Vec3::new(x + 0.018, 0.86, 0.5),
            plank(13),
        );
    }
    // The bar that is leant into.
    log(
        &mut s,
        Vec3::new(SHAFT_M + 0.26, 0.9, -0.36),
        Vec3::new(SHAFT_M + 0.26, 0.9, 0.36),
        0.028,
    );
    s
}

/// A full sack standing or lying, its neck tied.
fn sack(s: &mut Shell, foot: Vec3, turn: Quat, size: f32, tint: f32) {
    let mut one = Shell::default();
    let belly = [
        (0.001, 0.0),
        (0.13, 0.01),
        (0.19, 0.08),
        (0.2, 0.22),
        (0.17, 0.35),
        (0.1, 0.43),
        (0.045, 0.47),
        (0.075, 0.53),
        (0.001, 0.52),
    ];
    one.lathe(Vec3::ZERO, &belly, 9, BURLAP.shade(tint));
    one.lathe(Vec3::ZERO, &[(0.052, 0.45), (0.052, 0.49)], 9, CORD);
    s.place(
        &one,
        Transform::from_translation(foot)
            .with_rotation(turn)
            .with_scale(Vec3::splat(size)),
    );
}

/// What lies in a cart that is `level` quarters full.
pub fn cart_load(level: u8) -> Shell {
    let mut s = Shell::default();
    let lying = Quat::from_rotation_z(FRAC_PI_2);
    let spots = [
        (-0.14, 0.82, -0.25),
        (-0.14, 0.82, 0.22),
        (0.45, 0.82, -0.02),
        (0.5, 0.82, -0.31),
        (0.52, 0.82, 0.3),
        (-0.05, 1.1, -0.04),
        (-0.5, 0.82, -0.02),
        (0.38, 1.08, 0.18),
    ];
    for (k, (x, y, z)) in spots.into_iter().take(2 * usize::from(level)).enumerate() {
        let k = k as i32;
        let yaw = Quat::from_rotation_y((hash(k, 5) - 0.5) * 0.7);
        let at = Vec3::new(x, y - 0.03, z);
        sack(&mut s, at, yaw * lying, 0.95, 0.8 + 0.35 * hash(k, 6));
    }
    s
}

/// What somebody of a travelling family carries on their back, about the
/// shoulder blades: a sack for kind 0, a roll of bedding under a small one for 1.
pub fn bundle(kind: usize) -> Shell {
    let mut s = Shell::default();
    if kind == 0 {
        sack(
            &mut s,
            Vec3::new(0.0, -0.27, 0.03),
            Quat::IDENTITY,
            0.95,
            0.85,
        );
    } else {
        let mut roll = Shell::default();
        let round = [
            (0.001, -0.28),
            (0.1, -0.27),
            (0.11, 0.0),
            (0.1, 0.27),
            (0.001, 0.28),
        ];
        roll.lathe(Vec3::ZERO, &round, 10, BLANKET);
        for y in [-0.17, 0.17] {
            roll.lathe(
                Vec3::ZERO,
                &[(0.113, y - 0.012), (0.113, y + 0.012)],
                10,
                CORD,
            );
        }
        let across =
            Transform::from_xyz(0.0, 0.17, 0.02).with_rotation(Quat::from_rotation_z(FRAC_PI_2));
        s.place(&roll, across);
        sack(&mut s, Vec3::new(0.0, -0.3, 0.0), Quat::IDENTITY, 0.78, 0.7);
    }
    s
}

/// A weathered post with a board that points towards +x.
pub fn signpost() -> Shell {
    let mut s = Shell::default();
    let post = GREY_WOOD.shade(0.55);
    s.cuboid(
        Vec3::new(0.0, 0.8, 0.0),
        Vec3::new(0.13, 1.9, 0.13),
        Quat::from_rotation_y(0.12),
        post,
    );
    log(
        &mut s,
        Vec3::new(0.0, 1.74, 0.0),
        Vec3::new(0.0, 1.8, 0.0),
        0.09,
    );
    let board = WOOD.shade(0.6);
    let (low, high) = (1.38, 1.58);
    for z in [0.078, 0.11] {
        let at = |x: f32, y: f32| Vec3::new(x, y, z);
        let mut face = [
            at(-0.12, low),
            at(0.68, low),
            at(0.82, 1.48),
            at(0.68, high),
            at(-0.12, high),
        ];
        if z < 0.09 {
            face.reverse();
        }
        s.face(face, board);
    }
    let edge = [
        (-0.12, low),
        (0.68, low),
        (0.82, 1.48),
        (0.68, high),
        (-0.12, high),
    ];
    for k in 0..edge.len() {
        let (a, b) = (edge[k], edge[(k + 1) % edge.len()]);
        s.face(
            [
                Vec3::new(a.0, a.1, 0.11),
                Vec3::new(a.0, a.1, 0.078),
                Vec3::new(b.0, b.1, 0.078),
                Vec3::new(b.0, b.1, 0.11),
            ],
            board.shade(0.8),
        );
    }
    // Stones that hold it up.
    for k in 0..6 {
        let angle = k as f32 / 6.0 * TAU + hash(k, 2);
        let size = 0.13 + 0.1 * hash(k, 4);
        s.cuboid(
            Vec3::new(angle.cos() * 0.17, size * 0.2, angle.sin() * 0.17),
            Vec3::new(size, size * 0.6, size * 0.8),
            Quat::from_rotation_y(angle) * Quat::from_rotation_z(0.2),
            Surf::new(Scan::OldStone, 0.8, [1.1, 1.05, 1.0]),
        );
    }
    s
}
