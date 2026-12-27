//! Trees, bushes and hedges: a few grown individuals, each shared by thousands
//! of plants at four levels of detail, see `stand`. What grows in each homeland
//! is in `flora`; the valley's own rule is here: woods are thick at the village
//! edge and where woodcutters work and thin with distance, with a ragged edge of
//! bushes and young trees; hedgerows run along fields, orchards and old oaks
//! stand between the houses. Where a plant stands is decoration.

use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::camera::visibility::VisibilityRange;
use bevy::prelude::*;
use kepler_sim::valley::{Field, Valley};
use kepler_sim::works::Works;

use super::ground::Snow;
use super::{apart, hash, noise, smooth, woodland};
use crate::bridge::{Phase, Timeline};
use crate::made::Made;
use crate::moving::{ArriveSet, OfLand, on_arrival};
use crate::road::track as road;
use crate::scans::Scans;
use crate::settlement::plan;
use crate::settlement::projects::{self, Felled, ReadVillage, Village};
use crate::settlement::shrines::{self, Sanctuaries};
use crate::space;
use crate::worn;

mod abroad;
mod flora;
mod impostor;
mod material;
mod stand;
mod tree;

use material::Greenery;
use stand::{Plant, Tile, Woods};
use tree::{LODS, Skeleton, Variant};

const MOST_TREES: usize = 12_000;
/// Shrubs and young growth that close the edge of the woods, taken from
/// [`MOST_TREES`], and how far from their tree they stand, metres.
const MOST_UNDERGROWTH: usize = 1_800;
const UNDERGROWTH_M: f32 = 12.0;
/// Loose trees, orchards and hedges, taken from [`MOST_TREES`].
const MOST_LOOSE: usize = 1_600;
/// Spacing of the densest forest, metres.
const SPACING_M: f32 = 17.0;
/// No trees are planted beyond this from the village, metres.
const REACH_M: f32 = 5_500.0;
/// Length of one piece of hedge.
const HEDGE_M: f32 = 6.2;
/// Old stumps lie this close to where woodcutters work.
const FELLING_M: f32 = 260.0;
/// Where one level of detail gives way to the next, metres from the eye, with
/// the width of the dithered change on either side.
const CHANGES_M: [(f32, f32); LODS] = [(60.0, 4.0), (250.0, 9.0), (900.0, 25.0)];
/// How far a length of hedge lies askew of the line, radians.
const HEDGE_TURN: f32 = 0.2;
/// How far a hedge strays from a straight line, and how far from the water the
/// thickets of the bank reach beyond the first of them, metres.
const HEDGE_WANDER_M: f32 = 1.4;
const BACK_M: f32 = 90.0;
/// No tree stands closer to the middle of the river than this, metres.
const BANK_M: f32 = 75.0;

#[derive(Clone, Copy, Debug)]
struct Tree {
    at: [f32; 2],
    variant: Variant,
    size: f32,
    turn: f32,
}

#[derive(Resource)]
pub(super) struct Planted(Handle<Greenery>);

/// The individuals a land grows, and their skeletons in the same order.
struct Stock {
    variants: &'static [Variant],
    skeletons: Vec<Skeleton>,
}

impl Stock {
    fn grow(variants: &'static [Variant]) -> Self {
        Self {
            variants,
            skeletons: variants.iter().map(|&v| tree::grow(v)).collect(),
        }
    }

    /// Where a variant of this land is kept.
    fn index(&self, variant: Variant) -> Option<usize> {
        self.variants.iter().position(|&v| v == variant)
    }
}

/// Where the plants of one world may go.
struct Site<'a> {
    valley: &'a Valley,
    /// The river within reach of the village.
    river: Vec<[f32; 2]>,
    lanes: Lanes,
    /// Beyond this from the river nothing green grows, metres.
    green_half: f32,
}

impl<'a> Site<'a> {
    fn of(valley: &'a Valley) -> Self {
        let river = valley
            .river
            .iter()
            .copied()
            .filter(|p| apart(*p, valley.square) < REACH_M + 300.0)
            .collect();
        let ground = &valley.homeland.profile().terrain;
        Self {
            valley,
            river,
            lanes: Lanes::of(valley),
            green_half: ground.green_half.unwrap_or(f32::MAX),
        }
    }

    fn river_distance(&self, p: [f32; 2]) -> f32 {
        self.river
            .windows(2)
            .map(|s| to_segment(p, s[0], s[1]))
            .fold(f32::MAX, f32::min)
    }

    /// Open country, well away from the village.
    fn open(&self, p: [f32; 2]) -> bool {
        open(self.valley, &self.river, p) && self.lanes.clear(p, 5.0)
    }

    /// Between the houses, with `room` metres round the plant.
    fn garden(&self, p: [f32; 2], room: f32) -> bool {
        garden(self.valley, &self.river, &self.lanes, p, room)
    }
}

fn to_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (p, a, b) = (Vec2::from(p), Vec2::from(a), Vec2::from(b));
    let along = b - a;
    let t = ((p - a).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + along * t)
}

/// A point in a field's own frame.
fn in_field(field: &Field, p: [f32; 2]) -> Vec2 {
    let turn = Vec2::from_angle(-field.angle);
    turn.rotate(Vec2::from(p) - Vec2::from(field.centre))
}

/// Whether a tree may stand here: not on fields, houses, the square or water.
fn open(valley: &Valley, river: &[[f32; 2]], p: [f32; 2]) -> bool {
    apart(p, valley.square) > 130.0
        && valley.homes.iter().all(|h| apart(*h, p) > 28.0)
        && valley.workshops.iter().all(|w| apart(*w, p) > 40.0)
        && valley.fields.iter().all(|f| {
            let at = in_field(f, p).abs();
            at.x > f.size[0] / 2.0 + 5.0 || at.y > f.size[1] / 2.0 + 5.0
        })
        && river.windows(2).all(|s| to_segment(p, s[0], s[1]) > BANK_M)
}

/// How thickly the forest at a point is planted, 0..=1.
fn density(valley: &Valley, p: [f32; 2]) -> f32 {
    let out = apart(p, valley.square);
    let village = 1.0 - smooth(900.0, REACH_M, out);
    let work = valley
        .forest_sites
        .iter()
        .map(|s| 1.0 - smooth(300.0, 1_100.0, apart(*s, p)))
        .fold(0.0, f32::max);
    village.powi(2).max(work) * (1.0 - smooth(REACH_M - 800.0, REACH_M, out))
}

fn tree(at: [f32; 2], cell: (i32, i32), variant: Variant, size: f32) -> Tree {
    Tree {
        at,
        variant,
        size: size * (0.8 + 0.35 * hash(cell.0, cell.1, 64)),
        turn: TAU * hash(cell.0, cell.1, 65),
    }
}

/// A spot in each cell of a square grid, shaken off the lines.
fn jittered(
    centre: [f32; 2],
    reach: f32,
    step: f32,
) -> impl Iterator<Item = ((i32, i32), [f32; 2])> {
    let n = (reach / step) as i32;
    (-n..=n).flat_map(move |j| {
        (-n..=n).map(move |i| {
            let x = (i as f32 + hash(i, j, 61) - 0.5) * step;
            let y = (j as f32 + hash(i, j, 62) - 0.5) * step;
            ((i, j), [centre[0] + x, centre[1] + y])
        })
    })
}

/// One of a few, chosen by a number in 0..1.
fn pick(of: &[Variant], n: f32) -> Variant {
    of[((n * of.len() as f32) as usize).min(of.len() - 1)]
}

/// What grows at a spot of the woods: stands of one sort a few hundred metres
/// across, bushes and young trees along the edge, stumps where they fell.
fn in_the_woods(valley: &Valley, cell: (i32, i32), p: [f32; 2]) -> Tree {
    use Variant as V;
    let (n, m) = (hash(cell.0, cell.1, 67), hash(cell.0, cell.1, 68));
    let conifers = noise(p, 260.0, 66) + 0.5 * (n - 0.5) > 0.05;
    let felling = valley.forest_sites.iter().any(|s| apart(*s, p) < FELLING_M);
    if felling && m < 0.14 {
        return tree(p, cell, pick(&[V::StumpA, V::StumpB], n), 1.0);
    }
    if m > 0.993 {
        return tree(p, cell, V::Dead, 1.0);
    }
    if m > 0.985 {
        return tree(p, cell, V::Fallen, 1.0);
    }
    if woodland(valley, p) < 0.8 {
        if m < 0.5 {
            return tree(p, cell, pick(&[V::Hawthorn, V::Hazel, V::Scrub], n), 1.0);
        }
        if m < 0.75 {
            let young = if conifers {
                V::SpruceB
            } else {
                pick(&[V::Ash, V::SilverBirchB], n)
            };
            return tree(p, cell, young, 0.5);
        }
    }
    let stand = noise(p, 190.0, 69) + 0.6 * (n - 0.5);
    let kinds: &[Variant] = if conifers {
        if noise(p, 150.0, 70) > 0.35 {
            &[V::Pine]
        } else {
            &[V::SpruceA, V::SpruceB]
        }
    } else if stand > 0.15 {
        &[V::BeechA, V::BeechB]
    } else if stand < -0.4 {
        &[V::Ash, V::OakB]
    } else if noise(p, 120.0, 92) > 0.45 {
        &[V::SilverBirchA, V::SilverBirchB]
    } else {
        &[V::OakA, V::OakB, V::OakC, V::OakA, V::OakC, V::OldOak]
    };
    let variant = pick(kinds, hash(cell.0, cell.1, 60));
    // Under a closed canopy crowns meet; at the edge they stand smaller.
    let size = 0.88 + 0.2 * smooth(0.7, 1.0, woodland(valley, p));
    tree(p, cell, variant, size)
}

/// The woods: as many of the candidate spots as the budget allows.
fn forest_trees(valley: &Valley, river: &[[f32; 2]], lanes: &Lanes, budget: usize) -> Vec<Tree> {
    let spots: Vec<_> = jittered(valley.square, REACH_M, SPACING_M)
        .filter_map(|(cell, p)| {
            let thick = density(valley, p);
            if thick <= 0.0 {
                return None;
            }
            let weight = thick * woodland(valley, p);
            (weight > 0.02 && open(valley, river, p) && lanes.clear(p, 6.0))
                .then_some((cell, p, weight))
        })
        .collect();
    // Scale the chances so that the expected number meets the budget.
    let expected = |k: f32| spots.iter().map(|s| (k * s.2).min(1.0)).sum::<f32>();
    let (mut low, mut high) = (0.0, 50.0);
    for _ in 0..24 {
        let mid = 0.5 * (low + high);
        if expected(mid) > budget as f32 {
            high = mid;
        } else {
            low = mid;
        }
    }
    spots
        .iter()
        .filter(|(cell, _, weight)| hash(cell.0, cell.1, 63) < low * weight)
        .take(budget)
        .map(|&(cell, p, _)| in_the_woods(valley, cell, p))
        .collect()
}

/// Bushes and saplings beside the outer trees, so that no wood stands on
/// bare stems with the meadow seen under it.
fn undergrowth(valley: &Valley, river: &[[f32; 2]], lanes: &Lanes, woods: &[Tree]) -> Vec<Tree> {
    use Variant as V;
    let edge = woods
        .iter()
        .filter(|t| woodland(valley, t.at) < 0.93 && apart(t.at, valley.square) < 2_200.0);
    edge.flat_map(|t| {
        let cell = (t.at[0] as i32, t.at[1] as i32);
        (0..3).filter_map(move |k| {
            let own = (cell.0.wrapping_add(k * 53), cell.1.wrapping_sub(k * 29));
            let angle = TAU * hash(own.0, own.1, 140);
            let reach = UNDERGROWTH_M * (0.35 + 0.65 * hash(own.0, own.1, 141));
            let p = [t.at[0] + reach * angle.cos(), t.at[1] + reach * angle.sin()];
            let n = hash(own.0, own.1, 142);
            let kind = pick(&[V::Scrub, V::Hazel, V::Hazel, V::Hawthorn], n);
            let size = 0.6 + 0.65 * hash(own.0, own.1, 143);
            (open(valley, river, p) && lanes.clear(p, 3.0)).then(|| tree(p, own, kind, size))
        })
    })
    .take(MOST_UNDERGROWTH)
    .collect()
}

/// Every lane there will ever be, to keep trunks and crowns off them.
struct Lanes {
    pieces: Vec<(Vec2, Vec2, f32)>,
    /// All of them lie within `reach` of `middle`: most of the woods need no look.
    middle: Vec2,
    reach: f32,
}

impl Lanes {
    fn of(valley: &Valley) -> Self {
        let tracks = plan::tracks(valley, valley.homes.len());
        let pieces = tracks.iter().enumerate().flat_map(|(n, track)| {
            let half = track.width * 0.5;
            let points = worn::wander(track, n);
            (1..points.len())
                .map(|i| (points[i - 1], points[i], half))
                .collect::<Vec<_>>()
        });
        // And the tracks to the other lands, with room for a cart.
        let out = road::tracks(valley);
        let out = out.iter().flat_map(|track| {
            let ends = track
                .points
                .iter()
                .step_by(3)
                .zip(track.points.iter().skip(3).step_by(3));
            ends.map(|(a, b)| (*a, *b, road::WIDTH_M))
        });
        let pieces: Vec<_> = pieces.chain(out).collect();
        let middle = Vec2::from(valley.square);
        let reach = pieces
            .iter()
            .map(|&(a, b, half)| a.distance(middle).max(b.distance(middle)) + half)
            .fold(0.0, f32::max);
        Self {
            pieces,
            middle,
            reach,
        }
    }

    /// Whether `p` is at least `room` metres from the edge of every lane.
    fn clear(&self, p: [f32; 2], room: f32) -> bool {
        Vec2::from(p).distance(self.middle) > self.reach + room
            || self
                .pieces
                .iter()
                .all(|&(a, b, half)| to_segment(p, a.into(), b.into()) > half + room)
    }
}

/// Hedges along some field edges, with trees standing in them.
fn hedges(valley: &Valley, river: &[[f32; 2]], lanes: &Lanes) -> Vec<Tree> {
    use Variant as V;
    let mut out = Vec::new();
    for (n, field) in valley.fields.iter().enumerate() {
        let n = n as i32;
        let turn = Vec2::from_angle(field.angle);
        let half = Vec2::from(field.size) * 0.5 + Vec2::splat(6.5);
        for side in 0..4i32 {
            if hash(n, side, 71) > 0.5 {
                continue;
            }
            let corner = |k: i32| {
                let sign = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)][(k % 4) as usize];
                half * Vec2::new(sign.0, sign.1)
            };
            let (a, b) = (corner(side), corner(side + 1));
            let count = (a.distance(b) / HEDGE_M).round() as i32;
            for k in 0..count {
                let cell = (n * 4 + side, k);
                let local = a.lerp(b, (k as f32 + 0.5) / count as f32);
                // No hedge was planted by a ruler: it wanders, and here and
                // there a length of it is gone.
                let across = (b - a).perp().normalize_or_zero();
                let local =
                    local + across * HEDGE_WANDER_M * (hash(cell.0, cell.1, 81) - 0.5) * 2.0;
                let p = (Vec2::from(field.centre) + turn.rotate(local)).to_array();
                let chance = hash(cell.0, cell.1, 72);
                let gone = chance > 0.94 || noise(p, 23.0, 87) < -0.45;
                if gone || !open(valley, river, p) || !lanes.clear(p, 2.0) {
                    continue;
                }
                let kind = hash(cell.0, cell.1, 73);
                // Mostly thorn, with a hazel or a young thorn grown out of the
                // line here and there, so it never reads as one clipped wall.
                let mut piece = tree(p, cell, pick(&[V::HedgeA, V::HedgeB], kind), 1.0);
                // Thick and tall in one reach, laid low in the next.
                piece.size =
                    1.0 + 0.45 * noise(p, 31.0, 88) + 0.2 * (hash(cell.0, cell.1, 78) - 0.5);
                piece.turn = field.angle
                    + FRAC_PI_2 * side as f32
                    + HEDGE_TURN * (hash(cell.0, cell.1, 77) - 0.5);
                out.push(piece);
                // A hazel or a young thorn grown up out of the line.
                let grown = hash(cell.0, cell.1, 76);
                if grown > 0.88 {
                    let sort = pick(&[V::Hazel, V::Hawthorn], hash(cell.0, cell.1, 75));
                    out.push(tree(p, cell, sort, 0.6 + 0.4 * hash(cell.0, cell.1, 80)));
                }
                if kind > 0.87 && lanes.clear(p, 5.0) {
                    let kinds = [V::OakA, V::Ash, V::OakC, V::OakB, V::PoplarB];
                    let standard = pick(&kinds, hash(cell.0, cell.1, 79));
                    let size = 0.45 + 0.65 * hash(cell.0, cell.1, 89);
                    out.push(tree(p, cell, standard, size));
                }
            }
        }
    }
    out
}

/// Where an orchard or an old tree may stand between the houses.
fn garden(valley: &Valley, river: &[[f32; 2]], lanes: &Lanes, p: [f32; 2], room: f32) -> bool {
    apart(p, valley.square) > plan::SQUARE_R + room + 4.0
        && valley.homes.iter().all(|h| apart(*h, p) > 26.0)
        && valley.workshops.iter().all(|w| apart(*w, p) > 30.0)
        && valley.fields.iter().all(|f| {
            let at = in_field(f, p).abs();
            at.x > f.size[0] / 2.0 + room || at.y > f.size[1] / 2.0 + room
        })
        && river.windows(2).all(|s| to_segment(p, s[0], s[1]) > BANK_M)
        && lanes.clear(p, room)
}

/// Fruit trees behind some houses, and a few big old trees.
fn gardens(valley: &Valley, river: &[[f32; 2]], lanes: &Lanes) -> Vec<Tree> {
    let mut out: Vec<Tree> = Vec::new();
    for (n, home) in valley.homes.iter().enumerate() {
        let n = n as i32;
        let spot = |k: i32, angle: f32, reach: f32| {
            let a = angle + 0.45 * (hash(n, k, 93) - 0.5);
            let r = reach + 9.0 * hash(n, k, 94);
            [home[0] + r * a.cos(), home[1] + r * a.sin()]
        };
        let angle = TAU * hash(n, 0, 95);
        if hash(n, 0, 96) < 0.2 {
            let p = spot(0, angle + 2.0, 32.0);
            if garden(valley, river, lanes, p, 7.0) {
                out.push(tree(p, (n, 0), Variant::OldOak, 0.8));
            }
        }
        // A few bushes by the back wall.
        for k in 11..14 {
            let p = spot(k, angle + 1.9 * k as f32, 28.0);
            if hash(n, k, 99) < 0.4 && garden(valley, river, lanes, p, 2.0) {
                let bush = [Variant::Hawthorn, Variant::Hazel, Variant::Scrub];
                out.push(tree(p, (n, k), pick(&bush, hash(n, k, 100)), 0.8));
            }
        }
        if hash(n, 0, 97) > 0.7 {
            continue;
        }
        for k in 1..11 {
            let p = spot(
                k,
                angle + 0.33 * (k % 4) as f32,
                26.5 + 5.0 * (k / 4) as f32,
            );
            let free = out.iter().all(|t| apart(t.at, p) > 6.5);
            if free && garden(valley, river, lanes, p, 2.5) {
                out.push(tree(p, (n, k), Variant::Apple, 0.95));
            }
        }
    }
    out
}

/// What one grove is of: mostly one or two sorts, or all look alike.
fn grove_kinds(cell: (i32, i32)) -> [Variant; 3] {
    use Variant as V;
    match (hash(cell.0, cell.1, 95) * 4.0) as u32 {
        0 => [V::OakA, V::OakC, V::OakB],
        1 => [V::BeechA, V::BeechB, V::OakB],
        2 => [V::SilverBirchA, V::SilverBirchB, V::SilverBirchA],
        _ => [V::Ash, V::OakA, V::PoplarB],
    }
}

/// Orchards, hedges, then little groves in the meadows.
fn loose_trees(valley: &Valley, river: &[[f32; 2]], lanes: &Lanes) -> Vec<Tree> {
    use Variant as V;
    let mut out = gardens(valley, river, lanes);
    out.truncate(MOST_LOOSE * 3 / 8);
    out.extend(hedges(valley, river, lanes));
    out.truncate(MOST_LOOSE * 3 / 4);
    // In no order of place: the budget runs out before the groves do, and
    // must not leave one side of the village bare.
    let mut spots: Vec<_> = jittered(valley.square, 1_900.0, 160.0)
        .filter(|(cell, _)| hash(cell.0, cell.1, 74) < 0.3)
        .collect();
    spots.sort_by(|a, b| hash(a.0.0, a.0.1, 91).total_cmp(&hash(b.0.0, b.0.1, 91)));
    let groves = spots
        .into_iter()
        .flat_map(|(cell, centre)| {
            (0..3 + (hash(cell.0, cell.1, 75) * 7.0) as i32).map(move |k| {
                let angle = TAU * hash(cell.0 + k * 101, cell.1, 76);
                let out = 34.0 * hash(cell.0, cell.1 + k * 101, 77);
                let p = [centre[0] + out * angle.cos(), centre[1] + out * angle.sin()];
                let own = (cell.0 + k * 101, cell.1);
                // Big in the middle, scrub round the edge.
                let n = hash(own.0, own.1, 80);
                if out > 22.0 {
                    tree(p, own, pick(&[V::Hawthorn, V::Hazel, V::Scrub], n), 1.0)
                } else {
                    tree(p, own, pick(&grove_kinds(cell), n), 0.85)
                }
            })
        })
        .filter(|t| open(valley, river, t.at) && lanes.clear(t.at, 5.0))
        .take(MOST_LOOSE - out.len());
    out.extend(groves);
    out
}

/// Thickets and trees strung along the river, in stands with open water between.
fn riverside(valley: &Valley, river: &[[f32; 2]], lanes: &Lanes) -> Vec<Tree> {
    use Variant as V;
    let mut out = Vec::new();
    let mut run = 0.0;
    let mut next = 0.0;
    for pair in river.windows(2) {
        let (a, b) = (Vec2::from(pair[0]), Vec2::from(pair[1]));
        let length = a.distance(b);
        let side = (b - a).perp().normalize_or_zero();
        while next < run + length {
            let at = a.lerp(b, (next - run) / length);
            let n = next as i32;
            next += 9.0;
            if at.distance(valley.square.into()) > 2_600.0 {
                continue;
            }
            for bank in [-1, 1] {
                let cell = (n, bank);
                // Mostly by the water, some well back from it, and never in file.
                let back = BANK_M + 1.0 + BACK_M * hash(n, bank, 82).powi(3);
                let slide = (b - a).normalize_or_zero() * 9.0 * (hash(n, bank, 86) - 0.5);
                let p = at + slide + side * bank as f32 * back;
                let p = p.to_array();
                // Stands a stone's throw long, and gaps as wide.
                let stand =
                    noise(p, 95.0, 83) + 0.5 * noise(p, 37.0, 90) + 0.7 * (hash(n, bank, 84) - 0.5);
                if stand < 0.12 || !open(valley, river, p) || !lanes.clear(p, 9.0) {
                    continue;
                }
                let kind = hash(n, bank, 85);
                // Tall in the heart of a stand, low at its ends.
                let size = 0.55 + smooth(0.1, 0.9, stand) * 0.6;
                out.push(if kind < 0.6 {
                    let bush = pick(&[V::Hazel, V::Scrub, V::Hawthorn], kind / 0.6);
                    tree(p, cell, bush, size + 0.25)
                } else {
                    // Willows at the water; poplars stand a stretch together.
                    let tall = if noise(p, 170.0, 94) > 0.4 {
                        pick(&[V::PoplarA, V::PoplarB], (kind - 0.6) / 0.4)
                    } else if back < BANK_M + 30.0 {
                        pick(
                            &[V::WillowA, V::WillowB, V::WillowA, V::Ash],
                            (kind - 0.6) / 0.4,
                        )
                    } else {
                        pick(&[V::Ash, V::OakB, V::OakA, V::BeechB], (kind - 0.6) / 0.4)
                    };
                    tree(p, cell, tall, size)
                });
            }
        }
        run += length;
    }
    out
}

/// The plants of the valley: orchards, hedges, groves, thickets by the river
/// and woods.
fn english(site: &Site) -> Vec<Tree> {
    let (valley, river, lanes) = (site.valley, &site.river, &site.lanes);
    let mut trees = loose_trees(valley, river, lanes);
    trees.extend(riverside(valley, river, lanes));
    let budget = MOST_TREES - trees.len() - MOST_UNDERGROWTH;
    let woods = forest_trees(valley, river, lanes, budget);
    trees.extend(undergrowth(valley, river, lanes, &woods));
    trees.extend(woods);
    trees
}

/// Everything that grows in a world, by the rule of its homeland.
fn plant(valley: &Valley) -> Vec<Tree> {
    (flora::of(valley.homeland).plant)(&Site::of(valley))
}

/// What is up to this high can be in an animal's way, metres.
const HEAD_HIGH_M: f32 = 2.4;

/// How far from its foot a plant of this size reaches at the height of an animal.
fn girth(skeleton: &Skeleton, size: f32) -> f32 {
    let limbs = skeleton.limbs.iter().flat_map(|l| l.path.iter());
    let cards = skeleton.cards.iter().flat_map(|c| {
        let tip = c.foot + c.along - Vec3::Y * c.droop;
        [(c.foot, 0.0), (tip, 0.0)]
    });
    limbs
        .copied()
        .chain(cards)
        .filter(|(at, _)| at.y * size < HEAD_HIGH_M)
        .map(|(at, thick)| (at.xz().length() + thick) * size)
        .fold(0.0, f32::max)
}

/// Where everything a land grows stands, in valley metres, and how much room it
/// takes up down among the animals.
pub fn standing(valley: &Valley) -> Vec<([f32; 2], f32)> {
    let mut grown: BTreeMap<u32, Skeleton> = BTreeMap::new();
    plant(valley)
        .iter()
        .map(|t| {
            let skeleton = grown
                .entry(t.variant as u32)
                .or_insert_with(|| tree::grow(t.variant));
            (t.at, girth(skeleton, t.size * stand::width(t)))
        })
        .collect()
}

/// The band of distances in which a grown level of detail shows. Beyond the last
/// the pictures take over.
fn range(changes: &[(f32, f32); LODS], lod: usize) -> VisibilityRange {
    let change = |i: usize| {
        let (at, half) = changes[i];
        (at - half)..(at + half)
    };
    VisibilityRange {
        start_margin: if lod == 0 { 0.0..0.0 } else { change(lod - 1) },
        end_margin: change(lod),
        use_aabb: false,
    }
}

/// The woods of a land as they are found, before anything is on screen.
pub(crate) struct Grove {
    grown: Grown,
    pictures: Image,
    far: Vec<stand::Far>,
    near: stand::Seedlings,
}

impl Grove {
    pub fn of(valley: &Valley, world: &kepler_sim::World) -> Self {
        let started = std::time::Instant::now();
        let stock = Stock::grow(flora::of(valley.homeland).variants);
        let (pictures, frames) = impostor::bake(&stock);
        let all: Vec<_> = plant(valley)
            .iter()
            .map(|tree| stand::placed(valley, tree))
            .collect();
        let felled = cleared(valley, &world.works, Some(&Sanctuaries::of(world)));
        let gone: Vec<bool> = all.iter().map(|p| is_felled(valley, &felled, p)).collect();
        let trees = left(&all, &gone);
        let far = stand::pictures(&trees, &stock, &frames);
        let near = stand::Seedlings::of(&trees, &stock);
        info!(
            "{} plants grown in {:.2} s",
            trees.len(),
            started.elapsed().as_secs_f32()
        );
        let grown = Grown {
            all,
            gone,
            felled,
            stock,
            frames,
            material: Handle::default(),
        };
        Self {
            grown,
            pictures,
            far,
            near,
        }
    }
}

pub(super) fn spawn(
    timeline: Res<Timeline>,
    server: Res<AssetServer>,
    made: Option<ResMut<Made>>,
    mut scans: ResMut<Scans>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<Greenery>>,
) {
    let made = made.and_then(|mut m| m.grove.take());
    let grove = made.unwrap_or_else(|| Grove::of(timeline.valley(), timeline.world()));
    let flora = flora::of(timeline.valley().homeland);
    let leaves = material::load_scans(&server, flora.leaves);
    scans.await_image(&leaves);
    let material = materials.add(material::material(leaves, images.add(grove.pictures)));
    commands.insert_resource(Planted(material.clone()));
    let of = OfLand::of(&timeline);
    stand::spawn_pictures(&mut commands, grove.far, &mut meshes, &material, of);
    let mut woods = Woods::plant(grove.near, flora.changes_m, &mut meshes);
    woods.of = of;
    commands.insert_resource(woods);
    commands.insert_resource(Grown {
        material,
        ..grove.grown
    });
}

/// Every plant the land grows, and which the village has cut down.
#[derive(Resource)]
struct Grown {
    all: Vec<Plant>,
    gone: Vec<bool>,
    felled: Vec<Felled>,
    stock: Stock,
    frames: Vec<Option<impostor::Picture>>,
    material: Handle<Greenery>,
}

/// Where no tree stands: at what was built or cleared, and about the shrines.
fn cleared(valley: &Valley, works: &Works, sanctuaries: Option<&Sanctuaries>) -> Vec<Felled> {
    let mut all = projects::felled(valley, works);
    for stand in sanctuaries.iter().flat_map(|s| &s.shrines) {
        let at = valley.shrine(stand.god, stand.built_of);
        all.push(Felled::Disc(at, shrines::FELLED_M));
    }
    all
}

fn is_felled(valley: &Valley, felled: &[Felled], plant: &Plant) -> bool {
    let at = space::to_valley(valley, plant.transform.translation);
    felled.iter().any(|f| f.holds(at))
}

fn left(all: &[Plant], gone: &[bool]) -> Vec<Plant> {
    let standing = all.iter().zip(gone).filter(|(_, gone)| !**gone);
    standing.map(|(p, _)| *p).collect()
}

/// Cut the trees where the village has built or cleared, and let them stand
/// again where it has not yet. Only the cells and tiles touched are remade.
fn fell(
    timeline: Res<Timeline>,
    village: Res<Village>,
    sanctuaries: Option<Res<Sanctuaries>>,
    mut grown: ResMut<Grown>,
    mut woods: ResMut<Woods>,
    tiles: Query<(Entity, &Tile)>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let valley = timeline.valley();
    let felled = cleared(valley, &village.works, sanctuaries.as_deref());
    if felled == grown.felled {
        return;
    }
    let gone: Vec<bool> = grown
        .all
        .iter()
        .map(|p| is_felled(valley, &felled, p))
        .collect();
    let changed = || {
        let pairs = grown.all.iter().zip(gone.iter().zip(&grown.gone));
        pairs.filter(|(_, (now, was))| now != was).map(|(p, _)| p)
    };
    let cells: BTreeSet<_> = changed()
        .map(|p| Woods::cell(p.transform.translation))
        .collect();
    let squares: BTreeSet<_> = changed()
        .map(|p| stand::tile_of(p.transform.translation))
        .collect();
    let trees = left(&grown.all, &gone);
    let mut within: BTreeMap<_, Vec<Plant>> = cells.iter().map(|c| (*c, Vec::new())).collect();
    for plant in &trees {
        if let Some(cell) = within.get_mut(&Woods::cell(plant.transform.translation)) {
            cell.push(*plant);
        }
    }
    for (cell, plants) in within {
        woods.regrow(&mut commands, cell, plants);
    }
    for (entity, tile) in &tiles {
        if squares.contains(&tile.0) {
            commands.entity(entity).despawn();
        }
    }
    let again: Vec<_> = trees
        .iter()
        .filter(|p| squares.contains(&stand::tile_of(p.transform.translation)))
        .copied()
        .collect();
    let remade = stand::pictures(&again, &grown.stock, &grown.frames);
    let of = OfLand::of(&timeline);
    stand::spawn_pictures(&mut commands, remade, &mut meshes, &grown.material, of);
    grown.gone = gone;
    grown.felled = felled;
}

/// Share of a land's broadleaves that stand without leaves in a month.
pub(super) fn leafless(homeland: kepler_sim::Homeland, month: u8) -> f32 {
    let months = &flora::of(homeland).leaf_months;
    material::season(months[usize::from(month.clamp(1, 12)) - 1]).bare
}

pub(super) fn follow(
    timeline: Res<Timeline>,
    snow: Res<Snow>,
    planted: Res<Planted>,
    mut materials: ResMut<Assets<Greenery>>,
) {
    let flora = flora::of(timeline.valley().homeland);
    let month = usize::from(timeline.date().month.clamp(1, 12));
    let mut wanted = material::season(flora.leaf_months[month - 1]);
    wanted.snow = f32::from(snow.0) / 8.0;
    let (at, half) = flora.changes_m[LODS - 1];
    wanted.pictures_from = at - half;
    if materials
        .get(&planted.0)
        .is_some_and(|m| m.extension.season != wanted)
        && let Some(mut material) = materials.get_mut(&planted.0)
    {
        material.extension.season = wanted;
    }
}

pub(super) fn plugin(app: &mut App) {
    on_arrival(app, spawn.in_set(ArriveSet::Build));
    app.add_plugins(material::plugin)
        .init_resource::<Village>()
        .add_systems(Update, follow.in_set(Phase::Show))
        .add_systems(
            Update,
            fell.run_if(
                resource_changed::<Village>.or_else(resource_exists_and_changed::<Sanctuaries>),
            )
            .after(ReadVillage)
            .in_set(Phase::Show),
        )
        // After the camera has been placed.
        .add_systems(
            PostUpdate,
            (stand::stream, stand::litter)
                .chain()
                .before(TransformSystems::Propagate),
        );
}

#[cfg(test)]
mod tests {
    use super::*;
    use kepler_sim::Homeland;

    fn worlds(seeds: [u64; 2]) -> impl Iterator<Item = (Homeland, Valley)> {
        Homeland::ALL
            .into_iter()
            .flat_map(move |land| seeds.map(|seed| (land, Valley::generate_in(land, seed))))
    }

    #[test]
    fn the_budget_holds_and_nothing_grows_on_fields_homes_or_the_river() {
        for (land, valley) in worlds([1, 7]) {
            let trees = plant(&valley);
            let most = flora::most(land);
            println!("{land}: {} plants", trees.len());
            assert!((1_000..=most).contains(&trees.len()), "{land}");
            // A rule that hits its cap has cut off one side of the country.
            if matches!(land, Homeland::Desert | Homeland::Snow) {
                assert!(trees.len() < flora::most(land), "{land}: {}", trees.len());
            }
            let site = Site::of(&valley);
            let stock = flora::of(land).variants;
            for t in &trees {
                assert!(stock.contains(&t.variant), "{land}: {:?}", t.variant);
                assert!(valley.homes.iter().all(|h| apart(*h, t.at) > 25.0));
                assert!(valley.fields.iter().all(|f| {
                    let at = in_field(f, t.at).abs();
                    at.x > f.size[0] / 2.0 || at.y > f.size[1] / 2.0
                }));
                assert!(site.river_distance(t.at) > BANK_M, "{land}");
            }
        }
    }

    #[test]
    fn nothing_stands_on_a_lane_or_the_square() {
        for (land, valley) in worlds([7, 3]) {
            let lanes = Lanes::of(&valley);
            let trees = plant(&valley);
            assert!(trees.iter().all(|t| lanes.clear(t.at, 1.0)), "{land}");
            assert!(
                trees
                    .iter()
                    .all(|t| apart(t.at, valley.square) > plan::SQUARE_R),
                "{land}"
            );
        }
        let trees = plant(&Valley::generate(7));
        assert!(trees.iter().any(|t| t.variant == Variant::Apple));
        assert!(trees.iter().any(|t| t.variant == Variant::HedgeA));
    }

    #[test]
    fn each_land_has_its_own_plants() {
        use Variant as V;
        for (land, valley) in worlds([7, 3]) {
            let trees = plant(&valley);
            let share = |of: &[V]| {
                let n = trees.iter().filter(|t| of.contains(&t.variant)).count();
                n as f32 / trees.len() as f32
            };
            let palms = [V::PalmA, V::PalmB, V::PalmTall, V::PalmYoung];
            let conifers = [V::SpruceTall, V::SpruceMid, V::Pine, V::PineTall];
            match land {
                Homeland::Desert => {
                    assert!(share(&palms) > 0.3, "{}", share(&palms));
                    let green = valley.homeland.profile().terrain.green_half;
                    let site = Site::of(&valley);
                    let beyond: Vec<_> = trees
                        .iter()
                        .filter(|t| site.river_distance(t.at) > green.unwrap_or(f32::MAX))
                        .collect();
                    assert!(beyond.iter().all(|t| t.variant == V::Acacia));
                    assert!(beyond.len() < 200, "{}", beyond.len());
                }
                Homeland::Woods => {
                    assert!(share(&conifers) > 0.3, "{}", share(&conifers));
                    assert!(share(&[V::StumpA, V::StumpB]) > 0.01);
                }
                Homeland::Snow => assert!(share(&[V::DwarfBirch, V::Willow]) > 0.3),
                Homeland::Valley => assert!(share(&palms) == 0.0),
            }
        }
    }

    #[test]
    fn broad_crowns_are_bare_in_winter_and_turned_in_autumn() {
        use material::season;
        for month in [12, 1, 2] {
            assert!(season(month).bare >= 1.0, "{month}");
        }
        assert!(season(3).bare > 0.8);
        assert!(season(6).bare == 0.0 && season(6).autumn == 0.0);
        assert!(season(10).autumn > 0.5 && season(10).bare < 0.3);
        assert!(season(4).blossom > 0.5);
        // Spring comes later to the snow land.
        let late = |month: usize| season(flora::of(Homeland::Snow).leaf_months[month - 1]);
        assert!(late(4).bare >= 1.0 && late(5).bare > 0.8 && late(7).bare == 0.0);
    }

    /// Counted, as nothing here can time a frame: what the levels of detail
    /// send to the screen at worst, before shadows.
    #[test]
    fn no_view_has_more_than_600_000_triangles() {
        for (land, valley) in worlds([1, 7]) {
            let flora = flora::of(land);
            let stock = Stock::grow(flora.variants);
            let count: Vec<Vec<usize>> = stock
                .skeletons
                .iter()
                .map(|grown| {
                    let mut of: Vec<_> = (0..LODS)
                        .map(|l| tree::mesh(grown, l).triangles())
                        .collect();
                    of.push(2);
                    of
                })
                .collect();
            let trees: Vec<_> = plant(&valley)
                .iter()
                .filter_map(|t| stock.index(t.variant).map(|i| (t.at, t.variant, i)))
                .collect();
            let mut worst = 0;
            // Eyes over the village, over the woods, and looking far.
            let mut places = vec![valley.square];
            places.extend(valley.forest_sites.iter().copied());
            for place in places {
                for (eye_high, way) in (0..8).flat_map(|w| [(10.0, w), (120.0, w), (400.0, w)]) {
                    let ahead = Vec2::from_angle(way as f32 * TAU / 8.0);
                    let sum: usize = trees
                        .iter()
                        .map(|&(at, variant, kind)| {
                            let to = Vec2::from(at) - Vec2::from(place);
                            // A wider wedge than the camera sees.
                            if to.length() > 40.0 && to.normalize().dot(ahead) < 0.7 {
                                return 0;
                            }
                            let d = to.length().hypot(eye_high);
                            let lod = flora.changes_m.iter().filter(|c| d > c.0).count();
                            if !variant.pictured() && lod > 1 {
                                0
                            } else {
                                count[kind][lod]
                            }
                        })
                        .sum();
                    worst = worst.max(sum);
                }
            }
            println!("{land}: at most {worst} triangles of plants in view");
            assert!(worst <= 600_000, "{land}: {worst}");
        }
    }

    #[test]
    fn the_trees_make_way_for_works_and_come_back_after_them() {
        use crate::bridge::{Moment, world_in};
        use crate::settlement::projects::tests::{everything, floors};
        use bevy::ecs::system::RunSystemOnce;
        use kepler_sim::works::{WorkKind, Works};

        let now = Moment {
            years: 0,
            date: [6, 1],
            hour: 12,
            rain: false,
        };
        for land in Homeland::ALL {
            let timeline = Timeline::of(world_in(land, 7, now));
            let valley = timeline.valley().clone();
            let flora = flora::of(land);
            let stock = Stock::grow(flora.variants);
            let all: Vec<Plant> = plant(&valley)
                .iter()
                .map(|t| stand::placed(&valley, t))
                .collect();
            let mut world = World::new();
            let mut meshes = Assets::<Mesh>::default();
            world.insert_resource(Woods::new(&all, &stock, flora.changes_m, &mut meshes));
            world.insert_resource(meshes);
            world.insert_resource(timeline);
            world.insert_resource(Grown {
                gone: vec![false; all.len()],
                felled: Vec::new(),
                frames: vec![None; flora.variants.len()],
                material: default(),
                all,
                stock,
            });
            // The plants that grow, each by where it stands.
            let grow = |world: &World| {
                let woods = world.resource::<Woods>();
                let mut at: Vec<_> = woods
                    .plants()
                    .map(|p| p.transform.translation.to_array().map(f32::to_bits))
                    .collect();
                at.sort_unstable();
                at
            };
            let before = grow(&world);
            world.insert_resource(Village {
                works: everything(),
            });
            world.run_system_once(fell).unwrap();
            assert!(grow(&world).len() < before.len(), "{land}: nothing felled");

            let channel = projects::channel(&valley);
            for plant in world.resource::<Woods>().plants() {
                let root = plant.transform.translation;
                let p = space::to_valley(&valley, root);
                assert!(
                    channel
                        .windows(2)
                        .all(|s| to_segment(p, s[0].into(), s[1].into()) > 1.5),
                    "{land}: a trunk in the channel at {p:?}"
                );
                for work in &everything().built {
                    if work.kind == WorkKind::Clearing {
                        let field = &valley.clearings[work.nth as usize];
                        let inside = in_field(field, p).abs();
                        assert!(
                            !inside.cmple(Vec2::from(field.size) * 0.5).all(),
                            "{land}: a trunk in clearing {} at {p:?}",
                            work.nth
                        );
                        continue;
                    }
                    let frame = projects::site_transform(&valley, work.kind, work.nth);
                    let local = frame.to_matrix().inverse().transform_point3(root).xz();
                    for (at, half) in floors(work.kind, land) {
                        assert!(
                            !(local - at).abs().cmple(half).all(),
                            "{land}: a trunk in the {} at {p:?}",
                            work.kind.title()
                        );
                    }
                }
            }

            world.insert_resource(Village {
                works: Works::default(),
            });
            world.run_system_once(fell).unwrap();
            assert_eq!(grow(&world), before, "{land}: the trees do not come back");
        }
    }

    #[test]
    fn no_tree_stands_about_a_shrine() {
        use crate::settlement::shrine::Shape;
        use kepler_sim::gods::{Feeling, God};

        for (_, valley) in worlds([7, 11]) {
            let stand = shrines::Stand {
                god: God::Rival,
                built_of: Feeling::Trust,
                shape: Shape::Standing,
            };
            let all = Sanctuaries {
                shrines: vec![stand],
                ..default()
            };
            let at = valley.shrine(God::Rival, Feeling::Trust);
            let near = [at[0] + 8.0, at[1]];
            let works = Works::default();
            let felled = cleared(&valley, &works, Some(&all));
            assert!(felled.iter().any(|f| f.holds(near)));
            let before = cleared(&valley, &works, None);
            assert_eq!(felled.len(), before.len() + 1);
        }
    }
}
