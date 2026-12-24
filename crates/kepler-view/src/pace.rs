//! Never far ahead of the graphics card. On Windows the wait for the next frame
//! ends after a second whether or not the card is done, so one that takes longer
//! is handed frame after frame until the memory is full.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bevy::prelude::*;
use bevy::render::render_resource::PollType;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::{Render, RenderApp, RenderSystems};

/// Frames the card may be behind. Two or three are usual, and never waited for.
const BEHIND: usize = 6;

/// Frames handed to the card that it has not finished.
#[derive(Resource, Clone, Default)]
struct Underway(Arc<AtomicUsize>);

fn wait_for_the_card(queue: Res<RenderQueue>, device: Res<RenderDevice>, underway: Res<Underway>) {
    let count = underway.0.clone();
    count.fetch_add(1, Ordering::Relaxed);
    queue.on_submitted_work_done(move || {
        count.fetch_sub(1, Ordering::Relaxed);
    });
    if underway.0.load(Ordering::Relaxed) > BEHIND
        && let Err(why) = device.poll(PollType::wait_indefinitely())
    {
        warn_once!("the graphics card could not be waited for: {why}");
    }
}

pub struct PacePlugin;

impl Plugin for PacePlugin {
    fn build(&self, app: &mut App) {
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.init_resource::<Underway>().add_systems(
                Render,
                wait_for_the_card
                    .after(RenderSystems::Render)
                    .before(RenderSystems::Cleanup),
            );
        }
    }
}
