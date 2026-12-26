//! Who is on the tracks: every journey of the sim that is still within sight of
//! the shown land, as the people it takes.
//!
//! A family is its very people, looking as they would in this land's crowd (in
//! its clothes, as the viewer loads one people at a time). The sim counts the
//! goods of a caravan and not its drivers: the three to six with their carts
//! are approximate, and so is what a cart shows of the load. The pace is that of
//! the picture, [`PACE_M`] metres for each sim minute, which at 1x is an easy
//! walk; the sim itself only knows the day of setting out and of arriving.

use std::collections::BTreeMap;

use bevy::mesh::MeshTag;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use kepler_sim::clock::Tick;
use kepler_sim::road::{Identity, Journey, Load, Traveller};
use kepler_sim::{EventId, Homeland, PersonId};

use super::track::{self, Track, WALK_M};
use crate::bridge::Timeline;
use crate::camera::{MainCamera, Rig};
use crate::crowd::{self, Motion, Pose, Rows, Scene, Shape};
use crate::figures::{Clip, Dress, Figures};
use crate::moving::{Moving, OfLand, Travel};
use crate::scans::Scans;
use crate::settlement::{SHAFT_M, WHEEL_M, bundle, cart_load, handcart, handcart_wheels};
use crate::space;
use crate::ui::{PointerOnUi, Selection};

/// Metres along a track for each sim minute.
pub const PACE_M: f64 = 1.2;
/// Caravans take this many drivers, and one more for each share of the load.
const FEWEST_DRIVERS: usize = 3;
const MOST_DRIVERS: usize = 6;
const DRIVER_SHARE_G: i64 = 550_000;
/// What a full cart holds, grams.
const CART_G: i64 = 400_000;
/// Between the rows of a family and between one cart and the next, metres.
const ROW_M: f32 = 1.7;
const CART_GAP_M: f32 = 6.0;
/// How far right of the middle of the track one keeps, metres.
const KEEP_RIGHT_M: f32 = 0.62;
/// Half the distance between two who walk abreast.
const ABREAST_M: f32 = 0.36;
/// Where a bundle sits on a back of full size.
const BACK: Vec3 = Vec3::new(0.0, 1.22, 0.2);
/// Heights aimed at when clicked, and how near the pointer must be.
const CHEST_M: f32 = 0.9;
const CLICK_PX: f32 = 16.0;
/// Near enough to win over somebody of the village under the same pointer.
const SURE_PX: f32 = 7.0;
/// The pointer may move this far between press and release and still click.
const DRAG_PX: f32 = 5.0;

/// A journey that is on a track of the shown land now.
#[derive(Clone, Copy, Debug)]
pub struct Afoot<'a> {
    pub journey: &'a Journey,
    /// Which of the land's three tracks.
    pub track: usize,
    /// Leaving the shown land, not coming to it.
    pub out: bool,
    /// Metres from the square of the group as a whole.
    pub along: f32,
}

/// The journeys within the drawn length of `land`'s tracks at `now`.
pub fn afoot<'a>(
    under_way: &'a [Journey],
    tracks: &'a [Track],
    land: Homeland,
    now: f64,
) -> impl Iterator<Item = Afoot<'a>> {
    under_way.iter().filter_map(move |journey| {
        let (out, other, minutes) = if journey.from == land {
            (true, journey.to, now - journey.set_out as f64)
        } else if journey.to == land {
            (false, journey.from, journey.arrives as f64 - now)
        } else {
            return None;
        };
        let along = (minutes.max(0.0) * PACE_M) as f32;
        let track = tracks.iter().position(|t| t.to == other)?;
        (along <= WALK_M).then_some(Afoot {
            journey,
            track,
            out,
            along,
        })
    })
}

/// Who one of those on the road is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Who {
    Kin(Identity),
    Driver(u8),
}

/// One of a group, and where in it they walk.
#[derive(Clone, Copy, Debug)]
pub struct Member {
    pub who: Who,
    /// Metres behind the first of the group.
    behind: f32,
    /// Metres right of where the group keeps.
    aside: f32,
}

/// A number in 0..1 that depends on nothing but its arguments.
fn jitter(a: u32, b: u32, salt: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77) ^ salt;
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / (1u32 << 24) as f32
}

/// How many walk with a caravan that carries this much.
fn drivers(food: i64) -> usize {
    (FEWEST_DRIVERS + (food.max(0) / DRIVER_SHARE_G) as usize).min(MOST_DRIVERS)
}

/// How full the cart of each driver is, in quarters.
fn filled(food: i64, driver: usize) -> u8 {
    let left = food - CART_G * driver as i64;
    ((left.clamp(0, CART_G) * 4 + CART_G - 1) / CART_G) as u8
}

/// Who walks in a group, front first. Children go beside grown people.
pub fn members(journey: &Journey, tick: Tick) -> Vec<Member> {
    let id = journey.id;
    if journey.family().is_none() {
        return (0..drivers(journey.food))
            .map(|k| Member {
                who: Who::Driver(k as u8),
                behind: CART_GAP_M * k as f32 + 0.9 * jitter(id, k as u32, 1),
                aside: 0.2 * (jitter(id, k as u32, 2) - 0.5),
            })
            .collect();
    }
    let child = |t: &&Traveller| t.person.age(tick) < 14;
    let (mut small, grown): (Vec<_>, Vec<_>) = journey.people().iter().partition(child);
    let mut order = Vec::new();
    for adult in grown {
        order.push(adult);
        order.extend(small.pop());
    }
    order.extend(small);
    let alone = order.len() == 1;
    order
        .into_iter()
        .enumerate()
        .map(|(i, t)| {
            let n = t.who.id.0;
            let side = if alone {
                0.0
            } else {
                (i % 2) as f32 * 2.0 - 1.0
            };
            Member {
                who: Who::Kin(t.who),
                behind: ROW_M * (i / 2) as f32 + 0.7 * jitter(n, id, 3),
                aside: side * ABREAST_M + 0.16 * (jitter(n, id, 4) - 0.5),
            }
        })
        .collect()
}

/// The metres a group takes up from first to last.
fn span(members: &[Member]) -> f32 {
    members.iter().map(|m| m.behind).fold(0.0, f32::max)
}

/// Room left before a group for those that set out, or will arrive, in the very
/// same minute on the same track, so that two never walk in one another.
fn queued(under_way: &[Journey], this: &Afoot, tick: Tick) -> f32 {
    let journey = this.journey;
    under_way
        .iter()
        .take_while(|other| other.id != journey.id)
        .filter(|other| {
            (other.from, other.to) == (journey.from, journey.to)
                && if this.out {
                    other.set_out == journey.set_out
                } else {
                    other.arrives == journey.arrives
                }
        })
        .map(|other| span(&members(other, tick)) + CART_GAP_M)
        .sum()
}

/// Where on the track one of a group is, metres from the square.
fn place_of(this: &Afoot, group: f32, queue: f32, member: &Member) -> f32 {
    let room = if this.out {
        // The last starts where a cart fits behind them.
        SHAFT_M + 0.5 + group - member.behind
    } else {
        member.behind
    };
    this.along + queue + room
}

/// The valley position and the direction of walking at `s`, `aside` metres
/// right of the keeping line.
fn on_track(track: &Track, out: bool, s: f32, aside: f32) -> (Vec2, Vec2) {
    let (p, dir) = track.at(s);
    let ahead = if out { dir } else { -dir };
    let right = Vec2::new(ahead.y, -ahead.x);
    (p + right * (KEEP_RIGHT_M + aside), ahead)
}

/// Somebody drawn on a track.
#[derive(Component)]
pub struct OnRoad {
    pub journey: u32,
    pub who: Who,
    dress: Dress,
    size: Vec2,
    weak: bool,
    cart: Option<Entity>,
}

/// A handcart and its wheels.
#[derive(Component)]
pub struct Cart {
    wheels: Entity,
    load: Entity,
    filled: u8,
}

/// Who is drawn, by journey and person.
#[derive(Resource, Default)]
pub struct Abroad(BTreeMap<(u32, Tick, Who), Entity>);

/// The shared meshes of what travellers take along.
#[derive(Resource)]
pub(super) struct Baggage {
    bed: Handle<Mesh>,
    wheels: Handle<Mesh>,
    /// From a quarter full to full: an empty bed shows nothing.
    loads: [Handle<Mesh>; 4],
    bundles: [Handle<Mesh>; 2],
}

pub(super) fn pack(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    commands.insert_resource(Baggage {
        bed: meshes.add(handcart().mesh()),
        wheels: meshes.add(handcart_wheels().mesh()),
        loads: std::array::from_fn(|k| meshes.add(cart_load(k as u8 + 1).mesh())),
        bundles: std::array::from_fn(|k| meshes.add(bundle(k).mesh())),
    });
}

type Wheels = (With<WheelPart>, Without<OnRoad>, Without<Cart>);

#[derive(Component)]
pub struct WheelPart;

/// Spawn whoever has come into sight, take away whoever has left it, and move
/// everybody on.
pub(super) fn walk(
    mut commands: Commands,
    timeline: Res<Timeline>,
    rig: Res<Rig>,
    time: Res<Time<Real>>,
    figures: Res<Figures>,
    baggage: Res<Baggage>,
    scans: Option<Res<Scans>>,
    camera: Query<&GlobalTransform, With<Camera3d>>,
    mut abroad: ResMut<Abroad>,
    mut rows: ResMut<Rows>,
    mut people: Query<(Entity, &OnRoad, Shape), Without<Cart>>,
    mut carts: Query<(&mut Cart, &mut Transform, &mut Visibility), Without<OnRoad>>,
    mut wheels: Query<&mut Transform, Wheels>,
) {
    let Some(realm) = timeline.realm() else {
        return;
    };
    let under_way = &realm.road().under_way;
    let world = timeline.world();
    let (valley, land, tick) = (timeline.valley(), world.homeland, world.tick);
    let now = timeline.now();
    let tracks = track::tracks(valley);
    let dt = if timeline.speed() > 0 {
        time.delta_secs().min(0.1)
    } else {
        0.0
    };
    let mut scene = Scene {
        figures: &figures,
        timeline: &timeline,
        eye: camera.iter().next().map(GlobalTransform::translation),
        distance: rig.distance(),
        dt,
        rows: &mut rows.0,
    };
    let built = scans.map(|s| s.built.clone()).unwrap_or_default();
    let mut seen = Vec::new();

    for this in afoot(under_way, &tracks, land, now) {
        let journey = this.journey;
        let track = &tracks[this.track];
        let group = members(journey, tick);
        let (length, queue) = (span(&group), queued(under_way, &this, tick));
        for member in &group {
            let key = (journey.id, journey.set_out, member.who);
            seen.push(key);
            let s = place_of(&this, length, queue, member);
            let (at, ahead) = on_track(track, this.out, s, member.aside);
            let Some(&entity) = abroad.0.get(&key) else {
                let entity = arrive(
                    &mut commands,
                    &timeline,
                    &figures,
                    &baggage,
                    &built,
                    journey,
                    member,
                );
                abroad.0.insert(key, entity);
                continue;
            };
            let Ok((_, walker, shape)) = people.get_mut(entity) else {
                continue;
            };
            let pose = Pose {
                at: at.to_array(),
                heading: crowd::yaw(ahead.to_array()),
                clip: if walker.weak { Clip::Weak } else { Clip::Walk },
                dress: &walker.dress,
                size: walker.size,
                seen: true,
                posture: crowd::Posture::Upright,
            };
            scene.place(&pose, shape);

            let Some(Ok((mut cart, mut transform, mut visibility))) =
                walker.cart.map(|c| carts.get_mut(c))
            else {
                continue;
            };
            let behind = if this.out { -SHAFT_M } else { SHAFT_M };
            let (axle, _) = on_track(track, this.out, s + behind, member.aside);
            let foot = space::ground(valley, axle.to_array());
            let hand = space::ground(valley, at.to_array());
            let away = scene.eye.map_or(scene.distance, |eye| eye.distance(foot));
            let scale = crowd::scale_at(away);
            // Grown beyond their size far off, cart and driver keep touching.
            let turn = Transform::default()
                .looking_to((hand - foot).normalize_or(Vec3::X), Vec3::Y)
                .rotation
                * Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
            transform.set_if_neq(
                Transform::from_translation(hand + (foot - hand) * scale.max(1.0))
                    .with_rotation(turn)
                    .with_scale(Vec3::splat(scale.max(1.0))),
            );
            visibility.set_if_neq(if scale > 0.0 {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
            let Who::Driver(k) = member.who else { continue };
            let full = filled(journey.food, usize::from(k));
            if cart.filled != full {
                cart.filled = full;
                let mut load = commands.entity(cart.load);
                match usize::from(full).checked_sub(1) {
                    Some(k) => {
                        load.insert((Mesh3d(baggage.loads[k].clone()), Visibility::Inherited))
                    }
                    None => load.insert(Visibility::Hidden),
                };
            }
            if let Ok(mut wheel) = wheels.get_mut(cart.wheels) {
                // Rolled as far as it has come.
                let roll = -(if this.out { s } else { -s }) / WHEEL_M;
                wheel.rotation = Quat::from_rotation_z(roll);
            }
        }
    }

    seen.sort_unstable();
    abroad.0.retain(|key, entity| {
        let stays = seen.binary_search(key).is_ok();
        if !stays {
            if let Ok((_, walker, _)) = people.get(*entity)
                && let Some(cart) = walker.cart
            {
                commands.entity(cart).despawn();
            }
            commands.entity(*entity).despawn();
        }
        stays
    });
}

/// A new figure for a traveller, out of sight until it is first placed.
fn arrive(
    commands: &mut Commands,
    timeline: &Timeline,
    figures: &Figures,
    baggage: &Baggage,
    built: &Handle<crate::scans::Built>,
    journey: &Journey,
    member: &Member,
) -> Entity {
    let world = timeline.world();
    let (land, tick) = (world.homeland, world.tick);
    let kin = match member.who {
        Who::Kin(who) => journey.people().iter().find(|t| t.who == who),
        Who::Driver(_) => None,
    };
    let (dress, size, weak, motion) = match (kin, member.who) {
        (Some(t), _) => {
            let (who, age) = (t.who.id.0, t.person.age(tick));
            (
                crowd::dress(&t.person, who, age, land),
                crowd::build(&t.person, who, age),
                t.person.weak.is_some(),
                Motion::new(PersonId(who)),
            )
        }
        (None, who) => {
            let k = match who {
                Who::Driver(k) => u32::from(k),
                Who::Kin(identity) => identity.id.0,
            };
            let seed = journey.id.wrapping_mul(8).wrapping_add(k);
            let (dress, size) = crowd::driver(seed, land);
            (dress, size, false, Motion::new(PersonId(seed)))
        }
    };
    let of = OfLand::of(timeline);
    let cart = matches!(member.who, Who::Driver(_)).then(|| {
        let wood = || MeshMaterial3d(built.clone());
        let wheels = commands
            .spawn((
                WheelPart,
                Mesh3d(baggage.wheels.clone()),
                wood(),
                Transform::from_xyz(0.0, WHEEL_M, 0.0),
            ))
            .id();
        let load = commands
            .spawn((Mesh3d(baggage.loads[0].clone()), wood(), Visibility::Hidden))
            .id();
        let cart = Cart {
            wheels,
            load,
            filled: 0,
        };
        commands
            .spawn((
                cart,
                of,
                Mesh3d(baggage.bed.clone()),
                wood(),
                Transform::default(),
                Visibility::Hidden,
            ))
            .add_children(&[wheels, load])
            .id()
    });
    let entity = commands
        .spawn((
            OnRoad {
                journey: journey.id,
                who: member.who,
                dress,
                size,
                weak,
                cart,
            },
            of,
            motion,
            Mesh3d(figures.mesh(dress.body, 0.0).clone()),
            MeshMaterial3d(figures.material.clone()),
            MeshTag::default(),
            Transform::default(),
            Visibility::Hidden,
            crowd::reach(),
        ))
        .id();
    // Most grown people of a family carry something.
    if let Who::Kin(who) = member.who
        && kin.is_some_and(|t| t.person.age(tick) >= 14)
        && jitter(who.id.0, journey.id, 5) < 0.75
    {
        let kind = usize::from(jitter(who.id.0, journey.id, 6) < 0.5);
        commands.spawn((
            Mesh3d(baggage.bundles[kind].clone()),
            MeshMaterial3d(built.clone()),
            Transform::from_translation(BACK),
            ChildOf(entity),
        ));
    }
    entity
}

/// What a click on one of a group leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meaning {
    Select(Selection),
    /// The event of their setting out, in the log of another land.
    Visit(Homeland, EventId),
}

pub fn meaning(journey: &Journey, who: Who, shown: Homeland) -> Meaning {
    // Only those who set out from here are in this land's register by the
    // numbers they travel under.
    if journey.from == shown
        && matches!(journey.load, Load::Family(_))
        && let Some(t) = journey.people().iter().find(|t| Who::Kin(t.who) == who)
    {
        return Meaning::Select(Selection::Person(t.person.id));
    }
    if journey.from == shown {
        Meaning::Select(Selection::Event(journey.event))
    } else {
        Meaning::Visit(journey.from, journey.event)
    }
}

pub(super) fn click(
    buttons: Option<Res<ButtonInput<MouseButton>>>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    camera: Option<Single<(&Camera, &GlobalTransform), With<MainCamera>>>,
    on_ui: Option<Res<PointerOnUi>>,
    timeline: Res<Timeline>,
    going: (Option<Res<Moving>>, Option<ResMut<Travel>>),
    people: Query<(&OnRoad, &Transform, &Visibility)>,
    mut pressed: Local<Option<Vec2>>,
    selection: Option<ResMut<Selection>>,
) {
    let (Some(buttons), Some(window), Some(camera), Some(mut selection)) =
        (buttons, window, camera, selection)
    else {
        return;
    };
    let (moving, Some(mut travel)) = going else {
        return;
    };
    let on_ui = on_ui.is_some_and(|p| p.0);
    let cursor = window.cursor_position();
    if buttons.just_pressed(MouseButton::Left) {
        let settled = moving.is_none_or(|m| m.settled(&travel));
        *pressed = cursor.filter(|_| !on_ui && settled);
    }
    if !buttons.just_released(MouseButton::Left) {
        return;
    }
    let (Some(start), Some(pointer), false) = (pressed.take(), cursor, on_ui) else {
        return;
    };
    if start.distance(pointer) > DRAG_PX {
        return;
    }
    let (camera, view) = *camera;
    let nearest = people
        .iter()
        .filter(|(_, _, shown)| **shown != Visibility::Hidden)
        .filter_map(|(walker, at, _)| {
            let chest = at.translation + Vec3::Y * CHEST_M * at.scale.y;
            let on_screen = camera.world_to_viewport(view, chest).ok()?;
            Some((on_screen.distance(pointer), walker))
        })
        .filter(|(d, _)| *d <= CLICK_PX)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((distance, walker)) = nearest else {
        return;
    };
    // The inspector has already had its say on this click.
    if matches!(*selection, Selection::Person(_)) && distance > SURE_PX {
        return;
    }
    let Some(realm) = timeline.realm() else {
        return;
    };
    let mut under_way = realm.road().under_way.iter();
    let Some(journey) = under_way.find(|j| j.id == walker.journey) else {
        return;
    };
    match meaning(journey, walker.who, timeline.shown()) {
        Meaning::Select(chosen) => {
            selection.set_if_neq(chosen);
        }
        Meaning::Visit(land, event) => travel.see(land, Selection::Event(event)),
    }
}

#[cfg(test)]
mod tests;
