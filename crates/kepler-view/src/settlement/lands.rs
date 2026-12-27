//! How each homeland builds: one table. Whoever needs a house, a store, a yard
//! or a smoke hole asks [`ways`] and not the homeland.
//!
//! Footprints are the same everywhere ([`Shape::half`]), so that lanes, grass
//! and clutter keep clear of houses alike in every land.

use bevy::prelude::*;
use kepler_sim::Homeland;

use super::cottage::{self, House};
use super::mesh::Shell;
use super::plan::Shape;
use super::props::Prop;
use super::works::{self, CRIB_HALF, STORE_BASE, STORE_HEIGHT, WORKSHOP_CHIMNEY};
use super::yard::{Keeper, Style, Yard};
use super::{desert, snow, woods};

/// The column of grain that shows the common store.
#[derive(Clone, Copy, Debug)]
pub struct Bin {
    /// Half the grain's floor, metres.
    pub half: Vec2,
    /// Its floor above the ground, and its height when full.
    pub base: f32,
    pub height: f32,
}

pub struct Ways {
    pub house: fn(Shape) -> House,
    /// Where the smoke of a meal comes out, in the house's own frame.
    pub smoke: fn(Shape) -> Vec3,
    /// Just outside a front window, where its light falls.
    pub lamp: fn(Shape) -> Vec3,
    /// What stands round a house, see [`super::yard`].
    pub yard: &'static Style,
    /// A forge for kind 0, a woodwright's shed for 1.
    pub workshop: fn(usize) -> Shell,
    pub workshop_smoke: Vec3,
    /// The building beside the store.
    pub hall: fn() -> Shell,
    /// The open frame that the grain lies in.
    pub store: fn() -> Shell,
    pub bin: Bin,
    pub well: fn() -> Shell,
    /// Whether the square is cobbled in time, or stays bare trodden earth.
    pub paved: bool,
}

const GRAIN: Vec2 = Vec2::new(CRIB_HALF.x - 0.28, CRIB_HALF.y - 0.28);

/// Just outside the left front window of a timbered or log house.
fn front_window(shape: Shape) -> Vec3 {
    let [w, d, ..] = shape.measures();
    Vec3::new(-w * 0.31, 1.35, d * 0.5 + 0.45)
}

/// Bees, and winter hay for the cow beside the heap.
fn extras(yard: &mut Yard, keeper: Keeper) {
    yard.bees(keeper);
    if keeper.years > 0 && yard.roll(40) < 0.35 {
        let x = -yard.side * (yard.half.x + 3.4);
        yard.put(Prop::Haycock, x, -yard.half.y - 0.9, yard.roll(41) * 6.3);
    }
}

static VALLEY: Ways = Ways {
    house: cottage::house,
    smoke: Shape::chimney,
    lamp: front_window,
    yard: &Style {
        fence: Prop::Fence,
        broken: Prop::BrokenFence,
        hedge: Some(Prop::Hedge),
        fuel: Prop::Woodstack,
        stray: Prop::Weeds,
        strays: 40,
        gardens: 0.95,
        extras,
    },
    workshop: works::workshop,
    workshop_smoke: WORKSHOP_CHIMNEY,
    hall: works::barn,
    store: works::crib,
    bin: Bin {
        half: GRAIN,
        base: STORE_BASE,
        height: STORE_HEIGHT,
    },
    well: works::well,
    paved: true,
};

static DESERT: Ways = Ways {
    house: desert::house,
    smoke: desert::smoke,
    lamp: desert::lamp,
    yard: &desert::YARD,
    workshop: desert::workshop,
    workshop_smoke: desert::WORKSHOP_SMOKE,
    hall: desert::hall,
    store: desert::granary,
    bin: desert::BIN,
    well: desert::well,
    paved: false,
};

static WOODS: Ways = Ways {
    house: woods::house,
    smoke: woods::smoke,
    lamp: front_window,
    yard: &woods::YARD,
    workshop: woods::workshop,
    workshop_smoke: woods::WORKSHOP_SMOKE,
    hall: woods::barn,
    store: woods::loft,
    bin: woods::BIN,
    well: woods::well,
    paved: false,
};

static SNOW: Ways = Ways {
    house: snow::house,
    smoke: snow::smoke,
    lamp: snow::lamp,
    yard: &snow::YARD,
    workshop: snow::workshop,
    workshop_smoke: snow::WORKSHOP_SMOKE,
    hall: snow::boathouse,
    store: snow::loft,
    bin: snow::BIN,
    well: snow::well,
    paved: false,
};

pub fn ways(land: Homeland) -> &'static Ways {
    match land {
        Homeland::Valley => &VALLEY,
        Homeland::Desert => &DESERT,
        Homeland::Woods => &WOODS,
        Homeland::Snow => &SNOW,
    }
}
