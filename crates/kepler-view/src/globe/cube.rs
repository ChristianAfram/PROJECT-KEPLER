//! The planet's surface as a cube blown up to a ball, each face a quadtree of
//! square patches. Neighbouring faces give the same directions along their
//! shared edge, so there is no seam but where levels differ.

use std::f64::consts::FRAC_PI_4;

use bevy::math::{DVec3, Vec3};
use kepler_sim::planet::RADIUS_KM;
use kepler_sim::planet::sphere::Dir;

/// Each face: outwards, along s, along t, with `s × t` outwards.
pub const FACES: [[DVec3; 3]; 6] = [
    [DVec3::X, DVec3::Y, DVec3::Z],
    [DVec3::NEG_X, DVec3::NEG_Y, DVec3::Z],
    [DVec3::Y, DVec3::NEG_X, DVec3::Z],
    [DVec3::NEG_Y, DVec3::X, DVec3::Z],
    [DVec3::Z, DVec3::Y, DVec3::NEG_X],
    [DVec3::NEG_Z, DVec3::Y, DVec3::X],
];

/// The finest patches are 3 km across, their vertices 100 m apart.
pub const DEEPEST: u8 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key {
    pub face: u8,
    pub level: u8,
    pub x: u32,
    pub y: u32,
}

/// Direction of a point of a face; `s` and `t` from 0 to 1. Equal steps are
/// nearly equal angles.
pub fn dir(face: u8, s: f64, t: f64) -> DVec3 {
    let [out, right, up] = FACES[usize::from(face)];
    let bend = |v: f64| ((2.0 * v - 1.0) * FRAC_PI_4).tan();
    (out + right * bend(s) + up * bend(t)).normalize()
}

/// Where a direction falls on a face, if it lies on that side of the planet.
/// Beyond 0..1 it is off the face.
pub fn on_face(face: u8, d: DVec3) -> Option<[f64; 2]> {
    let [out, right, up] = FACES[usize::from(face)];
    let along = d.dot(out);
    if along <= 0.2 {
        return None;
    }
    let flat = |v: f64| (v / along).atan() / FRAC_PI_4 * 0.5 + 0.5;
    Some([flat(d.dot(right)), flat(d.dot(up))])
}

impl Key {
    pub fn root(face: u8) -> Self {
        Self {
            face,
            level: 0,
            x: 0,
            y: 0,
        }
    }

    pub fn children(self) -> [Self; 4] {
        [[0, 0], [1, 0], [0, 1], [1, 1]].map(|[dx, dy]| Self {
            face: self.face,
            level: self.level + 1,
            x: self.x * 2 + dx,
            y: self.y * 2 + dy,
        })
    }

    /// A share of the way across the patch, as a share of the way across the face.
    pub fn across(self, u: f64, v: f64) -> [f64; 2] {
        let n = f64::from(1u32 << self.level);
        [(f64::from(self.x) + u) / n, (f64::from(self.y) + v) / n]
    }

    pub fn dir(self, u: f64, v: f64) -> DVec3 {
        let [s, t] = self.across(u, v);
        dir(self.face, s, t)
    }

    /// Kilometres along one side, about.
    pub fn side_km(self) -> f64 {
        RADIUS_KM * 2.0 * FRAC_PI_4 / f64::from(1u32 << self.level)
    }

    /// The angle from the patch's middle to its farthest corner.
    pub fn angle(self) -> f64 {
        let middle = self.dir(0.5, 0.5);
        let corners = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
        let far = corners.map(|[u, v]| middle.angle_between(self.dir(u, v)));
        far.into_iter().fold(0.0, f64::max)
    }
}

/// The planet's frame (`z` north) as a direction of the sim.
pub fn sim(d: DVec3) -> Dir {
    d.to_array()
}

/// The planet's frame turned into the picture's, where `y` is north.
pub fn render(d: DVec3) -> DVec3 {
    DVec3::new(d.x, d.z, -d.y)
}

pub fn render_f32(d: DVec3) -> Vec3 {
    render(d).as_vec3()
}
