//! The animals' bodies, modelled here: trunk, neck and head are one surface
//! grown from rounded forms that melt into each other; legs, ears, horns and
//! tails are tapered tubes. Each animal faces +z and stands on y = 0, metres.
//!
//! A vertex carries in its colour the two bones it moves with, the share of the
//! second and what it is covered with (`hide.wesl`); in its first uv how open
//! it lies to the sky.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Species {
    Sheep,
    Cow,
    Goat,
    Camel,
    Pig,
    Deer,
    Reindeer,
    Hen,
    Dog,
    Bird,
}

/// Bones, as `hide.wesl` turns them.
const BODY: u8 = 0;
const NECK: u8 = 1;
const HEAD: u8 = 2;
/// Then the upper legs front left, front right, hind left, hind right.
const UPPER: u8 = 3;
/// And their lower halves in the same order.
const LOWER: u8 = 7;
const TAIL: u8 = 11;
pub const BONES: usize = 12;

/// Coverings, as `hide.wesl` paints them.
const COAT: u8 = 0;
const SKIN: u8 = 1;
const HORN: u8 = 2;
const DARK: u8 = 3;
const EYE: u8 = 4;
const PALE: u8 = 5;
const RED: u8 = 6;
const FLEECE: u8 = 7;
const BEAK: u8 = 8;

/// Where the bones turn, and how the whole lies down and grazes.
#[derive(Clone, Copy, Debug)]
pub struct Stance {
    pub pivots: [Vec3; BONES],
    /// How far the body sinks when it lies, metres.
    pub sinks: f32,
    /// How far the neck and the head bend to graze, radians.
    pub graze: [f32; 2],
}

#[derive(Clone, Copy)]
enum Form {
    /// A cone with rounded ends.
    Cone(Vec3, f32, Vec3, f32),
    /// An ellipsoid.
    Egg(Vec3, Vec3),
}

#[derive(Clone, Copy)]
struct Blob {
    form: Form,
    bone: u8,
    zone: u8,
    /// How softly it melts into what is there, metres.
    soft: f32,
}

fn cone(bone: u8, zone: u8, soft: f32, a: [f32; 3], ra: f32, b: [f32; 3], rb: f32) -> Blob {
    let form = Form::Cone(a.into(), ra, b.into(), rb);
    Blob {
        form,
        bone,
        zone,
        soft,
    }
}

fn egg(bone: u8, zone: u8, soft: f32, at: [f32; 3], radii: [f32; 3]) -> Blob {
    let form = Form::Egg(at.into(), radii.into());
    Blob {
        form,
        bone,
        zone,
        soft,
    }
}

impl Form {
    fn distance(&self, p: Vec3) -> f32 {
        match *self {
            Self::Cone(a, ra, b, rb) => {
                let ab = b - a;
                let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
                p.distance(a + ab * t) - ra.lerp(rb, t)
            }
            Self::Egg(c, r) => {
                let q = p - c;
                let k0 = (q / r).length();
                let k1 = (q / (r * r)).length();
                if k1 < 1e-6 {
                    -r.min_element()
                } else {
                    k0 * (k0 - 1.0) / k1
                }
            }
        }
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        match *self {
            Self::Cone(a, ra, b, rb) => {
                let r = Vec3::splat(ra.max(rb));
                (a.min(b) - r, a.max(b) + r)
            }
            Self::Egg(c, r) => (c - r, c + r),
        }
    }
}

/// A tube through points, each with its half widths across and along.
struct Tube {
    zone: u8,
    /// Position, half width, half depth, bone, second bone and its share.
    rings: Vec<(Vec3, f32, f32, u8, u8, f32)>,
}

struct Model {
    blobs: Vec<Blob>,
    tubes: Vec<Tube>,
    /// Little balls: eyes, noses.
    balls: Vec<(Vec3, f32, u8, u8)>,
    stance: Stance,
    /// How rough a fleece lies on the trunk, metres.
    lumps: f32,
    /// Edge of a cell of the near surface, metres.
    cell: f32,
}

impl Model {
    fn distance(&self, p: Vec3) -> f32 {
        let mut d = f32::MAX;
        let mut woolly = 0.0f32;
        for blob in &self.blobs {
            let e = blob.form.distance(p);
            if blob.zone == FLEECE {
                woolly = woolly.max(1.0 - (e / 0.05).clamp(0.0, 1.0));
            }
            let k = blob.soft.max(1e-4);
            let h = (0.5 + 0.5 * (d - e) / k).clamp(0.0, 1.0);
            d = d.lerp(e, h) - k * h * (1.0 - h);
        }
        if woolly > 0.0 && self.lumps > 0.0 {
            d -= self.lumps * woolly * (lumps(p * 17.0) * 0.7 + lumps(p * 37.0) * 0.3 - 0.45);
        }
        d
    }

    fn normal(&self, p: Vec3) -> Vec3 {
        let e = 0.012;
        let d = |o: Vec3| self.distance(p + o) - self.distance(p - o);
        Vec3::new(d(Vec3::X * e), d(Vec3::Y * e), d(Vec3::Z * e)).normalize_or(Vec3::Y)
    }

    /// The two bones nearest a point of the surface, the share of the second and
    /// the covering of the nearest.
    fn skin(&self, p: Vec3) -> (u8, u8, f32, u8) {
        let mut near = [f32::MAX; BONES];
        let mut zone = (f32::MAX, COAT);
        for blob in &self.blobs {
            let d = blob.form.distance(p);
            let bone = usize::from(blob.bone);
            near[bone] = near[bone].min(d);
            if d < zone.0 {
                zone = (d, blob.zone);
            }
        }
        let mut order: [usize; BONES] = std::array::from_fn(|i| i);
        order.sort_by(|a, b| near[*a].total_cmp(&near[*b]));
        let (a, b) = (order[0], order[1]);
        let share = (0.5 - (near[b] - near[a]) / 0.14).clamp(0.0, 0.5);
        (a as u8, b as u8, share, zone.1)
    }
}

/// A repeatable number in 0..1 for a lattice point.
fn lattice(p: IVec3) -> f32 {
    let mut h = (p.x as u32).wrapping_mul(0x9E37_79B1)
        ^ (p.y as u32).wrapping_mul(0x85EB_CA77)
        ^ (p.z as u32).wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / (1u32 << 24) as f32
}

/// Smooth noise in 0..1, a feature a unit across.
fn lumps(p: Vec3) -> f32 {
    let i = p.floor().as_ivec3();
    let f = p - p.floor();
    let u = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let at = |x, y, z| lattice(i + IVec3::new(x, y, z));
    let line = |y, z| at(0, y, z).lerp(at(1, y, z), u.x);
    let plane = |z| line(0, z).lerp(line(1, z), u.y);
    plane(0).lerp(plane(1), u.z)
}

#[derive(Default)]
struct Buffers {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colours: Vec<[f32; 4]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Buffers {
    fn push(&mut self, at: Vec3, normal: Vec3, skin: (u8, u8, f32, u8), open: f32) -> u32 {
        self.positions.push(at.to_array());
        self.normals.push(normal.to_array());
        let (a, b, share, zone) = skin;
        self.colours
            .push([f32::from(a), f32::from(b), share, f32::from(zone)]);
        self.uvs.push([open, 0.0]);
        self.positions.len() as u32 - 1
    }

    /// A triangle turned to face the way its normals point.
    fn face(&mut self, [a, b, c]: [u32; 3]) {
        let at = |i: u32| Vec3::from(self.positions[i as usize]);
        let towards = |i: u32| Vec3::from(self.normals[i as usize]);
        let flat = (at(b) - at(a)).cross(at(c) - at(a));
        if flat.dot(towards(a) + towards(b) + towards(c)) >= 0.0 {
            self.indices.extend([a, b, c]);
        } else {
            self.indices.extend([a, c, b]);
        }
    }

    fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colours)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// The surface where the distance of a model is nought: one point in every cell
/// of a lattice that it crosses, joined across the edges it crosses.
fn surface(model: &Model, cell: f32, out: &mut Buffers) {
    if model.blobs.is_empty() {
        return;
    }
    let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
    for blob in &model.blobs {
        let (a, b) = blob.form.bounds();
        low = low.min(a);
        high = high.max(b);
    }
    low -= Vec3::splat(2.0 * cell);
    high += Vec3::splat(2.0 * cell);
    let size = ((high - low) / cell).ceil().as_uvec3() + UVec3::ONE;
    let [nx, ny, nz] = size.to_array().map(|v| v as usize);
    let at = |i: usize, j: usize, k: usize| low + Vec3::new(i as f32, j as f32, k as f32) * cell;
    let index = |i: usize, j: usize, k: usize| (k * ny + j) * nx + i;
    let mut field = vec![0.0f32; nx * ny * nz];
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                field[index(i, j, k)] = model.distance(at(i, j, k));
            }
        }
    }
    let mut points = vec![u32::MAX; nx * ny * nz];
    for k in 0..nz - 1 {
        for j in 0..ny - 1 {
            for i in 0..nx - 1 {
                let corner = |c: usize| {
                    let (x, y, z) = (i + (c & 1), j + ((c >> 1) & 1), k + (c >> 2));
                    (at(x, y, z), field[index(x, y, z)])
                };
                let mut sum = Vec3::ZERO;
                let mut crossings = 0;
                for a in 0..8 {
                    for bit in [1, 2, 4] {
                        if a & bit != 0 {
                            continue;
                        }
                        let ((p, d), (q, e)) = (corner(a), corner(a | bit));
                        if (d < 0.0) != (e < 0.0) {
                            sum += p.lerp(q, d / (d - e));
                            crossings += 1;
                        }
                    }
                }
                if crossings == 0 {
                    continue;
                }
                let p = sum / crossings as f32;
                let normal = model.normal(p);
                // Hollows and undersides see less of the sky.
                let open = (model.distance(p + normal * 0.09) / 0.09).clamp(0.0, 1.0);
                let open = open * (0.72 + 0.28 * normal.y.max(-0.4) + 0.1);
                points[index(i, j, k)] = out.push(p, normal, model.skin(p), open.clamp(0.25, 1.0));
            }
        }
    }
    let steps = [UVec3::X, UVec3::Y, UVec3::Z];
    for k in 1..nz - 1 {
        for j in 1..ny - 1 {
            for i in 1..nx - 1 {
                let here = UVec3::new(i as u32, j as u32, k as u32);
                for (axis, step) in steps.iter().enumerate() {
                    let next = here + *step;
                    let value = |p: UVec3| field[index(p.x as usize, p.y as usize, p.z as usize)];
                    if (value(here) < 0.0) == (value(next) < 0.0) {
                        continue;
                    }
                    let (u, v) = (steps[(axis + 1) % 3], steps[(axis + 2) % 3]);
                    let quad = [here - u - v, here - v, here, here - u]
                        .map(|p| points[index(p.x as usize, p.y as usize, p.z as usize)]);
                    if quad.contains(&u32::MAX) {
                        continue;
                    }
                    out.face([quad[0], quad[1], quad[2]]);
                    out.face([quad[0], quad[2], quad[3]]);
                }
            }
        }
    }
}

fn tube(tube: &Tube, sides: usize, out: &mut Buffers) {
    let rings = &tube.rings;
    let mut starts = Vec::with_capacity(rings.len());
    let mut across = Vec3::X;
    for (n, &(at, wide, deep, a, b, share)) in rings.iter().enumerate() {
        let before = rings[n.saturating_sub(1)].0;
        let after = rings[(n + 1).min(rings.len() - 1)].0;
        let along = (after - before).normalize_or(Vec3::Y);
        // Carry the side along the tube so that it never twists.
        across = (across - along * across.dot(along)).normalize_or(along.any_orthonormal_vector());
        let other = along.cross(across);
        let first = out.positions.len() as u32;
        for s in 0..sides {
            let (sin, cos) = (std::f32::consts::TAU * s as f32 / sides as f32).sin_cos();
            let off = across * cos * wide + other * sin * deep;
            let normal = (across * cos / wide.max(1e-4) + other * sin / deep.max(1e-4)).normalize();
            let open = 0.8 + 0.2 * normal.y;
            out.push(at + off, normal, (a, b, share, tube.zone), open);
        }
        starts.push(first);
    }
    for pair in starts.windows(2) {
        for s in 0..sides as u32 {
            let t = (s + 1) % sides as u32;
            out.face([pair[0] + s, pair[1] + s, pair[1] + t]);
            out.face([pair[0] + s, pair[1] + t, pair[0] + t]);
        }
    }
    for (end, inner) in [(0, 1), (rings.len() - 1, rings.len().saturating_sub(2))] {
        let &(at, wide, deep, a, b, share) = &rings[end];
        let way = (at - rings[inner].0).normalize_or(Vec3::Y);
        let tip = out.push(
            at + way * wide.min(deep) * 0.6,
            way,
            (a, b, share, tube.zone),
            0.85,
        );
        for s in 0..sides as u32 {
            out.face([starts[end] + s, starts[end] + (s + 1) % sides as u32, tip]);
        }
    }
}

fn ball(at: Vec3, r: f32, bone: u8, zone: u8, sides: usize, out: &mut Buffers) {
    let rings = (0..=4)
        .map(|k| {
            let up = std::f32::consts::PI * (k as f32 / 4.0 - 0.5);
            let at = at + Vec3::Y * r * up.sin();
            let w = (r * up.cos()).max(r * 0.12);
            (at, w, w, bone, bone, 0.0)
        })
        .collect();
    tube(&Tube { zone, rings }, sides, out);
}

/// A limb with one bone of its own, or two that meet at a joint.
fn limb(zone: u8, bone: u8, points: &[([f32; 3], f32, f32)]) -> Tube {
    Tube {
        zone,
        rings: points
            .iter()
            .map(|&(at, w, d)| (Vec3::from(at), w, d, bone, bone, 0.0))
            .collect(),
    }
}

/// What the legs of a four-footed animal are like: the left ones of the front
/// and hind pair as shoulder, knee and foot.
struct Legs {
    front: [[f32; 3]; 3],
    hind: [[f32; 3]; 3],
    /// Half widths at the top, the knee and the foot.
    thick: [f32; 3],
    /// Thicker haunches.
    haunch: f32,
    /// Half width of the shoulder that runs into the leg, or 0 for none: the
    /// thigh is as much thicker as the haunch.
    muscle: f32,
    /// Coverings of the upper and lower leg.
    upper: u8,
    lower: u8,
    hoof: u8,
}

fn legs(model: &mut Model, legs: &Legs) {
    let [top, mid, foot] = legs.thick;
    for (n, (points, side)) in [
        (legs.front, -1.0f32),
        (legs.front, 1.0),
        (legs.hind, -1.0),
        (legs.hind, 1.0),
    ]
    .into_iter()
    .enumerate()
    {
        let [hip, knee, end] = points.map(|p| Vec3::new(p[0] * side, p[1], p[2]));
        let (upper, lower) = (UPPER + n as u8, LOWER + n as u8);
        let fat = if n >= 2 { legs.haunch } else { 1.0 };
        let ring = |at: Vec3, w: f32, d: f32, a: u8, b: u8, share: f32| (at, w, d, a, b, share);
        let high = hip + (hip - knee) * 0.25;
        // Part of the body's surface, so that nothing shows where it begins;
        // the leg swings inside it.
        let muscle = legs.muscle * fat;
        if muscle > 0.0 {
            let inwards = Vec3::new(0.95, 1.0, 1.0);
            model.blobs.push(cone(
                BODY,
                legs.upper,
                muscle * 0.6,
                (hip * inwards + Vec3::Y * muscle * 0.5).to_array(),
                muscle,
                (hip.lerp(knee, 0.65) * inwards).to_array(),
                mid * 1.25,
            ));
        }
        model.tubes.push(Tube {
            zone: legs.upper,
            rings: vec![
                ring(high, top * 0.7, top * fat * 0.8, upper, BODY, 0.7),
                ring(hip, top * 0.85, top * fat, upper, BODY, 0.3),
                ring(
                    hip.lerp(knee, 0.55),
                    mid * 1.35,
                    mid * 1.5 * fat,
                    upper,
                    upper,
                    0.0,
                ),
                ring(knee, mid * 1.1, mid * 1.2, upper, lower, 0.5),
            ],
        });
        let ankle = knee.lerp(end, 0.82);
        let toe = Vec3::new(end.x, foot * 0.2, end.z);
        model.tubes.push(Tube {
            zone: legs.lower,
            rings: vec![
                ring(knee, mid * 1.1, mid * 1.2, lower, upper, 0.5),
                ring(
                    knee.lerp(end, 0.3),
                    mid * 0.8,
                    mid * 0.85,
                    lower,
                    lower,
                    0.0,
                ),
                ring(ankle, foot, foot, lower, lower, 0.0),
                ring(
                    end.lerp(ankle, 0.5),
                    foot * 1.15,
                    foot * 1.15,
                    lower,
                    lower,
                    0.0,
                ),
            ],
        });
        model.tubes.push(Tube {
            zone: legs.hoof,
            rings: vec![
                ring(
                    end.lerp(ankle, 0.55),
                    foot * 1.2,
                    foot * 1.25,
                    lower,
                    lower,
                    0.0,
                ),
                ring(
                    toe + Vec3::Z * foot * 0.25,
                    foot * 1.35,
                    foot * 1.6,
                    lower,
                    lower,
                    0.0,
                ),
            ],
        });
        model.stance.pivots[usize::from(upper)] = hip;
        model.stance.pivots[usize::from(lower)] = knee;
    }
}

fn both(mut f: impl FnMut(f32)) {
    f(-1.0);
    f(1.0);
}

fn empty(neck: [f32; 3], head: [f32; 3], tail: [f32; 3], sinks: f32, cell: f32) -> Model {
    let mut pivots = [Vec3::ZERO; BONES];
    pivots[usize::from(NECK)] = neck.into();
    pivots[usize::from(HEAD)] = head.into();
    pivots[usize::from(TAIL)] = tail.into();
    Model {
        blobs: Vec::new(),
        tubes: Vec::new(),
        balls: Vec::new(),
        stance: Stance {
            pivots,
            sinks,
            graze: [0.0; 2],
        },
        lumps: 0.0,
        cell,
    }
}

/// Eyes on either side of the head, and a dark nose.
fn face(model: &mut Model, eye: [f32; 3], r: f32, nose: [f32; 3], nostril: f32) {
    both(|s| {
        model
            .balls
            .push((Vec3::new(eye[0] * s, eye[1], eye[2]), r, HEAD, EYE));
        model.balls.push((
            Vec3::new(nose[0] * s, nose[1], nose[2]),
            nostril,
            HEAD,
            DARK,
        ));
    });
}

/// Leaf-shaped ears from their root to their tip.
fn ears(model: &mut Model, root: [f32; 3], tip: [f32; 3], wide: f32, zone: u8) {
    both(|s| {
        let a = Vec3::new(root[0] * s, root[1], root[2]);
        let b = Vec3::new(tip[0] * s, tip[1], tip[2]);
        let ring = |t: f32, w: f32| (a.lerp(b, t), w, w * 0.4, HEAD, HEAD, 0.0);
        model.tubes.push(Tube {
            zone,
            rings: vec![
                ring(0.0, wide * 0.55),
                ring(0.45, wide),
                ring(0.8, wide * 0.7),
                ring(1.0, wide * 0.15),
            ],
        });
    });
}

/// A horn or tine through points, thinning to its tip.
fn horn(model: &mut Model, points: &[[f32; 3]], thick: f32) {
    both(|s| {
        let last = (points.len() - 1) as f32;
        let rings = points
            .iter()
            .enumerate()
            .map(|(k, p)| {
                let w = thick * (1.0 - 0.75 * k as f32 / last);
                (Vec3::new(p[0] * s, p[1], p[2]), w, w, HEAD, HEAD, 0.0)
            })
            .collect();
        model.tubes.push(Tube { zone: HORN, rings });
    });
}

fn tail(model: &mut Model, zone: u8, points: &[([f32; 3], f32)]) {
    let rings: Vec<_> = points.iter().map(|&(at, w)| (at, w, w)).collect();
    model.tubes.push(limb(zone, TAIL, &rings));
}

fn sheep(variant: usize) -> Model {
    let mut m = empty(
        [0.0, 0.62, 0.27],
        [0.0, 0.79, 0.45],
        [0.0, 0.66, -0.45],
        0.25,
        0.022,
    );
    m.lumps = 0.034;
    m.stance.graze = [1.75, -0.55];
    m.blobs = vec![
        egg(BODY, FLEECE, 0.0, [0.0, 0.58, -0.03], [0.245, 0.23, 0.40]),
        egg(BODY, FLEECE, 0.1, [0.0, 0.57, 0.22], [0.215, 0.235, 0.20]),
        egg(BODY, FLEECE, 0.1, [0.0, 0.61, -0.28], [0.225, 0.215, 0.21]),
        cone(
            NECK,
            FLEECE,
            0.09,
            [0.0, 0.62, 0.30],
            0.14,
            [0.0, 0.78, 0.47],
            0.092,
        ),
        egg(
            HEAD,
            FLEECE,
            0.035,
            [0.0, 0.825, 0.50],
            [0.082, 0.068, 0.085],
        ),
        cone(
            HEAD,
            SKIN,
            0.03,
            [0.0, 0.795, 0.52],
            0.078,
            [0.0, 0.70, 0.665],
            0.043,
        ),
        egg(
            HEAD,
            SKIN,
            0.025,
            [0.0, 0.745, 0.565],
            [0.062, 0.058, 0.075],
        ),
    ];
    legs(
        &mut m,
        &Legs {
            front: [[0.12, 0.44, 0.24], [0.115, 0.24, 0.25], [0.115, 0.0, 0.25]],
            hind: [
                [0.125, 0.47, -0.26],
                [0.12, 0.26, -0.33],
                [0.12, 0.0, -0.29],
            ],
            thick: [0.062, 0.027, 0.021],
            haunch: 1.35,
            muscle: 0.0,
            upper: FLEECE,
            lower: SKIN,
            hoof: DARK,
        },
    );
    face(
        &mut m,
        [0.068, 0.787, 0.575],
        0.013,
        [0.018, 0.71, 0.703],
        0.009,
    );
    ears(
        &mut m,
        [0.06, 0.815, 0.49],
        [0.185, 0.79, 0.50],
        0.036,
        SKIN,
    );
    if variant == 1 {
        horn(
            &mut m,
            &[
                [0.04, 0.86, 0.48],
                [0.11, 0.89, 0.43],
                [0.155, 0.83, 0.41],
                [0.15, 0.755, 0.45],
                [0.135, 0.745, 0.52],
            ],
            0.028,
        );
    }
    tail(
        &mut m,
        FLEECE,
        &[
            ([0.0, 0.68, -0.43], 0.06),
            ([0.0, 0.60, -0.50], 0.062),
            ([0.0, 0.48, -0.505], 0.04),
        ],
    );
    m
}

fn cow(variant: usize) -> Model {
    let mut m = empty(
        [0.0, 1.05, 0.55],
        [0.0, 1.28, 0.93],
        [0.0, 1.27, -0.82],
        0.50,
        0.04,
    );
    m.stance.graze = [1.35, -0.15];
    m.blobs = vec![
        egg(BODY, COAT, 0.0, [0.0, 0.97, -0.02], [0.32, 0.34, 0.68]),
        // The paunch, the deep chest, the withers and the bones of the hips.
        egg(BODY, COAT, 0.14, [0.0, 0.86, 0.02], [0.37, 0.31, 0.38]),
        egg(BODY, COAT, 0.14, [0.0, 0.92, 0.45], [0.29, 0.43, 0.31]),
        egg(BODY, COAT, 0.1, [0.0, 1.27, 0.36], [0.14, 0.11, 0.22]),
        egg(BODY, COAT, 0.12, [0.0, 1.07, -0.56], [0.28, 0.26, 0.30]),
        egg(BODY, COAT, 0.07, [-0.18, 1.24, -0.48], [0.09, 0.07, 0.12]),
        egg(BODY, COAT, 0.07, [0.18, 1.24, -0.48], [0.09, 0.07, 0.12]),
        cone(
            BODY,
            COAT,
            0.08,
            [0.0, 1.29, -0.65],
            0.07,
            [0.0, 1.27, 0.35],
            0.09,
        ),
        cone(
            NECK,
            COAT,
            0.12,
            [0.0, 1.05, 0.56],
            0.25,
            [0.0, 1.27, 0.95],
            0.125,
        ),
        cone(
            NECK,
            COAT,
            0.1,
            [0.0, 0.86, 0.62],
            0.09,
            [0.0, 1.12, 0.92],
            0.06,
        ),
        egg(HEAD, COAT, 0.05, [0.0, 1.30, 1.01], [0.135, 0.125, 0.13]),
        cone(
            HEAD,
            COAT,
            0.05,
            [0.0, 1.29, 1.03],
            0.115,
            [0.0, 1.07, 1.24],
            0.08,
        ),
        egg(HEAD, PALE, 0.025, [0.0, 1.055, 1.255], [0.09, 0.07, 0.07]),
    ];
    // The udder.
    m.blobs.push(egg(
        BODY,
        SKIN,
        0.05,
        [0.0, 0.54, -0.38],
        [0.14, 0.10, 0.17],
    ));
    legs(
        &mut m,
        &Legs {
            front: [[0.22, 0.76, 0.46], [0.21, 0.40, 0.47], [0.21, 0.0, 0.47]],
            hind: [[0.22, 0.83, -0.56], [0.21, 0.47, -0.71], [0.21, 0.0, -0.61]],
            thick: [0.115, 0.054, 0.042],
            haunch: 1.4,
            muscle: 0.155,
            upper: COAT,
            lower: COAT,
            hoof: DARK,
        },
    );
    face(
        &mut m,
        [0.118, 1.27, 1.09],
        0.022,
        [0.042, 1.07, 1.318],
        0.019,
    );
    ears(&mut m, [0.11, 1.32, 0.95], [0.29, 1.30, 0.96], 0.062, COAT);
    let horns: &[[f32; 3]] = if variant == 0 {
        &[[0.07, 1.40, 0.98], [0.18, 1.45, 0.99], [0.23, 1.53, 1.04]]
    } else {
        &[[0.07, 1.40, 0.98], [0.13, 1.43, 0.99]]
    };
    horn(&mut m, horns, 0.033);
    tail(
        &mut m,
        COAT,
        &[
            ([0.0, 1.29, -0.82], 0.05),
            ([0.0, 1.12, -0.93], 0.028),
            ([0.0, 0.62, -0.95], 0.018),
        ],
    );
    tail(
        &mut m,
        DARK,
        &[
            ([0.0, 0.65, -0.95], 0.025),
            ([0.0, 0.50, -0.95], 0.055),
            ([0.0, 0.36, -0.95], 0.015),
        ],
    );
    m
}

fn goat(variant: usize) -> Model {
    let mut m = empty(
        [0.0, 0.66, 0.24],
        [0.0, 0.88, 0.40],
        [0.0, 0.72, -0.40],
        0.30,
        0.022,
    );
    m.stance.graze = [1.85, -0.6];
    // Shaggy rather than smooth.
    m.lumps = 0.016;
    m.blobs = vec![
        egg(BODY, COAT, 0.0, [0.0, 0.62, -0.02], [0.17, 0.19, 0.36]),
        egg(BODY, COAT, 0.08, [0.0, 0.59, 0.03], [0.19, 0.17, 0.24]),
        egg(BODY, COAT, 0.07, [0.0, 0.60, 0.21], [0.15, 0.22, 0.16]),
        egg(BODY, COAT, 0.06, [0.0, 0.77, 0.18], [0.07, 0.06, 0.12]),
        egg(BODY, COAT, 0.08, [0.0, 0.67, -0.27], [0.15, 0.155, 0.16]),
        cone(
            NECK,
            COAT,
            0.07,
            [0.0, 0.66, 0.26],
            0.12,
            [0.0, 0.89, 0.42],
            0.062,
        ),
        egg(HEAD, COAT, 0.025, [0.0, 0.915, 0.44], [0.068, 0.065, 0.075]),
        cone(
            HEAD,
            COAT,
            0.025,
            [0.0, 0.90, 0.46],
            0.063,
            [0.0, 0.79, 0.61],
            0.033,
        ),
    ];
    legs(
        &mut m,
        &Legs {
            front: [[0.10, 0.50, 0.21], [0.095, 0.27, 0.22], [0.095, 0.0, 0.22]],
            hind: [[0.10, 0.54, -0.26], [0.10, 0.30, -0.33], [0.10, 0.0, -0.28]],
            thick: [0.062, 0.03, 0.025],
            haunch: 1.35,
            muscle: 0.08,
            upper: COAT,
            lower: COAT,
            hoof: DARK,
        },
    );
    face(
        &mut m,
        [0.056, 0.89, 0.515],
        0.012,
        [0.014, 0.80, 0.645],
        0.008,
    );
    ears(&mut m, [0.055, 0.915, 0.43], [0.17, 0.86, 0.43], 0.03, COAT);
    let reach = if variant == 0 { 1.0 } else { 0.5 };
    horn(
        &mut m,
        &[
            [0.032, 0.95, 0.45],
            [0.05, 0.95 + 0.12 * reach, 0.40],
            [0.07, 0.95 + 0.16 * reach, 0.45 - 0.15 * reach],
            [0.10, 0.95 + 0.12 * reach, 0.45 - 0.24 * reach],
        ],
        0.024,
    );
    // The beard.
    m.tubes.push(limb(
        COAT,
        HEAD,
        &[
            ([0.0, 0.795, 0.55], 0.018, 0.02),
            ([0.0, 0.70, 0.535], 0.006, 0.008),
        ],
    ));
    tail(
        &mut m,
        COAT,
        &[
            ([0.0, 0.72, -0.38], 0.04),
            ([0.0, 0.80, -0.46], 0.032),
            ([0.0, 0.86, -0.47], 0.012),
        ],
    );
    m
}

fn camel(_: usize) -> Model {
    let mut m = empty(
        [0.0, 1.46, 0.66],
        [0.0, 1.90, 1.36],
        [0.0, 1.68, -0.80],
        1.05,
        0.042,
    );
    m.stance.graze = [1.75, -0.7];
    // The wool that stays on hump and neck.
    m.lumps = 0.022;
    m.blobs = vec![
        egg(BODY, COAT, 0.0, [0.0, 1.52, -0.02], [0.31, 0.37, 0.68]),
        // Deep in the chest, drawn up to the hips.
        egg(BODY, COAT, 0.14, [0.0, 1.44, 0.38], [0.29, 0.46, 0.34]),
        egg(BODY, COAT, 0.14, [0.0, 1.64, -0.54], [0.24, 0.26, 0.29]),
        // One hump.
        cone(
            BODY,
            FLEECE,
            0.17,
            [0.0, 1.74, -0.04],
            0.31,
            [0.0, 2.14, -0.12],
            0.13,
        ),
        // The neck drops from the breast and curves up again.
        cone(
            NECK,
            COAT,
            0.13,
            [0.0, 1.44, 0.64],
            0.21,
            [0.0, 1.36, 0.98],
            0.145,
        ),
        cone(
            NECK,
            COAT,
            0.09,
            [0.0, 1.36, 0.98],
            0.145,
            [0.0, 1.57, 1.24],
            0.11,
        ),
        cone(
            NECK,
            COAT,
            0.07,
            [0.0, 1.57, 1.24],
            0.11,
            [0.0, 1.91, 1.37],
            0.085,
        ),
        cone(
            NECK,
            FLEECE,
            0.05,
            [0.0, 1.30, 1.00],
            0.085,
            [0.0, 1.52, 1.27],
            0.06,
        ),
        egg(HEAD, COAT, 0.05, [0.0, 1.96, 1.43], [0.105, 0.11, 0.14]),
        cone(
            HEAD,
            COAT,
            0.04,
            [0.0, 1.95, 1.47],
            0.095,
            [0.0, 1.86, 1.73],
            0.062,
        ),
        egg(HEAD, COAT, 0.025, [0.0, 1.845, 1.73], [0.068, 0.06, 0.07]),
    ];
    legs(
        &mut m,
        &Legs {
            front: [[0.21, 1.24, 0.44], [0.18, 0.68, 0.48], [0.18, 0.0, 0.47]],
            hind: [[0.21, 1.34, -0.55], [0.18, 0.76, -0.73], [0.18, 0.0, -0.62]],
            thick: [0.13, 0.07, 0.047],
            haunch: 1.3,
            muscle: 0.15,
            upper: COAT,
            lower: COAT,
            hoof: COAT,
        },
    );
    // Broad soft feet.
    for (n, (x, z)) in [(-0.18, 0.47), (0.18, 0.47), (-0.18, -0.62), (0.18, -0.62)]
        .into_iter()
        .enumerate()
    {
        m.tubes.push(limb(
            COAT,
            LOWER + n as u8,
            &[
                ([x, 0.135, z + 0.02], 0.07, 0.075),
                ([x, 0.09, z + 0.05], 0.105, 0.125),
                ([x, 0.057, z + 0.06], 0.10, 0.12),
            ],
        ));
    }
    face(
        &mut m,
        [0.092, 1.985, 1.51],
        0.018,
        [0.028, 1.865, 1.795],
        0.014,
    );
    ears(&mut m, [0.07, 2.04, 1.36], [0.13, 2.14, 1.32], 0.032, COAT);
    tail(
        &mut m,
        COAT,
        &[
            ([0.0, 1.70, -0.80], 0.05),
            ([0.0, 1.38, -0.88], 0.026),
            ([0.0, 1.00, -0.87], 0.032),
        ],
    );
    m
}

fn pig(_: usize) -> Model {
    let mut m = empty(
        [0.0, 0.50, 0.30],
        [0.0, 0.54, 0.45],
        [0.0, 0.62, -0.50],
        0.20,
        0.024,
    );
    m.stance.graze = [0.65, 0.15];
    m.blobs = vec![
        egg(BODY, COAT, 0.0, [0.0, 0.50, -0.02], [0.23, 0.25, 0.46]),
        egg(BODY, COAT, 0.1, [0.0, 0.52, 0.22], [0.215, 0.26, 0.21]),
        egg(BODY, COAT, 0.1, [0.0, 0.52, -0.30], [0.22, 0.24, 0.22]),
        cone(
            NECK,
            COAT,
            0.1,
            [0.0, 0.52, 0.32],
            0.18,
            [0.0, 0.54, 0.48],
            0.14,
        ),
        cone(
            HEAD,
            COAT,
            0.06,
            [0.0, 0.55, 0.50],
            0.135,
            [0.0, 0.45, 0.72],
            0.062,
        ),
        cone(
            HEAD,
            PALE,
            0.012,
            [0.0, 0.455, 0.71],
            0.058,
            [0.0, 0.435, 0.76],
            0.055,
        ),
    ];
    legs(
        &mut m,
        &Legs {
            front: [[0.135, 0.36, 0.24], [0.13, 0.18, 0.25], [0.13, 0.0, 0.25]],
            hind: [[0.14, 0.38, -0.30], [0.13, 0.19, -0.36], [0.13, 0.0, -0.32]],
            thick: [0.072, 0.034, 0.027],
            haunch: 1.3,
            muscle: 0.0,
            upper: COAT,
            lower: COAT,
            hoof: DARK,
        },
    );
    face(
        &mut m,
        [0.095, 0.58, 0.60],
        0.011,
        [0.022, 0.437, 0.815],
        0.011,
    );
    ears(&mut m, [0.08, 0.66, 0.50], [0.15, 0.70, 0.60], 0.05, SKIN);
    tail(
        &mut m,
        SKIN,
        &[
            ([0.0, 0.62, -0.48], 0.018),
            ([0.02, 0.66, -0.54], 0.013),
            ([0.04, 0.60, -0.55], 0.01),
            ([0.0, 0.57, -0.53], 0.006),
        ],
    );
    m
}

/// Red deer and reindeer: the second stockier, lower in the head, with a mane
/// and greater antlers.
fn deer(reindeer: bool, variant: usize) -> Model {
    let neck_top = if reindeer {
        [0.0, 1.20, 0.72]
    } else {
        [0.0, 1.38, 0.66]
    };
    let mut m = empty([0.0, 0.92, 0.36], neck_top, [0.0, 1.02, -0.56], 0.52, 0.03);
    m.stance.graze = if reindeer {
        [1.45, -0.45]
    } else {
        [1.75, -0.6]
    };
    let thick = if reindeer { 1.12 } else { 0.98 };
    m.blobs = vec![
        egg(
            BODY,
            COAT,
            0.0,
            [0.0, 0.94, -0.03],
            [0.215 * thick, 0.23 * thick, 0.48],
        ),
        // A deep chest, the withers over it, and behind them the belly drawn up
        // to a high rump.
        egg(
            BODY,
            COAT,
            0.1,
            [0.0, 0.88, 0.27],
            [0.21 * thick, 0.31 * thick, 0.24],
        ),
        egg(
            BODY,
            COAT,
            0.1,
            [0.0, 1.10, 0.22],
            [0.11 * thick, 0.10, 0.18],
        ),
        egg(
            BODY,
            COAT,
            0.1,
            [0.0, 1.0, -0.36],
            [0.20 * thick, 0.21 * thick, 0.24],
        ),
    ];
    let [x, y, z] = neck_top;
    if reindeer {
        m.blobs.extend([
            cone(
                NECK,
                PALE,
                0.09,
                [0.0, 0.97, 0.38],
                0.19,
                [x, y - 0.02, z],
                0.095,
            ),
            // The mane that hangs from throat and breast.
            cone(
                NECK,
                PALE,
                0.08,
                [0.0, 0.76, 0.47],
                0.105,
                [0.0, y - 0.15, z - 0.03],
                0.06,
            ),
        ]);
    } else {
        m.blobs.push(cone(
            NECK,
            COAT,
            0.09,
            [0.0, 0.95, 0.38],
            0.17,
            [x, y - 0.01, z],
            0.07,
        ));
    }
    let muzzle = if reindeer { PALE } else { COAT };
    m.blobs.extend([
        egg(
            HEAD,
            COAT,
            0.03,
            [0.0, y + 0.035, z + 0.04],
            [0.085, 0.08, 0.095],
        ),
        cone(
            HEAD,
            COAT,
            0.03,
            [0.0, y + 0.02, z + 0.07],
            0.072,
            [x, y - 0.09, z + 0.24],
            if reindeer { 0.055 } else { 0.04 },
        ),
        egg(
            HEAD,
            muzzle,
            0.015,
            [0.0, y - 0.092, z + 0.245],
            if reindeer {
                [0.064, 0.05, 0.055]
            } else {
                [0.045, 0.04, 0.045]
            },
        ),
    ]);
    legs(
        &mut m,
        &Legs {
            front: [[0.135, 0.74, 0.30], [0.125, 0.41, 0.31], [0.125, 0.0, 0.31]],
            hind: [
                [0.135, 0.80, -0.36],
                [0.125, 0.45, -0.51],
                [0.125, 0.0, -0.40],
            ],
            thick: [0.075, 0.033, 0.026],
            haunch: 1.4,
            muscle: 0.105,
            upper: COAT,
            lower: if reindeer { SKIN } else { COAT },
            hoof: DARK,
        },
    );
    face(
        &mut m,
        [0.074, y + 0.03, z + 0.10],
        0.014,
        [0.018, y - 0.085, z + 0.285],
        0.011,
    );
    ears(
        &mut m,
        [0.06, y + 0.08, z],
        [0.17, y + 0.15, z - 0.03],
        0.038,
        COAT,
    );
    // Hinds of the red deer bear none.
    if reindeer || variant == 0 {
        let s = if reindeer { 1.0 } else { 0.85 };
        let p = |dx: f32, dy: f32, dz: f32| [dx * s, y + 0.09 + dy * s, z + 0.02 + dz * s];
        if reindeer {
            horn(
                &mut m,
                &[
                    p(0.05, 0.0, 0.0),
                    p(0.13, 0.20, -0.12),
                    p(0.22, 0.38, -0.12),
                    p(0.24, 0.52, 0.02),
                    p(0.22, 0.60, 0.16),
                ],
                0.026,
            );
            horn(
                &mut m,
                &[
                    p(0.06, 0.03, 0.02),
                    p(0.08, 0.10, 0.18),
                    p(0.05, 0.19, 0.28),
                ],
                0.018,
            );
            horn(
                &mut m,
                &[
                    p(0.22, 0.38, -0.12),
                    p(0.27, 0.48, -0.24),
                    p(0.27, 0.58, -0.25),
                ],
                0.014,
            );
        } else {
            horn(
                &mut m,
                &[
                    p(0.05, 0.0, 0.0),
                    p(0.14, 0.18, -0.07),
                    p(0.21, 0.36, -0.05),
                    p(0.20, 0.52, 0.04),
                ],
                0.025,
            );
            horn(&mut m, &[p(0.08, 0.06, -0.01), p(0.10, 0.13, 0.14)], 0.016);
            horn(&mut m, &[p(0.21, 0.36, -0.05), p(0.30, 0.50, -0.03)], 0.015);
        }
    }
    tail(
        &mut m,
        PALE,
        &[([0.0, 1.04, -0.55], 0.045), ([0.0, 0.94, -0.62], 0.025)],
    );
    m
}

fn hen(variant: usize) -> Model {
    let mut m = empty(
        [0.0, 0.29, 0.08],
        [0.0, 0.40, 0.14],
        [0.0, 0.30, -0.12],
        0.10,
        0.017,
    );
    m.stance.graze = [1.9, -0.2];
    m.blobs = vec![
        egg(BODY, COAT, 0.0, [0.0, 0.245, -0.01], [0.10, 0.11, 0.16]),
        egg(BODY, COAT, 0.05, [0.0, 0.245, 0.07], [0.085, 0.10, 0.085]),
        cone(
            BODY,
            COAT,
            0.05,
            [0.0, 0.27, -0.08],
            0.07,
            [0.0, 0.37, -0.20],
            0.02,
        ),
        cone(
            NECK,
            COAT,
            0.035,
            [0.0, 0.28, 0.09],
            0.062,
            [0.0, 0.41, 0.15],
            0.033,
        ),
        egg(HEAD, COAT, 0.012, [0.0, 0.425, 0.16], [0.036, 0.036, 0.042]),
    ];
    if variant == 1 {
        m.blobs[0] = egg(BODY, COAT, 0.0, [0.0, 0.235, -0.01], [0.11, 0.105, 0.155]);
    }
    both(|s| {
        m.balls
            .push((Vec3::new(0.033 * s, 0.433, 0.175), 0.006, HEAD, EYE));
    });
    m.tubes.push(limb(
        BEAK,
        HEAD,
        &[
            ([0.0, 0.42, 0.19], 0.014, 0.012),
            ([0.0, 0.41, 0.235], 0.002, 0.002),
        ],
    ));
    m.tubes.push(limb(
        RED,
        HEAD,
        &[
            ([0.0, 0.455, 0.19], 0.005, 0.008),
            ([0.0, 0.482, 0.165], 0.007, 0.022),
            ([0.0, 0.455, 0.125], 0.004, 0.006),
        ],
    ));
    m.tubes.push(limb(
        RED,
        HEAD,
        &[
            ([0.0, 0.40, 0.19], 0.008, 0.008),
            ([0.0, 0.375, 0.185], 0.009, 0.009),
        ],
    ));
    // Tail feathers.
    for (lean, up) in [(0.0, 0.44), (-0.035, 0.41), (0.035, 0.41)] {
        m.tubes.push(limb(
            COAT,
            TAIL,
            &[
                ([lean * 0.3, 0.30, -0.13], 0.02, 0.04),
                ([lean, 0.39, -0.21], 0.012, 0.045),
                ([lean * 1.4, up, -0.25], 0.003, 0.008),
            ],
        ));
    }
    for (n, s) in [-1.0f32, 1.0].into_iter().enumerate() {
        let x = 0.042 * s;
        let bone = UPPER + n as u8;
        m.tubes.push(limb(
            BEAK,
            bone,
            &[
                ([x, 0.17, 0.0], 0.016, 0.018),
                ([x, 0.09, -0.005], 0.007, 0.007),
                ([x, 0.008, 0.0], 0.007, 0.007),
            ],
        ));
        for toe in [-0.025f32, 0.0, 0.025] {
            m.tubes.push(limb(
                BEAK,
                bone,
                &[
                    ([x, 0.008, 0.0], 0.006, 0.006),
                    ([x + toe, 0.006, 0.05], 0.003, 0.003),
                ],
            ));
        }
        m.stance.pivots[usize::from(bone)] = Vec3::new(x, 0.18, 0.0);
    }
    m
}

fn dog(variant: usize) -> Model {
    let mut m = empty(
        [0.0, 0.52, 0.22],
        [0.0, 0.66, 0.34],
        [0.0, 0.54, -0.34],
        0.28,
        0.018,
    );
    m.stance.graze = [1.1, -0.2];
    m.blobs = vec![
        egg(BODY, COAT, 0.0, [0.0, 0.48, -0.03], [0.12, 0.13, 0.31]),
        egg(BODY, COAT, 0.06, [0.0, 0.49, 0.16], [0.14, 0.165, 0.17]),
        egg(BODY, COAT, 0.06, [0.0, 0.50, -0.26], [0.11, 0.12, 0.13]),
        cone(
            NECK,
            COAT,
            0.05,
            [0.0, 0.53, 0.22],
            0.10,
            [0.0, 0.66, 0.36],
            0.065,
        ),
        egg(HEAD, COAT, 0.025, [0.0, 0.69, 0.39], [0.075, 0.072, 0.085]),
        cone(
            HEAD,
            PALE,
            0.02,
            [0.0, 0.675, 0.43],
            0.045,
            [0.0, 0.65, 0.54],
            0.028,
        ),
    ];
    legs(
        &mut m,
        &Legs {
            front: [[0.085, 0.38, 0.18], [0.08, 0.20, 0.19], [0.08, 0.0, 0.20]],
            hind: [
                [0.085, 0.42, -0.24],
                [0.08, 0.22, -0.31],
                [0.08, 0.0, -0.25],
            ],
            thick: [0.047, 0.023, 0.019],
            haunch: 1.4,
            muscle: 0.0,
            upper: COAT,
            lower: PALE,
            hoof: PALE,
        },
    );
    face(
        &mut m,
        [0.042, 0.71, 0.455],
        0.01,
        [0.008, 0.655, 0.567],
        0.013,
    );
    let tip = if variant == 0 {
        [0.09, 0.80, 0.37]
    } else {
        [0.12, 0.66, 0.38]
    };
    ears(&mut m, [0.05, 0.735, 0.37], tip, 0.035, COAT);
    tail(
        &mut m,
        COAT,
        &[
            ([0.0, 0.54, -0.33], 0.035),
            ([0.0, 0.62, -0.46], 0.032),
            ([0.0, 0.74, -0.50], 0.012),
        ],
    );
    m
}

/// A crow or rook on the wing, about its own middle. Its wings turn at the
/// shoulder and at the wrist.
fn bird(_: usize) -> Model {
    let mut m = empty(
        [0.0, 0.0, 0.10],
        [0.0, 0.0, 0.16],
        [0.0, 0.0, -0.14],
        0.0,
        0.02,
    );
    m.blobs = vec![
        egg(BODY, COAT, 0.0, [0.0, 0.0, 0.0], [0.07, 0.065, 0.19]),
        egg(HEAD, COAT, 0.03, [0.0, 0.02, 0.19], [0.045, 0.045, 0.06]),
    ];
    m.tubes.push(limb(
        DARK,
        HEAD,
        &[
            ([0.0, 0.015, 0.23], 0.016, 0.014),
            ([0.0, 0.01, 0.30], 0.002, 0.002),
        ],
    ));
    m.tubes.push(Tube {
        zone: COAT,
        rings: [(-0.13, 0.04), (-0.24, 0.065), (-0.32, 0.075)]
            .map(|(z, w)| (Vec3::new(0.0, 0.0, z), w, 0.006, TAIL, TAIL, 0.0))
            .into(),
    });
    for (n, s) in [-1.0f32, 1.0].into_iter().enumerate() {
        let (inner, outer) = (UPPER + n as u8, LOWER + n as u8);
        let ring = |x: f32, z: f32, chord: f32, a: u8, b: u8, share: f32| {
            (Vec3::new(x * s, 0.0, z), 0.008, chord, a, b, share)
        };
        m.tubes.push(Tube {
            zone: COAT,
            rings: vec![
                ring(0.03, 0.03, 0.09, inner, BODY, 0.5),
                ring(0.14, 0.04, 0.095, inner, inner, 0.0),
                ring(0.26, 0.05, 0.085, inner, outer, 0.5),
            ],
        });
        m.tubes.push(Tube {
            zone: COAT,
            rings: vec![
                ring(0.26, 0.05, 0.085, outer, inner, 0.5),
                ring(0.37, 0.02, 0.065, outer, outer, 0.0),
                ring(0.50, -0.06, 0.02, outer, outer, 0.0),
            ],
        });
        m.stance.pivots[usize::from(inner)] = Vec3::new(0.04 * s, 0.0, 0.03);
        m.stance.pivots[usize::from(outer)] = Vec3::new(0.26 * s, 0.0, 0.05);
    }
    m
}

impl Species {
    #[cfg(test)]
    pub const ALL: [Self; 10] = [
        Self::Sheep,
        Self::Cow,
        Self::Goat,
        Self::Camel,
        Self::Pig,
        Self::Deer,
        Self::Reindeer,
        Self::Hen,
        Self::Dog,
        Self::Bird,
    ];

    fn model(self, variant: usize) -> Model {
        match self {
            Self::Sheep => sheep(variant),
            Self::Cow => cow(variant),
            Self::Goat => goat(variant),
            Self::Camel => camel(variant),
            Self::Pig => pig(variant),
            Self::Deer => deer(false, variant),
            Self::Reindeer => deer(true, variant),
            Self::Hen => hen(variant),
            Self::Dog => dog(variant),
            Self::Bird => bird(variant),
        }
    }

    pub fn stance(self) -> Stance {
        self.model(0).stance
    }
}

/// How many builds a species has.
pub const VARIANTS: usize = 2;

/// The mesh of a species, finely for near by or coarsely for far off.
pub fn build(species: Species, variant: usize, far: bool) -> Mesh {
    let model = species.model(variant);
    let mut out = Buffers::default();
    let coarse = if far { 2.6 } else { 1.0 };
    surface(&model, model.cell * coarse, &mut out);
    let sides = if far { 4 } else { 9 };
    for t in &model.tubes {
        tube(t, sides, &mut out);
    }
    for &(at, r, bone, zone) in &model.balls {
        if !far {
            ball(at, r, bone, zone, 6, &mut out);
        }
    }
    out.mesh()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_animal_stands_on_the_ground_and_is_cheap_far_off() {
        for species in Species::ALL {
            for variant in 0..VARIANTS {
                let near = build(species, variant, false);
                let far = build(species, variant, true);
                let count = |m: &Mesh| m.indices().map_or(0, |i| i.len() / 3);
                println!(
                    "{species:?} {variant}: {} triangles, {} far",
                    count(&near),
                    count(&far)
                );
                assert!((300..20_000).contains(&count(&near)), "{species:?}");
                assert!(count(&far) < 2_200, "{species:?} {}", count(&far));
                let low = near
                    .attribute(Mesh::ATTRIBUTE_POSITION)
                    .and_then(|a| a.as_float3())
                    .expect("positions")
                    .iter()
                    .map(|p| p[1])
                    .fold(f32::MAX, f32::min);
                if species != Species::Bird {
                    assert!(low.abs() < 0.03, "{species:?} stands at {low}");
                }
            }
        }
    }
}
