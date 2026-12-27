//! The plants of the desert, the woods and the snow land, grown with the parts
//! of `tree.rs`. The layer numbers are the slots of each land's own leaf array
//! (`scripts/foliage.py`); twigs, brown, blossom and bark are shared by all.

use std::f32::consts::TAU;

use bevy::prelude::*;

use super::tree::{
    BROADLEAF, Card, Crown, EVERGREEN, Rng, Skeleton, Species, Variant, bare, beech, birch,
    conifer, crowned, curve, layer, oak, shrub, spire, stump, tapered,
};

/// Slots of the desert's array.
mod desert {
    pub const FRONDS: [u8; 2] = [0, 1];
    pub const DRY_FROND: u8 = 2;
    pub const TAMARISK: u8 = 3;
    pub const ACACIA: u8 = 4;
    pub const THORN: u8 = 5;
    pub const PALM_BARK: u8 = 6;
    pub const DATES: u8 = 7;
}

/// A slot of the woods' array that the valley's has otherwise.
const BILBERRY: u8 = 4;

/// Slots of the snow land's array.
mod snow {
    pub const DWARF_BIRCH: u8 = 0;
    pub const WILLOW: u8 = 1;
    pub const JUNIPER: u8 = 2;
    pub const HEATH: u8 = 4;
}

/// How a date palm is built.
struct Palm {
    height: f32,
    /// How far the head stands off the foot.
    lean: f32,
    fronds: usize,
    length: f32,
    dead: usize,
    dates: usize,
}

/// A card along `along` from `foot`, its width lying level.
fn blade(rng: &mut Rng, foot: Vec3, along: Vec3, half: f32, light: f32) -> Card {
    let across = along.cross(Vec3::Y).normalize_or(Vec3::X);
    let tilted = Quat::from_axis_angle(along.normalize_or(Vec3::X), rng.within(-0.5, 0.5)) * across;
    Card {
        foot,
        along,
        across: tilted * half,
        // Folded along the midrib, like a shallow V.
        cup: Vec3::Y * -half * 0.28,
        core: foot - Vec3::Y * 1.2,
        light,
        random: rng.next(),
        droop: 0.0,
        other: None,
    }
}

fn trunk_of_a_palm(rng: &mut Rng, p: &Palm, tree: &mut Skeleton) -> Vec3 {
    const RINGS: usize = 14;
    let way = rng.within(0.0, TAU);
    let off = Vec3::new(way.cos(), 0.0, way.sin()) * p.lean;
    let head = off + Vec3::Y * p.height;
    // It leans at the foot and stands up again towards the head.
    let path = curve(rng, Vec3::Y * -0.4, head, off * 0.3, 0.06, RINGS);
    let mut limb = tapered(path, 0.27, 0.19, 0);
    for (i, point) in limb.path.iter_mut().enumerate() {
        // The stubs of old leaves make it rough, and thick under the crown.
        if i % 2 == 1 {
            point.1 *= 1.16;
        }
        if i + 2 > RINGS {
            point.1 *= 1.55;
        }
    }
    tree.limbs.push(limb);
    head
}

/// One bare stem and a head of long leaves: young ones up, old ones hanging.
fn palm(rng: &mut Rng, p: &Palm) -> Skeleton {
    let green = Vec3::new(1.15, 1.0, 0.85);
    let mut tree = bare(Species::Palm, EVERGREEN, desert::FRONDS, green, 0.0);
    tree.trunk_bark = desert::PALM_BARK;
    tree.far = Some([(1, 1.05), (2, 1.3)]);
    tree.cover = 0.22;
    let head = trunk_of_a_palm(rng, p, &mut tree);
    for i in 0..p.fronds {
        let t = (i as f32 + rng.within(0.2, 0.8)) / p.fronds as f32;
        let a = i as f32 * 2.4 + rng.within(-0.3, 0.3);
        // From nearly upright in the middle to below level.
        let rise = 1.35 - 1.55 * t + rng.within(-0.15, 0.15);
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let long = p.length * rng.within(0.8, 1.12);
        let along = (out * rise.cos() + Vec3::Y * rise.sin()) * long;
        let light = 1.0 - 0.3 * t + rng.within(-0.1, 0.05);
        let mut leaf = blade(rng, head + out * 0.15, along, long * 0.2, light);
        leaf.droop = long * (0.12 + 0.34 * t);
        tree.cards.push(leaf);
    }
    for i in 0..p.dead {
        let a = TAU * i as f32 / p.dead as f32 + rng.within(-0.5, 0.5);
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let long = p.length * rng.within(0.5, 0.85);
        let along = (out * rng.within(0.25, 0.6) - Vec3::Y).normalize() * long;
        let foot = head + out * 0.3 - Vec3::Y * rng.within(0.1, 0.7);
        let mut leaf = blade(rng, foot, along, long * 0.17, 0.8);
        leaf.other = Some((desert::DRY_FROND, Species::Straw));
        leaf.droop = long * 0.08;
        tree.cards.push(leaf);
    }
    for i in 0..p.dates {
        let a = TAU * i as f32 / p.dates as f32 + rng.within(-0.6, 0.6);
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        // The stalks are at the top of the picture, so the card stands upright.
        let foot = head + out * 0.75 - Vec3::Y * 1.5;
        let mut bunch = blade(rng, foot, Vec3::Y * 1.35 - out * 0.4, 0.5, 0.85);
        bunch.across = out.cross(Vec3::Y) * 0.5;
        bunch.cup = Vec3::ZERO;
        bunch.other = Some((desert::DATES, Species::Date));
        tree.cards.push(bunch);
    }
    tree
}

/// Lean a whole plant away from the wind, the more the higher.
fn bent(mut tree: Skeleton, height: f32, by: f32) -> Skeleton {
    let push = |p: &mut Vec3| {
        let h = (p.y / height).max(0.0);
        p.x += by * h * h;
        p.y -= 0.18 * by * h * h;
    };
    for limb in &mut tree.limbs {
        limb.path.iter_mut().for_each(|(p, _)| push(p));
    }
    for card in &mut tree.cards {
        push(&mut card.foot);
        push(&mut card.core);
    }
    tree
}

/// A small shrub that keeps its own leaves far off.
#[allow(clippy::too_many_arguments)]
fn low(
    rng: &mut Rng,
    [height, spread]: [f32; 2],
    cards: usize,
    species: Species,
    kind: f32,
    leaves: u8,
    bark: f32,
) -> Skeleton {
    let tree = bare(species, kind, [leaves; 2], Vec3::splat(bark), 0.05);
    let mut tree = shrub(rng, height, spread, 0.0, cards, tree);
    tree.own_cards = true;
    tree
}

/// A trunk that lies where it fell, with the stubs of its limbs.
fn fallen(rng: &mut Rng) -> Skeleton {
    let mut tree = conifer(Species::Fir, layer::FIR, 0.8);
    // Green with moss.
    tree.bark = Vec3::new(0.75, 0.85, 0.5);
    let (a, b) = (Vec3::new(-4.0, 0.22, 0.0), Vec3::new(4.0, 0.14, 0.4));
    let trunk = curve(rng, a, b, Vec3::ZERO, 0.08, 6);
    tree.limbs.push(tapered(trunk, 0.27, 0.15, 0));
    for i in 0..7 {
        let from = a.lerp(b, (i as f32 + rng.within(0.2, 0.8)) / 7.0);
        let out = Vec3::new(rng.within(-0.3, 0.3), rng.within(0.2, 1.0), 0.0)
            + Vec3::Z * if i % 2 == 0 { 1.0 } else { -1.0 };
        let to = from + out * rng.within(0.4, 1.1);
        let stub = curve(rng, from, to, Vec3::ZERO, 0.05, 2);
        tree.limbs.push(tapered(stub, 0.07, 0.015, 1));
    }
    tree
}

pub(super) fn grow(rng: &mut Rng, variant: Variant) -> Skeleton {
    use Variant as V;
    #[rustfmt::skip]
    let crown = |height, spread, base, trunk, lead, lobes, cards, flat| Crown {
        height, spread, base, trunk, lead, lobes, cards, flat,
    };
    #[rustfmt::skip]
    let palm_of = |height, lean, fronds, length, dead, dates| Palm {
        height, lean, fronds, length, dead, dates,
    };
    match variant {
        V::PalmA => palm(rng, &palm_of(10.5, 1.2, 44, 4.4, 9, 5)),
        V::PalmB => palm(rng, &palm_of(7.5, 1.7, 38, 4.1, 12, 3)),
        V::PalmTall => palm(rng, &palm_of(15.0, 1.5, 40, 4.1, 14, 4)),
        V::PalmYoung => palm(rng, &palm_of(0.9, 0.1, 24, 2.9, 3, 0)),
        V::Tamarisk => {
            let feather = bare(
                Species::Tamarisk,
                EVERGREEN,
                [desert::TAMARISK; 2],
                Vec3::new(0.9, 0.7, 0.6),
                0.0,
            );
            let mut tree = shrub(rng, 5.2, 2.6, 0.0, 800, feather);
            tree.own_cards = true;
            tree
        }
        V::Acacia => {
            let c = crown(7.5, 5.0, 0.6, 0.24, 0.6, 12, 1_900, 0.22);
            let flat = bare(
                Species::Acacia,
                EVERGREEN,
                [desert::ACACIA; 2],
                Vec3::new(0.8, 0.7, 0.6),
                0.0,
            );
            let mut tree = crowned(rng, &c, flat);
            tree.own_cards = true;
            tree
        }
        V::ThornBush => low(
            rng,
            [1.9, 1.4],
            220,
            Species::DryThorn,
            EVERGREEN,
            desert::THORN,
            1.1,
        ),
        V::DryBush => low(
            rng,
            [0.7, 0.8],
            110,
            Species::DryThorn,
            EVERGREEN,
            desert::THORN,
            1.2,
        ),
        V::SpruceTall => spire(rng, 29.0, 3.9, conifer(Species::Fir, layer::FIR, 0.95)),
        V::SpruceMid => spire(rng, 21.0, 3.3, conifer(Species::Fir, layer::FIR, 0.95)),
        V::SpruceYoung => spire(rng, 5.5, 1.6, conifer(Species::Fir, layer::FIR, 0.95)),
        V::PineTall => super::tree::pine(rng, &crown(25.0, 5.0, 0.54, 0.33, 0.9, 12, 2_200, 0.42)),
        V::BirchA => birch(rng, &crown(21.0, 3.8, 0.3, 0.2, 0.93, 13, 2_600, 1.05)),
        V::BirchB => birch(rng, &crown(16.0, 3.2, 0.28, 0.15, 0.93, 11, 2_000, 1.05)),
        V::BirchYoung => birch(rng, &crown(6.5, 1.6, 0.2, 0.06, 0.93, 7, 520, 1.1)),
        V::WoodOak => crowned(
            rng,
            &crown(25.0, 6.6, 0.36, 0.44, 0.66, 11, 3_900, 0.85),
            oak(0),
        ),
        V::WoodBeech => crowned(
            rng,
            &crown(27.0, 6.4, 0.3, 0.42, 0.75, 12, 4_000, 0.75),
            beech(),
        ),
        V::Bilberry => low(
            rng,
            [0.45, 0.65],
            170,
            Species::Bilberry,
            BROADLEAF,
            BILBERRY,
            0.8,
        ),
        V::Fallen => fallen(rng),
        V::DwarfBirch => low(
            rng,
            [1.3, 1.5],
            520,
            Species::DwarfBirch,
            BROADLEAF,
            snow::DWARF_BIRCH,
            0.8,
        ),
        V::Willow => low(
            rng,
            [2.5, 1.7],
            620,
            Species::ScrubWillow,
            BROADLEAF,
            snow::WILLOW,
            1.0,
        ),
        V::Juniper => low(
            rng,
            [1.5, 0.9],
            420,
            Species::Juniper,
            EVERGREEN,
            snow::JUNIPER,
            0.8,
        ),
        V::Heath => low(
            rng,
            [0.35, 0.75],
            150,
            Species::Heath,
            EVERGREEN,
            snow::HEATH,
            0.8,
        ),
        V::BentBirch => {
            let tree = birch(rng, &crown(5.2, 2.0, 0.26, 0.13, 0.8, 9, 750, 0.75));
            bent(tree, 5.2, 1.7)
        }
        // Low, ragged and thin on the side of the wind.
        V::SpruceBent => {
            let tree = spire(rng, 6.0, 1.5, conifer(Species::Fir, layer::FIR, 0.9));
            bent(tree, 6.0, 0.7)
        }
        // Those of the valley are grown in `tree.rs`.
        _ => stump(rng, 0.3, 0.4, conifer(Species::Fir, layer::FIR, 0.8)),
    }
}
