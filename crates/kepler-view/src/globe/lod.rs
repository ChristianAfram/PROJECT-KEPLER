//! Which squares of the planet to show: the finer the nearer, only what can be
//! seen, and never a hole: a square gives way to its four quarters only once
//! all of them that would be seen are made.

use bevy::math::DVec3;
use kepler_sim::planet::RADIUS_KM;

use super::camera::Pose;
use super::cube::{DEEPEST, Key, render};
use super::patch::TEXELS;

/// A square is split when one of its texels would cover more pixels than this:
/// from far off, and from near, where there are far more squares to make.
const TEXEL_PX: [f64; 2] = [2.0, 2.4];
/// No mountain stands higher, kilometres.
const HIGHEST: f64 = 9.0;

/// The eye, for choosing squares.
#[derive(Clone, Copy, Debug)]
pub struct Sight {
    pub eye: DVec3,
    pub forward: DVec3,
    /// Height of the picture in pixels and its width over its height.
    pub pixels: f64,
    pub aspect: f64,
    pub fov: f64,
}

impl Sight {
    pub fn of(pose: &Pose, width: f64, height: f64, fov: f64) -> Self {
        Self {
            eye: pose.eye,
            forward: pose.forward,
            pixels: height.max(1.0),
            aspect: width.max(1.0) / height.max(1.0),
            fov,
        }
    }

    /// Whether any of a square can be in the picture.
    pub fn sees(&self, key: Key) -> bool {
        let middle = key.dir(0.5, 0.5);
        let angle = key.angle();
        let far = self.eye.length();
        // Over the horizon, mountains and all.
        let horizon =
            (RADIUS_KM / far).min(1.0).acos() + (RADIUS_KM / (RADIUS_KM + HIGHEST)).acos();
        if (self.eye / far).angle_between(middle) > horizon + angle {
            return false;
        }
        let to = middle * RADIUS_KM - self.eye;
        let radius = 2.0 * RADIUS_KM * (angle / 2.0).sin() + HIGHEST;
        let away = to.length();
        if away <= radius {
            return true;
        }
        let half = ((self.fov / 2.0).tan() * (1.0 + self.aspect * self.aspect).sqrt()).atan();
        self.forward.angle_between(to) <= half + (radius / away).asin()
    }

    /// Kilometres from the eye to the nearest of a square, about.
    pub fn distance(&self, key: Key) -> f64 {
        let middle = key.dir(0.5, 0.5);
        let angle = key.angle();
        let high = (self.eye.length() - RADIUS_KM).max(1.0);
        let aside = (self.eye.normalize().angle_between(middle) - angle * 0.8).max(0.0);
        if aside == 0.0 {
            return high;
        }
        let near = self.eye.normalize().rotate_towards(middle, aside);
        self.eye.distance(near * RADIUS_KM).max(high)
    }

    fn wants_quarters(&self, key: Key) -> bool {
        let distance = self.distance(key);
        let pixel = 2.0 * (self.fov / 2.0).tan() / self.pixels * distance;
        // Ground seen at a slant is squeezed: it needs less.
        let slant = ((self.eye.length() - RADIUS_KM) / distance).clamp(0.08, 1.0);
        let texel = key.side_km() / (TEXELS - 1) as f64 * slant.sqrt();
        let high = self.eye.length() - RADIUS_KM;
        let px = TEXEL_PX[usize::from(high < 500.0)];
        key.level < DEEPEST && texel > px * pixel
    }
}

#[derive(Debug, Default)]
pub struct Choice {
    /// Squares to show; all of them are made.
    pub show: Vec<Key>,
    /// Squares to make, the most wanted first.
    pub want: Vec<Key>,
    /// All that was looked at and is made: none of them is to be dropped.
    pub used: Vec<Key>,
}

pub fn choose(sight: &Sight, made: impl Fn(Key) -> bool) -> Choice {
    let mut choice = Choice::default();
    // How badly each missing square is wanted: its size over its distance.
    let mut want: Vec<(f64, Key)> = Vec::new();
    let mut open: Vec<Key> = Vec::new();
    for face in 0..6 {
        let root = Key::root(face);
        if !made(root) {
            want.push((f64::MAX, root));
        } else if sight.sees(root) {
            open.push(root);
        }
    }
    while let Some(key) = open.pop() {
        choice.used.push(key);
        if sight.wants_quarters(key) {
            let seen: Vec<Key> = key
                .children()
                .into_iter()
                .filter(|c| sight.sees(*c))
                .collect();
            let missing: Vec<Key> = seen.iter().copied().filter(|c| !made(*c)).collect();
            if missing.is_empty() && !seen.is_empty() {
                open.extend(seen);
                continue;
            }
            for child in missing {
                // The nearest first, and of those what is looked at.
                let to = child.dir(0.5, 0.5) * RADIUS_KM - sight.eye;
                let ahead = sight.forward.dot(to.normalize_or_zero()).max(0.0).powi(4);
                want.push((
                    child.side_km() / sight.distance(child) * (1.0 + 2.0 * ahead),
                    child,
                ));
            }
            // Those already made wait and must be kept.
            choice.used.extend(seen.into_iter().filter(|c| made(*c)));
        }
        choice.show.push(key);
    }
    want.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    choice.want = want.into_iter().map(|w| w.1).collect();
    choice
}

/// The eye in the picture's frame.
pub fn eye_in_picture(pose: &Pose) -> (DVec3, DVec3, DVec3) {
    (render(pose.eye), render(pose.forward), render(pose.up))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::globe::camera::GlobeView;

    fn sight(view: GlobeView) -> Sight {
        Sight::of(
            &view.pose(|_| 0.0),
            1600.0,
            900.0,
            crate::globe::camera::LENS,
        )
    }

    /// Makes what is asked for until nothing is, as the game does over frames.
    fn settle(sight: &Sight) -> (Choice, usize) {
        let mut made = BTreeSet::new();
        loop {
            let choice = choose(sight, |k| made.contains(&k));
            if choice.want.is_empty() {
                return (choice, made.len());
            }
            made.extend(choice.want.iter().copied());
        }
    }

    #[test]
    fn few_squares_cover_the_planet_from_far_and_fine_ones_the_ground_from_near() {
        for (height, finest) in [(2_000.0, 3), (200.0, 6), (30.0, 9), (5.0, 9)] {
            for target in [DVec3::X, DVec3::Z, DVec3::new(-1.0, 0.0, 0.0)] {
                let (choice, made) = settle(&sight(GlobeView::over(target, height)));
                let deepest = choice.show.iter().map(|k| k.level).max().unwrap_or(0);
                assert!(
                    deepest <= finest && deepest + 2 >= finest,
                    "{height}: {deepest}"
                );
                assert!(choice.show.len() < 230, "{height}: {}", choice.show.len());
                assert!(made < 330, "{height}: {made}");
            }
        }
    }

    #[test]
    fn looking_along_the_ground_asks_for_no_more_than_the_card_can_hold() {
        for (height, tilt) in [(5.0, 1.27), (30.0, 1.08), (150.0, 0.85)] {
            let mut view = GlobeView::over(DVec3::new(1.0, 0.4, 0.3), height);
            view.tilt = tilt;
            let (choice, made) = settle(&sight(view));
            let mut levels = [0; 10];
            for key in &choice.show {
                levels[usize::from(key.level)] += 1;
            }
            println!(
                "{height} km: {} shown {levels:?}, {made} made",
                choice.show.len()
            );
            assert!(choice.show.len() < 230 && made < 330, "{height}");
        }
    }

    #[test]
    fn what_is_shown_leaves_no_hole_and_never_lies_over_itself() {
        let sight = sight(GlobeView::over(DVec3::new(1.0, 1.0, 0.7), 60.0));
        // Some are made and some not, as in the middle of a flight.
        let made = |k: Key| k.level <= 1 || !(k.x + k.y * 3 + u32::from(k.level)).is_multiple_of(4);
        let choice = choose(&sight, made);
        for a in &choice.show {
            assert!(made(*a));
            for b in &choice.show {
                let above = a.face == b.face && a.level < b.level && {
                    let down = b.level - a.level;
                    b.x >> down == a.x && b.y >> down == a.y
                };
                assert!(!above, "{a:?} lies over {b:?}");
            }
        }
        // The ground under the eye is among them.
        let under = sight.eye.normalize();
        let holds = |k: &Key| {
            crate::globe::cube::on_face(k.face, under).is_some_and(|[s, t]| {
                let n = f64::from(1u32 << k.level);
                (s * n).floor() == f64::from(k.x) && (t * n).floor() == f64::from(k.y)
            })
        };
        assert!(choice.show.iter().any(holds));
    }
}
