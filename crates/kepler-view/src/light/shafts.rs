//! Sun shafts: near the ground the air between eaves, trees and carts is marched
//! through the sun's shadow maps (Bevy's volumetric fog in one box that goes
//! with the eye).
//!
//! It is drawn only when a player could see it: from near the ground, with the
//! sun low and out, and something in the air to catch it. At noon, from above,
//! by night and under cloud the pass is not there at all. How much is in the air
//! follows the sim's weather: [`thickness`].

use bevy::light::{FogVolume, VolumetricFog, VolumetricLight};
use bevy::prelude::*;

use super::{Daylight, Relight};
use crate::bridge::Phase;
use crate::camera::{MainCamera, Rig};
use crate::quality::Setting;

/// The box of air that is marched, metres, and how far ahead of the eye its
/// middle is.
const BOX: Vec3 = Vec3::new(170.0, 44.0, 170.0);
const AHEAD_M: f32 = 55.0;
/// From farther off than this to what is looked at, shafts between houses are
/// too fine to see.
const FROM_M: f32 = 110.0;
/// Scattered per metre by the dust over a dry village, and by thick mist.
const DUST: f32 = 3.5e-4;
const MIST: f32 = 2.6e-3;
/// Below this there is nothing to see.
const LEAST: f32 = 1.0e-4;
/// Between these heights of the sun, as the sine, the shafts fade: a high sun
/// makes short ones that no one notices.
const HIGH: (f32, f32) = (0.42, 0.72);
/// How much more goes on towards the eye than back to the sun.
const FORWARD: f32 = 0.6;
/// The sun counts as out from this many lux on, before the air takes its share: a
/// closed sky lets a fourteenth of 130 000 through.
const OUT_LUX: f32 = 30_000.0;

/// What there is in the air near the ground, 0..=1 each.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Stuff {
    pub mist: f32,
    /// How dusty the air of the land is; 1 is a village on a dry day.
    pub dust: f32,
    /// Rain washes it out.
    pub wet: f32,
}

/// Scattered per metre with the sun at this height (its sine) and strength.
fn thickness(stuff: Stuff, sun_high: f32, lux: f32) -> f32 {
    if sun_high <= 0.0 || lux < OUT_LUX {
        return 0.0;
    }
    let there = DUST * stuff.dust * (1.0 - stuff.wet) + MIST * stuff.mist;
    let low = 1.0 - ((sun_high - HIGH.0) / (HIGH.1 - HIGH.0)).clamp(0.0, 1.0);
    let thick = there * low;
    if thick < LEAST { 0.0 } else { thick }
}

/// The box where the eye looks, resting on the level of what is looked at.
fn about(eye: &Transform, focus: Vec3) -> Vec3 {
    let ahead = eye.forward().with_y(0.0).normalize_or_zero() * AHEAD_M;
    let at = eye.translation + ahead;
    Vec3::new(at.x, focus.y + 0.35 * BOX.y, at.z)
}

type Volume = (&'static mut FogVolume, &'static mut Transform);

fn show(
    mut commands: Commands,
    setting: Res<Setting>,
    rig: Res<Rig>,
    daylight: Res<Daylight>,
    stuff: Res<Stuff>,
    camera: Single<(Entity, &Transform, Option<&VolumetricFog>), With<MainCamera>>,
    mut volume: Single<Volume, Without<MainCamera>>,
) {
    let (camera, eye, fog) = camera.into_inner();
    let steps = setting.levers().shaft_steps;
    let thick = daylight
        .sun
        .filter(|_| steps > 0 && rig.distance() < FROM_M)
        .map_or(0.0, |sun| {
            thickness(*stuff, sun.towards.y, sun.lux.max_element())
        });
    if thick == 0.0 {
        if fog.is_some() {
            commands.entity(camera).remove::<VolumetricFog>();
        }
        return;
    }
    if fog.is_none_or(|f| f.step_count != steps) {
        commands.entity(camera).insert(VolumetricFog {
            ambient_intensity: 0.0,
            step_count: steps,
            // One step of a ray that crosses the box.
            jitter: BOX.x / steps as f32,
            ..default()
        });
    }
    let (volume, at) = &mut *volume;
    volume.density_factor = thick;
    let focus = eye.translation + eye.forward() * rig.distance();
    at.translation = about(eye, focus);
}

fn spawn(mut commands: Commands) {
    commands.spawn((
        FogVolume {
            fog_color: Color::WHITE,
            density_factor: 0.0,
            absorption: 0.0,
            scattering: 1.0,
            scattering_asymmetry: FORWARD,
            ..default()
        },
        Transform::from_scale(BOX),
    ));
}

/// Marks the light whose shadows are marched.
pub fn shafts() -> VolumetricLight {
    VolumetricLight
}

pub(super) struct ShaftsPlugin;

impl Plugin for ShaftsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Stuff>()
            .add_systems(Startup, spawn)
            .add_systems(Update, show.after(Relight).in_set(Phase::Show));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRY: Stuff = Stuff {
        mist: 0.0,
        dust: 1.0,
        wet: 0.0,
    };

    #[test]
    fn shafts_need_a_low_sun_that_is_out_and_something_in_the_air() {
        let low = 0.2;
        assert!(thickness(DRY, low, 5e4) > LEAST);
        assert!(thickness(Stuff { mist: 1.0, ..DRY }, low, 5e4) > 4.0 * thickness(DRY, low, 5e4));
        for none in [
            thickness(DRY, 0.9, 1e5),
            thickness(DRY, -0.1, 5e4),
            thickness(DRY, low, 100.0),
            thickness(DRY, low, crate::sky::sun::look(Vec3::Y, 1.0, 0.0).sun_lux),
            thickness(Stuff { wet: 1.0, ..DRY }, low, 5e4),
            thickness(Stuff::default(), low, 5e4),
        ] {
            assert_eq!(none, 0.0);
        }
    }

    #[test]
    fn the_thickest_air_still_shows_the_far_side_of_the_square() {
        let most = Stuff { mist: 1.0, ..DRY };
        let left = (-60.0 * thickness(most, 0.1, 1e5)).exp();
        assert!(left > 0.8, "{left}");
    }

    #[test]
    fn the_box_holds_the_eye_and_what_it_looks_at() {
        for high in [1.8, 12.0] {
            let eye =
                Transform::from_xyz(5.0, high, 3.0).looking_at(Vec3::new(5.0, 1.0, -40.0), Vec3::Y);
            let middle = about(&eye, Vec3::ZERO);
            for held in [eye.translation, Vec3::new(5.0, 1.0, -40.0)] {
                let off = (held - middle).abs();
                assert!(off.cmple(0.5 * BOX).all(), "{held} from {middle}");
            }
        }
    }
}
