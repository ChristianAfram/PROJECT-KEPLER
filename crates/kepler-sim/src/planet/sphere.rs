//! The round grid: about 40,000 cells of near equal area, their neighbours, and
//! which cell a direction falls in.
//!
//! The cells are the corners of an icosahedron whose triangles were halved six
//! times. Twelve cells have five neighbours, all others six.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The planet's radius, kilometres. A sixth of Earth's: cells lie 19 km apart, a
/// short day on foot, so ten thousand villages have a neighbour within a day or
/// two, a continent takes three months to cross, and there is still a far side.
pub const RADIUS_KM: f64 = 1_000.0;

/// A point on the planet as a unit vector. `z` is north.
pub type Dir = [f64; 3];

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct CellId(pub u32);

impl CellId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

impl std::fmt::Display for CellId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "c{}", self.0)
    }
}

// ---- vectors ---------------------------------------------------------------

pub fn dot(a: Dir, b: Dir) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Dir, b: Dir) -> Dir {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn add(a: Dir, b: Dir) -> Dir {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: Dir, b: Dir) -> Dir {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scale(a: Dir, k: f64) -> Dir {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub fn unit(a: Dir) -> Dir {
    let len = dot(a, a).sqrt();
    if len > 0.0 { scale(a, 1.0 / len) } else { a }
}

/// Kilometres along the ground.
pub fn distance_km(a: Dir, b: Dir) -> f64 {
    let c = cross(a, b);
    RADIUS_KM * dot(c, c).sqrt().atan2(dot(a, b))
}

/// Degrees, north and east positive.
pub fn lat_lon(d: Dir) -> (f64, f64) {
    let lat = d[2].clamp(-1.0, 1.0).asin().to_degrees();
    (lat, d[1].atan2(d[0]).to_degrees())
}

pub fn from_lat_lon(lat: f64, lon: f64) -> Dir {
    let ((s, c), (sl, cl)) = (lat.to_radians().sin_cos(), lon.to_radians().sin_cos());
    [c * cl, c * sl, s]
}

/// East and north along the ground. At the very pole any two will do.
pub fn compass(d: Dir) -> (Dir, Dir) {
    let level = (d[0] * d[0] + d[1] * d[1]).sqrt();
    let east = if level > 1e-9 {
        [-d[1] / level, d[0] / level, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    (east, cross(d, east))
}

// ---- the grid --------------------------------------------------------------

/// Halvings of the icosahedron's triangles: `10 * 4^6 + 2` cells.
const HALVINGS: usize = 6;
/// Rows and columns of the table of first guesses for [`Sphere::cell_at`].
const ROWS: usize = 96;
const COLUMNS: usize = 192;

#[derive(Clone, Debug)]
pub struct Sphere {
    centres: Vec<Dir>,
    area_km2: Vec<f64>,
    /// Anticlockwise seen from outside, the lowest id first.
    neighbours: Vec<[CellId; 6]>,
    sides: Vec<u8>,
    guesses: Vec<u32>,
}

impl Default for Sphere {
    fn default() -> Self {
        Self::new()
    }
}

impl Sphere {
    pub fn new() -> Self {
        let (centres, triangles) = subdivided();
        let (neighbours, sides) = rings(centres.len(), &triangles);
        let mut sphere = Self {
            centres,
            area_km2: Vec::new(),
            neighbours,
            sides,
            guesses: vec![0; ROWS * COLUMNS],
        };
        sphere.area_km2 = sphere.cells().map(|c| sphere.measure(c)).collect();
        let mut near = CellId(0);
        for slot in 0..sphere.guesses.len() {
            let (row, column) = (slot / COLUMNS, slot % COLUMNS);
            let lat = (row as f64 + 0.5) / ROWS as f64 * 180.0 - 90.0;
            let lon = (column as f64 + 0.5) / COLUMNS as f64 * 360.0 - 180.0;
            near = sphere.walk(near, from_lat_lon(lat, lon));
            sphere.guesses[slot] = near.0;
        }
        sphere
    }

    /// Always at least the twelve corners of the icosahedron.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.centres.len()
    }

    pub fn cells(&self) -> impl Iterator<Item = CellId> + use<> {
        (0..self.centres.len() as u32).map(CellId)
    }

    pub fn centre(&self, c: CellId) -> Dir {
        self.centres[c.index()]
    }

    pub fn area_km2(&self, c: CellId) -> f64 {
        self.area_km2[c.index()]
    }

    pub fn neighbours(&self, c: CellId) -> &[CellId] {
        &self.neighbours[c.index()][..usize::from(self.sides[c.index()])]
    }

    pub fn distance_km(&self, a: CellId, b: CellId) -> f64 {
        distance_km(self.centre(a), self.centre(b))
    }

    /// The cell whose centre is nearest.
    pub fn cell_at(&self, d: Dir) -> CellId {
        let (lat, lon) = lat_lon(d);
        let row = ((lat + 90.0) / 180.0 * ROWS as f64) as usize;
        let column = ((lon + 180.0) / 360.0 * COLUMNS as f64) as usize;
        let guess = self.guesses[row.min(ROWS - 1) * COLUMNS + column.min(COLUMNS - 1)];
        self.walk(CellId(guess), d)
    }

    /// Always to the neighbour nearest to `d`, until none is nearer. On a grid
    /// without obtuse triangles this cannot stop too early.
    fn walk(&self, from: CellId, d: Dir) -> CellId {
        let mut here = (dot(self.centre(from), d), from);
        loop {
            let mut best = here;
            for &n in self.neighbours(here.1) {
                let near = dot(self.centre(n), d);
                if near > best.0 {
                    best = (near, n);
                }
            }
            if best.1 == here.1 {
                return here.1;
            }
            here = best;
        }
    }

    /// The three cells around a point and its share in each. The shares add up
    /// to 1, and the first cell is the nearest.
    pub fn around(&self, d: Dir) -> [(CellId, f64); 3] {
        let c = self.cell_at(d);
        let ring = self.neighbours(c);
        let v = self.centre(c);
        let mut best = (f64::MIN, [(c, 1.0), (ring[0], 0.0), (ring[1], 0.0)]);
        for (k, &a) in ring.iter().enumerate() {
            let b = ring[(k + 1) % ring.len()];
            let (pa, pb) = (self.centre(a), self.centre(b));
            let shares = [
                dot(d, cross(pa, pb)),
                dot(d, cross(pb, v)),
                dot(d, cross(v, pa)),
            ];
            let least = shares[0].min(shares[1]).min(shares[2]);
            if least > best.0 {
                let [x, y, z] = shares.map(|s| s.max(0.0));
                let sum = x + y + z;
                best = (least, [(c, x / sum), (a, y / sum), (b, z / sum)]);
                if least >= 0.0 {
                    break;
                }
            }
        }
        best.1
    }

    /// Area of all that is nearer to this cell than to any other.
    fn measure(&self, c: CellId) -> f64 {
        let v = self.centre(c);
        let ring = self.neighbours(c);
        let corners: Vec<Dir> = (0..ring.len())
            .map(|k| {
                let a = self.centre(ring[k]);
                let b = self.centre(ring[(k + 1) % ring.len()]);
                unit(cross(sub(a, v), sub(b, v)))
            })
            .collect();
        let excess: f64 = (0..corners.len())
            .map(|k| solid_angle(v, corners[k], corners[(k + 1) % corners.len()]))
            .sum();
        excess * RADIUS_KM * RADIUS_KM
    }
}

fn solid_angle(a: Dir, b: Dir, c: Dir) -> f64 {
    let top = dot(a, cross(b, c));
    2.0 * top.atan2(1.0 + dot(a, b) + dot(b, c) + dot(c, a))
}

type Triangle = [u32; 3];

fn subdivided() -> (Vec<Dir>, Vec<Triangle>) {
    let g = f64::midpoint(1.0, 5.0_f64.sqrt());
    let mut points: Vec<Dir> = [
        [-1.0, g, 0.0],
        [1.0, g, 0.0],
        [-1.0, -g, 0.0],
        [1.0, -g, 0.0],
        [0.0, -1.0, g],
        [0.0, 1.0, g],
        [0.0, -1.0, -g],
        [0.0, 1.0, -g],
        [g, 0.0, -1.0],
        [g, 0.0, 1.0],
        [-g, 0.0, -1.0],
        [-g, 0.0, 1.0],
    ]
    .map(unit)
    .to_vec();
    let mut triangles: Vec<Triangle> = vec![
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    for _ in 0..HALVINGS {
        let mut middles = BTreeMap::new();
        let mut middle = |a: u32, b: u32| {
            *middles.entry((a.min(b), a.max(b))).or_insert_with(|| {
                points.push(unit(add(points[a as usize], points[b as usize])));
                points.len() as u32 - 1
            })
        };
        let mut finer = Vec::with_capacity(triangles.len() * 4);
        for [a, b, c] in triangles {
            let (ab, bc, ca) = (middle(a, b), middle(b, c), middle(c, a));
            finer.extend([[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
        }
        triangles = finer;
    }
    (points, triangles)
}

/// Every point's neighbours in the order in which they stand around it.
fn rings(points: usize, triangles: &[Triangle]) -> (Vec<[CellId; 6]>, Vec<u8>) {
    let mut next: Vec<Vec<(u32, u32)>> = vec![Vec::with_capacity(6); points];
    for &[a, b, c] in triangles {
        next[a as usize].push((b, c));
        next[b as usize].push((c, a));
        next[c as usize].push((a, b));
    }
    let mut rings = vec![[CellId(0); 6]; points];
    let mut sides = vec![0; points];
    for (p, pairs) in next.iter().enumerate() {
        let mut at = pairs.iter().map(|q| q.0).min().unwrap_or(0);
        for slot in rings[p].iter_mut().take(pairs.len()) {
            *slot = CellId(at);
            at = pairs.iter().find(|q| q.0 == at).map_or(at, |q| q.1);
        }
        sides[p] = pairs.len() as u8;
    }
    (rings, sides)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_go_both_ways_and_areas_fill_the_sphere() {
        let s = Sphere::new();
        assert_eq!(s.len(), 40_962);
        for c in s.cells() {
            for n in s.neighbours(c) {
                assert!(s.neighbours(*n).contains(&c), "{c} and {n}");
            }
        }
        let areas: Vec<f64> = s.cells().map(|c| s.area_km2(c)).collect();
        let whole = 4.0 * std::f64::consts::PI * RADIUS_KM * RADIUS_KM;
        assert!((areas.iter().sum::<f64>() / whole - 1.0).abs() < 1e-9);
        let (least, most) = areas
            .iter()
            .fold((f64::MAX, 0.0_f64), |(a, b), x| (a.min(*x), b.max(*x)));
        assert!(most / least < 1.4, "{least} to {most} km2");
    }

    #[test]
    fn the_cell_at_a_point_is_the_nearest_and_the_shares_give_the_point_back() {
        let s = Sphere::new();
        let mut dice = crate::dice::Dice::new(3, "sphere-test", 0);
        for _ in 0..300 {
            let d = unit([dice.bell(), dice.bell(), dice.bell()]);
            let c = s.cell_at(d);
            let near = |c: &CellId| dot(s.centre(*c), d);
            let best = s.cells().max_by(|a, b| near(a).total_cmp(&near(b)));
            assert_eq!(Some(c), best);
            let around = s.around(d);
            assert_eq!(around[0].0, c);
            let back = around
                .iter()
                .fold([0.0; 3], |p, (n, w)| add(p, scale(s.centre(*n), *w)));
            assert!(distance_km(unit(back), d) < 0.01);
            assert!((around.iter().map(|a| a.1).sum::<f64>() - 1.0).abs() < 1e-9);
        }
        for c in s.cells().step_by(97) {
            assert_eq!(s.cell_at(s.centre(c)), c);
        }
        for pole in [[0.0, 0.0, 1.0], [0.0, 0.0, -1.0]] {
            assert!(distance_km(s.centre(s.cell_at(pole)), pole) < 13.0);
        }
    }
}
