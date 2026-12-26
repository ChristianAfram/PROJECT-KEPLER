//! The tracks out of the village, and who comes and goes on them.
//!
//! [`track`] finds where the three tracks run, `scenery` gives them signposts
//! and carries them on beyond the worn map (near the village they are worn into
//! the ground like the lanes, see [`crate::worn`]), and [`travellers`] puts the
//! sim's journeys on them. All of it only reads the sim.

use bevy::prelude::*;

use crate::bridge::Phase;
use crate::crowd::{Guests, Rows};
use crate::figures::Figures;
use crate::moving::{ArriveSet, Leave, forget, on_arrival};
use crate::screen::playing;

mod scenery;
pub mod track;
pub mod travellers;

pub struct RoadPlugin;

impl Plugin for RoadPlugin {
    fn build(&self, app: &mut App) {
        on_arrival(app, scenery::spawn.in_set(ArriveSet::Build));
        app.init_resource::<travellers::Abroad>()
            .init_resource::<Rows>()
            .add_systems(Startup, travellers::pack)
            .add_systems(Leave, forget::<travellers::Abroad>)
            .add_systems(
                Update,
                (
                    (
                        travellers::walk.run_if(resource_exists::<Figures>),
                        travellers::click
                            .run_if(playing)
                            .run_if(crate::ui::life::as_god),
                    )
                        .chain()
                        .in_set(Guests),
                    scenery::follow_season,
                )
                    .in_set(Phase::Show),
            );
    }
}
