//! Crowd: every resident as a person who follows the sim's routine.
//!
//! One entity per resident, marked [`PersonMark`], spawned and removed as
//! `world.residents` changes. Sex, age and occupation choose the body, clothes
//! and tool from [`crate::figures`]; the id chooses build, dyes and hair, so
//! that somebody always looks the same. The hungry are pale and thin, the weak
//! walk stooped or sit. Where somebody stands
//! follows from `place`, `activity`, their id and the hour, never from chance.
//! A change of target is a walk in sim time of at most half a sim hour, over
//! one bridge point if the straight line would cross the river. The motion tells
//! what they do: farmers hoe, woodcutters chop, crafters hammer, resting people
//! sit, children run about, people on the square talk in small knots. Whoever
//! sleeps or eats at home is indoors and not drawn.
//!
//! Whoever takes the road to another land is handed over to [`crate::road`],
//! which also shows newcomers until they reach the square; from there they walk
//! home. Who goes beyond the map walks off down the river.
//!
//! The sim records what was done in the hour that just ended, so the picture
//! runs up to an hour behind. Exact spots and footpaths are decoration, and so
//! is how fast legs move: an hour of the sim passes in a minute.

mod company;
mod devotion;

use std::collections::{BTreeMap, BTreeSet};

use std::f32::consts::TAU;

use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::NoAutoAabb;
use bevy::mesh::MeshTag;
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;
use kepler_sim::clock::{DAY, HOUR, Tick};
use kepler_sim::events::EventKind;
use kepler_sim::homeland::Homeland;
use kepler_sim::people::{Activity, Occupation, Person, Place, Sex, Status};
use kepler_sim::valley::{Field, Valley};
use kepler_sim::{PersonId, World};

use crate::bridge::{Phase, Timeline, hour_passed};
use crate::camera::Rig;
use crate::figures::{Body, Clip, Dress, Figures, Moment, Row, row};
use crate::moving::{ArriveSet, Leave, OfLand, Visited, forget, on_arrival};
use crate::settlement::projects::{self, ReadVillage, Task, Village, Yard};
use crate::settlement::shrines::{self, Sanctuaries, Station};
use crate::space;
pub(crate) use devotion::Posture;

/// Metres walked per sim minute when there is time to spare.
const WALK_PACE: f32 = 8.0;
/// Longest any walk takes, sim minutes; far goals are walked faster.
const LONGEST_WALK: f64 = 30.0;
/// Families come and go along this much of the valley road, metres.
const ROAD_M: f32 = 400.0;
/// River further from the square than this is never in anybody's way, metres.
const RIVER_REACH_M: f32 = 8_000.0;
/// Fishers go no further than this from the square, metres.
const SHORE_REACH_M: f32 = 1_200.0;
/// From the middle of the river to dry ground, metres.
const BANK_M: f32 = 40.0;

/// Camera distance up to which people have their true size; beyond it they grow
/// a little, so that they do not drown in the grass.
const TRUE_SIZE_UP_TO: f32 = 160.0;
const LARGEST_SCALE: f32 = 1.5;
/// Nobody can be made out beyond this distance, metres.
const SEEN_UP_TO: f32 = 1_800.0;
/// Height above the ground, so that ridges and paving do not cut feet.
const LIFT: f32 = 0.02;

/// Fastest legs, rounds per second. Beyond it feet slide rather than whirl.
const CADENCE: f32 = 1.9;
/// From one motion to the next.
const CROSSFADE_S: f32 = 0.35;
/// How fast people turn, per second.
const TURNING: f32 = 7.0;
/// A grown woman's or man's height varies by this share either way.
const TALLER: f32 = 0.055;
const STOUTER: f32 = 0.07;
/// Age at which the script's boy and girl have their size.
const PORTRAIT_AGE: f32 = 10.0;
/// Hair turns grey from about here.
const MIDDLE_AGED: i32 = 45;
/// Children at play run round a circle of this radius, metres, at this many
/// radians per second.
const GAME: (f32, f32) = (2.0, 1.3);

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
    /// The motion of the work done there, where the place says more than the
    /// trade.
    work: Option<Clip>,
}

/// What the village's works ask of its people.
#[derive(Clone, Default)]
struct Needs {
    task: Option<Task>,
    forge: Option<Yard>,
    /// Who is at a shrine or a feast, and where.
    gathered: BTreeMap<PersonId, Station>,
}

impl Needs {
    fn of(valley: &Valley, village: &Village) -> Self {
        Self {
            task: projects::task(valley, &village.works),
            forge: projects::forge(valley, &village.works),
            gathered: BTreeMap::new(),
        }
    }
}

/// People a front end has gathered in one place, where they stand instead of
/// where the hour would have them. Who stands where is up to who fills it.
#[derive(Resource, Default)]
pub(crate) struct Gathering(pub Option<Circle>);

#[derive(Clone, PartialEq)]
pub(crate) struct Circle {
    pub middle: [f32; 2],
    /// The way it is looked at, of unit length.
    pub ahead: [f32; 2],
    /// Where each stands and which way they face.
    pub stands: BTreeMap<PersonId, ([f32; 2], [f32; 2])>,
    /// What those do who do not simply stand.
    pub poses: BTreeMap<PersonId, Clip>,
}

impl Circle {
    /// What somebody of the gathering does, `None` for who is not of it.
    fn pose(&self, id: PersonId) -> Option<Clip> {
        let there = self.stands.contains_key(&id);
        there.then(|| self.poses.get(&id).copied().unwrap_or(Clip::Stand))
    }
}

/// Nobody who is not of the gathering is seen this near its middle, metres.
const APART_FROM_THEM_M: f32 = 25.0;

/// Put the gathered where they stand. Whether somebody was moved or put out of
/// sight by it.
fn gather(circle: &Circle, id: PersonId, goal: &mut Spot) -> bool {
    if let Some(&(at, facing)) = circle.stands.get(&id) {
        *goal = Spot {
            at,
            facing,
            indoors: false,
            work: None,
        };
        true
    } else if distance(goal.at, circle.middle) < APART_FROM_THEM_M {
        goal.indoors = true;
        true
    } else {
        false
    }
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
fn spot(valley: &Valley, needs: &Needs, person: &Person, home: [f32; 2], hour: i64) -> Spot {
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
        work: None,
    };
    let working = |at, facing, work| Spot {
        work: Some(work),
        ..outdoors(at, facing)
    };
    if let Some(&(at, facing)) = needs.gathered.get(&person.id) {
        return outdoors(at, facing);
    }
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
                    work: None,
                }
            } else {
                outdoors(yard(2.4, 7.0, 11.0), outward)
            }
        }
        Place::Shore => {
            let banks: Vec<_> = valley
                .river
                .iter()
                .zip(valley.river.iter().skip(1))
                .filter(|(p, _)| distance(**p, valley.square) < SHORE_REACH_M)
                .collect();
            match banks.get((jitter(id, day, 13) * banks.len() as f32) as usize) {
                Some(&(a, b)) => {
                    let (along, t) = (toward(*a, *b), jitter(id, hour, 14));
                    let water = [a[0] + along[0] * t, a[1] + along[1] * t];
                    // On the village's side, with their eyes on the water.
                    let mut across = [-along[1], along[0]];
                    let side = toward(water, valley.square);
                    if across[0] * side[0] + across[1] * side[1] < 0.0 {
                        across = across.map(|v| -v);
                    }
                    let at = polar(
                        water,
                        across[1].atan2(across[0]),
                        BANK_M + 6.0 * jitter(id, hour, 15),
                    );
                    outdoors(at, toward(at, water))
                }
                None => outdoors(yard(2.4, 7.0, 11.0), outward),
            }
        }
        // No pasture is drawn yet; the open fields are the nearest thing.
        Place::Fields | Place::Pasture => {
            match valley.fields.get(id as usize % valley.fields.len().max(1)) {
                Some(field) => {
                    let across = jitter(id, day, 5) * 0.8 - 0.4;
                    let along = jitter(id, hour, 6) * 0.8 - 0.4;
                    let at = in_field(field, across, along);
                    outdoors(at, toward(at, in_field(field, across, 0.6)))
                }
                None => outdoors(yard(2.4, 7.0, 11.0), outward),
            }
        }
        Place::Forest => {
            let sites = &valley.forest_sites;
            let site = sites.get(id as usize % sites.len().max(1));
            beside(*site.unwrap_or(&home), 6.0, 45.0)
        }
        Place::Site if needs.task.is_some() => {
            let tool = [Clip::Hammer, Clip::Chop, Clip::Hoe];
            match needs.task {
                Some(Task::Build(yard)) => {
                    // Each to their own stretch of it, for the day.
                    let (at, facing) = yard.spot(valley, jitter(id, day, 20));
                    working(at, facing, tool[(id % 3) as usize % 2])
                }
                Some(Task::Clear(field)) => {
                    let across = jitter(id, day, 21) * 0.8 - 0.4;
                    let along = jitter(id, hour, 22) * 0.3 + jitter(id, day, 23) * 0.5 - 0.4;
                    let at = in_field(&field, across, along);
                    let facing = toward(at, in_field(&field, across, 0.6));
                    working(at, facing, tool[1 + (id % 2) as usize])
                }
                None => outdoors(yard(2.4, 7.0, 11.0), outward),
            }
        }
        Place::Workshop | Place::Site => {
            let shops = &valley.workshops;
            let shop = projects::workshop_of(person.id.index(), shops.len(), needs.forge.is_some());
            match (shop, needs.forge) {
                (None, Some(forge)) => {
                    let (at, facing) = forge.spot(valley, jitter(id, hour, 24));
                    working(at, facing, Clip::Hammer)
                }
                (shop, _) => {
                    let shop = shop.and_then(|s| shops.get(s));
                    beside(*shop.unwrap_or(&home), 8.0, 14.0)
                }
            }
        }
        // A shrine that is not there yet leaves the square.
        Place::Square | Place::Shrine(_) => {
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
    posture: Posture,
    occupation: Occupation,
    weak: bool,
    dress: Dress,
    /// Width and height against the figure's own.
    size: Vec2,
    tool: Entity,
    /// Stands in a gathering.
    met: Option<Clip>,
}

/// The motion on screen, which belongs to the picture and not to the sim.
#[derive(Component)]
pub(crate) struct Motion {
    moment: Moment,
    /// Last frame's, for motion blur and antialiasing.
    shown: Moment,
    at: Option<[f32; 2]>,
    /// Where on their circle somebody at play is, radians.
    round: f32,
}

impl Motion {
    pub(crate) fn new(id: PersonId) -> Self {
        let moment = Moment::new(Clip::Stand, jitter(id.0, 0, 11));
        Self {
            moment,
            shown: moment,
            at: None,
            round: jitter(id.0, 0, 12) * TAU,
        }
    }

    /// Go on for `dt` seconds with this clip, having walked so many metres of
    /// a figure of true size.
    fn step(&mut self, clip: Clip, metres: f32, dt: f32) {
        self.shown = self.moment;
        let m = &mut self.moment;
        if m.clip != clip && dt == 0.0 {
            // Time was skipped, or somebody just appeared: nothing to blend.
            *m = Moment::new(clip, m.phase);
        } else if m.clip != clip {
            *m = Moment {
                clip,
                phase: m.phase,
                from: m.clip,
                from_phase: m.phase,
                mix: 0.0,
            };
        }
        m.mix = (m.mix + dt / CROSSFADE_S).min(1.0);
        let rounds = match clip.stride() {
            Some(stride) => (metres / stride).min(CADENCE * dt),
            None => dt / clip.seconds(),
        };
        m.phase = (m.phase + rounds).fract();
        if clip == Clip::Play {
            self.round = (self.round + GAME.1 * dt) % TAU;
        }
    }
}

/// A figure walking out of the valley; no longer a resident.
#[derive(Component)]
struct Leaving {
    id: PersonId,
    walk: Walk,
    dress: Dress,
    size: Vec2,
}

#[derive(Component)]
struct Tool;

/// Entity of each resident, by person id.
#[derive(Resource, Default)]
struct Shown(Vec<Option<Entity>>);

/// The rows of everybody on screen this frame, by their `MeshTag`. The crowd
/// starts them afresh; [`Guests`] add theirs before they are handed over.
#[derive(Resource, Default)]
pub(crate) struct Rows(pub Vec<Row>);

/// Systems that draw figures of their own, in `Phase::Show`.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Guests;

/// Which body, by who somebody is.
fn body(person: &Person, age: i32) -> Body {
    let man = person.sex == Sex::Male;
    match person.occupation {
        Occupation::Child if man => Body::Boy,
        Occupation::Child => Body::Girl,
        Occupation::Elder if man => Body::Grandfather,
        Occupation::Elder => Body::Grandmother,
        // Who lives off herds and nets wears what farmers wear, hunters what
        // woodcutters do.
        Occupation::Farmer | Occupation::Herder | Occupation::Fisher if man => Body::Farmer,
        Occupation::Woodcutter | Occupation::Hunter if man => Body::Woodcutter,
        Occupation::Crafter if man => Body::Crafter,
        Occupation::Crafter => Body::Weaver,
        _ if age < 28 => Body::Maid,
        _ => Body::Farmwife,
    }
}

type Dyes = &'static [[f32; 3]];

/// What a people can dye and how their hair grows: coats, skirts and breeches,
/// hats with bands and head cloths, hair.
fn dyes(homeland: Homeland) -> [Dyes; 4] {
    const FAIR: Dyes = &[
        [0.17, 0.12, 0.09],
        [0.28, 0.20, 0.13],
        [0.40, 0.29, 0.18],
        [0.50, 0.40, 0.26],
        [0.33, 0.18, 0.10],
    ];
    match homeland {
        // Walnut, madder, woad, weld, and the grey and brown of undyed wool.
        Homeland::Valley => {
            const COATS: Dyes = &[
                [0.36, 0.27, 0.19],
                [0.27, 0.23, 0.20],
                [0.44, 0.38, 0.30],
                [0.36, 0.22, 0.18],
                [0.25, 0.28, 0.31],
                [0.34, 0.32, 0.23],
                [0.45, 0.43, 0.39],
                [0.21, 0.19, 0.18],
            ];
            const LOWERS: Dyes = &[
                [0.29, 0.25, 0.21],
                [0.26, 0.29, 0.33],
                [0.42, 0.37, 0.30],
                [0.33, 0.21, 0.18],
                [0.33, 0.33, 0.31],
                [0.22, 0.20, 0.18],
            ];
            [COATS, LOWERS, COATS, FAIR]
        }
        // Bleached and sand-coloured robes, some in indigo or ochre.
        Homeland::Desert => [
            &[
                [0.68, 0.64, 0.56],
                [0.60, 0.53, 0.43],
                [0.17, 0.22, 0.36],
                [0.52, 0.42, 0.29],
                [0.64, 0.60, 0.53],
                [0.23, 0.29, 0.40],
                [0.47, 0.31, 0.20],
            ],
            &[
                [0.35, 0.24, 0.18],
                [0.20, 0.24, 0.34],
                [0.48, 0.36, 0.22],
                [0.28, 0.23, 0.20],
            ],
            &[
                [0.70, 0.67, 0.60],
                [0.13, 0.17, 0.32],
                [0.56, 0.37, 0.17],
                [0.62, 0.56, 0.46],
                [0.42, 0.17, 0.13],
                [0.20, 0.27, 0.42],
            ],
            &[[0.09, 0.07, 0.06], [0.12, 0.09, 0.07], [0.17, 0.12, 0.09]],
        ],
        // Dark wool over white linen, with bands of madder red.
        Homeland::Woods => [
            &[
                [0.18, 0.22, 0.17],
                [0.22, 0.18, 0.15],
                [0.17, 0.20, 0.27],
                [0.38, 0.15, 0.12],
                [0.28, 0.25, 0.20],
            ],
            &[
                [0.26, 0.22, 0.18],
                [0.33, 0.31, 0.27],
                [0.20, 0.23, 0.20],
                [0.24, 0.20, 0.18],
            ],
            &[
                [0.52, 0.12, 0.10],
                [0.46, 0.15, 0.10],
                [0.56, 0.17, 0.11],
                [0.60, 0.55, 0.45],
                [0.42, 0.11, 0.12],
            ],
            &[
                [0.40, 0.29, 0.18],
                [0.55, 0.45, 0.30],
                [0.60, 0.51, 0.36],
                [0.30, 0.21, 0.14],
                [0.42, 0.22, 0.12],
            ],
        ],
        // Heavy blue and brown wool, with bands of red and yellow.
        Homeland::Snow => [
            &[
                [0.13, 0.19, 0.34],
                [0.16, 0.22, 0.36],
                [0.24, 0.20, 0.17],
                [0.11, 0.15, 0.26],
                [0.33, 0.30, 0.26],
                [0.38, 0.14, 0.12],
            ],
            &[
                [0.22, 0.19, 0.17],
                [0.14, 0.17, 0.26],
                [0.36, 0.33, 0.29],
                [0.36, 0.15, 0.12],
            ],
            &[
                [0.60, 0.12, 0.09],
                [0.65, 0.45, 0.12],
                [0.55, 0.13, 0.10],
                [0.62, 0.36, 0.11],
            ],
            &[
                [0.12, 0.09, 0.07],
                [0.20, 0.14, 0.10],
                [0.34, 0.25, 0.16],
                [0.50, 0.40, 0.27],
            ],
        ],
    }
}

/// Somebody who walks with a caravan. The sim counts no drivers one by one, so
/// their looks follow from the journey.
pub(crate) fn driver(seed: u32, homeland: Homeland) -> (Dress, Vec2) {
    const BODIES: [Body; 6] = [
        Body::Farmer,
        Body::Woodcutter,
        Body::Farmer,
        Body::Crafter,
        Body::Farmwife,
        Body::Woodcutter,
    ];
    let [coats, lowers, hats, hairs] = dyes(homeland);
    let pick = |colours: Dyes, salt| {
        let at = (jitter(seed, 1, salt) * colours.len() as f32) as usize;
        let [r, g, b] = colours[at.min(colours.len() - 1)];
        Color::srgb(r, g, b)
    };
    let dress = Dress {
        body: BODIES[(jitter(seed, 1, 40) * BODIES.len() as f32) as usize % BODIES.len()],
        coat: pick(coats, 20),
        lower: pick(lowers, 22),
        hat: pick(hats, 28),
        hair: pick(hairs, 24),
        pale: 0.0,
    };
    let height = 1.0 + TALLER * (jitter(seed, 1, 30) * 2.0 - 1.0);
    (dress, Vec2::new(height, height))
}

/// The same person always wears the same. `who` is their number in the land they
/// are from, which they keep wherever they move.
pub(crate) fn dress(person: &Person, who: u32, age: i32, homeland: Homeland) -> Dress {
    let [coats, lowers, hats, hairs] = dyes(homeland);
    let id = who;
    let pick = |colours: Dyes, salt| {
        let at = (jitter(id, 0, salt) * colours.len() as f32) as usize;
        let [r, g, b] = colours[at.min(colours.len() - 1)];
        // No two vats of dye come out alike.
        let vat = 0.85 + 0.3 * jitter(id, 0, salt + 1);
        Color::srgb(r * vat, g * vat, b * vat)
    };
    let grey = ((age - MIDDLE_AGED) as f32 / 25.0 + jitter(id, 0, 26) * 0.4 - 0.2).clamp(0.0, 1.0);
    Dress {
        body: body(person, age),
        coat: pick(coats, 20),
        lower: pick(lowers, 22),
        hat: pick(hats, 28),
        hair: pick(hairs, 24).mix(&Color::srgb(0.66, 0.65, 0.62), grey),
        pale: match (person.hungry.is_some(), person.weak.is_some()) {
            (_, true) => 1.0,
            (true, false) => 0.6,
            _ => 0.0,
        },
    }
}

/// Width and height against the body's own.
pub(crate) fn build(person: &Person, who: u32, age: i32) -> Vec2 {
    let vary = |salt| jitter(who, 0, salt) * 2.0 - 1.0;
    let mut height = 1.0 + TALLER * vary(30);
    if person.occupation == Occupation::Child {
        // From a metre short of the portrait's size to a little above it.
        height *= (0.50 + 0.50 * age as f32 / PORTRAIT_AGE).clamp(0.55, 1.15);
    }
    let thin = if person.hungry.is_some() { 0.90 } else { 1.0 };
    Vec2::new(height * thin * (1.0 + STOUTER * vary(31)), height)
}

/// What the motion shows of what somebody does.
fn clip(figure: &Figure, walking: bool, id: PersonId) -> Clip {
    let child = figure.occupation == Occupation::Child;
    if walking {
        return match (figure.weak, child) {
            (true, _) => Clip::Weak,
            (false, true) => Clip::Run,
            (false, false) => Clip::Walk,
        };
    }
    if let Some(pose) = figure.met {
        return if figure.weak { Clip::Sit } else { pose };
    }
    if let Some(work) = figure.goal.work
        && figure.activity == Activity::Working
        && !figure.weak
        && !child
    {
        return work;
    }
    match (figure.activity, figure.occupation) {
        (Activity::Working, Occupation::Farmer) => Clip::Hoe,
        (Activity::Working, Occupation::Woodcutter) => Clip::Chop,
        (Activity::Working, Occupation::Crafter) => Clip::Hammer,
        (Activity::Playing, _) if !figure.weak => Clip::Play,
        // Prayer is said on one's feet.
        (Activity::Praying, _) if !figure.weak => Clip::Stand,
        // Whoever is weak sits down wherever others would stand about.
        (Activity::Socialising | Activity::Working, _) if !figure.weak => {
            if jitter(id.0, 0, 32) < 0.6 {
                Clip::Talk
            } else {
                Clip::Stand
            }
        }
        _ => Clip::Sit,
    }
}

fn setup(mut commands: Commands, timeline: Res<Timeline>) {
    commands.insert_resource(River::new(timeline.valley()));
}

/// Large enough for any motion, so that nobody vanishes at the edge of the view.
pub(crate) fn reach() -> (Aabb, NoAutoAabb) {
    let bounds = Aabb {
        center: Vec3::new(0.0, 1.0, -0.3).into(),
        half_extents: Vec3::new(1.0, 1.3, 1.5).into(),
    };
    (bounds, NoAutoAabb)
}

/// Bring the figures into line with the sim: who is there, and where to.
fn follow(
    mut commands: Commands,
    timeline: Res<Timeline>,
    figures: Res<Figures>,
    river: Res<River>,
    village: Res<Village>,
    sanctuaries: Option<Res<Sanctuaries>>,
    gathering: Option<Res<Gathering>>,
    mut shown: ResMut<Shown>,
    mut people: Query<&mut Figure>,
    leavers: Query<(Entity, &Leaving)>,
    mut started: Local<Visited<bool>>,
) {
    let (world, valley) = (timeline.world(), timeline.valley());
    let tick: Tick = world.tick;
    let hour = tick.div_euclid(HOUR);
    // Walks date from the change of hour, however late the frame comes.
    let start = (hour * HOUR) as f64;
    shown.0.resize(world.people.len(), None);
    let started = started.of(&timeline);
    let mut needs = Needs::of(valley, &village);
    if let Some(sanctuaries) = &sanctuaries {
        let shrine = shrines::building_site(valley, &village.works, sanctuaries);
        needs.task = shrine.or(needs.task);
        needs.gathered = shrines::gathering(world, valley, sanctuaries);
    }

    let mut goals = BTreeMap::new();
    let mut postures = BTreeMap::new();
    let mut free = BTreeSet::new();
    for &id in &world.residents {
        let person = world.person(id);
        let home = home_of(world, valley, person);
        let mut goal = spot(valley, &needs, person, home, hour);
        if person.activity == Activity::Praying {
            let posture = devotion::pray(world, valley, person, &mut goal);
            postures.insert(id, posture);
        }
        let idle = matches!(
            person.activity,
            Activity::Socialising | Activity::Playing | Activity::Resting
        );
        if idle && !goal.indoors && !needs.gathered.contains_key(&id) {
            free.insert(id);
        }
        goals.insert(id, goal);
    }
    company::keep(world, &free, &mut goals);
    let circle = gathering.as_ref().and_then(|g| g.0.as_ref());
    let mut placed = BTreeSet::new();
    if let Some(circle) = circle {
        for (id, goal) in &mut goals {
            if gather(circle, *id, goal) {
                placed.insert(*id);
            }
        }
    }

    for &id in &world.residents {
        let person = world.person(id);
        let goal = goals[&id];
        let age = person.age(tick);
        let who = timeline.identity(id).id.0;
        let (dress, size) = (
            dress(person, who, age, world.homeland),
            build(person, who, age),
        );
        let activity = person.activity;
        let posture = postures.get(&id).copied().unwrap_or_default();
        let entity = shown.0[id.index()];
        if let Some(Ok(mut figure)) = entity.map(|e| people.get_mut(e)) {
            if placed.contains(&id) {
                // Time stands still: nobody could walk there.
                figure.walk = Walk::still(goal.at);
            } else if goal.at != figure.goal.at {
                let (from, _) = figure.walk.at(start);
                figure.walk = Walk::new(&river, from, goal.at, start);
            }
            figure.met = circle.and_then(|c| c.pose(id));
            figure.goal = goal;
            figure.activity = activity;
            figure.posture = posture;
            figure.weak = person.weak.is_some();
            figure.occupation = person.occupation;
            figure.dress = dress;
            figure.size = size;
            continue;
        }
        // Back before they were out of sight.
        for (leaver, _) in leavers.iter().filter(|(_, l)| l.id == id) {
            commands.entity(leaver).despawn();
        }
        // Newcomers come up the road; those already here are where they belong.
        let by_track = world
            .events
            .get(person.origin)
            .is_some_and(|e| matches!(e.kind, EventKind::Settled { .. }));
        let walk = if placed.contains(&id) {
            Walk::still(goal.at)
        } else if *started && by_track {
            // The road has brought them as far as the square.
            Walk::new(&river, valley.square, goal.at, start)
        } else if *started && person.age(tick) > 0 {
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
                Mesh3d(figures.props[0].clone()),
                MeshMaterial3d(figures.material.clone()),
                MeshTag::default(),
                Transform::default(),
                Visibility::Hidden,
                reach(),
            ))
            .id();
        let figure = Figure {
            walk,
            goal,
            activity,
            posture,
            occupation: person.occupation,
            weak: person.weak.is_some(),
            dress,
            size,
            tool,
            met: circle.and_then(|c| c.pose(id)),
        };
        let entity = commands
            .spawn((
                PersonMark(id),
                OfLand::of(&timeline),
                figure,
                Motion::new(id),
                Mesh3d(figures.mesh(dress.body, 0.0).clone()),
                MeshMaterial3d(figures.material.clone()),
                MeshTag::default(),
                Transform::default(),
                Visibility::Hidden,
                reach(),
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
        // Who moved to another land is on the track there, or out of sight.
        match (person.status, people.get(entity)) {
            (Status::Away { .. }, Ok(figure)) => {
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
                    .insert(Leaving {
                        id: PersonId(index as u32),
                        walk,
                        dress: figure.dress,
                        size: figure.size,
                    });
                commands.entity(figure.tool).insert(Visibility::Hidden);
            }
            _ => commands.entity(entity).despawn(),
        }
    }
}

/// How large people are drawn at this camera distance; 0 means not at all.
pub(crate) fn scale_at(distance: f32) -> f32 {
    if distance > SEEN_UP_TO {
        return 0.0;
    }
    (distance / TRUE_SIZE_UP_TO).clamp(1.0, LARGEST_SCALE)
}

pub(crate) fn yaw(direction: [f32; 2]) -> f32 {
    (-direction[0]).atan2(direction[1])
}

pub(crate) type Shape = (
    &'static mut Motion,
    &'static mut Transform,
    &'static mut Visibility,
    &'static mut Mesh3d,
    &'static mut MeshTag,
);

/// One person on screen this frame.
pub(crate) struct Scene<'a> {
    pub figures: &'a Figures,
    pub timeline: &'a Timeline,
    pub eye: Option<Vec3>,
    /// Camera distance for when there is no camera, as in tests.
    pub distance: f32,
    pub dt: f32,
    pub rows: &'a mut Vec<Row>,
}

/// Where and how somebody is shown.
pub(crate) struct Pose<'a> {
    pub at: [f32; 2],
    pub heading: f32,
    pub clip: Clip,
    pub dress: &'a Dress,
    pub size: Vec2,
    pub seen: bool,
    pub posture: Posture,
}

impl Scene<'_> {
    /// Returns the row of this person.
    pub(crate) fn place(
        &mut self,
        pose: &Pose,
        (mut motion, mut transform, mut visibility, mut mesh, mut tag): (
            Mut<Motion>,
            Mut<Transform>,
            Mut<Visibility>,
            Mut<Mesh3d>,
            Mut<MeshTag>,
        ),
    ) -> MeshTag {
        let feet = space::ground(self.timeline.valley(), pose.at) + Vec3::Y * LIFT;
        let away = self.eye.map_or(self.distance, |eye| eye.distance(feet));
        let scale = scale_at(away);
        let metres = motion.at.map_or(0.0, |last| distance(last, pose.at));
        let fresh = motion.at.is_none();
        // A pause freezes everybody, even while the camera moves.
        if self.dt > 0.0 || fresh || motion.moment.clip != pose.clip {
            let dt = if fresh { 0.0 } else { self.dt };
            motion.step(pose.clip, metres / (scale.max(1.0) * pose.size.y), dt);
            motion.at = Some(pose.at);
        } else if motion.shown != motion.moment {
            motion.shown = motion.moment;
        }
        let (low, lean) = pose.posture.low_and_lean();
        let wanted = Quat::from_rotation_y(pose.heading) * Quat::from_rotation_x(-lean);
        let rotation = if fresh || self.dt == 0.0 {
            wanted
        } else {
            let turn = 1.0 - (-TURNING * self.dt).exp();
            transform.rotation.slerp(wanted, turn)
        };
        transform.set_if_neq(Transform {
            translation: feet - Vec3::Y * low * scale.max(1.0),
            rotation,
            scale: Vec3::new(pose.size.x, pose.size.y, pose.size.x) * scale.max(1.0),
        });
        visibility.set_if_neq(if pose.seen && scale > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        mesh.set_if_neq(Mesh3d(self.figures.mesh(pose.dress.body, away).clone()));
        let number = MeshTag::new(self.rows.len() as u32);
        tag.set_if_neq(number.clone());
        self.rows
            .push(row(pose.dress, &motion.moment, &motion.shown));
        number
    }
}

fn animate(
    mut commands: Commands,
    timeline: Res<Timeline>,
    rig: Res<Rig>,
    time: Res<Time<Real>>,
    figures: Res<Figures>,
    gathering: Option<Res<Gathering>>,
    camera: Query<&GlobalTransform, With<Camera3d>>,
    mut people: Query<(&PersonMark, &Figure, Shape), Without<Tool>>,
    mut leavers: Query<(Entity, &Leaving, Shape), (Without<Figure>, Without<Tool>)>,
    mut tools: Query<(&mut Mesh3d, &mut Visibility, &mut MeshTag), With<Tool>>,
    mut rows: ResMut<Rows>,
) {
    let now = timeline.now();
    // Gestures run in real time, and stop with the world, but for those who are
    // gathered to be among.
    let met = gathering.is_some_and(|g| g.0.is_some());
    let dt = if timeline.speed() > 0 || met {
        time.delta_secs().min(0.1)
    } else {
        0.0
    };
    rows.0.clear();
    let mut scene = Scene {
        figures: &figures,
        timeline: &timeline,
        eye: camera.iter().next().map(GlobalTransform::translation),
        distance: rig.distance(),
        dt,
        rows: &mut rows.0,
    };

    for (mark, figure, shape) in &mut people {
        let (mut at, step) = figure.walk.at(now);
        let walking = !figure.walk.arrived(now);
        let clip = clip(figure, walking, mark.0);
        let mut heading = yaw(if walking { step } else { figure.goal.facing });
        if clip == Clip::Play {
            let turn = shape.0.round;
            at = polar(at, turn, GAME.0);
            heading = yaw([-turn.sin(), turn.cos()]);
        }
        let pose = Pose {
            at,
            heading,
            clip,
            dress: &figure.dress,
            size: figure.size,
            seen: walking || !figure.goal.indoors,
            posture: if walking {
                Posture::Upright
            } else {
                figure.posture
            },
        };
        let number = scene.place(&pose, shape);
        let Ok((mut held, mut shown, mut tag)) = tools.get_mut(figure.tool) else {
            continue;
        };
        match clip.prop() {
            Some(prop) => {
                held.set_if_neq(Mesh3d(figures.props[prop].clone()));
                tag.set_if_neq(number);
                shown.set_if_neq(Visibility::Inherited);
            }
            None => {
                shown.set_if_neq(Visibility::Hidden);
            }
        }
    }

    for (entity, leaving, shape) in &mut leavers {
        if leaving.walk.arrived(now) {
            commands.entity(entity).despawn();
            continue;
        }
        let (at, step) = leaving.walk.at(now);
        let pose = Pose {
            at,
            heading: yaw(step),
            clip: Clip::Walk,
            dress: &leaving.dress,
            size: leaving.size,
            seen: true,
            posture: Posture::Upright,
        };
        scene.place(&pose, shape);
    }
}

fn show(figures: Res<Figures>, mut buffers: ResMut<Assets<ShaderBuffer>>, rows: Res<Rows>) {
    figures.show(&mut buffers, &rows.0);
}

pub struct CrowdPlugin;

impl Plugin for CrowdPlugin {
    fn build(&self, app: &mut App) {
        on_arrival(app, setup.in_set(ArriveSet::Build));
        app.init_resource::<Shown>()
            .init_resource::<Rows>()
            .init_resource::<Village>()
            .init_resource::<Gathering>()
            .add_systems(Leave, forget::<Shown>)
            .add_systems(
                Update,
                (
                    follow.run_if(
                        resource_changed::<Village>
                            .or_else(resource_exists_and_changed::<Sanctuaries>)
                            .or_else(hour_passed)
                            .or_else(resource_exists_and_changed::<Gathering>),
                    ),
                    animate,
                    show,
                )
                    .chain()
                    .after(ReadVillage)
                    .in_set(Phase::Show),
            )
            .configure_sets(Update, Guests.after(animate).before(show));
    }
}

/// The figures without their pictures.
#[cfg(test)]
pub(crate) fn bare_figures(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<crate::figures::Skin>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) -> Result {
    let images = [Handle::default(), Handle::default()];
    commands.insert_resource(Figures::new(
        Homeland::Valley,
        &mut meshes,
        &mut materials,
        &mut buffers,
        images,
    )?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::{world_at, world_in};
    use crate::camera::View;
    use crate::figures::Skin;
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
                (id, spot(valley, &Needs::default(), person, home, hour))
            })
            .collect()
    }

    fn moment(date: [i64; 2]) -> crate::bridge::Moment {
        crate::bridge::Moment {
            years: 1,
            date,
            hour: 10,
            rain: false,
        }
    }

    #[test]
    fn people_stand_at_the_site_and_the_anvil_with_tools_in_hand() {
        use crate::settlement::projects::tests::{everything, work};
        use kepler_sim::works::{Stage, WorkKind, Works};

        let t = timeline(10);
        let (world, valley) = (t.world(), t.valley());
        let village = |works| Village { works };
        let building = village(Works {
            built: vec![work(WorkKind::Hall, 0, Stage::Building, 100)],
            ..Works::default()
        });
        let needs = Needs::of(valley, &building);
        let site = valley.site(WorkKind::Hall, 0);
        let mut at_work = world.person(world.residents[0]).clone();
        for n in 0..30 {
            at_work.id = PersonId(n);
            at_work.place = Place::Site;
            let stands = spot(valley, &needs, &at_work, valley.square, 100);
            assert!(distance(stands.at, site) < 16.0, "{:?}", stands.at);
            assert!(!stands.indoors);
            assert!(matches!(stands.work, Some(Clip::Hammer | Clip::Chop)));
            assert!(stands.work.and_then(Clip::prop).is_some());
        }
        // A smithy takes some of the crafters, to its anvil.
        let needs = Needs::of(valley, &village(everything()));
        let smithy = valley.site(WorkKind::Smithy, 0);
        let at_anvil = (0..30)
            .filter(|&n| {
                at_work.id = PersonId(n);
                at_work.place = Place::Workshop;
                let stands = spot(valley, &needs, &at_work, valley.square, 100);
                let there = distance(stands.at, smithy) < 14.0;
                assert_eq!(there, stands.work == Some(Clip::Hammer));
                there
            })
            .count();
        assert!((5..15).contains(&at_anvil), "{at_anvil}");
        // Upkeep keeps them round the work that is mended.
        let mut worn = everything();
        worn.built[2].condition -= 1;
        let mended = valley.site(worn.built[2].kind, worn.built[2].nth);
        let needs = Needs::of(valley, &village(worn));
        at_work.place = Place::Site;
        let stands = spot(valley, &needs, &at_work, valley.square, 100);
        assert!(distance(stands.at, mended) < 16.0, "{:?}", stands.at);
        assert!(stands.work.is_some());
        // With nothing to build the place is a workshop, as before.
        at_work.place = Place::Site;
        let idle = spot(valley, &Needs::default(), &at_work, valley.square, 100);
        assert_eq!(idle.work, None);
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
    fn nobody_wears_the_body_of_another_sex() {
        let women = [
            Body::Farmwife,
            Body::Maid,
            Body::Weaver,
            Body::Grandmother,
            Body::Girl,
        ];
        for homeland in Homeland::ALL {
            let sim = world_in(homeland, 7, moment([5, 1]));
            let world = sim.world();
            for &id in &world.residents {
                let person = world.person(id);
                let body = body(person, person.age(world.tick));
                assert_eq!(
                    women.contains(&body),
                    person.sex == Sex::Female,
                    "{homeland}: {:?} as {body:?}",
                    person.occupation
                );
            }
        }
    }

    #[test]
    fn fishers_stand_on_the_bank() {
        let mut checked = 0;
        for homeland in Homeland::ALL {
            let t = Timeline::of(world_in(homeland, 7, moment([7, 1])));
            for (id, spot) in spots(&t, t.world().tick / HOUR) {
                if t.world().person(id).place != Place::Shore {
                    continue;
                }
                checked += 1;
                let far = t
                    .valley()
                    .river
                    .windows(2)
                    .map(|s| {
                        let (along, to) = (toward(s[0], s[1]), toward(s[0], spot.at));
                        let length = along[0] * along[0] + along[1] * along[1];
                        let t = (along[0] * to[0] + along[1] * to[1]) / length.max(1.0);
                        let t = t.clamp(0.0, 1.0);
                        distance(to, [along[0] * t, along[1] * t])
                    })
                    .fold(f32::MAX, f32::min);
                // A bend may bring another reach a little nearer.
                assert!((BANK_M * 0.8..BANK_M + 7.0).contains(&far), "{id}: {far} m");
            }
        }
        assert!(checked > 5, "only {checked} fishers seen");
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

    #[test]
    fn who_somebody_is_shows_in_body_clothes_and_motion() {
        let t = timeline(10);
        let world = t.world();
        let mut hats = std::collections::BTreeSet::new();
        for &id in &world.residents {
            let person = world.person(id);
            let age = person.age(world.tick);
            let first = dress(person, id.0, age, Homeland::Valley);
            assert_eq!(
                first,
                dress(person, id.0, age, Homeland::Valley),
                "{id} looks different every time"
            );
            hats.insert(first.body as u8);
            let child = matches!(first.body, Body::Boy | Body::Girl);
            assert_eq!(child, person.occupation == Occupation::Child);

            let mut worse = person.clone();
            worse.hungry = Some(kepler_sim::EventId(0));
            assert!(
                dress(&worse, id.0, age, Homeland::Valley).pale
                    > dress(person, id.0, age, Homeland::Valley).pale
                    || person.hungry.is_some()
            );
            assert!(build(&worse, id.0, age).x <= build(person, id.0, age).x);
        }
        assert_eq!(hats.len(), 10, "every body is in use: {hats:?}");
    }

    #[test]
    fn a_motion_blends_into_the_next_and_legs_never_whirl() {
        let mut motion = Motion::new(PersonId(3));
        motion.step(Clip::Hoe, 0.0, 0.0);
        let at_once = (motion.moment.clip, motion.moment.mix);
        assert_eq!(at_once, (Clip::Hoe, 1.0), "no idling when paused");
        motion.step(Clip::Walk, 0.13, 0.1);
        let before = motion.moment;
        assert!(before.mix > 0.0 && before.mix < 1.0);
        // A very fast world: a hundred metres in a tenth of a second.
        motion.step(Clip::Walk, 100.0, 0.1);
        assert_eq!(motion.shown, before);
        let gone = (motion.moment.phase - before.phase).rem_euclid(1.0);
        assert!(gone <= CADENCE * 0.1 + 1e-4, "{gone}");
    }

    fn app(speed: u32) -> App {
        let mut timeline = Timeline::of(Sim::new(7));
        timeline.set_speed(speed);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), CrowdPlugin))
            .init_asset::<Mesh>()
            .init_asset::<Skin>()
            .init_asset::<ShaderBuffer>()
            .add_systems(PreStartup, bare_figures)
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

    #[test]
    fn whoever_turns_back_on_the_road_is_drawn_once() {
        let mut app = app(0);
        app.update();
        let id = app.world().resource::<Timeline>().world().residents[0];
        let entity = app.world().resource::<Shown>().0[id.index()].unwrap();
        // As if this one had just set out.
        let world = app.world_mut();
        let figure = world.entity_mut(entity).take::<Figure>().unwrap();
        world
            .entity_mut(entity)
            .remove::<PersonMark>()
            .insert(Leaving {
                id,
                walk: figure.walk,
                dress: figure.dress,
                size: figure.size,
            });
        world.resource_mut::<Shown>().0[id.index()] = None;
        pass(&mut app, HOUR);
        assert!(app.world().get_entity(entity).is_err());
        let drawn = places(&mut app).iter().filter(|p| p.0 == id.0).count();
        assert_eq!(drawn, 1);
    }
}
