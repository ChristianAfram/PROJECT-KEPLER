//! The ground around one village: heights on a small grid, the rivers through it
//! and the shore. It is cut out of the planet's one surface, so that two grounds
//! that overlap agree, and each joins the land around it without a jump.

use super::sites::Site;
use super::sphere::{Dir, RADIUS_KM, add, compass, dot, scale, unit};
use super::surface::Wet;
use super::water::{Flow, width_m};
use super::{CellId, Planet};

/// Metres from edge to edge.
pub const SIZE_M: f64 = 4_000.0;
/// Heights along each edge, one every 50 m.
pub const GRID: usize = 81;

/// A river or brook through the ground.
#[derive(Clone, Debug, PartialEq)]
pub struct Course {
    /// The cell it comes from.
    pub from: CellId,
    pub flow: Flow,
    pub m3_s: f64,
    pub width_m: f64,
    /// Downstream; metres from the south-west corner, and the water's height.
    /// Begins and ends at or beyond the edge unless it rises or ends here.
    pub way: Vec<[f64; 3]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ground {
    pub place: Dir,
    /// Metres above the sea, `GRID * GRID`, row by row from the south, each from
    /// the west. Under water it is the bed.
    pub heights: Vec<f32>,
    /// Same layout.
    pub wet: Vec<Wet>,
    /// Same layout: the water's surface, or the ground where it is dry.
    pub surface: Vec<f32>,
    pub courses: Vec<Course>,
    /// Whether the sea or a lake reaches into it.
    pub shore: bool,
}

impl Ground {
    /// Height at a point, metres from the south-west corner.
    pub fn height(&self, x: f64, y: f64) -> f64 {
        let step = SIZE_M / (GRID - 1) as f64;
        let cell = |v: f64| {
            let v = (v / step).clamp(0.0, (GRID - 1) as f64);
            let low = (v as usize).min(GRID - 2);
            (low, v - low as f64)
        };
        let ((i, s), (j, t)) = (cell(x), cell(y));
        let at = |i: usize, j: usize| f64::from(self.heights[j * GRID + i]);
        let south = at(i, j) * (1.0 - s) + at(i + 1, j) * s;
        let north = at(i, j + 1) * (1.0 - s) + at(i + 1, j + 1) * s;
        south * (1.0 - t) + north * t
    }

    /// Rise per metre east and north.
    pub fn slope(&self, x: f64, y: f64) -> [f64; 2] {
        let d = SIZE_M / (GRID - 1) as f64;
        [
            (self.height(x + d, y) - self.height(x - d, y)) / (2.0 * d),
            (self.height(x, y + d) - self.height(x, y - d)) / (2.0 * d),
        ]
    }
}

impl Planet {
    pub fn ground(&self, site: &Site) -> Ground {
        self.ground_at(site.place)
    }

    /// The ground around any point, which lies in its middle.
    pub fn ground_at(&self, place: Dir) -> Ground {
        let (east, north) = compass(place);
        let metre = 1.0 / (RADIUS_KM * 1_000.0);
        let mut cells = vec![self.sphere.cell_at(place)];
        let mut heights = Vec::with_capacity(GRID * GRID);
        let mut wet = Vec::with_capacity(GRID * GRID);
        let mut surface = Vec::with_capacity(GRID * GRID);
        let at = |k: usize| (k as f64 / (GRID - 1) as f64 - 0.5) * SIZE_M * metre;
        let point =
            |i: usize, j: usize| unit(add(place, add(scale(east, at(i)), scale(north, at(j)))));
        for (i, j) in [(0, 0), (GRID - 1, 0), (0, GRID - 1), (GRID - 1, GRID - 1)] {
            cells.push(self.sphere.cell_at(point(i, j)));
        }
        cells.sort_unstable();
        cells.dedup();
        let near: Vec<_> = cells.iter().map(|c| (*c, self.reaches_near(*c))).collect();
        for j in 0..GRID {
            for i in 0..GRID {
                let p = point(i, j);
                let cell = self.sphere.cell_at(p);
                let known = near.iter().find(|n| n.0 == cell);
                let spot = match known {
                    Some((_, reaches)) => self.spot_among(p, &reaches.iter().collect::<Vec<_>>()),
                    None => self.spot(p),
                };
                heights.push(spot.height as f32);
                wet.push(spot.wet);
                surface.push(spot.surface as f32);
            }
        }

        let mut courses: Vec<Course> = Vec::new();
        for reach in near.iter().flat_map(|n| &n.1) {
            if courses.iter().any(|c| c.from == reach.from) {
                continue;
            }
            let flat: Vec<[f64; 3]> = reach
                .way
                .iter()
                .map(|(p, level)| {
                    let up = dot(*p, place) * metre;
                    let [x, y] = [dot(*p, east) / up, dot(*p, north) / up];
                    [x + SIZE_M / 2.0, y + SIZE_M / 2.0, *level]
                })
                .collect();
            let inside = |p: &[f64; 3]| p[..2].iter().all(|v| (0.0..=SIZE_M).contains(v));
            let crosses = |k: usize| {
                let (a, b) = (flat[k], flat[k + 1]);
                (0..=8).any(|t| {
                    let t = f64::from(t) / 8.0;
                    inside(&[a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, 0.0])
                })
            };
            let pieces = 0..flat.len() - 1;
            let (Some(first), Some(last)) = (
                pieces.clone().find(|k| crosses(*k)),
                pieces.rev().find(|k| crosses(*k)),
            ) else {
                continue;
            };
            courses.push(Course {
                from: reach.from,
                flow: Flow::of(reach.m3_s),
                m3_s: reach.m3_s,
                width_m: width_m(reach.m3_s),
                way: flat[first..=last + 1].to_vec(),
            });
        }
        let shore = wet.iter().any(|w| matches!(w, Wet::Sea | Wet::Lake));
        Ground {
            place,
            heights,
            wet,
            surface,
            courses,
            shore,
        }
    }
}
