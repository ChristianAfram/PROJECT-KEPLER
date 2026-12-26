//! What is laid over the planet for the world of many: ways, foundings, a mark
//! for each village and at night its glow. All of it is one flat mesh, made
//! anew each frame in pixels just in front of the eye, so that lines keep their
//! width at every height and the ground never cuts into a mark.
//!
//! `approximate`: the glow is invented by the viewer, from the number of people
//! alone; the sim knows no lamps.

use std::f32::consts::TAU;

use bevy::math::{DVec3, Vec2};
use bevy::prelude::*;
use kepler_sim::homeland::Homeland;
use kepler_sim::planet::RADIUS_KM;
use kepler_sim::planet::ways::Grade;

use super::living::{Snapshot, Village, WAY_POINTS};
use crate::globe::camera::{LENS, Pose};

/// The colour of each people: told apart by hue and by lightness, so that they
/// stay apart on snow, sand and forest, also for the colour-blind.
pub fn colour(origin: Homeland) -> Color {
    match origin {
        Homeland::Valley => Color::srgb(0.96, 0.87, 0.24),
        Homeland::Desert => Color::srgb(0.90, 0.33, 0.10),
        Homeland::Woods => Color::srgb(0.90, 0.48, 0.76),
        Homeland::Snow => Color::srgb(0.25, 0.70, 0.98),
    }
}

/// From the planet to the picture and back, for one eye.
#[derive(Clone, Copy)]
pub struct Lens {
    pub pose: Pose,
    right: DVec3,
    towards: DVec3,
    horizon: f64,
    /// Pixels from the middle to the top, and to the side, per unit ahead.
    scale: (f64, f64),
    /// Logical pixels.
    pub size: Vec2,
}

impl Lens {
    pub fn new(pose: Pose, size: Vec2) -> Self {
        let half = f64::from((LENS as f32 / 2.0).tan());
        Self {
            right: pose.forward.cross(pose.up),
            towards: pose.eye.normalize(),
            horizon: (RADIUS_KM / pose.eye.length()).min(1.0) - 0.004,
            scale: (1.0 / half, 1.0 / (half * f64::from(size.x / size.y))),
            pose,
            size,
        }
    }

    /// The pixel of a point, kilometres in the planet's frame, unless the eye
    /// is turned from it or the planet is in the way.
    pub fn pixel(&self, p: DVec3) -> Option<Vec2> {
        // A little slack: what stands on a mountain shows just beyond.
        let along = p.dot(self.towards);
        if along < 0.0 || along * along < self.horizon * self.horizon * p.length_squared() {
            return None;
        }
        let to = p - self.pose.eye;
        let ahead = to.dot(self.pose.forward);
        if ahead <= 0.0 {
            return None;
        }
        let y = to.dot(self.pose.up) / ahead * self.scale.0;
        let x = to.dot(self.right) / ahead * self.scale.1;
        Some(Vec2::new(x as f32 + 1.0, 1.0 - y as f32) * self.size / 2.0)
    }

    pub fn holds(&self, at: Vec2, room: f32) -> bool {
        at.x > -room && at.y > -room && at.x < self.size.x + room && at.y < self.size.y + room
    }

    pub fn height_km(&self) -> f64 {
        self.pose.eye.length() - RADIUS_KM
    }
}

/// Triangles in pixels, each corner with its colour.
#[derive(Default)]
pub struct Paint {
    pub at: Vec<Vec2>,
    pub colour: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

/// Soft edge of everything, pixels.
const FEATHER: f32 = 0.8;

impl Paint {
    fn corner(&mut self, at: Vec2, colour: LinearRgba) -> u32 {
        self.at.push(at);
        self.colour
            .push([colour.red, colour.green, colour.blue, colour.alpha]);
        self.at.len() as u32 - 1
    }

    fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.indices.extend([a, b, c, a, c, d]);
    }

    /// A ring from `inner` to `outer`; a disc if `inner` is 0.
    fn ring(&mut self, middle: Vec2, inner: f32, outer: f32, colour: LinearRgba) {
        let clear = colour.with_alpha(0.0);
        let steps = ((outer * 2.0) as u32).clamp(10, 40);
        let mut radii = vec![
            (outer - FEATHER / 2.0, colour),
            (outer + FEATHER / 2.0, clear),
        ];
        if inner > 0.0 {
            radii.insert(0, (inner - FEATHER / 2.0, clear));
            radii.insert(1, (inner + FEATHER / 2.0, colour));
        }
        let first = self.at.len() as u32;
        for k in 0..steps {
            let way = Vec2::from_angle(TAU * k as f32 / steps as f32);
            for (radius, colour) in &radii {
                self.corner(middle + way * *radius, *colour);
            }
        }
        let n = radii.len() as u32;
        for k in 0..steps {
            let (a, b) = (first + k * n, first + (k + 1) % steps * n);
            for r in 0..n - 1 {
                self.quad(a + r, a + r + 1, b + r + 1, b + r);
            }
        }
        if inner <= 0.0 {
            let centre = self.corner(middle, colour);
            for k in 0..steps {
                let (a, b) = (first + k * n, first + (k + 1) % steps * n);
                self.indices.extend([centre, a, b]);
            }
        }
    }

    /// A village's mark: its colour, a dark rim and a soft shade, as rings
    /// that share their corners, for there may be a thousand.
    fn mark(&mut self, middle: Vec2, radius: f32, fill: Color, solid: f32) {
        let fill = fill.with_alpha(solid).to_linear();
        let rim = LinearRgba::new(0.002, 0.002, 0.002, 0.92 * solid);
        let shade = LinearRgba::new(0.0, 0.0, 0.0, 0.3 * solid);
        // Small marks from far off have a finer rim, or a crowded land is all rim.
        let fine = (radius / 4.5).clamp(0.55, 1.0);
        let rings = [
            (radius - 0.4, fill),
            (radius + 0.3, rim),
            (radius + 0.3 + 0.8 * fine, rim),
            (radius + 0.3 + 1.4 * fine, shade),
            (radius + 0.3 + 2.5 * fine, shade.with_alpha(0.0)),
        ];
        let steps: u32 = if radius < 4.0 { 10 } else { 16 };
        let centre = self.corner(middle, fill);
        let first = self.at.len() as u32;
        for k in 0..steps {
            let way = self.turns(k, steps);
            for (far, colour) in rings {
                self.corner(middle + way * far, colour);
            }
        }
        let n = rings.len() as u32;
        for k in 0..steps {
            let (a, b) = (first + k * n, first + (k + 1) % steps * n);
            self.indices.extend([centre, a, b]);
            for r in 0..n - 1 {
                self.quad(a + r, a + r + 1, b + r + 1, b + r);
            }
        }
    }

    /// A small village seen from far off: a point with a thin dark edge, so
    /// that where there are many they read as a settled land, not as a lid.
    fn point(&mut self, middle: Vec2, radius: f32, fill: Color, solid: f32) {
        let fill = fill.with_alpha(solid).to_linear();
        let rim = LinearRgba::new(0.002, 0.002, 0.002, 0.6 * solid);
        const STEPS: u32 = 8;
        let rings = [
            (radius - 0.3, fill),
            (radius + 0.5, rim),
            (radius + 1.1, rim.with_alpha(0.0)),
        ];
        let centre = self.corner(middle, fill);
        let first = self.at.len() as u32;
        for k in 0..STEPS {
            let way = self.turns(k, STEPS);
            for (far, colour) in rings {
                self.corner(middle + way * far, colour);
            }
        }
        let n = rings.len() as u32;
        for k in 0..STEPS {
            let (a, b) = (first + k * n, first + (k + 1) % STEPS * n);
            self.indices.extend([centre, a, b]);
            for r in 0..n - 1 {
                self.quad(a + r, a + r + 1, b + r + 1, b + r);
            }
        }
    }

    fn turns(&self, k: u32, steps: u32) -> Vec2 {
        Vec2::from_angle(TAU * k as f32 / steps as f32)
    }

    /// A way of one width along `line`: a light core on a dark bed, to be seen
    /// on snow and on forest alike.
    fn way(&mut self, line: &[Vec2], width: f32, core: LinearRgba, bed: LinearRgba) {
        let half = width.max(1.0) / 2.0;
        let core = core.with_alpha(core.alpha * width.min(1.0));
        let across = [
            (-half - 1.4, bed.with_alpha(0.0)),
            (-half - 0.6, bed),
            (-half + 0.3, core),
            (half - 0.3, core),
            (half + 0.6, bed),
            (half + 1.4, bed.with_alpha(0.0)),
        ];
        let first = self.at.len() as u32;
        for (k, p) in line.iter().enumerate() {
            let before = line[k.saturating_sub(1)];
            let after = line[(k + 1).min(line.len() - 1)];
            let side = (after - before).normalize_or_zero().perp();
            for (off, colour) in across {
                self.corner(*p + side * off, colour);
            }
        }
        let n = across.len() as u32;
        for k in 1..line.len() as u32 {
            let (a, b) = (first + (k - 1) * n, first + k * n);
            for r in 0..n - 1 {
                self.quad(a + r, a + r + 1, b + r + 1, b + r);
            }
        }
    }

    pub fn disc(&mut self, middle: Vec2, radius: f32, colour: Color) {
        self.ring(middle, 0.0, radius, colour.to_linear());
    }

    pub fn circle(&mut self, middle: Vec2, radius: f32, width: f32, colour: Color) {
        let (inner, outer) = (radius - width / 2.0, radius + width / 2.0);
        self.ring(middle, inner, outer, colour.to_linear());
    }

    /// Light that fades from the middle to nothing.
    fn glow(&mut self, middle: Vec2, radius: f32, colour: LinearRgba) {
        let steps = 24;
        let centre = self.corner(middle, colour);
        let first = self.at.len() as u32;
        for k in 0..steps {
            let way = Vec2::from_angle(TAU * k as f32 / steps as f32);
            self.corner(
                middle + way * radius * 0.45,
                colour.with_alpha(colour.alpha * 0.26),
            );
            self.corner(middle + way * radius, colour.with_alpha(0.0));
        }
        for k in 0..steps {
            let (a, b) = (first + 2 * k, first + 2 * ((k + 1) % steps));
            self.indices.extend([centre, a, b]);
            self.quad(a, a + 1, b + 1, b);
        }
    }

    /// A stroke from `a` to `b` with soft sides.
    pub fn stroke(&mut self, a: Vec2, b: Vec2, width: f32, from: LinearRgba, to: LinearRgba) {
        let along = (b - a).normalize_or_zero();
        if along == Vec2::ZERO {
            return;
        }
        let side = along.perp();
        // Thinner than a pixel is drawn a pixel wide and paler.
        let faded = width.min(1.0);
        let half = width.max(1.0) / 2.0;
        let first = self.at.len() as u32;
        for (end, colour) in [(a, from), (b, to)] {
            let colour = colour.with_alpha(colour.alpha * faded);
            for (off, alpha) in [
                (-half - FEATHER / 2.0, 0.0),
                (-half + FEATHER / 2.0, 1.0),
                (half - FEATHER / 2.0, 1.0),
                (half + FEATHER / 2.0, 0.0),
            ] {
                self.corner(end + side * off, colour.with_alpha(colour.alpha * alpha));
            }
        }
        for k in 0..3 {
            self.quad(first + k, first + k + 1, first + k + 5, first + k + 4);
        }
    }
}

/// How thick a way of a grade is seen, pixels, and how strongly from so high.
pub fn way_look(grade: Grade, height_km: f64) -> (f32, f32) {
    // Heights at which it begins to fade and is gone.
    let (width, strength, near, far) = match grade {
        Grade::Faint => (1.0, 0.7, 350.0, 900.0),
        Grade::Track => (1.0, 0.7, 3_000.0, 8_000.0),
        Grade::Path => (1.5, 0.85, 6_000.0, 15_000.0),
        Grade::Road => (2.2, 0.95, 8_000.0, 30_000.0),
    };
    let there = ((far - height_km) / (far - near)).clamp(0.0, 1.0);
    // From far off the lesser ways make one web: it must not hide the land.
    let back = match grade {
        Grade::Faint | Grade::Track => 0.55,
        Grade::Path => 0.25,
        Grade::Road => 0.0,
    };
    let off = ((height_km - 600.0) / 1_800.0).clamp(0.0, 1.0);
    (width, strength * (there * (1.0 - back * off)) as f32)
}

/// Villages that keep a circle when a full land is seen from far off.
pub const GREAT: usize = 40;

/// How large the marks of one picture are. They say how many live there. Seen
/// from far off among many, only the largest stay circles, sized against the
/// largest of all, and the rest are points.
#[derive(Clone, Copy, Debug)]
pub struct Sizes {
    height_km: f64,
    /// 0 near, 1 far off.
    far: f32,
    /// People of the smallest village that is still a circle; 0 where all are.
    least: u32,
    /// People of the largest.
    most: u32,
}

impl Sizes {
    pub fn of(villages: &[Village], height_km: f64) -> Self {
        let living = villages.iter().filter(|v| v.over.is_none());
        let mut people: Vec<u32> = living.map(|v| v.people).collect();
        let most = people.iter().copied().max().unwrap_or(0).max(1);
        let least = match people.len().checked_sub(GREAT) {
            Some(n) if n > 0 => *people.select_nth_unstable(n).1,
            _ => 0,
        };
        let far = ((height_km - 600.0) / 1_800.0).clamp(0.0, 1.0) as f32;
        Self {
            height_km,
            far,
            least,
            most,
        }
    }

    /// Radius of the mark of a village of so many, pixels.
    pub fn radius(&self, people: u32) -> f32 {
        let height = self.height_km;
        let near = (1.25 - 0.25 * (height / 200.0).ln()).clamp(0.5, 1.5) as f32;
        let mut wide = 1.9 + 0.2 * (people as f32).sqrt();
        // Towns and cities go on growing, ever more slowly.
        if wide > 8.0 {
            wide = 8.0 + 3.0 * (wide / 8.0).ln();
        }
        let near = wide * near;
        if self.least == 0 {
            return near;
        }
        let share = |of: u32| (people as f32 / of as f32).sqrt().min(1.0);
        let off = if people >= self.least {
            2.6 + 3.6 * share(self.most)
        } else {
            1.0 + 0.9 * share(self.least)
        };
        near + (off - near) * self.far
    }

    fn is_point(&self, people: u32) -> bool {
        self.far > 0.5 && people < self.least
    }

    /// Radius of the faint mark of an empty village.
    fn empty(&self) -> f32 {
        3.2 - if self.least == 0 { 0.0 } else { 1.4 * self.far }
    }
}

/// 0 by day, 1 by night.
pub fn night(at: DVec3, sun: DVec3) -> f32 {
    ((0.1 - at.dot(sun)) / 0.22).clamp(0.0, 1.0) as f32
}

/// All that a painting depends on.
#[derive(Clone, Copy, PartialEq)]
pub struct Painted {
    pub pose: Pose,
    pub size: Vec2,
    pub taken: u64,
    pub watched: Option<u32>,
    pub sun: f64,
    /// The ages of the foundings shown, summed.
    pub traced: f32,
}

/// A founding being shown: mother, daughter and how old, real seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trace {
    pub mother: u32,
    pub daughter: u32,
    pub age: f32,
}

pub const DRAWS_S: f32 = 1.4;
pub const STAYS_S: f32 = 4.0;
pub const FADES_S: f32 = 3.0;

fn on_ground(v: &Village) -> DVec3 {
    v.at * (RADIUS_KM + v.height_km)
}

/// A line from mother to daughter, lifted off the ground, drawn as far as `drawn`.
fn founding(
    paint: &mut Paint,
    lens: &Lens,
    mother: &Village,
    daughter: &Village,
    drawn: f32,
    strength: f32,
) {
    let (a, b) = (on_ground(mother), on_ground(daughter));
    let lift = a.distance(b) * 0.22;
    const STEPS: usize = 24;
    let point = |t: f64| {
        let d = a.lerp(b, t);
        let ground = a.length() + (b.length() - a.length()) * t;
        d.normalize() * (ground + (std::f64::consts::PI * t).sin() * lift)
    };
    let tint = colour(daughter.origin).to_linear();
    let pale = tint.mix(&LinearRgba::WHITE, 0.45);
    let dark = LinearRgba::new(0.0, 0.0, 0.0, 0.45 * strength);
    let mut last = lens.pixel(point(0.0));
    for k in 1..=STEPS {
        let share = k as f32 / STEPS as f32;
        let t = f64::from(share.min(drawn));
        let next = lens.pixel(point(t));
        if let (Some(p), Some(q)) = (last, next) {
            // Brightest at the growing end.
            let ink = pale.with_alpha(strength * (0.45 + 0.55 * share));
            paint.stroke(p, q, 3.6, dark, dark);
            paint.stroke(p, q, 1.6, ink, ink);
        }
        last = next;
        if share >= drawn {
            break;
        }
    }
}

/// All that lies over the planet this frame.
pub fn paint(
    snapshot: &Snapshot,
    lens: &Lens,
    sun: DVec3,
    watched: Option<u32>,
    traces: &[Trace],
) -> Paint {
    let mut paint = Paint::default();
    let height = lens.height_km();
    let village = |n: u32| snapshot.villages.get(n as usize);
    let sizes = Sizes::of(&snapshot.villages, height);

    for way in snapshot.ways.iter() {
        let (width, strength) = way_look(way.grade, height);
        if strength <= 0.01 {
            continue;
        }
        let ends = [way.points[0], way.points[WAY_POINTS - 1]].map(|p| lens.pixel(p));
        let [Some(a), Some(b)] = ends else {
            continue;
        };
        let long = a.distance(b);
        if !lens.holds(a, long + 20.0) {
            continue;
        }
        let core = Color::srgba(0.96, 0.89, 0.74, strength).to_linear();
        let bed = LinearRgba::new(0.012, 0.008, 0.004, 0.55 * strength);
        // A way a few pixels long bends by less than can be seen.
        let step = if long < 9.0 {
            WAY_POINTS - 1
        } else if long < 40.0 {
            2
        } else {
            1
        };
        let mut line = [a; WAY_POINTS];
        let mut n = 0;
        for k in (0..WAY_POINTS).step_by(step) {
            if let Some(p) = lens.pixel(way.points[k]) {
                line[n] = p;
                n += 1;
            }
        }
        paint.way(&line[..n], width, core, bed);
    }

    let seen: Vec<(u32, &Village, Vec2)> = snapshot
        .villages
        .iter()
        .enumerate()
        .filter_map(|(n, v)| {
            let at = lens.pixel(on_ground(v))?;
            lens.holds(at, 30.0).then_some((n as u32, v, at))
        })
        .collect();

    // Night glow, under all marks.
    for (_, v, at) in seen.iter().filter(|(_, v, _)| v.over.is_none()) {
        let dark = night(v.at, sun);
        if dark > 0.0 {
            let wide = 2.6 * sizes.radius(v.people) + 3.0;
            // Faint enough that a crowded land does not turn into one patch.
            let warm = LinearRgba::new(1.0, 0.48, 0.11, 0.3 * dark);
            paint.glow(*at, wide, warm);
        }
    }

    // A dead village leaves a faint mark, where nobody has settled again.
    for (_, _, at) in seen.iter().filter(|(_, v, _)| v.over.is_some()) {
        let size = sizes.empty();
        paint.circle(*at, size, 2.8, Color::srgba(0.0, 0.0, 0.0, 0.3));
        paint.circle(*at, size, 1.0, Color::srgba(0.90, 0.88, 0.84, 0.55));
    }

    // The family of the village looked at, standing.
    if let Some(of) = watched.and_then(village) {
        let id = watched.unwrap_or(0);
        if let Some(mother) = of.mother.and_then(village) {
            founding(&mut paint, lens, mother, of, 1.0, 0.9);
        }
        for daughter in snapshot.villages.iter().filter(|v| v.mother == Some(id)) {
            founding(&mut paint, lens, of, daughter, 1.0, 0.5);
        }
    }
    for trace in traces {
        let (Some(mother), Some(daughter)) = (village(trace.mother), village(trace.daughter))
        else {
            continue;
        };
        let fade = 1.0 - ((trace.age - DRAWS_S - STAYS_S) / FADES_S).clamp(0.0, 1.0);
        let drawn = (trace.age / DRAWS_S).clamp(0.0, 1.0);
        let drawn = drawn * drawn * (3.0 - 2.0 * drawn);
        founding(&mut paint, lens, mother, daughter, drawn, 0.9 * fade);
    }

    // The living, the small first so that the large lie on top.
    let mut living: Vec<&(u32, &Village, Vec2)> =
        seen.iter().filter(|(_, v, _)| v.over.is_none()).collect();
    living.sort_by_key(|(n, v, _)| (v.people, *n));
    for (_, v, at) in living {
        let dark = night(v.at, sun);
        let size = sizes.radius(v.people) * (1.0 - 0.3 * dark);
        let solid = 1.0 - 0.25 * dark;
        if sizes.is_point(v.people) {
            paint.point(*at, size, colour(v.origin), solid);
        } else {
            paint.mark(*at, size, colour(v.origin), solid);
        }
    }
    if let Some((_, v, at)) = seen.iter().find(|(n, ..)| Some(*n) == watched) {
        let size = if v.over.is_some() {
            sizes.empty()
        } else {
            sizes.radius(v.people)
        };
        paint.circle(*at, size + 5.0, 3.6, Color::srgba(0.0, 0.0, 0.0, 0.55));
        paint.circle(*at, size + 5.0, 1.7, crate::ui::theme::ACTIVE);
    }
    paint
}

/// How near a click must be to the middle of a village's mark, pixels.
const PICK_PX: f32 = 12.0;

/// The village under the pointer: the nearest one lived in, else an empty one.
pub fn pick(snapshot: &Snapshot, lens: &Lens, pointer: Vec2) -> Option<u32> {
    let sizes = Sizes::of(&snapshot.villages, lens.height_km());
    let under = snapshot.villages.iter().enumerate().filter_map(|(n, v)| {
        let away = lens.pixel(on_ground(v))?.distance(pointer);
        let reach = PICK_PX.max(sizes.radius(v.people) + 3.0);
        (away <= reach).then_some((v.over.is_some(), away, n as u32))
    });
    under
        .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))
        .map(|(.., n)| n)
}
