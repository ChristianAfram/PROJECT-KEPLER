//! What costs the most of a land, made before the land is shown.
//!
//! The worn ground, the hills, the woods and the animals take seconds to make and
//! depend on nothing that is on screen. A village seen from the air has them made
//! beside the frames ([`Made::of`]); its steps of [`crate::moving::Arrive`] then only
//! put them down. Where nobody made them, those steps make them themselves.

use bevy::prelude::*;
use kepler_sim::World as Sim;
use kepler_sim::valley::Valley;

use crate::animals::Herds;
use crate::terrain::{Grove, hills, likeness, sea};
use crate::worn::Drawn;

#[derive(Resource, Default)]
pub struct Made {
    pub(crate) worn: Option<Drawn>,
    pub(crate) hills: Option<Vec<Mesh>>,
    pub(crate) sea: Option<Mesh>,
    pub(crate) grove: Option<Grove>,
    pub(crate) herds: Option<Herds>,
    /// See [`likeness`].
    pub(crate) likeness: Vec<u8>,
}

impl Made {
    /// `waters` as [`crate::globe::dale::Dale::scene`] gives them.
    pub fn of(valley: &Valley, waters: &[usize], world: &Sim) -> Self {
        std::thread::scope(|threads| {
            let grove = threads.spawn(|| Grove::of(valley, world));
            let herds = threads.spawn(|| Herds::of(valley, world));
            let hills = threads.spawn(|| hills(valley));
            let worn = Drawn::of(valley, world);
            let likeness = likeness(valley, world, &worn.worn);
            Self {
                worn: Some(worn),
                hills: Some(hills.join().expect("the hills are drawn")),
                sea: sea(valley, waters),
                grove: Some(grove.join().expect("the woods grow")),
                herds: Some(herds.join().expect("the animals are laid out")),
                likeness,
            }
        })
    }
}
