//! Crowd: every resident as a small figure that follows the sim's routine.
//!
//! One entity per resident, marked [`PersonMark`], spawned and removed as
//! `world.residents` changes. The body is a plain figure in a coat dyed
//! by occupation, wool and linen colours (paler when hungry, stooped when weak). Where somebody stands
//! follows from `place`, `activity`, their id and the hour, never from chance.
//! A change of target is a walk in sim time of at most half a sim hour, over
//! one bridge point if the straight line would cross the river. Posture tells
//! what they do: workers stoop and swing a tool, resting people sit, children
//! hop about, people on the square stand in small knots. Whoever sleeps or eats
//! at home is indoors and not drawn.
//!
//! The sim records what was done in the hour that just ended, so the picture
//! runs up to an hour behind. Exact spots and footpaths are decoration.

use std::f32::consts::TAU;

use bevy::prelude::*;
use kepler_sim::clock::{DAY, HOUR, Tick};
use kepler_sim::people::{Activity, Occupation, Person, Place, Status};
use kepler_sim::valley::{Field, Valley};
use kepler_sim::{PersonId, World};

use crate::bridge::{Phase, Timeline, hour_passed};
use crate::camera::Rig;
use crate::space;

/// Metres walked per sim minute when there is time to spare.
const WALK_PACE: f32 = 60.0;
/// Longest any walk takes, sim minutes; far goals are walked faster.
const LONGEST_WALK: f64 = 30.0;
/// Families come and go along this much of the valley road, metres.
const ROAD_M: f32 = 400.0;
/// River further from the square than this is never in anybody's way, metres.
const RIVER_REACH_M: f32 = 8_000.0;

/// Camera distance up to which figures have their true size; beyond it they
/// grow in proportion so that they stay a few pixels tall.
const TRUE_SIZE_UP_TO: f32 = 160.0;
const LARGEST_SCALE: f32 = 9.0;
/// The crowd shrinks away between these camera distances, metres.
const FADE: (f32, f32) = (4_500.0, 6_000.0);
/// Height above the ground, so that raised fields and paving do not cut feet.
const LIFT: f32 = 0.15;

const CHILD_SIZE: f32 = 0.68;
const ELDER_SIZE: f32 = 0.92;

/// Which person this entity shows.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PersonMark(pub PersonId);

/// Where somebody is meant to be during an hour.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    at: [f32; 2],
    /// Gone from sight once there.
    indoors: bool,
    /// Direction to face when there, east and north.
    facing: [f32; 2],
}

/// A walk in sim time, straight or over one point.
#[derive(Clone, Copy, Debug)]
struct Walk {
    from: [f32; 2],
    via: Option<[f32; 2]>,
    to: [f32; 2],
    start: f64,
    minutes: f64,
}

impl Walk {
    fn still(at: [f32; 2]) -> Self {
        Self {
            from: at,
            via: None,
            to: at,
            start: 0.0,
            minutes: 0.0,
        }
    }

    fn new(river: &River, from: [f32; 2], to: [f32; 2], start: f64) -> Self {
        let via = river.crosses(from, to).then_some(river.bridge);
        let length = match via {
            Some(v) => distance(from, v) + distance(v, to),
            None => distance(from, to),
        };
        Self {
            from,
            via,
            to,
            start,
            minutes: f64::from(length / WALK_PACE).min(LONGEST_WALK),
        }
    }

    fn arrived(&self, now: f64) -> bool {
        now >= self.start + self.minutes
    }

    /// Position and direction of travel.
    fn at(&self, now: f64) -> ([f32; 2], [f32; 2]) {
        if self.arrived(now) {
            return (self.to, [0.0; 2]);
        }
        let done = ((now - self.start) / self.minutes).clamp(0.0, 1.0) as f32;
        let (a, b, t) = match self.via {
            None => (self.from, self.to, done),
            Some(v) => {
                let (first, second) = (distance(self.from, v), distance(v, self.to));
                let gone = done * (first + second);
                if gone < first {
                    (self.from, v, gone / first)
                } else {
                    (v, self.to, (gone - first) / second.max(0.01))
                }
            }
        };
        let step = [b[0] - a[0], b[1] - a[1]];
        ([a[0] + step[0] * t, a[1] + step[1] * t], step)
    }
}

/// The stretch of river near the village, and where people cross it.
#[derive(Resource)]
struct River {
    line: Vec<[f32; 2]>,
    bridge: [f32; 2],
    /// Downstream at the village, unit length: the way the valley road leads.
    road: [f32; 2],
}

impl River {
    fn new(valley: &Valley) -> Self {
        let square = valley.square;
        let line: Vec<_> = valley
            .river
            .iter()
            .copied()
            .filter(|p| distance(*p, square) < RIVER_REACH_M)
            .collect();
        let near = (0..line.len())
            .min_by(|a, b| distance(line[*a], square).total_cmp(&distance(line[*b], square)));
        let (mut bridge, mut road) = (square, [1.0, 0.0]);
        if let Some(i) = near {
            bridge = line[i];
            let (a, b) = (line[i.saturating_sub(1)], line[(i + 1).min(line.len() - 1)]);
            let length = distance(a, b);
            if length > 0.0 {
                road = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
            }
        }
        Self { line, bridge, road }
    }

    fn crosses(&self, a: [f32; 2], b: [f32; 2]) -> bool {
        self.line
            .windows(2)
            .any(|s| segments_cross(a, b, s[0], s[1]))
    }
}

fn segments_cross(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> bool {
    let side = |p: [f32; 2], q: [f32; 2], r: [f32; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// A number in 0..1 that depends on nothing but its arguments.
fn jitter(id: u32, hour: i64, salt: u64) -> f32 {
    let mut x = (u64::from(id) << 40) ^ (hour as u64) << 8 ^ salt;
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

fn polar(centre: [f32; 2], angle: f32, radius: f32) -> [f32; 2] {
    [
        centre[0] + radius * angle.cos(),
        centre[1] + radius * angle.sin(),
    ]
}

fn toward(from: [f32; 2], to: [f32; 2]) -> [f32; 2] {
    [to[0] - from[0], to[1] - from[1]]
}

fn in_field(field: &Field, across: f32, along: f32) -> [f32; 2] {
    let (sin, cos) = field.angle.sin_cos();
    let (x, y) = (across * field.size[0], along * field.size[1]);
    [
        field.centre[0] + x * cos - y * sin,
        field.centre[1] + x * sin + y * cos,
    ]
}

/// The home plot of this person's household, or the square.
fn home_of(world: &World, valley: &Valley, person: &Person) -> [f32; 2] {
    world
        .household(person.household)
        .plot
        .and_then(|plot| valley.homes.get(plot as usize))
        .copied()
        .unwrap_or(valley.square)
}

/// Where a person is during `hour` (counted from the founding). Stable: the
/// same person, place and hour always give the same spot.
fn spot(valley: &Valley, person: &Person, home: [f32; 2], hour: i64) -> Spot {
    let id = person.id.0;
    let day = hour.div_euclid(DAY / HOUR);
    let around = |salt, h| jitter(id, h, salt) * TAU;
    // In front of the house, on the side that looks at the square.
    let outward = toward(home, valley.square);
    let front = outward[1].atan2(outward[0]);
    let yard = |spread: f32, near: f32, far: f32| {
        let angle = front + (jitter(id, day, 1) - 0.5) * spread;
        polar(home, angle, near + (far - near) * jitter(id, day, 2))
    };
    let outdoors = |at, facing| Spot {
        at,
        indoors: false,
        facing,
    };
    let beside = |centre: [f32; 2], near: f32, far: f32| {
        let angle = around(3, day);
        let at = polar(centre, angle, near + (far - near) * jitter(id, hour, 4));
        outdoors(at, toward(at, centre))
    };
    match person.place {
        Place::Home => {
            if matches!(person.activity, Activity::Sleeping | Activity::Eating) {
                Spot {
                    at: polar(home, front, 5.0),
                    indoors: true,
                    facing: outward,
                }
            } else {
                outdoors(yard(2.4, 7.0, 11.0), outward)
            }
        }
        Place::Fields => match valley.fields.get(id as usize % valley.fields.len().max(1)) {
            Some(field) => {
                let across = jitter(id, day, 5) * 0.8 - 0.4;
                let along = jitter(id, hour, 6) * 0.8 - 0.4;
                let at = in_field(field, across, along);
                outdoors(at, toward(at, in_field(field, across, 0.6)))
            }
            None => outdoors(yard(2.4, 7.0, 11.0), outward),
        },
        Place::Forest => {
            let sites = &valley.forest_sites;
            let site = sites.get(id as usize % sites.len().max(1));
            beside(*site.unwrap_or(&home), 6.0, 45.0)
        }
        Place::Workshop => {
            let shops = &valley.workshops;
            let shop = shops.get(id as usize % shops.len().max(1));
            beside(*shop.unwrap_or(&home), 8.0, 14.0)
        }
        Place::Square => {
            // Little knots of people around the well, new ones every hour.
            let knot = (jitter(id, hour, 7) * 14.0) as u32;
            let centre = polar(
                valley.square,
                knot as f32 * 2.4,
                8.0 + (knot % 3) as f32 * 7.0,
            );
            let at = polar(centre, around(8, hour), 1.6 + 1.8 * jitter(id, hour, 9));
            outdoors(at, toward(at, centre))
        }
    }
}

/// What a figure is doing on screen.
#[derive(Component)]
struct Figure {
    walk: Walk,
    goal: Spot,
    activity: Activity,
    weak: bool,
    size: f32,
    tool: Entity,
}

/// A figure walking out of the valley; no longer a resident.
#[derive(Component)]
struct Leaving(Walk);

#[derive(Component)]
struct Tool;

/// Entity of each resident, by person id.
#[derive(Resource, Default)]
struct Shown(Vec<Option<Entity>>);

const OCCUPATIONS: usize = 5;

fn slot(occupation: Occupation) -> usize {
    match occupation {
        Occupation::Child => 0,
        Occupation::Farmer => 1,
        Occupation::Woodcutter => 2,
        Occupation::Crafter => 3,
        Occupation::Elder => 4,
    }
}

#[derive(Resource)]
struct Looks {
    /// By [`slot`], then fed or hungry.
    bodies: [[Handle<Mesh>; 2]; OCCUPATIONS],
    /// By [`slot`]; only those who work ever show theirs.
    tools: [Handle<Mesh>; OCCUPATIONS],
    material: Handle<StandardMaterial>,
}

fn part(mesh: impl Into<Mesh>, at: Vec3, colour: Color) -> Mesh {
    let mesh: Mesh = mesh.into();
    let colour = colour.to_linear().to_f32_array();
    let colours = vec![colour; mesh.count_vertices()];
    mesh.translated_by(at)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours)
}

fn joined(mut parts: Vec<Mesh>) -> Mesh {
    let mut whole = parts.remove(0);
    for other in &parts {
        // All parts come from the same kind of builder, so attributes match.
        if let Err(error) = whole.merge(other) {
            error!("could not build a figure: {error}");
        }
    }
    whole
}

fn ball(radius: f32) -> Mesh {
    Sphere::new(radius).mesh().uv(10, 7)
}

fn body(occupation: Occupation, hungry: bool) -> Mesh {
    let tint = |r: f32, g: f32, b: f32| {
        let colour = Color::srgb(r, g, b);
        if hungry {
            colour.mix(&Color::srgb(0.78, 0.76, 0.72), 0.6)
        } else {
            colour
        }
    };
    let coat = match occupation {
        Occupation::Child => tint(0.55, 0.47, 0.32),
        Occupation::Farmer => tint(0.27, 0.34, 0.42),
        Occupation::Woodcutter => tint(0.41, 0.20, 0.15),
        Occupation::Crafter => tint(0.36, 0.31, 0.25),
        Occupation::Elder => tint(0.38, 0.38, 0.37),
    };
    let skin = tint(0.72, 0.53, 0.41);
    let dark = tint(0.17, 0.13, 0.10);
    let taper = |low: f32, high: f32, height: f32| {
        ConicalFrustum {
            radius_top: high,
            radius_bottom: low,
            height,
        }
        .mesh()
        .resolution(12)
        .build()
    };
    let mut parts = vec![
        part(taper(0.13, 0.15, 0.4), Vec3::Y * 0.2, dark),
        part(taper(0.25, 0.18, 0.62), Vec3::Y * 0.68, coat),
        part(taper(0.18, 0.21, 0.4), Vec3::Y * 1.18, coat),
        part(taper(0.21, 0.08, 0.1), Vec3::Y * 1.43, coat),
        part(ball(0.125), Vec3::Y * 1.58, skin),
    ];
    match occupation {
        // Straw hat, felt cap, leather apron, white hair.
        Occupation::Farmer => {
            let straw = tint(0.66, 0.55, 0.34);
            let brim = Cylinder::new(0.25, 0.02).mesh().resolution(14);
            parts.push(part(brim, Vec3::Y * 1.65, straw));
            parts.push(part(taper(0.13, 0.10, 0.12), Vec3::Y * 1.71, straw));
        }
        Occupation::Woodcutter => {
            parts.push(part(taper(0.135, 0.07, 0.16), Vec3::Y * 1.70, dark));
        }
        Occupation::Crafter => {
            let apron = Cuboid::new(0.30, 0.75, 0.04).mesh().build();
            let leather = tint(0.42, 0.29, 0.18);
            parts.push(part(apron, Vec3::new(0.0, 0.85, -0.23), leather));
        }
        Occupation::Elder => {
            let white = tint(0.72, 0.71, 0.68);
            parts.push(part(ball(0.13), Vec3::new(0.0, 1.61, 0.03), white));
        }
        Occupation::Child => {}
    }
    joined(parts)
}

/// Hoe, axe or hammer, held at the hand, which is the origin.
fn tool(occupation: Occupation) -> Mesh {
    let wood = Color::srgb(0.38, 0.29, 0.20);
    let steel = Color::srgb(0.32, 0.32, 0.33);
    let shaft = Cuboid::new(0.04, 1.4, 0.04).mesh().build();
    let head = match occupation {
        Occupation::Woodcutter => Vec3::new(0.05, 0.16, 0.24),
        Occupation::Crafter => Vec3::new(0.10, 0.10, 0.24),
        _ => Vec3::new(0.22, 0.04, 0.14),
    };
    joined(vec![
        part(shaft, Vec3::Y * 0.5, wood),
        part(
            Cuboid::from_size(head).mesh().build(),
            Vec3::new(0.0, 1.25, -0.12),
            steel,
        ),
    ])
}

fn setup(
    mut commands: Commands,
    timeline: Res<Timeline>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    const KINDS: [Occupation; OCCUPATIONS] = [
        Occupation::Child,
        Occupation::Farmer,
        Occupation::Woodcutter,
        Occupation::Crafter,
        Occupation::Elder,
    ];
    commands.insert_resource(Looks {
        bodies: KINDS.map(|k| [false, true].map(|hungry| meshes.add(body(k, hungry)))),
        tools: KINDS.map(|k| meshes.add(tool(k))),
        material: materials.add(StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.95,
            reflectance: 0.2,
            ..default()
        }),
    });
    commands.insert_resource(River::new(timeline.valley()));
}

/// Bring the figures into line with the sim: who is there, and where to.
fn follow(
    mut commands: Commands,
    timeline: Res<Timeline>,
    looks: Res<Looks>,
    river: Res<River>,
    mut shown: ResMut<Shown>,
    mut figures: Query<(&mut Figure, &mut Mesh3d), Without<Tool>>,
    mut tools: Query<&mut Mesh3d, With<Tool>>,
    mut started: Local<bool>,
) {
    let (world, valley) = (timeline.world(), timeline.valley());
    let tick: Tick = world.tick;
    let hour = tick.div_euclid(HOUR);
    // Walks date from the change of hour, however late the frame comes.
    let start = (hour * HOUR) as f64;
    shown.0.resize(world.people.len(), None);

    for &id in &world.residents {
        let person = world.person(id);
        let home = home_of(world, valley, person);
        let goal = spot(valley, person, home, hour);
        let kind = slot(person.occupation);
        let mesh = &looks.bodies[kind][usize::from(person.hungry.is_some())];
        let size = match person.occupation {
            Occupation::Child => CHILD_SIZE,
            Occupation::Elder => ELDER_SIZE,
            _ => 1.0,
        };
        let entity = shown.0[id.index()];
        if let Some(Ok((mut figure, mut worn))) = entity.map(|e| figures.get_mut(e)) {
            if goal.at != figure.goal.at {
                let (from, _) = figure.walk.at(start);
                figure.walk = Walk::new(&river, from, goal.at, start);
            }
            figure.goal = goal;
            figure.activity = person.activity;
            figure.weak = person.weak.is_some();
            figure.size = size;
            worn.set_if_neq(Mesh3d(mesh.clone()));
            if let Ok(mut held) = tools.get_mut(figure.tool) {
                held.set_if_neq(Mesh3d(looks.tools[kind].clone()));
            }
            continue;
        }
        // Newcomers come up the road; those already here are where they belong.
        let walk = if *started && person.age(tick) > 0 {
            let far = [
                goal.at[0] + river.road[0] * ROAD_M,
                goal.at[1] + river.road[1] * ROAD_M,
            ];
            Walk::new(&river, far, goal.at, start)
        } else {
            Walk::still(goal.at)
        };
        let tool = commands
            .spawn((
                Tool,
                Mesh3d(looks.tools[kind].clone()),
                MeshMaterial3d(looks.material.clone()),
                Visibility::Hidden,
            ))
            .id();
        let figure = Figure {
            walk,
            goal,
            activity: person.activity,
            weak: person.weak.is_some(),
            size,
            tool,
        };
        let entity = commands
            .spawn((
                PersonMark(id),
                figure,
                Mesh3d(mesh.clone()),
                MeshMaterial3d(looks.material.clone()),
                Transform::default(),
                Visibility::Hidden,
            ))
            .add_child(tool)
            .id();
        shown.0[id.index()] = Some(entity);
    }
    *started = true;

    for (index, entry) in shown.0.iter_mut().enumerate() {
        let person = &world.people[index];
        if person.is_resident() {
            continue;
        }
        let Some(entity) = entry.take() else { continue };
        match (person.status, figures.get(entity)) {
            (Status::Away { .. }, Ok((figure, _))) => {
                let (from, _) = figure.walk.at(start);
                let far = [
                    from[0] + river.road[0] * ROAD_M,
                    from[1] + river.road[1] * ROAD_M,
                ];
                let mut walk = Walk::new(&river, from, far, start);
                walk.minutes = LONGEST_WALK;
                commands
                    .entity(entity)
                    .remove::<(PersonMark, Figure)>()
                    .insert(Leaving(walk));
                commands.entity(figure.tool).insert(Visibility::Hidden);
            }
            _ => commands.entity(entity).despawn(),
        }
    }
}

/// How large figures are drawn at this camera distance; 0 means not at all.
fn scale_at(distance: f32) -> f32 {
    let grown = (distance / TRUE_SIZE_UP_TO).clamp(1.0, LARGEST_SCALE);
    let gone = ((distance - FADE.0) / (FADE.1 - FADE.0)).clamp(0.0, 1.0);
    grown * (1.0 - gone)
}

fn yaw(direction: [f32; 2]) -> f32 {
    (-direction[0]).atan2(direction[1])
}

/// Body posture: offset in valley metres, hop, forward lean, height factor,
/// heading, and the angle of a swung tool.
struct Pose {
    shift: [f32; 2],
    hop: f32,
    lean: f32,
    squat: f32,
    heading: f32,
    swing: Option<f32>,
}

fn pose(figure: &Figure, walking: Option<[f32; 2]>, clock: f32, id: u32) -> Pose {
    let phase = jitter(id, 0, 11) * TAU;
    let wave = |rate: f32| (clock * rate + phase).sin();
    let mut pose = Pose {
        shift: [0.0; 2],
        hop: 0.0,
        lean: if figure.weak { 0.4 } else { 0.0 },
        squat: 1.0,
        heading: yaw(figure.goal.facing),
        swing: None,
    };
    if let Some(step) = walking {
        let length = step[0].hypot(step[1]).max(0.01);
        let sway = wave(2.0) * 0.6;
        pose.shift = [-step[1] / length * sway, step[0] / length * sway];
        pose.hop = wave(9.0).abs() * 0.22;
        pose.lean += 0.12;
        pose.heading = yaw(step);
        return pose;
    }
    match figure.activity {
        Activity::Working => {
            // Raise slowly, strike fast.
            let stroke = wave(3.2).max(-0.6);
            pose.lean += 0.35 - 0.3 * stroke;
            pose.swing = Some(-0.7 - 0.9 * -stroke);
        }
        Activity::Resting | Activity::Sleeping | Activity::Eating => {
            pose.squat = 0.6;
            pose.lean -= 0.12;
        }
        Activity::Playing => {
            let turn = clock * 1.3 + phase;
            pose.shift = [turn.cos() * 2.2, turn.sin() * 2.2];
            pose.hop = wave(7.0).abs() * 0.55;
            pose.heading = yaw([-turn.sin(), turn.cos()]);
        }
        Activity::Socialising => {
            pose.heading += wave(0.9) * 0.35;
            pose.hop = wave(2.3).max(0.0) * 0.08;
        }
    }
    pose
}

fn animate(
    mut commands: Commands,
    timeline: Res<Timeline>,
    rig: Res<Rig>,
    time: Res<Time<Real>>,
    mut clock: Local<f32>,
    mut figures: Query<(&PersonMark, &Figure, &mut Transform, &mut Visibility), Without<Tool>>,
    mut leavers: Query<
        (Entity, &Leaving, &mut Transform, &mut Visibility),
        (Without<Figure>, Without<Tool>),
    >,
    mut tools: Query<(&mut Transform, &mut Visibility), With<Tool>>,
) {
    // Gestures run in real time, and stop with the world.
    if timeline.speed() > 0 {
        *clock += time.delta_secs().min(0.1);
    }
    let (now, valley) = (timeline.now(), timeline.valley());
    let scale = scale_at(rig.distance());
    let ground = |at| space::ground(valley, at) + Vec3::Y * LIFT;
    let visible = |yes: bool| {
        if yes && scale > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        }
    };

    for (mark, figure, mut transform, mut visibility) in &mut figures {
        let (at, step) = figure.walk.at(now);
        let walking = (!figure.walk.arrived(now)).then_some(step);
        let seen = walking.is_some() || !figure.goal.indoors;
        visibility.set_if_neq(visible(seen));
        let pose = pose(figure, walking, *clock, mark.0.0);
        let size = scale * figure.size;
        let mut feet = ground([at[0] + pose.shift[0], at[1] + pose.shift[1]]);
        feet.y += pose.hop * size;
        transform.set_if_neq(Transform {
            translation: feet,
            rotation: Quat::from_rotation_y(pose.heading) * Quat::from_rotation_x(-pose.lean),
            scale: Vec3::new(size, size * pose.squat, size),
        });
        if let Ok((mut held, mut shown)) = tools.get_mut(figure.tool) {
            shown.set_if_neq(visible(seen && pose.swing.is_some()));
            if let Some(swing) = pose.swing {
                held.set_if_neq(
                    Transform::from_xyz(0.42, 0.9, -0.2)
                        .with_rotation(Quat::from_rotation_x(swing)),
                );
            }
        }
    }

    for (entity, leaving, mut transform, mut visibility) in &mut leavers {
        if leaving.0.arrived(now) {
            commands.entity(entity).despawn();
            continue;
        }
        let (at, step) = leaving.0.at(now);
        visibility.set_if_neq(visible(true));
        transform.set_if_neq(
            Transform::from_translation(ground(at))
                .with_rotation(Quat::from_rotation_y(yaw(step)))
                .with_scale(Vec3::splat(scale)),
        );
    }
}

pub struct CrowdPlugin;

impl Plugin for CrowdPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Shown>()
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (follow.run_if(hour_passed), animate)
                    .chain()
                    .in_set(Phase::Show),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::world_at;
    use crate::camera::View;
    use bevy::asset::AssetPlugin;
    use kepler_sim::Sim;

    fn timeline(hour: i64) -> Timeline {
        Timeline::of(world_at(7, 0, [5, 1], hour, false))
    }

    fn spots(t: &Timeline, hour: i64) -> Vec<(PersonId, Spot)> {
        let (world, valley) = (t.world(), t.valley());
        world
            .residents
            .iter()
            .map(|&id| {
                let person = world.person(id);
                let home = home_of(world, valley, person);
                (id, spot(valley, person, home, hour))
            })
            .collect()
    }

    #[test]
    fn targets_are_stable_for_a_person_and_an_hour() {
        let (a, b) = (timeline(10), timeline(10));
        assert_eq!(spots(&a, 2890), spots(&b, 2890));
    }

    #[test]
    fn whoever_is_in_the_fields_stands_inside_one() {
        let mut checked = 0;
        for hour in [9, 10, 11, 15, 16] {
            let t = timeline(hour);
            let tick = t.world().tick;
            for (id, spot) in spots(&t, tick / HOUR) {
                if t.world().person(id).place != Place::Fields {
                    continue;
                }
                checked += 1;
                let inside = t.valley().fields.iter().any(|f| {
                    let (sin, cos) = f.angle.sin_cos();
                    let [dx, dy] = toward(f.centre, spot.at);
                    (dx * cos + dy * sin).abs() <= f.size[0] / 2.0
                        && (dy * cos - dx * sin).abs() <= f.size[1] / 2.0
                });
                assert!(inside, "{id} at {:?}", spot.at);
            }
        }
        assert!(checked > 50, "only {checked} field workers seen");
    }

    #[test]
    fn any_walk_arrives_within_half_a_sim_hour() {
        let river = River::new(timeline(10).valley());
        for metres in [1.0, 100.0, 1_500.0, 30_000.0] {
            let walk = Walk::new(&river, [0.0, 0.0], [metres, 0.0], 600.0);
            assert_eq!(walk.at(600.0 + LONGEST_WALK).0, [metres, 0.0]);
        }
    }

    #[test]
    fn a_walk_across_the_river_goes_over_the_bridge() {
        let t = timeline(10);
        let river = River::new(t.valley());
        let across = [-river.road[1] * 250.0, river.road[0] * 250.0];
        let b = river.bridge;
        // A little downstream, so as not to pass exactly through a river point.
        let c = [b[0] + river.road[0] * 40.0, b[1] + river.road[1] * 40.0];
        let (from, to) = (
            [c[0] + across[0], c[1] + across[1]],
            [c[0] - across[0], c[1] - across[1]],
        );
        assert_eq!(Walk::new(&river, from, to, 0.0).via, Some(b));
        assert_eq!(Walk::new(&river, from, from, 0.0).via, None);
    }

    fn app(speed: u32) -> App {
        let mut timeline = Timeline::of(Sim::new(7));
        timeline.set_speed(speed);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), CrowdPlugin))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .insert_resource(timeline)
            .insert_resource(Rig::at(View::VILLAGE));
        app
    }

    fn places(app: &mut App) -> Vec<(u32, Vec3)> {
        let mut all: Vec<_> = app
            .world_mut()
            .query::<(&PersonMark, &Transform)>()
            .iter(app.world())
            .map(|(m, t)| (m.0.0, t.translation))
            .collect();
        all.sort_by_key(|p| p.0);
        all
    }

    fn pass(app: &mut App, ticks: Tick) {
        app.world_mut().resource_mut::<Timeline>().skip(ticks);
        app.update();
    }

    #[test]
    fn one_figure_per_resident_and_pause_freezes_them() {
        let mut app = app(0);
        app.update();
        let residents = app.world().resource::<Timeline>().world().residents.len();
        assert_eq!(places(&mut app).len(), residents);
        // To the middle of the morning walk, then let real time pass.
        pass(&mut app, 8 * HOUR);
        let before = places(&mut app);
        for _ in 0..5 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.update();
        }
        assert_eq!(places(&mut app), before);
        // Whoever stays keeps the same entity through a month.
        let entities = |app: &mut App| -> std::collections::BTreeMap<PersonId, Entity> {
            let world = app.world_mut();
            let mut marks = world.query::<(&PersonMark, Entity)>();
            marks.iter(world).map(|(m, e)| (m.0, e)).collect()
        };
        let first = entities(&mut app);
        for _ in 0..30 {
            pass(&mut app, DAY);
        }
        let residents = app.world().resource::<Timeline>().world().residents.len();
        assert_eq!(places(&mut app).len(), residents);
        let last = entities(&mut app);
        let stayed = first.iter().filter(|(id, _)| last.contains_key(id));
        assert!(stayed.clone().count() > residents / 2);
        for (id, entity) in stayed {
            assert_eq!(last[id], *entity);
        }
    }
}
