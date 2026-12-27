//! What a file of a world of many is made of: rows of parts, each with a number and its
//! length before it.
//!
//! Whoever adds a part later gives it a number of its own and raises the version of the
//! file ([`crate::continent::keep`]). An older file lacks that part, which its reader
//! asks for with [`Parts::find`] and makes up for; nothing else has to change. A part
//! that is there and nobody asks for, or that is longer than what is read out of it, is
//! damage and never passed over.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::save::SaveError;

const LENGTH: usize = 8;

/// Write one part, whatever `write` adds to the end.
pub(crate) fn fill(out: &mut Vec<u8>, number: u8, write: impl FnOnce(&mut Vec<u8>)) {
    out.push(number);
    let from = out.len() + LENGTH;
    out.resize(from, 0);
    write(out);
    let length = (out.len() - from) as u64;
    out[from - LENGTH..from].copy_from_slice(&length.to_le_bytes());
}

pub(crate) fn put(out: &mut Vec<u8>, number: u8, what: &impl Serialize) {
    fill(out, number, |out| add(out, what));
}

pub(crate) fn add(out: &mut Vec<u8>, what: &impl Serialize) {
    *out = postcard::to_extend(what, std::mem::take(out)).expect("state serialises");
}

/// All of these bytes are one such thing.
pub(crate) fn read<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, SaveError> {
    match postcard::take_from_bytes(bytes) {
        Ok((what, [])) => Ok(what),
        _ => Err(SaveError::Corrupt),
    }
}

/// Parts that nobody has asked for yet.
pub(crate) struct Parts<'a>(BTreeMap<u8, &'a [u8]>);

impl<'a> Parts<'a> {
    pub fn of(mut bytes: &'a [u8]) -> Result<Self, SaveError> {
        let mut parts = BTreeMap::new();
        while let Some((number, rest)) = bytes.split_first() {
            let (part, rest) = cut(rest)?;
            if parts.insert(*number, part).is_some() {
                return Err(SaveError::Corrupt);
            }
            bytes = rest;
        }
        Ok(Self(parts))
    }

    pub fn bytes(&mut self, number: u8) -> Option<&'a [u8]> {
        self.0.remove(&number)
    }

    /// `None` if it is not there.
    pub fn find<T: DeserializeOwned>(&mut self, number: u8) -> Result<Option<T>, SaveError> {
        self.bytes(number).map(read).transpose()
    }

    pub fn take<T: DeserializeOwned>(&mut self, number: u8) -> Result<T, SaveError> {
        self.find(number)?.ok_or(SaveError::Corrupt)
    }

    /// Nothing may be left that nobody asked for.
    pub fn end(self) -> Result<(), SaveError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(SaveError::Corrupt)
        }
    }
}

/// A length, and so many bytes after it.
fn cut(bytes: &[u8]) -> Result<(&[u8], &[u8]), SaveError> {
    let (length, rest) = bytes.split_first_chunk().ok_or(SaveError::Corrupt)?;
    let length = usize::try_from(u64::from_le_bytes(*length));
    let cut = length.ok().and_then(|n| rest.split_at_checked(n));
    cut.ok_or(SaveError::Corrupt)
}

/// Many things of one kind one after the other, each with its length before it.
pub(crate) fn add_row(out: &mut Vec<u8>, row: &[Vec<u8>]) {
    out.reserve(row.iter().map(|one| LENGTH + one.len()).sum());
    for one in row {
        out.extend_from_slice(&(one.len() as u64).to_le_bytes());
        out.extend_from_slice(one);
    }
}

pub(crate) fn row(mut bytes: &[u8]) -> Result<Vec<&[u8]>, SaveError> {
    let mut row = Vec::new();
    while !bytes.is_empty() {
        let (one, rest) = cut(bytes)?;
        row.push(one);
        bytes = rest;
    }
    Ok(row)
}

/// `work` on each of these on so many threads. What comes out has their order.
pub(crate) fn on_threads<T: Sync, R: Send>(
    of: &[T],
    threads: usize,
    work: impl Fn(usize, &T) -> R + Sync,
) -> Vec<R> {
    let waiting = Mutex::new(of.iter().enumerate());
    let next = || {
        let mut waiting = waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.next()
    };
    let done = Mutex::new(Vec::with_capacity(of.len()));
    std::thread::scope(|scope| {
        for _ in 0..threads.max(1) {
            scope.spawn(|| {
                while let Some((n, one)) = next() {
                    let made = work(n, one);
                    let mut done = done.lock().unwrap_or_else(PoisonError::into_inner);
                    done.push((n, made));
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap_or_else(PoisonError::into_inner);
    done.sort_unstable_by_key(|(n, _)| *n);
    done.into_iter().map(|(_, made)| made).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_come_back_and_nothing_is_passed_over() {
        let mut out = Vec::new();
        put(&mut out, 3, &(7u32, "seven".to_string()));
        put(&mut out, 1, &vec![1u8, 2]);
        let mut parts = Parts::of(&out).unwrap();
        assert_eq!(parts.take::<Vec<u8>>(1).unwrap(), [1, 2]);
        assert_eq!(parts.find::<u8>(2).unwrap(), None);
        assert!(parts.take::<u8>(2).is_err(), "it is missing");
        assert_eq!(
            parts.take::<(u32, String)>(3).unwrap(),
            (7, "seven".to_string())
        );
        parts.end().unwrap();

        assert!(Parts::of(&out).unwrap().end().is_err(), "nobody asked");
        assert!(Parts::of(&out).unwrap().take::<u32>(3).is_err(), "longer");
        assert!(Parts::of(&out[..out.len() - 1]).is_err());
        let twice = [out.clone(), out].concat();
        assert!(Parts::of(&twice).is_err());
    }

    #[test]
    fn a_row_keeps_its_order_on_any_number_of_threads() {
        let numbers: Vec<u32> = (0..100).collect();
        for threads in [0, 1, 4] {
            let made = on_threads(&numbers, threads, |n, x| vec![n as u8, *x as u8]);
            let mut out = Vec::new();
            add_row(&mut out, &made);
            assert_eq!(row(&out).unwrap(), made);
            assert!(row(&out[1..]).is_err());
        }
    }
}
