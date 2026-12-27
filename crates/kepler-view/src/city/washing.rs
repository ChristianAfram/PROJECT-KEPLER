//! Washing on lines behind the houses near the camera, on dry days. Where a line
//! runs is fixed by its house, which is one that people live in; what hangs on it is
//! decoration and counted nowhere.

use std::collections::BTreeMap;

use bevy::camera::visibility::VisibilityRange;
use bevy::prelude::*;

use super::draw::WASHING_M;
use super::view::{Part, Stock, Works};
use crate::bridge::Timeline;
use crate::camera::MainCamera;
use crate::moving::OfLand;
use crate::scans::{Scan, Scans};
use crate::settlement::mesh::{Shell, Surf, hash};

/// It thins out between these distances from the eye, metres.
const SEEN_M: (f32, f32) = (150.0, 170.0);
/// The camera has to go this far before any is hung up or taken in, metres.
const STEP_M: f32 = 9.0;
const MOST: usize = 60;
const VARIANTS: usize = 5;
/// Height of the line at its posts, and how far it hangs in the middle, metres.
const LINE_M: f32 = 2.05;
const SAG_M: f32 = 0.22;
/// Darker, wetter or whiter than this nobody leaves any out.
const DARK: f32 = 0.4;
const WET: f32 = 0.35;
const SNOW: f32 = 0.25;

const POST: Surf = Surf::new(Scan::Planks, 1.6, [1.3, 1.25, 1.15]);
/// Linen, wool dyed with woad, madder and walnut, and what was never dyed.
const CLOTHS: [[f32; 3]; 6] = [
    [2.7, 3.3, 4.2],
    [2.5, 3.0, 3.7],
    [0.75, 1.15, 1.9],
    [1.5, 0.75, 0.75],
    [1.2, 1.15, 1.2],
    [2.0, 2.1, 2.2],
];

fn on_line(along: f32) -> f32 {
    let half = WASHING_M as f32;
    LINE_M - SAG_M * (1.0 - (along / half).powi(2))
}

/// A line between two posts with its cloths, along x.
fn shell(variant: usize) -> Shell {
    let half = WASHING_M as f32;
    let own = variant as i32 * 31;
    let mut s = Shell::default();
    for side in [-half, half] {
        let foot = Vec3::new(side, -0.3, 0.0);
        s.beam(foot, foot.with_y(LINE_M + 0.12), 0.08, 0.08, Vec3::Z, POST);
    }
    let points = 6;
    for i in 0..points {
        let [a, b] = [i, i + 1].map(|i| {
            let x = half * (2.0 * i as f32 / points as f32 - 1.0);
            Vec3::new(x, on_line(x), 0.0)
        });
        s.beam(a, b, 0.012, 0.012, Vec3::Z, POST);
    }
    let mut at = -half + 0.35;
    for nth in 0.. {
        let roll = |k: i32| hash(own + nth, k);
        let (wide, long) = (0.35 + 0.95 * roll(1), 0.55 + 0.85 * roll(2));
        if at + wide > half - 0.25 {
            break;
        }
        let dye = CLOTHS[(roll(3).powf(1.5) * CLOTHS.len() as f32) as usize % CLOTHS.len()];
        let cloth = Surf::new(Scan::Clay, 0.7, dye).shade(0.8 + 0.3 * roll(4));
        let blown = 0.05 + 0.16 * roll(5);
        let left = at;
        for front in [true, false] {
            s.sheet(
                (5, 3),
                cloth,
                |i, j| {
                    let (u, v) = (i as f32 / 5.0, j as f32 / 3.0);
                    let u = if front { u } else { 1.0 - u };
                    let x = left + wide * u;
                    let down = 1.0 - v;
                    let fold = 0.035 * (u * 17.0 + own as f32).sin() * down;
                    let out = blown * down * down + fold;
                    let y = on_line(x) - long * down;
                    (Vec3::new(x, y, out), Vec3::ONE)
                },
                |_, _| false,
            );
        }
        at += wide + 0.06 + 0.5 * roll(6) * roll(7);
    }
    s
}

#[derive(Default)]
pub(super) struct There {
    eye: Option<Vec3>,
    revision: u32,
    is_out: bool,
    /// By the part and its number there.
    all: BTreeMap<(usize, usize), Entity>,
    known: Vec<Handle<Mesh>>,
}

pub(super) fn hang(
    mut commands: Commands,
    timeline: Res<Timeline>,
    scans: Res<Scans>,
    camera: Single<&Transform, With<MainCamera>>,
    works: Res<Works>,
    stock: Res<Stock>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut there: Local<There>,
) {
    let eye = camera.translation;
    let is_out = stock.hour.dark < DARK && stock.season.wet < WET && stock.season.snow < SNOW;
    let is_new = there.revision != works.revision;
    let stays = there.eye.is_some_and(|old| old.distance(eye) < STEP_M);
    if stays && !is_new && there.is_out == is_out {
        return;
    }
    if is_new {
        // Those of before went with their houses.
        there.all.clear();
        there.revision = works.revision;
    }
    (there.eye, there.is_out) = (Some(eye), is_out);
    if there.known.is_empty() {
        there.known = (0..VARIANTS).map(|v| meshes.add(shell(v).mesh())).collect();
    }
    let mut wanted: Vec<(f32, (usize, usize), Vec3, f32)> = Vec::new();
    for (q, part) in works.parts.iter().enumerate().filter(|_| is_out) {
        for (n, (at, turn)) in part.washing.iter().enumerate() {
            let away = at.distance(eye);
            if away < SEEN_M.1 {
                wanted.push((away, (q, n), *at, *turn));
            }
        }
    }
    wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
    wanted.truncate(MOST);
    there.all.retain(|name, entity| {
        let is_wanted = wanted.iter().any(|w| w.1 == *name);
        if !is_wanted {
            commands.entity(*entity).despawn();
        }
        is_wanted
    });
    for (_, name, at, turn) in wanted {
        if there.all.contains_key(&name) {
            continue;
        }
        let mesh = there.known[(name.0 * 7 + name.1) % VARIANTS].clone();
        let entity = commands
            .spawn((
                Part,
                OfLand::of(&timeline),
                Mesh3d(mesh),
                MeshMaterial3d(scans.built.clone()),
                Transform::from_translation(at).with_rotation(Quat::from_rotation_y(turn)),
                VisibilityRange {
                    start_margin: 0.0..0.0,
                    end_margin: SEEN_M.0..SEEN_M.1,
                    use_aabb: false,
                },
            ))
            .id();
        there.all.insert(name, entity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn washing_hangs_between_its_posts_and_off_the_ground() {
        for variant in 0..VARIANTS {
            let shell = shell(variant);
            let (low, high) = shell.bounds();
            let half = WASHING_M as f32 + 0.1;
            assert!(low.x >= -half && high.x <= half, "{low} {high}");
            assert!(high.y < 2.4 && high.z < 0.6 && low.z > -0.3);
            assert!(shell.triangles() > 150, "{}", shell.triangles());
        }
        assert!(on_line(0.0) - 1.4 > 0.3, "it trails on the ground");
    }
}
