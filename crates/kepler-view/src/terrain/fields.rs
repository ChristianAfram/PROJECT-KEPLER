//! Fields: slightly raised patches with furrows. Each strip between two furrows
//! is bare, sown, under crop or cut, as the sim's totals say; stubble stays
//! until winter. Which field comes first is decoration: the nearest to the square.

use bevy::prelude::*;
use kepler_sim::valley::{Field, Valley};
use kepler_sim::world::{FieldStage, World};

use super::ground::{Snow, whiten};
use super::{Builder, apart, hash, matte, smooth, srgb};
use crate::bridge::{Phase, Timeline};
use crate::space;

/// Width of one furrow and ridge, metres.
const STRIP_M: f32 = 8.0;
/// Longest stretch of a strip that may ignore the ground, metres.
const SEGMENT_M: f32 = 16.0;
/// Height of the furrows above the ground, metres.
const BED_M: f32 = 0.45;
/// Height of a full crop, metres.
const CROP_M: f32 = 0.9;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Strip {
    Bare,
    Sown,
    /// Growth in steps of a fortieth.
    Crop(u8),
    Ripe(u8),
    Stubble,
}

/// What all the fields together show, as shares of 0..=1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Season {
    stage: FieldStage,
    sown: f32,
    cut: f32,
    growth: u8,
    /// Harvested this autumn: the stubble still stands.
    stubble: bool,
}

impl Season {
    fn of(world: &World, month: u8) -> Self {
        let farm = &world.agriculture;
        let arable = f64::from(world.land.arable_ha).max(1.0);
        let grain = farm.harvested_grams + farm.standing_grams;
        Self {
            stage: farm.stage,
            sown: (farm.sown_ha / arable).clamp(0.0, 1.0) as f32,
            cut: if grain > 0 {
                farm.harvested_grams as f32 / grain as f32
            } else {
                0.0
            },
            growth: (farm.growth.clamp(0.0, 1.0) * 40.0).round() as u8,
            stubble: farm.harvested_grams > 0 && (8..=11).contains(&month),
        }
    }

    /// What strip `strip` of `strips` in field `field` of `count` shows. Fields
    /// are filled one after another, each strip by strip.
    fn strip(&self, field: usize, count: usize, strip: usize, strips: usize) -> Strip {
        let place = (field as f32 + (strip as f32 + 0.5) / strips as f32) / count as f32;
        if place >= self.sown {
            return Strip::Bare;
        }
        match self.stage {
            FieldStage::Fallow if self.stubble => Strip::Stubble,
            FieldStage::Fallow => Strip::Bare,
            FieldStage::Sowing => Strip::Sown,
            FieldStage::Growing => Strip::Crop(self.growth),
            FieldStage::Harvesting if place < self.sown * self.cut => Strip::Stubble,
            FieldStage::Harvesting => Strip::Ripe(self.growth),
        }
    }
}

/// The state of the soil and the sky that all the fields share.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Ground {
    /// Dryness in steps, 0..=8.
    dry: u8,
    snow: u8,
}

/// Colour of the furrow and of the ridge, and the ridge's height in metres.
fn dress(strip: Strip, dry: f32) -> (Vec3, Vec3, f32) {
    let soil = |wet: Vec3| wet.lerp(srgb(0.72, 0.59, 0.41), dry);
    let straw = srgb(0.72, 0.60, 0.34);
    match strip {
        Strip::Bare => (
            soil(srgb(0.43, 0.31, 0.19)),
            soil(srgb(0.57, 0.43, 0.27)),
            0.25,
        ),
        Strip::Sown => (
            soil(srgb(0.24, 0.16, 0.10)),
            soil(srgb(0.36, 0.25, 0.16)),
            0.3,
        ),
        Strip::Crop(growth) => {
            let g = f32::from(growth) / 40.0;
            let cover = smooth(0.0, 0.35, g);
            let leaf = srgb(0.40, 0.56, 0.24)
                .lerp(srgb(0.24, 0.43, 0.19), smooth(0.2, 0.8, g))
                .lerp(straw, 0.65 * dry);
            (
                soil(srgb(0.36, 0.25, 0.15)).lerp(leaf * 0.65, smooth(0.0, 0.5, g)),
                soil(srgb(0.45, 0.33, 0.20)).lerp(leaf, cover),
                0.3 + CROP_M * g,
            )
        }
        Strip::Ripe(growth) => {
            let gold = srgb(0.93, 0.70, 0.22).lerp(srgb(0.73, 0.58, 0.36), dry);
            let g = f32::from(growth) / 40.0;
            (gold * 0.6, gold, 0.4 + CROP_M * g)
        }
        Strip::Stubble => (
            soil(srgb(0.46, 0.32, 0.17)),
            srgb(0.72, 0.55, 0.25).lerp(srgb(0.63, 0.50, 0.31), dry),
            0.18,
        ),
    }
}

fn mesh(
    valley: &Valley,
    field: &Field,
    index: usize,
    count: usize,
    season: Season,
    ground: Ground,
) -> Mesh {
    let strips = (field.size[0] / STRIP_M).round().max(1.0) as usize;
    let segments = (field.size[1] / SEGMENT_M).ceil().max(1.0) as usize;
    let turn = Vec2::from_angle(field.angle);
    let half = Vec2::from(field.size) * 0.5;
    let at = |x: f32, y: f32, up: f32| {
        let p = Vec2::from(field.centre) + turn.rotate(Vec2::new(x, y));
        space::ground(valley, p.to_array()) + Vec3::Y * up
    };
    // A little difference from field to field.
    let tone = 0.9 + 0.2 * hash(index as i32, 0, 51);
    let mut mesh = Builder::default();
    for strip in 0..strips {
        let width = field.size[0] / strips as f32;
        let x0 = -half.x + strip as f32 * width;
        let state = season.strip(index, count, strip, strips);
        let (furrow, ridge, rise) = dress(state, f32::from(ground.dry) / 8.0);
        // Snow settles in the furrows first.
        let furrow = whiten(furrow, ground.snow, 1.1);
        let ridge = whiten(ridge, ground.snow, 0.7);
        let top = BED_M + rise;
        for k in 0..segments {
            let [y0, y1] = [k, k + 1].map(|k| -half.y + field.size[1] * k as f32 / segments as f32);
            // Up from the furrow to the crest, along it, and down again.
            let profile = [(0.0, BED_M), (0.22, top), (0.78, top), (1.0, BED_M)];
            for (pair, colour) in profile.windows(2).zip([furrow, ridge, furrow]) {
                let [(a, za), (b, zb)] = [pair[0], pair[1]];
                let (xa, xb) = (x0 + a * width, x0 + b * width);
                let corners = [
                    at(xa, y0, za),
                    at(xb, y0, zb),
                    at(xb, y1, zb),
                    at(xa, y1, za),
                ];
                mesh.face(corners, colour * tone);
            }
        }
        // Close the ends of the ridge.
        for (y, flip) in [(-half.y, false), (half.y, true)] {
            let mut end = [
                at(x0, y, -0.3),
                at(x0 + width, y, -0.3),
                at(x0 + 0.78 * width, y, top),
                at(x0 + 0.22 * width, y, top),
            ];
            if flip {
                end.swap(0, 1);
                end.swap(2, 3);
            }
            mesh.face(end, furrow * tone);
        }
    }
    // Banks along the two long sides.
    let bank = whiten(srgb(0.38, 0.33, 0.18), ground.snow, 1.0);
    for k in 0..segments {
        let [y0, y1] = [k, k + 1].map(|k| -half.y + field.size[1] * k as f32 / segments as f32);
        let (w, e) = (-half.x, half.x);
        let west = [
            at(w - 1.0, y1, -0.3),
            at(w - 1.0, y0, -0.3),
            at(w, y0, BED_M),
            at(w, y1, BED_M),
        ];
        let east = [
            at(e + 1.0, y0, -0.3),
            at(e + 1.0, y1, -0.3),
            at(e, y1, BED_M),
            at(e, y0, BED_M),
        ];
        mesh.face(west, bank);
        mesh.face(east, bank);
    }
    mesh.build()
}

/// Fields rebuilt per frame when their look changes.
const PER_FRAME: usize = 2;

/// A field's place in the order of work, nearest the square first.
#[derive(Component)]
pub(super) struct Plot {
    field: Field,
    order: usize,
    /// What its mesh shows now.
    shown: Option<(Season, Ground)>,
}

pub(super) fn spawn(
    timeline: Res<Timeline>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let valley = timeline.valley();
    let mut fields = valley.fields.clone();
    fields
        .sort_by(|a, b| apart(a.centre, valley.square).total_cmp(&apart(b.centre, valley.square)));
    let material = materials.add(matte());
    for (order, field) in fields.into_iter().enumerate() {
        commands.spawn((
            Plot {
                field,
                order,
                shown: None,
            },
            Mesh3d(meshes.add(Builder::default().build())),
            MeshMaterial3d(material.clone()),
        ));
    }
}

pub(super) fn follow(
    timeline: Res<Timeline>,
    snow: Res<Snow>,
    mut plots: Query<(&mut Plot, &Mesh3d)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let world = timeline.world();
    let season = Season::of(world, timeline.date().month);
    let soil = world.hydrology.soil_permille as f32;
    let dry = (8.0 * (1.0 - smooth(130.0, 450.0, soil))).round() as u8;
    let look = Some((season, Ground { dry, snow: snow.0 }));
    let count = plots.iter().count();
    // A few per frame, as with the ground; the first time all at once.
    let mut left = PER_FRAME;
    for (mut plot, handle) in &mut plots {
        if plot.shown == look {
            continue;
        }
        if plot.shown.is_some() {
            if left == 0 {
                break;
            }
            left -= 1;
        }
        plot.shown = look;
        if let (Some(mut old), Some((season, ground))) = (meshes.get_mut(&handle.0), look) {
            *old = mesh(
                timeline.valley(),
                &plot.field,
                plot.order,
                count,
                season,
                ground,
            );
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn)
        .add_systems(Update, follow.in_set(Phase::Show));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn harvest(sown: f32, cut: f32) -> Season {
        Season {
            stage: FieldStage::Harvesting,
            sown,
            cut,
            growth: 40,
            stubble: false,
        }
    }

    #[test]
    fn strips_add_up_to_the_sims_shares() {
        let season = harvest(0.8, 0.5);
        let all: Vec<_> = (0..10)
            .flat_map(|f| (0..10).map(move |s| season.strip(f, 10, s, 10)))
            .collect();
        let share = |kind| all.iter().filter(|s| **s == kind).count();
        assert_eq!(share(Strip::Stubble), 40);
        assert_eq!(share(Strip::Ripe(40)), 40);
        assert_eq!(share(Strip::Bare), 20);
    }

    #[test]
    fn fallow_fields_are_bare() {
        let season = Season {
            stage: FieldStage::Fallow,
            ..harvest(1.0, 0.0)
        };
        assert_eq!(season.strip(0, 10, 0, 10), Strip::Bare);
        let autumn = Season {
            stubble: true,
            ..season
        };
        assert_eq!(autumn.strip(0, 10, 0, 10), Strip::Stubble);
    }
}
