//! The map of the four lands and what is on the roads between them.
//!
//! One page over the world, drawn like an old map: the lands as places with
//! their people, store and weather, the six ways with their length in days, a
//! mark for every journey at its true share of the way, and the same journeys
//! in words beside it. Choosing a land goes there. The lie of the places and
//! the bends of the ways are decoration: the sim knows ways as days only.

use bevy::asset::RenderAssetUsages;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::UiScale;
use bevy::ui_widgets::{ScrollArea, observe};
use kepler_sim::clock::{DAY, Tick};
use kepler_sim::road::{Journey, Load, way};
use kepler_sim::world::Regime;
use kepler_sim::{Homeland, World};

use super::life::Life;
use super::{PointerOnUi, date_text, label};
use crate::bridge::{Phase, Timeline};
use crate::keys::{Act, Acts, CAMERA};
use crate::moving::{Leave, Travel};
use crate::screen::playing;

/// The page is laid out in these units and scaled to the window.
const PAGE: Vec2 = Vec2::new(1600.0, 900.0);
/// Where the map ends and the list begins.
const LIST_X: f32 = 1118.0;
/// The places, in the order of `Homeland::ALL`: valley, desert, woods, snow.
/// Each lies the way its track leaves the others' villages, roughly.
const PLACES: [Vec2; 4] = [
    Vec2::new(465.0, 415.0),
    Vec2::new(215.0, 660.0),
    Vec2::new(880.0, 560.0),
    Vec2::new(810.0, 185.0),
];
/// The six ways, with the point each bends towards.
const WAYS: [(usize, usize, Vec2); 6] = [
    (0, 1, Vec2::new(300.0, 500.0)),
    (0, 2, Vec2::new(690.0, 440.0)),
    (0, 3, Vec2::new(600.0, 260.0)),
    (1, 2, Vec2::new(560.0, 800.0)),
    (1, 3, Vec2::new(60.0, 20.0)),
    (2, 3, Vec2::new(1000.0, 360.0)),
];
/// How far to the right of its way a mark travels.
const BESIDE: f32 = 13.0;
const MARK: f32 = 34.0;

const INK: Color = Color::srgb(0.17, 0.12, 0.08);
const FADED: Color = Color::srgb(0.36, 0.29, 0.21);
const PAPER: Color = Color::srgb(0.90, 0.84, 0.70);
const CARD: Color = Color::srgba(0.93, 0.88, 0.76, 0.94);
const RUBRIC: Color = Color::srgb(0.55, 0.17, 0.10);

/// Where the way from one land to another is at `share` of it, and the direction
/// of going there.
fn along(from: Homeland, to: Homeland, share: f32) -> (Vec2, Vec2) {
    let (from, to) = (from as usize, to as usize);
    let Some(&(a, _, bend)) = WAYS
        .iter()
        .find(|w| (w.0, w.1) == (from.min(to), from.max(to)))
    else {
        return (PLACES[from], Vec2::X);
    };
    let back = a != from;
    let t = if back { 1.0 - share } else { share };
    let (p, q) = (PLACES[a], PLACES[from ^ to ^ a]);
    let at = p.lerp(bend, t).lerp(bend.lerp(q, t), t);
    let dir = (bend - p).lerp(q - bend, t).normalize_or(Vec2::X);
    (at, if back { -dir } else { dir })
}

/// The part of a way between the two names' cards.
const SHOWN_SHARE: (f32, f32) = (0.11, 0.89);

/// The share of its way a journey has behind it.
pub fn share(journey: &Journey, now: f64) -> f32 {
    let whole = (journey.arrives - journey.set_out).max(1) as f64;
    ((now - journey.set_out as f64) / whole).clamp(0.0, 1.0) as f32
}

/// Where the mark of a journey sits on the page.
fn mark_at(journey: &Journey, now: f64) -> Vec2 {
    let t = SHOWN_SHARE.0.lerp(SHOWN_SHARE.1, share(journey, now));
    let (at, dir) = along(journey.from, journey.to, t);
    at + Vec2::new(-dir.y, dir.x) * BESIDE
}

fn place(land: Homeland) -> &'static str {
    land.profile().place
}

fn count(n: i64, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

fn weight(grams: i64) -> String {
    if grams >= 1_000_000 {
        format!("{:.1} t", grams as f64 / 1e6)
    } else {
        format!("{} kg", grams / 1_000)
    }
}

/// One journey in a sentence.
pub fn words(journey: &Journey, now: Tick) -> String {
    let (from, to) = (place(journey.from), place(journey.to));
    let left = (journey.arrives - now + DAY - 1) / DAY;
    let left = format!("{} to go", count(left.max(1), "day"));
    let people = count(journey.people().len() as i64, "person").replace("persons", "people");
    match &journey.load {
        Load::Family(f) => format!(
            "The {} household, {people}, from {from} to {to}, {left}",
            f.surname
        ),
        Load::FamilyHome(f) => format!(
            "The {} household, {people}, turned away at {from} and going home to {to}, {left}",
            f.surname
        ),
        Load::Caravan { .. } => format!(
            "A caravan with {} of food, from {from} to {to}, {left}",
            weight(journey.food)
        ),
        Load::CaravanHome if journey.food >= 1_000 => format!(
            "A caravan going home from {from} to {to} with {} unsold, {left}",
            weight(journey.food)
        ),
        Load::CaravanHome => format!("A caravan going home empty from {from} to {to}, {left}"),
    }
}

/// The store in words.
pub fn store(world: &World) -> String {
    match i64::from(world.economy.days_of_food) {
        ..=0 => "the store is empty".into(),
        days @ 1..14 => format!("food for {}", count(days, "day")),
        days @ 14..60 => format!("food for {}", count(days / 7, "week")),
        days => format!("food for {}", count(days / 30, "month")),
    }
}

/// The weather in a word.
pub fn weather(world: &World) -> &'static str {
    let now = &world.weather;
    let freezing = now.temperature_c < 0.0;
    match now.regime {
        _ if now.rain_um_h > 0 && freezing => "snowing",
        _ if now.rain_um_h > 0 => "rain",
        _ if freezing => "frost",
        Regime::Drought => "drought",
        _ if now.cloud > 0.6 => "overcast",
        _ if now.cloud > 0.25 => "cloudy",
        _ => "clear",
    }
}

// ---- the drawing -----------------------------------------------------------

/// A picture being painted, in page units.
struct Canvas {
    data: Vec<u8>,
    wide: usize,
    high: usize,
}

impl Canvas {
    fn new(size: Vec2, fill: [u8; 4]) -> Self {
        let (wide, high) = (size.x as usize, size.y as usize);
        Self {
            data: fill.repeat(wide * high),
            wide,
            high,
        }
    }

    fn blend(&mut self, x: usize, y: usize, colour: [f32; 3], cover: f32) {
        let i = (y * self.wide + x) * 4;
        let Some(pixel) = self.data.get_mut(i..i + 4) else {
            return;
        };
        let under = f32::from(pixel[3]) / 255.0;
        let over = cover + under * (1.0 - cover);
        for (k, c) in colour.iter().enumerate() {
            let below = f32::from(pixel[k]) / 255.0;
            let mixed = (c * cover + below * under * (1.0 - cover)) / over.max(1e-3);
            pixel[k] = (mixed * 255.0).round() as u8;
        }
        pixel[3] = (over * 255.0).round() as u8;
    }

    /// Paint where `inside` says how many units a point is within the shape.
    fn paint(
        &mut self,
        (min, max): (Vec2, Vec2),
        colour: [f32; 3],
        alpha: f32,
        inside: impl Fn(Vec2) -> f32,
    ) {
        let low = (min - 1.5).max(Vec2::ZERO).as_uvec2();
        let high = (max + 2.5)
            .max(Vec2::ZERO)
            .min(Vec2::new(self.wide as f32, self.high as f32))
            .as_uvec2();
        for y in low.y..high.y {
            for x in low.x..high.x {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let cover = (inside(p) + 0.5).clamp(0.0, 1.0) * alpha;
                if cover > 0.0 {
                    self.blend(x as usize, y as usize, colour, cover);
                }
            }
        }
    }

    /// A pen stroke through points, `width` thick.
    fn stroke(&mut self, points: &[Vec2], width: f32, colour: [f32; 3], alpha: f32) {
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let half = width * 0.5;
            self.paint((a.min(b) - half, a.max(b) + half), colour, alpha, |p| {
                let ab = b - a;
                let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
                half - p.distance(a + ab * t)
            });
        }
    }

    fn disc(&mut self, at: Vec2, r: f32, colour: [f32; 3], alpha: f32) {
        self.paint((at - r, at + r), colour, alpha, |p| r - p.distance(at));
    }

    fn ring(&mut self, at: Vec2, r: f32, width: f32, colour: [f32; 3]) {
        self.paint((at - r - width, at + r + width), colour, 1.0, |p| {
            width * 0.5 - (p.distance(at) - r).abs()
        });
    }

    fn rect(&mut self, min: Vec2, max: Vec2, colour: [f32; 3], alpha: f32) {
        let (mid, half) = ((min + max) * 0.5, (max - min) * 0.5);
        self.paint((min, max), colour, alpha, |p| {
            -((p - mid).abs() - half).max_element()
        });
    }

    /// A filled triangle, corners in either order.
    fn triangle(&mut self, [a, b, c]: [Vec2; 3], colour: [f32; 3], alpha: f32) {
        let turn = (b - a).perp_dot(c - a).signum();
        let edge = move |p: Vec2, q: Vec2, at: Vec2| {
            turn * (q - p).perp_dot(at - p) / p.distance(q).max(1e-3)
        };
        let (min, max) = (a.min(b).min(c), a.max(b).max(c));
        self.paint((min, max), colour, alpha, |p| {
            edge(a, b, p).min(edge(b, c, p)).min(edge(c, a, p))
        });
    }

    fn image(self) -> Image {
        Image::new(
            Extent3d {
                width: self.wide as u32,
                height: self.high as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            self.data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        )
    }
}

const PEN: [f32; 3] = [0.24, 0.17, 0.11];
const PAPER_RGB: [f32; 3] = [0.89, 0.83, 0.68];
const WASH_GREEN: [f32; 3] = [0.47, 0.50, 0.27];
const WASH_SAND: [f32; 3] = [0.80, 0.60, 0.30];
const WASH_WOOD: [f32; 3] = [0.25, 0.37, 0.22];
const WASH_ICE: [f32; 3] = [0.55, 0.66, 0.74];
const WATER: [f32; 3] = [0.27, 0.40, 0.47];

/// A repeatable number in 0..1.
fn hash(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / (1u32 << 24) as f32
}

fn noise(p: Vec2) -> f32 {
    let (i, j) = (p.x.floor() as u32, p.y.floor() as u32);
    let t = p - p.floor();
    let t = t * t * (Vec2::splat(3.0) - 2.0 * t);
    let low = hash(i, j).lerp(hash(i + 1, j), t.x);
    let high = hash(i, j + 1).lerp(hash(i + 1, j + 1), t.x);
    low.lerp(high, t.y)
}

/// The paper, browned at the edges, with its fibres and stains.
fn parchment() -> Canvas {
    let mut page = Canvas::new(PAGE, [0, 0, 0, 255]);
    let (wide, high) = (page.wide, page.high);
    for y in 0..high {
        for x in 0..wide {
            let p = Vec2::new(x as f32, y as f32);
            let stain =
                0.6 * noise(p / 260.0) + 0.3 * noise(p / 80.0 + 7.0) + 0.1 * noise(p / 17.0);
            let fibre = noise(Vec2::new(p.x / 9.0, p.y / 1.7)) - 0.5;
            let speck = hash(x as u32, y as u32) - 0.5;
            let rim = (p.x.min(wide as f32 - p.x)).min(p.y.min(high as f32 - p.y));
            let age = 1.0 - (rim / 110.0).clamp(0.0, 1.0);
            let shade = 1.0 + 0.16 * (stain - 0.5) + 0.03 * fibre + 0.035 * speck;
            let colour = [0.885, 0.815, 0.665];
            let brown = [0.55, 0.40, 0.22];
            let i = (y * wide + x) * 4;
            for k in 0..3 {
                let c = colour[k] * shade;
                let c = c + (brown[k] - c) * age * age * 0.75;
                page.data[i + k] = (c.clamp(0.0, 1.0) * 255.0) as u8;
            }
        }
    }
    page
}

/// A soft wash of colour with a ragged edge.
fn wash(page: &mut Canvas, at: Vec2, size: Vec2, colour: [f32; 3], alpha: f32) {
    let round = size.max_element() * 1.3;
    page.paint((at - round, at + round), colour, alpha, |p| {
        let q = (p - at) / size;
        let ragged = 0.45 * (noise(p / 47.0) - 0.5) + 0.2 * (noise(p / 13.0) - 0.5);
        (1.0 - q.length() + ragged) * 26.0
    });
}

fn curve(a: Vec2, bend: Vec2, b: Vec2, steps: usize) -> Vec<Vec2> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            a.lerp(bend, t).lerp(bend.lerp(b, t), t)
        })
        .collect()
}

/// A wandering river as two thin banks.
fn stream(page: &mut Canvas, points: &[Vec2]) {
    let mut line = Vec::new();
    for pair in points.windows(2) {
        for k in 0..14 {
            let t = k as f32 / 14.0;
            let p = pair[0].lerp(pair[1], t);
            line.push(p + Vec2::new(noise(p / 41.0) - 0.5, noise(p / 37.0 + 3.0) - 0.5) * 26.0);
        }
    }
    page.stroke(&line, 7.0, WATER, 0.55);
    page.stroke(&line, 2.0, [0.80, 0.80, 0.70], 0.5);
}

/// A spruce as an engraver draws it: boughs hung from a trunk, over a thin wash.
fn fir(page: &mut Canvas, foot: Vec2, tall: f32) {
    let top = foot - Vec2::Y * tall;
    let wide = Vec2::X * tall * 0.3;
    let low = foot - Vec2::Y * 3.0;
    page.triangle([top, low - wide, low + wide], WASH_WOOD, 0.38);
    page.stroke(&[top, foot + Vec2::Y * 2.0], 1.1, PEN, 0.85);
    let boughs = 6;
    for i in 1..=boughs {
        let t = i as f32 / boughs as f32;
        let from = top.lerp(low, t - 0.09);
        for side in [-1.0, 1.0] {
            let ragged = 0.8 + 0.4 * hash(i + (foot.x as u32), (side > 0.0) as u32 + foot.y as u32);
            let tip = from + Vec2::new(side * wide.x * t * ragged, tall * 0.1);
            // The side away from the light is drawn the heavier.
            let pen = if side > 0.0 { 1.5 } else { 0.9 };
            page.stroke(&[from, from.lerp(tip, 0.5) + Vec2::Y, tip], pen, PEN, 0.75);
        }
    }
}

/// A broad tree: a scalloped crown, shaded on one side, on a short trunk.
fn oak(page: &mut Canvas, foot: Vec2, r: f32) {
    let crown = foot - Vec2::Y * (r + 3.0);
    page.disc(crown, r * 1.05, PAPER_RGB, 0.9);
    page.disc(crown, r * 1.05, WASH_GREEN, 0.4);
    let lobes = 7;
    for i in 0..lobes {
        let a = i as f32 / lobes as f32 * std::f32::consts::TAU;
        let next = a + std::f32::consts::TAU / lobes as f32;
        let p = crown + Vec2::from_angle(a) * r;
        let q = crown + Vec2::from_angle(next) * r;
        let out = crown + Vec2::from_angle((a + next) * 0.5) * r * 1.4;
        page.stroke(&curve(p, out, q, 6), 1.0, PEN, 0.75);
    }
    for k in 0..3 {
        let x = r * (0.15 + 0.25 * k as f32);
        let line = [
            crown + Vec2::new(x, -r * 0.1),
            crown + Vec2::new(x - r * 0.25, r * 0.6),
        ];
        page.stroke(&line, 0.9, PEN, 0.55);
    }
    page.stroke(&[crown + Vec2::Y * r, foot + Vec2::Y], 1.3, PEN, 0.85);
}

/// A mountain: a broken ridge, the side away from the light hatched.
fn peak(page: &mut Canvas, foot: Vec2, wide: f32, tall: f32) {
    let seed = (foot.x as u32) * 31 + foot.y as u32;
    let top = foot - Vec2::Y * tall;
    let flank = |end: Vec2, salt: u32| {
        (0..=6)
            .map(|i| {
                let t = i as f32 / 6.0;
                let p = top.lerp(end, t);
                let sag = if i == 0 || i == 6 { 0.0 } else { 1.0 };
                let rough = (hash(seed, salt + i) - 0.5) * tall * 0.13;
                p + Vec2::new(rough * 0.4, rough + sag * tall * 0.09 * (t * 3.1).sin())
            })
            .collect::<Vec<_>>()
    };
    let left = flank(foot - Vec2::X * wide, 10);
    let right = flank(foot + Vec2::X * wide, 30);
    // What stands before hides what stands behind.
    for side in [&left, &right] {
        for pair in side.windows(2) {
            page.triangle([pair[0], pair[1], foot], [0.92, 0.89, 0.80], 0.97);
        }
    }
    for pair in right.windows(2) {
        page.triangle([pair[0], pair[1], foot], WASH_ICE, 0.22);
    }
    for i in 0..10 {
        let t = 0.08 + i as f32 * 0.088;
        let at = right[((t * 6.0) as usize).min(5)]
            .lerp(right[((t * 6.0) as usize).min(5) + 1], (t * 6.0).fract());
        let long = (foot.y - at.y) * (0.45 + 0.3 * hash(seed, 50 + i));
        page.stroke(&[at, at + Vec2::new(-long * 0.35, long)], 0.9, PEN, 0.6);
    }
    let spine = [
        top,
        top + Vec2::new(wide * 0.1, tall * 0.33),
        top + Vec2::new(-wide * 0.04, tall * 0.58),
    ];
    page.stroke(&spine, 1.1, PEN, 0.65);
    page.stroke(&left, 1.5, PEN, 0.9);
    page.stroke(&right, 1.5, PEN, 0.9);
}

fn dune(page: &mut Canvas, at: Vec2, wide: f32) {
    let crest = curve(
        at - Vec2::X * wide,
        at - Vec2::Y * wide * 0.8,
        at + Vec2::X * wide,
        14,
    );
    page.stroke(&crest, 1.6, PEN, 0.7);
    let lee = curve(
        at - Vec2::Y * wide * 0.4,
        at + Vec2::new(wide * 0.1, -wide * 0.1),
        at + Vec2::new(wide * 0.45, wide * 0.05),
        8,
    );
    page.stroke(&lee, 1.2, PEN, 0.45);
}

fn palm(page: &mut Canvas, foot: Vec2, tall: f32) {
    let top = foot + Vec2::new(tall * 0.15, -tall);
    page.stroke(
        &curve(foot, foot + Vec2::new(-tall * 0.05, -tall * 0.6), top, 8),
        2.2,
        PEN,
        0.85,
    );
    for (x, y) in [
        (-0.55, 0.15),
        (-0.4, -0.3),
        (0.05, -0.45),
        (0.45, -0.25),
        (0.55, 0.2),
    ] {
        let tip = top + Vec2::new(x, y) * tall;
        let leaf = curve(top, top + Vec2::new(x * 0.5, y - 0.25) * tall, tip, 8);
        page.stroke(&leaf, 2.0, [0.30, 0.38, 0.18], 0.9);
    }
}

/// Spots around a place, clear of its card and of one another, top to bottom so
/// that the nearer covers the farther.
fn scatter(centre: Vec2, size: Vec2, many: u32, salt: u32) -> Vec<Vec2> {
    let mut spots: Vec<Vec2> = Vec::new();
    for i in 0..many * 4 {
        let q = Vec2::new(hash(i, salt), hash(i, salt + 1)) * 2.0 - 1.0;
        let p = centre + q * size;
        let card = ((p - centre - Vec2::Y * 52.0).abs() - Vec2::new(112.0, 66.0)).max_element();
        let way_clear = WAYS.iter().all(|w| {
            curve(PLACES[w.0], w.2, PLACES[w.1], 40)
                .iter()
                .all(|c| c.distance(p - Vec2::Y * 9.0) > 26.0)
        });
        let apart = spots.iter().all(|s| s.distance(p) > 26.0);
        if q.length() < 1.0 && card > 8.0 && way_clear && apart && (spots.len() as u32) < many {
            spots.push(p);
        }
    }
    spots.sort_by(|a, b| a.y.total_cmp(&b.y));
    spots
}

/// The whole page without its words and marks.
fn drawing() -> Image {
    let mut page = parchment();
    let [valley, desert, woods, snow] = PLACES;

    wash(&mut page, valley, Vec2::new(190.0, 150.0), WASH_GREEN, 0.28);
    wash(&mut page, desert, Vec2::new(200.0, 170.0), WASH_SAND, 0.36);
    wash(&mut page, woods, Vec2::new(205.0, 175.0), WASH_WOOD, 0.24);
    wash(&mut page, snow, Vec2::new(210.0, 140.0), WASH_ICE, 0.34);

    let river = |page: &mut Canvas, at: Vec2, points: &[(f32, f32)]| {
        let points: Vec<Vec2> = points.iter().map(|p| at + Vec2::from(*p)).collect();
        stream(page, &points);
    };
    river(
        &mut page,
        valley,
        &[
            (-190.0, -150.0),
            (-105.0, -55.0),
            (-95.0, 40.0),
            (-20.0, 135.0),
            (40.0, 165.0),
        ],
    );
    river(
        &mut page,
        desert,
        &[(-190.0, 30.0), (-90.0, 45.0), (-30.0, 140.0), (70.0, 190.0)],
    );
    river(
        &mut page,
        woods,
        &[(190.0, -100.0), (115.0, 0.0), (120.0, 110.0), (30.0, 210.0)],
    );
    river(
        &mut page,
        snow,
        &[(-60.0, -130.0), (-125.0, -40.0), (-160.0, 60.0)],
    );

    // Fields in the valley, ploughed this way and that.
    for (i, at) in scatter(valley, Vec2::new(165.0, 125.0), 7, 11)
        .into_iter()
        .enumerate()
    {
        let size = Vec2::new(20.0, 13.0);
        page.rect(at - size, at + size, WASH_SAND, 0.25);
        for k in 0..6 {
            let x = -size.x + 8.0 * k as f32;
            let slant = if i % 2 == 0 { 7.0 } else { -7.0 };
            let line = [
                at + Vec2::new(x, -size.y),
                at + Vec2::new(x + slant, size.y),
            ];
            page.stroke(&line, 1.0, PEN, 0.45);
        }
    }
    for (i, at) in scatter(valley, Vec2::new(200.0, 160.0), 22, 3)
        .into_iter()
        .enumerate()
    {
        oak(&mut page, at, 7.0 + 4.0 * hash(i as u32, 8));
    }
    for (i, at) in scatter(desert, Vec2::new(195.0, 165.0), 26, 21)
        .into_iter()
        .enumerate()
    {
        dune(&mut page, at, 17.0 + 14.0 * hash(i as u32, 9));
    }
    for at in [
        (125.0, -12.0),
        (152.0, 12.0),
        (-140.0, -25.0),
        (132.0, 62.0),
    ] {
        palm(&mut page, desert + Vec2::from(at), 34.0);
    }
    for (i, at) in scatter(woods, Vec2::new(205.0, 180.0), 75, 31)
        .into_iter()
        .enumerate()
    {
        fir(&mut page, at, 23.0 + 12.0 * hash(i as u32, 10));
    }
    for (i, at) in scatter(snow, Vec2::new(215.0, 135.0), 20, 41)
        .into_iter()
        .enumerate()
    {
        let tall = 28.0 + 30.0 * hash(i as u32, 12);
        peak(&mut page, at, tall * 0.75, tall);
    }
    // Hills between the lands.
    for (i, (x, y)) in [
        (90.0, 330.0),
        (130.0, 355.0),
        (600.0, 660.0),
        (640.0, 640.0),
        (380.0, 140.0),
        (415.0, 160.0),
        (1040.0, 700.0),
        (330.0, 800.0),
    ]
    .into_iter()
    .enumerate()
    {
        dune(&mut page, Vec2::new(x, y), 20.0 + 8.0 * hash(i as u32, 13));
    }

    // The ways, dashed.
    for (a, b, bend) in WAYS {
        let points = curve(PLACES[a], bend, PLACES[b], 200);
        let mut run = 0.0;
        for pair in points.windows(2) {
            run += pair[0].distance(pair[1]);
            if run % 17.0 < 11.0 {
                page.stroke(pair, 3.0, [0.42, 0.17, 0.10], 0.85);
            }
        }
    }
    for at in PLACES {
        page.disc(at, 11.0, [0.92, 0.86, 0.72], 1.0);
        page.ring(at, 11.0, 2.5, PEN);
        page.disc(at, 4.5, [0.45, 0.14, 0.09], 1.0);
    }

    // A compass rose.
    let rose = Vec2::new(1035.0, 795.0);
    page.ring(rose, 34.0, 1.2, PEN);
    page.ring(rose, 28.0, 0.8, PEN);
    for k in 0..8 {
        let dir = Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_4);
        let long = if k % 2 == 0 { 52.0 } else { 30.0 };
        let side = dir.perp() * 7.0;
        page.triangle([rose + dir * long, rose + side, rose], PEN, 0.85);
        page.triangle(
            [rose + dir * long, rose - side, rose],
            [0.80, 0.68, 0.45],
            0.95,
        );
        page.stroke(
            &[rose - side, rose + dir * long, rose + side],
            1.0,
            PEN,
            0.8,
        );
    }

    // A double frame, and a rule before the list.
    for (inset, width) in [(16.0, 3.5), (24.0, 1.2)] {
        let (a, b) = (Vec2::splat(inset), PAGE - inset);
        let frame = [a, Vec2::new(b.x, a.y), b, Vec2::new(a.x, b.y), a];
        page.stroke(&frame, width, PEN, 0.85);
    }
    for (off, width) in [(0.0, 2.0), (6.0, 0.9)] {
        let x = LIST_X + off;
        page.stroke(
            &[Vec2::new(x, 24.0), Vec2::new(x, PAGE.y - 24.0)],
            width,
            PEN,
            0.8,
        );
    }
    page.image()
}

/// The marks: a family as two figures on a round seal, a caravan as a cart on a
/// square one.
fn mark_picture(family: bool) -> Image {
    const SIDE: f32 = 68.0;
    let mut mark = Canvas::new(Vec2::splat(SIDE), [0; 4]);
    let mid = Vec2::splat(SIDE * 0.5);
    let paper = [0.95, 0.91, 0.80];
    if family {
        mark.disc(mid, 31.0, paper, 1.0);
        mark.ring(mid, 30.0, 4.0, [0.45, 0.14, 0.09]);
        for (x, size) in [(-8.0, 1.0), (11.0, 0.74)] {
            let foot = mid + Vec2::new(x, 17.0);
            let head = foot - Vec2::Y * 28.0 * size;
            mark.disc(head, 6.0 * size, PEN, 1.0);
            let neck = head + Vec2::Y * 6.0 * size;
            let hem = Vec2::X * 10.0 * size;
            mark.triangle([neck, foot - hem, foot + hem], PEN, 1.0);
        }
    } else {
        mark.rect(Vec2::splat(4.0), Vec2::splat(SIDE - 4.0), PEN, 1.0);
        mark.rect(Vec2::splat(8.0), Vec2::splat(SIDE - 8.0), paper, 1.0);
        // Sacks, bed, wheel and shafts.
        for (x, y) in [(-10.0, -10.0), (2.0, -12.0), (-3.0, -15.0)] {
            mark.disc(mid + Vec2::new(x, y), 7.0, PEN, 1.0);
        }
        mark.rect(
            mid + Vec2::new(-20.0, -7.0),
            mid + Vec2::new(10.0, 6.0),
            PEN,
            1.0,
        );
        mark.stroke(
            &[mid + Vec2::new(8.0, 3.0), mid + Vec2::new(23.0, -4.0)],
            3.5,
            PEN,
            1.0,
        );
        let hub = mid + Vec2::new(-6.0, 9.0);
        mark.disc(hub, 11.0, paper, 1.0);
        mark.ring(hub, 10.0, 3.5, PEN);
        mark.disc(hub, 3.0, PEN, 1.0);
    }
    mark.image()
}

// ---- the page --------------------------------------------------------------

/// The pictures, painted the first time the map is opened.
#[derive(Resource)]
struct Pictures {
    page: Handle<Image>,
    family: Handle<Image>,
    caravan: Handle<Image>,
}

/// Whether the map is up, and what on it the keyboard is at.
#[derive(Resource, Default)]
pub struct Map {
    pub open: bool,
    /// 0 to 3 are the lands, then the journeys.
    focus: Option<usize>,
    /// What the standing page was built from.
    built: Option<Built>,
}

#[derive(Clone, PartialEq)]
struct Built {
    /// Of the page, before the size of the interface is applied.
    height: f32,
    /// The size of the interface.
    scale: f32,
    visit: u32,
    journeys: Vec<u32>,
}

#[derive(Component)]
struct MapRoot;

/// The mark of a journey.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapMark(pub u32);

/// A journey's line in the list.
#[derive(Component)]
struct Row(u32);

#[derive(Component)]
struct Place(Homeland);

#[derive(Component, Clone, Copy)]
enum Words {
    Date,
    Heading,
    Land(Homeland),
    Row(u32),
    Hint,
}

impl Map {
    pub(super) fn close(&mut self) {
        self.open = false;
        self.focus = None;
    }
}

/// Open and close by key. Escape is taken, so that it does not bring up the
/// pause menu as well.
fn keys(
    mut heard: ParamSet<(Acts, ResMut<ButtonInput<KeyCode>>)>,
    mut map: ResMut<Map>,
    mut travel: ResMut<Travel>,
    timeline: Res<Timeline>,
    life: Option<Res<Life>>,
) {
    // No page of the god's stays in a life.
    if life.is_some_and(|l| l.on()) && map.open {
        map.close();
    }
    let acts = heard.p0();
    let (toggle, escape) = (acts.just(Act::Map), acts.escape());
    let moved = CAMERA.map(|act| acts.key(act));
    let mut input = heard.p1();
    if toggle {
        if map.open {
            map.close();
        } else {
            map.open = true;
        }
        return;
    }
    if !map.open {
        return;
    }
    if escape {
        map.close();
        input.clear_just_pressed(KeyCode::Escape);
        return;
    }
    let lands: Vec<Homeland> = timeline.lands().collect();
    let journeys = timeline.realm().map_or(0, |r| r.road().under_way.len());
    let many = lands.len() + journeys;
    let shift = input.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let forward = [KeyCode::ArrowRight, KeyCode::ArrowDown];
    let back = [KeyCode::ArrowLeft, KeyCode::ArrowUp];
    let tab = input.just_pressed(KeyCode::Tab);
    let step = if (tab && !shift) || input.any_just_pressed(forward) {
        1
    } else if (tab && shift) || input.any_just_pressed(back) {
        many - 1
    } else {
        0
    };
    if step > 0 {
        let from = map.focus.unwrap_or(if step == 1 { many - 1 } else { 0 });
        map.focus = Some((from + step) % many);
    }
    // The camera behind the page stays where it was.
    for key in forward.into_iter().chain(back).chain(moved) {
        input.reset(key);
    }
    if input.just_pressed(KeyCode::Enter)
        && let Some(&land) = map.focus.and_then(|f| lands.get(f))
    {
        travel.to(land);
        map.close();
        input.clear_just_pressed(KeyCode::Enter);
    }
}

/// The world behind the page takes no clicks.
fn guard(map: Res<Map>, mut on_ui: ResMut<PointerOnUi>) {
    if map.open {
        on_ui.set_if_neq(PointerOnUi(true));
    }
}

fn leave_with_the_land(mut map: ResMut<Map>) {
    map.close();
}

/// Build the page when it is opened or its parts change; take it down when shut.
fn build(
    mut commands: Commands,
    mut map: ResMut<Map>,
    timeline: Res<Timeline>,
    windows: Query<&Window>,
    scale: Option<Res<UiScale>>,
    pictures: Option<Res<Pictures>>,
    mut images: ResMut<Assets<Image>>,
    roots: Query<Entity, With<MapRoot>>,
) {
    let size = windows.iter().next().map_or(Vec2::new(1600.0, 900.0), |w| {
        Vec2::new(w.width(), w.height())
    });
    // Every length below is multiplied by this once more when it is laid out.
    let scale = scale.map_or(1.0, |s| s.0).max(0.1);
    let under_way = timeline
        .realm()
        .map_or(&[][..], |r| &r.road().under_way[..]);
    let wanted = map.open.then(|| Built {
        height: size.y.min(size.x * PAGE.y / PAGE.x).floor() / scale,
        scale,
        visit: timeline.visit(),
        journeys: under_way.iter().map(|j| j.id).collect(),
    });
    let standing = !roots.is_empty();
    if map.built == wanted && standing == wanted.is_some() {
        return;
    }
    for root in &roots {
        commands.entity(root).despawn();
    }
    map.built.clone_from(&wanted);
    let Some(wanted) = wanted else { return };
    if map.focus.is_some_and(|f| f >= 4 + under_way.len()) {
        map.focus = None;
    }
    let pictures = match pictures {
        Some(p) => (p.page.clone(), p.family.clone(), p.caravan.clone()),
        None => {
            let made = Pictures {
                page: images.add(drawing()),
                family: images.add(mark_picture(true)),
                caravan: images.add(mark_picture(false)),
            };
            let handles = (made.page.clone(), made.family.clone(), made.caravan.clone());
            commands.insert_resource(made);
            handles
        }
    };
    page(
        &mut commands,
        &timeline,
        under_way,
        wanted.height / PAGE.y,
        scale,
        pictures,
    );
}

/// A node at `at` in page units, `k` pixels each.
fn at(k: f32, at: Vec2, size: Vec2) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(at.x * k),
        top: px(at.y * k),
        width: px(size.x * k),
        height: px(size.y * k),
        ..default()
    }
}

/// Words centred in a box.
fn centred(k: f32, top_left: Vec2, size: Vec2) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..at(k, top_left, size)
    }
}

fn page(
    commands: &mut Commands,
    timeline: &Timeline,
    under_way: &[Journey],
    k: f32,
    scale: f32,
    (paper, family, caravan): (Handle<Image>, Handle<Image>, Handle<Image>),
) {
    // Small windows keep their letters legible.
    let font = |size: f32| (size * k).max(size * 0.86 / scale);
    let root = commands
        .spawn((
            MapRoot,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgb(0.07, 0.055, 0.04)),
            // Below the menus.
            GlobalZIndex(40),
        ))
        .id();
    let sheet = commands
        .spawn((
            Node {
                width: px(PAGE.x * k),
                height: px(PAGE.y * k),
                ..default()
            },
            ImageNode::new(paper),
            BackgroundColor(PAPER),
            ChildOf(root),
        ))
        .id();

    commands.spawn((
        centred(k, Vec2::new(40.0, 34.0), Vec2::new(330.0, 70.0)),
        ChildOf(sheet),
        children![
            label("THE FOUR LANDS", font(27.0), INK),
            (Words::Date, label("", font(15.0), FADED)),
        ],
    ));
    commands.spawn((
        centred(k, Vec2::new(1015.0, 718.0), Vec2::new(40.0, 22.0)),
        ChildOf(sheet),
        children![label("N", font(17.0), INK)],
    ));

    for (a, b, bend) in WAYS {
        let (a, b) = (Homeland::ALL[a], Homeland::ALL[b]);
        let days = count(way(a, b), "day");
        let (p, q) = (PLACES[a as usize], PLACES[b as usize]);
        let mid = 0.25 * p + 0.5 * bend + 0.25 * q;
        let size = Vec2::new(74.0, 23.0);
        commands.spawn((
            Node {
                border_radius: BorderRadius::all(px(11.0 * k)),
                ..centred(k, mid - size * 0.5, size)
            },
            BackgroundColor(CARD),
            ChildOf(sheet),
            children![label(days, font(14.0), RUBRIC)],
        ));
    }

    for land in timeline.lands() {
        let size = Vec2::new(208.0, 92.0);
        let top_left = PLACES[land as usize] + Vec2::new(-size.x * 0.5, 18.0);
        let mut name = place(land).trim_start_matches("the ").to_string();
        name[..1].make_ascii_uppercase();
        let here = if land == timeline.shown() {
            "you are here"
        } else {
            ""
        };
        commands.spawn((
            Hovered::default(),
            Place(land),
            Node {
                border: UiRect::all(px((1.5 * k).max(1.0))),
                border_radius: BorderRadius::all(px(5.0 * k)),
                ..centred(k, top_left, size)
            },
            BackgroundColor(CARD),
            BorderColor::all(FADED),
            ChildOf(sheet),
            observe(
                move |_: On<PointerClick>, mut travel: ResMut<Travel>, mut map: ResMut<Map>| {
                    travel.to(land);
                    map.close();
                },
            ),
            children![
                label(name, font(21.0), INK),
                (Words::Land(land), label("", font(14.0), INK)),
                label(here, font(12.5), RUBRIC),
            ],
        ));
    }

    let now = timeline.now();
    for journey in under_way {
        let image = if journey.family().is_some() {
            family.clone()
        } else {
            caravan.clone()
        };
        commands.spawn((
            Hovered::default(),
            MapMark(journey.id),
            at(k, mark_at(journey, now) - MARK * 0.5, Vec2::splat(MARK)),
            ImageNode::new(image),
            Outline::new(px(0), px(2), Color::NONE),
            ChildOf(sheet),
        ));
    }

    // What is under way, in words.
    let column = Vec2::new(LIST_X + 28.0, 44.0);
    let wide = PAGE.x - column.x - 40.0;
    commands.spawn((
        centred(k, column, Vec2::new(wide, 40.0)),
        ChildOf(sheet),
        children![(Words::Heading, label("", font(21.0), INK))],
    ));
    let list = commands
        .spawn((
            ScrollArea,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(5.0 * k),
                overflow: Overflow::scroll_y(),
                ..at(k, column + Vec2::Y * 52.0, Vec2::new(wide, 640.0))
            },
            ScrollPosition::default(),
            ChildOf(sheet),
        ))
        .id();
    for journey in under_way {
        let image = if journey.family().is_some() {
            family.clone()
        } else {
            caravan.clone()
        };
        commands.spawn((
            Hovered::default(),
            Row(journey.id),
            Node {
                column_gap: px(9.0 * k),
                padding: UiRect::all(px(4.0 * k)),
                border_radius: BorderRadius::all(px(4.0 * k)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(Color::NONE),
            ChildOf(list),
            children![
                (
                    Node {
                        width: px(23.0 * k),
                        height: px(23.0 * k),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    ImageNode::new(image),
                ),
                (
                    Words::Row(journey.id),
                    label("", font(14.5), INK),
                    Node {
                        flex_shrink: 1.0,
                        ..default()
                    },
                ),
            ],
        ));
    }

    // The line about whatever the pointer or the keys are at.
    commands.spawn((
        centred(k, Vec2::new(column.x, 752.0), Vec2::new(wide, 100.0)),
        ChildOf(sheet),
        children![(Words::Hint, label("", font(15.0), RUBRIC))],
    ));
}

/// Keep the words and the marks as the world is now.
fn keep(
    map: Res<Map>,
    timeline: Res<Timeline>,
    acts: Acts,
    mut texts: Query<(&Words, &mut Text)>,
    mut marks: Query<(&MapMark, &Hovered, &mut Node, &mut Outline)>,
    mut rows: Query<(&Row, &Hovered, &mut BackgroundColor), Without<Place>>,
    mut places: Query<(&Place, &Hovered, &mut BorderColor, &mut BackgroundColor), Without<Row>>,
) {
    if !map.open {
        return;
    }
    let Some(built) = &map.built else { return };
    let k = built.height / PAGE.y;
    let (now, tick) = (timeline.now(), timeline.world().tick);
    let under_way = timeline
        .realm()
        .map_or(&[][..], |r| &r.road().under_way[..]);
    let find = |id| under_way.iter().find(|j| j.id == id);
    let lands = timeline.lands().count();
    let keyed = map.focus.and_then(|f| f.checked_sub(lands));
    let keyed = keyed.and_then(|i| under_way.get(i)).map(|j| j.id);
    let pointed = marks
        .iter()
        .find_map(|(m, h, ..)| h.get().then_some(m.0))
        .or_else(|| rows.iter().find_map(|(r, h, _)| h.get().then_some(r.0)));
    let chosen = pointed.or(keyed);

    for (mark, _, mut node, mut outline) in &mut marks {
        let Some(journey) = find(mark.0) else {
            continue;
        };
        // Those that share a spot fan out a little.
        let alike = under_way
            .iter()
            .take_while(|j| j.id != journey.id)
            .filter(|j| mark_at(j, now).distance(mark_at(journey, now)) < MARK * 0.6)
            .count();
        let spot = mark_at(journey, now) - MARK * 0.5 + Vec2::new(17.0, 13.0) * alike as f32;
        let (left, top) = (px(spot.x * k), px(spot.y * k));
        if node.left != left || node.top != top {
            (node.left, node.top) = (left, top);
        }
        let ring = if chosen == Some(mark.0) {
            Outline::new(px((3.0 * k).max(2.0)), px(2), RUBRIC)
        } else {
            Outline::new(px(0), px(2), Color::NONE)
        };
        outline.set_if_neq(ring);
    }
    for (row, _, mut fill) in &mut rows {
        let colour = if chosen == Some(row.0) {
            Color::srgba(0.55, 0.17, 0.10, 0.18)
        } else {
            Color::NONE
        };
        fill.set_if_neq(BackgroundColor(colour));
    }
    for (place, hovered, mut edge, mut fill) in &mut places {
        let at = map.focus == Some(place.0 as usize) || hovered.get();
        edge.set_if_neq(BorderColor::all(if at { RUBRIC } else { FADED }));
        fill.set_if_neq(BackgroundColor(if at { PAPER } else { CARD }));
    }

    for (what, mut text) in &mut texts {
        let words = match *what {
            Words::Date => date_text(tick),
            Words::Heading => match under_way.len() {
                0 => "Nobody is on the road".into(),
                n => format!("On the road: {n}"),
            },
            Words::Land(land) => timeline.world_of(land).map_or_else(String::new, |w| {
                let people = count(w.residents.len() as i64, "person").replace("persons", "people");
                format!("{people}, {}\n{}", weather(w), store(w))
            }),
            Words::Row(id) => find(id).map_or_else(String::new, |j| self::words(j, tick)),
            Words::Hint => chosen.and_then(find).map_or_else(
                || {
                    format!(
                        "Click a land to go there, or choose with Tab and press Enter. {} or Escape closes the map.",
                        acts.name(Act::Map)
                    )
                },
                |j| self::words(j, tick),
            ),
        };
        if text.0 != words {
            text.0 = words;
        }
    }
}

pub struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Map>()
            .init_resource::<Travel>()
            .add_systems(Leave, leave_with_the_land)
            .add_systems(
                Update,
                (
                    (keys.run_if(playing), guard.after(super::watch_pointer))
                        .chain()
                        .before(Phase::Input),
                    (build, keep).chain().in_set(Phase::Show),
                ),
            );
    }
}

#[cfg(test)]
mod tests;
