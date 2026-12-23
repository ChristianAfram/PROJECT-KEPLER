//! CONTRACT (stub): events as sentences.

use crate::events::Event;
use crate::ids::EventId;
use crate::world::World;

/// One plain English sentence, no trailing full stop, no id or date.
pub fn describe(_world: &World, event: &Event) -> String {
    format!("{:?}", event.kind)
}

/// `describe` with id and date in front: `e123 Y4 M09 D30  The harvest ...`.
pub fn line(world: &World, id: EventId) -> String {
    let event = world.events.get(id).expect("event exists");
    format!(
        "{id} {}  {}",
        crate::clock::Date::at(event.tick),
        describe(world, event)
    )
}
