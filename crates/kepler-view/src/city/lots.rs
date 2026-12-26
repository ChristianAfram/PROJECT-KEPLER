//! Streets, blocks and house places within the ground of one quarter.
//!
//! What a quarter looks like from above is its fabric: how deep its blocks are, how
//! broad its houses and whether they touch. Most were never planned. Two were, and
//! only those have straight parallel streets: from [`Era::Brick`] on a landowner
//! had streets staked out on *his* field, and with [`Era::Rail`] builders covered a
//! field in one summer. Each did so on his own ground, so the straight streets
//! change direction at every old field border.

use std::f64::consts::PI;

use kepler_sim::Homeland;
use kepler_sim::growth::Era;

use super::faces::{Cut, Face, Ground, Kind, Way};
use super::geo::{Line, Luck, P, Slab, number, off, p, turn};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Roof {
    /// The ridge runs along the street, or stands gable to it.
    Along,
    Gable,
    Flat,
    /// Four slopes.
    Hipped,
}

/// A house place, in metres from the square.
#[derive(Clone, Copy, Debug)]
pub struct Lot {
    pub slab: Slab,
    /// Where its front looks, radians.
    pub facing: f64,
    pub floors: u8,
    pub roof: Roof,
    /// The way its door is at.
    pub way: u32,
    pub block: u32,
    /// Behind another house, and not at the street.
    pub behind: bool,
    /// When it is built, against the others.
    cost: f64,
}

impl Lot {
    /// A house of the founders, older than any street plan.
    pub fn founders(slab: Slab, way: u32) -> Self {
        Self {
            facing: (-slab.at).angle(),
            slab,
            floors: 1,
            roof: Roof::Along,
            way,
            block: u32::MAX,
            behind: false,
            cost: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fabric {
    /// Grown, not laid out: crooked lanes, deep yards, no two houses alike.
    Old,
    /// Courts of the dry lands: walls touch on all sides, lanes are for shade.
    Courts,
    /// Rows of town houses at broad straight streets.
    Rows,
    /// Narrow houses for mill hands, wall to wall, street after street.
    Terraces,
    /// Tall houses round a yard.
    Tenements,
    /// Long houses and towers standing free on grass.
    Slabs,
    /// A house in its garden, at streets that curve.
    Villas,
}

struct Make {
    /// Length and breadth of a block, middle to middle of its streets.
    block: (f64, f64),
    loose: f64,
    bends: bool,
    /// Half a street, wall to middle.
    street: f64,
    front: (f64, f64),
    deep: (f64, f64),
    /// From the street's edge to the wall.
    back: (f64, f64),
    gap: (f64, f64),
    floors: (u8, u8),
    /// Rows behind the first, and the yard between.
    behind: u8,
    yard: f64,
}

fn make(fabric: Fabric) -> Make {
    match fabric {
        Fabric::Old => Make {
            block: (84.0, 50.0),
            loose: 0.2,
            bends: true,
            street: 2.9,
            front: (5.6, 9.8),
            deep: (8.5, 13.0),
            back: (0.0, 0.8),
            gap: (0.0, 1.3),
            floors: (1, 3),
            behind: 2,
            yard: 3.0,
        },
        Fabric::Courts => Make {
            block: (74.0, 58.0),
            loose: 0.24,
            bends: true,
            street: 1.9,
            front: (10.0, 16.0),
            deep: (11.0, 15.0),
            back: (0.0, 0.5),
            gap: (0.0, 0.0),
            floors: (1, 2),
            behind: 2,
            yard: 0.3,
        },
        Fabric::Rows => Make {
            block: (112.0, 66.0),
            loose: 0.1,
            bends: false,
            street: 5.0,
            front: (7.0, 9.5),
            deep: (10.5, 13.0),
            back: (0.0, 0.3),
            gap: (0.0, 0.0),
            floors: (3, 4),
            behind: 1,
            yard: 8.0,
        },
        Fabric::Terraces => Make {
            block: (138.0, 43.0),
            loose: 0.03,
            bends: false,
            street: 5.0,
            front: (5.2, 6.0),
            deep: (9.0, 10.0),
            back: (1.0, 1.0),
            gap: (0.0, 0.0),
            floors: (2, 2),
            behind: 0,
            yard: 0.0,
        },
        Fabric::Tenements => Make {
            block: (128.0, 88.0),
            loose: 0.05,
            bends: false,
            street: 8.5,
            front: (17.0, 24.0),
            deep: (13.0, 14.0),
            back: (0.0, 0.0),
            gap: (0.0, 0.0),
            floors: (5, 6),
            behind: 1,
            yard: 9.0,
        },
        Fabric::Slabs => Make {
            block: (230.0, 170.0),
            loose: 0.12,
            bends: false,
            street: 10.0,
            front: (45.0, 80.0),
            deep: (12.0, 13.0),
            back: (8.0, 8.0),
            gap: (14.0, 14.0),
            floors: (5, 12),
            behind: 0,
            yard: 0.0,
        },
        Fabric::Villas => Make {
            block: (190.0, 72.0),
            loose: 0.13,
            bends: true,
            street: 5.0,
            front: (9.0, 13.5),
            deep: (8.0, 10.5),
            back: (5.0, 7.5),
            gap: (6.0, 9.5),
            floors: (1, 2),
            behind: 0,
            yard: 0.0,
        },
    }
}

/// What is already there when a quarter is built, or is kept free.
pub struct Around<'a> {
    pub land: Homeland,
    pub seed: u64,
    pub quarter: u8,
    pub first: Era,
    /// Where it begins, and how wide it is.
    pub from: P,
    pub reach: f64,
    /// The way it grew along.
    pub arm: &'a [P],
    /// Where the rail stops, if near.
    pub stops: &'a [P],
    /// Villages that lay here before the town came.
    pub hamlets: &'a [P],
    /// Strips along a way that hold one row of houses: name of the face, and the way.
    pub ribbons: &'a [(u64, u32)],
    /// Houses older than the streets, in the village of the founders.
    pub old: &'a [Slab],
}

/// The ground of a quarter when all its streets are laid.
#[derive(Clone, Debug, Default)]
pub struct Built {
    pub blocks: Vec<Block>,
    /// In the order in which they are built.
    pub lots: Vec<Lot>,
    /// Where mill halls stand, each as wide as they come.
    pub halls: Vec<Slab>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Houses(Fabric),
    /// Kept open: a market, a green, later a park.
    Open,
    /// For mills and their yards.
    Mills,
    /// Sidings and sheds by the rail.
    Yard,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub face: Face,
    pub used: Use,
    /// The one way that houses stand at, if the ground behind stays field.
    pub only: Option<u32>,
}

impl Fabric {
    /// House places on a hectare of fields, streets and greens and all, as they
    /// come out on the mean. By it a quarter is given its ground.
    pub fn places_per_ha(self) -> f64 {
        match self {
            Self::Old | Self::Courts => 43.0,
            Self::Rows => 40.0,
            Self::Terraces => 74.0,
            Self::Tenements => 14.0,
            Self::Slabs => 2.3,
            Self::Villas => 15.5,
        }
    }
}

/// How a field is built over: settled by where it lies.
pub fn fabric(around: &Around, field: &Face) -> Fabric {
    let mut luck = Luck::of(&[around.seed, field.name, 3]);
    let middle = field.middle();
    let far = middle.to(around.from) / around.reach.max(1.0);
    let to_stop = around
        .stops
        .iter()
        .map(|s| s.to(middle))
        .fold(f64::MAX, f64::min);
    let to_arm = super::geo::off_line(middle, around.arm);
    let to_hamlet = around
        .hamlets
        .iter()
        .map(|h| h.to(middle))
        .fold(f64::MAX, f64::min);
    if around.first >= Era::Rail && to_hamlet < 210.0 {
        // The old village is built over last and never whole.
        return Fabric::Old;
    }
    match around.first {
        Era::Wood | Era::Stone if around.land == Homeland::Desert => Fabric::Courts,
        Era::Wood | Era::Stone => Fabric::Old,
        Era::Brick => Fabric::Rows,
        Era::Rail if to_arm < 280.0 || to_stop < 700.0 || luck.chance(0.4 - 0.3 * far) => {
            Fabric::Tenements
        }
        Era::Rail => Fabric::Terraces,
        // As far as people walk from where they get out, and thinner beyond.
        Era::Wires if to_stop < 520.0 || luck.chance(0.2 - 0.18 * far) => Fabric::Slabs,
        Era::Wires if to_arm < 230.0 && luck.chance(0.6) => Fabric::Tenements,
        Era::Wires if to_stop < 1_100.0 && luck.chance(0.75) => Fabric::Rows,
        Era::Wires if to_arm < 650.0 && luck.chance(0.45) => Fabric::Terraces,
        Era::Wires => Fabric::Villas,
    }
}

/// Share of the fields that are kept as parks since there are landlords, and how
/// near a stop ground by the rail is taken for sidings, metres.
const PARKS: f64 = 0.055;
const YARDS_M: f64 = 1_500.0;

/// What a whole field is for if not for houses.
fn set_apart(ways: &[Way], field: &Face, around: &Around) -> Option<Use> {
    let mut luck = Luck::of(&[around.seed, field.name, 5]);
    if around.first < Era::Brick || !(9_000.0..150_000.0).contains(&field.area) {
        return None;
    }
    let by_rail = field
        .ways
        .iter()
        .any(|w| ways[*w as usize].kind == Kind::Rail);
    let near = around.stops.iter().any(|s| s.to(field.middle()) < YARDS_M);
    if by_rail && near && luck.chance(0.3) {
        return Some(Use::Yard);
    }
    luck.chance(PARKS).then_some(Use::Open)
}

/// One mill hall and the yard round it, metres.
const HALL: P = p(64.0, 26.0);

/// Lays the streets in the fields of a quarter and finds its house places.
pub fn build(ground: &mut Ground, fields: Vec<Face>, around: &Around) -> Built {
    let mut built = Built::default();
    let mills = mill_field(&fields, around);
    for (n, field) in fields.into_iter().enumerate() {
        if mills == Some(n) {
            built.halls = halls(ground, &field);
            built.blocks.push(Block {
                face: field,
                used: Use::Mills,
                only: None,
            });
            continue;
        }
        let ribbon = around.ribbons.iter().find(|r| r.0 == field.name);
        if let Some((_, way)) = ribbon {
            let fabric = match around.first {
                Era::Wood | Era::Stone if around.land == Homeland::Desert => Fabric::Courts,
                Era::Wood | Era::Stone => Fabric::Old,
                Era::Brick | Era::Rail => Fabric::Rows,
                Era::Wires => Fabric::Villas,
            };
            built.blocks.push(Block {
                face: field,
                used: Use::Houses(fabric),
                only: Some(*way),
            });
            continue;
        }
        if let Some(used) = set_apart(&ground.ways, &field, around) {
            built.blocks.push(Block {
                face: field,
                used,
                only: None,
            });
            continue;
        }
        let fabric = fabric(around, &field);
        let how = make(fabric);
        // A plan drawn with a line has one direction for the whole field.
        let along = (!how.bends).then(|| field.frame(None).0.angle());
        let cut = Cut {
            size: p(how.block.0, how.block.1),
            loose: how.loose,
            bends: how.bends,
            kind: Kind::Street,
            half: how.street,
            along,
        };
        let clear = |at: P| {
            let to = |s: &Slab| s.at.to(at) - s.half.y - 0.6;
            around.old.iter().map(to).fold(f64::MAX, f64::min)
        };
        let mut open = vec![field];
        while let Some(face) = open.pop() {
            match ground.halve(&face, &cut, &clear) {
                Some(two) => open.extend(two),
                None => built.blocks.push(Block {
                    face,
                    used: Use::Houses(fabric),
                    only: None,
                }),
            }
        }
    }
    keep_open(&mut built.blocks, around);
    for i in 0..built.blocks.len() {
        let block = &built.blocks[i];
        if let Use::Houses(fabric) = block.used {
            place(
                &ground.ways,
                block,
                fabric,
                i as u32,
                around,
                &mut built.lots,
            );
        }
    }
    built.lots.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    built
}

/// Halls want water or rail, room, and nobody's windows: the farthest such field.
fn mill_field(fields: &[Face], around: &Around) -> Option<usize> {
    if around.first < Era::Rail || fields.len() < 4 {
        return None;
    }
    let fit = |f: &Face| {
        let wet = f.ways.len() > 3 && f.area > 15_000.0 && f.area < 160_000.0;
        wet.then(|| f.middle().len() + number(&[f.name]) as f64 / u64::MAX as f64 * 200.0)
    };
    let score = |i: &usize| fit(&fields[*i]).unwrap_or(0.0);
    (0..fields.len())
        .filter(|i| fit(&fields[*i]).is_some())
        .max_by(|a, b| score(a).total_cmp(&score(b)))
}

fn halls(ground: &Ground, field: &Face) -> Vec<Slab> {
    let (u, lo, hi) = field.frame(None);
    let v = u.left();
    let mut out = Vec::new();
    let mut y = lo.y + HALL.y;
    while y < hi.y - HALL.y * 0.5 {
        let mut x = lo.x + HALL.x * 0.6;
        while x < hi.x - HALL.x * 0.5 {
            let slab = Slab {
                at: u * x + v * y,
                along: u,
                half: HALL * 0.5,
            };
            if inside(&ground.ways, field, &slab, 6.0) {
                out.push(slab);
            }
            x += HALL.x + 16.0;
        }
        y += HALL.y + 18.0;
    }
    out
}

/// One market near where a quarter begins, and a green for every so much ground.
fn keep_open(blocks: &mut [Block], around: &Around) {
    if around.quarter == 0 {
        return;
    }
    let total: f64 = blocks.iter().map(|b| b.face.area).sum();
    let mut kept = 0.0;
    let mut order: Vec<usize> = (0..blocks.len()).collect();
    let rank = |b: &Block| {
        let far = b.face.middle().to(around.from);
        far * 0.4 + number(&[b.face.name, 5]) as f64 / u64::MAX as f64 * around.reach
    };
    order.sort_by(|a, b| rank(&blocks[*a]).total_cmp(&rank(&blocks[*b])));
    let share = match around.first {
        Era::Wood | Era::Stone => 0.02,
        Era::Brick | Era::Rail => 0.045,
        Era::Wires => 0.07,
    };
    let mut open: Vec<P> = Vec::new();
    for i in order {
        let (area, at) = (blocks[i].face.area, blocks[i].face.middle());
        // A market is no larger than it must be; a green may be.
        let large = area
            > if around.first < Era::Brick {
                3_600.0
            } else {
                14_000.0
            };
        if large && around.first < Era::Wires
            || kept + area > share * total
            || !matches!(blocks[i].used, Use::Houses(_))
        {
            continue;
        }
        if open.iter().all(|o| o.to(at) > 260.0) {
            blocks[i].used = Use::Open;
            open.push(at);
            kept += area;
        }
    }
}

/// Whether a house stands in the block and off all its streets.
fn inside(ways: &[Way], face: &Face, slab: &Slab, keep: f64) -> bool {
    let (reach, thin) = (slab.half.len(), slab.half.x.min(slab.half.y));
    let c = slab.corners();
    // Corners, and the middle of long walls against bending ways.
    let wall = [
        c[0],
        c[1],
        c[2],
        c[3],
        c[0].mix(c[1], 0.5),
        c[2].mix(c[3], 0.5),
    ];
    let clear = face.edges().all(|(a, b, w)| {
        let need = ways[w as usize].half.max(keep) - 0.35;
        let away = off(slab.at, a, b);
        away > need + reach || away > need + thin && wall.iter().all(|q| off(*q, a, b) > need)
    });
    clear && face.holds(slab.at)
}

/// A run of edges at one way.
struct Side {
    way: u32,
    line: Line,
}

fn sides(face: &Face) -> Vec<Side> {
    let n = face.at.len();
    // Begin where the way changes, or a side would be found in two parts.
    let start = (0..n)
        .find(|i| face.ways[*i] != face.ways[(*i + n - 1) % n])
        .unwrap_or(0);
    let mut out: Vec<(u32, Vec<P>)> = Vec::new();
    for k in 0..n {
        let i = (start + k) % n;
        let (a, b) = (face.at[i], face.at[(i + 1) % n]);
        let bend = out.last().map_or(9.0, |(_, l)| {
            let m = l.len();
            turn((l[m - 1] - l[m - 2]).angle(), (b - a).angle()).abs()
        });
        match out.last_mut() {
            Some((w, line)) if *w == face.ways[i] && bend < 0.7 => line.push(b),
            _ => out.push((face.ways[i], vec![a, b])),
        }
    }
    out.into_iter()
        .map(|(way, l)| Side {
            way,
            line: Line::new(l),
        })
        .collect()
}

/// Shares of a quarter's width that places wait which are not taken at once.
const GAP_WAITS: f64 = 0.45;
const YARD_WAITS: f64 = 0.85;

/// All house places of one block, each clear of those built before it.
fn place(
    ways: &[Way],
    ground: &Block,
    fabric: Fabric,
    block: u32,
    around: &Around,
    out: &mut Vec<Lot>,
) {
    let how = make(fabric);
    let (face, only) = (&ground.face, ground.only);
    let mut luck = Luck::of(&[around.seed, face.name, 11]);
    let mut found: Vec<Lot> = Vec::new();
    // Whole blocks go up together where builders build and not families.
    let (by_block, by_house) = match fabric {
        Fabric::Terraces | Fabric::Slabs => (0.34, 0.02),
        Fabric::Tenements | Fabric::Rows | Fabric::Villas => (0.26, 0.10),
        Fabric::Old | Fabric::Courts => (0.12, 0.24),
    };
    let of_block = luck.unit() * by_block * around.reach;
    let mut cost = |at: P, later: f64, luck: &mut Luck| {
        let from_arm = super::geo::off_line(at, around.arm);
        at.to(around.from) * 0.75
            + from_arm * 0.8
            + of_block
            + (luck.unit() * by_house + later) * around.reach
    };
    if fabric == Fabric::Slabs {
        slabs(ways, face, block, &how, &mut luck, &mut cost, &mut found);
    } else {
        // Farther out room is not dear yet, and gaps are wider.
        let loose = if fabric == Fabric::Old {
            let far = (face.middle().to(around.from) / around.reach).min(1.0);
            let poor = if around.first == Era::Wood { 0.4 } else { 0.0 };
            (poor + 0.4 * far * luck.range(0.5, 1.2)).min(1.0)
        } else {
            0.0
        };
        let same_front = luck.range(how.front.0, how.front.1);
        let same_deep = luck.range(how.deep.0, how.deep.1);
        let gables = luck.chance(0.45);
        let floors =
            f64::from(how.floors.0) + luck.unit() * f64::from(how.floors.1 - how.floors.0 + 1);
        for side in sides(face) {
            let way = &ways[side.way as usize];
            if matches!(way.kind, Kind::Border | Kind::Rail)
                || side.line.len() < 9.0
                || only.is_some_and(|w| w != side.way)
            {
                continue;
            }
            let street = way.half.max(how.street);
            let mut s = how.street + how.back.0;
            while s < side.line.len() - how.front.0 {
                let grown = matches!(fabric, Fabric::Old | Fabric::Courts | Fabric::Villas);
                let (front, deep) = if grown {
                    (
                        luck.range(how.front.0, how.front.1),
                        luck.range(how.deep.0, how.deep.1),
                    )
                } else {
                    (same_front, same_deep)
                };
                let front = front.min(side.line.len() - s);
                let (a, b) = (side.line.point(s), side.line.point(s + front));
                let along = (b - a).unit();
                let square = along.left();
                let back = luck.range(how.back.0, how.back.1) + loose * luck.range(0.0, 3.5);
                let wait = if grown && luck.chance(0.22) {
                    GAP_WAITS
                } else {
                    0.0
                };
                let mut first = street + back;
                let roof = roof(fabric, around.land, gables, &mut luck);
                let floors = (floors + luck.sway(0.8))
                    .clamp(f64::from(how.floors.0), f64::from(how.floors.1) + 0.9)
                    as u8;
                let twist = if grown {
                    luck.sway(0.035 + 0.05 * loose)
                } else {
                    0.0
                };
                // Not everybody has built in the yard.
                let sheds = grown || fabric == Fabric::Tenements || luck.chance(0.35);
                for row in 0..=if sheds && only.is_none() {
                    how.behind
                } else {
                    0
                } {
                    // Houses in the yard are smaller and stand across.
                    let (w, d) = match (row, fabric) {
                        (0, _) | (_, Fabric::Courts) => (front, deep),
                        (_, Fabric::Tenements) => (front.min(12.0), 15.0),
                        _ => (front.min(5.5 + 2.0 * luck.unit()), 8.0 + 3.0 * luck.unit()),
                    };
                    let turned = P::polar(along.angle() + twist, 1.0);
                    let shift = if row > 0 && fabric != Fabric::Courts {
                        luck.sway(((front - w) / 2.0).max(0.0))
                    } else {
                        0.0
                    };
                    let at = a.mix(b, 0.5) + along * shift + square * (first + d / 2.0);
                    let slab = Slab {
                        at,
                        along: turned,
                        half: p(w / 2.0, d / 2.0),
                    };
                    let later = if row == 0 {
                        wait
                    } else {
                        YARD_WAITS + 0.12 * f64::from(row)
                    };
                    found.push(Lot {
                        slab,
                        facing: (-turned.left()).angle(),
                        floors: if row == 0 {
                            floors
                        } else {
                            floors.saturating_sub(1).max(1)
                        },
                        roof: if row == 0 { roof } else { yard_roof(roof) },
                        way: side.way,
                        block,
                        behind: row > 0,
                        cost: cost(at, later, &mut luck),
                    });
                    first += d + how.yard * luck.range(0.8, 1.3);
                }
                let gap = luck.range(how.gap.0, how.gap.1);
                s += front + if gap < 0.7 { 0.0 } else { gap } * (1.0 + 2.2 * loose);
            }
        }
    }
    found.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    let mut stand: Vec<Slab> = around
        .old
        .iter()
        .filter(|s| face.away(s.at) < 20.0)
        .copied()
        .collect();
    for lot in found {
        if inside(ways, face, &lot.slab, 1.0) && !stand.iter().any(|s| s.hits(&lot.slab)) {
            stand.push(lot.slab);
            out.push(lot);
        }
    }
}

fn roof(fabric: Fabric, land: Homeland, gables: bool, luck: &mut Luck) -> Roof {
    match fabric {
        _ if land == Homeland::Desert => Roof::Flat,
        Fabric::Courts | Fabric::Slabs => Roof::Flat,
        Fabric::Old if luck.chance(if gables { 0.75 } else { 0.15 }) => Roof::Gable,
        Fabric::Villas if luck.chance(0.45) => Roof::Hipped,
        Fabric::Villas if luck.chance(0.3) => Roof::Gable,
        _ => Roof::Along,
    }
}

fn yard_roof(front: Roof) -> Roof {
    match front {
        Roof::Along => Roof::Gable,
        other => other,
    }
}

/// Long houses side by side, all turned to the same sun, or towers.
fn slabs(
    ways: &[Way],
    face: &Face,
    block: u32,
    how: &Make,
    luck: &mut Luck,
    cost: &mut impl FnMut(P, f64, &mut Luck) -> f64,
    out: &mut Vec<Lot>,
) {
    let (u, lo, hi) = face.frame(None);
    let turned = if luck.chance(0.5) { u } else { u.left() };
    let (u, lo, hi) = if turned == u {
        (u, lo, hi)
    } else {
        face.frame(Some(turned.angle()))
    };
    let v = u.left();
    let towers = luck.chance(0.34);
    let (w, d) = if towers {
        (luck.range(20.0, 26.0), luck.range(20.0, 26.0))
    } else {
        (
            luck.range(how.front.0, how.front.1),
            luck.range(how.deep.0, how.deep.1),
        )
    };
    let floors = if towers {
        luck.range(14.0, 32.0)
    } else {
        luck.range(5.0, 12.9)
    };
    let step = if towers {
        p(w + 30.0, d + 32.0)
    } else {
        p(w + how.gap.0, d + 14.0 + 2.2 * floors)
    };
    let count = |span: f64, step: f64| ((span - 2.0 * how.street) / step).floor().max(1.0) as usize;
    let (nx, ny) = (count(hi.x - lo.x, step.x), count(hi.y - lo.y, step.y));
    let edge = p(
        (hi.x - lo.x - nx as f64 * step.x) / 2.0,
        (hi.y - lo.y - ny as f64 * step.y) / 2.0,
    );
    // Every other row is set back, as such places are.
    let set = if luck.chance(0.5) { step.x * 0.25 } else { 0.0 };
    for j in 0..ny {
        for i in 0..nx {
            let x = lo.x + edge.x + (i as f64 + 0.5) * step.x + if j % 2 == 0 { set } else { -set };
            let y = lo.y + edge.y + (j as f64 + 0.5) * step.y;
            let at = u * x + v * y;
            let near = |e: &(P, P, u32)| off(at, e.0, e.1);
            let way = face
                .edges()
                .filter(|e| ways[e.2 as usize].kind != Kind::Border)
                .min_by(|a, b| near(a).total_cmp(&near(b)))
                .map_or(0, |e| e.2);
            out.push(Lot {
                slab: Slab {
                    at,
                    along: u,
                    half: p(w / 2.0, d / 2.0),
                },
                facing: (-v).angle().rem_euclid(2.0 * PI),
                floors: floors as u8,
                roof: Roof::Flat,
                way,
                block,
                behind: false,
                cost: cost(at, 0.0, luck),
            });
        }
    }
}
