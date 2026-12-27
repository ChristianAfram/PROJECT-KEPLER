//! A history as it is written to a file: a third to a half of what it takes entry by
//! entry. Days are counted from the entry before, causes back from the entry itself.

use super::{Entry, Log, MAX_CAUSES, NONE, Told};
use crate::ids::EventId;
use crate::parts::add;
use crate::save::SaveError;

/// The low bits of an entry's first number say how many causes it has.
const CAUSE_BITS: u32 = 2;

impl Log {
    pub(crate) fn pack(&self, out: &mut Vec<u8>) {
        add(out, &(self.0.len() as u32));
        let mut day = 0;
        for (n, entry) in self.0.iter().enumerate() {
            let later = i64::from(entry.day) - i64::from(day);
            day = entry.day;
            let causes = entry.causes().count() as i64;
            add(out, &((later << CAUSE_BITS) | causes));
            for cause in entry.causes() {
                add(out, &(n as u32 - cause.0));
            }
            add(out, &entry.told);
        }
    }

    pub(crate) fn unpack(bytes: &[u8]) -> Result<Self, SaveError> {
        let (log, rest) = unpack(bytes).ok_or(SaveError::Corrupt)?;
        if rest.is_empty() {
            Ok(log)
        } else {
            Err(SaveError::Corrupt)
        }
    }
}

fn unpack(bytes: &[u8]) -> Option<(Log, &[u8])> {
    let (count, mut bytes) = postcard::take_from_bytes::<u32>(bytes).ok()?;
    // No entry takes less than two bytes, so no more room is asked for than there can be.
    let room = (count as usize).min(bytes.len() / 2);
    let mut entries = Vec::with_capacity(room);
    let mut day = 0i32;
    for n in 0..count {
        let (first, rest) = postcard::take_from_bytes::<i64>(bytes).ok()?;
        bytes = rest;
        day = i32::try_from(i64::from(day).checked_add(first >> CAUSE_BITS)?).ok()?;
        let mut causes = [NONE; MAX_CAUSES];
        for cause in causes
            .iter_mut()
            .take((first & ((1 << CAUSE_BITS) - 1)) as usize)
        {
            let (back, rest) = postcard::take_from_bytes::<u32>(bytes).ok()?;
            bytes = rest;
            // A cause is always older.
            *cause = EventId(n.checked_sub(back).filter(|_| back > 0)?);
        }
        let (told, rest) = postcard::take_from_bytes::<Told>(bytes).ok()?;
        bytes = rest;
        entries.push(Entry { day, causes, told });
    }
    Some((Log(entries), bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::DAY;

    #[test]
    fn every_kind_of_entry_comes_back() {
        let mut log = Log::default();
        for (n, told) in Told::one_of_each().into_iter().enumerate() {
            let last = log.entries().len() as u32;
            let because: Vec<EventId> = (0..last.min(n as u32 % 4))
                .map(|k| EventId(last - 1 - k * k % last))
                .collect();
            let because = if because.is_empty() && last > 0 {
                vec![EventId(0)]
            } else {
                because
            };
            log.push(n as i64 * n as i64 / 3 * DAY, told, &because);
        }
        let mut out = Vec::new();
        log.pack(&mut out);
        assert_eq!(Log::unpack(&out).unwrap(), log);
        assert!(Log::unpack(&out[..out.len() - 1]).is_err());
        out.push(0);
        assert!(Log::unpack(&out).is_err());
    }
}
