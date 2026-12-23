//! Trees: a handful of low-poly meshes, each shared by thousands of entities.
//! Thick at the village edge of the woods and where woodcutters work, thinning
//! with distance; a few loose trees and hedges near the village, and tufts of
//! long grass right around it.

use std::f32::consts::TAU;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use kepler_sim::valley::{Field, Valley};

use super::{Builder, apart, hash, matte, smooth, srgb, woodland};
use crate::bridge::{Phase, Timeline, day_passed};
use crate::space;

const MOST_TREES: usize = 12_000;
/// Loose trees and hedge bushes, taken from [`MOST_TREES`].
const MOST_LOOSE: usize = 1_600;
/// Spacing of the densest forest, metres.
const SPACING_M: f32 = 17.0;
/// Tufts of long grass, only close to the village, so the meadow has a grain.
const TUFTS: usize = 2_500;
const TUFT_REACH_M: f32 = 650.0;
/// No trees are planted beyond this from the village, metres.
const REACH_M: f32 = 5_500.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Fir,
    Oak,
    Bush,
    Tuft,
}

#[derive(Clone, Copy, Debug)]
struct Tree {
    at: [f32; 2],
    kind: Kind,
    size: f32,
    turn: f32,
}

/// The material of the leaves that change with the year.
#[derive(Resource)]
pub(super) struct Leaves(Handle<StandardMaterial>);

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
        && river.windows(2).all(|s| to_segment(p, s[0], s[1]) > 75.0)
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

fn tree(at: [f32; 2], cell: (i32, i32), kind: Kind, size: f32) -> Tree {
    Tree {
        at,
        kind,
        size: size * (0.75 + 0.5 * hash(cell.0, cell.1, 64)),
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

/// The woods: as many of the candidate spots as the budget allows.
fn forest_trees(valley: &Valley, river: &[[f32; 2]], budget: usize) -> Vec<Tree> {
    let spots: Vec<_> = jittered(valley.square, REACH_M, SPACING_M)
        .filter_map(|(cell, p)| {
            let thick = density(valley, p);
            if thick <= 0.0 {
                return None;
            }
            let weight = thick * woodland(valley, p);
            (weight > 0.02 && open(valley, river, p)).then_some((cell, p, weight))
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
        .map(|&(cell, p, _)| {
            // Stands of one kind, a few hundred metres across.
            let fir = super::noise(p, 260.0, 66) + 0.5 * (hash(cell.0, cell.1, 67) - 0.5) > 0.0;
            tree(p, cell, if fir { Kind::Fir } else { Kind::Oak }, 1.0)
        })
        .collect()
}

/// Hedges along some field edges, then little groves in the meadows.
fn loose_trees(valley: &Valley, river: &[[f32; 2]]) -> Vec<Tree> {
    let mut out = Vec::new();
    for (n, field) in valley.fields.iter().enumerate() {
        let n = n as i32;
        let turn = Vec2::from_angle(field.angle);
        let half = Vec2::from(field.size) * 0.5 + Vec2::splat(7.0);
        for side in 0..4i32 {
            if hash(n, side, 71) > 0.3 {
                continue;
            }
            let corner = |k: i32| {
                let sign = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)][(k % 4) as usize];
                half * Vec2::new(sign.0, sign.1)
            };
            let (a, b) = (corner(side), corner(side + 1));
            let count = (a.distance(b) / 9.0) as i32;
            for k in 0..count {
                let local = a.lerp(b, (k as f32 + 0.5) / count as f32);
                let p = (Vec2::from(field.centre) + turn.rotate(local)).to_array();
                let cell = (n * 4 + side, k);
                if hash(cell.0, cell.1, 72) < 0.75 && open(valley, river, p) {
                    let tall = hash(cell.0, cell.1, 73) > 0.9;
                    let kind = if tall { Kind::Oak } else { Kind::Bush };
                    out.push(tree(p, cell, kind, if tall { 0.8 } else { 1.0 }));
                }
            }
        }
    }
    out.truncate(MOST_LOOSE / 2);
    let groves = jittered(valley.square, 1_900.0, 160.0)
        .filter(|(cell, _)| hash(cell.0, cell.1, 74) < 0.3)
        .flat_map(|(cell, centre)| {
            (0..2 + (hash(cell.0, cell.1, 75) * 7.0) as i32).map(move |k| {
                let angle = TAU * hash(cell.0 + k * 101, cell.1, 76);
                let out = 34.0 * hash(cell.0, cell.1 + k * 101, 77);
                let p = [centre[0] + out * angle.cos(), centre[1] + out * angle.sin()];
                tree(p, (cell.0 + k * 101, cell.1), Kind::Oak, 0.85)
            })
        })
        .filter(|t| open(valley, river, t.at))
        .take(MOST_LOOSE - out.len());
    out.extend(groves);
    out
}

/// Long grass in drifts; clear of houses, the square, fields and water.
fn tufts(valley: &Valley, river: &[[f32; 2]]) -> Vec<Tree> {
    jittered(valley.square, TUFT_REACH_M, 9.0)
        .filter(|&(_, p)| apart(p, valley.square) < TUFT_REACH_M && super::noise(p, 60.0, 91) > 0.2)
        .filter(|&(cell, p)| hash(cell.0, cell.1, 92) < 0.6 && meadow(valley, river, p))
        .take(TUFTS)
        .map(|(cell, p)| tree(p, cell, Kind::Tuft, 1.0))
        .collect()
}

/// Like [`open`], but grass may grow much closer to things than trees.
fn meadow(valley: &Valley, river: &[[f32; 2]], p: [f32; 2]) -> bool {
    apart(p, valley.square) > 70.0
        && valley.homes.iter().all(|h| apart(*h, p) > 12.0)
        && valley.workshops.iter().all(|w| apart(*w, p) > 20.0)
        && valley.fields.iter().all(|f| {
            let at = in_field(f, p).abs();
            at.x > f.size[0] / 2.0 + 3.0 || at.y > f.size[1] / 2.0 + 3.0
        })
        && river.windows(2).all(|s| to_segment(p, s[0], s[1]) > 60.0)
}

fn plant(valley: &Valley) -> Vec<Tree> {
    let river: Vec<_> = valley
        .river
        .iter()
        .copied()
        .filter(|p| apart(*p, valley.square) < REACH_M + 300.0)
        .collect();
    let mut trees = loose_trees(valley, &river);
    let woods = forest_trees(valley, &river, MOST_TREES - trees.len());
    trees.extend(woods);
    trees.extend(tufts(valley, &river));
    trees
}

/// A ring of points around the y axis.
fn ring(sides: usize, radius: f32, y: f32) -> impl Iterator<Item = Vec3> {
    (0..=sides).map(move |i| {
        let a = TAU * (i % sides) as f32 / sides as f32;
        Vec3::new(radius * a.cos(), y, -radius * a.sin())
    })
}

/// A band between two circles: a cone when the upper radius is zero.
fn band(mesh: &mut Builder, sides: usize, low: (f32, f32), high: (f32, f32), colour: [Vec3; 2]) {
    let lean = (low.0 - high.0) / (high.1 - low.1);
    let points = ring(sides, low.0, low.1).zip(ring(sides, high.0, high.1));
    let mut previous = None;
    for (i, (a, b)) in points.enumerate() {
        let angle = TAU * (i % sides) as f32 / sides as f32;
        let normal = Vec3::new(angle.cos(), lean, -angle.sin()).normalize();
        let pair = (
            mesh.vertex(a, normal, colour[0]),
            mesh.vertex(b, normal, colour[1]),
        );
        if let Some((pa, pb)) = previous {
            mesh.quad([pa, pair.0, pair.1, pb]);
        }
        previous = Some(pair);
    }
}

/// A lumpy ball of foliage, darker underneath.
fn blob(mesh: &mut Builder, centre: Vec3, size: Vec3, colour: Vec3) {
    const SIDES: usize = 7;
    let rows = [
        (-1.0f32, 0.0f32),
        (-0.6, 0.8),
        (0.05, 1.0),
        (0.65, 0.75),
        (1.0, 0.0),
    ];
    let start = mesh.positions.len() as u32;
    for (row, (y, r)) in rows.into_iter().enumerate() {
        for i in 0..=SIDES {
            let a = TAU * ((i % SIDES) as f32 + 0.5 * row as f32) / SIDES as f32;
            let lump = 1.0 + 0.3 * (hash((i % SIDES) as i32, row as i32, 81) - 0.5);
            let unit = Vec3::new(r * a.cos(), y, -r * a.sin());
            let normal = (unit / size).normalize_or(Vec3::Y);
            let shade = 0.65 + 0.45 * smooth(-1.0, 1.0, y);
            mesh.vertex(centre + unit * size * lump, normal, colour * shade);
        }
    }
    let wide = SIDES as u32 + 1;
    for row in 0..rows.len() as u32 - 1 {
        for i in 0..SIDES as u32 {
            let a = start + row * wide + i;
            mesh.quad([a, a + 1, a + wide + 1, a + wide]);
        }
    }
}

fn tree_mesh(kind: Kind) -> Mesh {
    let mut mesh = Builder::default();
    let bark = srgb(0.34, 0.24, 0.16);
    match kind {
        Kind::Fir => {
            let (dark, light) = (srgb(0.10, 0.24, 0.16), srgb(0.22, 0.42, 0.22));
            band(&mut mesh, 5, (0.7, -1.5), (0.5, 3.0), [bark, bark]);
            band(&mut mesh, 8, (5.2, 2.0), (0.0, 12.0), [dark, light]);
            band(&mut mesh, 8, (3.8, 7.0), (0.0, 16.5), [dark, light]);
        }
        Kind::Oak => {
            let leaf = srgb(0.30, 0.47, 0.16);
            band(&mut mesh, 5, (0.8, -1.5), (0.5, 5.0), [bark, bark]);
            blob(
                &mut mesh,
                Vec3::new(0.0, 8.0, 0.0),
                Vec3::new(5.6, 4.6, 5.6),
                leaf,
            );
            blob(
                &mut mesh,
                Vec3::new(2.6, 6.4, 1.5),
                Vec3::splat(3.2),
                leaf * 0.9,
            );
            blob(
                &mut mesh,
                Vec3::new(-1.8, 11.0, -1.0),
                Vec3::splat(3.0),
                leaf * 1.15,
            );
        }
        Kind::Bush => {
            let leaf = srgb(0.27, 0.41, 0.15);
            blob(
                &mut mesh,
                Vec3::new(0.0, 1.6, 0.0),
                Vec3::new(4.0, 2.6, 4.0),
                leaf,
            );
        }
        Kind::Tuft => {
            let (root, tip) = (srgb(0.23, 0.36, 0.11), srgb(0.46, 0.55, 0.20));
            for (x, z, tall) in [(0.0, 0.0, 1.7), (1.4, 0.6, 1.2), (-0.8, 1.3, 1.0)] {
                let first = mesh.positions.len();
                band(&mut mesh, 4, (0.8, -0.1), (0.0, tall), [root, tip]);
                for p in &mut mesh.positions[first..] {
                    p[0] += x;
                    p[2] += z;
                }
            }
        }
    }
    mesh.build()
}

/// The colour of the broad leaves through the year, as a multiplier.
fn leaf_tint(month: u8) -> Color {
    let (r, g, b) = match month {
        4 => (1.25, 1.3, 0.8),
        5 => (1.12, 1.18, 0.9),
        6..=8 => (1.0, 1.0, 1.0),
        9 => (1.5, 1.05, 0.7),
        10 => (2.6, 0.95, 0.45),
        11 => (2.0, 0.8, 0.6),
        _ => (1.45, 0.78, 0.9),
    };
    Color::linear_rgb(r, g, b)
}

pub(super) fn spawn(
    timeline: Res<Timeline>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let valley = timeline.valley();
    let shapes = [Kind::Fir, Kind::Oak, Kind::Bush, Kind::Tuft].map(|k| meshes.add(tree_mesh(k)));
    let evergreen = materials.add(matte());
    let changing = materials.add(matte());
    commands.insert_resource(Leaves(changing.clone()));
    for tree in plant(valley) {
        let (shape, material) = match tree.kind {
            Kind::Fir => (&shapes[0], &evergreen),
            Kind::Oak => (&shapes[1], &changing),
            Kind::Bush => (&shapes[2], &changing),
            Kind::Tuft => (&shapes[3], &changing),
        };
        let mut planted = commands.spawn((
            Mesh3d(shape.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(space::ground(valley, tree.at))
                .with_rotation(Quat::from_rotation_y(tree.turn))
                .with_scale(Vec3::splat(tree.size)),
        ));
        if tree.kind == Kind::Tuft {
            planted.insert(NotShadowCaster);
        }
    }
}

pub(super) fn follow(
    timeline: Res<Timeline>,
    leaves: Res<Leaves>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let tint = leaf_tint(timeline.date().month);
    if materials
        .get(&leaves.0)
        .is_some_and(|m| m.base_color != tint)
        && let Some(mut material) = materials.get_mut(&leaves.0)
    {
        material.base_color = tint;
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn)
        .add_systems(Update, follow.run_if(day_passed).in_set(Phase::Show));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_holds_and_nothing_grows_on_fields_or_homes() {
        for seed in [1, 7] {
            let valley = Valley::generate(seed);
            let trees = plant(&valley);
            let woody = trees.iter().filter(|t| t.kind != Kind::Tuft).count();
            assert!((3_000..=MOST_TREES).contains(&woody), "{woody}");
            for t in trees.iter().filter(|t| t.kind != Kind::Tuft) {
                assert!(valley.homes.iter().all(|h| apart(*h, t.at) > 25.0));
                assert!(valley.fields.iter().all(|f| {
                    let at = in_field(f, t.at).abs();
                    at.x > f.size[0] / 2.0 || at.y > f.size[1] / 2.0
                }));
            }
        }
    }
}
