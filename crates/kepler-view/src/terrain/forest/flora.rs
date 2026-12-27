//! What grows in each homeland, as one table: which individuals are grown, from
//! which leaf array, where the levels of detail change, which month's leaves a
//! month shows, and the rule that plants them. The rules follow the sim's cover
//! map, fields, homes and lanes; where a single plant stands is decoration.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::prelude::*;
use kepler_sim::Homeland;

use super::tree::{LODS, VARIANTS, Variant};
use super::{
    CHANGES_M, FELLING_M, REACH_M, Site, Tree, density, english, in_field, jittered, pick, tree,
};
use crate::terrain::{apart, cover_shares, hash, noise, smooth, woodland};

use Variant as V;

pub(super) struct Flora {
    /// The leaf array under `assets/`.
    pub leaves: &'static str,
    /// Everything that is grown, baked and uploaded.
    pub variants: &'static [Variant],
    /// Where one level of detail gives way to the next, metres from the eye,
    /// with the width of the change on either side.
    pub changes_m: [(f32, f32); LODS],
    /// For each month, the month of the valley whose leaves it shows.
    pub leaf_months: [u8; 12],
    pub plant: fn(&Site) -> Vec<Tree>,
}

const AS_THE_CALENDAR: [u8; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
/// Bare until May is out, green late, and turned a month early.
const LATE_SPRING: [u8; 12] = [1, 1, 1, 1, 3, 5, 6, 8, 10, 11, 12, 12];

static VALLEY: Flora = Flora {
    leaves: "foliage/leaves.ktx2",
    variants: &VARIANTS,
    changes_m: CHANGES_M,
    leaf_months: AS_THE_CALENDAR,
    plant: english,
};

static DESERT: Flora = Flora {
    leaves: "foliage/leaves_desert.ktx2",
    variants: &[
        V::PalmA,
        V::PalmB,
        V::PalmTall,
        V::PalmYoung,
        V::Tamarisk,
        V::Acacia,
        V::ThornBush,
        V::DryBush,
    ],
    changes_m: CHANGES_M,
    leaf_months: AS_THE_CALENDAR,
    plant: oasis,
};

static WOODS: Flora = Flora {
    leaves: "foliage/leaves_woods.ktx2",
    variants: &[
        V::SpruceTall,
        V::SpruceMid,
        V::SpruceYoung,
        V::Pine,
        V::PineTall,
        V::BirchA,
        V::BirchB,
        V::BirchYoung,
        V::WoodOak,
        V::WoodBeech,
        V::Hazel,
        V::Bilberry,
        V::Dead,
        V::Fallen,
        V::StumpA,
        V::StumpB,
    ],
    // So many trees stand near that the pictures take over sooner.
    changes_m: [(55.0, 4.0), (185.0, 9.0), (510.0, 25.0)],
    leaf_months: AS_THE_CALENDAR,
    plant: forest,
};

static SNOW: Flora = Flora {
    leaves: "foliage/leaves_snow.ktx2",
    variants: &[
        V::DwarfBirch,
        V::Willow,
        V::Juniper,
        V::BentBirch,
        V::SpruceBent,
        V::Heath,
        V::Dead,
    ],
    // Low scrub is too small to need its shape far off.
    changes_m: [(45.0, 4.0), (170.0, 9.0), (600.0, 25.0)],
    leaf_months: LATE_SPRING,
    plant: fell,
};

pub(super) fn of(homeland: Homeland) -> &'static Flora {
    match homeland {
        Homeland::Valley => &VALLEY,
        Homeland::Desert => &DESERT,
        Homeland::Woods => &WOODS,
        Homeland::Snow => &SNOW,
    }
}

/// The most plants a land's rule may place.
#[cfg(test)]
pub(super) fn most(homeland: Homeland) -> usize {
    match homeland {
        Homeland::Valley => super::MOST_TREES,
        Homeland::Desert => MOST_OASIS,
        Homeland::Woods => MOST_FOREST,
        Homeland::Snow => MOST_FELL,
    }
}

/// A group of plants round `centre`, keyed by its cell.
fn clump(
    cell: (i32, i32),
    centre: [f32; 2],
    count: i32,
    radius: f32,
) -> impl Iterator<Item = ((i32, i32), [f32; 2])> {
    (0..count).map(move |k| {
        let own = (cell.0.wrapping_add(k * 101), cell.1.wrapping_sub(k * 37));
        let angle = TAU * hash(own.0, own.1, 120);
        let out = radius * hash(own.0, own.1, 121).sqrt();
        let p = [centre[0] + out * angle.cos(), centre[1] + out * angle.sin()];
        (own, p)
    })
}

/// How much of the sim's cover at a point is bare rock.
fn rocky(site: &Site, p: [f32; 2]) -> f32 {
    cover_shares(site.valley, p).1
}

// ---- the desert --------------------------------------------------------------

/// Plants of the desert at most.
const MOST_OASIS: usize = 22_000;
/// The palms follow the river this far from the village, metres.
const OASIS_REACH_M: f32 = 4_500.0;
/// Groves are thickest this close to the water and gone by the second, metres.
const GROVE_WATER_M: (f32, f32) = (220.0, 620.0);
/// Palms of a row along a plot stand this far apart, metres.
const ROW_M: f32 = 9.0;

fn grown_palm(n: f32) -> Variant {
    pick(&[V::PalmA, V::PalmA, V::PalmB, V::PalmTall], n)
}

fn palm(cell: (i32, i32), p: [f32; 2]) -> Tree {
    let n = hash(cell.0, cell.1, 122);
    if hash(cell.0, cell.1, 123) < 0.2 {
        tree(p, cell, V::PalmYoung, 1.0)
    } else {
        tree(p, cell, grown_palm(n), 0.95)
    }
}

/// Rows of palms along some edges of the irrigated plots, and a few by houses.
fn planted_palms(site: &Site) -> Vec<Tree> {
    let valley = site.valley;
    let mut out = Vec::new();
    for (n, field) in valley.fields.iter().enumerate() {
        let n = n as i32;
        let turn = Vec2::from_angle(field.angle);
        let half = Vec2::from(field.size) * 0.5 + Vec2::splat(6.5);
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|s: (f32, f32)| half * Vec2::new(s.0, s.1));
        for side in 0..4usize {
            if hash(n, side as i32, 124) > 0.45 {
                continue;
            }
            let (a, b) = (corners[side], corners[(side + 1) % 4]);
            let count = (a.distance(b) / ROW_M).round() as i32;
            for k in 0..count {
                let local = a.lerp(b, (k as f32 + 0.5) / count as f32);
                let p = (Vec2::from(field.centre) + turn.rotate(local)).to_array();
                let cell = (n * 4 + side as i32, k);
                if hash(cell.0, cell.1, 125) < 0.75 && site.garden(p, 2.5) {
                    out.push(palm(cell, p));
                }
            }
        }
    }
    for (n, home) in valley.homes.iter().enumerate() {
        let n = n as i32;
        for k in 0..2 + (hash(n, 1, 126) * 4.0) as i32 {
            let angle = TAU * hash(n, k, 127);
            let reach = 26.5 + 16.0 * hash(n, k, 128);
            let p = [home[0] + reach * angle.cos(), home[1] + reach * angle.sin()];
            if site.garden(p, 2.5) && out.iter().all(|t| apart(t.at, p) > 4.0) {
                out.push(palm((n, k), p));
            }
        }
    }
    out
}

/// Groves of palms by the water, thickest near it.
fn groves(site: &Site<'_>) -> impl Iterator<Item = Tree> {
    let square = site.valley.square;
    jittered(square, OASIS_REACH_M, 46.0)
        .filter(move |&(cell, p)| {
            let wet = 1.0 - smooth(GROVE_WATER_M.0, GROVE_WATER_M.1, site.river_distance(p));
            let patch = smooth(-0.25, 0.3, noise(p, 210.0, 129));
            let near = 1.0 - 0.5 * smooth(1_200.0, OASIS_REACH_M, apart(p, square));
            hash(cell.0, cell.1, 130) < wet * patch * near
        })
        .flat_map(|(cell, centre)| {
            let count = 5 + (hash(cell.0, cell.1, 131) * 12.0) as i32;
            clump(cell, centre, count, 24.0)
        })
        .filter(move |&(_, p)| site.garden(p, 3.0) && rocky(site, p) < 0.5)
        .map(|(cell, p)| palm(cell, p))
}

/// Palm gardens in the gaps between the houses.
fn village_palms<'a>(site: &'a Site) -> impl Iterator<Item = Tree> + 'a {
    jittered(site.valley.square, 420.0, 17.0)
        .filter(move |&(cell, p)| {
            let patch = smooth(-0.2, 0.5, noise(p, 80.0, 139));
            hash(cell.0, cell.1, 154) < 0.45 * patch && site.garden(p, 3.0)
        })
        .map(|(cell, p)| palm(cell, p))
}

/// Feathery tamarisk along both banks.
fn tamarisk(site: &Site<'_>) -> impl Iterator<Item = Tree> {
    jittered(site.valley.square, 2_600.0, 15.0)
        .filter(move |&(cell, p)| {
            let d = site.river_distance(p);
            d < 135.0 && hash(cell.0, cell.1, 132) < 0.3 + 0.5 * noise(p, 90.0, 133)
        })
        .filter(move |&(_, p)| site.garden(p, 2.0))
        .map(|(cell, p)| tree(p, cell, V::Tamarisk, 0.85))
}

/// Acacias and thorns in the drier green, and dry tufts round the village.
fn dry_scrub(site: &Site<'_>) -> impl Iterator<Item = Tree> {
    let green = site.green_half;
    let acacias = jittered(site.valley.square, 3_000.0, 75.0)
        .filter(move |&(cell, p)| {
            let d = site.river_distance(p);
            d > 250.0 && d < green && hash(cell.0, cell.1, 134) < 0.16
        })
        .map(|(cell, p)| tree(p, cell, V::Acacia, 0.9));
    let thorns = jittered(site.valley.square, 1_300.0, 26.0)
        .filter(move |&(cell, p)| {
            let d = site.river_distance(p);
            let patch = 0.12 + 0.2 * noise(p, 120.0, 135);
            d > 110.0 && d < green && hash(cell.0, cell.1, 136) < patch
        })
        .map(|(cell, p)| {
            let kind = [V::ThornBush, V::DryBush, V::DryBush];
            tree(p, cell, pick(&kind, hash(cell.0, cell.1, 137)), 0.9)
        });
    acacias
        .chain(thorns)
        .filter(move |t| site.garden(t.at, 3.0))
}

/// Beyond the green only a thorn tree here and there.
fn lone_thorns(site: &Site<'_>) -> impl Iterator<Item = Tree> {
    jittered(site.valley.square, 3_500.0, 190.0)
        .filter(move |&(cell, p)| {
            site.river_distance(p) >= site.green_half && hash(cell.0, cell.1, 138) < 0.07
        })
        .filter(move |&(_, p)| site.open(p))
        .map(|(cell, p)| tree(p, cell, V::Acacia, 0.55))
}

fn oasis(site: &Site) -> Vec<Tree> {
    let mut out = planted_palms(site);
    out.extend(village_palms(site));
    out.extend(lone_thorns(site));
    out.extend(tamarisk(site));
    out.extend(dry_scrub(site));
    let room = MOST_OASIS.saturating_sub(out.len());
    out.extend(groves(site).take(room));
    // Plots and houses at the edge of the green get no palms out in the gravel.
    out.retain(|t| t.variant == V::Acacia || site.river_distance(t.at) < site.green_half);
    out
}

// ---- the woods ---------------------------------------------------------------

/// Plants of the woods at most; pictures are cheap, and the forest is large.
const MOST_FOREST: usize = 24_000;
/// Round the village every tree is placed; farther out they are thinned.
const NEAR_FOREST_M: f32 = 1_300.0;
/// Spacing of the trees near the village, metres.
const NEAR_STEP_M: f32 = 13.0;

/// Metres from a point to the nearest house or plot, roughly; the clearing.
fn cleared(site: &Site, p: [f32; 2]) -> f32 {
    let valley = site.valley;
    let house = valley
        .homes
        .iter()
        .chain(&valley.workshops)
        .map(|h| apart(*h, p) - 26.0);
    let field = valley.fields.iter().map(|f| {
        let at = in_field(f, p).abs() - Vec2::from(f.size) * 0.5;
        at.max(Vec2::ZERO).length()
    });
    house
        .chain(field)
        .fold(apart(p, valley.square) - 45.0, f32::min)
}

fn felling(site: &Site, p: [f32; 2]) -> bool {
    let sites = &site.valley.forest_sites;
    sites.iter().any(|s| apart(*s, p) < FELLING_M)
}

/// The sort of a woodland tree: stands of spruce and of pine, with birch and
/// aspen among them.
fn timber(cell: (i32, i32), p: [f32; 2]) -> Tree {
    let (n, m) = (hash(cell.0, cell.1, 140), hash(cell.0, cell.1, 141));
    let conifers = noise(p, 230.0, 142) + 0.9 * (n - 0.5) > -0.22;
    let kinds: &[Variant] = if !conifers {
        // Birch first on open ground, oak and beech where they closed over it.
        if noise(p, 150.0, 155) > 0.05 {
            &[V::WoodOak, V::WoodBeech, V::WoodBeech, V::BirchA]
        } else {
            &[V::BirchA, V::BirchA, V::BirchB, V::WoodOak]
        }
    } else if noise(p, 170.0, 143) > 0.22 {
        &[V::Pine, V::PineTall, V::PineTall]
    } else {
        &[V::SpruceTall, V::SpruceMid, V::SpruceMid]
    };
    tree(p, cell, pick(kinds, m), 1.0)
}

/// Young growth of the edge of the woods.
fn saplings(cell: (i32, i32), p: [f32; 2]) -> Tree {
    let kinds = [
        V::SpruceYoung,
        V::SpruceYoung,
        V::BirchYoung,
        V::BirchB,
        V::Hazel,
    ];
    tree(p, cell, pick(&kinds, hash(cell.0, cell.1, 144)), 0.85)
}

/// The trees round the clearing: a few at the doors, a wall of them soon after.
fn near_trees(site: &Site) -> Vec<Tree> {
    let square = site.valley.square;
    jittered(square, NEAR_FOREST_M, NEAR_STEP_M)
        .filter(|&(_, p)| apart(p, square) < NEAR_FOREST_M)
        .filter_map(|(cell, p)| {
            if !site.garden(p, 3.0) {
                return None;
            }
            let gap = cleared(site, p);
            let wooded = woodland(site.valley, p);
            let patch = 1.0 + 0.6 * noise(p, 140.0, 145);
            let chance = (0.5 + 0.2 * smooth(0.0, 110.0, gap) * patch).max(0.75 * wooded);
            let (n, m) = (hash(cell.0, cell.1, 146), hash(cell.0, cell.1, 147));
            let felled = if felling(site, p) {
                0.3
            } else {
                // Stumps lie where fields and yards were won from the woods.
                0.32 * (1.0 - smooth(10.0, 90.0, gap))
            };
            if m < felled {
                let stump = pick(&[V::StumpA, V::StumpB], n);
                return Some(tree(p, cell, stump, 1.0));
            }
            if n > chance {
                return None;
            }
            Some(if m > 0.985 {
                tree(p, cell, V::Dead, 1.0)
            } else if m > 0.955 {
                tree(p, cell, V::Fallen, 1.0)
            } else if gap < 8.0 || m < felled + 0.1 {
                saplings(cell, p)
            } else {
                timber(cell, p)
            })
        })
        .collect()
}

/// Bilberry and young spruce under and between the nearer trees.
fn undergrowth(site: &Site<'_>) -> impl Iterator<Item = Tree> {
    jittered(site.valley.square, 500.0, 11.0)
        .filter(move |&(cell, p)| {
            let thick = 0.16 + 0.3 * noise(p, 60.0, 148);
            hash(cell.0, cell.1, 149) < thick && site.garden(p, 1.5)
        })
        .map(move |(cell, p)| {
            if hash(cell.0, cell.1, 150) < 0.12 {
                tree(p, cell, V::SpruceYoung, 0.4)
            } else {
                tree(p, cell, V::Bilberry, 1.0)
            }
        })
}

/// The forest beyond: as many of its spots as the budget allows.
fn far_trees(site: &Site, budget: usize) -> Vec<Tree> {
    let square = site.valley.square;
    let spots: Vec<_> = jittered(square, REACH_M, 19.0)
        .filter_map(|(cell, p)| {
            if apart(p, square) < NEAR_FOREST_M {
                return None;
            }
            let weight = density(site.valley, p) * woodland(site.valley, p).max(0.35);
            (weight > 0.02 && site.open(p)).then_some((cell, p, weight))
        })
        .collect();
    let total: f32 = spots.iter().map(|s| s.2).sum();
    let share = budget as f32 / total.max(1.0);
    spots
        .iter()
        .filter(|(cell, _, weight)| hash(cell.0, cell.1, 151) < share * weight)
        .take(budget)
        .map(|&(cell, p, _)| timber(cell, p))
        .collect()
}

/// What the woodcutters leave where they work.
fn cuttings<'a>(site: &'a Site) -> impl Iterator<Item = Tree> + 'a {
    let sites = &site.valley.forest_sites;
    sites
        .iter()
        .flat_map(move |&at| jittered(at, FELLING_M, 9.0).map(move |c| (at, c)))
        .filter(move |&(at, (cell, p))| {
            apart(p, at) < FELLING_M && hash(cell.0, cell.1, 152) < 0.2 && site.open(p)
        })
        .map(|(_, (cell, p))| {
            let kinds = [V::StumpA, V::StumpA, V::StumpB, V::StumpB, V::Fallen];
            tree(p, cell, pick(&kinds, hash(cell.0, cell.1, 153)), 1.0)
        })
}

fn forest(site: &Site) -> Vec<Tree> {
    let mut out = near_trees(site);
    out.extend(cuttings(site));
    out.extend(undergrowth(site));
    out.truncate(MOST_FOREST);
    let beyond = far_trees(site, MOST_FOREST - out.len());
    out.extend(beyond);
    out
}

// ---- snow --------------------------------------------------------------------

/// Plants of the snow land at most.
const MOST_FELL: usize = 18_000;
/// Thickets are placed this far from the village, metres.
const THICKET_REACH_M: f32 = 2_200.0;
/// How far round a point the ground is compared to find hollows, metres.
const HOLLOW_M: f32 = 140.0;

/// How well a spot is out of the wind, 0..=1: in a hollow, by the water, or
/// where the sim has woods.
fn shelter(site: &Site, p: [f32; 2]) -> f32 {
    let around = [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]]
        .iter()
        .map(|d: &[f32; 2]| {
            site.valley
                .height_at([p[0] + d[0] * HOLLOW_M, p[1] + d[1] * HOLLOW_M])
        })
        .sum::<f32>()
        / 4.0;
    let hollow = smooth(0.0, 2.5, around - site.valley.height_at(p));
    let bank = 1.0 - smooth(100.0, 320.0, site.river_distance(p));
    hollow
        .max(0.8 * bank)
        .max(woodland(site.valley, p))
        .max(0.3)
}

fn scrub_of(site: &Site, cell: (i32, i32), p: [f32; 2]) -> Tree {
    let n = hash(cell.0, cell.1, 160);
    let kinds: &[Variant] = if site.river_distance(p) < 260.0 {
        &[V::Willow, V::Willow, V::DwarfBirch]
    } else {
        &[V::DwarfBirch, V::DwarfBirch, V::DwarfBirch, V::Juniper]
    };
    // Trees only where the sim has wood, and stunted.
    if woodland(site.valley, p) > 0.5 && n > 0.62 {
        tree(p, cell, V::SpruceBent, 0.9)
    } else if n > 0.93 {
        tree(p, cell, V::BentBirch, 0.9)
    } else {
        tree(p, cell, pick(kinds, hash(cell.0, cell.1, 161)), 1.15)
    }
}

/// Thickets of dwarf birch and willow where the wind lets them.
fn thickets(site: &Site<'_>) -> impl Iterator<Item = Tree> {
    let square = site.valley.square;
    jittered(square, THICKET_REACH_M, 52.0)
        .filter(move |&(cell, p)| {
            let patch = smooth(-0.3, 0.4, noise(p, 180.0, 162));
            let near = 1.0 - 0.6 * smooth(800.0, THICKET_REACH_M, apart(p, square));
            let chance = shelter(site, p) * (0.1 + 0.8 * patch) * near;
            rocky(site, p) < 0.5 && hash(cell.0, cell.1, 163) < chance
        })
        .flat_map(|(cell, centre)| {
            let count = 5 + (hash(cell.0, cell.1, 164) * 16.0) as i32;
            clump(cell, centre, count, 14.0)
        })
        .filter(move |&(_, p)| site.garden(p, 2.0))
        .map(move |(cell, p)| scrub_of(site, cell, p))
}

/// Heath and a lone juniper on the open ground, a bent birch by some houses.
fn open_fell(site: &Site<'_>) -> impl Iterator<Item = Tree> {
    let heath = jittered(site.valley.square, 600.0, 15.0)
        .filter(|&(cell, p)| hash(cell.0, cell.1, 165) < 0.1 + 0.25 * noise(p, 70.0, 166))
        .map(|(cell, p)| {
            if hash(cell.0, cell.1, 167) > 0.94 {
                tree(p, cell, V::Juniper, 0.7)
            } else {
                tree(p, cell, V::Heath, 0.9)
            }
        });
    // A few wind-bent birches and bushes stand in the lee of houses.
    let homes = site.valley.homes.iter().enumerate().flat_map(|(n, home)| {
        let n = n as i32;
        (0..4).filter_map(move |k| {
            let angle = FRAC_PI_2 * k as f32 + TAU * hash(n, 2, 168);
            let p = [home[0] + 29.0 * angle.cos(), home[1] + 29.0 * angle.sin()];
            let kind = [V::BentBirch, V::Juniper, V::DwarfBirch, V::DwarfBirch];
            (hash(n, k, 169) < 0.35).then(|| tree(p, (n, k), kind[k as usize], 0.9))
        })
    });
    let dead = jittered(site.valley.square, 1_500.0, 260.0)
        .filter(|&(cell, _)| hash(cell.0, cell.1, 170) < 0.12)
        .map(|(cell, p)| tree(p, cell, V::Dead, 0.35));
    heath
        .chain(homes)
        .chain(dead)
        .filter(move |t| site.garden(t.at, 2.0) && rocky(site, t.at) < 0.5)
}

fn fell(site: &Site) -> Vec<Tree> {
    let mut out: Vec<_> = open_fell(site).collect();
    let room = MOST_FELL.saturating_sub(out.len());
    out.extend(thickets(site).take(room));
    out
}
