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
    pub sheets: Vec<Arc<Paving>>,
    pub parts: Vec<Arc<Drawn>>,
}

/// What a quarter was drawn from.
type Known = (Grown, u16, usize);

/// A settlement laid out, with its picture.
#[derive(Default)]
pub struct Settlement {
    city: Option<City>,
    quarters: Vec<(Known, Arc<Drawn>)>,
    between: Option<Arc<Drawn>>,
}

impl Settlement {
    pub fn site(&self) -> Option<&Arc<Site>> {
        self.city.as_ref().map(|city| &city.site)
    }

    /// Brings all in line with the counts. `shown` houses of the founders' village
    /// are drawn by somebody else. Returns how many quarters were drawn anew.
    pub fn follow(&mut self, valley: &Valley, growth: &Growth, shown: usize) -> usize {
        let city = match &mut self.city {
            Some(city) => {
                if city.grow(growth) == growth.quarters.len() {
                    self.quarters.clear();
                }
                city
            }
            None => self.city.insert(City::new(&Site::of(valley), growth)),
        };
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
        let parts = self.quarters.iter().map(|(_, drawn)| drawn);
        for drawn in parts.chain(&self.between) {
            let near = (0.0, 0.0);
            out.add(
                &drawn.near,
                &[
                    (Detail::Fine, near, FINE_M),
                    (Detail::Plain, FINE_M, SINGLE_M),
                ],
            );
            out.add(&drawn.far, &[(Detail::Plain, SINGLE_M, EVER)]);
            out.add(
                &drawn.trees,
                &[
                    (Detail::Tree, near, FINE_M),
                    (Detail::Bush, FINE_M, TREES_M),
                ],
            );
            let sheets = drawn.sheets.values().filter(|sheet| !sheet.is_empty());
            out.sheets.extend(sheets.cloned().map(Arc::new));
            out.parts.push(drawn.clone());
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
    fn add(&mut self, pieces: &[Piece], shows: &[(Detail, (f32, f32), (f32, f32))]) {
        let mut tiles: BTreeMap<(i32, i32), Vec<&Piece>> = BTreeMap::new();
        for piece in pieces {
            tiles.entry(tile(piece.at)).or_default().push(piece);
        }
        for ((x, z), of) in tiles {
            let ground = of.iter().map(|p| p.at.y).sum::<f32>() / of.len() as f32;
            let at = Vec3::new((x as f32 + 0.5) * TILE_M, ground, (z as f32 + 0.5) * TILE_M);
            let mut left = &of[..];
            while !left.is_empty() {
                let smallest = SIZES[SIZES.len() - 1];
                let size = SIZES.into_iter().find(|s| *s <= left.len());
                let size = size.unwrap_or(smallest);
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
        self.rows.len() * 4 + self.sheets.iter().map(|s| s.bytes()).sum::<usize>()
    }

    /// Houses drawn singly and triangles of everything for an eye here, whichever
    /// way it looks.
    pub fn seen_from(&self, eye: Vec3) -> (usize, usize) {
        let each: BTreeMap<u8, usize> = Detail::ALL
            .into_iter()
            .map(|d| (d as u8, d.triangles()))
            .collect();
        let (mut singles, mut triangles) = (0, 0);
        for batch in &self.batches {
            let away = eye.distance(batch.at);
            if away < batch.from.0 || away > batch.to.1 {
                continue;
            }
            triangles += batch.size * each[&(batch.detail as u8)];
            let is_single =
                batch.to != EVER && matches!(batch.detail, Detail::Fine | Detail::Plain);
            if is_single {
                singles += batch.size;
            }
        }
        let flat: usize = self.sheets.iter().map(|s| s.triangles()).sum();
        (singles, triangles + flat)
    }
}
