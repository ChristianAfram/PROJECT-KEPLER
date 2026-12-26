//! What people made of the ground: streets, yards, parks, fields, sidings. Flat
//! pieces laid over the terrain, which goes on being the ground everywhere else;
//! `paving.wesl` gives them the terrain's own scans and grass.

use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::geo::{Line, P};
use super::plan::Site;

/// Kinds of surface, in the order of `paving.wesl`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Floor {
    Earth,
    Cobbles,
    Tar,
    /// Trodden earth and grass between houses.
    Yard,
    Grass,
    Field,
    Rail,
    Stone,
    /// Cinders, coal and mud where people work.
    Works,
}

/// How a surface looks: its kind, colour, how green it is or how busy, and how
/// many of its lamps burn at night, 0 to 1.
#[derive(Clone, Copy, Debug)]
pub struct Lay {
    pub floor: Floor,
    pub tint: Vec3,
    pub share: f32,
    pub lamps: f32,
}

/// Edges longer than this are halved, so that a surface follows the ground, metres.
const EDGE_M: f64 = 70.0;
/// Surfaces lie so far above the ground, and each kind of way over the one
/// before, metres.
const LIFT_M: f32 = 0.14;
const STEP_M: f32 = 0.035;

/// Surfaces that share one mesh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paving {
    at: Vec<[f32; 3]>,
    /// Metres along and across; across is 0 in the middle of a way.
    uv: Vec<[f32; 2]>,
    /// The kind of surface, and half the width of a way.
    kind: Vec<[f32; 2]>,
    /// Colour, and share and lamps in one.
    look: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

/// A point in render space, `up` metres above the ground.
pub fn over(site: &Site, at: P, up: f32) -> Vec3 {
    let height = site.height(at) - site.height(P::default());
    Vec3::new(at.x as f32, height as f32 + up, -at.y as f32)
}

impl Paving {
    fn point(&mut self, site: &Site, at: P, up: f32, uv: [f32; 2], half: f32, lay: &Lay) -> u32 {
        self.at.push(over(site, at, up).to_array());
        self.uv.push(uv);
        self.kind.push([f32::from(lay.floor as u8), half]);
        // Lamps in steps of a hundredth before the point, the share behind it.
        let both = (lay.lamps.clamp(0.0, 1.0) * 100.0).round() + lay.share.clamp(0.0, 0.99);
        self.look.push(lay.tint.extend(both).to_array());
        self.at.len() as u32 - 1
    }

    /// A way of this half width, `rank` steps above the yards.
    pub fn way(&mut self, site: &Site, line: &[P], half: f64, rank: u8, lay: &Lay) {
        let line = Line::new(line.to_vec());
        if line.at.len() < 2 || line.len() < 0.5 {
            return;
        }
        let up = LIFT_M + STEP_M * f32::from(rank + 1);
        let n = line.at.len();
        let mut last: Option<[u32; 2]> = None;
        for i in 0..n {
            let here = line.at[i];
            let into = (here - line.at[i.saturating_sub(1)]).unit();
            let on = (line.at[(i + 1).min(n - 1)] - here).unit();
            let along = match (i == 0, i == n - 1) {
                (true, _) => on,
                (_, true) => into,
                _ => (into + on).unit(),
            };
            // Wider in a bend, or the way would grow thin there.
            let side = if i == 0 || i == n - 1 {
                on + into
            } else {
                into
            };
            let bend = along.dot(side.unit()).clamp(0.6, 1.0);
            let out = along.left() * (half / bend);
            let far = line.far(i) as f32;
            let wide = half as f32;
            let pair = [
                self.point(site, here + out, up, [far, wide], wide, lay),
                self.point(site, here - out, up, [far, -wide], wide, lay),
            ];
            if let Some([a, b]) = last {
                self.indices.extend([a, b, pair[1], a, pair[1], pair[0]]);
            }
            last = Some(pair);
        }
    }

    /// A piece of ground with any outline, counter-clockwise. `along` is the
    /// direction of its furrows or beds.
    pub fn ground(&mut self, site: &Site, outline: &[P], along: P, up: f32, lay: &Lay) {
        let Some(&origin) = outline.first() else {
            return;
        };
        let across = along.left();
        let mut corners: Vec<P> = Vec::new();
        let mut names: std::collections::BTreeMap<[i64; 2], u32> = Default::default();
        let mut open: Vec<[P; 3]> = triangles(outline);
        while let Some([a, b, c]) = open.pop() {
            // Halves hang on the edge alone, so neighbours break it alike.
            let long = |p: P, q: P| p.to(q) > EDGE_M;
            let sides = [(a, b, c), (b, c, a), (c, a, b)];
            let longest = sides
                .into_iter()
                .filter(|(p, q, _)| long(*p, *q))
                .max_by(|x, y| x.0.to(x.1).total_cmp(&y.0.to(y.1)));
            if let Some((p, q, r)) = longest {
                let m = p.mix(q, 0.5);
                open.extend([[p, m, r], [m, q, r]]);
                continue;
            }
            for at in [a, b, c] {
                let key = [at.x, at.y].map(|v| (v * 100.0).round() as i64);
                let index = *names.entry(key).or_insert_with(|| {
                    corners.push(at);
                    let d = at - origin;
                    let uv = [d.dot(along) as f32, d.dot(across) as f32];
                    self.point(site, at, LIFT_M + up, uv, 0.0, lay)
                });
                self.indices.push(index);
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }

    /// What its mesh takes on the graphics card.
    pub fn bytes(&self) -> usize {
        self.at.len() * (12 + 12 + 8 + 8 + 16) + self.indices.len() * 4
    }

    pub fn bounds(&self) -> Aabb {
        let at = self.at.iter().map(|at| Vec3::from_array(*at));
        Aabb::enclosing(at).unwrap_or_default()
    }

    pub fn mesh(&self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.at.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; self.at.len()])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.kind.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.look.clone())
        .with_inserted_indices(Indices::U32(self.indices.clone()))
    }
}

/// An outline cut into triangles by its ears.
fn triangles(outline: &[P]) -> Vec<[P; 3]> {
    let mut left: Vec<P> = Vec::with_capacity(outline.len());
    for at in outline {
        if left.last().is_none_or(|l| l.to(*at) > 0.05) {
            left.push(*at);
        }
    }
    let mut out = Vec::new();
    let mut waited = 0;
    let mut i = 0;
    while left.len() > 3 && waited < left.len() {
        let n = left.len();
        let (a, b, c) = (left[(i + n - 1) % n], left[i % n], left[(i + 1) % n]);
        let turns = (b - a).cross(c - b);
        let inside = |q: &P| {
            let on = |x: P, y: P| (y - x).cross(*q - x) > 1e-9;
            on(a, b) && on(b, c) && on(c, a)
        };
        if turns.abs() < 1e-6 {
            left.remove(i % n);
            waited = 0;
        } else if turns > 0.0 && !left.iter().any(inside) {
            out.push([a, b, c]);
            left.remove(i % n);
            waited = 0;
            // Not the next at once, or all triangles would meet in one corner.
            i += 1;
        } else {
            waited += 1;
            i += 1;
        }
        i %= left.len().max(1);
    }
    if let [a, b, c] = left[..] {
        out.push([a, b, c]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::geo::p;
    use super::*;

    #[test]
    fn the_ears_of_an_outline_cover_it_once() {
        let l = [
            p(0.0, 0.0),
            p(10.0, 0.0),
            p(10.0, 4.0),
            p(4.0, 4.0),
            p(4.0, 9.0),
            p(0.0, 9.0),
        ];
        let parts = triangles(&l);
        let area: f64 = parts
            .iter()
            .map(|[a, b, c]| (*b - *a).cross(*c - *a) / 2.0)
            .sum();
        assert!((area - 60.0).abs() < 1e-6, "{area}");
        assert!(parts.iter().all(|[a, b, c]| (*b - *a).cross(*c - *a) > 0.0));
    }
}
