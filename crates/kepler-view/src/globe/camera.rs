//! The eye over the planet: it looks at a point of the ground from a height,
//! turned and tilted, and is drawn to where the player wants it by the same
//! damped spring as the village's. Turning the planet slows as it comes near.
//!
//! Drag with the left or middle button to turn the planet, with the right one to
//! turn and tilt the view, wheel to zoom towards the pointer; the keys are
//! those of the village, see [`crate::keys`].

use bevy::math::DVec3;
use bevy::prelude::*;
use kepler_sim::planet::RADIUS_KM;
use kepler_sim::planet::sphere::compass;

use super::cube::sim;
use super::noise::smooth;
use crate::camera::LOOK_ABOVE;

/// Height of the eye above the ground, kilometres: from one kilometre to twice
/// the planet's radius, so three radii from its middle.
pub const NEAREST_KM: f64 = 1.0;
/// From where a village is looked at on arriving.
pub const ARRIVAL_KM: f64 = 5.0;
pub const FARTHEST_KM: f64 = 2.0 * RADIUS_KM;
/// The eye never comes closer than this to the ground under it.
pub const CLEARANCE_KM: f64 = 0.7;
/// Vertical field of view, radians: the whole ball fits from farthest out.
pub const LENS: f64 = 0.75;
/// The village's own lens, a little longer, and between which heights the one goes
/// over into the other, kilometres.
const VILLAGE_LENS: f64 = crate::camera::LENS as f64;
const CHANGES_KM: (f64, f64) = (1.6, 6.0);
/// No view at all is tilted more, radians.
const FLATTEST: f64 = 1.5;
/// How firmly the view is drawn to its goal, 1/s.
const FIRM: f64 = 12.0;
const SOFT: f64 = 3.5;
/// The tilt from straight down that suits a height: kilometres, radians.
const REST: [(f64, f64); 5] = [
    (5.0, 1.12),
    (30.0, 0.85),
    (100.0, 0.45),
    (350.0, 0.08),
    (2_000.0, 0.0),
];
/// The most the view may be tilted at a height.
const MOST: [(f64, f64); 5] = [
    (5.0, 1.27),
    (30.0, 1.15),
    (150.0, 0.85),
    (600.0, 0.25),
    (2_000.0, 0.0),
];

fn curve(points: &[(f64, f64)], height: f64) -> f64 {
    let i = points.partition_point(|p| p.0 < height);
    if i == 0 {
        return points[0].1;
    }
    let Some(&(far, high)) = points.get(i) else {
        return points[points.len() - 1].1;
    };
    let (near, low) = points[i - 1];
    low + (high - low) * (height / near).ln() / (far / near).ln()
}

/// The field of view at a height, radians.
pub fn lens(height_km: f64) -> f64 {
    let far = smooth(CHANGES_KM.0.ln(), CHANGES_KM.1.ln(), height_km.ln());
    VILLAGE_LENS + (LENS - VILLAGE_LENS) * far
}

pub fn rest_tilt(height_km: f64) -> f64 {
    curve(&REST, height_km)
}

pub fn most_tilt(height_km: f64) -> f64 {
    curve(&MOST, height_km)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlobeView {
    /// The point looked at, a unit vector in the planet's frame.
    pub target: DVec3,
    pub height_km: f64,
    /// Which way is up in the picture, radians east of north.
    pub heading: f64,
    /// Away from straight down, radians.
    pub tilt: f64,
}

/// Where the eye is and how it looks, in the planet's frame, kilometres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub eye: DVec3,
    pub forward: DVec3,
    pub up: DVec3,
    /// Vertical field of view, radians.
    pub lens: f64,
}

/// East and north along the ground; at the very pole any two will do.
fn level(d: DVec3) -> (DVec3, DVec3) {
    let (east, north) = compass(sim(d));
    (DVec3::from(east), DVec3::from(north))
}

impl GlobeView {
    pub fn over(target: DVec3, height_km: f64) -> Self {
        let height_km = height_km.clamp(NEAREST_KM, FARTHEST_KM);
        Self {
            target: target.normalize(),
            height_km,
            heading: 0.0,
            tilt: rest_tilt(height_km),
        }
    }

    /// Up and right of the picture, along the ground at the target.
    pub fn ways(&self) -> (DVec3, DVec3) {
        let (east, north) = level(self.target);
        let (sin, cos) = self.heading.sin_cos();
        (north * cos + east * sin, east * cos - north * sin)
    }

    /// `ground` gives the height of what is seen at a point, kilometres above
    /// the sea; the eye stays over it.
    pub fn pose(&self, ground: impl Fn(DVec3) -> f64) -> Pose {
        let up = self.target.normalize();
        let (ahead, _) = self.ways();
        // Coming up out of a village it may still look flatter than it will be let.
        let tilt = self.tilt.clamp(0.0, FLATTEST);
        let (sin, cos) = tilt.sin_cos();
        let at = up * (RADIUS_KM + ground(up) + f64::from(LOOK_ABOVE) / 1_000.0);
        let back = up * cos - ahead * sin;
        let mut eye = at + back * (self.height_km / cos);
        let lowest = RADIUS_KM + ground(eye.normalize()) + CLEARANCE_KM;
        if eye.length() < lowest {
            eye = eye.normalize() * lowest;
        }
        let forward = (at - eye).normalize();
        // Still square to the way it looks if the ground has raised the eye.
        let upward = ahead * cos + up * sin;
        Pose {
            eye,
            forward,
            up: (upward - forward * upward.dot(forward)).normalize(),
            lens: lens(self.height_km),
        }
    }

    /// Turn the planet by so much ground, kilometres right and up the picture.
    pub fn slide(&mut self, right_km: f64, up_km: f64) {
        let (ahead, right) = self.ways();
        let step = (right * right_km + ahead * up_km) / RADIUS_KM;
        let angle = step.length().min(1.0);
        if angle > 0.0 {
            let way = step.normalize();
            // Along the great circle, the heading carried with it.
            let target = self.target * angle.cos() + way * angle.sin();
            let carried = ahead - self.target * ahead.dot(self.target);
            let axis = self.target.cross(way).normalize();
            let carried = carried * angle.cos()
                + axis.cross(carried) * angle.sin()
                + axis * axis.dot(carried) * (1.0 - angle.cos());
            self.target = target.normalize();
            let (east, north) = level(self.target);
            self.heading = carried.dot(east).atan2(carried.dot(north));
        }
    }

    /// Zoom by a factor, towards what is `under` the pointer.
    pub fn zoom(&mut self, factor: f64, under: Option<DVec3>) {
        let before = self.height_km;
        self.height_km = (before * factor).clamp(NEAREST_KM, FARTHEST_KM);
        let factor = self.height_km / before;
        if let Some(under) = under {
            let share = (1.0 - factor).clamp(-0.3, 1.0);
            let moved = self.target.lerp(under.normalize(), share);
            if moved.length() > 0.1 {
                self.target = moved.normalize();
            }
        }
        self.tilt = (self.tilt + rest_tilt(self.height_km) - rest_tilt(before))
            .clamp(0.0, most_tilt(self.height_km));
    }
}

/// A step of a critically damped spring: no overshoot, no jerk.
fn spring(at: &mut f64, pace: &mut f64, goal: f64, firm: f64, dt: f64) {
    let off = *at - goal;
    let push = (*pace + firm * off) * dt;
    let fades = (-firm * dt).exp();
    *at = goal + (off + push) * fades;
    *pace = (*pace - firm * push) * fades;
}

/// Where the player wants the eye (`goal`) and where it is (`shown`).
#[derive(Resource, Clone, Copy, Debug)]
pub struct Orbit {
    pub goal: GlobeView,
    pub shown: GlobeView,
    pace: [f64; 6],
    /// Going somewhere by itself and not by the player's hand.
    pub soft: bool,
    /// It comes no lower than this, kilometres: what lies below may not stand yet.
    pub floor: f64,
    /// Where the eye is while the village's own camera leads, see [`super::down`].
    pub led: Option<Pose>,
}

impl Orbit {
    pub fn at(view: GlobeView) -> Self {
        Self {
            goal: view,
            shown: view,
            pace: [0.0; 6],
            soft: false,
            floor: NEAREST_KM,
            led: None,
        }
    }

    /// Taken over from the village's camera: here now, and here a moment before.
    pub fn take(&mut self, shown: GlobeView, before: GlobeView, dt: f64, goal: GlobeView) {
        (self.shown, self.goal, self.led) = (shown, goal, None);
        self.goal.tilt = goal.tilt.min(most_tilt(goal.height_km));
        let rate = |now: f64, then: f64| (now - then) / dt.max(1e-3);
        let (a, b) = (shown.target, before.target);
        self.pace = [
            rate(a.x, b.x),
            rate(a.y, b.y),
            rate(a.z, b.z),
            rate(shown.height_km.ln(), before.height_km.ln()),
            // Never the long way round.
            (shown.heading - before.heading).sin() / dt.max(1e-3),
            rate(shown.tilt, before.tilt),
        ];
    }

    pub fn pose(&self, ground: impl Fn(DVec3) -> f64) -> Pose {
        self.led.unwrap_or_else(|| self.shown.pose(ground))
    }

    pub fn follow(&mut self, dt: f64) {
        if dt <= 0.0 {
            return;
        }
        let firm = if self.soft { SOFT } else { FIRM };
        let (goal, at, pace) = (self.goal, &mut self.shown, &mut self.pace);
        let [x, y, z, zoom, turn, tilt] = pace;
        let mut target = at.target.to_array();
        for (k, pace) in [x, y, z].into_iter().enumerate() {
            spring(&mut target[k], pace, goal.target.to_array()[k], firm, dt);
        }
        let target = DVec3::from(target);
        // Through the middle there is no way: then it is there at once.
        at.target = if target.length() > 0.05 {
            target.normalize()
        } else {
            goal.target
        };
        let mut height = at.height_km.ln();
        spring(
            &mut height,
            zoom,
            goal.height_km.max(self.floor).ln(),
            firm,
            dt,
        );
        at.height_km = height.exp();
        // The short way round.
        let tau = std::f64::consts::TAU;
        let near = goal.heading + ((at.heading - goal.heading) / tau).round() * tau;
        spring(&mut at.heading, turn, near, firm, dt);
        spring(&mut at.tilt, tilt, goal.tilt, firm, dt);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hills(d: DVec3) -> f64 {
        4.0 * (d.x * 90.0).sin().abs() * (d.y * 70.0).cos().abs()
    }

    #[test]
    fn the_eye_stays_above_the_ground_wherever_and_however_it_looks() {
        let targets = [
            DVec3::X,
            DVec3::Z,
            DVec3::NEG_Z,
            DVec3::new(-1.0, 1e-12, 0.0),
            DVec3::new(0.3, -0.5, 0.8),
        ];
        for target in targets {
            for height in [1.0, 5.0, 12.0, 90.0, 600.0, 9_000.0] {
                for heading in [0.0, 1.7, -3.1, 40.0] {
                    for tilt in [0.0, 0.6, 1.27, 3.0] {
                        let mut view = GlobeView::over(target, height);
                        (view.heading, view.tilt) = (heading, tilt);
                        let pose = view.pose(hills);
                        let above = pose.eye.length() - RADIUS_KM - hills(pose.eye.normalize());
                        assert!(above > CLEARANCE_KM - 1e-6, "{above} at {view:?}");
                        assert!(pose.eye.is_finite() && pose.forward.is_finite());
                        assert!((pose.up.length() - 1.0).abs() < 1e-6);
                        assert!(pose.up.dot(pose.forward).abs() < 1e-6);
                    }
                }
            }
        }
    }

    #[test]
    fn zooming_stays_within_the_heights_and_tilts_as_it_comes_near() {
        let mut view = GlobeView::over(DVec3::X, 2_000.0);
        assert_eq!(view.tilt, 0.0);
        for _ in 0..100 {
            view.zoom(0.8, Some(DVec3::new(1.0, 0.1, 0.0)));
        }
        assert_eq!(view.height_km, NEAREST_KM);
        assert!(view.tilt > 0.9);
        assert!(view.target.y > 0.05, "towards the pointer");
        for _ in 0..100 {
            view.zoom(1.3, None);
        }
        assert_eq!(view.height_km, FARTHEST_KM);
        assert_eq!(view.tilt, 0.0);
    }

    #[test]
    fn sliding_over_the_pole_and_the_date_line_is_no_leap() {
        let mut view = GlobeView::over(DVec3::new(-1.0, 0.01, 2.0), 50.0);
        let mut last = view;
        for _ in 0..400 {
            view.slide(3.0, 17.0);
            let step = view.target.angle_between(last.target) * RADIUS_KM;
            assert!((step - 3.0_f64.hypot(17.0)).abs() < 0.1, "{step}");
            let (a, _) = view.ways();
            let (b, _) = last.ways();
            assert!(a.angle_between(b) < 0.05, "the picture turned");
            last = view;
        }
    }

    #[test]
    fn the_eye_comes_to_rest_at_its_goal() {
        let mut orbit = Orbit::at(GlobeView::over(DVec3::X, 2_000.0));
        orbit.goal = GlobeView::over(DVec3::Y, 8.0);
        orbit.goal.heading = 6.0;
        for _ in 0..900 {
            orbit.follow(1.0 / 60.0);
        }
        assert!(orbit.shown.target.distance(DVec3::Y) < 1e-4);
        assert!((orbit.shown.height_km - 8.0).abs() < 0.01);
        assert!((orbit.shown.heading - (6.0 - std::f64::consts::TAU)).abs() < 1e-3);
    }
}
