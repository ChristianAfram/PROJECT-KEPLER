//! What stands round a house, and what its people have done to the ground: a
//! fence with a gate to the lane, the path, wood, dung, a kitchen garden,
//! washing and the tools of their trade; weeds where nobody lives.
//!
//! The sim knows no yards. It knows who lives in a house, how many, since when,
//! what they work at and what silver they have, and a yard is made of that: see
//! [`Lot`]. Where in the yard a thing stands is rolled from the household's id,
//! so it is the same whenever one comes back. Nothing stands on a lane, by a
//! neighbour or on the square.
//!
//! Whoever builds houses elsewhere (a town, another map) can ask for the same:
//! [`layout`] needs a [`Style`] and a [`Lot`] only, [`Prop::shell`] gives the
//! mesh of each thing.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::prelude::*;
use kepler_sim::clock::YEAR;
use kepler_sim::ledger::Money;
use kepler_sim::people::{Household, Occupation};
use kepler_sim::valley::Valley;
use kepler_sim::{HouseholdId, World};

use super::mesh::hash;
use super::plan::{self, Shape, Square};
use super::props::{PANEL_M, Prop};
use crate::worn;

/// How close to another building's centre nothing is put, metres.
const HOME_KEEP_M: f32 = 8.5;
const SHOP_KEEP_M: f32 = 10.0;
const HALL_KEEP_M: f32 = 9.0;

/// Household sizes from which a house gets a wing, and also a shed.
const WING_AT: usize = 5;
const SHED_AT: usize = 7;
/// Silver a head from which nothing is missing in a yard, and from which there
/// is more than is needed, pence. In the middle of the sim's households lie some
/// 6000 after two years and 14 000 after twenty.
const ENOUGH: i64 = 4_000;
const PLENTY: i64 = 14_000;
/// Years in a house by which a yard is dug, fenced and grown in.
const DUG: i64 = 1;
const FENCED: i64 = 3;
const GROWN: i64 = 10;

/// The front fence is this far before the wall, the gap in it so wide.
const FRONT_M: f32 = 3.8;
const GATEWAY_M: f32 = 2.4;
/// How far the yard goes out from the walls, metres.
const SIDE_M: f32 = 5.2;
/// The wing of a large family is so long.
const WING_M: f32 = 3.6;
const BACK_M: f32 = 7.7;
/// One bed of a garden, and how far behind the house the first row lies.
pub const BED_M: Vec2 = Vec2::new(3.0, 2.1);
const GARDEN_M: f32 = 3.6;
/// The edge of a bed is dug sharper than the worn map would show it.
const DUG_STEEP: f32 = 3.0;

/// What most of a household work at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Trade {
    Fields,
    Woods,
    Crafts,
    Hunt,
    Fish,
    Herds,
    /// Nobody works: old people, or children alone.
    Rest,
}

impl Trade {
    pub const ALL: [Self; 7] = [
        Self::Fields,
        Self::Woods,
        Self::Crafts,
        Self::Hunt,
        Self::Fish,
        Self::Herds,
        Self::Rest,
    ];

    fn of(occupation: Occupation) -> Option<Self> {
        match occupation {
            Occupation::Farmer => Some(Self::Fields),
            Occupation::Woodcutter => Some(Self::Woods),
            Occupation::Crafter => Some(Self::Crafts),
            Occupation::Hunter => Some(Self::Hunt),
            Occupation::Fisher => Some(Self::Fish),
            Occupation::Herder => Some(Self::Herds),
            Occupation::Child | Occupation::Elder => None,
        }
    }

    fn of_household(world: &World, home: &Household) -> Self {
        let hands = |trade: &Self| {
            let trades = home
                .members
                .iter()
                .filter_map(|p| Self::of(world.person(*p).occupation));
            trades.filter(|t| t == trade).count()
        };
        // The first of equals, so that it is always the same one.
        Self::ALL
            .into_iter()
            .rev()
            .max_by_key(hands)
            .filter(|t| hands(t) > 0)
            .unwrap_or(Self::Rest)
    }
}

/// Who keeps a yard, in the steps that show in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keeper {
    pub trade: Trade,
    /// 0 poor, 1 with enough, 2 rich.
    pub means: u8,
    /// 0 newly come, 1 dug in, 2 fenced, 3 long settled.
    pub years: u8,
}

/// 0 poor, 1 with enough, 2 rich, by the silver a head in pence.
pub fn means(silver: i64) -> u8 {
    match silver {
        ..ENOUGH => 0,
        ENOUGH..PLENTY => 1,
        _ => 2,
    }
}

/// A house and the ground about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lot {
    pub shape: Shape,
    /// Everything that is left to chance is rolled from this.
    pub seed: i32,
    /// Nobody, where the house stands empty or burnt.
    pub keeper: Option<Keeper>,
}

impl Lot {
    /// The yard of `household`, who hold this plot or held it last.
    pub fn of(world: &World, plot: usize, household: Option<HouseholdId>, burnt: bool) -> Self {
        let home = household.map(|id| world.household(id));
        let here = home.filter(|h| h.plot == Some(plot as u32));
        let size = here.map(|h| match h.members.len() {
            n if n >= SHED_AT => 2,
            n if n >= WING_AT => 1,
            _ => 0,
        });
        let keeper = here.filter(|_| !burnt).map(|h| {
            let silver = world.money.balance(Money::Purse(h.id));
            let years = (world.tick - since(world, h)) / YEAR;
            Keeper {
                trade: Trade::of_household(world, h),
                means: means(silver / h.members.len().max(1) as i64),
                years: match years {
                    ..DUG => 0,
                    DUG..FENCED => 1,
                    FENCED..GROWN => 2,
                    _ => 3,
                },
            }
        });
        Self {
            shape: Shape::of(plot, size),
            seed: household.map_or(plot as i32, |id| {
                (id.0 as i32).wrapping_mul(31) + plot as i32
            }),
            keeper,
        }
    }

    /// The yard of somebody of whom nothing is known.
    pub fn plain(plot: usize, size: u8) -> Self {
        Self {
            shape: Shape::of(plot, Some(size)),
            seed: plot as i32,
            keeper: Some(Keeper {
                trade: Trade::Fields,
                means: 1,
                years: 2,
            }),
        }
    }

    /// As much of it as leaves marks on the ground: what comes and goes with a
    /// household's silver and work does not, so the ground is seldom drawn anew.
    pub fn marks(self) -> Self {
        Self {
            keeper: self.keeper.map(|k| Keeper {
                trade: Trade::Fields,
                means: 1,
                ..k
            }),
            ..self
        }
    }

    pub fn roll(&self, n: i32) -> f32 {
        hash(self.seed, n + 100)
    }

    /// Which side of the house the garden lies on, along x.
    fn garden_side(&self) -> f32 {
        if self.roll(1) < 0.5 { -1.0 } else { 1.0 }
    }

    /// The yard's bounds in the house's frame.
    fn bounds(&self) -> Rect {
        let half = self.shape.half();
        let wing = if self.shape.size.unwrap_or(0) > 0 {
            WING_M - 1.0
        } else {
            0.0
        };
        Rect::from_corners(
            Vec2::new(-half.x - SIDE_M, -half.y - BACK_M),
            Vec2::new(half.x + SIDE_M + wing, half.y + FRONT_M),
        )
    }

    /// Beds of the garden: by the mouths to feed and the years it was dug.
    fn beds(&self) -> usize {
        let Some(keeper) = self.keeper else { return 0 };
        let mouths = usize::from(self.shape.size.unwrap_or(0));
        [1, 2, 4, 4][usize::from(keeper.years.min(3))] + if keeper.years > 1 { mouths } else { 0 }
    }
}

/// When a household was founded; its house is taken to be as old.
pub fn since(world: &World, home: &Household) -> i64 {
    world.events.get(home.founded).map_or(0, |e| e.tick)
}

/// One thing, in its house's own frame.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub prop: Prop,
    pub at: Vec2,
    pub yaw: f32,
}

/// What a land's yards are made of.
pub struct Style {
    pub fence: Prop,
    pub broken: Prop,
    /// Stands about where the years have been kind, in place of some fence.
    pub hedge: Option<Prop>,
    pub fuel: Prop,
    /// What gathers where nobody sweeps, and how many of it.
    pub stray: Prop,
    pub strays: i32,
    /// Share of the houses with a garden dug.
    pub gardens: f32,
    pub extras: fn(&mut Yard, Keeper),
}

/// A yard being laid out.
pub struct Yard {
    pub lot: Lot,
    pub half: Vec2,
    /// -1 or 1: the side of the garden along x.
    pub side: f32,
    items: Vec<Item>,
}

impl Yard {
    pub fn put(&mut self, prop: Prop, x: f32, z: f32, yaw: f32) {
        self.items.push(Item {
            prop,
            at: Vec2::new(x, z),
            yaw,
        });
    }

    pub fn roll(&self, n: i32) -> f32 {
        self.lot.roll(n)
    }

    /// A row of panels, some of them `lost`.
    fn run(&mut self, prop: Prop, from: Vec2, to: Vec2, salt: i32, lost: f32) {
        // Rather a hand too close than a gap at every post.
        let n = (from.distance(to) / PANEL_M).ceil().max(1.0) as i32;
        let step = (to - from) / n as f32;
        let yaw = (-step.y).atan2(step.x);
        for k in 0..n {
            if self.roll(salt + k) >= lost {
                let at = from + step * (k as f32 + 0.5);
                // No two neighbours of a hedge or a wall alike.
                let either_way = matches!(prop, Prop::Hedge | Prop::MudWall | Prop::StoneWall);
                let turned = either_way && self.roll(salt + 50 + k) < 0.5;
                self.put(prop, at.x, at.y, yaw + if turned { PI } else { 0.0 });
            }
        }
    }

    /// Round the yard, a side more with the years, and open at the gate.
    fn enclose(&mut self, style: &Style) {
        let Rect { min, max } = self.lot.bounds();
        let (years, means, broken) = match self.lot.keeper {
            Some(k) => (k.years, k.means, false),
            None => (3, 1, true),
        };
        let lost = if broken {
            0.45
        } else {
            [0.14, 0.04, 0.02][usize::from(means.min(2))]
        };
        // A hedge needs its years.
        let hedge = style.hedge.filter(|_| years > 2 && self.roll(2) < 0.55);
        let fence = if broken { style.broken } else { style.fence };
        let round = hedge.unwrap_or(fence);
        let corner = |x: f32, z: f32| Vec2::new(x, z);
        let near = if self.side > 0.0 { max.x } else { min.x };
        let far = if self.side > 0.0 { min.x } else { max.x };
        if years > 0 {
            // First the garden: hens are quicker than cabbages.
            self.run(round, corner(min.x, min.y), corner(max.x, min.y), 200, lost);
            self.run(round, corner(near, max.y), corner(near, min.y), 300, lost);
        }
        if years > 1 {
            self.run(round, corner(far, min.y), corner(far, max.y), 400, lost);
        }
        if years > 1 && self.roll(3) < 0.8 {
            let gate = GATEWAY_M * 0.5;
            self.run(fence, corner(min.x, max.y), corner(-gate, max.y), 500, lost);
            self.run(fence, corner(gate, max.y), corner(max.x, max.y), 600, lost);
            if !broken {
                // Left standing open, inwards.
                let open = -1.9 + 0.7 * self.roll(4);
                self.put(Prop::Gate, -gate, max.y, -open);
            }
        }
    }

    fn garden(&mut self) {
        let beds = self.lot.beds();
        let across = if beds > 1 { beds.div_ceil(2).min(3) } else { 1 };
        // Its middle a little to its side, so that the yard has room beside it.
        let reach = self.half.x + SIDE_M - 1.0 - BED_M.x * 0.5 * across as f32;
        let middle = self.side * reach.min(self.half.x * 0.6 + 1.0);
        for k in 0..beds {
            let (i, j) = (k % across, k / across);
            let x = middle + (i as f32 - (across as f32 - 1.0) * 0.5) * BED_M.x;
            let z = -self.half.y - GARDEN_M - BED_M.y * j as f32;
            let turned = if self.roll(20 + k as i32) < 0.5 {
                PI
            } else {
                0.0
            };
            self.put(Prop::VegBed, x, z, turned);
        }
    }

    /// What everybody has who lives by a hearth.
    fn keep(&mut self, style: &Style, keeper: Keeper) {
        let (hw, hd, away) = (self.half.x, self.half.y, -self.side);
        if self.roll(5) < style.gardens {
            self.garden();
        }
        self.put(style.fuel, 1.5, -hd - 0.8, (self.roll(6) - 0.5) * 0.1);
        let corner = if self.roll(7) < 0.5 { -1.0 } else { 1.0 };
        if keeper.means > 0 {
            self.put(
                Prop::Barrel,
                corner * (hw - 0.3),
                hd + 0.5,
                self.roll(8) * TAU,
            );
        }
        if keeper.years > 0 && self.roll(9) < 0.5 {
            self.put(Prop::Bench, -corner * hw * 0.62, hd + 0.5, 0.0);
        }
        // The heap lies as far from the door as the yard goes.
        if keeper.years > 0 && self.roll(10) < 0.75 {
            self.put(
                Prop::DungHeap,
                away * (hw + 2.6),
                -hd - 6.1,
                self.roll(11) * TAU,
            );
        }
        let washing = if self.roll(12) < 0.5 {
            Prop::Washing
        } else {
            Prop::Sheets
        };
        if self.roll(13) < 0.8 {
            let lean = (self.roll(14) - 0.5) * 0.3;
            self.put(washing, -hw - 2.9, -0.6, FRAC_PI_2 + lean);
        }
        for k in 0..3 {
            // In the corners that the scythe does not reach.
            let Rect { min, max } = self.lot.bounds();
            let x = if k == 1 { max.x - 0.6 } else { min.x + 0.6 };
            let z = if k == 2 { hd * 0.4 } else { min.y + 0.7 };
            if self.roll(16 + k) < 0.5 {
                self.put(style.stray, x, z, self.roll(60 + k) * TAU);
            }
        }
    }

    /// Bees, for whoever has lived long in one place where there is blossom.
    pub fn bees(&mut self, keeper: Keeper) {
        if keeper.years > 2 && self.roll(15) < 0.3 {
            let x = -self.side * (self.half.x + 3.6);
            self.put(Prop::Skeps, x, -self.half.y - 2.4, self.side * FRAC_PI_2);
        }
    }

    /// The tools of the trade, by the front of the house where they are at hand.
    fn work(&mut self, style: &Style, keeper: Keeper) {
        let (hw, hd) = (self.half.x, self.half.y);
        // Put down where the work ended, not where it would look well.
        let x = -hw - 1.35 - 0.6 * self.roll(33);
        let z = hd + 1.3 + 0.9 * self.roll(34);
        let turn = (self.roll(30) - 0.5) * 1.4;
        let at_wall = hw * (0.5 + 0.2 * self.roll(35));
        // Beside the house, where no wing stands.
        let beside = (self.lot.shape.size == Some(0)).then_some(hw + 2.2);
        let extra = match keeper.trade {
            Trade::Fields => {
                self.put(Prop::Plough, x, z, turn);
                self.put(Prop::Tools, at_wall, hd + 0.2, 0.0);
                Prop::Handcart
            }
            Trade::Woods => {
                self.put(Prop::Sawhorse, x, z, turn);
                self.put(Prop::ChoppingBlock, x + 1.4, z - 1.3, self.roll(31) * TAU);
                style.fuel
            }
            Trade::Crafts => {
                self.put(Prop::Workbench, x, z, turn);
                self.put(Prop::Crate, x + 1.5, z - 1.4, turn * 2.0);
                Prop::Sacks
            }
            Trade::Hunt => {
                self.put(Prop::HideFrame, x, z, turn);
                self.put(Prop::ChoppingBlock, x + 1.7, z - 1.2, self.roll(31) * TAU);
                Prop::HideFrame
            }
            Trade::Fish => {
                self.put(Prop::Nets, x - 0.3, z, turn);
                self.put(Prop::Barrel, x + 1.6, z - 1.3, self.roll(31) * TAU);
                Prop::Nets
            }
            Trade::Herds => {
                self.put(Prop::Trough, x, z, turn);
                self.put(Prop::Tools, at_wall, hd + 0.2, 0.0);
                Prop::Haycock
            }
            Trade::Rest => return,
        };
        if let Some(x) = beside.filter(|_| keeper.means > 0) {
            let away = self.roll(32) - 0.7;
            self.put(extra, x, away, FRAC_PI_2 + turn);
        }
        if keeper.means > 1 {
            let x = -self.side * (hw + 2.6);
            self.put(Prop::Cart, x, -self.half.y - 1.4, FRAC_PI_2 + turn * 0.6);
        }
    }

    /// Nobody mows, sweeps or mends.
    fn forsaken(&mut self, style: &Style) {
        let (hw, hd) = (self.half.x, self.half.y);
        let Rect { min, max } = self.lot.bounds();
        for k in 0..style.strays {
            let (a, b) = (self.roll(700 + k), self.roll(740 + k));
            // Thickest along the foot of the walls, then where the garden was.
            let (x, z) = match k % 5 {
                0 => ((a - 0.5) * 2.0 * hw, hd + 0.4 + b * 0.6),
                1 => ((a - 0.5) * 2.0 * hw, -hd - 0.5 - b),
                2 => (hw + 0.5 + b, (a - 0.5) * 2.0 * hd),
                3 => (self.side * a * (hw + 2.0), -hd - 2.0 - b * 4.0),
                _ => (min.x.lerp(max.x, a), min.y.lerp(max.y, b)),
            };
            let indoors = x.abs() < hw + 0.4 && z.abs() < hd + 0.3;
            if !indoors {
                self.put(style.stray, x, z, a * TAU);
            }
        }
    }
}

/// Everything that would stand round this house if there were room.
pub fn layout(style: &Style, lot: &Lot) -> Vec<Item> {
    let mut yard = Yard {
        lot: *lot,
        half: lot.shape.half(),
        side: lot.garden_side(),
        items: Vec::new(),
    };
    yard.enclose(style);
    match lot.keeper {
        Some(keeper) => {
            yard.keep(style, keeper);
            yard.work(style, keeper);
            (style.extras)(&mut yard, keeper);
        }
        None => yard.forsaken(style),
    }
    yard.items
}

/// A house's own frame over the ground: x to its side, y out of its front.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    at: Vec2,
    side: Vec2,
    front: Vec2,
}

impl Frame {
    pub fn facing_square(valley: &Valley, at: [f32; 2]) -> Self {
        let at = Vec2::from(at);
        let front = (Vec2::from(valley.square) - at).normalize_or(Vec2::Y);
        Self {
            at,
            side: Vec2::new(-front.y, front.x),
            front,
        }
    }

    pub fn point(&self, local: Vec2) -> Vec2 {
        self.at + self.side * local.x + self.front * local.y
    }

    pub fn local(&self, p: Vec2) -> Vec2 {
        let d = p - self.at;
        Vec2::new(d.dot(self.side), d.dot(self.front))
    }

    /// The way along x of something turned by `yaw`.
    pub fn along(&self, yaw: f32) -> Vec2 {
        self.side * yaw.cos() - self.front * yaw.sin()
    }
}

/// Where things may stand.
pub struct Ground {
    /// The village's age these lanes are of, in plots built.
    pub built: usize,
    /// Every lane as a run of points with half a width.
    lanes: Vec<(Vec<Vec2>, f32)>,
    square: Square,
}

impl Ground {
    /// The lanes the worn map paints when `built` plots have ever been built.
    pub fn new(valley: &Valley, built: usize) -> Self {
        let lanes = plan::tracks(valley, built)
            .iter()
            .enumerate()
            .map(|(nth, track)| (worn::wander(track, nth), track.width * 0.5))
            .collect();
        Self {
            built,
            lanes,
            square: Square::new(valley),
        }
    }

    /// Whether a thing of radius `r` may stand at `p`, by the house on `plot`.
    pub fn clear(&self, valley: &Valley, plot: usize, p: [f32; 2], r: f32) -> bool {
        let apart = |o: &[f32; 2], keep: f32| plan::distance(*o, p) >= keep;
        let others = valley.homes.iter().enumerate();
        apart(&valley.square, plan::SQUARE_R + r)
            && apart(&self.square.barn, HALL_KEEP_M)
            && apart(&self.square.silo, HALL_KEEP_M)
            && valley.workshops.iter().all(|w| apart(w, SHOP_KEEP_M))
            && others
                .filter(|(i, _)| *i != plot)
                .all(|(_, h)| apart(h, HOME_KEEP_M))
            && self.lanes.iter().all(|(points, half)| {
                points
                    .windows(2)
                    .all(|s| plan::off_segment(p, s[0].into(), s[1].into()) >= half + r * 0.8)
            })
    }

    /// What does stand round the house on `plot`, and where in the valley.
    pub fn standing(
        &self,
        valley: &Valley,
        style: &Style,
        plot: usize,
        lot: &Lot,
    ) -> Vec<(Item, [f32; 2])> {
        let frame = Frame::facing_square(valley, valley.homes[plot]);
        layout(style, lot)
            .into_iter()
            .map(|item| (item, frame.point(item.at).to_array()))
            .filter(|(item, at)| self.clear(valley, plot, *at, item.prop.radius()))
            .collect()
    }
}

/// Bare ground of a yard, as metres inside its edge at a point in the house's
/// frame; what stands there is `things`.
pub fn trodden(lot: &Lot, things: &[(Item, [f32; 2])], p: Vec2) -> f32 {
    let half = lot.shape.half();
    let inside = |half: Vec2, at: Vec2| {
        let q = (p - at).abs() - half;
        -(q.max(Vec2::ZERO).length() + q.max_element().min(0.0))
    };
    let Some(keeper) = lot.keeper else {
        // The grass is back at the walls.
        return inside(half + 0.3, Vec2::ZERO);
    };
    let years = f32::from(keeper.years);
    let near = inside(half + 0.8 + 0.35 * years, Vec2::ZERO);
    let front = inside(
        Vec2::new(2.2 + 0.6 * years, 2.0),
        Vec2::new(0.0, half.y + 1.6),
    );
    // Round the corner of the house to the wood and the garden.
    let side = -lot.garden_side() * (half.x + 0.9);
    let turn = Vec2::new(side, half.y + 0.8);
    let back = Vec2::new(side, -half.y - 1.6);
    let step = |a: Vec2, b: Vec2| 0.6 - plan::off_segment(p.into(), a.into(), b.into());
    let path = step(turn, back).max(step(back, Vec2::new(-side * 0.5, -half.y - 1.9)));
    let spots = things
        .iter()
        .filter_map(|(item, _)| Some(item.prop.wears()? - p.distance(item.at)));
    let spots = spots.fold(f32::MIN, f32::max);
    // The rest of the yard is walked on, but not bare.
    let bounds = lot.bounds();
    let lawn = inside(bounds.half_size(), bounds.center()).min(-1.7 + 0.3 * years);
    near.max(front).max(path).max(spots).max(lawn)
}

/// How far inside a dug bed a point is, for the map of fields.
pub fn dug(things: &[(Item, [f32; 2])], p: Vec2) -> f32 {
    things
        .iter()
        .filter(|(item, _)| item.prop == Prop::VegBed)
        .map(|(item, _)| {
            let q = (p - item.at).abs() - BED_M * 0.5;
            1.9 - DUG_STEEP * (q.max(Vec2::ZERO).length() + q.max_element().min(0.0))
        })
        .fold(f32::MIN, f32::max)
}

/// The box that a yard and all its marks lie in, as a radius about the house.
pub fn reach_m(lot: &Lot) -> f32 {
    let Rect { min, max } = lot.bounds();
    min.abs().max(max.abs()).length() + 1.0
}

/// Whether washing hangs out: by day, in the dry, and not every day.
pub fn hung(seed: i32, day: i64, hour: u8, rain_um_h: i64) -> bool {
    (8..19).contains(&hour) && rain_um_h == 0 && hash(seed, day as i32 / 2) < 0.7
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settlement::ways;
    use kepler_sim::Homeland;
    use kepler_sim::Sim;

    fn count(items: &[Item], prop: Prop) -> usize {
        items.iter().filter(|i| i.prop == prop).count()
    }

    fn lot(trade: Trade, means: u8, years: u8) -> Lot {
        Lot {
            keeper: Some(Keeper {
                trade,
                means,
                years,
            }),
            ..Lot::plain(3, 0)
        }
    }

    #[test]
    fn a_yard_is_the_same_every_time_and_another_for_others() {
        for land in Homeland::ALL {
            let style = ways(land).yard;
            let show = |lot: &Lot| format!("{:?}", layout(style, lot));
            let mine = Lot::plain(3, 0);
            assert_eq!(show(&mine), show(&mine), "{land}");
            let theirs = Lot { seed: 99, ..mine };
            assert_ne!(show(&mine), show(&theirs), "{land}");
        }
    }

    #[test]
    fn trade_silver_and_years_show_in_a_yard() {
        for land in Homeland::ALL {
            let style = ways(land).yard;
            let looks: std::collections::BTreeSet<_> = Trade::ALL
                .iter()
                .map(|t| {
                    let mut props: Vec<_> = layout(style, &lot(*t, 1, 2))
                        .iter()
                        .map(|i| i.prop)
                        .collect();
                    props.sort();
                    props
                })
                .collect();
            assert_eq!(looks.len(), Trade::ALL.len(), "{land}: a trade is not told");
            let panels = |years| count(&layout(style, &lot(Trade::Fields, 1, years)), style.fence);
            assert_eq!(panels(0), 0, "{land}: fenced on the first day");
            assert!(panels(1) > 0 && panels(2) > panels(1), "{land}");
            let cart = |means| count(&layout(style, &lot(Trade::Fields, means, 2)), Prop::Cart);
            assert_eq!((cart(1), cart(2)), (0, 1), "{land}");
        }
    }

    #[test]
    fn nobody_works_in_an_empty_yard() {
        for land in Homeland::ALL {
            let style = ways(land).yard;
            for seed in 0..30 {
                let lot = Lot {
                    seed,
                    keeper: None,
                    ..Lot::plain(3, 0)
                };
                let items = layout(style, &lot);
                assert!(
                    items
                        .iter()
                        .all(|i| [style.broken, style.stray].contains(&i.prop)
                            || Some(i.prop) == style.hedge),
                    "{land}"
                );
                assert!(count(&items, style.stray) > 4, "{land}");
            }
        }
    }

    /// The gate and the way from it to the door are free.
    #[test]
    fn nothing_stands_between_the_gate_and_the_door() {
        for land in Homeland::ALL {
            let style = ways(land).yard;
            for seed in 0..60 {
                for trade in Trade::ALL {
                    let lot = Lot {
                        seed,
                        ..lot(trade, 2, 3)
                    };
                    let half = lot.shape.half();
                    for item in layout(style, &lot) {
                        let blocks = item.at.x.abs() < 0.7 && item.at.y > half.y + 0.3;
                        assert!(!blocks, "{land}: {:?} at {}", item.prop, item.at);
                    }
                }
            }
        }
    }

    #[test]
    fn a_yard_is_the_households_own_and_follows_the_sim() {
        for land in Homeland::ALL {
            let mut sim = Sim::found(land, 7);
            sim.advance(2 * YEAR);
            let young = sim.world().clone();
            sim.advance(12 * YEAR);
            let world = sim.world();
            let mut trades = std::collections::BTreeSet::new();
            let mut settled = 0;
            for home in world.resident_households() {
                let Some(plot) = home.plot else { continue };
                let lot = Lot::of(world, plot as usize, Some(home.id), false);
                let keeper = lot.keeper.expect("somebody lives here");
                trades.insert(keeper.trade);
                settled += usize::from(keeper.years == 3);
                assert_eq!(
                    Lot::of(world, plot as usize, Some(home.id), true).keeper,
                    None
                );
                if (home.id.index()) < young.households.len()
                    && young.household(home.id).plot == home.plot
                {
                    let then = Lot::of(&young, plot as usize, Some(home.id), false);
                    assert_eq!(then.seed, lot.seed, "{land}: another yard");
                    assert!(then.keeper.is_some_and(|k| k.years <= keeper.years));
                }
            }
            assert!(trades.len() >= 3, "{land}: {trades:?}");
            assert!(settled > 5, "{land}: {settled}");
        }
    }

    #[test]
    fn the_ground_is_bare_at_the_door_and_dug_in_the_garden() {
        for land in Homeland::ALL {
            let valley = Valley::generate_in(land, 7);
            let ground = Ground::new(&valley, 20);
            let style = ways(land).yard;
            let mut dug_beds = 0;
            for plot in 0..20 {
                let lot = Lot::plain(plot, 0);
                let things = ground.standing(&valley, style, plot, &lot);
                let door = Vec2::new(0.0, lot.shape.half().y + 0.5);
                assert!(trodden(&lot, &things, door) > 0.5, "{land}");
                for (item, _) in things.iter().filter(|t| t.0.prop == Prop::VegBed) {
                    assert!(dug(&things, item.at) > 2.4, "{land}");
                    dug_beds += 1;
                }
                let empty = Lot {
                    keeper: None,
                    ..lot
                };
                assert!(trodden(&empty, &[], door) < 0.0, "{land}");
                assert!(trodden(&empty, &[], Vec2::ZERO) > 2.4, "{land}");
            }
            assert!(dug_beds > 5, "{land}: {dug_beds} beds");
        }
    }

    #[test]
    fn washing_is_taken_in_at_night_and_from_the_rain() {
        let hangs = |hour, rain| (0..40).filter(|d| hung(5, *d, hour, rain)).count();
        assert!(hangs(12, 0) > 10 && hangs(12, 0) < 40);
        assert_eq!((hangs(2, 0), hangs(12, 300)), (0, 0));
    }
}
