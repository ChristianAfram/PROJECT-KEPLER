//! What feet, wheels and ploughs did to the ground near the village, as one map
//! that the ground's shader, the grass and anything else that grows can read.
//!
//! Each channel says how far inside something a point is: 0.5 is its edge, 1.0 is
//! [`REACH_M`] inside, 0.0 that far outside. So an edge stays sharp however
//! coarse the map is, and noise can fray it. Which exact line a lane takes is
//! decoration; that there is one follows the houses that were built.

use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use kepler_sim::World;
use kepler_sim::valley::Valley;

use crate::made::Made;
use crate::road::track as road;
use crate::settlement::contact;
use crate::settlement::projects::{self, Marks};
use crate::settlement::shrines::{self, Sanctuaries};
use crate::settlement::{self, plan, ways};

/// The map is a square this wide around the village square, one texel a metre.
pub const SPAN_M: f32 = 2_048.0;
pub const REACH_M: f32 = 3.0;
const SIDE: usize = SPAN_M as usize;

/// Channels of the map.
pub const LANE: usize = 0;
pub const COBBLES: usize = 1;
pub const FIELD: usize = 2;
/// The trodden yard under and round each building.
pub const YARD: usize = 3;

/// Streets with half their breadth, and yards with how far they reach.
pub type City = (Vec<(Vec<Vec2>, f32)>, Vec<(Vec2, f32)>);

#[derive(Resource, Clone)]
pub struct Worn {
    pub image: Handle<Image>,
    /// What stands on the ground, see [`contact`].
    pub contact: Handle<Image>,
    stands: Vec<u8>,
    texels: Vec<[u8; 4]>,
    /// South-west corner, valley metres.
    corner: Vec2,
    built: Option<usize>,
    /// What the works have done to the ground.
    works: Marks,
    /// Streets with half their breadth, and yards, of what grew round the village.
    city: City,
    /// Counts what the works, the shrines and the city have changed, for what grows.
    pub revision: u32,
}

/// The points of a track, wandering gently but not at its ends, so that tracks meet.
pub fn wander(track: &plan::Track, nth: usize) -> Vec<Vec2> {
    const STEP_M: f32 = 6.0;
    let (from, to) = (Vec2::from(track.from), Vec2::from(track.to));
    let length = from.distance(to);
    let side = (to - from).perp().normalize_or_zero();
    let steps = (length / STEP_M).ceil().max(1.0) as usize;
    let sway = (length * 0.05).min(2.5) * if nth.is_multiple_of(2) { 1.0 } else { -1.0 };
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            from.lerp(to, t) + side * sway * (t * std::f32::consts::PI).sin()
        })
        .collect()
}

/// The map as a land is found or a town has changed it, and its picture for the graphics card.
pub(crate) struct Drawn {
    pub(crate) worn: Worn,
    picture: Image,
    footings: Image,
}

impl Drawn {
    pub fn of(valley: &Valley, world: &World) -> Self {
        let built = settlement::built(world, valley);
        let mut marks = projects::marks(valley, &world.works, built);
        shrines::mark(&mut marks, valley, &Sanctuaries::of(world), built);
        let mut worn = Worn::blank(valley);
        worn.works = marks;
        worn.draw(valley, built);
        let (picture, footings) = (worn.picture(), worn.footings());
        Self {
            worn,
            picture,
            footings,
        }
    }
}

impl Worn {
    #[cfg(test)]
    pub(crate) fn new(valley: &Valley, images: &mut Assets<Image>) -> Self {
        let mut worn = Self::blank(valley);
        worn.draw(valley, 0);
        worn.image = images.add(worn.picture());
        worn.contact = images.add(worn.footings());
        worn
    }

    fn blank(valley: &Valley) -> Self {
        Self {
            image: Handle::default(),
            contact: Handle::default(),
            stands: Vec::new(),
            texels: Vec::new(),
            corner: Vec2::from(valley.square) - SPAN_M * 0.5,
            built: None,
            works: Marks::default(),
            city: Default::default(),
            revision: 0,
        }
    }

    /// The four channels at a valley position; all 0 beyond the map.
    pub fn at(&self, p: [f32; 2]) -> [f32; 4] {
        let q = Vec2::from(p) - self.corner - 0.5;
        let (i, j) = (q.x.floor(), q.y.floor());
        let texel = |x: f32, y: f32| {
            let inside = x >= 0.0 && y >= 0.0 && x < SPAN_M && y < SPAN_M;
            let t = if inside {
                self.texels[y as usize * SIDE + x as usize]
            } else {
                [0; 4]
            };
            Vec4::from(t.map(|c| f32::from(c) / 255.0))
        };
        let low = texel(i, j).lerp(texel(i + 1.0, j), q.x - i);
        let high = texel(i, j + 1.0).lerp(texel(i + 1.0, j + 1.0), q.x - i);
        low.lerp(high, q.y - j).to_array()
    }

    /// Mark `channel` in a box from `min` to `max`, by metres inside at a point.
    fn mark(&mut self, channel: usize, min: Vec2, max: Vec2, inside: impl Fn(Vec2) -> f32) {
        let low = (min - self.corner - REACH_M - 1.0)
            .max(Vec2::ZERO)
            .as_uvec2();
        let high = (max - self.corner + REACH_M + 1.0)
            .min(Vec2::splat(SPAN_M))
            .max(Vec2::ZERO)
            .as_uvec2();
        for j in low.y..high.y {
            for i in low.x..high.x {
                let p = self.corner + Vec2::new(i as f32, j as f32) + 0.5;
                let share = (0.5 + 0.5 * inside(p) / REACH_M).clamp(0.0, 1.0);
                let texel = &mut self.texels[j as usize * SIDE + i as usize][channel];
                *texel = (*texel).max((share * 255.0) as u8);
            }
        }
    }

    fn draw(&mut self, valley: &Valley, built: usize) {
        self.built = Some(built);
        self.texels = vec![[0; 4]; SIDE * SIDE];
        for (nth, track) in plan::tracks(valley, built).iter().enumerate() {
            for pair in wander(track, nth).windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let half = track.width * 0.5;
                self.mark(LANE, a.min(b) - half, a.max(b) + half, |p| {
                    half - plan::off_segment(p.into(), a.into(), b.into())
                });
            }
        }
        // The tracks to the other lands, worn like a broad lane. Where the map
        // ends a strip on the ground takes over, see `road`.
        for track in road::tracks(valley).iter() {
            let half = road::WIDTH_M * 0.5;
            for pair in track.points.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                self.mark(LANE, a.min(b) - half, a.max(b) + half, |p| {
                    half - plan::off_segment(p.into(), a.into(), b.into())
                });
            }
        }
        let works = std::mem::take(&mut self.works);
        let paths = works.paths.iter().map(|p| (p, 1.0, LANE));
        let ditches = works.ditches.iter().map(|p| (p, 0.9, YARD));
        for (line, half, channel) in paths.chain(ditches) {
            for pair in line.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                self.mark(channel, a.min(b) - half, a.max(b) + half, |p| {
                    half - plan::off_segment(p.into(), a.into(), b.into())
                });
            }
        }
        let disc = |worn: &mut Self, channel, at: Vec2, r: f32| {
            worn.mark(channel, at - r, at + r, |p| r - p.distance(at));
        };
        let ways = ways(valley.homeland);
        // Only the valley paves its square; elsewhere feet just wear it bare.
        let square = if ways.paved { COBBLES } else { YARD };
        disc(self, square, valley.square.into(), plan::SQUARE_R);
        let shops = valley.workshops.iter().map(|at| (at, 7.5));
        let homes = valley.homes.iter().take(built).map(|at| (at, ways.yard_m));
        for (at, r) in shops.chain(homes) {
            disc(self, YARD, Vec2::from(*at), r);
        }
        for &(at, r) in &works.yards {
            disc(self, YARD, at.into(), r);
        }
        for field in valley.fields.iter().chain(&works.fields) {
            let (centre, half) = (Vec2::from(field.centre), Vec2::from(field.size) * 0.5);
            let back = Vec2::from_angle(-field.angle);
            let round = half.length();
            self.mark(FIELD, centre - round, centre + round, |p| {
                let d = back.rotate(p - centre).abs() - half;
                -(d.max(Vec2::ZERO).length() + d.max_element().min(0.0))
            });
        }
        self.works = works;
        let city = std::mem::take(&mut self.city);
        for (line, half) in &city.0 {
            for pair in line.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                self.mark(LANE, a.min(b) - half, a.max(b) + half, |p| {
                    half - plan::off_segment(p.into(), a.into(), b.into())
                });
            }
        }
        for &(at, r) in &city.1 {
            self.mark(YARD, at - r, at + r, |p| r - p.distance(at));
        }
        self.city = city;
        self.stands = contact::draw(valley, built);
    }

    fn footings(&self) -> Image {
        let side = contact::SIDE as u32;
        Image::new(
            Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            self.stands.clone(),
            TextureFormat::R8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        )
    }

    fn picture(&self) -> Image {
        Image::new(
            Extent3d {
                width: SIDE as u32,
                height: SIDE as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            self.texels.as_flattened().to_vec(),
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        )
    }

    /// Take in what the works have done to the ground, for the next
    /// [`Self::follow`].
    pub fn set_works(&mut self, works: Marks) {
        if self.works != works {
            self.works = works;
            self.revision += 1;
            self.built = None;
        }
    }

    /// All it is drawn from and nothing drawn yet, to be drawn beside the frame:
    /// see [`Self::take`].
    pub fn sketch(&self) -> Self {
        Self {
            image: self.image.clone(),
            contact: self.contact.clone(),
            stands: Vec::new(),
            texels: Vec::new(),
            corner: self.corner,
            built: None,
            works: self.works.clone(),
            city: self.city.clone(),
            revision: self.revision,
        }
    }

    /// Draws a sketch with this city, unless it is the one it has.
    pub(crate) fn finish(mut self, valley: &Valley, built: usize, city: City) -> Option<Drawn> {
        if self.city == city {
            return None;
        }
        self.city = city;
        self.draw(valley, built);
        let (picture, footings) = (self.picture(), self.footings());
        Some(Drawn {
            worn: self,
            picture,
            footings,
        })
    }

    /// Puts a finished map in the place of this one. What the works have done in
    /// the meantime is drawn by the next [`Self::follow`].
    pub(crate) fn take(&mut self, drawn: Drawn, images: &mut Assets<Image>) {
        let Drawn {
            worn: new,
            picture,
            footings,
        } = drawn;
        let built = new.built.filter(|_| new.works == self.works);
        let works = std::mem::take(&mut self.works);
        *self = Self {
            built,
            works,
            revision: self.revision + 1,
            ..new
        };
        // Same handle, so every material keeps showing it.
        let _ = images.insert(&self.image, picture);
        let _ = images.insert(&self.contact, footings);
    }

    /// Redraw the map if the number of plots ever built on, or what the works
    /// have done to the ground, has changed.
    pub fn follow(&mut self, valley: &Valley, built: usize, images: &mut Assets<Image>) {
        if self.built != Some(built) {
            self.draw(valley, built);
            // Same handle, so every material keeps showing it.
            let _ = images.insert(&self.image, self.picture());
            let _ = images.insert(&self.contact, self.footings());
        }
    }
}

pub(crate) fn load(
    mut commands: Commands,
    timeline: Res<crate::bridge::Timeline>,
    mut images: ResMut<Assets<Image>>,
    made: Option<ResMut<Made>>,
) {
    let made = made.and_then(|mut m| m.worn.take());
    // The works are there before anything grows.
    let Drawn {
        mut worn,
        picture,
        footings,
    } = made.unwrap_or_else(|| Drawn::of(timeline.valley(), timeline.world()));
    worn.image = images.add(picture);
    worn.contact = images.add(footings);
    commands.insert_resource(worn);
}

#[cfg(test)]
mod tests {
    use super::*;
    use kepler_sim::Homeland;

    #[test]
    fn the_map_knows_the_square_the_lanes_the_yards_and_the_fields() {
        for land in Homeland::ALL {
            let valley = Valley::generate_in(land, 7);
            let mut images = Assets::default();
            let mut worn = Worn::new(&valley, &mut images);
            worn.follow(&valley, 10, &mut images);
            let paved = land == Homeland::Valley;
            let square = worn.at(valley.square);
            assert_eq!(square[COBBLES] > 0.9, paved, "{land}");
            assert!(paved || square[YARD] > 0.9, "{land}");
            assert!(worn.at(valley.homes[3])[YARD] > 0.9, "{land}");
            assert!(
                worn.at(valley.homes[40])[YARD] < 0.5,
                "{land}: not built yet"
            );
            assert!(
                worn.at(plan::doorstep(&valley, 3))[LANE] > 0.5,
                "{land}: no lane"
            );
            for track in road::tracks(&valley).iter() {
                let on = track.at(700.0).0;
                assert!(
                    worn.at(on.into())[LANE] > 0.5,
                    "{land}: no track to {}",
                    track.to
                );
            }
            let beside = plan::polar(valley.square, 2_000.0, 1.0);
            assert_eq!(worn.at(beside), [0.0; 4], "{land}");
            let inside = valley
                .fields
                .iter()
                .filter(|f| plan::distance(f.centre, valley.square) < SPAN_M * 0.5);
            for field in inside {
                assert!(worn.at(field.centre)[FIELD] > 0.9, "{land}");
            }
        }
    }

    #[test]
    fn works_wear_their_yards_paths_and_fields_into_the_map() {
        for land in Homeland::ALL {
            let valley = Valley::generate_in(land, 7);
            let mut images = Assets::default();
            let mut worn = Worn::new(&valley, &mut images);
            worn.follow(&valley, 10, &mut images);
            let site = valley.site(kepler_sim::works::WorkKind::Storehouse, 0);
            let door = plan::towards(site, valley.square, 40.0);
            let before = worn.at(site);
            worn.set_works(Marks {
                yards: vec![(site, 9.0)],
                paths: vec![vec![valley.square.into(), door.into()]],
                ..Marks::default()
            });
            worn.follow(&valley, 10, &mut images);
            assert!(before[YARD] < 0.5 && worn.at(site)[YARD] > 0.9, "{land}");
            assert!(worn.at(door)[LANE] > 0.5, "{land}: no path");
            worn.set_works(Marks::default());
            worn.follow(&valley, 10, &mut images);
            assert_eq!(worn.at(site), before, "{land}");
        }
    }
}
