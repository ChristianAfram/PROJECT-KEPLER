//! All that is drawn of a settlement, ready to be handed over: rows for the
//! graphics card, which of them one draw call shows, and from how far.
//!
//! It is worked out beside the frame, and what has not changed is kept: a quarter
//! is laid out once and drawn anew only when its own counts change.

use std::collections::BTreeMap;
use std::sync::Arc;

use bevy::prelude::*;
use kepler_sim::growth::{Grown, Growth, NEVER};
use kepler_sim::valley::Valley;

use super::draw::{self, Drawn, TILE_M};
use super::paving::Paving;
use super::pieces::{Detail, NOTHING, Piece, ROW, SIZES};
use super::plan::{City, Site};

/// Distances at which one way of drawing passes into the next, metres.
pub const FINE_M: (f32, f32) = (400.0, 450.0);
pub const TREES_M: (f32, f32) = (1_950.0, 2_250.0);
pub const SINGLE_M: (f32, f32) = (2_000.0, 2_200.0);
pub const ROWS_M: (f32, f32) = (4_600.0, 5_000.0);
/// Sheds and fences are left out beyond this.
pub const YARDS_M: (f32, f32) = (620.0, 680.0);
/// Paths are left out beyond this.
pub const PATHS_M: f32 = 1_300.0;
/// Seen from anywhere.
pub const EVER: (f32, f32) = (1e6, 1e6);
/// Years after which walls have weathered enough to be drawn anew.
const WEATHER_YEARS: u16 = 20;

/// Rows that are drawn at once.
#[derive(Clone, Copy, Debug)]
pub struct Batch {
    pub detail: Detail,
    /// One of [`SIZES`].
    pub size: usize,
    /// The first row, in pieces.
    pub first: u32,
    /// The middle of its square. All that share it appear and go together.
    pub at: Vec3,
    /// Bounds, from there.
    pub low: Vec3,
    pub high: Vec3,
    pub from: (f32, f32),
    pub to: (f32, f32),
}

#[derive(Default)]
pub struct Picture {
    pub rows: Vec<u32>,
    pub batches: Vec<Batch>,
    /// Surfaces, how far off they are still drawn, and the first of their looks.
    pub sheets: Vec<(Arc<Paving>, f32, u32)>,
    /// What the surfaces look like, four numbers each.
    pub looks: Vec<[f32; 4]>,
    pub parts: Vec<Arc<Drawn>>,
}

/// What a quarter was drawn from.
type Known = (Grown, u16, usize);

/// A settlement laid out, with its picture.
#[derive(Default)]
pub struct Settlement {
    city: Option<City>,
    /// The ways out that are laid: where to, since when, and in which direction.
    arms: Vec<(u32, u16, u16)>,
    quarters: Vec<(Known, Arc<Drawn>)>,
    between: Option<Arc<Drawn>>,
    is_village: bool,
}

impl Settlement {
    pub fn site(&self) -> Option<&Arc<Site>> {
        self.city.as_ref().map(|city| &city.site)
    }

    /// Nothing is drawn but the ways out of a village that somebody else draws.
    pub fn is_village(&self) -> bool {
        self.is_village
    }

    /// Brings all in line with the counts. `shown` houses of the founders' village
    /// are drawn by somebody else. Returns how many quarters were drawn anew.
    pub fn follow(&mut self, valley: &Valley, growth: &Growth, shown: usize) -> usize {
        let arms = growth.arms.iter().map(|a| (a.to, a.since, a.bearing));
        let arms: Vec<_> = arms.collect();
        if !arms.starts_with(&self.arms) {
            // Of a real settlement a way that nobody remembers is in no book.
            (self.city, self.quarters) = (None, Vec::new());
        }
        self.arms = arms;
        let city = match &mut self.city {
            Some(city) => {
                if city.grow(growth) == growth.quarters.len() {
                    self.quarters.clear();
                }
                city
            }
            None => self.city.insert(City::new(&Site::of(valley), growth)),
        };
        self.is_village = draw::is_village(growth, shown);
        if self.is_village {
            self.quarters.clear();
            self.between = Some(Arc::new(draw::ways_out(city, growth)));
            return 0;
        }
        let mut anew = 0;
        self.quarters.truncate(growth.quarters.len());
        for (q, grown) in growth.quarters.iter().enumerate() {
            let on_fire = grown.burnt != NEVER && growth.year < grown.burnt.saturating_add(41);
            let year = growth.year / if on_fire { 1 } else { WEATHER_YEARS };
            let known = (*grown, year, if q == 0 { shown } else { 0 });
            if self.quarters.get(q).is_some_and(|(old, _)| *old == known) {
                continue;
            }
            let drawn = Arc::new(draw::quarter(city, growth, q, known.2));
            match self.quarters.get_mut(q) {
                Some(place) => *place = (known, drawn),
                None => self.quarters.push((known, drawn)),
            }
            anew += 1;
        }
        let quarters: Vec<&Drawn> = self.quarters.iter().map(|(_, d)| &**d).collect();
        self.between = Some(Arc::new(draw::between(city, growth, &quarters)));
        anew
    }

    pub fn picture(&self) -> Picture {
        let mut out = Picture::default();
        let quarters = self.quarters.iter().map(|(_, drawn)| drawn);
        out.parts = quarters.chain(&self.between).cloned().collect();
        let near = (0.0, 0.0);
        let single = [
            (Detail::Fine, near, FINE_M),
            (Detail::Plain, FINE_M, SINGLE_M),
        ];
        out.add(|part| &part.near, &single);
        out.add(|part| &part.far, &[(Detail::Plain, SINGLE_M, ROWS_M)]);
        out.add(|part| &part.wide, &[(Detail::Plain, ROWS_M, EVER)]);
        out.add(|part| &part.yards, &[(Detail::Plain, near, YARDS_M)]);
        let trees = [
            (Detail::Tree, near, FINE_M),
            (Detail::Bush, FINE_M, TREES_M),
        ];
        out.add(|part| &part.trees, &trees);
        for part in &out.parts {
            let sheets = part.sheets.values().map(|sheet| (sheet, EVER.0));
            let paths = part.paths.values().map(|sheet| (sheet, PATHS_M));
            for (sheet, until) in sheets.chain(paths) {
                if !sheet.is_empty() {
                    let first = out.looks.len() as u32;
                    out.looks.extend(sheet.looks());
                    out.sheets.push((Arc::new(sheet.clone()), until, first));
                }
            }
        }
        out
    }
}

/// The square a point lies in.
pub fn tile(at: Vec3) -> (i32, i32) {
    let part = |v: f32| (v / TILE_M).floor() as i32;
    (part(at.x), part(at.z))
}

impl Picture {
    /// Whole tiles of one kind of pieces, whichever quarter they belong to.
    fn add(
        &mut self,
        of: impl Fn(&Drawn) -> &Vec<Piece>,
        shows: &[(Detail, (f32, f32), (f32, f32))],
    ) {
        let parts = self.parts.clone();
        let mut tiles: BTreeMap<(i32, i32), Vec<&Piece>> = BTreeMap::new();
        for piece in parts.iter().flat_map(|part| of(part)) {
            tiles.entry(tile(piece.at)).or_default().push(piece);
        }
        for ((x, z), of) in tiles {
            let ground = of.iter().map(|p| p.at.y).sum::<f32>() / of.len() as f32;
            let at = Vec3::new((x as f32 + 0.5) * TILE_M, ground, (z as f32 + 0.5) * TILE_M);
            let mut left = &of[..];
            while !left.is_empty() {
                // Rather a few rows of nothing than one more thing to draw.
                let enough = SIZES.into_iter().rfind(|s| *s >= left.len());
                let size = enough.unwrap_or(SIZES[0]);
                let size = match SIZES.into_iter().find(|s| *s <= left.len()) {
                    Some(less) if 4 * left.len() < 3 * size => less,
                    _ => size,
                };
                let (now, rest) = left.split_at(size.min(left.len()));
                left = rest;
                let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
                for piece in now {
                    let reach = piece.reach();
                    let foot = Vec3::new(reach, 3.0, reach);
                    low = low.min(piece.at - foot);
                    high = high.max((piece.at + foot).with_y(piece.top()));
                }
                let first = (self.rows.len() / ROW) as u32;
                for piece in now {
                    self.rows.extend(piece.row());
                }
                for _ in now.len()..size {
                    self.rows.extend(NOTHING);
                }
                self.batches
                    .extend(shows.iter().map(|&(detail, from, to)| Batch {
                        detail,
                        size,
                        first,
                        at,
                        low: low - at,
                        high: high - at,
                        from,
                        to,
                    }));
            }
        }
    }

    /// Bytes it takes on the graphics card, without the scans it shares.
    pub fn bytes(&self) -> usize {
        self.rows.len() * 4 + self.sheets.iter().map(|s| s.0.bytes()).sum::<usize>()
    }

    /// Houses drawn singly and triangles of everything for an eye here that looks
    /// this way, with the corners of its picture so many radians off the middle.
    pub fn seen_from(&self, eye: Vec3, ahead: Vec3, corner: f32) -> (usize, usize) {
        let sees = |low: Vec3, high: Vec3| {
            let to = (low + high) * 0.5 - eye;
            let away = to.length();
            let reach = (high - low).length() * 0.5;
            let wide = (reach / away.max(reach)).clamp(0.0, 1.0).asin();
            to.angle_between(ahead) <= corner + wide
        };
        let each: BTreeMap<u8, usize> = Detail::ALL
            .into_iter()
            .map(|d| (d as u8, d.triangles()))
            .collect();
        let (mut singles, mut triangles) = (0, 0);
        for batch in &self.batches {
            let away = eye.distance(batch.at);
            let is_shown = away >= batch.from.0 && away <= batch.to.1;
            if !is_shown || !sees(batch.at + batch.low, batch.at + batch.high) {
                continue;
            }
            triangles += batch.size * each[&(batch.detail as u8)];
            let is_house =
                batch.to != YARDS_M && matches!(batch.detail, Detail::Fine | Detail::Plain);
            if is_house && batch.to.0 <= SINGLE_M.0 {
                singles += batch.size;
            }
        }
        for (sheet, until, _) in &self.sheets {
            let [low, high] = sheet.bounds();
            if eye.distance((low + high) * 0.5) <= *until && sees(low, high) {
                triangles += sheet.triangles();
            }
        }
        (singles, triangles)
    }
}
