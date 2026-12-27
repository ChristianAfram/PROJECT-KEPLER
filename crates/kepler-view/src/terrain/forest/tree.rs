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
    pub const BEECH: u8 = 2;
    pub const POPLAR: u8 = 3;
    pub const ASH: u8 = 4;
    pub const THORN: u8 = 5;
    pub const FIR: u8 = 6;
    pub const PINE: u8 = 7;
    pub const CLUMP_BROAD: u8 = 11;
    pub const CLUMP_CONIFER: u8 = 12;
    pub const BARK: u8 = 13;
    pub const BIRCH: u8 = 14;
    pub const WILLOW: u8 = 15;
    pub const HAZEL: u8 = 16;
    pub const BARK_OAK: u8 = 17;
    pub const BARK_BIRCH: u8 = 18;
    pub const BARK_PINE: u8 = 19;
    pub const LITTER: u8 = 20;
    pub const CLUMP_FINE: u8 = 21;
}

/// Width and length of the bigger cards that stand for several twigs, metres.
const CLUMP_M: Vec2 = Vec2::splat(2.3);
const CLUMP_FINE_M: Vec2 = Vec2::splat(1.8);
const CLUMP_CONIFER_M: Vec2 = Vec2::splat(2.2);

/// What a vertex is, in uv 1.
pub const WOOD: f32 = 0.0;
pub const BROADLEAF: f32 = 1.0;
pub const EVERGREEN: f32 = 2.0;
pub const FRUIT: f32 = 5.0;
/// Fallen leaves under a broadleaf, shown in autumn and winter.
pub const LITTER: f32 = 6.0;
/// Small scatters of fallen leaves about one tree, and the width of each, metres.
const LITTER_CARDS: usize = 150;
const LITTER_M: f32 = 1.1;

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
    Hazel,
    Heath,
    ScrubWillow,
}

impl Species {
    /// Width and length of its card where it hangs, metres: `CARDS` in
    /// `scripts/foliage.py`, so that every leaf is as long as it grows.
    pub fn span(self) -> Vec2 {
        let (wide, long) = match self {
            Self::Oak => (0.95, 0.95),
            Self::Beech => (0.9, 0.9),
            Self::Ash => (1.0, 1.0),
            Self::Thorn | Self::DryThorn => (0.6, 0.6),
            Self::Hazel => (0.8, 0.8),
            Self::Fir => (1.3, 1.6),
            Self::Pine => (1.0, 1.0),
            Self::Birch => (0.6, 1.1),
            Self::Aspen => (0.7, 0.9),
            Self::Willow => (0.6, 1.6),
            Self::DwarfBirch | Self::Juniper => (0.45, 0.45),
            Self::ScrubWillow => (0.6, 0.6),
            Self::Bilberry | Self::Heath => (0.35, 0.35),
            Self::Tamarisk => (0.8, 0.9),
            Self::Acacia => (0.8, 0.8),
            Self::Palm => (1.6, 4.0),
            Self::Straw => (1.4, 4.0),
            Self::Date => (0.7, 1.2),
        };
        Vec2::new(wide, long)
    }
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
    Bilberry,
    Fallen,
    WoodOak,
    WoodBeech,
    // Snow.
    DwarfBirch,
    Willow,
    Juniper,
    BentBirch,
    Heath,
    SpruceBent,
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
    /// how much those grow; `None` works it out, see [`far_cards`].
    pub far: Option<[(usize, f32); 2]>,
    /// Whether its cards hang or lie as boughs do, so that no clump can take
    /// their place farther off.
    pub own_cards: bool,
    /// Share of a card that its leaves cover, for the far picture.
    pub cover: f32,
    /// Radius of the ground its leaves fall on, metres; 0 drops none.
    pub litter: f32,
}

impl Skeleton {
    /// The card that stands for several twigs farther off, and its size.
    pub fn clump(&self) -> (u8, Vec2) {
        match self.species {
            _ if self.kind == EVERGREEN => (layer::CLUMP_CONIFER, CLUMP_CONIFER_M),
            Species::Aspen | Species::Birch | Species::Thorn | Species::Ash => {
                (layer::CLUMP_FINE, CLUMP_FINE_M)
            }
            _ => (layer::CLUMP_BROAD, CLUMP_M),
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

/// A twig with its leaves that grows from `foot` about along `way`, its upper
/// side turned out of the crown and to the sky.
fn spray(rng: &mut Rng, foot: Vec3, way: Vec3, span: Vec2, core: Vec3, light: f32) -> Card {
    let out = (foot - core).normalize_or(Vec3::Y);
    let lean = (way.normalize_or(out) + rng.direction() * 0.55).normalize_or(Vec3::X);
    let face = (out * 0.6 + Vec3::Y * 0.7 + rng.direction() * 0.95).normalize_or(Vec3::Y);
    let across = lean.cross(face).normalize_or(lean.any_orthonormal_vector());
    Card {
        foot,
        along: lean * span.y,
        across: across * span.x * 0.5,
        cup: Vec3::ZERO,
        core,
        light,
        random: rng.next(),
        droop: 0.0,
        other: None,
    }
}

/// A round-crowned tree: a trunk, limbs that each carry a lobe of foliage,
/// branches and twigs in it, and sprays of leaves that grow on those.
pub(super) struct Crown {
    pub height: f32,
    /// Radius of the whole crown.
    pub spread: f32,
    /// Where the crown starts, as a share of the height.
    pub base: f32,
    pub trunk: f32,
    /// How far up the trunk runs before it is lost among the limbs, as a share
    /// of the height: low in an oak, nearly to the top in a birch.
    pub lead: f32,
    pub lobes: usize,
    pub cards: usize,
    /// Flatness of the lobes: 1 is round.
    pub flat: f32,
}

/// Lobes of one crown: centre and radius. They stand round the trunk by the
/// golden angle, so that no side stays empty, some reaching out and some falling
/// short, for a ragged outline.
fn lobes(rng: &mut Rng, c: &Crown) -> Vec<(Vec3, f32)> {
    let half = c.height * (1.0 - c.base) * 0.5;
    let centre = Vec3::Y * (c.height * c.base + half);
    let size = c.spread * 0.46;
    let mut out = vec![(centre + Vec3::Y * (half - size).max(half * 0.5), size)];
    let turn = rng.within(0.0, TAU);
    for i in 0..c.lobes - 1 {
        let a = turn + i as f32 * 2.4 + rng.within(-0.35, 0.35);
        let up = -0.8 + 1.5 * (i as f32 + rng.within(0.1, 0.9)) / (c.lobes - 1) as f32;
        let ring = (1.0 - up * up * 0.8).max(0.05).sqrt();
        let radius = c.spread * rng.within(0.4, 0.54);
        let reach = (c.spread * ring - radius).max(0.0) * rng.within(0.84, 1.08);
        let at = Vec3::new(a.cos() * reach, up * (half - radius * 0.6), a.sin() * reach);
        out.push((centre + at, radius));
    }
    out
}

/// Where a limb leaves the trunk: below its lobe, the farther out the lower.
fn leaves_trunk(trunk: &[(Vec3, f32)], c: &Crown, to: Vec3, rng: &mut Rng) -> (Vec3, f32) {
    let top = trunk.last().map_or(0.0, |p| p.0.y);
    let low = (c.height * c.base * 0.85).min(top * 0.9);
    let out = to.xz().length();
    let y = (to.y - out * rng.within(0.55, 0.95) - c.height * 0.04).clamp(low, top);
    let i = trunk
        .partition_point(|p| p.0.y < y)
        .clamp(1, trunk.len() - 1);
    let (a, b) = (trunk[i - 1], trunk[i]);
    let t = ((y - a.0.y) / (b.0.y - a.0.y).max(1e-3)).clamp(0.0, 1.0);
    (a.0.lerp(b.0, t), a.1 + (b.1 - a.1) * t)
}

/// A limb that swells out of its trunk: it starts inside, runs with it for a
/// moment and only then bends away, thick at the collar.
fn limb(rng: &mut Rng, from: Vec3, stem: f32, to: Vec3, thick: f32, crooked: f32) -> Limb {
    let long = from.distance(to);
    let foot = from - Vec3::Y * stem * 1.6;
    let out = (to - from).normalize_or(Vec3::Y);
    let bend = from + (Vec3::Y * 0.55 + out * 0.45) * long * 0.38;
    let steps = 8;
    let path = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let p = foot.lerp(bend, t).lerp(bend.lerp(to, t), t);
            let shake = rng.direction() * crooked * (t * PI).sin();
            let collar = 1.0 + 0.75 * (1.0 - t * 4.0).max(0.0).powi(2);
            let r = thick * (1.0 - t).powf(0.8) + 0.03;
            (p + shake, (r * collar).min(stem * 0.96))
        })
        .collect();
    Limb { path, order: 1 }
}

pub(super) fn crowned(rng: &mut Rng, c: &Crown, mut tree: Skeleton) -> Skeleton {
    // A birch or a poplar stands straighter than the rest.
    let slant = match tree.species {
        Species::Birch | Species::Aspen => 0.4,
        _ => 1.0,
    };
    // An oak grows crooked, a poplar or a birch straight.
    let crooked = match tree.species {
        Species::Oak => 1.0,
        Species::Pine => 0.7,
        _ => 0.45,
    };
    let lean = Vec3::new(rng.within(-1.0, 1.0), 0.0, rng.within(-1.0, 1.0)) * slant;
    let top = Vec3::Y * c.height * c.lead + lean;
    let foot = Vec3::Y * -0.4;
    let points = curve(rng, foot, top, lean * 0.4, c.trunk * 0.14 * crooked, 9);
    let last = (points.len() - 1) as f32;
    // A trunk that runs on is thin at its end; one that forks is not.
    let end = if c.lead > 0.6 { 0.08 } else { 0.62 };
    let trunk: Vec<_> = points
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            (
                p,
                c.trunk * (1.0 - (1.0 - end) * (i as f32 / last).powf(1.2)),
            )
        })
        .collect();
    let lobes = lobes(rng, c);
    let half = c.height * (1.0 - c.base) * 0.5;
    let middle = Vec3::Y * (c.height * c.base + half);
    let weight: f32 = lobes.iter().map(|l| l.1 * l.1).sum();
    let span = tree.species.span();
    for (n, &(centre, radius)) in lobes.iter().enumerate() {
        let (start, stem) = leaves_trunk(&trunk, c, centre, rng);
        let thick = if n == 0 {
            stem * 0.8
        } else {
            (c.trunk * rng.within(0.3, 0.46)).min(stem * 0.8)
        };
        let main = limb(rng, start, stem, centre, thick, radius * 0.06 * crooked);
        // Twigs, and where on them the leaves may grow.
        let mut wood: Vec<(Vec3, Vec3)> = Vec::new();
        let boughs = if c.lobes > 17 { 5 } else { 7 };
        for b in 0..boughs {
            let (from, own) = main.path[3 + b * 5 / (boughs - 1)];
            // Round about the lobe, a little more of them upwards.
            let dir = (rng.direction() + Vec3::Y * 0.15) * Vec3::new(1.0, c.flat, 1.0);
            let to = centre + dir * radius * rng.within(0.75, 1.0);
            let lift = Vec3::Y * radius * 0.16;
            let branch = curve(rng, from, to, lift, radius * 0.07 * crooked, 4);
            for k in 0..4 {
                let from = branch[1 + (k + b) % 4];
                let on = (to - from).normalize_or(dir);
                let way = (on * 0.6 + rng.direction() + Vec3::Y * 0.25).normalize_or(Vec3::Y);
                let end = from
                    + way * radius * rng.within(0.3, 0.55) * Vec3::new(1.0, c.flat.min(1.0), 1.0);
                let twig = curve(rng, from, end, Vec3::Y * radius * 0.05, 0.05, 2);
                for pair in twig.windows(2) {
                    wood.push((pair[0], pair[1]));
                }
                tree.limbs
                    .push(tapered(twig, (own * 0.2).clamp(0.012, 0.03), 0.008, 3));
            }
            for pair in branch.windows(2).skip(1) {
                wood.push((pair[0], pair[1]));
            }
            tree.limbs
                .push(tapered(branch, (own * 0.6).max(0.02), 0.014, 2));
        }
        tree.limbs.push(main);
        let core = centre.lerp(middle, 0.4);
        let share = (c.cards as f32 * radius * radius / weight) as usize;
        for k in 0..share {
            // Leaves want light: of two places the one farther out.
            let one = wood[k % wood.len()];
            let two = wood[(rng.next() * wood.len() as f32) as usize % wood.len()];
            let far = |w: &(Vec3, Vec3)| {
                let d = (w.1 - middle) / Vec3::new(c.spread, half, c.spread);
                d.length() + 0.5 * w.1.distance(centre) / radius
            };
            let (a, b) = if far(&one) > far(&two) { one } else { two };
            let at = a.lerp(b, rng.next().sqrt());
            let way = (b - a).normalize_or(Vec3::Y) * 0.5 + (at - centre).normalize_or(Vec3::Y);
            let size = rng.within(0.82, 1.14);
            // Bright where it stands out of the crown, dark within and below.
            let d = (at - middle) / Vec3::new(c.spread, half, c.spread);
            let deep = smooth01((d.length() - 0.25) / 0.7);
            let own =
                smooth01(((at - centre).dot(at - middle).max(0.0).sqrt() / radius - 0.2) / 0.8);
            let light = 0.3 + 0.42 * deep + 0.2 * own + 0.14 * d.y;
            let light = light.clamp(0.2, 1.05);
            tree.cards
                .push(spray(rng, at, way, span * size, core, light));
        }
    }
    tree.limbs.push(Limb {
        path: trunk,
        order: 0,
    });
    if tree.kind == BROADLEAF && c.cards > 0 {
        tree.litter = c.spread;
    }
    tree
}

fn smooth01(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Turn a share of the cards into curtains that hang from their place.
pub(super) fn hanging(rng: &mut Rng, tree: &mut Skeleton, share: f32) {
    let span = tree.species.span();
    for card in &mut tree.cards {
        if rng.next() >= share {
            continue;
        }
        let out = Vec3::new(card.foot.x, 0.0, card.foot.z).normalize_or(Vec3::X);
        // None may reach the ground.
        let long = (span.y * rng.within(0.85, 1.15)).min(card.foot.y * 0.9);
        let sway = Vec3::new(rng.within(-0.22, 0.22), 0.0, rng.within(-0.22, 0.22));
        card.along = (out * 0.16 + sway - Vec3::Y).normalize() * long;
        let turned = Quat::from_rotation_y(rng.within(-1.4, 1.4)) * out.cross(Vec3::Y);
        card.across = turned * span.x * 0.5 * long / span.y;
    }
    tree.own_cards = true;
}

/// A spruce or fir: one straight stem and whorls of drooping boughs, each with
/// flat fans of twigs along it and others that hang under it.
pub(super) fn spire(rng: &mut Rng, height: f32, spread: f32, mut tree: Skeleton) -> Skeleton {
    let top = Vec3::Y * height;
    let trunk = curve(rng, Vec3::Y * -0.4, top, Vec3::ZERO, 0.06, 10);
    tree.limbs.push(tapered(trunk, height * 0.0135, 0.02, 0));
    tree.own_cards = true;
    let span = tree.species.span();
    let mut y = height * rng.within(0.05, 0.09);
    let mut turn = 0.0f32;
    let mut fan = |rng: &mut Rng, foot: Vec3, way: Vec3, size: f32, tilt: f32, light: f32| {
        let along = way.normalize_or(Vec3::Y);
        let side = along.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = side.cross(along);
        tree.cards.push(Card {
            foot,
            along: along * span.y * size,
            across: (side * tilt.cos() + up * tilt.sin()) * span.x * 0.5 * size,
            cup: Vec3::ZERO,
            core: Vec3::Y * (foot.y - 1.2),
            light,
            random: rng.next(),
            droop: 0.0,
            other: None,
        });
    };
    while y < height - 0.7 {
        let t = y / height;
        // Broadest low down, the lowest boughs shorter again.
        let reach = spread * (1.0 - t).powf(0.85) * (0.75 + 1.6 * t).min(1.0);
        let reach = reach * rng.within(0.85, 1.1) + 0.3;
        let boughs = 6 + (rng.next() * 3.0) as usize;
        turn += rng.within(0.4, 1.1);
        for i in 0..boughs {
            let a = turn + TAU * i as f32 / boughs as f32 + rng.within(-0.3, 0.3);
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let foot = Vec3::Y * (y + rng.within(-0.25, 0.25));
            let long = reach * rng.within(0.72, 1.14);
            // Old boughs hang and turn up at the tip, young ones rise.
            let slope = -0.5 + 0.95 * t + rng.within(-0.1, 0.1);
            let tip = foot + (out + Vec3::Y * slope).normalize() * long;
            let sag = Vec3::Y * -long * 0.09;
            let path = curve(rng, foot, tip, sag, 0.03, 4);
            let whole = 0.68 + 0.27 * t;
            let steps = ((long / 0.62).ceil() as usize).max(1);
            for k in 0..steps {
                let u = (k as f32 + 0.35) / steps as f32;
                let j = ((u * 4.0) as usize).min(3);
                let at = path[j].lerp(path[j + 1], u * 4.0 - j as f32);
                let way = (path[j + 1] - path[j]).normalize_or(out);
                let side = way.cross(Vec3::Y).normalize_or(Vec3::X);
                let light = whole * (0.45 + 0.75 * u) + rng.within(0.0, 0.16);
                let size = rng.within(0.62, 0.85) * (long / 1.7).clamp(0.45, 1.0);
                // One to each side, sweeping forward, and one that hangs.
                for s in [-1.0, 1.0] {
                    let sweep = way + side * s * rng.within(0.35, 0.8) - Vec3::Y * 0.1;
                    let tilt = rng.within(-0.35, 0.35);
                    fan(rng, at, sweep, size, tilt, light);
                }
                let hang = way * 0.75 - Vec3::Y * rng.within(0.35, 0.9);
                let tilt = rng.within(0.6, 1.5);
                fan(rng, at, hang, size * 0.85, tilt, light * 0.7);
            }
            tree.limbs
                .push(tapered(path, 0.018 + reach * 0.011, 0.01, 2));
        }
        y += (0.42 + 0.34 * (1.0 - t)) * rng.within(0.8, 1.2);
    }
    for i in 0..6 {
        let a = TAU * i as f32 / 6.0;
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let foot = top - Vec3::Y * (0.75 + 0.25 * i as f32);
        fan(rng, foot, Vec3::Y * 1.2 + out * 0.35, 0.5, a, 0.95);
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
    let span = tree.species.span();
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
        let foot = Vec3::new(
            off.x * if long > 0.0 { 0.95 } else { 0.6 },
            -0.2,
            off.z * 0.4,
        );
        let stem = curve(
            rng,
            foot,
            centre + Vec3::Y * radius * 0.4,
            off * 0.15,
            0.033 * height,
            4,
        );
        tree.limbs
            .push(tapered(stem, height * 0.014, height * 0.003, 1));
        for _ in 0..7 {
            let to = centre + rng.direction() * radius * 0.95;
            let to = to.with_y(to.y.max(0.2));
            let shoot = curve(
                rng,
                centre * 0.6,
                to,
                Vec3::Y * 0.045 * height,
                0.022 * height,
                2,
            );
            tree.limbs
                .push(tapered(shoot, height * 0.004, height * 0.0014, 3));
        }
        for _ in 0..cards / clumps {
            let dir = rng.direction();
            let squash = Vec3::new(1.0, (tall * 0.5 / radius).min(1.3), 1.0);
            let mut at = centre + dir * squash * radius * (1.0 - 0.5 * rng.next().powi(2));
            // Foliage reaches the ground.
            if rng.next() < 0.22 {
                at.y = height * rng.within(0.06, 0.4);
            }
            at.y = at.y.max(rng.within(0.12, 0.4));
            let deep = ((at - centre).length() / radius).min(1.0);
            let light = 0.22 + 0.3 * deep + 0.3 * (at.y / height) + 0.22 * dir.y.max(0.0);
            let size = rng.within(0.8, 1.15) * (height / 1.2).clamp(0.6, 1.0);
            // Its foot lies within, its leaves come to the outside.
            let way = dir + Vec3::Y * 0.35;
            let foot = at - way.normalize_or(Vec3::Y) * span.y * size * 0.6;
            let foot = foot.with_y(foot.y.max(0.05));
            tree.cards
                .push(spray(rng, foot, way, span * size, centre, light.min(1.0)));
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
        own_cards: false,
        cover: 0.36,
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
///
/// Heights are those of grown trees of the open country: an oak 18 to 25 m and
/// as wide, a beech 22 to 28 m, a poplar 25 to 30 m, a birch 15 to 22 m.
pub fn grow(variant: Variant) -> Skeleton {
    use Species::{Fir, Hazel, Oak, Thorn};
    use Variant as V;
    let rng = &mut Rng::new(100 + variant as u32);
    let thorn_bark = Vec3::new(0.8, 0.78, 0.74);
    let thorn = |retain| bare(Thorn, BROADLEAF, [layer::THORN; 2], thorn_bark, retain);
    let hazel = || bare(Hazel, BROADLEAF, [layer::HAZEL; 2], thorn_bark * 1.15, 0.01);
    #[rustfmt::skip]
    let crown = |height, spread, base, trunk, lead, lobes, cards, flat| Crown {
        height, spread, base, trunk, lead, lobes, cards, flat,
    };
    match variant {
        V::OakA => crowned(
            rng,
            &crown(20.0, 10.0, 0.14, 0.6, 0.4, 17, 5_400, 0.85),
            oak(0),
        ),
        V::OakB => crowned(
            rng,
            &crown(23.0, 9.0, 0.16, 0.58, 0.46, 17, 5_400, 0.9),
            oak(1),
        ),
        V::OldOak => crowned(
            rng,
            &crown(21.5, 12.0, 0.14, 0.9, 0.32, 19, 6_400, 0.8),
            oak(0),
        ),
        V::OakC => crowned(
            rng,
            &crown(18.5, 10.4, 0.14, 0.66, 0.36, 17, 5_400, 0.8),
            oak(1),
        ),
        V::BeechA => crowned(
            rng,
            &crown(26.0, 8.0, 0.1, 0.5, 0.72, 21, 5_600, 0.9),
            beech(),
        ),
        V::BeechB => crowned(
            rng,
            &crown(22.5, 8.8, 0.1, 0.52, 0.62, 19, 5_600, 0.85),
            beech(),
        ),
        V::Ash => {
            let c = crown(22.0, 7.2, 0.2, 0.38, 0.68, 17, 5_200, 1.0);
            let tree = bare(
                Species::Ash,
                BROADLEAF,
                [layer::ASH; 2],
                Vec3::splat(1.1),
                0.0,
            );
            crowned(rng, &c, tree)
        }
        V::SpruceA => spire(rng, 26.0, 4.0, conifer(Fir, layer::FIR, 0.95)),
        V::SpruceB => spire(rng, 19.0, 3.4, conifer(Fir, layer::FIR, 0.9)),
        V::Pine => pine(rng, &crown(21.0, 5.2, 0.44, 0.34, 0.86, 13, 2_300, 0.42)),
        V::Hawthorn => shrub(rng, 4.8, 2.5, 0.0, 1_050, thorn(0.01)),
        V::Hazel => shrub(rng, 4.4, 2.5, 0.0, 700, hazel()),
        V::Scrub => shrub(rng, 2.0, 1.7, 0.0, 480, thorn(0.02)),
        V::HedgeA => shrub(rng, 2.6, 1.4, 3.9, 1_500, thorn(0.02)),
        V::HedgeB => shrub(rng, 2.0, 1.3, 3.9, 1_300, thorn(0.03)),
        V::Apple => {
            let c = crown(5.8, 3.3, 0.26, 0.19, 0.4, 9, 1_150, 0.8);
            let mut tree = beech();
            tree.trunk_bark = layer::BARK;
            tree.bark = Vec3::new(0.85, 0.82, 0.76);
            tree.kind = FRUIT;
            tree.retain = 0.0;
            let mut tree = crowned(rng, &c, tree);
            tree.litter = 2.6;
            tree
        }
        V::Dead => {
            let c = crown(13.0, 4.6, 0.35, 0.42, 0.7, 7, 0, 1.0);
            let mut tree = bare(Oak, BROADLEAF, layer::OAK, Vec3::new(1.5, 1.45, 1.35), 0.0);
            tree.trunk_bark = layer::BARK_OAK;
            let mut tree = crowned(rng, &c, tree);
            // Its small wood has fallen.
            let mut n = 0;
            tree.limbs.retain(|l| {
                n += 1;
                l.order < 2 || (l.order == 2 && n % 3 == 0)
            });
            tree
        }
        V::PoplarA => poplar(rng, 28.0, 2.7),
        V::PoplarB => poplar(rng, 24.0, 2.4),
        V::WillowA => willow(rng, 14.0, 7.4),
        V::WillowB => willow(rng, 10.5, 5.6),
        V::SilverBirchA => birch(rng, &crown(20.0, 4.1, 0.14, 0.21, 0.93, 13, 2_900, 1.05)),
        V::SilverBirchB => birch(rng, &crown(15.0, 3.4, 0.12, 0.15, 0.93, 11, 2_100, 1.05)),
        V::StumpA => stump(rng, 0.42, 0.55, conifer(Fir, layer::FIR, 0.95)),
        V::StumpB => stump(rng, 0.3, 0.4, conifer(Fir, layer::FIR, 0.8)),
        _ => super::abroad::grow(rng, variant),
    }
}

pub(super) fn oak(leaves: usize) -> Skeleton {
    let bark = Vec3::new(0.86, 0.86, 0.84);
    let leaves = [layer::OAK[leaves], layer::OAK[1 - leaves]];
    let mut tree = bare(Species::Oak, BROADLEAF, leaves, bark, 0.02);
    tree.trunk_bark = layer::BARK_OAK;
    tree
}

pub(super) fn beech() -> Skeleton {
    // Smooth and grey.
    let bark = Vec3::new(1.35, 1.45, 1.5);
    bare(Species::Beech, BROADLEAF, [layer::BEECH; 2], bark, 0.02)
}

/// A pine: a bare red stem and flat clouds of needles high up.
pub(super) fn pine(rng: &mut Rng, c: &Crown) -> Skeleton {
    let bark = Vec3::new(1.05, 0.95, 0.9);
    let mut tree = bare(Species::Pine, EVERGREEN, [layer::PINE; 2], bark, 0.0);
    tree.trunk_bark = layer::BARK_PINE;
    tree.own_cards = true;
    crowned(rng, c, tree)
}

/// A Lombardy poplar: a narrow flame of upright wood from near the ground.
fn poplar(rng: &mut Rng, height: f32, spread: f32) -> Skeleton {
    const LIMBS: usize = 30;
    const CARDS: usize = 4_800;
    let bark = Vec3::new(0.95, 0.96, 0.9);
    let mut tree = bare(Species::Aspen, BROADLEAF, [layer::POPLAR; 2], bark, 0.0);
    tree.trunk_bark = layer::BARK_OAK;
    tree.litter = spread;
    let lean = Vec3::new(rng.within(-0.4, 0.4), 0.0, rng.within(-0.4, 0.4));
    let top = Vec3::Y * height + lean;
    let stem = height * 0.015;
    let trunk: Vec<_> = curve(rng, Vec3::Y * -0.4, top, lean * 0.4, stem * 0.1, 9)
        .into_iter()
        .enumerate()
        .map(|(i, p)| (p, stem * (1.0 - 0.95 * (i as f32 / 9.0).powf(1.1))))
        .collect();
    // Widest a third of the way up, drawn in towards the top and the foot.
    let wide = |y: f32| {
        let t = (y / height).clamp(0.0, 1.0);
        spread * (0.12 + 0.88 * (t.powf(0.62) * PI).sin().max(0.0).powf(0.7))
    };
    let turn = rng.within(0.0, TAU);
    for i in 0..LIMBS {
        let t = (i as f32 + rng.within(0.1, 0.9)) / LIMBS as f32;
        let a = turn + i as f32 * 2.4 + rng.within(-0.4, 0.4);
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let y = height * (0.07 + 0.8 * t);
        let place = (y + 0.4) / (height + 0.4) * 9.0;
        let (k, part) = (place as usize, place.fract());
        let from = trunk[k].0.lerp(trunk[k + 1].0, part);
        let own = trunk[k].1 + (trunk[k + 1].1 - trunk[k].1) * part;
        let long = height * rng.within(0.2, 0.3) * (1.0 - 0.5 * t);
        let tip = (y + long).min(height * 1.02);
        let reach = wide(y + 0.8 * long) * rng.within(0.72, 1.05);
        let to = Vec3::new(from.x, tip, from.z) + out * reach;
        let thick = own * rng.within(0.35, 0.5);
        let main = limb(rng, from, own, to, thick, 0.12);
        // Where on this limb the leaves may grow: all along, not at its end alone.
        let mut wood: Vec<(Vec3, Vec3)> = main.path[2..]
            .windows(2)
            .map(|w| (w[0].0, w[1].0))
            .collect();
        for b in 0..3 {
            let (foot, thick) = main.path[2 + 2 * b];
            let side = Quat::from_rotation_y(rng.within(-1.5, 1.5)) * out;
            let end = foot + Vec3::Y * long * rng.within(0.25, 0.42) + side * reach * 0.42;
            let branch = curve(rng, foot, end, side * 0.2, 0.06, 4);
            for w in branch.windows(2) {
                wood.push((w[0], w[1]));
            }
            for from in &branch[1..4] {
                let way = (side + rng.direction() * 0.7 + Vec3::Y * 1.6).normalize();
                let end = *from + way * rng.within(0.6, 1.1);
                let twig = curve(rng, *from, end, Vec3::ZERO, 0.04, 2);
                wood.push((twig[0], twig[2]));
                tree.limbs.push(tapered(twig, 0.014, 0.006, 3));
            }
            tree.limbs
                .push(tapered(branch, (thick * 0.6).max(0.02), 0.012, 2));
        }
        tree.limbs.push(main);
        for k in 0..CARDS / LIMBS {
            let (a, b) = wood[k % wood.len()];
            let at = a.lerp(b, rng.next());
            let axis = Vec3::Y * at.y + lean * (at.y / height);
            let deep = smooth01((at - axis).length() / wide(at.y).max(0.3) * 1.15 - 0.1);
            // Every twig strives up beside the stem, no two alike.
            let way = Vec3::Y * 1.5 + (at - axis).normalize_or(out) * 0.8 + rng.direction() * 0.7;
            let light =
                0.36 + 0.48 * deep + 0.14 * (2.0 * at.y / height - 1.0) + rng.within(-0.06, 0.06);
            let span = tree.species.span() * rng.within(0.75, 1.1);
            let core = axis - Vec3::Y * 0.8;
            tree.cards
                .push(spray(rng, at, way, span, core, light.clamp(0.2, 1.05)));
        }
    }
    tree.limbs.push(Limb {
        path: trunk,
        order: 0,
    });
    tree
}

/// A willow by the water: a short thick bole and curtains of hanging twigs.
fn willow(rng: &mut Rng, height: f32, spread: f32) -> Skeleton {
    let c = Crown {
        height,
        spread,
        base: 0.26,
        trunk: height * 0.05,
        lead: 0.4,
        lobes: 14,
        cards: 2_900,
        flat: 0.75,
    };
    let bark = Vec3::new(0.8, 0.8, 0.74);
    let mut tree = bare(Species::Willow, BROADLEAF, [layer::WILLOW; 2], bark, 0.0);
    tree.trunk_bark = layer::BARK_OAK;
    let mut tree = crowned(rng, &c, tree);
    hanging(rng, &mut tree, 0.88);
    tree
}

/// A birch: a thin white stem to the very top and a light crown of twigs that
/// rise at first and hang at their ends.
pub(super) fn birch(rng: &mut Rng, c: &Crown) -> Skeleton {
    let mut tree = bare(Species::Birch, BROADLEAF, [layer::BIRCH; 2], Vec3::ONE, 0.0);
    tree.trunk_bark = layer::BARK_BIRCH;
    let mut tree = crowned(rng, c, tree);
    hanging(rng, &mut tree, 0.75);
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
        let girth = path[0].1 * TAU;
        // The scan is as wide as it was in the wood; thin limbs take a part.
        let wide = match bark {
            layer::BARK_BIRCH => 0.9,
            layer::BARK_OAK => 1.15,
            layer::BARK_PINE => 1.2,
            _ => 1.6,
        };
        let around = (girth / wide).round().max(1.0);
        let tall = (girth / around).clamp(0.3, wide);
        let turn = path[0].0.x * 3.1 + path[0].0.z * 5.3;
        let mut run = turn.fract();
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
            // Roots swell out at the foot of a trunk, no two alike.
            let swell = flare * (1.0 - p.y / 1.5).clamp(0.0, 1.0).powi(2);
            let shade = tint * (0.62 + 0.38 * (p.y / 2.0).clamp(0.0, 1.0));
            for k in 0..=sides {
                let a = TAU * (k % sides) as f32 / sides as f32;
                let out = side * a.cos() + other * a.sin();
                let roots = 0.5 + 0.3 * (a * 3.0 + turn).sin() + 0.35 * (a * 5.0 - turn).sin();
                let ribs = 1.0 + swell * roots.max(0.05) * 1.2;
                self.vertex(
                    p + out * r * ribs,
                    out,
                    [around * k as f32 / sides as f32, run / tall],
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

    /// One card of leaves: its picture in `layer`, or its own; `size` gives half
    /// its width and its length when those are not the card's.
    fn card(
        &mut self,
        tree: &Skeleton,
        card: &Card,
        grow: f32,
        layer: u8,
        size: Option<Vec2>,
        lod: usize,
    ) {
        let first = self.positions.len() as u32;
        let fine = lod == 0;
        // Sprays are flat and many; only the long leaf of a palm is folded.
        let folded = card.cup != Vec3::ZERO;
        let columns = if fine && folded { 3u32 } else { 2 };
        // A hanging leaf needs rows to bend along.
        let rows = if card.droop > 0.0 {
            [6, 4, 3][lod]
        } else {
            2u32
        };
        let (layer, species) = card.other.unwrap_or((layer, tree.species));
        let middle = card.foot + card.along * 0.5;
        let (along, across) = size.map_or((card.along, card.across), |s| {
            (
                card.along.normalize_or(Vec3::Y) * s.y,
                card.across.normalize_or(Vec3::X) * s.x,
            )
        });
        for r in 0..rows {
            let v = r as f32 / (rows - 1) as f32;
            for c in 0..columns {
                let u = c as f32 / (columns - 1) as f32;
                let mut p = middle + (along * (0.5 - v) + across * (2.0 * u - 1.0)) * grow;
                if columns == 3 && c == 1 {
                    p += card.cup;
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

    /// The leaves that lie about a tree at `foot`, dropped by a crown this wide:
    /// small scatters, many near the stem and ever fewer outwards, a little more
    /// of them down the wind, each laid on the ground that `height` gives.
    pub fn litter(&mut self, foot: Vec3, radius: f32, height: impl Fn(Vec2) -> f32) {
        let seed = (foot.x * 8.0) as i32 as u32 ^ ((foot.z * 8.0) as i32 as u32).rotate_left(13);
        let mut rng = Rng::new(seed);
        rng.next();
        let (tree, count) = (
            rng.next(),
            LITTER_CARDS as f32 * (radius / 8.0).clamp(0.15, 1.0),
        );
        for _ in 0..count as usize {
            let a = rng.within(0.0, TAU);
            // Bell-shaped: no edge anywhere.
            let out = radius * 0.62 * (-2.0 * (1.0 - rng.next()).max(1e-3).ln()).sqrt();
            let at =
                foot.xz() + Vec2::from_angle(a) * out + Vec2::new(0.3, 0.13) * radius * rng.next();
            let turn = rng.within(0.0, TAU);
            let half = LITTER_M * 0.5 * rng.within(0.85, 1.15);
            let (x, z) = (
                Vec2::from_angle(turn) * half,
                Vec2::from_angle(turn).perp() * half,
            );
            let random = rng.next();
            let first = self.positions.len() as u32;
            for (corner, uv) in [
                (-x - z, [0.0, 0.0]),
                (x - z, [1.0, 0.0]),
                (-x + z, [0.0, 1.0]),
                (x + z, [1.0, 1.0]),
            ] {
                let p = at + corner;
                self.vertex(
                    Vec3::new(p.x, height(p) + 0.07 + 0.07 * random, p.y),
                    Vec3::Y,
                    uv,
                    [f32::from(layer::LITTER), LITTER + 0.9 * random],
                    Vec4::new(tree, 0.0, 0.0, 0.0),
                );
            }
            self.grid(first, 2, 2);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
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

/// Sides of a limb of each order at each level of detail, 0 leaves it out, and
/// every how many points of its path are used.
const SIDES: [([u32; 4], usize); LODS] = [([16, 8, 4, 3], 1), ([7, 4, 3, 0], 2), ([4, 3, 0, 0], 3)];
/// The most cards of leaves at the middle and the far level.
const FAR_CARDS: [usize; 2] = [880, 85];
/// How much of the area of its leaves a crown keeps there: cards that are fewer
/// and bigger cover each other less.
const FAR_AREA: [f32; 2] = [0.8, 0.8];

/// Every how many cards the middle or the far level keeps, and how much those
/// grow, so that the crown stays as full; `size` is that of the card drawn there.
fn far_cards(tree: &Skeleton, lod: usize, size: Option<Vec2>) -> (usize, f32) {
    let all = tree.cards.len().max(1);
    let few = (all / [3, 12][lod - 1]).clamp(1, FAR_CARDS[lod - 1]);
    let every = all.div_ceil(few);
    let kept = all.div_ceil(every) as f32;
    let span = size.map_or(tree.species.span(), |s| s * Vec2::new(2.0, 1.0));
    let whole: f32 = tree
        .cards
        .iter()
        .map(|c| 2.0 * c.across.length() * c.along.length())
        .sum();
    let own = whole / (all as f32 * tree.species.span().element_product());
    let drawn = kept * span.element_product() * if size.is_some() { 1.0 } else { own };
    (every, (FAR_AREA[lod - 1] * whole / drawn).sqrt())
}

fn thinned(path: &[(Vec3, f32)], skip: usize) -> Vec<(Vec3, f32)> {
    let mut out: Vec<_> = path.iter().copied().step_by(skip).collect();
    if !(path.len() - 1).is_multiple_of(skip) {
        out.extend(path.last());
    }
    out
}

/// The mesh of a skeleton at a level of detail.
pub fn mesh(tree: &Skeleton, lod: usize) -> Wood {
    let (sides_of, skip) = SIDES[lod];
    let mut out = Wood::default();
    let stump = tree.cards.is_empty() && tree.limbs.first().is_some_and(|l| is_stump(&l.path));
    // Thin trunks and palms stand straight out of the ground.
    let flare = match tree.trunk_bark {
        layer::BARK_OAK => 0.8,
        layer::BARK | layer::BARK_PINE if !stump => 0.55,
        layer::BARK_BIRCH => 0.35,
        layer::BARK => 0.5,
        _ => 0.2,
    };
    for limb in &tree.limbs {
        let sides = sides_of[usize::from(limb.order)];
        // A dead tree or a shrub far off still needs its main wood.
        let sides = if sides == 0 && limb.order == 1 && tree.cards.len() < 100 {
            3
        } else {
            sides
        };
        if sides == 0 {
            continue;
        }
        // Farther off the many branches are straight enough.
        let straight = lod > 0 && usize::from(limb.order) + lod > 2;
        let path = thinned(&limb.path, if straight { 4 * lod } else { skip });
        let flare = if limb.order == 0 { flare } else { 0.0 };
        let thick = limb.order < 2;
        let bark = if thick { tree.trunk_bark } else { layer::BARK };
        let tint = match tree.trunk_bark {
            _ if thick => tree.bark,
            // The thin wood of a birch is dark.
            layer::BARK_BIRCH => Vec3::new(0.62, 0.5, 0.45),
            layer::BARK => tree.bark,
            _ => Vec3::splat(0.85),
        };
        out.tube(&path, sides, tint, flare, bark);
    }
    if stump && let Some(&(top, radius)) = tree.limbs.first().and_then(|l| l.path.last()) {
        out.cut(top, radius, sides_of[0].max(5));
    }
    let clump = (lod > 0 && !tree.own_cards && tree.far.is_none()).then(|| tree.clump());
    let size = clump.map(|c| c.1 * Vec2::new(0.5, 1.0));
    let (every, grow) = match (lod, tree.far) {
        (0, _) => (1, 1.0),
        (_, Some(far)) => far[lod - 1],
        _ => far_cards(tree, lod, size),
    };
    for (i, card) in tree.cards.iter().step_by(every).enumerate() {
        let layer = clump.map_or(tree.leaves[i % 2], |c| c.0);
        out.card(tree, card, grow, layer, size, lod);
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

    /// What `scripts/foliage.py` put on each card: array, slot, name, width and
    /// length of the card in metres, and length of a leaf.
    fn cards() -> Vec<(&'static str, u8, Vec2, f32)> {
        include_str!("../../../assets/foliage/sizes.txt")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| {
                let word: Vec<&str> = l.split_whitespace().collect();
                let number = |n: usize| word[n].parse::<f32>().unwrap();
                let size = Vec2::new(number(3), number(4));
                (word[0], word[1].parse().unwrap(), size, number(5))
            })
            .collect()
    }

    /// How long a leaf of each kind grows, metres: the smallest and the biggest
    /// of a tree, a leaflet where the leaf is feathered.
    fn leaf_lengths(species: Species) -> Option<(f32, f32)> {
        Some(match species {
            Species::Oak => (0.07, 0.14),
            Species::Beech => (0.05, 0.10),
            Species::Ash => (0.05, 0.10),
            Species::Thorn => (0.02, 0.06),
            Species::Hazel => (0.05, 0.12),
            Species::Birch => (0.03, 0.07),
            Species::Aspen => (0.04, 0.08),
            Species::Willow => (0.05, 0.13),
            Species::ScrubWillow => (0.02, 0.06),
            Species::DwarfBirch => (0.005, 0.02),
            Species::Bilberry => (0.01, 0.03),
            Species::Acacia => (0.03, 0.10),
            _ => return None,
        })
    }

    #[test]
    fn leaves_are_as_long_as_they_grow() {
        use crate::terrain::forest::flora;
        use kepler_sim::Homeland;
        let cards = cards();
        let mut judged = 0;
        for land in Homeland::ALL {
            let flora = flora::of(land);
            let array = flora.leaves.trim_start_matches("foliage/");
            let array = array.trim_end_matches(".ktx2");
            for &variant in flora.variants {
                let tree = grow(variant);
                for card in &tree.cards {
                    let species = card.other.map_or(tree.species, |o| o.1);
                    let slots = card.other.map_or(tree.leaves, |o| [o.0; 2]);
                    for slot in slots {
                        let made = cards.iter().find(|c| c.0 == array && c.1 == slot);
                        let &(_, _, size, leaf) = made.unwrap_or_else(|| {
                            panic!("{land}: {variant:?} wants slot {slot}, which is empty")
                        });
                        assert_eq!(size, species.span(), "{land}: {variant:?} slot {slot}");
                        let Some((least, most)) = leaf_lengths(species) else {
                            continue;
                        };
                        let long = leaf * card.along.length() / size.y;
                        assert!(
                            (least..=most).contains(&long),
                            "{land}: {variant:?} has leaves of {long} m"
                        );
                        judged += 1;
                    }
                }
                // Seen from where the next level begins, a leaf stays under four
                // pixels of a screen 1080 high.
                let clump = tree.clump().0;
                if let Some(c) = cards.iter().find(|c| c.0 == array && c.1 == clump)
                    && !tree.own_cards
                    && tree.far.is_none()
                    && tree.kind != EVERGREEN
                    && !tree.cards.is_empty()
                {
                    let size = Some(tree.clump().1 * Vec2::new(0.5, 1.0));
                    let leaf = c.3 * far_cards(&tree, 1, size).1;
                    let pixel = 2.0 * (PI / 8.0).tan() * flora.changes_m[0].0 / 1080.0;
                    assert!(leaf < 4.0 * pixel, "{land}: {variant:?} {leaf} m");
                }
            }
        }
        assert!(judged > 10_000);
    }

    #[test]
    fn grown_trees_are_as_high_and_wide_as_trees() {
        use Variant as V;
        // Height and, for those of the open country, width: metres.
        for (variant, high, wide) in [
            (V::OakA, 18.0..=25.0, 15.0..=25.0),
            (V::OakB, 18.0..=25.0, 14.0..=25.0),
            (V::OldOak, 18.0..=25.0, 19.0..=27.0),
            (V::OakC, 17.0..=25.0, 16.0..=25.0),
            (V::BeechA, 22.0..=30.0, 12.0..=22.0),
            (V::Ash, 18.0..=28.0, 10.0..=20.0),
            (V::PoplarA, 25.0..=31.0, 3.0..=9.0),
            (V::PoplarB, 23.0..=30.0, 3.0..=9.0),
            (V::SilverBirchA, 15.0..=25.0, 5.0..=11.0),
            (V::SilverBirchB, 13.0..=25.0, 4.0..=11.0),
            (V::WillowA, 11.0..=20.0, 11.0..=20.0),
            (V::SpruceA, 22.0..=32.0, 5.0..=11.0),
            (V::Pine, 18.0..=28.0, 7.0..=14.0),
            (V::SpruceTall, 25.0..=33.0, 5.0..=11.0),
            (V::PalmTall, 13.0..=24.0, 5.0..=11.0),
            (V::Apple, 4.0..=8.0, 4.0..=9.0),
        ] {
            let mesh = mesh(&grow(variant), 0);
            let top = mesh.positions.iter().map(|p| p[1]).fold(0.0, f32::max);
            let side = |k: usize| {
                let of = || mesh.positions.iter().map(|p| p[k]);
                of().fold(f32::MIN, f32::max) - of().fold(f32::MAX, f32::min)
            };
            let across = 0.5 * (side(0) + side(2));
            println!("{variant:?}: {top:.1} m high, {across:.1} m wide");
            assert!(high.contains(&top), "{variant:?} is {top} m high");
            assert!(wide.contains(&across), "{variant:?} is {across} m wide");
        }
    }

    #[test]
    fn a_variant_always_grows_the_same() {
        let (a, b) = (grow(Variant::OakA), grow(Variant::OakA));
        assert_eq!(mesh(&a, 0).positions, mesh(&b, 0).positions);
        assert!(mesh(&a, 0).positions != mesh(&grow(Variant::OakB), 0).positions);
    }
}
