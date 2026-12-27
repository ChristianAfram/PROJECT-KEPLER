//! What people made of the ground: streets, yards, parks, fields, sidings. Flat
//! pieces laid over the terrain, which goes on being the ground everywhere else;
//! `paving.wesl` gives them the terrain's own scans and grass.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, MeshAttributeCompressionFlags, MeshCompressionArgs, PrimitiveTopology};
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

/// Edges longer than this are halved, and those that the ground leaves by this
/// much, metres.
const EDGE_M: f64 = 260.0;
const BUMP_M: f64 = 0.16;
/// Surfaces lie so far above the ground, and each kind of way over the one
/// before, metres.
const LIFT_M: f32 = 0.14;
const STEP_M: f32 = 0.035;
/// Between the numbers of two kinds of surface, as in `paving.wesl`.
const KIND_STEP: f32 = 200.0;
/// Straight pieces of a round end.
const ROUND: u32 = 4;
/// Corners that a short index can count.
const SMALL: usize = 65_536;

/// Points of a line that lie so near to the straight between others are left out,
/// metres aside and up.
const ASIDE_M: f64 = 0.45;
const UP_M: f64 = 0.20;

/// Surfaces that share one mesh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paving {
    at: Vec<[f32; 3]>,
    /// Metres along and across; across is 0 in the middle of a way.
    uv: Vec<[f32; 2]>,
    /// Which of the looks, and half the width of a way.
    which: Vec<[f32; 2]>,
    /// Colour, and kind of surface, lamps and share in one.
    looks: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

/// A point in render space, `up` metres above the ground.
pub fn over(site: &Site, at: P, up: f32) -> Vec3 {
    let height = site.height(at) - site.height(P::default());
    Vec3::new(at.x as f32, height as f32 + up, -at.y as f32)
}

/// How far a way of this rank lies above the ground.
pub fn lift(rank: f32) -> f32 {
    LIFT_M + STEP_M * (rank + 1.0)
}

/// How a way begins or ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// Under another way.
    Square,
    /// By itself.
    Round,
    /// Growing to this half width, where a broader or narrower one goes on.
    To(f64),
}

/// Metres in which one breadth goes over into another.
const TAPER_M: f64 = 14.0;

/// How broad the pavement at each side of a way is; as in `paving.wesl`.
pub fn walk(half: f64, lay: &Lay) -> f64 {
    let is_paved = matches!(lay.floor, Floor::Cobbles | Floor::Tar);
    if is_paved && half > 2.6 && lay.share >= 0.3 {
        (half * 0.27).min(2.4)
    } else {
        0.0
    }
}

impl Paving {
    fn point(&mut self, site: &Site, at: P, up: f32, uv: [f32; 2], half: f32, lay: &Lay) -> u32 {
        self.at.push(over(site, at, up).to_array());
        self.uv.push(uv);
        // Lamps in steps of a hundredth, the kind before them, the share behind
        // the point.
        let lamps = (lay.lamps.clamp(0.0, 1.0) * 100.0).round();
        let all = f32::from(lay.floor as u8) * KIND_STEP + lamps + lay.share.clamp(0.0, 0.99);
        let look = lay.tint.extend(all).to_array();
        let known = self.looks.iter().rposition(|l| *l == look);
        let which = known.unwrap_or_else(|| {
            self.looks.push(look);
            self.looks.len() - 1
        });
        self.which.push([which as f32, half]);
        self.at.len() as u32 - 1
    }

    /// A way of this half width, `rank` steps above the yards.
    pub fn way(
        &mut self,
        site: &Site,
        line: &[P],
        (half, ends): (f64, [End; 2]),
        rank: f32,
        lay: &Lay,
    ) {
        let mut line = Line::new(plain(site, line));
        let long = line.len();
        if line.at.len() < 2 || long < 0.5 {
            return;
        }
        let taper = TAPER_M.min(long / 2.0);
        if ends.iter().any(|end| matches!(end, End::To(_))) {
            let mut at = line.part(0.0, taper);
            if long > 2.0 * taper + 0.1 {
                at.extend(line.part(taper, long - taper).into_iter().skip(1));
            }
            at.extend(line.part(long - taper, long).into_iter().skip(1));
            line = Line::new(at);
        }
        let half_at = |far: f64| {
            let near = |end: End, to: f64| match end {
                End::To(other) => other + (half - other) * (to / taper).min(1.0),
                _ => half,
            };
            let [first, last] = [near(ends[0], far), near(ends[1], long - far)];
            if (first - half).abs() > (last - half).abs() {
                first
            } else {
                last
            }
        };
        let up = lift(rank);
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
            let half = half_at(line.far(i));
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
            let is_round = i == 0 && ends[0] == End::Round || i == n - 1 && ends[1] == End::Round;
            if is_round {
                // All of the rim is edge, so the other side needs a corner anew.
                let ahead = along * if i == 0 { -half } else { half };
                let to = if i == 0 { -out } else { out };
                let mut before = if i == 0 { pair[0] } else { pair[1] };
                let middle = self.point(site, here, up, [far, 0.0], wide, lay);
                let side = if i == 0 { wide } else { -wide };
                for k in 1..=ROUND {
                    let turned = f64::from(k) / f64::from(ROUND) * std::f64::consts::PI;
                    let at = here + ahead * turned.sin() - to * turned.cos();
                    let uv = [far + (at - here).dot(along) as f32, side];
                    let next = self.point(site, at, up, uv, wide, lay);
                    self.indices.extend([middle, before, next]);
                    before = next;
                }
            }
        }
    }

    /// A piece of ground with any outline, counter-clockwise. `along` is the
    /// direction of its furrows or beds.
    pub fn ground(&mut self, site: &Site, outline: &[P], along: P, up: f32, lay: &Lay) {
        let Some(&origin) = outline.first() else {
            return;
        };
        let across = along.left();
        let most = if lay.floor == Floor::Field {
            2.0 * BUMP_M
        } else {
            BUMP_M
        };
        // From corner to corner, so that the first and the last point stay.
        let far = (0..outline.len()).max_by(|a, b| {
            let away = |i: usize| origin.to(outline[i]);
            away(*a).total_cmp(&away(*b))
        });
        let (there, back) = outline.split_at(far.unwrap_or(0));
        let there: Vec<P> = there.iter().chain(back.first()).copied().collect();
        let back: Vec<P> = back.iter().copied().chain([origin]).collect();
        let mut outline = plain(site, &there);
        outline.pop();
        outline.extend(plain(site, &back));
        outline.pop();
        let mut corners: Vec<P> = Vec::new();
        let mut names: std::collections::BTreeMap<[i64; 2], u32> = Default::default();
        let mut open: Vec<[P; 3]> = triangles(&outline);
        while let Some([a, b, c]) = open.pop() {
            // Halves hang on the edge alone, so neighbours break it alike.
            let long = |p: P, q: P| {
                let ends = [p, q].map(|at| site.height(at));
                p.to(q) > EDGE_M
                    || [0.25, 0.5, 0.75].into_iter().any(|t| {
                        let bump = site.height(p.mix(q, t)) - ends[0] - (ends[1] - ends[0]) * t;
                        p.to(q) > 12.0 && bump.abs() > most
                    })
            };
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
        let index = if self.at.len() < SMALL { 2 } else { 4 };
        self.at.len() * (8 + 4 + 4) + self.indices.len() * index + self.looks.len() * 16
    }

    pub fn looks(&self) -> &[[f32; 4]] {
        &self.looks
    }

    pub fn bounds(&self) -> [Vec3; 2] {
        let at = || self.at.iter().map(|at| Vec3::from_array(*at));
        [
            at().fold(Vec3::MAX, Vec3::min),
            at().fold(Vec3::MIN, Vec3::max),
        ]
    }

    /// Without normals, for all of it lies, and with short numbers.
    pub fn mesh(&self) -> Mesh {
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            // A mesh with short positions that is handed over whole loses the box
            // they are measured in (Bevy 0.20.1), so a copy has to stay.
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.at.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.which.clone())
        .with_inserted_indices(Indices::U32(self.indices.clone()));
        let short = mesh.compressed_mesh(&MeshCompressionArgs {
            compress_indices: true,
            compress_attributes: MeshAttributeCompressionFlags::COMPRESS_POSITION
                | MeshAttributeCompressionFlags::COMPRESS_UV0
                | MeshAttributeCompressionFlags::COMPRESS_UV1,
            ..MeshCompressionArgs::none()
        });
        // What cannot be shortened is drawn as it is.
        short.unwrap_or_else(|(mesh, _)| mesh)
    }
}

/// A line without the points that nobody would miss, on the ground as in the plan.
fn plain(site: &Site, line: &[P]) -> Vec<P> {
    let up: Vec<f64> = line.iter().map(|at| site.height(*at)).collect();
    let mut stays = vec![false; line.len()];
    let Some(last) = line.len().checked_sub(1) else {
        return Vec::new();
    };
    (stays[0], stays[last]) = (true, true);
    let mut open = vec![(0, last)];
    while let Some((from, to)) = open.pop() {
        let (a, b) = (line[from], line[to]);
        let long = a.to(b).max(1e-6);
        let off = |i: usize| {
            let d = line[i] - a;
            let along = (d.dot(b - a) / long / long).clamp(0.0, 1.0);
            let aside = line[i].to(a.mix(b, along));
            let above = up[i] - up[from] - (up[to] - up[from]) * along;
            (aside / ASIDE_M).max(above.abs() / UP_M)
        };
        let worst = (from + 1..to).max_by(|i, j| off(*i).total_cmp(&off(*j)));
        if let Some(i) = worst.filter(|i| off(*i) > 1.0) {
            stays[i] = true;
            open.extend([(from, i), (i, to)]);
        }
    }
    let kept = line.iter().zip(stays).filter(|(_, stays)| *stays);
    kept.map(|(at, _)| *at).collect()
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
