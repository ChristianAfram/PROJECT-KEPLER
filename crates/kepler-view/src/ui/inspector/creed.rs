//! What the pages say of faith: the page of a shrine, what a person holds of the
//! gods, how the village holds with them, and whether what is credited to them
//! is so. Data only, like the rest of the pages.

use kepler_sim::gods::{Feeling, God, Shrine};
use kepler_sim::works::{SOUND, Stage, WHOLE};
use kepler_sim::{EventId, EventKind, World};

use super::super::{date_text, faith};
use super::pages::{Block, Page, Tone, event_link};

/// What happened to shrine `at`, newest first.
fn story(world: &World, at: u32) -> impl Iterator<Item = EventId> {
    let about = move |kind: &EventKind| match *kind {
        EventKind::ShrineBegun { shrine, .. }
        | EventKind::ShrineFinished { shrine, .. }
        | EventKind::ShrineWorn { shrine, .. }
        | EventKind::ShrineRuined { shrine, .. } => shrine == at,
        EventKind::FeastHeld { shrine, .. } => shrine == Some(at),
        _ => false,
    };
    let newest = (0..world.events.len() as u32).rev().map(EventId);
    newest.filter(move |id| world.events.get(*id).is_some_and(|e| about(&e.kind)))
}

/// What a shrine is for, in words a new player needs once.
fn purpose(shrine: &Shrine) -> &'static str {
    match (shrine.god, shrine.built_of) {
        (God::You, Feeling::Trust) => {
            "Built by people who trust you. They come to pray here and leave food for you."
        }
        (God::You, Feeling::Fear) => {
            "Built by people who fear you. They keep fires here so that you will spare them."
        }
        (God::Rival, Feeling::Trust) => {
            "Built by people who trust the rival god. They come to pray and leave food here."
        }
        (God::Rival, Feeling::Fear) => {
            "Built by people who fear the rival god. They keep fires here so that it will spare them."
        }
    }
}

const SHOWN_EVENTS: usize = 12;

pub fn shrine_page(world: &World, at: u32) -> Option<Page> {
    let shrine = world.gods.as_ref()?.shrines.get(at as usize)?;
    let of = faith::name(shrine.god);
    let title = format!("Shrine of {} to {of}", shrine.built_of.name());
    let state = match shrine.stage {
        Stage::Building => "Being built",
        Stage::Standing if shrine.condition < SOUND => "Worn: hardly anybody comes",
        Stage::Standing => "Standing",
        Stage::Ruined => "In ruins",
    };
    let mut blocks = vec![Block::Text(purpose(shrine).into(), Tone::Ink)];
    match shrine.stage {
        Stage::Building => blocks.push(Block::Bar {
            name: "Built",
            permille: shrine.progress(),
            tone: Tone::Good,
        }),
        Stage::Standing => {
            blocks.push(Block::Bar {
                name: "Sound",
                permille: shrine.condition.clamp(0, WHOLE),
                tone: if shrine.condition < SOUND {
                    Tone::Bad
                } else {
                    Tone::Good
                },
            });
            blocks.push(Block::Fact {
                name: "Last visit",
                value: date_text(shrine.last_visit),
                tone: Tone::Ink,
            });
        }
        Stage::Ruined => blocks.push(Block::Note(
            "Nobody came, and it fell. It may rise again on its stones.".into(),
        )),
    }
    if let Some(begun) = world.events.get(shrine.begun_by) {
        blocks.push(Block::Heading("Why it was begun".into()));
        blocks.push(event_link(world, begun));
        let causes = begun.causes.iter();
        blocks.extend(causes.filter_map(|id| Some(event_link(world, world.events.get(*id)?))));
    }
    blocks.push(Block::Heading("History".into()));
    let events = story(world, at).take(SHOWN_EVENTS);
    blocks.extend(events.filter_map(|id| Some(event_link(world, world.events.get(id)?))));
    Some(Page {
        title,
        subtitle: state.into(),
        follow: false,
        blocks,
    })
}

#[cfg(test)]
mod tests {
    use kepler_sim::{Homeland, Sim, Tradition, WithGods};

    use super::*;

    #[test]
    fn a_shrine_has_a_page_that_says_whose_it_is_and_how_it_stands() {
        let sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        let mut world = sim.world().clone();
        assert!(shrine_page(&world, 0).is_none());
        let gods = world.gods.as_mut().expect("gods");
        gods.shrines.push(Shrine {
            god: God::Rival,
            built_of: Feeling::Fear,
            stage: Stage::Building,
            begun: 0,
            since: 0,
            condition: 0,
            done: 1,
            wanted: 4,
            last_visit: 0,
            begun_by: EventId(0),
            event: EventId(0),
        });
        let page = shrine_page(&world, 0).expect("a page");
        assert_eq!(page.title, "Shrine of fear to the rival god");
        assert_eq!(page.subtitle, "Being built");
        let built = |b: &Block| matches!(b, Block::Bar { permille: 250, .. });
        assert!(page.blocks.iter().any(built));
    }
}
