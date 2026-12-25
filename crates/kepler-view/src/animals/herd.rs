//! Where every animal is, what it does and how many of them there are. All of it
//! is a function of the seed and the sim's time, so that a loaded world shows
//! the same picture, the frame rate changes nothing and everything stands still
//! when time does.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::Arc;

use bevy::prelude::*;
use kepler_sim::World;
use kepler_sim::clock::{DAY, HOUR};
use kepler_sim::events::FoodSource;
use kepler_sim::homeland::Homeland;
use kepler_sim::valley::{Cover, Field, GRID, SIZE_M, Valley};

use super::model::Species;
use crate::settlement::plan::{self, Shape, Square};
use crate::settlement::projects;
use crate::terrain;

/// Food on the hoof that one drawn reindeer stands for, grams.
pub const REINDEER_G: f64 = 2.0e6;
/// And one drawn deer: most of the game keeps out of sight.
pub const DEER_G: f64 = 5.0e6;
/// Most that are ever drawn of a herd that follows the sim.
const MOST_REINDEER: usize = 72;
const MOST_DEER: usize = 24;

/// Grazing stock keeps this far from the middle of the river, metres.
pub const RIVER_KEEP_M: f32 = 55.0;
/// From the middle of a home plot, where a house and its fence may be.
pub const HOME_KEEP_M: f32 = 15.0;
const SHOP_KEEP_M: f32 = 12.0;
const STORE_KEEP_M: f32 = 16.0;
/// Room left round the places where works stand or could.
const SITE_KEEP_M: f32 = 18.0;
const FIELD_KEEP_M: f32 = 3.0;
/// From the middle of the water channel, dug or yet to be.
const CHANNEL_KEEP_M: f32 = 3.0;
/// Room for a body beside a tree or shrub.
const BODY_M: f32 = 1.2;
/// Side of the squares the trees are sorted into.
const GROVE_M: f32 = 24.0;

/// Hours between which the animals rest.
const NIGHT: (f32, f32) = (20.5, 5.0);
/// Hours at which a herd moves on.
const MOVES: [f32; 3] = [5.6, 10.8, 15.7];
/// Metres a herd covers per sim minute when it moves.
const HERD_PACE: f32 = 0.7;

/// A repeatable number in 0..1.
pub fn chance(seed: u64, a: u64, b: i64, salt: u64) -> f32 {
    let mut h = seed
        ^ a.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (b as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ salt.wrapping_mul(0x94D0_49BB_1331_11EB);
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((h ^ (h >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// What grows in a valley and where its channel runs. Planting it takes long,
/// and it depends on the valley only.
#[derive(Default)]
pub struct Growth {
    /// Trees, palms and shrubs with their girth, by square.
    groves: HashMap<(i32, i32), Vec<([f32; 2], f32)>>,
    channel: Vec<Vec2>,
}

impl Growth {
    pub fn of(valley: &Valley) -> Self {
        let mut groves: HashMap<_, Vec<_>> = HashMap::new();
        for (at, girth) in terrain::standing(valley) {
            groves.entry(grove(at)).or_default().push((at, girth));
        }
        Self {
            groves,
            channel: projects::channel(valley),
        }
    }
}

/// The land as an animal sees it.
pub struct Ground<'a> {
    pub valley: &'a Valley,
    store: [[f32; 2]; 2],
    fields: Vec<&'a Field>,
    growth: Arc<Growth>,
    /// Sites kept for shrines; none in a world without gods.
    shrines: &'a [[f32; 2]],
}

fn grove(p: [f32; 2]) -> (i32, i32) {
    ((p[0] / GROVE_M) as i32, (p[1] / GROVE_M) as i32)
}

fn in_field(field: &Field, p: [f32; 2], margin: f32) -> bool {
    let turn = Vec2::from_angle(-field.angle);
    let at = turn.rotate(Vec2::from(p) - Vec2::from(field.centre)).abs();
    at.x < field.size[0] / 2.0 + margin && at.y < field.size[1] / 2.0 + margin
}

impl<'a> Ground<'a> {
    #[cfg(test)]
    pub fn new(valley: &'a Valley) -> Self {
        Self::on(valley, Arc::new(Growth::of(valley)))
    }

    pub fn on(valley: &'a Valley, growth: Arc<Growth>) -> Self {
        let square = Square::new(valley);
        Self {
            valley,
            growth,
            shrines: &[],
            store: [square.barn, square.silo],
            fields: valley.fields.iter().chain(&valley.clearings).collect(),
        }
    }

    /// Stock stays clear of where shrines stand or could.
    pub fn keeping_shrines(mut self) -> Self {
        self.shrines = &self.valley.shrines;
        self
    }

    pub fn in_water(&self, p: [f32; 2]) -> bool {
        let line = self.valley.river.windows(2);
        line.into_iter()
            .any(|w| plan::off_segment(p, w[0], w[1]) < RIVER_KEEP_M)
    }

    /// Whether anything that grows comes within `room` metres of a point.
    pub fn in_growth(&self, p: [f32; 2], room: f32) -> bool {
        // The widest crown is well under a square across.
        let reach = ((room + GROVE_M / 2.0) / GROVE_M).ceil() as i32;
        let (i, j) = grove(p);
        (i - reach..=i + reach).any(|x| {
            (j - reach..=j + reach).any(|y| {
                let here = self.growth.groves.get(&(x, y));
                here.is_some_and(|g| g.iter().any(|(o, r)| plan::distance(*o, p) < r + room))
            })
        })
    }

    /// Fields are kept whether they are sown or not: the herds stay on pasture.
    pub fn in_field(&self, p: [f32; 2]) -> bool {
        self.fields.iter().any(|f| in_field(f, p, FIELD_KEEP_M))
    }

    fn built(&self, p: [f32; 2]) -> bool {
        let near = |all: &[[f32; 2]], keep: f32| all.iter().any(|o| plan::distance(*o, p) < keep);
        near(&self.valley.homes, HOME_KEEP_M)
            || near(&self.valley.workshops, SHOP_KEEP_M)
            || near(&self.store, STORE_KEEP_M)
            || near(&self.valley.sites, SITE_KEEP_M)
            || near(self.shrines, SITE_KEEP_M)
    }

    /// Whether the channel comes within `room` metres of a point.
    fn in_channel(&self, p: [f32; 2], room: f32) -> bool {
        let line = self.growth.channel.windows(2);
        line.into_iter()
            .any(|w| plan::off_segment(p, w[0].into(), w[1].into()) < CHANNEL_KEEP_M + room)
    }

    /// Open ground where stock may stand.
    pub fn pasture(&self, p: [f32; 2]) -> bool {
        plan::distance(p, self.valley.square) > plan::SQUARE_R + 6.0
            && !self.built(p)
            && !self.in_field(p)
            && !self.in_water(p)
            && !self.in_channel(p, 0.0)
            && self.forest(p) < 0.75
            && self.rock(p) < 0.5
    }

    fn share(&self, p: [f32; 2], cover: Cover) -> f32 {
        const CELL: f32 = SIZE_M / (GRID - 1) as f32;
        let at = p.map(|c| (c / CELL).clamp(0.0, (GRID - 1) as f32));
        let i = (at[0] as usize).min(GRID - 2);
        let j = (at[1] as usize).min(GRID - 2);
        let (fx, fy) = (at[0] - i as f32, at[1] - j as f32);
        let mut sum = 0.0;
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            if self.valley.cover[(j + dy) * GRID + i + dx] == cover {
                sum += if dx == 0 { 1.0 - fx } else { fx } * if dy == 0 { 1.0 - fy } else { fy };
            }
        }
        sum
    }

    pub fn forest(&self, p: [f32; 2]) -> f32 {
        self.share(p, Cover::Forest)
    }

    fn rock(&self, p: [f32; 2]) -> f32 {
        self.share(p, Cover::Rock)
    }

    /// The whole disc is open ground.
    fn open(&self, centre: [f32; 2], radius: f32) -> bool {
        let rings = (radius / 3.5).ceil() as usize;
        !self.in_growth(centre, radius + BODY_M)
            && !self.in_channel(centre, radius)
            && self.pasture(centre)
            && (1..=rings).all(|ring| {
                let r = radius * ring as f32 / rings as f32;
                let points = (TAU * r / 3.5).ceil() as usize;
                (0..points)
                    .all(|k| self.pasture(plan::polar(centre, r, TAU * k as f32 / points as f32)))
            })
    }

    /// A strip `radius` to either side from `a` to `b` is open ground.
    fn way(&self, a: [f32; 2], b: [f32; 2], radius: f32) -> bool {
        let steps = (plan::distance(a, b) / radius.max(4.0)).ceil() as usize;
        (1..steps).all(|k| {
            let p = Vec2::from(a).lerp(b.into(), k as f32 / steps as f32);
            self.open(p.to_array(), radius)
        })
    }
}

/// Where a herd spends its day.
#[derive(Clone, Debug)]
pub struct Herd {
    /// Where it rests, and where it is after each of its moves.
    pub spots: [[f32; 2]; 3],
}

/// What a yard animal keeps to: a patch before its house.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Yard {
    pub centre: [f32; 2],
    /// Unit vector along the front of the house, and half the patch along and
    /// across it, metres.
    pub side: Vec2,
    pub half: Vec2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Home {
    Herd {
        herd: usize,
        slot: usize,
    },
    Yard(Yard),
    /// A bird over the land: the middle of its round, metres.
    Air {
        centre: [f32; 2],
        flock: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Animal {
    pub species: Species,
    /// Stable: all its chances come from it.
    pub id: u64,
    pub home: Home,
}

/// What an animal is doing at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// Valley metres, and height above the ground.
    pub at: [f32; 2],
    pub up: f32,
    /// Compass heading in the valley's axes, radians anticlockwise from east.
    pub heading: f32,
    /// Gait, radians.
    pub step: f32,
    pub walk: f32,
    pub graze: f32,
    pub lie: f32,
    /// Head turned aside, radians.
    pub look: f32,
    /// Birds: how hard the wings beat.
    pub flap: f32,
    pub shown: bool,
}

/// Metres one round of the legs covers.
fn stride(species: Species) -> f32 {
    match species {
        Species::Sheep | Species::Goat | Species::Pig => 0.7,
        Species::Cow | Species::Reindeer | Species::Deer => 1.2,
        Species::Camel => 1.9,
        Species::Dog => 0.8,
        Species::Hen => 0.22,
        Species::Bird => 1.0,
    }
}

/// Metres between neighbours of a herd, and how far one wanders from its place.
fn spacing(species: Species) -> (f32, f32) {
    match species {
        Species::Sheep => (2.3, 0.9),
        Species::Goat => (2.4, 1.1),
        Species::Pig => (2.0, 1.0),
        Species::Cow => (3.6, 1.3),
        Species::Camel => (4.5, 1.2),
        Species::Deer => (3.5, 1.5),
        _ => (3.0, 1.2),
    }
}

pub fn herd_radius(species: Species, size: usize) -> f32 {
    let (apart, wander) = spacing(species);
    apart * (size as f32).sqrt() + wander * 1.5
}

/// Whether the hour is one of rest.
fn night(hour: f32) -> bool {
    !(NIGHT.1..NIGHT.0).contains(&hour)
}

/// Sim minutes since the latest beginning of the night before `t`, shifted for
/// this animal; negative by day.
fn rested(t: f64, late: f32) -> f32 {
    let hour = t.rem_euclid(DAY as f64) as f32 / HOUR as f32;
    let begins = NIGHT.0 + late;
    let ends = NIGHT.1 + late;
    if hour >= begins {
        (hour - begins) * 60.0
    } else if hour < ends {
        (hour + 24.0 - begins) * 60.0
    } else {
        -(hour - ends) * 60.0 - 0.001
    }
}

/// The middle of a herd, how far it has come on its present way and how fast it
/// goes, at sim minute `t`.
fn centre(herd: &Herd, t: f64) -> (Vec2, f32, f32, Vec2) {
    let day = t.div_euclid(DAY as f64);
    let minute = (t - day * DAY as f64) as f32;
    // Night spot, then the two day spots, and home again.
    let legs = [(0, 1), (1, 2), (2, 0)];
    let mut here = Vec2::from(herd.spots[0]);
    let (mut gone, mut pace, mut towards) = (0.0, 0.0, Vec2::ZERO);
    for (hour, (from, to)) in MOVES.into_iter().zip(legs) {
        let since = minute - hour * 60.0;
        if since <= 0.0 {
            break;
        }
        let (a, b) = (Vec2::from(herd.spots[from]), Vec2::from(herd.spots[to]));
        let length = a.distance(b);
        let takes = (length / HERD_PACE).max(1.0);
        let share = since / takes;
        here = a.lerp(b, smooth(share));
        gone = smooth(share) * length;
        towards = (b - a).normalize_or(Vec2::X);
        pace = if share < 1.0 {
            6.0 * share * (1.0 - share) * length / takes
        } else {
            0.0
        };
    }
    (here, gone, pace, towards)
}

/// Minutes between an animal's small moves, and how many of them a move takes.
const BOUT: f64 = 14.0;

struct Wander {
    at: Vec2,
    pace: f32,
    gone: f32,
    heading: f32,
    /// Lying down to chew, by day.
    lies: f32,
}

/// Small moves about an animal's place: a few steps, then grazing.
fn wander(seed: u64, animal: &Animal, reach: f32, pace: f32, t: f64) -> Wander {
    let id = animal.id;
    let shifted = t + f64::from(chance(seed, id, 0, 1)) * BOUT;
    let bout = shifted.div_euclid(BOUT) as i64;
    let since = (shifted - bout as f64 * BOUT) as f32;
    let spot = |k: i64| {
        let turn = chance(seed, id, k, 2) * TAU;
        let far = chance(seed, id, k, 3).sqrt() * reach;
        Vec2::from_angle(turn) * far
    };
    // Some bouts it stays where it is.
    let stays = |k: i64| chance(seed, id, k, 4) < 0.3;
    let resolve = |k: i64| {
        let mut k = k;
        for _ in 0..4 {
            if !stays(k) {
                break;
            }
            k -= 1;
        }
        spot(k)
    };
    let (from, to) = (resolve(bout - 1), resolve(bout));
    let length = from.distance(to);
    let takes = (length / pace).clamp(0.5, BOUT as f32 - 1.0);
    let share = since / takes;
    let walking = share < 1.0 && length > 0.05;
    let heading = |k: i64| {
        let way = resolve(k) - resolve(k - 1);
        if way.length() > 0.05 {
            way.to_angle()
        } else {
            chance(seed, id, k, 5) * TAU
        }
    };
    // Turn into the new way as it sets off.
    let turned = smooth(since / 1.5);
    let old = heading(bout - 1);
    let turn = (heading(bout) - old + std::f32::consts::PI).rem_euclid(TAU) - std::f32::consts::PI;
    let lies = if chance(seed, id, bout, 6) < 0.12 && stays(bout) {
        smooth(since / 2.0) * (1.0 - smooth((since - (BOUT as f32 - 2.0)) / 2.0))
    } else {
        0.0
    };
    Wander {
        at: from.lerp(to, smooth(share)),
        pace: if walking {
            6.0 * share * (1.0 - share) * length / takes
        } else {
            0.0
        },
        gone: smooth(share) * length,
        heading: old + turn * turned,
        lies,
    }
}

/// Grazing, with the head up now and then.
fn grazing(seed: u64, id: u64, t: f64) -> f32 {
    const SPELL: f64 = 5.0;
    let shifted = t + f64::from(chance(seed, id, 0, 7)) * SPELL;
    let spell = shifted.div_euclid(SPELL) as i64;
    let since = (shifted - spell as f64 * SPELL) as f32;
    let down = |k: i64| f32::from(u8::from(chance(seed, id, k, 8) < 0.72));
    down(spell - 1).lerp(down(spell), smooth(since / 1.2))
}

/// Where the animal is and what it does at sim minute `t`.
pub fn pose(seed: u64, herds: &[Herd], animal: &Animal, t: f64) -> Pose {
    let id = animal.id;
    let late = (chance(seed, id, 0, 9) - 0.5) * 0.7;
    let asleep = rested(t, late);
    let lie = smooth(asleep / 3.0).max(if asleep < 0.0 {
        1.0 - smooth(-asleep / 3.0)
    } else {
        0.0
    });
    // Nobody moves about while it sleeps: its clock stands.
    let awake = if asleep >= 0.0 {
        t - f64::from(asleep)
    } else {
        t
    };
    let mut pose = Pose {
        at: [0.0; 2],
        up: 0.0,
        heading: 0.0,
        step: 0.0,
        walk: 0.0,
        graze: 0.0,
        lie,
        look: 0.0,
        flap: 0.0,
        shown: true,
    };
    let look_spell = (t / 7.0).floor() as i64;
    pose.look = (chance(seed, id, look_spell, 10) - 0.5) * 1.2;
    match animal.home {
        Home::Herd { herd, slot } => {
            let herd = &herds[herd];
            let (apart, reach) = spacing(animal.species);
            let (middle, led, herd_pace, towards) = centre(herd, awake);
            // A sunflower of places, so that none stands on another.
            let ring = apart * (slot as f32 + 0.3).sqrt();
            let turn = slot as f32 * 2.399_963 + 0.5 * chance(seed, id, 0, 11);
            let place = Vec2::from_angle(turn) * ring;
            let own = wander(seed, animal, reach, 0.6, awake);
            pose.at = (middle + place + own.at).to_array();
            let moving = herd_pace > 0.08;
            pose.walk = (herd_pace.max(own.pace) / 0.25).min(1.0) * (1.0 - lie);
            pose.step = TAU * (led + own.gone) / stride(animal.species);
            pose.heading = if moving {
                let way = towards.to_angle();
                let off = (way - own.heading + std::f32::consts::PI).rem_euclid(TAU)
                    - std::f32::consts::PI;
                own.heading + off * smooth(herd_pace / 0.5)
            } else {
                own.heading
            };
            // A tenth keep standing through the night.
            if chance(seed, id, 0, 12) < 0.1 {
                pose.lie = 0.0;
            } else {
                pose.lie = lie.max(if moving { 0.0 } else { own.lies });
            }
            pose.graze = grazing(seed, id, awake) * (1.0 - pose.walk) * (1.0 - pose.lie);
        }
        Home::Yard(yard) => {
            let hen = animal.species == Species::Hen;
            let own = wander(seed, animal, 1.0, if hen { 0.5 } else { 1.4 }, awake);
            let slot = |k| chance(seed, id, k, 13) * 2.0 - 1.0;
            let base = Vec2::new(slot(0), slot(1)) * 0.6;
            let local = (base + own.at * 0.4).clamp(Vec2::splat(-1.0), Vec2::ONE) * yard.half;
            let across = Vec2::new(-yard.side.y, yard.side.x);
            pose.at = (Vec2::from(yard.centre) + yard.side * local.x + across * local.y).to_array();
            pose.heading = own.heading;
            pose.walk = (own.pace / 0.2).min(1.0) * (1.0 - lie);
            pose.step = TAU * own.gone * yard.half.max_element() * 0.4 / stride(animal.species);
            if hen {
                pose.graze = grazing(seed, id, awake) * (1.0 - pose.walk);
                // Hens go in to roost.
                pose.lie = 0.0;
                pose.shown = lie < 0.5;
            } else {
                pose.lie = lie.max(own.lies * 2.0).min(1.0);
            }
        }
        Home::Air { centre, flock } => {
            // Each flock has its round; each bird a place in the flock.
            let radius = 45.0 + 70.0 * chance(seed, flock, 0, 14);
            let way = if chance(seed, flock, 0, 15) < 0.5 {
                -1.0
            } else {
                1.0
            };
            let angle = (t * f64::from(way * 7.0 / radius)).rem_euclid(f64::from(TAU)) as f32
                + chance(seed, flock, 0, 16) * TAU
                - way * (chance(seed, id, 0, 17) * 9.0) / radius;
            let out = radius + 9.0 * (chance(seed, id, 0, 18) - 0.5);
            let drift =
                Vec2::from_angle((t * 0.004).rem_euclid(f64::from(TAU)) as f32 + flock as f32);
            pose.at =
                (Vec2::from(centre) + drift * 60.0 + Vec2::from_angle(angle) * out).to_array();
            pose.up = 24.0
                + 26.0 * chance(seed, flock, 0, 19)
                + 3.0 * chance(seed, id, 0, 20)
                + 2.0 * (angle * 3.0).sin();
            pose.heading = angle + way * TAU / 4.0;
            // Beating and gliding by turns.
            let spell = (t / 4.0).floor() as i64;
            pose.flap = if chance(seed, id, spell, 21) < 0.65 {
                1.0
            } else {
                0.12
            };
            pose.step = (t * 14.0 + f64::from(chance(seed, id, 0, 22)) * 10.0)
                .rem_euclid(f64::from(TAU)) as f32;
            pose.lie = 0.0;
            pose.shown = !night(t.rem_euclid(DAY as f64) as f32 / HOUR as f32);
        }
    }
    pose
}

/// The herds and flocks of a land: how many there could be.
struct Kind {
    species: Species,
    herds: usize,
    size: usize,
}

const fn kind(species: Species, herds: usize, size: usize) -> Kind {
    Kind {
        species,
        herds,
        size,
    }
}

fn stock_of(land: Homeland) -> &'static [Kind] {
    match land {
        Homeland::Valley => &const { [kind(Species::Sheep, 3, 16), kind(Species::Cow, 2, 7)] },
        Homeland::Desert => &const { [kind(Species::Goat, 2, 13), kind(Species::Camel, 1, 6)] },
        Homeland::Woods => {
            &const {
                [
                    kind(Species::Pig, 1, 9),
                    kind(Species::Goat, 1, 8),
                    kind(Species::Deer, 4, MOST_DEER / 4),
                ]
            }
        }
        Homeland::Snow => &const { [kind(Species::Reindeer, 4, MOST_REINDEER / 4)] },
    }
}

/// Most hens and dogs of a land with them, and birds by day in summer.
const HENS: usize = 36;
const DOGS: usize = 4;
fn birds_of(land: Homeland) -> usize {
    match land {
        Homeland::Valley | Homeland::Woods => 36,
        Homeland::Desert => 18,
        Homeland::Snow => 12,
    }
}

/// Every animal that could be drawn in a land, and its herds.
#[derive(Default)]
pub struct Plan {
    pub herds: Vec<Herd>,
    pub animals: Vec<Animal>,
}

/// A place for a herd of this kind near `from`, clear of the other herds.
fn pasture(
    ground: &Ground,
    seed: u64,
    salt: u64,
    radius: f32,
    species: Species,
    taken: &[([f32; 2], f32)],
) -> Option<[f32; 2]> {
    let square = ground.valley.square;
    // The deer keep to the edge of the woods, farther out.
    let deer = species == Species::Deer;
    let (from, to) = if deer {
        (180.0, 1_900.0)
    } else {
        (70.0, 900.0)
    };
    let mut fallback = None;
    for k in 0..1_200i64 {
        let share = k as f32 / 1_200.0;
        let far = from + (to - from) * share * share + 60.0 * chance(seed, salt, k, 30);
        let p = plan::polar(square, far, chance(seed, salt, k, 31) * TAU);
        let free = taken
            .iter()
            .all(|(o, r)| plan::distance(*o, p) > radius + r + 5.0);
        if !free || !ground.open(p, radius) {
            continue;
        }
        if deer {
            let edge = (0..8).any(|i| ground.forest(plan::polar(p, 130.0, i as f32 * 0.8)) > 0.4);
            if !edge {
                fallback.get_or_insert(p);
                continue;
            }
        }
        return Some(p);
    }
    fallback
}

/// Two more places within a walk of where a herd rests, open all the way there.
fn rounds(ground: &Ground, seed: u64, salt: u64, home: [f32; 2], radius: f32) -> [[f32; 2]; 3] {
    let mut spots = [home; 3];
    let mut found = 1;
    for k in 0..200i64 {
        if found == 3 {
            break;
        }
        let far = 20.0 + 70.0 * chance(seed, salt, k, 32);
        let p = plan::polar(home, far, chance(seed, salt, k, 33) * TAU);
        let apart = spots[..found].iter().all(|s| plan::distance(*s, p) > 15.0);
        // It goes there from the last and, after the third, home.
        if apart
            && ground.open(p, radius)
            && ground.way(spots[found - 1], p, radius)
            && (found < 2 || ground.way(p, home, radius))
        {
            spots[found] = p;
            found += 1;
        }
    }
    // With one other place only, it goes there and stays until evening.
    if found == 2 {
        spots[2] = spots[1];
        if !ground.way(spots[2], home, radius) {
            spots = [home; 3];
        }
    }
    spots
}

/// Lay out the herds and flocks of a land. Yards come with [`yards`].
pub fn lay_out(ground: &Ground) -> Plan {
    let valley = ground.valley;
    let seed = valley.seed;
    let mut plan_ = Plan::default();
    let mut taken: Vec<([f32; 2], f32)> = Vec::new();
    let mut id = 0u64;
    for kind in stock_of(valley.homeland) {
        let radius = herd_radius(kind.species, kind.size);
        let first = plan_.herds.len();
        for n in 0..kind.herds {
            let salt = 100 + (first + n) as u64;
            let Some(home) = pasture(ground, seed, salt, radius, kind.species, &taken) else {
                continue;
            };
            taken.push((home, radius));
            plan_.herds.push(Herd {
                spots: rounds(ground, seed, salt, home, radius),
            });
        }
        // Dealt round the herds, so that a smaller number thins them all.
        for slot in 0..kind.size {
            for herd in first..plan_.herds.len() {
                plan_.animals.push(Animal {
                    species: kind.species,
                    id,
                    home: Home::Herd { herd, slot },
                });
                id += 1;
            }
        }
    }
    let flocks = 3;
    for k in 0..birds_of(valley.homeland) {
        let flock = (k % flocks) as u64;
        let at = plan::polar(
            valley.square,
            60.0 + 160.0 * chance(seed, flock, 0, 40),
            chance(seed, flock, 0, 41) * TAU,
        );
        plan_.animals.push(Animal {
            species: Species::Bird,
            id: 10_000 + k as u64,
            home: Home::Air {
                centre: at,
                flock: flock + 7_000,
            },
        });
    }
    plan_
}

/// The patch before the house on `plot` of `size` people, if it is clear.
fn yard(ground: &Ground, plot: usize, size: u8) -> Option<Yard> {
    let valley = ground.valley;
    let at = Vec2::from(*valley.homes.get(plot)?);
    let front = (Vec2::from(valley.square) - at).normalize_or(Vec2::Y);
    let house = Shape::of(plot, Some(size)).half();
    let half = Vec2::new(house.x + 0.5, 1.7);
    let centre = at + front * (house.y + 1.0 + half.y);
    let side = Vec2::new(front.y, -front.x);
    let yard = Yard {
        centre: centre.to_array(),
        side,
        half,
    };
    let worksite = valley
        .sites
        .iter()
        .any(|s| plan::distance(*s, yard.centre) < SITE_KEEP_M + half.x);
    // Hens and dogs are small: they pass close by a trunk.
    let grown = [-1.0f32, -0.5, 0.0, 0.5, 1.0].into_iter().any(|x| {
        [-1.0f32, 0.0, 1.0].into_iter().any(|y| {
            let p = (centre + side * (x * half.x) + front * (y * half.y)).to_array();
            ground.in_growth(p, 0.6)
        })
    });
    if worksite || grown {
        return None;
    }
    let clear = [-1.0f32, 0.0, 1.0].into_iter().all(|x| {
        [-1.0f32, 1.0].into_iter().all(|y| {
            let p = (centre + side * (x * half.x) + front * (y * half.y)).to_array();
            !ground.in_water(p)
                && !ground.in_channel(p, 0.0)
                && !ground.in_field(p)
                && valley.workshops.iter().all(|w| plan::distance(*w, p) > 7.0)
                && valley
                    .homes
                    .iter()
                    .enumerate()
                    .all(|(i, h)| i == plot || plan::distance(*h, p) > 8.0)
        })
    });
    clear.then_some(yard)
}

/// Hens and dogs of the houses lived in, `(plot, people)` in plot order.
pub fn yards(ground: &Ground, houses: &[(u32, u8)]) -> Vec<Animal> {
    let valley = ground.valley;
    let seed = valley.seed;
    let hens_here = matches!(
        valley.homeland,
        Homeland::Valley | Homeland::Desert | Homeland::Woods
    );
    let (mut hens, mut dogs) = (0, 0);
    let mut all = Vec::new();
    for &(plot, size) in houses {
        let plot_id = u64::from(plot);
        let keeps = hens_here && hens < HENS && chance(seed, plot_id, 0, 50) < 0.35;
        let has_dog = dogs < DOGS && chance(seed, plot_id, 0, 51) < 0.12;
        if !keeps && !has_dog {
            continue;
        }
        let Some(patch) = yard(ground, plot as usize, size) else {
            continue;
        };
        let count = if keeps {
            2 + (chance(seed, plot_id, 0, 52) * 3.0) as usize
        } else {
            0
        };
        for k in 0..count {
            all.push(Animal {
                species: Species::Hen,
                id: 20_000 + plot_id * 8 + k as u64,
                home: Home::Yard(patch),
            });
            hens += 1;
        }
        if has_dog {
            all.push(Animal {
                species: Species::Dog,
                id: 30_000 + plot_id,
                home: Home::Yard(patch),
            });
            dogs += 1;
        }
    }
    all
}

/// Food on the hoof in the stock the sim keeps of this source, grams.
fn on_the_hoof(world: &World, source: FoodSource) -> f64 {
    let livings = world.homeland.profile().livings;
    livings
        .iter()
        .zip(&world.livings.stocks)
        .filter(|(living, _)| living.source == source)
        .map(|(_, stock)| stock.grams)
        .sum()
}

/// How many of a species are drawn now. Reindeer follow the sim's herd and deer
/// its game, one figure for [`REINDEER_G`] or [`DEER_G`]; the sim keeps no
/// sheep, cattle, goats, pigs or camels, so those are decoration.
pub fn wanted(world: &World, species: Species) -> usize {
    let figures = |source, each: f64| (on_the_hoof(world, source) / each).round() as usize;
    match species {
        Species::Reindeer => figures(FoodSource::Herd, REINDEER_G).min(MOST_REINDEER),
        Species::Deer => figures(FoodSource::Game, DEER_G).min(MOST_DEER),
        _ => usize::MAX,
    }
}

/// Share of the birds that have not gone south, by month.
pub fn birds_about(month: u8) -> f32 {
    [0.3, 0.3, 0.6, 0.85, 1.0, 1.0, 1.0, 1.0, 0.9, 0.65, 0.4, 0.3]
        [usize::from(month.clamp(1, 12)) - 1]
}
