//! From the plan and the counts to what is seen: pieces that stand and surfaces that
//! lie. Knows no engine beyond its vectors.
//!
//! Each quarter is drawn by itself and hangs on nothing but its own counts, so the
//! others are kept when one changes. In the distance rows of houses become one
//! piece each, a *mass*, which keeps the number of houses and people in it, their
//! front and their height.
//!
//! `approximate`: how many houses are lived in, empty or fallen and how many people
//! live there is counted. Who of them lives in which house, trees, yards, colours
//! and the shape of what stands apart are not.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{FRAC_PI_2, PI};

use bevy::prelude::*;
use kepler_sim::Homeland;
use kepler_sim::growth::{By, Era, Grown, Growth, MarkKind, NEVER, radians};

use super::faces::{BORDER, Face, Kind, Owner, Way};
use super::geo::{Line, Luck, P, Slab, number, p, turn};
use super::looks::{self, look, paint};
use super::lots::{self, Fabric, Lot};
use super::paving::{End, Floor, Lay, Paving, over};
use super::pieces::{Cover, Kind as Built, Piece, Shape, Skin, Use};
use super::plan::{Apart, City, House, Site, State};
use super::woods;

/// Side of the squares that are shown or left out together, metres.
pub const TILE_M: f32 = 250.0;
/// Side of the squares of surfaces, metres.
const SHEET_M: f64 = 900.0;
/// Side of the squares of paths, metres, and most points of a line that lie in one.
const PATHS_M: f64 = 450.0;
const PATH_POINTS: usize = 24;
/// Side of the squares that say where something is built, metres.
const CELL_M: f64 = 16.0;
/// No ploughland as near as this to a house that stands by itself, metres.
const CROFT_M: f64 = 40.0;
/// How boldly houses of one street are drawn as one.
struct Merging {
    /// Most houses in one, and how far it may reach, metres.
    houses: usize,
    long: f64,
    /// Widest gap that is closed, and how far one house may stand back, metres.
    gap: f64,
    aside: f64,
    /// Bend of the street, radians, and floors between neighbours.
    bend: f64,
    floors: u32,
}

/// Rows where houses touch.
const ROWS: Merging = Merging {
    houses: 9,
    long: 62.0,
    gap: 2.2,
    aside: 2.0,
    bend: 0.12,
    floors: 1,
};
/// Whole sides of a block, for eyes to which a house is a speck.
const SIDES: Merging = Merging {
    houses: 40,
    long: 190.0,
    gap: 40.0,
    aside: 9.0,
    bend: 0.35,
    floors: 5,
};
/// Fields are drawn this far beyond the last houses, metres.
const FARMLAND_M: f64 = 2_600.0;
/// Years in which walls and roofs wear to their worst.
const WORN_YEARS: f32 = 260.0;
/// Half a line of washing, metres.
pub const WASHING_M: f64 = 2.6;
/// From these on a quarter is more than a few farms, houses.
const HOUSES_WITH_A_GREEN: u16 = 40;

/// Where people have built, in cells of [`CELL_M`], 64 of a row in one number.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cells(BTreeMap<(i32, i32), u64>);

impl Cells {
    fn place(at: P) -> ((i32, i32), u64) {
        let [x, y] = [at.x, at.y].map(|v| (v / CELL_M).floor() as i32);
        ((y, x.div_euclid(64)), 1 << x.rem_euclid(64))
    }

    fn add(&mut self, at: P) {
        let (key, bit) = Self::place(at);
        *self.0.entry(key).or_default() |= bit;
    }

    pub fn holds(&self, at: P) -> bool {
        let (key, bit) = Self::place(at);
        self.0.get(&key).is_some_and(|row| row & bit != 0)
    }

    fn add_face(&mut self, face: &Face) {
        let mut y = face.low.y;
        while y < face.high.y + CELL_M {
            let mut x = face.low.x;
            while x < face.high.x + CELL_M {
                if face.holds(p(x, y)) {
                    self.add(p(x, y));
                }
                x += CELL_M / 2.0;
            }
            y += CELL_M / 2.0;
        }
        for at in &face.at {
            self.add(*at);
        }
    }

    pub fn join(&mut self, other: &Self) {
        for (key, row) in &other.0 {
            *self.0.entry(*key).or_default() |= row;
        }
    }
}

/// A street as those see it who are on it.
#[derive(Clone, Debug)]
pub struct Road {
    /// Its middle line, and half its width.
    pub line: Vec<P>,
    pub half: f64,
    /// 0 is dark, 1 a lamp at every corner.
    pub lamps: f32,
    /// People on a metre of it in the middle of the day.
    pub busy: f32,
    /// Share of them who pull a cart.
    pub carts: f32,
    /// How far its paving lies above the ground, metres.
    pub up: f32,
}

impl Road {
    fn len(&self) -> f64 {
        self.line.windows(2).map(|s| s[0].to(s[1])).sum()
    }

    /// Whether any of it lies this near to a point.
    pub fn is_near(&self, at: P, metres: f64) -> bool {
        self.line
            .windows(2)
            .any(|s| super::geo::off(at, s[0], s[1]) < metres)
    }
}

/// Share of the people who are out in the streets in the middle of the day, and
/// the most who find room on a metre of street.
const OUT: f64 = 0.05;
const THRONG: f64 = 0.45;
/// How many times as busy the main streets are.
const MAIN: f64 = 3.5;
/// Share of the people in a street who pull a cart, there and where most is
/// brought in, with so many loads a year.
const CARTS: f64 = 0.03;
const MOST_CARTS: f64 = 0.15;
const MANY_LOADS: f64 = 1_500.0;
/// Half of the paving of a main way, metres, and how many streets that end at each other
/// lie each a little higher than the one before.
const MAIN_M: f64 = 5.2;
const OVER_OLDER: u8 = 3;
/// Ways across the old square: how far from its middle, metres, and up.
const ACROSS_M: [f64; 4] = [8.0, 12.0, 16.0, 20.0];
const SQUARE_M: f64 = 25.0;
const SQUARE_UP_M: f32 = 0.2;
/// How far from the square ways are only trodden while all houses are of wood; the
/// worn ground of the terrain draws them.
const TRODDEN_M: f64 = 270.0;

fn busy(people: f64, metres: f64) -> f32 {
    (OUT * people / metres.max(50.0)).min(THRONG) as f32
}

/// What is seen of one part of a settlement.
#[derive(Clone, Default)]
pub struct Drawn {
    /// One for each house that stands, and everything else that does.
    pub near: Vec<Piece>,
    /// The same for whoever is far away, and for whoever is farther still.
    pub far: Vec<Piece>,
    pub wide: Vec<Piece>,
    pub trees: Vec<Piece>,
    /// Sheds, fences and the like, seen only near by.
    pub yards: Vec<Piece>,
    pub sheets: BTreeMap<(i32, i32), Paving>,
    /// Paths and trails, too narrow to be seen from afar.
    pub paths: BTreeMap<(i32, i32), Paving>,
    pub cells: Cells,
    /// Tops of the chimneys of halls at work.
    pub smoke: Vec<Vec3>,
    /// Ways that no quarter owns and people of this one go.
    pub shared: BTreeSet<u32>,
    /// For what grows beside them, who walks there and what lights them.
    pub streets: Vec<Road>,
    pub squares: Vec<Road>,
    /// Feet of the houses, and how far each reaches.
    pub feet: Vec<(P, f64)>,
    /// Houses of the founders that somebody else drew until they were rebuilt.
    pub rebuilt: Vec<usize>,
    /// Blocks with houses all round, where nothing is left of the meadow.
    pub closed: Cells,
    /// Fields of a town so old that nothing is left of those of its village.
    pub tilled: Cells,
    /// Where washing hangs, and which way the line runs.
    pub washing: Vec<(Vec3, f32)>,
}

impl Drawn {
    fn sheet(&mut self, at: P) -> &mut Paving {
        let key = [at.x, at.y].map(|v| (v / SHEET_M).floor() as i32);
        self.sheets.entry((key[0], key[1])).or_default()
    }

    fn way(&mut self, site: &Site, line: &[P], half: f64, rank: u8, lay: &Lay) {
        self.street(site, line, (half, [End::Square; 2]), f32::from(rank), lay);
    }

    /// The same, for one that may begin or end by itself.
    fn street(
        &mut self,
        site: &Site,
        line: &[P],
        (half, ends): (f64, [End; 2]),
        rank: f32,
        lay: &Lay,
    ) {
        let Some(&at) = line.get(line.len() / 2) else {
            return;
        };
        self.sheet(at).way(site, line, (half, ends), rank, lay);
        self.streets.push(Road {
            line: line.to_vec(),
            half,
            lamps: lay.lamps,
            busy: 0.0,
            carts: CARTS as f32,
            up: super::paving::lift(rank),
        });
    }

    /// A way that is drawn only near by.
    fn path(&mut self, site: &Site, line: &[P], half: f64, rank: u8, lay: &Lay) {
        for part in 0..line.len().div_ceil(PATH_POINTS) {
            // Each part begins where the last one ended.
            let from = part * PATH_POINTS;
            let to = (from + PATH_POINTS + 1).min(line.len());
            let at = line[(from + to) / 2];
            let key = [at.x, at.y].map(|v| (v / PATHS_M).floor() as i32);
            let sheet = self.paths.entry((key[0], key[1])).or_default();
            sheet.way(
                site,
                &line[from..to],
                (half, [End::Square; 2]),
                f32::from(rank),
                lay,
            );
        }
    }

    fn ground(&mut self, site: &Site, face: &Face, up: f32, lay: &Lay) {
        let (along, _, _) = face.frame(None);
        self.sheet(face.middle())
            .ground(site, &face.at, along, up, lay);
    }

    fn stand(&mut self, piece: Piece) {
        self.near.push(piece);
        self.far.push(piece);
        self.wide.push(piece);
    }
}

/// Dice of 0 to 1 that hang on a name.
fn dice<const N: usize>(name: &[u64]) -> [f32; N] {
    let mut luck = Luck::of(name);
    std::array::from_fn(|_| luck.unit() as f32)
}

/// Splits a count by weights without losing anybody.
fn shares(whole: u32, weights: &[f64]) -> Vec<u32> {
    let sum: f64 = weights.iter().sum();
    let (mut far, mut given) = (0.0, 0);
    weights
        .iter()
        .map(|w| {
            far += w;
            let up_to = if sum > 0.0 {
                (f64::from(whole) * (far / sum).min(1.0)).round() as u32
            } else {
                0
            };
            let part = up_to - given;
            given = up_to;
            part
        })
        .collect()
}

fn tree(site: &Site, at: P, size: f64, name: u64) -> Piece {
    let [a, b, c] = dice(&[name, 31]);
    let size = size as f32;
    Piece {
        at: over(site, at, 0.0),
        facing: a * std::f32::consts::TAU,
        half: Vec2::new(size, size * (0.85 + 0.3 * b)),
        wall: size * (0.35 + 0.3 * c),
        rise: size * (1.6 + 0.5 * a),
        kind: Built::Tree,
        seed: name as u32,
        // Lindens and planes, fruit trees, a dark yew now and then.
        roof: paint([0.27 + 0.09 * a, 0.34 + 0.07 * b, 0.15 + 0.05 * c]),
        ..default()
    }
}

/// A house as a piece.
fn piece(
    city: &City,
    (lot, house, state): (&Lot, &House, State),
    grown: &Grown,
    name: u64,
    years: f32,
) -> Piece {
    let throw = dice(&[name, 7]);
    let mut look = look(city.site.land, house.era, house.roof, house.floors, throw);
    if grown.era > Era::Wood {
        look = looks::without_thatch(look, throw[2]);
    }
    let half = Vec2::new(house.size[0], house.size[1]) * 0.5;
    let under = if look.shape == Shape::Gable {
        half.x
    } else {
        half.y
    };
    let [a, b] = dice(&[name, 8]);
    let mut wall = look.floor_m * f32::from(house.floors) + 0.3 + 0.5 * a;
    let mut rise = match look.shape {
        Shape::Flat => 0.0,
        _ => (under * look.pitch * (0.92 + 0.16 * b)).min(6.5),
    };
    let (mut shape, mut cover) = (look.shape, look.cover);
    let mut age = (years / WORN_YEARS).min(1.0) * (0.35 + 0.65 * b);
    let used = match state {
        State::LivedIn => Use::Home,
        State::Empty => {
            age = (age + 0.45).min(1.0);
            Use::Empty
        }
        _ => {
            // The gables stand longest.
            wall *= 0.45 + 0.5 * a;
            (rise, shape, cover, age) = (0.0, Shape::Flat, Cover::Open, 1.0);
            Use::Ruin
        }
    };
    let is_cottage = house.era == Era::Wood && house.floors <= 2 && used != Use::Ruin;
    Piece {
        at: over(&city.site, lot.slab.at, 0.12),
        facing: house.facing,
        half,
        wall,
        rise,
        kind: Built::House,
        skin: look.skin,
        cover,
        shape,
        used,
        era: house.era as u32,
        floors: u32::from(house.floors),
        seed: name as u32,
        is_cottage,
        roof: look.roof,
        paint: look.paint,
        people: 0,
        houses: 1,
        age,
    }
}

/// Rows of like houses as one piece each. Counts, fronts and heights are kept.
fn masses(city: &City, quarter: usize, stands: &[(usize, Piece)], merging: &Merging) -> Vec<Piece> {
    let lots = city.lots(quarter);
    let mut rows: BTreeMap<(u32, u32, bool), Vec<(f64, usize)>> = BTreeMap::new();
    for (i, (n, _)) in stands.iter().enumerate() {
        let lot = &lots[*n];
        // The founders' houses stand each for itself.
        let key = if lot.block == u32::MAX {
            (u32::MAX, i as u32, false)
        } else {
            (lot.block, lot.way, lot.behind)
        };
        let row = rows.entry(key).or_default();
        // Along the street, which bends too little within a block to matter.
        let along = row
            .first()
            .map_or(lot.slab.along, |f| lots[stands[f.1].0].slab.along);
        row.push((lot.slab.at.dot(along), i));
    }
    let mut out = Vec::new();
    for mut row in rows.into_values() {
        row.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut open: Vec<usize> = Vec::new();
        for (_, i) in row {
            let fits = open.last().is_none_or(|last| {
                let (a, b) = (&stands[*last], &stands[i]);
                let (la, lb) = (&lots[a.0].slab, &lots[b.0].slab);
                let apart = lb.at - la.at;
                let gap = apart.dot(la.along).abs() - la.half.x - lb.half.x;
                let first = &lots[stands[open[0]].0].slab;
                open.len() < merging.houses
                    && gap < merging.gap
                    && apart.dot(la.along.left()).abs() < merging.aside
                    && turn(la.along.angle(), lb.along.angle()).abs() < merging.bend
                    && a.1.used == b.1.used
                    && a.1.floors.abs_diff(b.1.floors) <= merging.floors
                    && first.at.to(lb.at) < merging.long
            });
            if !fits {
                out.push(mass(lots, stands, &open));
                open.clear();
            }
            open.push(i);
        }
        if !open.is_empty() {
            out.push(mass(lots, stands, &open));
        }
    }
    out
}

fn mass(lots: &[Lot], stands: &[(usize, Piece)], of: &[usize]) -> Piece {
    let one = stands[of[0]].1;
    if of.len() == 1 {
        return one;
    }
    let along = lots[stands[of[0]].0].slab.along;
    let slabs = || of.iter().map(|i| lots[stands[*i].0].slab);
    let ends = |by: f64| slabs().map(move |s| s.at.dot(along) * by + s.half.x);
    let far = ends(1.0).fold(f64::MIN, f64::max);
    let near = -ends(-1.0).fold(f64::MIN, f64::max);
    let front: f64 = slabs().map(|s| 2.0 * s.half.x).sum();
    let wide = far - near;
    // Weighted by front, so that the room under the roofs stays the same.
    let mean = |f: &dyn Fn(&Piece) -> f32| -> f32 {
        let sum: f32 = of
            .iter()
            .map(|i| f(&stands[*i].1) * stands[*i].1.half.x)
            .sum();
        sum * 2.0 / front as f32
    };
    let tint = |f: &dyn Fn(&Piece) -> Vec3| {
        Vec3::new(mean(&|q| f(q).x), mean(&|q| f(q).y), mean(&|q| f(q).z))
    };
    let across = slabs().map(|s| s.at.dot(along.left())).sum::<f64>() / of.len() as f64;
    let at = along * ((far + near) / 2.0) + along.left() * across;
    let foot = mean(&|q| q.at.y);
    // Small gaps between the houses take from the height.
    let closed = (front / wide.max(front)) as f32;
    Piece {
        at: Vec3::new(at.x as f32, foot, -at.y as f32),
        half: Vec2::new(wide as f32 / 2.0, mean(&|q| q.half.y)),
        wall: mean(&|q| q.wall) * closed,
        rise: mean(&|q| q.rise) * closed,
        shape: if one.shape == Shape::Gable {
            Shape::Along
        } else {
            one.shape
        },
        is_cottage: false,
        roof: tint(&|q| q.roof),
        paint: tint(&|q| q.paint),
        people: of.iter().map(|i| stands[*i].1.people).sum(),
        houses: of.len() as u32,
        age: mean(&|q| q.age),
        ..one
    }
}

/// Draws one quarter. `shown` of its first houses are drawn by somebody else, who
/// knows the people in them by name, for as long as they are the founders' own.
pub fn quarter(city: &City, growth: &Growth, q: usize, shown: usize) -> Drawn {
    let mut out = Drawn::default();
    let grown = &growth.quarters[q];
    let site = &*city.site;
    let states = city.states(growth, q);
    let lots = &city.lots(q)[..states.len()];
    let years = |era: Era| {
        // What was rebuilt is younger than the quarter.
        let all = f32::from(growth.year.saturating_sub(grown.founded));
        if era > grown.first { all * 0.4 } else { all }
    };

    let mut stands: Vec<(usize, Piece)> = Vec::new();
    let mut lived = Vec::new();
    for (n, (lot, state)) in lots.iter().zip(&states).enumerate() {
        let name = number(&[site.seed, q as u64, n as u64]);
        let Some(house) = city.place(growth, q, n) else {
            continue;
        };
        let room = f64::from(house.size[0] * house.size[1]) * f64::from(house.floors);
        lived.push(if *state == State::LivedIn { room } else { 0.0 });
        if *state == State::Gone {
            // Which of its own houses fell in, the village knows and shows.
            let is_ours = n >= shown;
            if is_ours && site.land != Homeland::Desert && name.is_multiple_of(2) {
                out.trees.push(tree(site, lot.slab.at, 2.8, name));
            }
            continue;
        }
        let is_rebuilt = house.era > Era::Wood;
        if n < shown && is_rebuilt {
            out.rebuilt.push(n);
        }
        if n >= shown || is_rebuilt {
            let piece = piece(city, (lot, &house, *state), grown, name, years(house.era));
            stands.push((n, piece));
        }
    }
    let people = shares(grown.heads, &lived);
    for (n, piece) in &mut stands {
        piece.people = people[*n];
    }
    out.far = masses(city, q, &stands, &ROWS);
    out.wide = masses(city, q, &stands, &SIDES);
    out.near = stands.iter().map(|(_, piece)| *piece).collect();
    out.feet = stands
        .iter()
        .map(|(n, _)| (lots[*n].slab.at, lots[*n].slab.half.len()))
        .collect();

    pave(city, growth, q, &states, &mut out);
    let metres = out.streets.iter().map(Road::len).sum();
    let people = stands
        .iter()
        .map(|(_, piece)| f64::from(piece.people))
        .sum();
    for street in &mut out.streets {
        street.busy = busy(people, metres);
    }
    gardens(city, (q, grown), &states, &stands, &mut out);
    let halls = city.halls(q).iter().take(usize::from(grown.halls));
    for (i, slab) in halls.enumerate() {
        hall(site, slab, number(&[q as u64, i as u64, 71]), &mut out);
    }
    out
}

/// Whether a house place shows on the ground round it.
fn is_kept(state: State) -> bool {
    matches!(state, State::LivedIn | State::Empty)
}

/// The era a quarter's streets were last laid in.
fn street_era(grown: &Grown) -> Era {
    if grown.renewed > 128 || grown.era == grown.first {
        grown.era
    } else {
        grown.older()
    }
}

/// Streets and the ground of the blocks.
fn pave(city: &City, growth: &Growth, q: usize, states: &[State], out: &mut Drawn) {
    let (site, land) = (&*city.site, city.site.land);
    let grown = &growth.quarters[q];
    let lots = &city.lots(q)[..states.len()];
    let first_own = city.own_from(q) as u32;
    // Streets that somebody goes, with those that lead there.
    let mut used: BTreeSet<u32> = BTreeSet::new();
    let mut left: BTreeSet<u32> = BTreeSet::new();
    for (lot, state) in lots.iter().zip(states) {
        if !is_kept(*state) {
            left.insert(lot.way);
            continue;
        }
        let mut open = vec![lot.way];
        while let Some(w) = open.pop() {
            if w == BORDER {
                continue;
            }
            if w < first_own {
                out.shared.insert(w);
            } else if used.insert(w) {
                open.extend(city.way(q, w).ends);
            }
        }
    }
    let era = street_era(grown);
    let alive = f32::from(grown.lived_in) / f32::from(grown.houses.max(1));
    let mut lay = looks::street(land, era);
    lay.lamps *= alive;
    let broad = |way: &Way| {
        if era == Era::Wood {
            way.half.min(2.4) - 0.6
        } else {
            way.half - 0.5
        }
    };
    for w in &used {
        let way = city.way(q, *w);
        let half = broad(way);
        let line = Line::new(way.line.to_vec());
        let long = line.len();
        // It ends at the gutter of the street it leads to, over the pavement there.
        // At the end of another it goes round the corner.
        let mut cut = [0.0; 2];
        let mut ends = [End::Round; 2];
        for (i, other) in way.ends.into_iter().enumerate() {
            let at = line.point(long * i as f64);
            if other == BORDER {
                continue;
            }
            let is_own = other >= first_own;
            let other = city.way(q, other);
            let theirs = broad(other).min(if is_own { f64::MAX } else { MAIN_M });
            let theirs_at = [other.line.first(), other.line.last()];
            let is_corner = theirs_at
                .into_iter()
                .flatten()
                .any(|end| end.to(at) < other.half);
            if !is_corner {
                ends[i] = End::Square;
                // Without a pavement there is dirt along its edge to be crossed.
                let gutter = theirs - super::paving::walk(theirs, &lay).max(1.5) - 0.1;
                cut[i] = gutter.clamp(0.0, 0.3 * long);
            }
        }
        // Younger ones over older ones, by a hair.
        let mut steps = 0;
        let mut older = *w;
        while steps < OVER_OLDER && older != BORDER && older >= first_own {
            older = city.way(q, older).ends[0];
            steps += 1;
        }
        let part = line.part(cut[0], long - cut[1]);
        let rank = 1.0 + 0.35 * f32::from(steps);
        out.street(site, &part, (half, ends), rank, &lay);
    }
    let trail = Lay {
        share: 0.9,
        ..looks::street(land, Era::Wood)
    };
    for w in left.difference(&used).filter(|w| **w >= first_own) {
        out.path(site, &city.way(q, *w).line, 1.1, 0, &trail);
    }

    let mut houses = vec![[0u32; 2]; city.blocks(q).len()];
    for (lot, state) in lots.iter().zip(states) {
        let block = if lot.block == u32::MAX && era > Era::Wood {
            // The founders' houses are older than the blocks they came to lie in.
            let holds = |b: &lots::Block| b.face.holds(lot.slab.at);
            city.blocks(q).iter().position(holds)
        } else {
            Some(lot.block as usize)
        };
        if let Some(count) = block.and_then(|i| houses.get_mut(i)) {
            count[0] += 1;
            count[1] += u32::from(is_kept(*state));
        }
    }
    let earth = if land == Homeland::Desert {
        [0.62, 0.54, 0.42]
    } else {
        [0.42, 0.37, 0.28]
    };
    let yard = |share: f32, paved: f32| Lay {
        floor: Floor::Yard,
        tint: paint(earth),
        share: if land == Homeland::Desert {
            share * 0.3
        } else {
            share
        },
        lamps: paved,
    };
    let grass = Lay {
        floor: Floor::Grass,
        tint: Vec3::ONE,
        share: 0.4,
        lamps: 0.0,
    };
    for (block, [built, kept]) in city.blocks(q).iter().zip(houses) {
        let face = &block.face;
        let lay = match block.used {
            lots::Use::Mills | lots::Use::Yard => Lay {
                floor: Floor::Works,
                tint: paint([0.38, 0.36, 0.33]),
                share: 0.3,
                lamps: 0.0,
            },
            lots::Use::Open if grown.houses < HOUSES_WITH_A_GREEN => continue,
            lots::Use::Open => {
                let is_market = grown.first < Era::Brick && face.area < 9_000.0;
                if is_market {
                    looks::street(land, era)
                } else {
                    park(site, face, out);
                    grass
                }
            }
            lots::Use::Houses(_) if built == 0 => {
                farmland(city, growth, face, out);
                continue;
            }
            lots::Use::Houses(fabric) => {
                let dense = (f64::from(built) * 700.0 / face.area).min(1.0) as f32;
                let is_closed = kept > 0 && is_closed(fabric, dense, era);
                if is_closed {
                    out.closed.add_face(face);
                }
                let green = match fabric {
                    Fabric::Old if is_closed => 0.34 - 0.16 * dense,
                    Fabric::Old => 0.62 - 0.3 * dense,
                    Fabric::Courts => 0.08,
                    Fabric::Rows => 0.24,
                    Fabric::Terraces => 0.28,
                    Fabric::Tenements => 0.14,
                    Fabric::Slabs => 0.75,
                    Fabric::Villas => 0.72,
                };
                let paved = match fabric {
                    _ if !is_closed => 0.0,
                    Fabric::Tenements => 0.7,
                    _ if era >= Era::Brick => 0.42,
                    _ => 0.18,
                };
                yard(if kept == 0 { 0.97 } else { green }, paved)
            }
        };
        out.cells.add_face(face);
        out.ground(site, face, 0.0, &lay);
    }
}

/// Whether houses stand so near to each other round a block that its middle is
/// yards and no longer gardens.
fn is_closed(fabric: Fabric, dense: f32, era: Era) -> bool {
    match fabric {
        Fabric::Villas | Fabric::Slabs => false,
        Fabric::Old => era >= Era::Brick || era == Era::Stone && dense > 0.4,
        _ => true,
    }
}

/// Trees of a park, in groves with lawns between.
fn park(site: &Site, face: &Face, out: &mut Drawn) {
    let mut luck = Luck::of(&[face.name, 4]);
    for i in 0..(face.area / 190.0) as u64 {
        let at = p(
            luck.range(face.low.x, face.high.x),
            luck.range(face.low.y, face.high.y),
        );
        let is_grove = woods::noise(site.seed, at, 50.0, 6) > 0.0;
        if is_grove && face.holds(at) && face.nearest_edge(at).1 > 4.0 {
            let size = luck.range(3.0, 5.4);
            out.trees
                .push(tree(site, at, size, number(&[face.name, i])));
        }
    }
}

/// What stands on the ground of a quarter, to find room between it.
#[derive(Default)]
struct Taken(BTreeMap<(i32, i32), Vec<Slab>>);

impl Taken {
    /// Side of its squares, metres, and how far apart the middles of two slabs that
    /// touch can be, in squares.
    const SQUARE_M: f64 = 24.0;

    fn key(at: P) -> (i32, i32) {
        let part = |v: f64| (v / Self::SQUARE_M).floor() as i32;
        (part(at.x), part(at.y))
    }

    fn add(&mut self, slab: Slab) {
        self.0.entry(Self::key(slab.at)).or_default().push(slab);
    }

    /// Whether a thing fits here, off the streets round the block.
    fn is_free(&self, slab: &Slab, block: Option<&Face>) -> bool {
        let (x, y) = Self::key(slab.at);
        let near = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (x + i, y + j)));
        let mut others = near.filter_map(|key| self.0.get(&key)).flatten();
        let inside = |face: &Face| {
            let in_it = |at: &P| face.holds(*at) && face.nearest_edge(*at).1 > 4.5;
            slab.corners().iter().all(in_it)
        };
        block.is_none_or(inside) && !others.any(|other| other.hits(slab))
    }
}

/// What a yard is fenced with, and what its sheds are built of.
struct Fencing {
    skin: Skin,
    cover: Cover,
    /// Colour in the light, and that of the roofs.
    tint: [f32; 3],
    roof: [f32; 3],
    high: (f64, f64),
}

fn fencing(land: Homeland, era: Era) -> Fencing {
    let planks = Fencing {
        skin: Skin::Planks,
        cover: Cover::Shingles,
        tint: [0.38, 0.32, 0.25],
        roof: [0.34, 0.29, 0.24],
        high: (1.35, 1.8),
    };
    match (land, era) {
        (Homeland::Desert, _) => Fencing {
            skin: Skin::Mud,
            cover: Cover::Mud,
            tint: [0.64, 0.53, 0.38],
            roof: [0.60, 0.50, 0.37],
            high: (1.9, 2.4),
        },
        (_, Era::Wood) => planks,
        (Homeland::Woods | Homeland::Snow, Era::Stone | Era::Brick) => planks,
        (_, Era::Stone) => Fencing {
            skin: Skin::Rubble,
            cover: Cover::Tiles,
            tint: [0.50, 0.47, 0.42],
            roof: [0.52, 0.31, 0.21],
            high: (1.5, 2.0),
        },
        _ => Fencing {
            skin: Skin::Brick,
            cover: Cover::Slate,
            tint: [0.47, 0.29, 0.22],
            roof: [0.30, 0.31, 0.33],
            high: (1.7, 2.2),
        },
    }
}

/// Longest piece of a yard's wall, the least and the widest gap between houses it
/// closes, and the gap from which on carts go in, metres.
const WALL_M: f64 = 22.0;
const GAP_M: (f64, f64) = (2.2, 48.0);
const GATE_M: f64 = 7.0;
/// How wide a gate is, and the steps in which a street is looked along.
const OPEN_M: f64 = 3.0;
const LOOK_M: f64 = 0.7;
/// From the line of the houses to a wall that stands between them, and how far
/// back a house still counts as standing at the street: none is walled in.
const BEHIND_M: f64 = 0.45;
const DEEP_M: f64 = 12.0;

/// One look at the side of a street: on which edge of the block and how far along,
/// and how far back the next house stands there, if any does.
struct Look {
    edge: usize,
    far: f64,
    house: Option<f64>,
}

/// Walls between the houses along the streets of a block, in line with their
/// fronts, with a gate where the gap is wide.
fn enclose(
    city: &City,
    (q, block): (usize, &lots::Block),
    fencing: &Fencing,
    taken: &Taken,
    out: &mut Drawn,
) {
    let (site, face) = (&*city.site, &block.face);
    let edges: Vec<(P, P, u32)> = face.edges().collect();
    if block.only.is_some() || edges.is_empty() {
        return;
    }
    // Round the block from where one street ends and the next begins.
    let n = edges.len();
    let start = (0..n).find(|i| edges[*i].2 != edges[(i + n - 1) % n].2);
    let round: Vec<usize> = (0..n).map(|i| (i + start.unwrap_or(0)) % n).collect();
    let at = |i: usize, far: f64, back: f64| {
        let (a, b, way) = edges[i];
        let along = (b - a).unit();
        let inside = city.way(q, way).half + BEHIND_M + back;
        (a + along * far + along.left() * inside, along)
    };
    let is_free = |i: usize, far: f64, (from, to): (f64, f64)| {
        let (at, along) = at(i, far, (from + to) / 2.0);
        let half = p(LOOK_M / 2.0, (to - from) / 2.0);
        taken.is_free(&Slab { at, along, half }, None)
    };
    let house = |i: usize, far: f64| {
        if is_free(i, far, (0.0, DEEP_M)) {
            return None;
        }
        let mut steps = (0..DEEP_M as u32).map(f64::from);
        steps.find(|back| !is_free(i, far, (*back, back + 1.0)))
    };
    // Not out on the next street, which may be the broader one.
    let is_off_the_others = |here: P, own: u32| {
        edges.iter().all(|(a, b, way)| {
            let is_other = *way != own && *way != BORDER;
            !is_other || super::geo::off(here, *a, *b) > city.way(q, *way).half + BEHIND_M
        })
    };
    for street in round.chunk_by(|a, b| edges[*a].2 == edges[*b].2) {
        if edges[street[0]].2 == BORDER {
            continue;
        }
        let mut looks: Vec<Look> = Vec::new();
        for &edge in street {
            let steps = (edges[edge].0.to(edges[edge].1) / LOOK_M) as usize;
            for step in 0..steps {
                let far = (step as f64 + 0.5) * LOOK_M;
                let (here, _) = at(edge, far, 0.0);
                if face.holds(here) && is_off_the_others(here, edges[edge].2) {
                    let house = house(edge, far);
                    looks.push(Look { edge, far, house });
                }
            }
        }
        let mut done = 0;
        for run in looks.chunk_by(|a, b| a.house.is_some() == b.house.is_some()) {
            let from = done;
            done += run.len();
            let sides = [
                from.checked_sub(1).and_then(|i| looks[i].house),
                looks.get(done).and_then(|look| look.house),
            ];
            let long = run.len() as f64 * LOOK_M;
            let back = sides.into_iter().flatten().reduce(f64::min);
            let Some(back) = back.filter(|_| run[0].house.is_none()) else {
                continue;
            };
            if long < GAP_M.0 || long > GAP_M.1 {
                continue;
            }
            let name = number(&[face.name, run[0].edge as u64, from as u64]);
            let mut luck = Luck::of(&[name]);
            let has_gate = long > GATE_M && luck.unit() < 0.75;
            let gate = luck.range(0.15, 0.85) * (long - OPEN_M);
            let gate = (gate / LOOK_M) as usize..((gate + OPEN_M) / LOOK_M) as usize;
            let high = luck.range(fencing.high.0, fencing.high.1);
            let tint = paint(fencing.tint) * luck.range(0.8, 1.1) as f32;
            let stays: Vec<&Look> = run
                .iter()
                .enumerate()
                .filter(|(i, _)| !(has_gate && gate.contains(i)))
                .map(|(_, look)| look)
                .collect();
            let is_next =
                |a: &&Look, b: &&Look| a.edge == b.edge && (b.far - a.far).abs() < 1.5 * LOOK_M;
            for piece in stays.chunk_by(|a, b| is_next(a, b)) {
                let ends = [piece[0].far, piece[piece.len() - 1].far];
                let parts = ((ends[1] - ends[0]) / WALL_M).ceil().max(1.0);
                let half = (ends[1] - ends[0] + LOOK_M) / parts / 2.0;
                for k in 0..parts as u64 {
                    let far = ends[0] - LOOK_M / 2.0 + half * (2.0 * k as f64 + 1.0);
                    let (at, along) = at(piece[0].edge, far, back);
                    let slab = Slab {
                        at,
                        along,
                        half: p(half + 0.1, 0.14),
                    };
                    out.yards.push(Piece {
                        wall: high as f32,
                        skin: fencing.skin,
                        cover: Cover::Tar,
                        seed: name as u32,
                        roof: paint([0.44, 0.41, 0.37]),
                        paint: tint,
                        age: 0.8,
                        ..slab_piece(site, &slab, 0.0)
                    });
                }
            }
        }
    }
}

/// Shares of the houses with a shed behind, a wall to the neighbour, firewood and
/// a line for the washing.
struct Behind {
    shed: f64,
    wall: f64,
    wood: f64,
    line: f64,
}

fn behind(fabric: Fabric) -> Behind {
    let [shed, wall, wood, line] = match fabric {
        Fabric::Old => [0.50, 0.32, 0.3, 0.22],
        Fabric::Courts => [0.10, 0.0, 0.10, 0.12],
        Fabric::Rows => [0.22, 0.08, 0.03, 0.12],
        Fabric::Terraces => [0.09, 0.05, 0.0, 0.10],
        Fabric::Tenements => [0.35, 0.0, 0.0, 0.5],
        Fabric::Slabs | Fabric::Villas => [0.0; 4],
    };
    Behind {
        shed,
        wall,
        wood,
        line,
    }
}

/// Sheds, fences, piles of wood and washing behind a house.
fn yard(
    site: &Site,
    (lot, fabric, lives): (&Lot, Fabric, bool),
    (block, fencing): (&Face, &Fencing),
    name: u64,
    taken: &mut Taken,
    out: &mut Drawn,
) {
    let many = behind(fabric);
    let is_old = fabric == Fabric::Old;
    let mut luck = Luck::of(&[name, 5]);
    let (back, along) = (-P::polar(lot.facing, 1.0), lot.slab.along);
    let old_wood = |luck: &mut Luck| {
        let grey = luck.unit() as f32;
        paint([0.40 - 0.06 * grey, 0.33 - 0.02 * grey, 0.25 + 0.02 * grey])
    };
    let mut put =
        |slab: Slab, wall: f32, rise: f32, (skin, tone, roof): (Skin, Vec3, Vec3), seed: u64| {
            if !taken.is_free(&slab, Some(block)) {
                return;
            }
            taken.add(slab);
            out.yards.push(Piece {
                wall,
                rise,
                skin,
                cover: if skin == Skin::Planks {
                    Cover::Shingles
                } else {
                    fencing.cover
                },
                shape: if rise > 0.0 {
                    Shape::Along
                } else {
                    Shape::Flat
                },
                seed: seed as u32,
                roof,
                paint: tone,
                age: 0.7,
                ..slab_piece(site, &slab, 0.0)
            });
        };
    if luck.unit() < many.shed {
        let half = p(luck.range(1.5, 2.8), luck.range(1.2, 1.9));
        let half = if is_old { half } else { half * 0.75 };
        let far = lot.slab.half.y + half.y + luck.range(3.0, 7.5);
        let at = lot.slab.at + back * far + along * (luck.sway(0.8) * lot.slab.half.x);
        let turned = (
            along.angle() + if is_old { luck.sway(0.1) } else { 0.0 },
            1.0,
        );
        let shed = Slab {
            at,
            along: P::polar(turned.0, turned.1),
            half,
        };
        let look = if luck.unit() < 0.5 {
            let tone = old_wood(&mut luck);
            (Skin::Planks, tone, tone * 0.8)
        } else {
            let tone = paint(fencing.tint) * luck.range(0.75, 1.05) as f32;
            (fencing.skin, tone, paint(fencing.roof))
        };
        put(shed, luck.range(1.9, 2.4) as f32, 0.9, look, name);
    }
    if luck.unit() < many.wood {
        // Firewood, stacked against the back wall.
        let half = p(luck.range(0.8, 1.7), 0.35);
        let at = lot.slab.at
            + back * (lot.slab.half.y + 0.75)
            + along * (luck.sway(0.5) * lot.slab.half.x);
        let tone = old_wood(&mut luck);
        put(
            Slab { at, along, half },
            luck.range(0.8, 1.5) as f32,
            0.0,
            (Skin::Planks, tone, tone * 0.8),
            name >> 8,
        );
    }
    for side in [-1.0, 1.0] {
        if luck.unit() < many.wall {
            // From the corner of the house to the end of the yard, in lengths.
            let look = if is_old && fencing.skin == Skin::Planks {
                (Skin::Planks, old_wood(&mut luck))
            } else {
                (fencing.skin, paint(fencing.tint) * 0.9)
            };
            for i in 0..if is_old { 3 } else { 1 } {
                let far = lot.slab.half.y + 1.9 + 3.3 * f64::from(i);
                let fence = Slab {
                    at: lot.slab.at + back * far + along * (side * (lot.slab.half.x + 0.35)),
                    along: back,
                    half: p(1.6, 0.05),
                };
                put(fence, 1.45, 0.0, (look.0, look.1, look.1), name >> 16);
            }
        }
    }
    if lives && luck.unit() < many.line {
        let line = Slab {
            at: lot.slab.at + back * (lot.slab.half.y + luck.range(2.0, 4.5)),
            along,
            half: p(WASHING_M, 0.5),
        };
        if taken.is_free(&line, Some(block)) {
            taken.add(line);
            out.washing
                .push((over(site, line.at, 0.0), along.angle() as f32));
        }
    }
}

/// Paths to the doors, and what grows and stands behind the houses.
fn gardens(
    city: &City,
    (q, grown): (usize, &Grown),
    states: &[State],
    stands: &[(usize, Piece)],
    out: &mut Drawn,
) {
    let site = &*city.site;
    let era = street_era(grown);
    let fencing = fencing(site.land, era);
    let path = Lay {
        share: 0.6,
        ..looks::street(site.land, Era::Wood)
    };
    let flags = Lay {
        floor: Floor::Stone,
        tint: paint([0.55, 0.53, 0.49]),
        share: 0.5,
        lamps: 0.0,
    };
    let mut taken = Taken::default();
    for lot in &city.lots(q)[..states.len()] {
        taken.add(lot.slab);
    }
    for block in city.blocks(q) {
        let lots::Use::Houses(fabric) = block.used else {
            continue;
        };
        if out.closed.holds(block.face.middle()) && is_closed(fabric, 1.0, era) {
            enclose(city, (q, block), &fencing, &taken, out);
        }
    }
    for (n, piece) in stands {
        let lot = &city.lots(q)[*n];
        if !is_kept(states[*n]) || lot.behind {
            continue;
        }
        let block = city.blocks(q).get(lot.block as usize);
        let fabric = match block.map(|b| b.used) {
            Some(lots::Use::Houses(fabric)) => Some(fabric),
            _ => None,
        };
        let front = P::polar(lot.facing, 1.0);
        let door = lot.slab.at + front * lot.slab.half.y;
        if matches!(fabric, Some(Fabric::Villas | Fabric::Slabs)) {
            let half = if fabric == Some(Fabric::Villas) {
                0.6
            } else {
                1.4
            };
            let line = [door, door + front * 8.0];
            let lay = if piece.era < Era::Rail as u32 {
                &path
            } else {
                &flags
            };
            out.path(site, &line, half, 0, lay);
        }
        let name = number(&[q as u64, *n as u64, 21]);
        if let (Some(block), Some(fabric)) = (block, fabric)
            && site.land != Homeland::Desert
        {
            let lives = states[*n] == State::LivedIn;
            let of = (&block.face, &fencing);
            yard(site, (lot, fabric, lives), of, name, &mut taken, out);
        }
        if site.land == Homeland::Desert {
            continue;
        }
        let trees = match fabric {
            Some(Fabric::Villas) => 1.5,
            Some(Fabric::Slabs) => 2.0,
            Some(Fabric::Old) => 0.45,
            None => 0.8,
            _ => 0.24,
        };
        let mut luck = Luck::of(&[name]);
        for i in 0..(trees + luck.unit()) as u64 {
            let back = lot.slab.half.y + 4.0 + 9.0 * luck.unit();
            let aside = luck.sway(1.2) * lot.slab.half.x;
            let at = lot.slab.at - front * back + lot.slab.along * aside;
            let size = luck.range(1.7, 4.0);
            let trunk = Slab {
                at,
                along: lot.slab.along,
                half: p(0.45 * size, 0.45 * size),
            };
            if taken.is_free(&trunk, block.map(|b| &b.face)) {
                out.trees.push(tree(site, at, size, name.wrapping_add(i)));
            }
        }
    }
}

fn slab_piece(site: &Site, slab: &Slab, up: f32) -> Piece {
    Piece {
        at: over(site, slab.at, up),
        facing: (slab.along.angle() - FRAC_PI_2) as f32,
        half: Vec2::new(slab.half.x as f32, slab.half.y as f32),
        ..default()
    }
}

/// A mill hall in three bays, and its chimney.
fn hall(site: &Site, slab: &Slab, name: u64, out: &mut Drawn) {
    let v = slab.along.left();
    let third = slab.half.y / 3.0;
    for i in [-1.0, 0.0, 1.0] {
        let bay = Slab {
            at: slab.at + v * (2.0 * third * i),
            along: slab.along,
            half: p(slab.half.x, third),
        };
        out.stand(Piece {
            wall: 6.5,
            rise: 2.6,
            kind: Built::House,
            skin: Skin::Brick,
            cover: Cover::Slate,
            shape: Shape::Along,
            used: Use::Empty,
            era: Era::Rail as u32,
            floors: 1,
            seed: name as u32,
            roof: paint([0.36, 0.36, 0.37]),
            paint: paint([0.46, 0.30, 0.24]),
            ..slab_piece(site, &bay, 0.1)
        });
    }
    let foot = Slab {
        at: slab.at + slab.along * (slab.half.x + 5.0),
        along: slab.along,
        half: p(1.3, 1.3),
    };
    let chimney = Piece {
        wall: 31.0,
        skin: Skin::Brick,
        cover: Cover::Tar,
        roof: Vec3::splat(0.03),
        paint: paint([0.44, 0.29, 0.23]),
        age: 0.8,
        ..slab_piece(site, &foot, 0.0)
    };
    out.smoke.push(chimney.at + Vec3::Y * (chimney.wall + 0.5));
    out.stand(chimney);
}

/// A field, unless trees stand on it.
fn farmland(city: &City, growth: &Growth, face: &Face, out: &mut Drawn) {
    let site = &*city.site;
    let farmed = woods::farmed(growth);
    let middle = face.middle();
    if middle.len() > farmed || site.is_wood(middle, farmed) || city.is_hill(middle) {
        return;
    }
    // The founders' houses stand in the meadow of the village.
    let is_croft = |lot: &Lot| {
        let is_loose = city.blocks(0).get(lot.block as usize).is_none();
        let at = lot.slab.at;
        is_loose && face.away(at) < CROFT_M && (face.holds(at) || face.nearest_edge(at).1 < CROFT_M)
    };
    if city.lots(0).iter().any(is_croft) {
        return;
    }
    // Woods that reach in keep their trees; the terrain shows them.
    let wooded = face.at.iter().filter(|at| site.is_wood(**at, farmed));
    if 3 * wooded.count() > face.at.len() {
        return;
    }
    let lay = Lay {
        floor: Floor::Field,
        tint: looks::field(site.land, face.name),
        share: (face.name >> 16) as f32 % 97.0 / 97.0,
        lamps: 0.0,
    };
    let (u, _, _) = face.frame(None);
    let along = if face.name.is_multiple_of(2) {
        u
    } else {
        u.left()
    };
    if latest(growth) >= Era::Brick {
        out.tilled.add_face(face);
    }
    out.sheet(middle).ground(site, &face.at, along, -0.05, &lay);
}

/// The busiest era of a settlement, in which its ways out are kept.
fn latest(growth: &Growth) -> Era {
    let eras = growth.quarters.iter().map(|q| q.era);
    eras.max().unwrap_or_default()
}

/// What a piece of a way is made of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bed {
    Trodden,
    Street,
    Country,
}

/// Whether a settlement is still no more than the village of its founders, which is
/// drawn by somebody else with its own woods and the fields that are counted. The city
/// then adds the ways that are gone and makes up no land of its own round them.
pub fn is_village(growth: &Growth, shown: usize) -> bool {
    let [quarter] = &growth.quarters[..] else {
        return false;
    };
    let is_old = quarter.era == Era::Wood && quarter.halls == 0;
    is_old && usize::from(quarter.houses) <= shown && growth.marks.is_empty()
}

/// The ways out of a village, from where the ground no longer shows by itself where
/// people go.
pub fn ways_out(city: &City, growth: &Growth) -> Drawn {
    let mut out = Drawn::default();
    let (site, land) = (&*city.site, city.site.land);
    let country = Lay {
        lamps: 0.0,
        ..looks::street(land, Era::Wood)
    };
    let trail = Lay {
        share: 0.85,
        ..country
    };
    // Half its width and whether it is gone today, for each way or part of one.
    let mut ways: BTreeMap<u32, (bool, f64, Vec<P>)> = BTreeMap::new();
    let mut add = |way: u32, (is_used, half): (bool, f64), line: &[P]| {
        let known = ways.entry(way).or_default();
        *known = (known.0 || is_used, known.1.max(half), known.2.clone());
        if line.len() > known.2.len() {
            known.2 = line.to_vec();
        }
    };
    for (arm, way) in growth.arms.iter().zip(&city.arms) {
        if *way == BORDER {
            continue;
        }
        let is_used = arm.left == NEVER;
        let busy = (f64::from(arm.loads) / MANY_LOADS).min(1.0);
        let half = if is_used { 1.1 + 1.6 * busy } else { 1.0 };
        let bearing = f64::from(radians(arm.bearing));
        let of = |way: u32| &city.ground.ways[way as usize];
        let line = outward(&of(*way).line, |end| -turn(end.angle(), bearing).abs());
        add(*way, (is_used, half), &line);
        // It may leave an old lane somewhere outside: that is gone as far as there.
        let mut leaves = line.first().copied().unwrap_or_default();
        let mut from = of(*way).ends[0];
        while from != BORDER && leaves.len() > TRODDEN_M {
            let stem = &of(from).line;
            let line = outward(stem, |end| -turn(end.angle(), leaves.angle()).abs());
            let far = |i: &usize| line[*i].to(leaves);
            let last = (0..line.len()).min_by(|a, b| far(a).total_cmp(&far(b)));
            add(from, (is_used, half), &line[..=last.unwrap_or(0)]);
            leaves = line.first().copied().unwrap_or_default();
            from = of(from).ends[0];
        }
    }
    for (is_used, half, line) in ways.into_values() {
        // Among the houses the worn ground of the terrain draws them.
        let is_near = |s: &[P]| s[0].mix(s[1], 0.5).len() < TRODDEN_M;
        let near = line.windows(2).take_while(|s| is_near(s)).count();
        if near > 0 {
            out.streets.push(Road {
                line: line[..=near].to_vec(),
                half,
                lamps: 0.0,
                busy: 0.0,
                carts: 0.0,
                up: 0.0,
            });
        }
        if near + 1 < line.len() {
            let lay = if is_used { &country } else { &trail };
            out.way(site, &line[near..], half, 3, lay);
        }
    }
    out
}

/// The part of a line that leads out from where it is nearest to the square. A lane
/// that goes through the village has two such parts: the better one.
fn outward(line: &[P], worth: impl Fn(P) -> f64) -> Vec<P> {
    let near = (0..line.len()).min_by(|a, b| line[*a].len().total_cmp(&line[*b].len()));
    let near = near.unwrap_or(0);
    let mut back = line[..=near.min(line.len().saturating_sub(1))].to_vec();
    back.reverse();
    let on = &line[near..];
    let end = |part: &[P]| part.last().copied().unwrap_or_default();
    if back.len() < 2 || on.len() > 1 && worth(end(on)) >= worth(end(&back)) {
        on.to_vec()
    } else {
        back
    }
}

/// Everything that belongs to no quarter: ways out, fields, rail, walls, bridges
/// and what stands apart. `quarters` say which ways are gone and where is town.
pub fn between(city: &City, growth: &Growth, quarters: &[&Drawn]) -> Drawn {
    let mut out = Drawn::default();
    for quarter in quarters {
        out.cells.join(&quarter.cells);
    }
    let in_town = |at: P, cells: &Cells| {
        let round = [
            p(0.0, 0.0),
            p(24.0, 0.0),
            p(-24.0, 0.0),
            p(0.0, 24.0),
            p(0.0, -24.0),
        ];
        round.iter().any(|d| cells.holds(at + *d))
    };
    let town = out.cells.clone();
    let (site, land, now) = (&*city.site, city.site.land, latest(growth));
    let reach = growth.quarters.iter().map(|q| f64::from(q.to_m));
    let reach = reach.fold(500.0, f64::max) + FARMLAND_M;

    let went: BTreeSet<u32> = quarters.iter().flat_map(|q| &q.shared).copied().collect();
    let country = looks::street(land, if now >= Era::Rail { now } else { Era::Wood });
    let country = Lay {
        lamps: 0.0,
        ..country
    };
    let street = looks::street(land, now);
    let people = quarters.iter().flat_map(|q| &q.near);
    let people: f64 = people.map(|piece| f64::from(piece.people)).sum();
    let metres = quarters.iter().flat_map(|q| &q.streets);
    let crowd = MAIN * f64::from(busy(people, metres.map(Road::len).sum()));
    for (i, way) in city.ground.ways.iter().enumerate() {
        let number = i as u32;
        let is_way = matches!(way.kind, Kind::Lane | Kind::Arm);
        let near = way.line.iter().any(|at| at.len() < reach + 600.0);
        if number == BORDER || !is_way || !near {
            continue;
        }
        let arm = city.arms.iter().position(|a| *a == number);
        let arm = arm.map(|n| &growth.arms[n]);
        let main = way.kind == Kind::Arm || way.half > 5.0;
        let used = went.contains(&number);
        let (half, outside) = match arm {
            Some(arm) if arm.left != NEVER => (1.0, None),
            Some(arm) => {
                let busy = (f64::from(arm.loads) / MANY_LOADS).min(1.0);
                let paved = if now >= Era::Rail { 1.6 } else { 0.0 };
                (1.1 + 1.6 * busy + paved, Some(&country))
            }
            None if used => (if now >= Era::Rail { 3.6 } else { 1.3 }, Some(&country)),
            None => (if way.half > 5.0 { 1.2 } else { 0.9 }, None),
        };
        let trail = Lay {
            share: 0.85,
            ..looks::street(land, Era::Wood)
        };
        let outside = outside.unwrap_or(&trail);
        // Paved where houses stand at it, and a road beyond.
        // Among the founders' houses the ground itself shows where people go.
        let bed = |s: &[P]| {
            let middle = s[0].mix(s[1], 0.5);
            if now == Era::Wood {
                return if middle.len() < TRODDEN_M {
                    Bed::Trodden
                } else {
                    Bed::Country
                };
            }
            if (used || main) && in_town(middle, &town) {
                Bed::Street
            } else {
                Bed::Country
            }
        };
        let mut from = 0;
        let line = &way.line;
        while from + 1 < line.len() {
            let kind = bed(&line[from..from + 2]);
            let mut to = from + 1;
            while to + 1 < line.len() && bed(&line[to..to + 2]) == kind {
                to += 1;
            }
            let part = &line[from..=to];
            let rank = if main { 3 } else { 2 };
            if kind == Bed::Trodden {
                out.streets.push(Road {
                    line: part.to_vec(),
                    half,
                    lamps: 0.0,
                    busy: 0.0,
                    carts: 0.0,
                    up: 0.0,
                });
            } else if kind == Bed::Street {
                let wide = if main { MAIN_M } else { 3.6 };
                // Where the houses end it goes over into the road outside.
                let ends = [from == 0, to + 1 == line.len()];
                let ends = ends.map(|is_end| if is_end { End::Round } else { End::To(half) });
                out.street(site, part, (wide, ends), f32::from(rank), &street);
                if let Some(road) = out.streets.last_mut() {
                    road.busy = crowd.min(THRONG) as f32;
                    let loads = arm.map_or(0.0, |arm| f64::from(arm.loads));
                    let brought = (loads / MANY_LOADS).min(1.0);
                    road.carts = (CARTS + (MOST_CARTS - CARTS) * brought) as f32;
                }
            } else if half > 1.25 || arm.is_some_and(|arm| arm.left == NEVER) {
                out.way(site, part, half, rank, outside);
            } else {
                out.path(site, part, half, rank, outside);
            }
            from = to;
        }
    }

    for face in &city.ground.faces {
        let middle = face.middle();
        match face.owner {
            Owner::Nobody if middle.len() < reach && face.area < 400_000.0 => {
                farmland(city, growth, face, &mut out);
            }
            Owner::Common => {
                let lay = Lay {
                    floor: Floor::Grass,
                    tint: Vec3::ONE,
                    share: 0.2,
                    lamps: 0.0,
                };
                out.ground(site, face, -0.04, &lay);
            }
            _ => {}
        }
    }
    square(site, land, now, &mut out);
    out.squares = across(crowd, street.lamps);
    for (i, way) in city.arms.iter().enumerate() {
        if growth.arms[i].by == By::Rail && *way != BORDER {
            rail(site, &city.ground.ways[*way as usize].line, reach, &mut out);
        }
    }
    for apart in &city.apart {
        set_apart(city, growth, apart, &street, &mut out);
    }
    out
}

/// How people cross the old square and where they stand on it.
fn across(crowd: f64, lamps: f32) -> Vec<Road> {
    let turned = |(i, off): (usize, &f64)| {
        let along = P::polar(i as f64 * 0.8 + 0.3, 1.0);
        let half = (SQUARE_M * SQUARE_M - off * off).sqrt();
        let side = along.left() * *off;
        Road {
            line: vec![side - along * half, side + along * half],
            half: 3.0,
            lamps,
            busy: (1.5 * crowd).min(THRONG) as f32,
            carts: CARTS as f32,
            up: super::paving::lift(0.0) + SQUARE_UP_M,
        }
    };
    ACROSS_M.iter().enumerate().map(turned).collect()
}

/// The old square, once it is paved; until then the terrain shows it as it is.
fn square(site: &Site, land: Homeland, now: Era, out: &mut Drawn) {
    if now == Era::Wood {
        return;
    }
    let rim: Vec<P> = (0..24u64)
        .map(|i| {
            let far = 27.0 + 5.0 * f64::from(dice::<1>(&[site.seed, i, 3])[0]);
            P::polar(i as f64 / 12.0 * PI, far)
        })
        .collect();
    let lay = looks::street(land, now.min(Era::Rail));
    out.sheet(p(0.0, 0.0))
        .ground(site, &rim, p(1.0, 0.0), SQUARE_UP_M, &lay);
}

fn rail(site: &Site, line: &[P], reach: f64, out: &mut Drawn) {
    let lay = Lay {
        floor: Floor::Rail,
        tint: paint([0.37, 0.34, 0.31]),
        share: 0.5,
        lamps: 0.0,
    };
    let end = line.iter().position(|at| at.len() > reach + 1_500.0);
    let line = &line[..end.unwrap_or(line.len())];
    for part in line.chunks(16) {
        // Each part goes on where the last ended.
        let first = part.as_ptr() as usize - line.as_ptr() as usize;
        let first = first / size_of::<P>();
        let to = (first + part.len() + 1).min(line.len());
        out.way(site, &line[first..to], 5.2, 5, &lay);
    }
    let [a, b, ..] = line else {
        return;
    };
    // The hall where the line ends, and the tracks before it.
    let along = (*b - *a).unit();
    let yard = Slab {
        at: *a + along * 95.0,
        along,
        half: p(110.0, 24.0),
    };
    for i in -2..=2 {
        let aside = along.left() * (f64::from(i) * 9.5);
        let track = [
            yard.at - along * 110.0 + aside,
            yard.at + along * 110.0 + aside,
        ];
        out.way(site, &track, 4.7, 4, &lay);
    }
    let shed = Slab {
        at: *a + along * 62.0,
        along,
        half: p(58.0, 20.0),
    };
    out.stand(Piece {
        wall: 8.0,
        rise: 7.0,
        skin: Skin::Glass,
        cover: Cover::Iron,
        shape: Shape::Along,
        roof: paint([0.42, 0.44, 0.45]),
        paint: paint([0.40, 0.42, 0.42]),
        ..slab_piece(site, &shed, 0.1)
    });
    let head = Slab {
        at: *a - along * 4.0,
        along: along.left(),
        half: p(34.0, 7.5),
    };
    out.stand(Piece {
        wall: 13.0,
        rise: 5.0,
        kind: Built::House,
        skin: Skin::Brick,
        cover: Cover::Slate,
        shape: Shape::Hipped,
        era: Era::Rail as u32,
        floors: 3,
        roof: paint([0.35, 0.35, 0.37]),
        paint: paint([0.52, 0.36, 0.28]),
        ..slab_piece(site, &head, 0.1)
    });
}

/// Masonry of a wall, tower or pier.
fn masonry(site: &Site, slab: &Slab, up: f32, wall: f32) -> Piece {
    Piece {
        wall,
        skin: Skin::Stone,
        cover: Cover::Tar,
        roof: paint([0.50, 0.47, 0.41]),
        paint: paint([0.58, 0.55, 0.48]),
        age: 0.6,
        ..slab_piece(site, slab, up)
    }
}

const WALL_HIGH_M: f32 = 7.0;
const TOWERS_M: f64 = 55.0;

fn set_apart(city: &City, growth: &Growth, apart: &Apart, street: &Lay, out: &mut Drawn) {
    let site = &*city.site;
    match apart {
        Apart::Wall {
            lines,
            gates,
            since,
            until,
        } if *since <= growth.year => {
            for line in lines {
                if growth.year < *until {
                    wall(site, line, gates, out);
                } else {
                    ring(site, line, street, out);
                }
            }
        }
        Apart::Bridge { from, to, since } if *since <= growth.year => {
            bridge(site, *from, *to, street, out);
        }
        Apart::Quay { line, since } if *since <= growth.year => {
            let lay = Lay {
                floor: Floor::Stone,
                tint: paint([0.55, 0.52, 0.46]),
                share: 0.4,
                lamps: 0.5 * street.lamps,
            };
            out.way(site, line, 4.8, 3, &lay);
        }
        Apart::Seat { kind, face, since } if *since <= growth.year => {
            seat(site, *kind == MarkKind::Palace, face, out);
        }
        _ => {}
    }
}

fn wall(site: &Site, line: &[P], gates: &[P], out: &mut Drawn) {
    let line = Line::new(line.to_vec());
    let steps = (line.len() / 8.0).ceil().max(1.0);
    for i in 0..steps as u32 {
        let [a, b] = [0.0, 1.0].map(|d| line.point((f64::from(i) + d) / steps * line.len()));
        let at = a.mix(b, 0.5);
        if gates.iter().all(|g| g.to(at) > 7.5) {
            let slab = Slab {
                at,
                along: (b - a).unit(),
                half: p(a.to(b) / 2.0 + 0.4, 1.1),
            };
            out.stand(masonry(site, &slab, 0.0, WALL_HIGH_M));
        }
    }
    let towers = (line.len() / TOWERS_M).floor() as u32;
    let tower = |at: P, along: P, half: f64, wall: f32| Piece {
        shape: Shape::Hipped,
        cover: Cover::Tiles,
        rise: 3.6,
        roof: paint([0.48, 0.33, 0.26]),
        ..masonry(
            site,
            &Slab {
                at,
                along,
                half: p(half, half),
            },
            0.0,
            wall,
        )
    };
    for i in 0..=towers {
        let far = f64::from(i) * TOWERS_M;
        let (at, on) = (line.point(far), line.point(far + 1.0));
        if gates.iter().all(|g| g.to(at) > 20.0) {
            let along = (on - at).unit();
            out.stand(tower(at, along, 3.0, WALL_HIGH_M + 3.5));
        }
    }
    for gate in gates {
        let near = (0..line.at.len().saturating_sub(1))
            .min_by(|a, b| line.at[*a].to(*gate).total_cmp(&line.at[*b].to(*gate)));
        let Some(i) = near else { continue };
        let along = (line.at[i + 1] - line.at[i]).unit();
        for side in [-1.0, 1.0] {
            let at = *gate + along * (6.6 * side);
            out.stand(tower(at, along, 2.9, WALL_HIGH_M + 6.0));
        }
        let arch = Slab {
            at: *gate,
            along,
            half: p(4.2, 2.4),
        };
        out.stand(masonry(site, &arch, 4.6, 5.0));
    }
}

/// Where a wall stood: a broad street with trees.
fn ring(site: &Site, line: &[P], street: &Lay, out: &mut Drawn) {
    let green = Lay {
        floor: Floor::Grass,
        tint: Vec3::ONE,
        share: 0.3,
        lamps: 0.0,
    };
    out.way(site, line, 10.5, 0, &green);
    out.way(site, line, 5.4, 3, street);
    let line = Line::new(line.to_vec());
    for i in 0..(line.len() / 12.0) as u64 {
        let far = i as f64 * 12.0;
        let at = line.point(far);
        let along = (line.point(far + 1.0) - at).unit();
        for side in [-1.0, 1.0] {
            let name = number(&[i, side as i64 as u64, 9]);
            let spot = at + along.left() * (8.0 * side);
            out.trees.push(tree(site, spot, 3.0, name));
        }
    }
}

fn bridge(site: &Site, from: P, to: P, street: &Lay, out: &mut Drawn) {
    let along = (to - from).unit();
    let (from, to) = (from - along * 9.0, to + along * 9.0);
    let level = |at: P| over(site, at, 0.0).y;
    let deck = level(from).max(level(to)) + 0.9;
    let middle = from.mix(to, 0.5);
    let part = |at: P, half: P, foot: f32, wall: f32| {
        let mut piece = masonry(site, &Slab { at, along, half }, 0.0, wall);
        piece.at.y = foot;
        piece
    };
    let long = from.to(to) / 2.0;
    out.stand(Piece {
        cover: Cover::Tar,
        roof: street.tint,
        ..part(middle, p(long, 3.6), deck - 0.9, 0.9)
    });
    for side in [-1.0, 1.0] {
        let at = middle + along.left() * (3.45 * side);
        out.stand(part(at, p(long, 0.25), deck, 1.0));
    }
    let piers = (from.to(to) / 13.0).floor().max(2.0);
    for i in 1..piers as u32 {
        let at = from.mix(to, f64::from(i) / piers);
        let foot = level(at).min(deck - 6.0);
        out.stand(part(at, p(1.5, 4.4), foot, deck - 0.9 - foot));
    }
}

/// A great house of stone on ground of its own.
fn seat(site: &Site, is_palace: bool, face: &Face, out: &mut Drawn) {
    let lay = Lay {
        floor: if is_palace { Floor::Grass } else { Floor::Yard },
        tint: paint([0.48, 0.45, 0.37]),
        share: 0.35,
        lamps: 0.0,
    };
    out.ground(site, face, 0.02, &lay);
    out.cells.add_face(face);
    let (middle, (u, lo, hi)) = (face.middle(), face.frame(None));
    let fit = (hi.x - lo.x).min(200.0).min(1.4 * (hi.y - lo.y));
    let mut part = |x: f64, y: f64, half: P, wall: f32, rise: f32, shape: Shape| {
        let slab = Slab {
            at: middle + u * x + u.left() * y,
            along: u,
            half,
        };
        out.stand(Piece {
            wall,
            rise,
            kind: Built::House,
            skin: Skin::Stone,
            cover: if is_palace {
                Cover::Slate
            } else {
                Cover::Tiles
            },
            shape,
            era: Era::Brick as u32,
            floors: (wall / 4.5).max(1.0) as u32,
            roof: if is_palace {
                paint([0.34, 0.34, 0.36])
            } else {
                paint([0.45, 0.33, 0.27])
            },
            paint: paint([0.64, 0.60, 0.52]),
            age: 0.4,
            ..slab_piece(site, &slab, 0.1)
        });
    };
    if is_palace {
        let wide = (fit * 0.42).min(58.0);
        part(0.0, 0.0, p(wide, 9.0), 14.0, 6.0, Shape::Hipped);
        part(8.0 - wide, -26.0, p(8.0, 22.0), 11.0, 5.0, Shape::Gable);
        part(wide - 8.0, -26.0, p(8.0, 22.0), 11.0, 5.0, Shape::Gable);
        for i in 0..6u64 {
            for side in [-1.0, 1.0] {
                for k in 0..5u64 {
                    let x = side * (6.0 + k as f64 * wide / 6.0);
                    let at = middle + u * x + u.left() * (24.0 + 11.0 * i as f64);
                    if face.holds(at) {
                        let name = number(&[face.name, i, k, side as i64 as u64]);
                        out.trees.push(tree(site, at, 1.9, name));
                    }
                }
            }
        }
    } else {
        part(0.0, 0.0, p(17.0, 6.5), 11.0, 7.5, Shape::Along);
        part(4.0, 0.0, p(5.0, 13.0), 10.0, 6.0, Shape::Gable);
        part(-20.0, 0.0, p(4.2, 4.2), 25.0, 13.0, Shape::Hipped);
    }
}
