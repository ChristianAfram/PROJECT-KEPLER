//! A settlement after dusk: how many lamps burn, the lamp posts near the camera,
//! and the haze over it that they light from below.
//!
//! What burns behind windows follows from the people counted, one lamp for every
//! two who are in and awake ([`super::pieces::burning`]); `city.wesl` spreads them over the windows of a house,
//! or over a whole row of houses far off. `approximate`: which window it is, where
//! the posts stand, and the haze, which goes by people and street lamps.

use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::draw::{Drawn, Road};
use super::geo::{Line, P, number, p};
use super::paving::over;
use super::plan::Site;
use super::view::{Cleared, Part, Stock, Works};
use crate::bridge::Timeline;
use crate::camera::MainCamera;
use crate::moving::OfLand;
use crate::scans::Scans;
use crate::settlement::works::{LAMP_HEIGHT, lamp_head, lamp_post};

/// From lamp to lamp along a street, and from its edge; as in `paving.wesl`.
const LAMPS_M: f64 = 26.0;
const EDGE_M: f64 = 1.0;
/// Fewer lamps than this are not worth a post.
const LEAST: f32 = 0.2;
/// Posts thin out between these distances, metres.
const POSTS_M: (f32, f32) = (170.0, 200.0);
const MOST_POSTS: usize = 140;
/// Lamps that light what stands round them, nearest first, and how far.
const MOST_LIGHTS: usize = 12;
const LUMENS: f32 = 70_000.0;
const RANGE_M: f32 = 22.0;
const LAMPLIGHT: LinearRgba = LinearRgba::rgb(1.0, 0.56, 0.20);
/// The camera has to go this far before posts are put up or away, metres.
const STEP_M: f32 = 10.0;

/// Where the lamps of a street stand, metres from the square.
fn posts(road: &Road) -> Vec<P> {
    let line = Line::new(road.line.clone());
    let many = if road.lamps < LEAST {
        0
    } else {
        (line.len() / LAMPS_M) as usize
    };
    let post = |n: usize| {
        let far = (n as f64 + 0.5) * LAMPS_M;
        let along = (line.point(far + 0.5) - line.point(far - 0.5)).unit();
        let side = if n % 2 == 1 { 1.0 } else { -1.0 };
        line.point(far) + along.left() * (side * (road.half - EDGE_M).max(0.0))
    };
    (0..many).map(post).collect()
}

/// Side of the squares over which light is gathered, metres, and how high the haze
/// lies.
const GATHER_M: f64 = 350.0;
const HAZE_M: f32 = 70.0;
/// People to a square kilometre whose light fills two thirds of what a haze can
/// send up, and that most.
const DENSE: f32 = 80_000.0;
const HAZE: Vec3 = Vec3::new(0.130, 0.061, 0.019);
/// How much more the streets give off where all of them meet, and how far round.
const HEART: f32 = 1.1;
const HEART_M: f32 = 1_700.0;
/// What candles behind windows give of it where no street lamp burns.
const CANDLES: f32 = 0.2;
/// Heights over the ground at which the haze begins to show, and shows whole.
const FROM_ABOVE_M: (f32, f32) = (250.0, 2_500.0);

type Cells = BTreeMap<(i32, i32), f32>;

/// Spreads what is in each square over those round it.
fn blurred(cells: &Cells) -> Cells {
    let mut out = Cells::new();
    for ((x, y), light) in cells {
        for dx in -1..=1i32 {
            for dy in -1..=1i32 {
                let share = [0.5, 0.25][dx.unsigned_abs() as usize]
                    * [0.5, 0.25][dy.unsigned_abs() as usize];
                *out.entry((x + dx, y + dy)).or_default() += light * share;
            }
        }
    }
    out
}

/// The lit air over a settlement as seen from above, or nothing where nobody is.
pub fn haze(parts: &[Arc<Drawn>], site: &Site) -> Option<Mesh> {
    let mut cells = Cells::new();
    for part in parts {
        let lamps = part.streets.iter().map(|road| road.lamps);
        let share = CANDLES + (1.0 - CANDLES) * lamps.fold(0.0, f32::max);
        for piece in part.far.iter().filter(|piece| piece.people > 0) {
            let key = [piece.at.x, -piece.at.z].map(|v| (f64::from(v) / GATHER_M).round() as i32);
            *cells.entry((key[0], key[1])).or_default() += piece.people as f32 * share;
        }
    }
    if cells.is_empty() {
        return None;
    }
    let lamps = parts.iter().flat_map(|part| &part.streets);
    let lit = lamps.map(|road| road.lamps).fold(0.0, f32::max);
    // Twice, so that its edge is nowhere to be seen; a third ring is dark.
    let cells = blurred(&blurred(&cells));
    let mut corners: BTreeMap<(i32, i32), u32> = BTreeMap::new();
    let (mut at, mut colours, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    let mut corner = |key: (i32, i32)| {
        *corners.entry(key).or_insert_with(|| {
            let km2 = (GATHER_M * GATHER_M / 1e6) as f32;
            let dense = cells.get(&key).copied().unwrap_or(0.0) / km2 / DENSE;
            let here = p(f64::from(key.0) * GATHER_M, f64::from(key.1) * GATHER_M);
            at.push(over(site, here, HAZE_M).to_array());
            let heart = lit * HEART * (-(here.len() as f32 / HEART_M).powi(2)).exp();
            let dense = dense + heart;
            let light = HAZE * (1.0 - (-dense * dense.sqrt()).exp());
            colours.push(light.extend(1.0).to_array());
            at.len() as u32 - 1
        })
    };
    let mut squares = BTreeSet::new();
    for (x, y) in cells.keys() {
        squares.extend([(*x, *y), (x - 1, *y), (*x, y - 1), (x - 1, y - 1)]);
    }
    for (x, y) in squares {
        let [a, b, c, d] = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)].map(&mut corner);
        indices.extend([a, b, c, a, c, d]);
    }
    let up = vec![[0.0, 1.0, 0.0]; at.len()];
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, at)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, up)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours)
    .with_inserted_indices(Indices::U32(indices));
    Some(mesh)
}

#[derive(Component)]
pub(super) struct Lamp;

#[derive(Default)]
pub(super) struct Posts {
    eye: Option<Vec3>,
    revision: u32,
    all: BTreeMap<u64, Entity>,
    meshes: Option<[Handle<Mesh>; 2]>,
}

/// Keeps lamp posts round the camera, light under the nearest, and the haze in
/// step with the dark.
pub(super) fn stand(
    mut commands: Commands,
    timeline: Res<Timeline>,
    scans: Res<Scans>,
    camera: Single<&Transform, (With<MainCamera>, Without<Lamp>)>,
    works: Res<Works>,
    stock: Res<Stock>,
    cleared: Option<Res<Cleared>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut plain: ResMut<Assets<StandardMaterial>>,
    mut lamps: Query<(&GlobalTransform, &mut Visibility), With<Lamp>>,
    mut there: Local<Posts>,
) {
    let eye = camera.translation;
    let (from, to) = FROM_ABOVE_M;
    let above = ((eye.y - from) / (to - from)).clamp(0.0, 1.0);
    let wanted = LinearRgba::gray((stock.hour.dark * above * 64.0).round() / 64.0).into();
    if plain
        .get(&stock.haze)
        .is_some_and(|m| m.base_color != wanted)
        && let Some(mut haze) = plain.get_mut(&stock.haze)
    {
        haze.base_color = wanted;
    }

    let mut order: Vec<_> = lamps
        .iter_mut()
        .map(|(at, seen)| (at.translation().distance_squared(eye), seen))
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (n, (_, seen)) in order.iter_mut().enumerate() {
        let burns = n < MOST_LIGHTS && stock.hour.dark > 0.0;
        seen.set_if_neq(if burns {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }

    let is_new = there.revision != works.revision;
    let stays = there.eye.is_some_and(|old| old.distance(eye) < STEP_M);
    let Some(cleared) = cleared.filter(|_| is_new || !stays) else {
        return;
    };
    if is_new {
        there.all.clear();
        there.revision = works.revision;
    }
    there.eye = Some(eye);
    let here = p(f64::from(eye.x), f64::from(-eye.z));
    let reach = f64::from(POSTS_M.1);
    let mut wanted: Vec<(f64, u64, P, f32)> = Vec::new();
    for road in works.parts.iter().flat_map(|part| &part.streets) {
        if !road.is_near(here, reach) {
            continue;
        }
        for at in posts(road) {
            let name = number(&[at.x.to_bits(), at.y.to_bits()]);
            wanted.push((at.to(here), name, at, road.lamps));
        }
    }
    wanted.retain(|post| post.0 < reach);
    wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
    wanted.truncate(MOST_POSTS);
    let names: BTreeSet<u64> = wanted.iter().map(|w| w.1).collect();
    there.all.retain(|name, entity| {
        let is_wanted = names.contains(name);
        if !is_wanted {
            commands.entity(*entity).despawn();
        }
        is_wanted
    });
    let [post, head] = there
        .meshes
        .get_or_insert_with(|| [lamp_post(), lamp_head()].map(|shell| meshes.add(shell.mesh())))
        .clone();
    let range = VisibilityRange {
        start_margin: 0.0..0.0,
        end_margin: POSTS_M.0..POSTS_M.1,
        use_aabb: false,
    };
    for (_, name, at, lit) in wanted {
        if there.all.contains_key(&name) {
            continue;
        }
        let turn = Quat::from_rotation_y((name % 4) as f32 * FRAC_PI_2);
        let entity = commands
            .spawn((
                Part,
                OfLand::of(&timeline),
                Mesh3d(post.clone()),
                MeshMaterial3d(scans.built.clone()),
                Transform::from_translation(over(&cleared.site, at, 0.1)).with_rotation(turn),
                range.clone(),
                children![
                    (
                        Mesh3d(head.clone()),
                        MeshMaterial3d(stock.glass.clone()),
                        NotShadowCaster,
                        range.clone(),
                    ),
                    (
                        Lamp,
                        PointLight {
                            color: LAMPLIGHT.into(),
                            intensity: LUMENS * lit,
                            range: RANGE_M,
                            ..default()
                        },
                        Visibility::Hidden,
                        Transform::from_xyz(0.0, LAMP_HEIGHT, 0.0),
                    )
                ],
            ))
            .id();
        there.all.insert(name, entity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn road(lamps: f32) -> Road {
        Road {
            line: vec![p(0.0, 0.0), p(60.0, 0.0), p(120.0, 40.0)],
            half: 4.0,
            lamps,
            busy: 0.1,
            carts: 0.0,
            up: 0.2,
        }
    }

    #[test]
    fn lamps_stand_at_both_edges_of_lit_streets_only() {
        assert!(posts(&road(0.0)).is_empty());
        let posts = posts(&road(0.6));
        assert_eq!(posts.len(), 5);
        assert!((posts[0].y + 3.0).abs() < 1e-6 && (posts[1].y - 3.0).abs() < 1e-6);
    }

    #[test]
    fn spreading_light_loses_none() {
        let cells = Cells::from([((0, 0), 5.0), ((3, -2), 2.0)]);
        let sum: f32 = blurred(&blurred(&cells)).values().sum();
        assert!((sum - 7.0).abs() < 1e-4);
    }
}
