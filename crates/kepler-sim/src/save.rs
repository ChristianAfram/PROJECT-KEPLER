//! CONTRACT (stub): versioned saves and timeline branches.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::clock::Tick;
use crate::sim::Sim;
use crate::world::World;

/// Bump whenever the layout of `World` changes. Old files are refused, never
/// misread.
pub const VERSION: u32 = 1;
pub const TRUNK: &str = "main";

#[derive(Debug)]
pub enum SaveError {
    Io(std::io::Error),
    NotASave,
    Version {
        found: u32,
    },
    Corrupt,
    NoSuchBranch(String),
    BranchExists(String),
    /// A branch point must not lie in the branch's future or before its birth.
    BadBranchPoint {
        asked: Tick,
        head: Tick,
    },
}

/// One timeline. Its history is self-contained, parent included.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Branch {
    pub parent: Option<String>,
    pub branched_at: Tick,
    pub world: World,
}

/// Everything in one save file: every branch of one world.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Archive {
    pub branches: BTreeMap<String, Branch>,
}

/// How two branches differ, month by month from the point where they split.
#[derive(Clone, Debug, PartialEq)]
pub struct Diff {
    pub split_at: Tick,
    pub rows: Vec<DiffRow>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiffRow {
    pub tick: Tick,
    pub a: crate::world::MonthRow,
    pub b: crate::world::MonthRow,
}

impl Archive {
    pub fn new(_sim: Sim) -> Self {
        todo!()
    }
    pub fn sim(&self, _branch: &str) -> Result<Sim, SaveError> {
        todo!()
    }
    /// Store a branch's new head.
    pub fn put(&mut self, _branch: &str, _sim: Sim) -> Result<(), SaveError> {
        todo!()
    }
    /// Start `name` from `parent` as it was at `at` (its head if `None`).
    /// Earlier points are reached by replaying seed and commands, which
    /// determinism makes exact. The parent is never modified.
    pub fn branch(
        &mut self,
        _parent: &str,
        _name: &str,
        _at: Option<Tick>,
    ) -> Result<(), SaveError> {
        todo!()
    }
    pub fn diff(&self, _a: &str, _b: &str) -> Result<Diff, SaveError> {
        todo!()
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        todo!()
    }
    pub fn from_bytes(_bytes: &[u8]) -> Result<Self, SaveError> {
        todo!()
    }
    /// Write atomically: a crash leaves the old file or the new one.
    pub fn write(&self, _path: &Path) -> Result<(), SaveError> {
        todo!()
    }
    pub fn read(_path: &Path) -> Result<Self, SaveError> {
        todo!()
    }
}
