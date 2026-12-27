//! The log of a world as versions of saves before 9 wrote it. What was told while
//! nobody looked had another number then: the kinds of version 9 stand before it.

use std::fmt;

use serde::de::{DeserializeSeed, Deserializer, EnumAccess, IntoDeserializer, Visitor};
use serde::{Deserialize, forward_to_deserialize_any};

use super::{Event, EventKind, EventLog};
use crate::clock::Tick;
use crate::ids::{EventId, HouseholdId, PersonId};

/// The number of [`EventKind::Counted`].
const WAS: u32 = 74;
const IS: u32 = 84;

pub(crate) fn read<'de, D: Deserializer<'de>>(from: D) -> Result<EventLog, D::Error> {
    #[derive(Deserialize)]
    struct OldEvent {
        id: EventId,
        tick: Tick,
        #[serde(deserialize_with = "kind")]
        kind: EventKind,
        causes: Vec<EventId>,
        people: Vec<PersonId>,
        household: Option<HouseholdId>,
        approximate: bool,
    }
    let (events, chain) = <(Vec<OldEvent>, [u8; 32])>::deserialize(from)?;
    let now = |old: OldEvent| Event {
        id: old.id,
        tick: old.tick,
        kind: old.kind,
        causes: old.causes,
        people: old.people,
        household: old.household,
        approximate: old.approximate,
    };
    Ok(EventLog {
        events: events.into_iter().map(now).collect(),
        chain,
        by_person: Vec::new(),
    })
}

fn kind<'de, D: Deserializer<'de>>(from: D) -> Result<EventKind, D::Error> {
    EventKind::deserialize(Old(from))
}

/// Stands between a kind and its number at every step of reading it.
struct Old<T>(T);

impl<'de, D: Deserializer<'de>> Deserializer<'de> for Old<D> {
    type Error = D::Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, D::Error> {
        self.0.deserialize_any(visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, D::Error> {
        self.0.deserialize_enum(name, variants, Old(visitor))
    }

    forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes
        byte_buf option unit unit_struct newtype_struct seq tuple tuple_struct map
        struct identifier ignored_any
    }
}

impl<'de, V: Visitor<'de>> Visitor<'de> for Old<V> {
    type Value = V::Value;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.expecting(f)
    }

    fn visit_enum<A: EnumAccess<'de>>(self, access: A) -> Result<V::Value, A::Error> {
        self.0.visit_enum(Old(access))
    }
}

impl<'de, A: EnumAccess<'de>> EnumAccess<'de> for Old<A> {
    type Error = A::Error;
    type Variant = A::Variant;

    fn variant_seed<S: DeserializeSeed<'de>>(
        self,
        seed: S,
    ) -> Result<(S::Value, A::Variant), A::Error> {
        self.0.variant_seed(Old(seed))
    }
}

impl<'de, S: DeserializeSeed<'de>> DeserializeSeed<'de> for Old<S> {
    type Value = S::Value;

    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<S::Value, D::Error> {
        let number = match u32::deserialize(from)? {
            WAS => IS,
            number => number,
        };
        self.0.deserialize(number.into_deserializer())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coarse::log::Told;

    #[test]
    fn what_was_told_keeps_its_kind_though_its_number_changed() {
        let told = EventKind::Counted(Told::Land);
        let mut bytes = postcard::to_stdvec(&told).expect("it serialises");
        assert_eq!(u32::from(bytes[0]), IS, "saves of version 9 depend on it");
        let first = EventKind::FoodShared { grams: 0 };
        let first = postcard::to_stdvec(&first).expect("it serialises");
        assert_eq!(u32::from(first[0]), WAS, "the first kind of version 9");
        bytes[0] = first[0];
        let mut from = postcard::Deserializer::from_bytes(&bytes);
        assert_eq!(kind(&mut from), Ok(told));
    }
}
