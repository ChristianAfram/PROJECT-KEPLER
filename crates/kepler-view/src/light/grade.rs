//! Exposure and grade: the one place where light becomes a picture.
//!
//! Two parts set the exposure. What a photographer would set for this height of
//! the sun and this sky stands in `sky::sun` and makes noon bright, dusk dim and
//! night dark. From there the eye adapts by what is in the picture (Bevy's
//! histogram of the frame, metered before the tone curve), slowly, only part of
//! the way and never far: [`correction`]. So a dark lane opens and a snowfield
//! does not blind, but night stays night.

use bevy::curve::cubic_splines::LinearSpline;
use bevy::post_process::auto_exposure::{
    AutoExposure, AutoExposureCompensationCurve, AutoExposurePlugin,
};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::view::{ColorGrading, ColorGradingGlobal, ColorGradingSection};

use super::Daylight;
use crate::bridge::Phase;
use crate::camera::MainCamera;
use crate::capture::Capture;
use crate::quality::Setting;
use crate::sky::sun::Look;

/// What the eye settles towards, as the logarithm to 2 of mean brightness before
/// the tone curve: by day a little under a grey card (0.18 is -2.5), by night
/// three steps under that.
const DAY_MEAN: f32 = -2.5;
const NIGHT_MEAN: f32 = -5.6;
/// The share of the way it goes there, and the most steps it opens and closes.
/// All of the way would make every place equally bright, and snow grey.
const GOES: f32 = 0.35;
const OPENS: f32 = 0.8;
const CLOSES: f32 = 0.5;
/// Steps a second: a bright place is got used to sooner than a dark one.
const TO_BRIGHT: f32 = 0.9;
const TO_DARK: f32 = 0.45;
/// Nobody waits in front of a picture that is taken unattended.
const AT_ONCE: f32 = 5.0;
/// The darkest and brightest shares of the picture do not count: a lamp or the
/// black under a bush must not steer it.
const COUNTS: std::ops::RangeInclusive<f32> = 0.12..=0.93;
/// Brightness that is told apart at all, as logarithms.
const METERED: (f32, f32) = (-10.0, 6.0);
/// Below this light on level ground, cd/m2, it is night.
const DARK_CD: f32 = 60.0;

/// How much steeper than the light itself the picture is, as a power about
/// [`PIVOT`]: the AgX curve is made flat to be graded, and a print is steeper.
/// A power keeps shade above black, where a straight line would cut it off, and
/// deepens colours a little as film does.
const CONTRAST: f32 = 1.16;
/// More while the sun is low: there is less between its light and the shade.
const LOW_SUN_CONTRAST: f32 = 0.04;
/// More in rain, whose wet shows its darks.
const RAIN_CONTRAST: f32 = 0.04;
/// More under cloud by day, whose light leaves little between the sky's side of a
/// thing and its underside.
const GREY_CONTRAST: f32 = 0.08;
/// The brightness that contrast leaves alone: a grey card in the light.
const PIVOT: f32 = 0.20;
/// Stray light in the lens on a bright day: dark cloth in the shade keeps its
/// folds. A low sun and the night have none, their black is meant.
const VEIL: f32 = 0.003;
/// Steps by which rain is shown darker than a dry grey sky.
const RAIN_EV: f32 = 0.15;
/// Colour after the tone curve, which washes it out: by day, under grey sky, in
/// the dark, where the eye hardly sees any.
const COLOUR_DAY: f32 = 1.10;
const COLOUR_GREY: f32 = 1.0;
/// And so much more while the sun is high, clear or behind cloud: the curve washes
/// out a bright picture most.
const COLOUR_HIGH: f32 = 0.12;
const COLOUR_NIGHT: f32 = 0.72;

/// Parts of a step that the curve's points are told to.
const GRAIN: f32 = 4096.0;

/// Steps by which the exposure is opened (or closed, below 0) when the picture
/// measures `mean`.
pub fn correction(mean: f32, night: bool) -> f32 {
    let wanted = if night { NIGHT_MEAN } else { DAY_MEAN };
    (GOES * (wanted - mean)).clamp(-CLOSES, OPENS)
}

/// The same as a factor on the light, for whoever draws open ground that sends `ground`
/// cd/m2 to a camera of this exposure: `approximate`, as the picture has more in it.
pub fn adapted(daylight: &Daylight, ground: Vec3, exposure: f32) -> f32 {
    let seen = (ground * exposure).dot(Vec3::new(0.2126, 0.7152, 0.0722));
    correction(seen.max(1e-4).log2(), daylight.strength() < DARK_CD).exp2()
}

/// The same for Bevy, which adds the measured mean itself.
fn curve(night: bool) -> LinearSpline<Vec2> {
    let wanted = if night { NIGHT_MEAN } else { DAY_MEAN };
    let bends = [
        METERED.0,
        wanted - OPENS / GOES,
        wanted + CLOSES / GOES,
        METERED.1,
    ];
    // Bevy wants each piece to begin exactly where the last one ended, which only
    // numbers that add up without rounding do.
    let exact = |v: f32| (v * GRAIN).round() / GRAIN;
    LinearSpline::new(bends.map(|mean| {
        let mean = exact(mean);
        Vec2::new(mean, exact(mean + correction(mean, night)))
    }))
}

#[derive(Resource)]
struct Curves {
    day: Handle<AutoExposureCompensationCurve>,
    night: Handle<AutoExposureCompensationCurve>,
}

/// Should Bevy refuse a curve, the eye does not adapt and the game goes on.
fn make_curves(mut commands: Commands, mut curves: ResMut<Assets<AutoExposureCompensationCurve>>) {
    let [day, night] =
        [false, true].map(|night| AutoExposureCompensationCurve::from_curve(curve(night)));
    match (day, night) {
        (Ok(day), Ok(night)) => commands.insert_resource(Curves {
            day: curves.add(day),
            night: curves.add(night),
        }),
        (day, night) => warn!("the eye does not adapt: {:?} {:?}", day.err(), night.err()),
    }
}

/// How the eye adapts in this kind of run.
fn eye(curve: Handle<AutoExposureCompensationCurve>, hurried: bool) -> AutoExposure {
    let pace = |steps: f32| if hurried { AT_ONCE } else { steps };
    AutoExposure {
        range: METERED.0..=METERED.1,
        filter: COUNTS,
        speed_brighten: pace(TO_BRIGHT),
        speed_darken: pace(TO_DARK),
        compensation_curve: curve,
        ..default()
    }
}

fn adapt(
    mut commands: Commands,
    setting: Res<Setting>,
    curves: Option<Res<Curves>>,
    daylight: Res<Daylight>,
    plan: Option<Res<Capture>>,
    camera: Single<Entity, With<MainCamera>>,
    mut fitted: Local<Option<(bool, bool)>>,
) {
    let wanted = (setting.levers().adapts, daylight.strength() < DARK_CD);
    if fitted.replace(wanted) == Some(wanted) {
        return;
    }
    let mut camera = commands.entity(*camera);
    let Some(curves) = curves.filter(|_| wanted.0) else {
        camera.remove::<AutoExposure>();
        return;
    };
    let curve = if wanted.1 { &curves.night } else { &curves.day };
    let hurried = plan.is_some_and(|p| p.frames.is_some());
    camera.insert(eye(curve.clone(), hurried));
}

/// The grade for a time and weather; `wet` is 0..=1 for rain by day. The white
/// balance stays that of noon: a low sun is warm because its light is, and the
/// shade beside it stays blue.
pub fn grade(look: &Look, wet: f32) -> ColorGrading {
    let grey = look.grey * look.day;
    let power = CONTRAST
        + LOW_SUN_CONTRAST * look.golden
        + GREY_CONTRAST * grey * look.high
        + RAIN_CONTRAST * wet;
    let veil = VEIL * look.day * (1.0 - look.golden);
    let section = ColorGradingSection {
        gamma: 1.0 / power,
        gain: (PIVOT.powf(1.0 / power) - veil) / PIVOT,
        lift: veil,
        ..default()
    };
    let by_day = COLOUR_DAY.lerp(COLOUR_GREY, grey) + COLOUR_HIGH * look.high;
    let colour = COLOUR_NIGHT.lerp(by_day, look.day);
    ColorGrading {
        global: ColorGradingGlobal {
            post_saturation: colour,
            ..default()
        },
        shadows: section,
        midtones: section,
        highlights: section,
    }
}

/// What the camera is set to before the eye adapts.
pub fn exposure(look: &Look, wet: f32) -> f32 {
    look.ev100 + RAIN_EV * wet
}

pub(super) struct GradePlugin;

impl Plugin for GradePlugin {
    fn build(&self, app: &mut App) {
        // The histogram is counted on the card; there is none in tests.
        if app.get_sub_app(RenderApp).is_none() {
            return;
        }
        app.add_plugins(AutoExposurePlugin)
            .add_systems(Startup, make_curves)
            .add_systems(Update, adapt.in_set(Phase::Show).after(super::Relight));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::light::dome::at_height;
    use crate::sky::sun::look;
    use bevy::curve::cubic_splines::CubicGenerator;

    /// What becomes of a brightness before the tone curve.
    fn graded(grading: &ColorGrading, v: f32) -> f32 {
        let section = &grading.midtones;
        (v * section.gain + section.lift).powf(1.0 / section.gamma)
    }

    #[test]
    fn the_eye_goes_part_of_the_way_and_never_far() {
        for night in [false, true] {
            let mut before = f32::MAX;
            for i in -100..=60 {
                let mean = i as f32 / 10.0;
                let opened = correction(mean, night);
                assert!((-CLOSES..=OPENS).contains(&opened));
                // The brighter the darker shown, but never so much that a bright
                // place looks darker than a dim one.
                assert!(opened <= before && before - opened < 0.1 + 1e-4 || i == -100);
                before = opened;
            }
        }
        assert_eq!(correction(DAY_MEAN, false), 0.0);
        assert!(correction(DAY_MEAN - 1.0, false) > 0.3);
        assert!(correction(DAY_MEAN + 1.0, false) < -0.3);
    }

    #[test]
    fn night_stays_night() {
        // A night as dark as it is meant to be is left alone, and the brightest
        // that the eye makes of it is far below a day.
        assert_eq!(correction(NIGHT_MEAN, true), 0.0);
        let night = NIGHT_MEAN - 1.0 + correction(NIGHT_MEAN - 1.0, true);
        let day = DAY_MEAN + correction(DAY_MEAN, false);
        assert!(day - night > 2.5, "{day} {night}");
    }

    #[test]
    fn bevy_is_told_the_same_curve() {
        for night in [false, true] {
            let spline = curve(night).to_curve().expect("four points");
            for i in 0..=30 {
                let at = spline.position(i as f32 / 10.0);
                let off = at.y - at.x - correction(at.x, night);
                assert!(off.abs() < 1e-3, "{at} {off}");
            }
            let told = AutoExposureCompensationCurve::from_curve(curve(night));
            assert!(told.is_ok(), "{:?}", told.err());
        }
    }

    #[test]
    fn contrast_deepens_shade_and_never_cuts_it_off() {
        let grading = grade(&look(at_height(50.0), 0.0, 0.0), 0.0);
        assert!((graded(&grading, PIVOT) - PIVOT).abs() < 1e-3);
        let mut before = 0.0;
        for i in 1..200 {
            let v = i as f32 * 0.02;
            let shown = graded(&grading, v);
            assert!(shown > before, "{v}");
            before = shown;
        }
        // Deep shade: darker, but there.
        let shade = graded(&grading, 0.02) / 0.02;
        assert!((0.5..0.8).contains(&shade), "{shade}");
    }

    #[test]
    fn noon_keeps_a_white_wall_and_the_shade_within_the_curve() {
        // AgX holds from ten steps under a grey card to six and a half over it.
        use std::f32::consts::PI;
        let sun = look(at_height(55.0), 0.0, 0.0);
        let frame = 1.0 / (1.2 * exposure(&sun, 0.0).exp2());
        let dome = crate::light::dome::Dome::new(
            &[crate::light::dome::Shine {
                towards: at_height(55.0),
                lux: sun.sun_colour * sun.sun_lux,
            }],
            sun.fill_colour * sun.fill,
        );
        let grading = grade(&sun, 0.0);
        let white = 0.72 * (dome.level().y + dome.direct[0].lux.y / PI) * frame;
        let shade = 0.72 * 0.2 * dome.level().y * frame;
        let steps = |v: f32| (graded(&grading, v) / 0.18).log2();
        println!(
            "white wall {:+.1}, its shade {:+.1}",
            steps(white),
            steps(shade)
        );
        assert!((0.8..3.5).contains(&steps(white)));
        assert!((-4.5..-0.5).contains(&steps(shade)));
    }
}
