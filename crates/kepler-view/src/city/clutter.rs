//! What stands about at the houses near the camera: barrels, crates, wood, a cart.
//! The same things as in the yards of the village, at the front of whoever lives
//! there. Decoration, fixed by the house; nothing of it is counted anywhere.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use bevy::camera::visibility::VisibilityRange;
use bevy::prelude::*;
use kepler_sim::Homeland;
use kepler_sim::growth::Era;

use super::draw::Drawn;
use super::geo::{Luck, P, number, p};
use super::paving::over;
use super::pieces::{Kind, Piece, Use};
use super::view::{Cleared, Part, Works};
use crate::bridge::Timeline;
use crate::camera::MainCamera;
use crate::moving::OfLand;
use crate::scans::Scans;
use crate::settlement::props::Prop;

/// They thin out between these distances from the eye, metres.
const SEEN_M: (f32, f32) = (62.0, 72.0);
/// The camera has to go this far before anything is put up or away, metres.
const STEP_M: f32 = 6.0;
const MOST: usize = 260;
/// Room between a wall and what leans on it, and beside a door, metres.
const GAP_M: f32 = 0.12;
const DOOR_M: f32 = 1.1;

/// One thing at the front of a house: metres along the front from its middle, and
/// out of it.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub prop: Prop,
    pub at: Vec2,
    pub turn: f32,
}

/// How broad a window's part of the wall is, by era; as in `city.wesl`.
const BAYS_M: [f32; 5] = [3.4, 2.7, 2.3, 2.4, 3.2];

/// Where the door is along the front, as `city.wesl` paints it.
fn door(piece: &Piece) -> f32 {
    let wide = 2.0 * piece.half.x;
    let bay = BAYS_M[(piece.era as usize).min(BAYS_M.len() - 1)];
    let bays = (wide / bay).round().max(1.0);
    let nth = ((piece.seed & 255) as f32 * 0.618).fract() * bays;
    (nth.floor() + 0.5) * wide / bays - piece.half.x
}

/// What stands before a house where somebody lives.
pub fn items(piece: &Piece, land: Homeland) -> Vec<Item> {
    let is_home = piece.kind == Kind::House && piece.used == Use::Home && piece.houses == 1;
    if !is_home || piece.is_cottage || piece.era >= Era::Wires as u32 {
        return Vec::new();
    }
    let [x, z] = [piece.at.x, piece.at.z].map(|v| u64::from(v.to_bits()));
    let mut luck = Luck::of(&[x, z, 77]);
    let stock: &[Prop] = match (land, piece.era) {
        (Homeland::Desert, _) => &[Prop::Jars, Prop::Jars, Prop::Sacks, Prop::Crate],
        (_, 0 | 1) => &[
            Prop::Barrel,
            Prop::Woodstack,
            Prop::Crate,
            Prop::Sacks,
            Prop::Bench,
            Prop::ChoppingBlock,
        ],
        _ => &[Prop::Barrel, Prop::Crate, Prop::Crate, Prop::Bench],
    };
    let door = door(piece);
    let mut out: Vec<Item> = Vec::new();
    // The first one or two draw company: barrels stand with barrels.
    let many = (luck.unit() * 3.4) as usize;
    let mut last: Option<Item> = None;
    for _ in 0..many {
        let next_to = last.filter(|_| luck.unit() < 0.5);
        let prop = next_to.map_or_else(
            || stock[((luck.unit() * stock.len() as f64) as usize).min(stock.len() - 1)],
            |item| item.prop,
        );
        let r = prop.radius();
        let along = match next_to {
            Some(item) => item.at.x + 2.05 * r,
            None => luck.sway(1.0) as f32 * piece.half.x,
        };
        let is_long = matches!(prop, Prop::Woodstack | Prop::Bench);
        let deep = if is_long { 0.35 } else { r };
        let item = Item {
            prop,
            at: Vec2::new(along, piece.half.y + GAP_M + deep),
            turn: if is_long { 0.0 } else { luck.sway(0.5) as f32 },
        };
        let is_free = |o: &Item| (o.at.x - along).abs() > o.prop.radius() + r;
        let fits = along.abs() + r < piece.half.x && (along - door).abs() > DOOR_M * 0.5 + r;
        if fits && out.iter().all(is_free) {
            out.push(item);
            last = Some(item);
        }
    }
    out
}

/// The houses within reach of the eye.
fn near_ones(parts: &[Arc<Drawn>], eye: Vec3, reach: f32) -> Vec<Piece> {
    let is_near = |piece: &&Piece| piece.at.distance_squared(eye) < reach * reach;
    let near = parts.iter().flat_map(|part| &part.near);
    near.filter(is_near).copied().collect()
}

#[derive(Default)]
pub(super) struct There {
    eye: Option<Vec3>,
    /// Which layout they belong to.
    revision: u32,
    all: BTreeMap<u64, Entity>,
    known: BTreeMap<Prop, Handle<Mesh>>,
}

pub(super) fn put_out(
    mut commands: Commands,
    timeline: Res<Timeline>,
    scans: Res<Scans>,
    camera: Single<&Transform, With<MainCamera>>,
    works: Res<Works>,
    cleared: Option<Res<Cleared>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut there: Local<There>,
) {
    let eye = camera.translation;
    let is_new = there.revision != works.revision;
    let stays = there.eye.is_some_and(|old| old.distance(eye) < STEP_M);
    let Some(cleared) = cleared.filter(|_| is_new || !stays) else {
        return;
    };
    if is_new {
        // Those of before went with their houses.
        there.all.clear();
        there.revision = works.revision;
    }
    there.eye = Some(eye);
    let land = timeline.shown();
    let mut wanted: Vec<(f32, u64, Piece, Item)> = Vec::new();
    for piece in near_ones(&works.parts, eye, SEEN_M.1 + 20.0) {
        for (i, item) in items(&piece, land).into_iter().enumerate() {
            let [x, z] = [piece.at.x, piece.at.z].map(|v| u64::from(v.to_bits()));
            let name = number(&[x, z, i as u64]);
            wanted.push((piece.at.distance(eye), name, piece, item));
        }
    }
    wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
    wanted.truncate(MOST);
    let names: BTreeSet<u64> = wanted.iter().map(|w| w.1).collect();
    there.all.retain(|name, entity| {
        let is_wanted = names.contains(name);
        if !is_wanted {
            commands.entity(*entity).despawn();
        }
        is_wanted
    });
    for (_, name, piece, item) in wanted {
        if there.all.contains_key(&name) {
            continue;
        }
        let mesh = there
            .known
            .entry(item.prop)
            .or_insert_with(|| meshes.add(item.prop.shell().mesh()))
            .clone();
        let front = P::polar(f64::from(piece.facing), 1.0);
        let [along, ahead] = [item.at.x, item.at.y].map(f64::from);
        let house = p(f64::from(piece.at.x), f64::from(-piece.at.z));
        // Along the front to the right of whoever looks at it, as in `city.wesl`.
        let foot = house + front * ahead + front.left() * along;
        let turn = piece.facing + std::f32::consts::FRAC_PI_2 + item.turn;
        let entity = commands
            .spawn((
                Part,
                OfLand::of(&timeline),
                Mesh3d(mesh),
                MeshMaterial3d(scans.built.clone()),
                Transform::from_translation(over(&cleared.site, foot, 0.0))
                    .with_rotation(Quat::from_rotation_y(turn)),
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
    fn nothing_stands_in_a_doorway_or_in_something_else() {
        let mut many = 0;
        for i in 0..400u32 {
            let piece = Piece {
                at: Vec3::new(i as f32 * 7.3, 0.0, 11.0),
                half: Vec2::new(3.0 + (i % 5) as f32, 4.5),
                era: i % 4,
                seed: i * 37,
                houses: 1,
                kind: Kind::House,
                used: Use::Home,
                ..default()
            };
            let out = items(&piece, Homeland::Valley);
            for (n, item) in out.iter().enumerate() {
                let r = item.prop.radius();
                assert!((item.at.x - door(&piece)).abs() > r + 0.5);
                assert!(item.at.x.abs() + r < piece.half.x && item.at.y > piece.half.y);
                for other in &out[..n] {
                    assert!((other.at.x - item.at.x).abs() > r + other.prop.radius());
                }
            }
            many += out.len();
            let empty = Piece {
                used: Use::Empty,
                ..piece
            };
            assert!(items(&empty, Homeland::Valley).is_empty());
        }
        assert!(many > 100, "{many}");
    }
}
