//! Whether clothes stay one over the other in every motion.

use std::collections::HashMap;

use bevy::prelude::*;

use super::skeleton::{Bones, moved};
use super::*;

/// The most that cloth is drawn in under other cloth; as in `figures.wesl`.
const DEEP_M: f32 = 0.08;
/// Farther out of its cover than this a point is not under it, metres.
const NEAR_M: f32 = 0.028;
/// Closer than this two surfaces are one, metres.
const SAME_M: f32 = 0.0010;
/// So much nearer to the eye each layer is drawn, metres; as in `figures.wesl`.
const LAYER_M: f32 = 0.0012;
/// Vest, coat, apron, neckcloth, shawl, hood and veil, in the order of their bits.
pub const OVER: [u32; 7] = [1, 2, 3, 4, 5, 8, 6];
const CELL_M: f32 = 0.03;
/// So far above a point something may lie over it, metres.
const OVER_M: f32 = 0.09;
/// Every so many points of the lower layers are asked.
const STEP: usize = 3;
/// The layer of leather; as in `figures.wesl`.
const LEATHER: u32 = 2;
/// Phases of every motion that are tried.
const PHASES: usize = 2;

/// The bits of these pieces as covers.
pub fn covers(worn: &[u32]) -> u32 {
    let bit = |(i, piece): (usize, &u32)| u32::from(worn.contains(piece)) << i;
    OVER.iter().enumerate().map(bit).sum()
}

struct Vertex {
    at: Vec3,
    normal: Vec3,
    piece: u32,
    tier: u32,
    /// Bits of the pieces that hide it, or draw it in, and how far.
    hidden: u32,
    under: u32,
    /// Where to it is moved under what covers it.
    shift: Vec3,
    arm: bool,
    cloth: bool,
    leather: bool,
    bones: [(usize, f32); 4],
}

fn vertices(mesh: &Mesh) -> Vec<Vertex> {
    let normals = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
        Some(VertexAttributeValues::Float32x3(n)) => n,
        _ => panic!("no normals"),
    };
    let what = match mesh.attribute(Mesh::ATTRIBUTE_UV_1) {
        Some(VertexAttributeValues::Float32x2(v)) => v,
        _ => panic!("no kinds"),
    };
    (tests::points(mesh).iter().zip(tests::packed(mesh)))
        .zip(normals.iter().zip(what))
        .map(|((at, packed), (normal, what))| {
            let (bones, weights) = (packed[0] as u32, packed[1] as u32);
            let (what, more) = (what[0] as u32, what[1] as u32);
            let mut left = 1.0;
            let bones: [(usize, f32); 4] = std::array::from_fn(|i| {
                let bone = (bones >> (6 * i) & 63) as usize;
                let weight = if i == 3 {
                    left
                } else {
                    (weights >> (8 * i) & 255) as f32 / 255.0
                };
                left -= weight;
                (bone, weight)
            });
            let of_arm = |b: usize| matches!(b, 7..=9 | 11..=13);
            Vertex {
                at: Vec3::from(*at),
                normal: Vec3::from(*normal),
                piece: what >> 8 & 31,
                hidden: what >> 17,
                under: more & 255,
                shift: direction(packed[3] as u32) * (more >> 8) as f32 / 255.0 * DEEP_M,
                tier: what >> 13 & 15,
                arm: bones
                    .iter()
                    .filter(|b| of_arm(b.0))
                    .map(|b| b.1)
                    .sum::<f32>()
                    > 0.5,
                cloth: what & 15 < tests::FABRICS,
                leather: what & 15 == LEATHER,
                bones,
            }
        })
        .collect()
}

fn posed(bones: &Bones, v: &Vertex, at: Vec3) -> Vec3 {
    v.bones.iter().map(|(b, w)| moved(bones, *b, at) * *w).sum()
}

fn cell(p: Vec3) -> IVec3 {
    (p / CELL_M).floor().as_ivec3()
}

/// A direction told in two times eight bits, as in `figures.wesl`.
fn direction(told: u32) -> Vec3 {
    let part = |bits: u32| ((bits & 255) as f32 - 127.0) / 127.0;
    let (x, y) = (part(told), part(told >> 8));
    let z = 1.0 - x.abs() - y.abs();
    let fold = (-z).max(0.0);
    Vec3::new(x - fold.copysign(x), y - fold.copysign(y), z).normalize_or_zero()
}

/// The point of a triangle nearest to `p`.
fn nearest([a, b, c]: [Vec3; 3], p: Vec3) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let (d3, d4) = (ab.dot(p - b), ac.dot(p - b));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let (d5, d6) = (ab.dot(p - c), ac.dot(p - c));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 >= d3 && d5 >= d6 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let whole = va + vb + vc;
    a + ab * (vb / whole) + ac * (vc / whole)
}

/// Depths by which points of a lower layer stand out of a higher one, worn
/// together, in this pose, and how much of that the layers' order in drawing
/// hides; and how many points were asked.
fn standing_out(
    mesh: &[Vertex],
    faces: &[[usize; 3]],
    bones: &Bones,
    outer: u32,
) -> (usize, Vec<(f32, f32)>) {
    let bit = covers(&[outer]);
    let worn = |v: &Vertex| v.cloth && v.hidden & bit == 0 && (v.piece == 0 || v.piece == outer);
    let at: Vec<Vec3> = mesh
        .iter()
        .map(|v| {
            let moved = if v.under & bit != 0 {
                v.shift
            } else {
                Vec3::ZERO
            };
            posed(bones, v, v.at + moved)
        })
        .collect();
    let mut grid: HashMap<IVec3, Vec<usize>> = HashMap::new();
    for (i, t) in faces.iter().enumerate() {
        if !worn(&mesh[t[0]]) || mesh[t[0]].tier == 0 {
            continue;
        }
        let p = t.map(|v| at[v]);
        let (low, high) = (
            cell(p[0].min(p[1]).min(p[2])),
            cell(p[0].max(p[1]).max(p[2])),
        );
        for x in low.x..=high.x {
            for y in low.y..=high.y {
                for z in low.z..=high.z {
                    grid.entry(IVec3::new(x, y, z)).or_default().push(i);
                }
            }
        }
    }
    let (mut asked, mut out) = (0, Vec::new());
    for (i, v) in mesh.iter().enumerate().step_by(STEP) {
        if !worn(v) || v.piece == outer {
            continue;
        }
        let up = posed(bones, v, v.at + v.normal * 0.01) - posed(bones, v, v.at);
        asked += 1;
        let (low, high) = (cell(at[i] - NEAR_M), cell(at[i] + NEAR_M));
        let mut best = (NEAR_M, 0.0, 0.0);
        for x in low.x..=high.x {
            for y in low.y..=high.y {
                for z in low.z..=high.z {
                    for face in grid.get(&IVec3::new(x, y, z)).into_iter().flatten() {
                        let t = faces[*face];
                        let o = &mesh[t[0]];
                        // Hose hangs over the rim of a boot as it likes.
                        let boot = v.tier == 0 && o.piece == 0 && o.leather;
                        if o.tier <= v.tier || o.arm != v.arm || boot {
                            continue;
                        }
                        let t3 = t.map(|v| at[v]);
                        let n = (t3[1] - t3[0]).cross(t3[2] - t3[0]).normalize_or_zero();
                        if n.dot(up) <= 0.0 {
                            continue;
                        }
                        let off = at[i] - nearest(t3, at[i]);
                        let far = off.length();
                        if far < best.0 {
                            // Aside of an edge it is not under it.
                            let rise = off.dot(n);
                            let out = if rise > 0.94 * far { rise } else { 0.0 };
                            best = (far, out, LAYER_M * (o.tier - v.tier) as f32);
                        }
                    }
                }
            }
        }
        if best.1 > SAME_M && !lies_over(&grid, faces, mesh, &at, i, up.normalize_or_zero()) {
            out.push((best.1, best.2));
        }
    }
    (asked, out)
}

/// Whether something of a higher layer is above a point after all: the outer wall
/// of a boot, a pleat, a collar.
fn lies_over(
    grid: &HashMap<IVec3, Vec<usize>>,
    faces: &[[usize; 3]],
    mesh: &[Vertex],
    at: &[Vec3],
    point: usize,
    up: Vec3,
) -> bool {
    let from = at[point];
    let steps = (OVER_M / CELL_M * 2.0).ceil() as usize;
    (0..=steps)
        .map(|s| cell(from + up * CELL_M * 0.5 * s as f32))
        .flat_map(|c| grid.get(&c).into_iter().flatten())
        .any(|face| {
            let t = faces[*face];
            mesh[t[0]].tier > mesh[point].tier && {
                let [a, b, c] = t.map(|v| at[v]);
                let (e, f) = (b - a, c - a);
                let p = up.cross(f);
                let whole = e.dot(p);
                let s = from - a;
                let q = s.cross(e);
                let (u, v, d) = (s.dot(p) / whole, up.dot(q) / whole, f.dot(q) / whole);
                whole.abs() > 1e-12 && u >= 0.0 && v >= 0.0 && u + v <= 1.0 && d > 0.0 && d < OVER_M
            }
        })
}

/// Of the points asked, how many of a thousand may come through while standing,
/// and over all motions; and how many of them the order of drawing does not hide.
const AT_REST_MAX: [f32; 2] = [12.5, 11.0];
const MOVING_MAX: [f32; 2] = [21.0, 18.5];

#[test]
fn no_layer_comes_through_the_one_over_it_in_any_motion() {
    for homeland in Homeland::ALL {
        let (mut rest, mut moving) = ([0; 3], [0; 3]);
        for (body, (frame, levels)) in tests::figures(homeland).iter().enumerate() {
            for (level, mesh) in levels[..2].iter().enumerate() {
                let (faces, mesh) = (tests::triangles(mesh), vertices(mesh));
                for outer in OVER.into_iter().filter(|o| frame.pieces >> o & 1 != 0) {
                    let add = |bones: &Bones, sum: &mut [usize; 3]| {
                        let (asked, out) = standing_out(&mesh, &faces, bones, outer);
                        let seen = out.iter().filter(|(deep, hides)| deep > hides).count();
                        *sum = [sum[0] + out.len(), sum[1] + seen, sum[2] + asked];
                        out.len()
                    };
                    let still = add(&AT_REST, &mut rest);
                    let mut worst = (0, Clip::Stand);
                    for (clip, phase) in CLIPS
                        .into_iter()
                        .flat_map(|c| (0..PHASES).map(move |p| (c, p)))
                    {
                        let t = phase as f32 / PHASES as f32;
                        let pose = stance(clip, t, 40.0 * t, &Manner::of(phase as u32, 30.0));
                        let bones = solve(frame, &Build::default(), &pose, &pose, 1.0);
                        let out = add(&bones, &mut moving);
                        if out > worst.0 {
                            worst = (out, clip);
                        }
                    }
                    println!(
                        "{homeland} {body} level {level} piece {outer}: {still} at rest, {} in {:?}",
                        worst.0, worst.1
                    );
                }
            }
        }
        let share = |[out, seen, asked]: [usize; 3]| {
            [out, seen].map(|n| 1e3 * n as f32 / asked.max(1) as f32)
        };
        let (rest, moving) = (share(rest), share(moving));
        println!("{homeland}: of 1000 {rest:.2?} at rest, {moving:.2?} moving");
        let within = |is: [f32; 2], most: [f32; 2]| is[0] < most[0] && is[1] < most[1];
        assert!(
            within(rest, AT_REST_MAX) && within(moving, MOVING_MAX),
            "{homeland}"
        );
    }
}
