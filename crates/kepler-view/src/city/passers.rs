//! People and carts in the streets near the camera, as many as the counts of the
//! quarter say are about at this hour.
//!
//! `approximate`: a quarter is counted, so these are nobody in particular. How many
//! there are follows from the people who live there ([`super::draw::Road::busy`]),
//! from the share of the known villagers who are awake, and from the dark; who they
//! are, where they go and what lies in their carts does not. They are the figures
//! that walk with caravans, dressed as those are, and no click leads anywhere.

use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::FRAC_PI_2;

use bevy::mesh::MeshTag;
use bevy::prelude::*;
use kepler_sim::PersonId;

use super::draw::Road;
use super::geo::{Line, Luck, P, number, p};
use super::view::{Cleared, Part, Stock, Works};
use crate::bridge::Timeline;
use crate::camera::MainCamera;
use crate::crowd::{self, Motion, Pose, Rows, Scene, Shape};
use crate::figures::{Clip, Dress, Figures};
use crate::moving::OfLand;
use crate::scans::Scans;
use crate::settlement::{SHAFT_M, WHEEL_M, cart_load, handcart, handcart_wheels};
use crate::space;

/// How far from the camera people are drawn, metres, and how many at most.
const SEEN_M: f64 = 420.0;
const MOST: usize = 240;
/// The camera has to go this far before anybody is put there or away, metres.
const STEP_M: f32 = 12.0;
/// Metres a second, for the slowest and the fastest; with a cart they are slower.
const PACE: (f64, f64) = (1.0, 1.5);
const LADEN: f64 = 0.7;
/// Share of the pairs who stand and talk, and half the room between two of them.
const STAND: f64 = 0.35;
const APART_M: f64 = 0.45;
/// Share of those awake who stay in when it is dark.
const IN_AT_NIGHT: f32 = 0.75;
/// Room kept from the edge of a street, metres.
const EDGE_M: f64 = 0.6;

/// Somebody in a street, always the same at the same place of it.
#[derive(Clone, Copy, Debug)]
struct Who {
    name: u64,
    /// Metres along the street where they begin, and beside its middle.
    from: f64,
    aside: f64,
    /// Metres a second, against the line if negative, none for who stands.
    pace: f64,
    /// Whoever stands looks this way along the street.
    ahead: bool,
    talks: bool,
    has_cart: bool,
}

/// Those in a street when this share of them is out.
fn people(road: &Road, share: f32) -> Vec<Who> {
    let metres = Line::new(road.line.clone()).len();
    let (Some(first), Some(last)) = (road.line.first(), road.line.last()) else {
        return Vec::new();
    };
    let street = [first.x, first.y, last.x, last.y].map(f64::to_bits);
    let street = number(&street);
    let room = (road.half - EDGE_M).max(0.3);
    let pairs = (metres * f64::from(road.busy) / 2.0).ceil() as u64;
    let expected = metres * f64::from(road.busy) / (2 * pairs.max(1)) as f64;
    let mut out = Vec::new();
    for pair in 0..pairs {
        let mut luck = Luck::of(&[street, pair]);
        // Whoever is out in a small share is out in every larger one.
        let is_out = luck.unit() < f64::from(share) * expected;
        let from = luck.unit() * metres;
        let stands = luck.chance(STAND);
        let side = if luck.chance(0.5) { 1.0 } else { -1.0 };
        let talks = luck.chance(0.7);
        if !is_out {
            continue;
        }
        for one in 0..2u64 {
            let name = number(&[street, pair, one]);
            let mut luck = Luck::of(&[name]);
            if stands {
                let along = if one == 0 { -APART_M } else { APART_M };
                out.push(Who {
                    name,
                    from: (from + along).clamp(0.0, metres),
                    aside: side * room,
                    pace: 0.0,
                    ahead: one == 0,
                    talks,
                    has_cart: false,
                });
                continue;
            }
            let has_cart = road.half > 2.0 && luck.chance(f64::from(road.carts));
            let pace = luck.range(PACE.0, PACE.1) * if has_cart { LADEN } else { 1.0 };
            let reach = if has_cart { 0.5 * room } else { room };
            out.push(Who {
                name,
                from: luck.unit() * metres,
                aside: luck.sway(reach),
                pace: if luck.chance(0.5) { pace } else { -pace },
                ahead: true,
                talks: false,
                has_cart,
            });
        }
    }
    out
}

/// Where somebody is after so many seconds, and which way they look. At the end of
/// the street they turn round.
fn place(line: &Line, who: &Who, seconds: f64) -> (P, P) {
    let metres = line.len().max(0.1);
    let round = (who.from + who.pace * seconds).rem_euclid(2.0 * metres);
    let is_back = round > metres;
    let at = if is_back { 2.0 * metres - round } else { round };
    let along = (line.point(at + 0.6) - line.point(at - 0.6)).unit();
    let forward = if who.pace == 0.0 {
        who.ahead
    } else {
        (who.pace > 0.0) != is_back
    };
    let ahead = if forward { along } else { -along };
    (line.point(at) + along.left() * who.aside, ahead)
}

#[derive(Component)]
pub(super) struct Passer {
    who: Who,
    line: Line,
    dress: Dress,
    size: Vec2,
    cart: Option<[Entity; 2]>,
}

/// A cart, and its wheels.
#[derive(Component)]
pub(super) struct Cart;

#[derive(Default)]
pub(super) struct There {
    eye: Option<Vec3>,
    revision: u32,
    share: f32,
    all: BTreeMap<u64, Entity>,
    /// Wheels, and carts by what is in them.
    meshes: Option<[Handle<Mesh>; 5]>,
}

pub(super) fn come(
    mut commands: Commands,
    timeline: Res<Timeline>,
    scans: Res<Scans>,
    figures: Res<Figures>,
    camera: Single<&Transform, With<MainCamera>>,
    works: Res<Works>,
    stock: Res<Stock>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut there: Local<There>,
) {
    let eye = camera.translation;
    let share = stock.hour.awake * (1.0 - IN_AT_NIGHT * stock.hour.dark);
    let is_new = there.revision != works.revision;
    let stays = there.eye.is_some_and(|old| old.distance(eye) < STEP_M);
    if !is_new && stays && there.share == share {
        return;
    }
    if is_new {
        // Those of before went with their streets.
        there.all.clear();
        there.revision = works.revision;
    }
    (there.eye, there.share) = (Some(eye), share);
    let here = p(f64::from(eye.x), f64::from(-eye.z));
    let mut wanted: Vec<(f64, Who, &Road)> = Vec::new();
    let roads = works.parts.iter();
    for road in roads.flat_map(|part| part.streets.iter().chain(&part.squares)) {
        if road.busy <= 0.0 || !road.is_near(here, SEEN_M) {
            continue;
        }
        let line = Line::new(road.line.clone());
        for who in people(road, share) {
            let away = place(&line, &who, 0.0).0.to(here);
            wanted.push((away.hypot(f64::from(eye.y)), who, road));
        }
    }
    wanted.retain(|w| w.0 < SEEN_M);
    wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
    wanted.truncate(MOST);
    let names: BTreeSet<u64> = wanted.iter().map(|w| w.1.name).collect();
    there.all.retain(|name, entity| {
        let is_wanted = names.contains(name);
        if !is_wanted {
            commands.entity(*entity).despawn();
        }
        is_wanted
    });
    let [wheels, carts @ ..] = there
        .meshes
        .get_or_insert_with(|| {
            let cart = |level: u8| {
                let mut cart = handcart();
                cart.place(&cart_load(level), Transform::default());
                cart
            };
            let all = [handcart_wheels(), cart(1), cart(2), cart(3), cart(4)];
            all.map(|shell| meshes.add(shell.mesh()))
        })
        .clone();
    for (_, who, road) in wanted {
        if there.all.contains_key(&who.name) {
            continue;
        }
        let seed = who.name as u32;
        let (dress, size) = crowd::driver(seed, timeline.shown());
        let wood = || MeshMaterial3d(scans.built.clone());
        // The paving lies higher than the ground that figures walk on.
        let on = commands
            .spawn((
                Part,
                OfLand::of(&timeline),
                Transform::from_xyz(0.0, road.up, 0.0),
                Visibility::default(),
            ))
            .id();
        let cart = who.has_cart.then(|| {
            let load = (who.name >> 8) as usize % carts.len();
            let cart = commands
                .spawn((
                    Cart,
                    Mesh3d(carts[load].clone()),
                    wood(),
                    Transform::default(),
                    ChildOf(on),
                ))
                .id();
            let wheels = commands
                .spawn((
                    Cart,
                    Mesh3d(wheels.clone()),
                    wood(),
                    Transform::from_xyz(0.0, WHEEL_M, 0.0),
                    ChildOf(cart),
                ))
                .id();
            [cart, wheels]
        });
        commands.spawn((
            Passer {
                who,
                line: Line::new(road.line.clone()),
                dress,
                size,
                cart,
            },
            Motion::new(PersonId(seed)),
            Mesh3d(figures.mesh(dress.body, 0.0).clone()),
            MeshMaterial3d(figures.material.clone()),
            MeshTag::default(),
            Transform::default(),
            Visibility::Hidden,
            crowd::reach(),
            ChildOf(on),
        ));
        there.all.insert(who.name, on);
    }
}

pub(super) fn walk(
    timeline: Res<Timeline>,
    time: Res<Time<Real>>,
    figures: Res<Figures>,
    camera: Single<&Transform, (With<MainCamera>, Without<Passer>, Without<Cart>)>,
    cleared: Option<Res<Cleared>>,
    mut rows: ResMut<Rows>,
    mut people: Query<(&Passer, Shape), Without<Cart>>,
    mut carts: Query<&mut Transform, With<Cart>>,
    mut seconds: Local<f64>,
) {
    if cleared.is_none() {
        return;
    }
    // Decoration goes at its own pace however fast the sim runs, and stops with it.
    let dt = if timeline.speed() > 0 {
        time.delta_secs().min(0.1)
    } else {
        0.0
    };
    *seconds += f64::from(dt);
    let valley = timeline.valley();
    let on_map = |at: P| {
        [
            at.x as f32 + valley.square[0],
            at.y as f32 + valley.square[1],
        ]
    };
    let eye = camera.translation;
    let mut scene = Scene {
        figures: &figures,
        timeline: &timeline,
        eye: Some(eye),
        distance: 0.0,
        dt,
        rows: &mut rows.0,
    };
    for (passer, shape) in &mut people {
        let who = &passer.who;
        let (at, ahead) = place(&passer.line, who, *seconds);
        let pose = Pose {
            at: on_map(at),
            heading: crowd::yaw([ahead.x as f32, ahead.y as f32]),
            clip: match (who.pace == 0.0, who.talks) {
                (false, _) => Clip::Walk,
                (true, true) => Clip::Talk,
                (true, false) => Clip::Stand,
            },
            dress: &passer.dress,
            size: passer.size,
            posture: Default::default(),
            seen: true,
        };
        scene.place(&pose, shape);
        let Some([cart, wheels]) = passer.cart else {
            continue;
        };
        let hand = space::ground(valley, on_map(at));
        let foot = space::ground(valley, on_map(at - ahead * f64::from(SHAFT_M)));
        let scale = crowd::scale_at(eye.distance(foot)).max(1.0);
        let turn = Transform::default()
            .looking_to((hand - foot).normalize_or(Vec3::X), Vec3::Y)
            .rotation
            * Quat::from_rotation_y(FRAC_PI_2);
        if let Ok(mut transform) = carts.get_mut(cart) {
            *transform = Transform::from_translation(hand + (foot - hand) * scale)
                .with_rotation(turn)
                .with_scale(Vec3::splat(scale));
        }
        if let Ok(mut transform) = carts.get_mut(wheels) {
            let rolled = who.pace.abs() * *seconds / f64::from(WHEEL_M);
            let rolled = rolled.rem_euclid(std::f64::consts::TAU) as f32;
            transform.rotation = Quat::from_rotation_z(-rolled);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn road(busy: f32) -> Road {
        Road {
            line: vec![p(0.0, 0.0), p(900.0, 0.0), p(900.0, 900.0)],
            half: 4.0,
            lamps: 0.0,
            busy,
            carts: 0.1,
            up: 0.2,
        }
    }

    #[test]
    fn as_many_are_out_as_the_counts_say_and_the_same_ones() {
        let day = people(&road(0.2), 1.0);
        assert!((day.len() as f32 - 360.0).abs() < 40.0, "{}", day.len());
        let night = people(&road(0.2), 0.1);
        assert!((10..=70).contains(&night.len()), "{}", night.len());
        let names: BTreeSet<u64> = day.iter().map(|w| w.name).collect();
        assert!(night.iter().all(|w| names.contains(&w.name)));
        assert!(people(&road(0.0), 1.0).is_empty());
        assert!(people(&road(0.2), 0.0).is_empty());
        assert!(day.iter().any(|w| w.has_cart));
    }

    #[test]
    fn nobody_leaves_the_street_and_nobody_jumps() {
        let road = road(0.1);
        let line = Line::new(road.line.clone());
        for who in people(&road, 1.0) {
            let mut last = None;
            for second in 0..4_000 {
                let (at, _) = place(&line, &who, f64::from(second));
                let off = |s: &[P]| super::super::geo::off(at, s[0], s[1]);
                let off = road.line.windows(2).map(off).fold(f64::MAX, f64::min);
                assert!(off <= road.half, "{off}");
                // Round a corner somebody at the edge has farther to go.
                let far = last.map_or(0.0, |last: P| last.to(at));
                assert!(far <= PACE.1 + 2.0 * road.half, "{far}");
                last = Some(at);
            }
        }
    }
}
