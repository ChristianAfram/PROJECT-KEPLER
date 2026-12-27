//! The plants themselves: a small branching generator. Each kind of tree, bush
//! or hedge is a skeleton of tapered limbs and of cards that carry a cluster of
//! leaves (`assets/foliage`), grown once from a fixed seed and meshed at three
//! levels of detail; `impostor.rs` draws the fourth from the same skeleton.
//! Those of the valley are here, those of the other homelands in `abroad.rs`.
//!
//! Vertex layout, read by `leaves.wesl`: uv 0 into the card or along the bark,
//! uv 1 = (layer, kind + a number per card), colour = tint of wood, or for
//! leaves (light reaching them, species, how many brown ones stay in winter,
//! how much the wind moves them).

use std::f32::consts::{PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

/// Layers of `scripts/foliage.py`, in its order.
pub mod layer {
    pub const OAK: [u8; 2] = [0, 1];
    pub const BEECH: [u8; 2] = [2, 3];
    pub const ASH: u8 = 4;
    pub const THORN: u8 = 5;
    pub const FIR: u8 = 6;
    pub const PINE: u8 = 7;
    pub const CLUMP_BROAD: u8 = 11;
    pub const CLUMP_CONIFER: u8 = 12;
    pub const BARK: u8 = 13;
}

/// What a vertex is, in uv 1.
pub const WOOD: f32 = 0.0;
pub const BROADLEAF: f32 = 1.0;
pub const EVERGREEN: f32 = 2.0;
pub const FRUIT: f32 = 5.0;
/// Fallen leaves under a broadleaf, shown in autumn and winter.
pub const LITTER: f32 = 6.0;
/// Patches of fallen leaves under one tree.
const LITTER_PATCHES: usize = 16;

/// Species, for the colour of the leaves (the palette is in `leaves.wesl`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Species {
    Oak,
    Beech,
    Ash,
    Thorn,
    Fir,
    Pine,
    Birch,
    Aspen,
    Willow,
    DwarfBirch,
    Bilberry,
    Juniper,
    Palm,
    /// Dead palm leaves: straw, whatever the month.
    Straw,
    Tamarisk,
    Acacia,
    DryThorn,
    Date,
}

/// Every individual that is grown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    OakA,
    OakB,
    OldOak,
    BeechA,
    BeechB,
    Ash,
    SpruceA,
    SpruceB,
    Pine,
    Hawthorn,
    Hazel,
    Scrub,
    HedgeA,
    HedgeB,
    Apple,
    Dead,
    StumpA,
    StumpB,
    OakC,
    PoplarA,
    PoplarB,
    WillowA,
    WillowB,
    SilverBirchA,
    SilverBirchB,
    // The desert.
    PalmA,
    PalmB,
    PalmTall,
    PalmYoung,
    Tamarisk,
    Acacia,
    ThornBush,
    DryBush,
    // The woods.
    SpruceTall,
    SpruceMid,
    SpruceYoung,
    PineTall,
    BirchA,
    BirchB,
    BirchYoung,
    Aspen,
    Bilberry,
    Fallen,
    // Snow.
    DwarfBirch,
    Willow,
    Juniper,
    BentBirch,
    Heath,
}

impl Variant {
    /// Small things have no far picture: they are gone before it would show.
    pub fn pictured(self) -> bool {
        !matches!(
            self,
            Self::StumpA
                | Self::StumpB
                | Self::Fallen
                | Self::Bilberry
                | Self::Heath
                | Self::DryBush
        )
    }
}

/// The plants of the valley.
pub const VARIANTS: [Variant; 26] = {
    use Variant::*;
    [
        OakA,
        OakB,
        OldOak,
        BeechA,
        BeechB,
        Ash,
        SpruceA,
        SpruceB,
        Pine,
        Hawthorn,
        Hazel,
        Scrub,
        HedgeA,
        HedgeB,
        Apple,
        Dead,
        StumpA,
        StumpB,
        OakC,
        PoplarA,
        PoplarB,
        WillowA,
        WillowB,
        SilverBirchA,
        SilverBirchB,
        Fallen,
    ]
};

/// Levels of detail that are meshes of their own.
pub const LODS: usize = 3;

/// A repeatable stream of numbers.
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9) | 1)
    }

    /// In 0..1.
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }

    pub fn within(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }

    /// A direction, evenly over the sphere.
    fn direction(&mut self) -> Vec3 {
        let y = self.within(-1.0, 1.0);
        let a = self.within(0.0, TAU);
        let r = (1.0 - y * y).sqrt();
        Vec3::new(r * a.cos(), y, r * a.sin())
    }
}

/// A limb: points from its foot to its tip with a radius at each.
pub struct Limb {
    pub path: Vec<(Vec3, f32)>,
    /// 0 trunk, 1 limb, 2 branch, 3 twig: thin ones are left out far away.
    pub order: u8,
}

/// A leaf-bearing card, from its foot along its length.
#[derive(Clone, Copy)]
pub struct Card {
    pub foot: Vec3,
    pub along: Vec3,
    /// Half its width.
    pub across: Vec3,
    /// How far its midrib is pushed out, for a card that is not flat.
    pub cup: Vec3,
    /// The crown is lit as if it swelled out from here.
    pub core: Vec3,
    pub light: f32,
    pub random: f32,
    /// How far its tip hangs below a straight line, metres.
    pub droop: f32,
    /// Another layer and species than the plant's own.
    pub other: Option<(u8, Species)>,
}

pub struct Skeleton {
    pub limbs: Vec<Limb>,
    pub cards: Vec<Card>,
    pub species: Species,
    pub kind: f32,
    /// Layers of the cards near by.
    pub leaves: [u8; 2],
    pub bark: Vec3,
    /// Share of cards that keep brown leaves in winter.
    pub retain: f32,
    /// Layer of the bark of the trunk and the main limbs.
    pub trunk_bark: u8,
    /// Every how many of its own cards the middle and the far level keep, and
    /// how much those grow; `None` leaves it to [`DETAIL`].
    pub far: Option<[(usize, f32); 2]>,
    /// Share of a card that its leaves cover, for the far picture.
    pub cover: f32,
    /// Radius of the ground its leaves fall on, metres; 0 drops none.
    pub litter: f32,
}

impl Skeleton {
    pub fn clump(&self) -> u8 {
        if self.kind == EVERGREEN {
            layer::CLUMP_CONIFER
        } else {
            layer::CLUMP_BROAD
        }
    }
}

/// A gentle curve from `a` to `b`, bowed by `lift` and shaken by `crooked`.
pub(super) fn curve(
    rng: &mut Rng,
    a: Vec3,
    b: Vec3,
    lift: Vec3,
    crooked: f32,
    steps: usize,
) -> Vec<Vec3> {
    let mid = a.lerp(b, 0.5) + lift;
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let p = a.lerp(mid, t).lerp(mid.lerp(b, t), t);
            let shake = rng.direction() * crooked * (t * PI).sin();
            p + shake
        })
        .collect()
}

pub(super) fn tapered(points: Vec<Vec3>, from: f32, to: f32, order: u8) -> Limb {
    let last = (points.len() - 1).max(1) as f32;
    let path = points
        .into_iter()
        .enumerate()
        .map(|(i, p)| (p, from + (to - from) * i as f32 / last))
        .collect();
    Limb { path, order }
}

/// A card facing about `outward`, its foot-to-tip axis leaning away from `core`.
fn card(rng: &mut Rng, at: Vec3, core: Vec3, size: f32, light: f32) -> Card {
    let out = (at - core).normalize_or(Vec3::Y);
    let face = (out + rng.direction() * 0.9 + Vec3::Y * 0.4).normalize_or(Vec3::Y);
    let lean = (out + rng.direction() * 0.8 + Vec3::Y * 0.2).normalize_or(Vec3::X);
    let along = lean
        .reject_from(face)
        .normalize_or(face.any_orthonormal_vector())
        * size;
    Card {
        foot: at - along * 0.5,
        along,
        across: along.cross(face).normalize_or(Vec3::X) * size * 0.5,
        cup: face * size * 0.14,
        core,
        light,
        random: rng.next(),
        droop: 0.0,
        other: None,
    }
}

/// A round-crowned tree: a short trunk, limbs that each carry a lobe of foliage.
pub(super) struct Crown {
    pub height: f32,
    /// Radius of the whole crown.
    pub spread: f32,
    /// Where the crown starts, as a share of the height.
    pub base: f32,
    pub trunk: f32,
    pub lobes: usize,
    pub cards: usize,
    pub leaf: f32,
    /// Flatness of the lobes: 1 is round.
    pub flat: f32,
}

/// Lobes of one crown: centre and radius.
fn lobes(rng: &mut Rng, c: &Crown) -> Vec<(Vec3, f32)> {
    let half = c.height * (1.0 - c.base) * 0.5;
    let centre = Vec3::Y * (c.height * c.base + half);
    let mut out = vec![(centre + Vec3::Y * half * 0.55, c.spread * 0.42)];
    for i in 0..c.lobes - 1 {
        // Round the trunk by the golden angle, so that no side stays empty.
        let a = i as f32 * 2.4 + rng.within(-0.4, 0.4);
        let up = -0.75 + 1.35 * (i as f32 + rng.within(0.2, 0.8)) / (c.lobes - 1) as f32;
        // Some limbs reach well out and others fall short: a ragged outline.
        let ring = (1.0 - up * up).sqrt() * rng.within(0.45, 1.0);
        let at = Vec3::new(
            a.cos() * ring * c.spread,
            up * half,
            a.sin() * ring * c.spread,
        );
        out.push((centre + at, c.spread * rng.within(0.23, 0.47)));
    }
    out
}

pub(super) fn crowned(rng: &mut Rng, c: &Crown, mut tree: Skeleton) -> Skeleton {
    // A birch or a poplar stands straighter than the rest.
    let slant = match tree.species {
        Species::Birch | Species::Aspen => 0.35,
        _ => 1.0,
    };
    let lean = Vec3::new(rng.within(-1.0, 1.0), 0.0, rng.within(-1.0, 1.0)) * slant;
    let fork = Vec3::Y * c.height * c.base * 0.9 + lean;
    let foot = Vec3::Y * -0.4;
    // An oak grows crooked, a poplar or a birch straight.
    let crooked = if tree.species == Species::Oak {
        2.2
    } else {
        1.0
    };
    let trunk = curve(rng, foot, fork, lean * 0.3, 0.12 * crooked, 6);
    tree.limbs.push(tapered(trunk, c.trunk, c.trunk * 0.72, 0));
    let lobes = lobes(rng, c);
    let middle = Vec3::Y * c.height * (c.base + (1.0 - c.base) * 0.45);
    // Where each limb ends in twigs: the leaves grow there.
    let mut tips: Vec<Vec<Vec3>> = Vec::new();
    for (n, &(centre, radius)) in lobes.iter().enumerate() {
        let start = fork - Vec3::Y * rng.within(0.0, c.height * 0.07);
        let lift = Vec3::Y * (centre - start).length() * rng.within(0.05, 0.22);
        let limb = curve(rng, start, centre, lift, radius * 0.16 * crooked, 5);
        let thick = c.trunk * if n == 0 { 0.66 } else { rng.within(0.34, 0.5) };
        let mut ends = Vec::new();
        for _ in 0..5 {
            let from = limb[1 + (rng.next() * 3.9) as usize];
            let to = centre + rng.direction() * radius * rng.within(0.7, 1.05);
            let lift = Vec3::Y * radius * 0.2;
            let branch = curve(rng, from, to, lift, radius * 0.1 * crooked, 3);
            ends.push(to);
            for _ in 0..3 {
                let from = branch[1 + (rng.next() * 2.9) as usize];
                let to = from + (rng.direction() + Vec3::Y * 0.3) * radius * 0.45;
                let twig = curve(rng, from, to, Vec3::ZERO, 0.06, 2);
                tree.limbs.push(tapered(twig, thick * 0.1, 0.012, 3));
                ends.push(to);
            }
            tree.limbs.push(tapered(branch, thick * 0.34, 0.025, 2));
        }
        tree.limbs.push(tapered(limb, thick, 0.04, 1));
        tips.push(ends);
    }
    let weight: f32 = lobes.iter().map(|l| l.1 * l.1).sum();
    for (&(centre, radius), ends) in lobes.iter().zip(&tips) {
        let share = (c.cards as f32 * radius * radius / weight) as usize;
        for _ in 0..share {
            let dir = rng.direction();
            // Mostly in flat sprays round the ends of the twigs, with sky
            // between one spray and the next; a few loose ones inside.
            let at = if rng.next() < 0.8 {
                let end = ends[((rng.next() * ends.len() as f32) as usize).min(ends.len() - 1)];
                let near = dir * Vec3::new(1.0, 0.45 * c.flat, 1.0);
                end + near * radius * 0.3 * rng.next()
            } else {
                centre + dir * Vec3::new(1.0, c.flat, 1.0) * radius * rng.within(0.2, 0.8)
            };
            // Bright where it stands out of the crown, dark within.
            let outer = ((at - middle).length() / c.spread).min(1.0);
            let low = 0.5 + 0.5 * ((at.y - c.height * c.base) / (c.height * 0.4)).clamp(0.0, 1.0);
            let light = (0.08 + 0.75 * outer * outer + 0.3 * dir.y.max(0.0)) * low + 0.2;
            // Many small cards and a few large ones.
            let size = c.leaf * (0.55 + 0.95 * rng.next().powi(2));
            let core = centre.lerp(middle, 0.35);
            tree.cards.push(card(rng, at, core, size, light.min(1.1)));
        }
    }
    if tree.kind == BROADLEAF && c.cards > 0 {
        tree.litter = c.spread;
    }
    tree
}

/// Turn a share of the cards into short curtains that hang from their place.
pub(super) fn hanging(rng: &mut Rng, tree: &mut Skeleton, share: f32, long: (f32, f32), half: f32) {
    for card in &mut tree.cards {
        if rng.next() >= share {
            continue;
        }
        let at = card.foot + card.along * 0.5;
        let out = Vec3::new(at.x, 0.0, at.z).normalize_or(Vec3::X);
        let length = rng.within(long.0, long.1).min(at.y * 0.9);
        card.foot = at + Vec3::Y * 0.3;
        card.along = (out * 0.22 - Vec3::Y).normalize() * length;
        let turned = Quat::from_rotation_y(rng.within(-0.8, 0.8)) * out.cross(Vec3::Y);
        card.across = turned * half;
        card.cup = out * 0.12;
    }
}

/// A spruce or fir: one straight stem and whorls of drooping boughs.
pub(super) fn spire(rng: &mut Rng, height: f32, spread: f32, mut tree: Skeleton) -> Skeleton {
    let top = Vec3::Y * height;
    let trunk = curve(rng, Vec3::Y * -0.4, top, Vec3::ZERO, 0.08, 8);
    tree.limbs.push(tapered(trunk, height * 0.017, 0.03, 0));
    let mut y = height * rng.within(0.10, 0.16);
    let mut turn = 0.0f32;
    while y < height - 0.9 {
        let t = y / height;
        let reach = spread * (1.0 - t).powf(0.75) * rng.within(0.8, 1.12) + 0.55;
        let boughs = 6 + (rng.next() * 3.0) as usize;
        turn += rng.within(0.5, 1.3);
        for i in 0..boughs {
            let a = turn + TAU * i as f32 / boughs as f32 + rng.within(-0.3, 0.3);
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let foot = Vec3::Y * (y + rng.within(-0.25, 0.25));
            let droop = -0.42 + 0.75 * t + rng.within(-0.1, 0.1);
            let along = (out + Vec3::Y * droop).normalize() * reach * rng.within(0.75, 1.15);
            let side = out.cross(Vec3::Y);
            let light = 0.45 + 0.35 * t + rng.within(0.0, 0.25);
            let limb = curve(
                rng,
                foot,
                foot + along * 0.75,
                Vec3::Y * -reach * 0.06,
                0.05,
                3,
            );
            tree.limbs
                .push(tapered(limb, 0.05 + reach * 0.015, 0.015, 2));
            // One card flat on the bough and one hanging under it, for body.
            let width = reach * rng.within(0.38, 0.55);
            let core = Vec3::Y * (y - 1.0);
            tree.cards.push(Card {
                foot,
                along,
                across: side * width,
                cup: Vec3::Y * reach * 0.10,
                core,
                light,
                random: rng.next(),
                droop: 0.0,
                other: None,
            });
            tree.cards.push(Card {
                foot: foot + along * 0.2 - Vec3::Y * 0.25,
                along: along * 0.75 - Vec3::Y * reach * 0.12,
                across: (side + Vec3::Y * rng.within(-0.9, 0.9)).normalize() * width * 0.7,
                cup: Vec3::Y * reach * 0.05,
                core,
                light: light * 0.75,
                random: rng.next(),
                droop: 0.0,
                other: None,
            });
        }
        y += (0.48 + 0.3 * (1.0 - t)) * rng.within(0.75, 1.25);
    }
    for i in 0..5 {
        let a = TAU * i as f32 / 5.0;
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        tree.cards.push(Card {
            foot: top - Vec3::Y * 1.7 + out * 0.15,
            along: Vec3::Y * 2.1 - out * 0.05,
            across: out * 0.45,
            cup: Vec3::ZERO,
            core: top - Vec3::Y * 1.5,
            light: 0.95,
            random: rng.next(),
            droop: 0.0,
            other: None,
        });
    }
    tree
}

/// Several stems from the ground under overlapping clumps of small leaves.
/// `long` stretches it into a length of hedge along x.
pub(super) fn shrub(
    rng: &mut Rng,
    height: f32,
    spread: f32,
    long: f32,
    cards: usize,
    mut tree: Skeleton,
) -> Skeleton {
    let clumps = if long > 0.0 { 16 } else { 6 };
    for n in 0..clumps {
        let t = (n as f32 + rng.within(0.1, 0.9)) / clumps as f32;
        let a = n as f32 * 2.4;
        let off = Vec3::new(
            long * (2.0 * t - 1.0) + a.cos() * spread * 0.45,
            0.0,
            a.sin() * spread * if long > 0.0 { 0.25 } else { 0.55 },
        );
        let low = if long > 0.0 { 0.75 } else { 0.55 };
        let tall = height * rng.within(low, 1.0);
        let centre = off + Vec3::Y * tall * 0.56;
        let radius = spread * rng.within(0.5, 0.68);
        let foot = Vec3::new(off.x * 0.6, -0.2, off.z * 0.4);
        let stem = curve(
            rng,
            foot,
            centre + Vec3::Y * radius * 0.4,
            off * 0.15,
            0.15,
            4,
        );
        tree.limbs.push(tapered(stem, 0.09, 0.015, 1));
        for _ in 0..4 {
            let to = centre + rng.direction() * radius;
            let shoot = curve(rng, centre * 0.7, to, Vec3::Y * 0.2, 0.12, 2);
            tree.limbs.push(tapered(shoot, 0.03, 0.008, 3));
        }
        for _ in 0..cards / clumps {
            let dir = rng.direction();
            let squash = Vec3::new(1.0, (tall * 0.5 / radius).min(1.3), 1.0);
            let mut at = centre + dir * squash * radius * (1.0 - 0.5 * rng.next().powi(2));
            // Foliage reaches the ground.
            at.y = at.y.max(rng.within(0.15, 0.6));
            let light = (0.35 + 0.45 * (at.y / height) + 0.3 * dir.y.max(0.0)).min(1.0);
            let size = spread.min(1.5) * rng.within(0.55, 0.85);
            tree.cards.push(card(rng, at, centre, size, light));
        }
    }
    tree
}

pub(super) fn bare(
    species: Species,
    kind: f32,
    leaves: [u8; 2],
    bark: Vec3,
    retain: f32,
) -> Skeleton {
    Skeleton {
        limbs: Vec::new(),
        cards: Vec::new(),
        species,
        kind,
        leaves,
        bark,
        retain,
        trunk_bark: layer::BARK,
        far: None,
        cover: 0.62,
        litter: 0.0,
    }
}

pub(super) fn stump(rng: &mut Rng, radius: f32, height: f32, mut tree: Skeleton) -> Skeleton {
    let top = Vec3::Y * height;
    let trunk = curve(rng, Vec3::Y * -0.3, top, Vec3::ZERO, 0.02, 3);
    tree.limbs.push(tapered(trunk, radius * 1.1, radius, 0));
    for i in 0..5 {
        let a = TAU * i as f32 / 5.0 + rng.within(-0.3, 0.3);
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let end = out * radius * rng.within(2.0, 3.0) - Vec3::Y * 0.12;
        let root = curve(
            rng,
            out * radius * 0.4 + Vec3::Y * 0.2,
            end,
            Vec3::ZERO,
            0.05,
            3,
        );
        tree.limbs.push(tapered(root, radius * 0.45, 0.04, 1));
    }
    tree
}

/// Grow one individual. The same variant is always the same plant.
pub fn grow(variant: Variant) -> Skeleton {
    use Species::{Ash, Beech, Fir, Oak, Thorn};
    use Variant as V;
    let rng = &mut Rng::new(100 + variant as u32);
    let oak_bark = Vec3::new(0.92, 0.88, 0.82);
    let beech_bark = Vec3::new(1.15, 1.22, 1.2);
    let oak = |leaves| bare(Oak, BROADLEAF, [leaves; 2], oak_bark, 0.1);
    let beech = |leaves| bare(Beech, BROADLEAF, [leaves; 2], beech_bark, 0.14);
    let thorn = |retain| bare(Thorn, BROADLEAF, [layer::THORN; 2], oak_bark * 0.8, retain);
    #[rustfmt::skip]
    let crown = |height, spread, base, trunk, lobes, cards, leaf, flat| Crown {
        height, spread, base, trunk, lobes, cards, leaf, flat,
    };
    match variant {
        V::OakA => {
            let c = crown(13.0, 6.8, 0.22, 0.55, 10, 1_700, 1.25, 0.85);
            crowned(rng, &c, oak(layer::OAK[0]))
        }
        V::OakB => {
            let c = crown(15.5, 6.2, 0.26, 0.52, 9, 1_600, 1.3, 0.9);
            crowned(rng, &c, oak(layer::OAK[1]))
        }
        V::OldOak => {
            let c = crown(17.0, 9.0, 0.2, 0.95, 13, 2_450, 1.4, 0.8);
            crowned(rng, &c, oak(layer::OAK[0]))
        }
        V::BeechA => {
            let c = crown(17.5, 5.8, 0.2, 0.48, 10, 1_700, 1.2, 1.0);
            crowned(rng, &c, beech(layer::BEECH[0]))
        }
        V::BeechB => {
            let c = crown(15.0, 6.4, 0.24, 0.5, 10, 1_600, 1.2, 0.75);
            crowned(rng, &c, beech(layer::BEECH[1]))
        }
        V::Ash => {
            let c = crown(14.5, 4.9, 0.3, 0.34, 8, 900, 1.3, 0.9);
            let tree = bare(Ash, BROADLEAF, [layer::ASH; 2], Vec3::splat(1.05), 0.0);
            crowned(rng, &c, tree)
        }
        V::SpruceA => spire(rng, 17.0, 3.7, conifer(Fir, layer::FIR, 0.8)),
        V::SpruceB => spire(rng, 13.5, 3.3, conifer(Fir, layer::FIR, 0.7)),
        V::Pine => {
            let c = crown(16.0, 4.6, 0.55, 0.38, 8, 900, 1.25, 0.5);
            let bark = Vec3::new(1.3, 0.9, 0.65);
            let tree = bare(Species::Pine, EVERGREEN, [layer::PINE; 2], bark, 0.0);
            crowned(rng, &c, tree)
        }
        V::Hawthorn => shrub(rng, 4.2, 2.3, 0.0, 420, thorn(0.04)),
        V::Hazel => shrub(rng, 3.4, 2.1, 0.0, 360, thorn(0.1)),
        V::Scrub => shrub(rng, 1.7, 1.6, 0.0, 200, thorn(0.12)),
        V::HedgeA => shrub(rng, 2.5, 1.35, 3.9, 620, thorn(0.15)),
        V::HedgeB => shrub(rng, 1.9, 1.25, 3.9, 520, thorn(0.18)),
        V::Apple => {
            let c = crown(5.6, 3.1, 0.3, 0.2, 7, 520, 0.85, 0.8);
            let mut tree = bare(Beech, FRUIT, [layer::BEECH[1]; 2], oak_bark, 0.0);
            tree.kind = FRUIT;
            crowned(rng, &c, tree)
        }
        V::Dead => {
            let c = crown(10.0, 4.0, 0.35, 0.45, 5, 0, 1.0, 1.0);
            let pale = Vec3::new(1.5, 1.45, 1.35);
            let tree = bare(Oak, BROADLEAF, [layer::OAK[0]; 2], pale, 0.0);
            let mut tree = crowned(rng, &c, tree);
            // Its small wood has fallen.
            let mut n = 0;
            tree.limbs.retain(|l| {
                n += 1;
                l.order < 2 || (l.order == 2 && n % 3 == 0)
            });
            tree
        }
        V::OakC => {
            let c = crown(11.5, 8.0, 0.24, 0.62, 12, 1_650, 1.2, 0.65);
            crowned(rng, &c, oak(layer::OAK[1]))
        }
        V::PoplarA => poplar(rng, 21.0, 2.3),
        V::PoplarB => poplar(rng, 17.0, 2.0),
        V::WillowA => willow(rng, 11.0, 6.2),
        V::WillowB => willow(rng, 8.5, 4.8),
        V::SilverBirchA => {
            let c = crown(15.0, 3.3, 0.34, 0.24, 10, 850, 0.9, 1.25);
            silver_birch(rng, &c)
        }
        V::SilverBirchB => {
            let c = crown(11.0, 2.7, 0.3, 0.17, 9, 620, 0.85, 1.2);
            silver_birch(rng, &c)
        }
        V::StumpA => stump(rng, 0.42, 0.55, conifer(Fir, layer::FIR, 0.95)),
        V::StumpB => stump(rng, 0.3, 0.4, conifer(Fir, layer::FIR, 0.8)),
        _ => super::abroad::grow(rng, variant),
    }
}

/// A Lombardy poplar: a narrow flame of upright wood from near the ground.
fn poplar(rng: &mut Rng, height: f32, spread: f32) -> Skeleton {
    let c = Crown {
        height,
        spread,
        base: 0.1,
        trunk: height * 0.022,
        lobes: 17,
        cards: 1_750,
        leaf: 1.0,
        flat: 2.1,
    };
    let bark = Vec3::new(1.0, 0.98, 0.9);
    let tree = bare(Species::Aspen, BROADLEAF, [layer::BEECH[0]; 2], bark, 0.0);
    let mut tree = crowned(rng, &c, tree);
    // Drawn in towards the top and the foot.
    let pinch = |p: &mut Vec3| {
        let t = (p.y / height).clamp(0.0, 1.0);
        let k = 0.35 + 1.0 * (t * PI * 0.85 + 0.25).sin().max(0.0);
        p.x *= k;
        p.z *= k;
    };
    for limb in &mut tree.limbs {
        limb.path.iter_mut().for_each(|(p, _)| pinch(p));
    }
    for card in &mut tree.cards {
        pinch(&mut card.foot);
        pinch(&mut card.core);
    }
    tree
}

/// A willow by the water: a short thick bole and curtains of hanging twigs.
fn willow(rng: &mut Rng, height: f32, spread: f32) -> Skeleton {
    let c = Crown {
        height,
        spread,
        base: 0.34,
        trunk: height * 0.055,
        lobes: 11,
        cards: 1_000,
        leaf: 0.8,
        flat: 0.7,
    };
    let bark = Vec3::new(0.85, 0.8, 0.68);
    let tree = bare(Species::Willow, BROADLEAF, [layer::ASH; 2], bark, 0.0);
    let mut tree = crowned(rng, &c, tree);
    hanging(rng, &mut tree, 1.0, (1.1, 2.6), 0.36);
    tree
}

/// A birch of the valley: a thin pale stem and a light, open crown.
fn silver_birch(rng: &mut Rng, c: &Crown) -> Skeleton {
    let pale = Vec3::new(3.4, 3.6, 3.5);
    let mut tree = bare(Species::Birch, BROADLEAF, [layer::BEECH[1]; 2], pale, 0.02);
    tree.cover = 0.45;
    let mut tree = crowned(rng, c, tree);
    hanging(rng, &mut tree, 0.6, (0.7, 1.6), 0.24);
    tree
}

pub(super) fn conifer(species: Species, leaves: u8, bark: f32) -> Skeleton {
    bare(species, EVERGREEN, [leaves; 2], Vec3::splat(bark), 0.0)
}

/// Vertices and triangles of one plant.
#[derive(Default)]
pub struct Wood {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub data: Vec<[f32; 2]>,
    pub colours: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

impl Wood {
    fn vertex(&mut self, at: Vec3, normal: Vec3, uv: [f32; 2], data: [f32; 2], colour: Vec4) {
        self.positions.push(at.to_array());
        self.normals.push(normal.to_array());
        self.uv.push(uv);
        self.data.push(data);
        self.colours.push(colour.to_array());
    }

    /// Join a grid of `columns` by `rows` vertices that starts at `first`.
    fn grid(&mut self, first: u32, columns: u32, rows: u32) {
        for r in 0..rows - 1 {
            for c in 0..columns - 1 {
                let a = first + r * columns + c;
                let below = a + columns;
                self.indices
                    .extend([a, below, below + 1, a, below + 1, a + 1]);
            }
        }
    }

    fn tube(&mut self, path: &[(Vec3, f32)], sides: u32, tint: Vec3, flare: f32, bark: u8) {
        let first = self.positions.len() as u32;
        let around = (path[0].1 * TAU / 1.6).round().max(1.0);
        let mut run = 0.0;
        let mut side = (path[1].0 - path[0].0).any_orthonormal_vector();
        for (i, &(p, r)) in path.iter().enumerate() {
            let next = path
                .get(i + 1)
                .map_or_else(|| p * 2.0 - path[i - 1].0, |n| n.0);
            let previous = if i == 0 { p } else { path[i - 1].0 };
            let axis = (next - previous).normalize_or(Vec3::Y);
            side = side
                .reject_from(axis)
                .normalize_or(axis.any_orthonormal_vector());
            let other = axis.cross(side);
            run += p.distance(previous);
            // Roots swell out at the foot of a trunk.
            let swell = flare * (1.0 - p.y / 1.2).clamp(0.0, 1.0).powi(2);
            let shade = tint * (0.6 + 0.4 * (p.y / 2.5).clamp(0.0, 1.0));
            for k in 0..=sides {
                let a = TAU * k as f32 / sides as f32;
                let out = side * a.cos() + other * a.sin();
                let ribs = 1.0 + swell * (0.6 + 0.5 * (a * 4.0).sin());
                self.vertex(
                    p + out * r * ribs,
                    out,
                    [around * k as f32 / sides as f32, run / 1.6],
                    [f32::from(bark), WOOD],
                    shade.extend(0.0),
                );
            }
        }
        self.grid(first, sides + 1, path.len() as u32);
    }

    /// The cut face of a stump.
    fn cut(&mut self, at: Vec3, radius: f32, sides: u32) {
        let first = self.positions.len() as u32;
        let pale = Vec4::new(3.0, 2.4, 1.6, 0.0);
        let data = [f32::from(layer::BARK), WOOD];
        self.vertex(at + Vec3::Y * 0.02, Vec3::Y, [0.5, 0.5], data, pale * 0.8);
        for k in 0..=sides {
            let a = TAU * k as f32 / sides as f32;
            let out = Vec3::new(a.cos(), 0.0, -a.sin());
            let uv = [0.5 + 0.1 * a.cos(), 0.5 + 0.5 * a.sin()];
            self.vertex(at + out * radius, Vec3::Y, uv, data, pale);
        }
        for k in 1..=sides {
            self.indices.extend([first, first + k, first + k + 1]);
        }
    }

    fn card(
        &mut self,
        tree: &Skeleton,
        card: &Card,
        grow: f32,
        layer: u8,
        lod: usize,
        conifer_sag: bool,
    ) {
        let first = self.positions.len() as u32;
        let fine = lod == 0;
        let (columns, mut rows) = match (fine, tree.cards.len()) {
            (true, _) => (3u32, 3u32),
            _ => (2, 2),
        };
        // A hanging leaf needs rows to bend along.
        if conifer_sag {
            rows = [6, 4, 3][lod];
        }
        let (layer, species) = card.other.unwrap_or((layer, tree.species));
        let middle = card.foot + card.along * 0.5;
        for r in 0..rows {
            let v = r as f32 / (rows - 1) as f32;
            for c in 0..columns {
                let u = c as f32 / (columns - 1) as f32;
                let mut p =
                    middle + (card.along * (0.5 - v) + card.across * (2.0 * u - 1.0)) * grow;
                if columns == 3 && c == 1 {
                    p += card.cup;
                }
                if rows == 3 && r == 1 && !conifer_sag {
                    p += card.cup * 0.7;
                }
                p.y -= card.droop * grow * (1.0 - v) * (1.0 - v);
                p.y = p.y.max(0.05);
                let normal =
                    ((p - card.core).normalize_or(Vec3::Y) + Vec3::Y * 0.35).normalize_or(Vec3::Y);
                let flutter = if fine { 1.0 - v } else { 0.0 };
                self.vertex(
                    p,
                    normal,
                    [u, v],
                    [f32::from(layer), tree.kind + 0.9 * card.random],
                    Vec4::new(card.light, f32::from(species as u8), tree.retain, flutter),
                );
            }
        }
        self.grid(first, columns, rows);
    }

    /// Leaves lying about the foot of a tree, flat on the ground.
    fn litter(&mut self, radius: f32) {
        let mut rng = Rng::new(17);
        for _ in 0..LITTER_PATCHES {
            let first = self.positions.len() as u32;
            let a = rng.within(0.0, TAU);
            let out = radius * rng.next().sqrt() * 1.15;
            let at = Vec3::new(a.cos() * out, rng.within(0.07, 0.12), a.sin() * out);
            let half = rng.within(0.6, 1.3);
            let turn = rng.within(0.0, TAU);
            let x = Vec3::new(turn.cos(), 0.0, turn.sin()) * half;
            let z = Vec3::new(-turn.sin(), 0.0, turn.cos()) * half;
            let random = rng.next();
            for (corner, uv) in [
                (-x - z, [0.0, 0.0]),
                (x - z, [1.0, 0.0]),
                (-x + z, [0.0, 1.0]),
                (x + z, [1.0, 1.0]),
            ] {
                self.vertex(
                    at + corner,
                    Vec3::Y,
                    uv,
                    [f32::from(layer::CLUMP_BROAD), LITTER + 0.9 * random],
                    Vec4::new(1.0, 0.0, 0.0, 0.0),
                );
            }
            self.grid(first, 2, 2);
        }
    }

    #[cfg(test)]
    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn build(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.data)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colours)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// How one level of detail is drawn from a skeleton.
struct Detail {
    /// Sides of a limb of each order; 0 leaves it out.
    sides: [u32; 4],
    /// Every so many points of a limb's path are used.
    skip: usize,
    /// Every so many cards are kept.
    every: usize,
    /// How much the kept cards grow to make up for the others.
    grow: f32,
}

const DETAIL: [Detail; LODS] = [
    Detail {
        sides: [12, 7, 4, 3],
        skip: 1,
        every: 1,
        grow: 1.0,
    },
    Detail {
        sides: [6, 4, 3, 0],
        skip: 2,
        every: 3,
        grow: 1.65,
    },
    Detail {
        sides: [4, 0, 0, 0],
        skip: 3,
        every: 15,
        grow: 3.0,
    },
];

fn thinned(path: &[(Vec3, f32)], skip: usize) -> Vec<(Vec3, f32)> {
    let mut out: Vec<_> = path.iter().copied().step_by(skip).collect();
    if !(path.len() - 1).is_multiple_of(skip) {
        out.extend(path.last());
    }
    out
}

/// The mesh of a skeleton at a level of detail.
pub fn mesh(tree: &Skeleton, lod: usize) -> Wood {
    let detail = &DETAIL[lod];
    let mut out = Wood::default();
    let stump = tree.cards.is_empty() && tree.limbs.first().is_some_and(|l| is_stump(&l.path));
    let flare = if stump { 0.5 } else { 0.7 };
    // Thin trunks and palms stand straight out of the ground.
    let flare = if tree.trunk_bark == layer::BARK {
        flare
    } else {
        0.2
    };
    for limb in &tree.limbs {
        let sides = detail.sides[usize::from(limb.order)];
        // A dead tree or a shrub far off still needs its main wood.
        let sides = if sides == 0 && limb.order == 1 && tree.cards.len() < 100 {
            3
        } else {
            sides
        };
        if sides == 0 {
            continue;
        }
        let path = thinned(&limb.path, detail.skip);
        let flare = if limb.order == 0 { flare } else { 0.0 };
        let bark = if limb.order < 2 {
            tree.trunk_bark
        } else {
            layer::BARK
        };
        let tint = if limb.order < 2 || tree.trunk_bark == layer::BARK {
            tree.bark
        } else {
            Vec3::splat(0.8)
        };
        out.tube(&path, sides, tint, flare, bark);
    }
    if stump && let Some(&(top, radius)) = tree.limbs.first().and_then(|l| l.path.last()) {
        out.cut(top, radius, detail.sides[0].max(5));
    }
    let near = lod == 0;
    // Boughs are few and long: conifers keep more of their cards, and grow less.
    let conifer = matches!(tree.species, Species::Fir | Species::Pine);
    let (every, grow) = match (conifer, lod) {
        (true, 1) if tree.species == Species::Fir => (1, 1.05),
        (true, 2) if tree.species == Species::Fir => (6, 2.1),
        _ => (detail.every, detail.grow),
    };
    let own = tree.far.filter(|_| !near);
    let (every, grow) = own.map_or((every, grow), |far| far[lod - 1]);
    for (i, card) in tree.cards.iter().enumerate().step_by(every) {
        let layer = if near || conifer || own.is_some() {
            tree.leaves[i % 2]
        } else {
            tree.clump()
        };
        out.card(tree, card, grow, layer, lod, card.droop > 0.0);
    }
    if near && tree.litter > 0.0 {
        out.litter(tree.litter);
    }
    out
}

/// An upright trunk that ends near the ground; a log lies flat.
fn is_stump(path: &[(Vec3, f32)]) -> bool {
    let (Some(foot), Some(top)) = (path.first(), path.last()) else {
        return false;
    };
    let run = top.0 - foot.0;
    top.0.y < 1.0 && run.y > run.xz().length()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_plant_stays_within_its_triangle_budget() {
        for variant in VARIANTS {
            let tree = grow(variant);
            let count: [usize; LODS] = std::array::from_fn(|lod| mesh(&tree, lod).triangles());
            println!("{variant:?} {count:?}");
            assert!(count[0] <= 25_000, "{variant:?} {count:?}");
            assert!(count[1] <= 4_000, "{variant:?} {count:?}");
            assert!(count[2] <= 500, "{variant:?} {count:?}");
        }
    }

    #[test]
    fn a_variant_always_grows_the_same() {
        let (a, b) = (grow(Variant::OakA), grow(Variant::OakA));
        assert_eq!(mesh(&a, 0).positions, mesh(&b, 0).positions);
        assert!(mesh(&a, 0).positions != mesh(&grow(Variant::OakB), 0).positions);
    }
}
