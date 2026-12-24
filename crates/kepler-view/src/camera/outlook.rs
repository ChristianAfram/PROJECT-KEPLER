//! Where the camera likes to stand: the first outlook over each village, the
//! way in to it, and the slow shots behind the title. All are found from the
//! lie of the land and the houses, so they hold in any world. Pure functions.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use kepler_sim::valley::Valley;

use super::View;
use crate::space;

/// The home outlook: high enough to click people on the square, low enough for
/// the houses to overlap and the sky to take a third.
const HOME_M: f32 = 140.0;
const HOME_PITCH: f32 = 0.108;
/// Directions tried for it.
const TURNS: usize = 36;
/// Half the angle of the picture that must hold the view, radians.
const HALF_WIDE: f32 = 0.5;
/// Where the low sun stands in the morning and in the evening, radians from
/// north towards the east.
const LOW_SUN: [f32; 2] = [1.75, 4.62];
/// The houses that stand in every world, nearest the square first.
const SURE: usize = 45;
/// Seconds of one title shot, and of the dip to dark at either end of it.
const SHOT_S: f32 = 19.0;
const DIP_S: f32 = 1.4;

/// The way the eye looks over the ground at a turn, x east and z south.
fn ahead(yaw: f32) -> Vec3 {
    Vec3::new(-yaw.sin(), 0.0, -yaw.cos())
}

/// Metres forwards of the eye and the angle off its middle, to the right.
fn seen_from(eye: Vec3, yaw: f32, at: Vec3) -> (f32, f32) {
    let to = (at - eye).with_y(0.0);
    let forward = ahead(yaw);
    let right = Vec3::new(-forward.z, 0.0, forward.x);
    (to.length(), to.dot(right).atan2(to.dot(forward)))
}

/// How high the skyline stands over a level eye in a direction, radians.
fn skyline(valley: &Valley, eye: Vec3, yaw: f32) -> f32 {
    (3..28)
        .map(|k| {
            let away = 500.0 * k as f32;
            let at = eye + ahead(yaw) * away;
            ((space::height(valley, at) - eye.y) / away).atan()
        })
        .fold(-0.05, f32::max)
}

/// How good a picture the village makes from this side.
fn worth(valley: &Valley, homes: &[Vec3], yaw: f32) -> f32 {
    let view = View {
        yaw,
        ..View::VILLAGE
    };
    let eye = view.eye();
    // Hills behind it, and not all of one height.
    let line = [-0.4, -0.2, 0.0, 0.2, 0.4].map(|off| skyline(valley, eye, yaw + off));
    let mean = line.iter().sum::<f32>() / 5.0;
    let uneven = line.iter().map(|h| (h - mean).abs()).sum::<f32>() / 5.0;
    let hills = (mean / 0.06).clamp(0.0, 1.0) + (uneven / 0.012).min(1.0) * 0.5;
    // Water beyond the houses.
    let river = valley.river.iter().any(|p| {
        let (away, off) = seen_from(eye, yaw, space::flat(valley, *p));
        (250.0..1_300.0).contains(&away) && off.abs() < HALF_WIDE
    });
    // The low sun from the side.
    let to = PI * 2.0 - yaw;
    let raking = LOW_SUN
        .iter()
        .map(|sun| (sun - to).sin().abs())
        .sum::<f32>()
        * 0.5;
    // The high sun not in the eye.
    let north = 0.5 + 0.5 * yaw.cos();
    // A house to one side in front, none in the way.
    let mut front = 0.0;
    let mut in_the_way = 0.0;
    for home in homes {
        let (away, off) = seen_from(eye, yaw, *home);
        let off = off.abs();
        if (34.0..75.0).contains(&away) && (0.14..0.44).contains(&off) {
            front = 0.6;
        }
        if away < 24.0 || (away < 50.0 && off < 0.10) {
            in_the_way = 1.2;
        }
    }
    0.9 * hills + 0.4 * f32::from(river) + 1.1 * raking + 0.5 * north + front - in_the_way
}

fn homes(valley: &Valley) -> Vec<Vec3> {
    let homes = valley.homes.iter().take(SURE);
    homes.map(|h| space::flat(valley, *h)).collect()
}

/// The outlook a player finds on arriving in this land.
pub fn home(valley: &Valley) -> View {
    let homes = homes(valley);
    let turn = |k: usize| k as f32 / TURNS as f32 * TAU - PI;
    let best = (0..TURNS)
        .map(turn)
        .map(|yaw| (worth(valley, &homes, yaw), yaw))
        .max_by(|a, b| a.0.total_cmp(&b.0));
    View {
        focus: Vec3::ZERO,
        distance: HOME_M,
        yaw: best.map_or(View::VILLAGE.yaw, |b| b.1),
        pitch: HOME_PITCH,
    }
}

/// Where the flight to an outlook begins: far out over the fields and low.
pub fn afar(home: View) -> View {
    View {
        focus: home.focus,
        distance: home.distance * 4.2,
        yaw: home.yaw + 0.42,
        pitch: 0.055,
    }
}

/// One slow move, seen at a steady pace from start to end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub from: View,
    pub to: View,
}

/// The shots behind the title: past a roof at the edge of the village, in over
/// the fields, and across the square.
pub fn shots(valley: &Valley) -> [Shot; 3] {
    let home = home(valley);
    let homes = homes(valley);
    // The house farthest forward on the near side of the village: the eye stands
    // behind it and to one side, so that its roof slides past the others.
    let back = -ahead(home.yaw);
    let side = Vec3::new(-back.z, 0.0, back.x);
    let near = homes
        .iter()
        .filter(|h| h.length() < 130.0 && h.normalize_or_zero().dot(back) > 0.75)
        .max_by(|a, b| a.length().total_cmp(&b.length()))
        .copied()
        .unwrap_or(back * 70.0);
    let past = |sideways: f32| {
        let eye = near + back * 24.0 + side * sideways;
        View::from_eye(eye, side * -6.0, 5.5)
    };
    let out = |distance: f32, yaw: f32, pitch: f32| View {
        focus: Vec3::ZERO,
        distance,
        yaw: home.yaw + yaw,
        pitch,
    };
    [
        Shot {
            from: past(16.0),
            to: past(7.0),
        },
        Shot {
            from: out(330.0, 0.30, 0.055),
            to: out(270.0, 0.18, 0.065),
        },
        Shot {
            from: out(84.0, -0.55, 0.10),
            to: out(76.0, -0.32, 0.085),
        },
    ]
}

/// What the title shows `t` seconds in: the view, and how much light is let
/// through, 0 between two shots.
pub fn title(shots: &[Shot], t: f32) -> (View, f32) {
    let Some(shot) = shots.get((t / SHOT_S) as usize % shots.len().max(1)) else {
        return (View::VILLAGE, 1.0);
    };
    let into = t % SHOT_S;
    let edge = (into.min(SHOT_S - into) / DIP_S).clamp(0.0, 1.0);
    let light = edge * edge * (3.0 - 2.0 * edge);
    (shot.from.towards(shot.to, into / SHOT_S), light)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kepler_sim::Homeland;

    fn villages() -> impl Iterator<Item = (Homeland, Valley)> {
        [7, 3, 21].into_iter().flat_map(|seed| {
            Homeland::ALL
                .into_iter()
                .map(move |land| (land, Valley::generate_in(land, seed)))
        })
    }

    #[test]
    fn the_first_outlook_is_low_open_and_holds_the_square() {
        for (land, valley) in villages() {
            let view = home(&valley);
            println!(
                "{land} {}: turned {:.0}",
                valley.seed,
                view.yaw.to_degrees()
            );
            assert_eq!(view, home(&valley), "always the same");
            let eye = view.eye();
            assert!(eye.y > 12.0 && eye.y < 30.0, "{land}: {eye}");
            for h in homes(&valley) {
                assert!(
                    h.distance(eye.with_y(0.0)) > 20.0,
                    "{land}: a house in the way"
                );
            }
        }
    }

    #[test]
    fn the_title_goes_round_and_is_dark_only_between_shots() {
        let (_, valley) = villages().next().unwrap();
        let shots = shots(&valley);
        let round = SHOT_S * shots.len() as f32;
        assert_eq!(title(&shots, 0.0).1, 0.0);
        assert_eq!(title(&shots, SHOT_S * 0.5).1, 1.0);
        assert_eq!(title(&shots, 5.0), title(&shots, 5.0 + round));
        // A steady pace, and a cut only in the dark.
        for k in 1..(round * 10.0) as usize {
            let (a, b) = (
                title(&shots, (k - 1) as f32 * 0.1),
                title(&shots, k as f32 * 0.1),
            );
            let step = a.0.eye().distance(b.0.eye());
            assert!(step < 0.6 || a.1.min(b.1) < 0.05, "{step} m at {k}");
        }
    }
}
