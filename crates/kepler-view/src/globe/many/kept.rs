//! A world of many on disk: one file `NAME.many`, with the same card and the same
//! backup beside it as a valley has, see [`crate::bridge::worlds`].
//!
//! The thread that lives the world writes it too, between two months, so the picture
//! never waits: every few minutes, when asked to, and at the end, after whoever
//! watched has left. Only the end of the program waits for it, see [`wait_for_all`].

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use kepler_sim::clock::Tick;
use kepler_sim::continent::Continent;
use kepler_sim::settlements::Settlement;

use crate::bridge::worlds::{ENDING_OF_MANY, backup_of, keep_card_of_many, with_ending};

/// What became of a file, for the menus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    Saved(PathBuf),
    NotSaved(String),
    /// Nothing came of the world.
    NotOpened(PathBuf, String),
}

/// How it stands with the file, for the picture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Keeping {
    /// Nobody keeps this world.
    #[default]
    Not,
    /// The date up to which it is on disk, if it is.
    Until(Option<Tick>),
    Failed,
}

/// The date, the number of orders, and how far villages are ahead that are walked in.
type State = (Tick, usize, Tick);

fn state(continent: &Continent) -> State {
    let ahead = continent.villages().iter().map(Settlement::ahead).sum();
    (continent.tick(), continent.orders().len(), ahead)
}

pub struct Keeper {
    pub path: PathBuf,
    pub name: String,
    pub every: Duration,
    tell: Sender<Told>,
    tried: Instant,
    /// What it has on disk.
    kept: Option<State>,
    failed: bool,
}

impl Keeper {
    pub fn new(path: PathBuf, name: String, every: Duration, tell: Sender<Told>) -> Self {
        Self {
            path,
            name,
            every,
            tell,
            tried: Instant::now(),
            kept: None,
            failed: false,
        }
    }

    pub fn keeping(&self) -> Keeping {
        if self.failed {
            Keeping::Failed
        } else {
            Keeping::Until(self.kept.map(|k| k.0))
        }
    }

    pub fn is_due(&self) -> bool {
        self.tried.elapsed() >= self.every
    }

    /// Unless it is on disk as it is.
    pub fn save(&mut self, continent: &Continent, threads: usize) {
        self.tried = Instant::now();
        let now = state(continent);
        if self.kept == Some(now) {
            let _ = self.tell.send(Told::Saved(self.path.clone()));
            return;
        }
        let written = write(continent, &self.path, &self.name, threads);
        self.failed = written.is_err();
        // Nobody is left to hear of it when the program ends.
        let _ = self.tell.send(match written {
            Ok(()) => {
                self.kept = Some(now);
                Told::Saved(self.path.clone())
            }
            Err(why) => {
                bevy::log::warn!("the world of many was not saved: {why}");
                Told::NotSaved(why)
            }
        });
    }

    /// The world in the file, which then is as it is on disk.
    pub fn open(&mut self, threads: usize) -> Option<Continent> {
        // It may still be written by whoever watched it last.
        join(Some(&self.path));
        match Continent::read(&self.path, threads) {
            Ok(continent) => {
                self.kept = Some(state(&continent));
                Some(continent)
            }
            Err(why) => {
                bevy::log::warn!("no world of many was opened: {why}");
                let told = Told::NotOpened(self.path.clone(), why.to_string());
                let _ = self.tell.send(told);
                None
            }
        }
    }
}

pub fn is_many(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == ENDING_OF_MANY)
}

fn write(continent: &Continent, path: &Path, name: &str, threads: usize) -> Result<(), String> {
    let words = |why: std::io::Error| why.to_string();
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(words)?;
    }
    // At every moment a whole world lies at `path`: it stays there until the new one
    // takes its place. It was read back when it was written.
    if path.exists() {
        let half = with_ending(path, ".bak.tmp");
        let _ = fs::remove_file(&half);
        // A second name takes no room; not every file system knows them.
        fs::hard_link(path, &half)
            .or_else(|_| fs::copy(path, &half).map(|_| ()))
            .and_then(|()| fs::rename(&half, backup_of(path)))
            .map_err(words)?;
    }
    continent.write(path, threads).map_err(|e| e.to_string())?;
    keep_card_of_many(path, name, &continent.card()).map_err(words)
}

type Threads = Vec<(Option<PathBuf>, JoinHandle<()>)>;

/// The threads on which worlds of many live, with the files they keep.
static THREADS: Mutex<Threads> = Mutex::new(Vec::new());

pub fn enlist(path: Option<PathBuf>, thread: JoinHandle<()>) {
    let mut threads = THREADS.lock().unwrap_or_else(PoisonError::into_inner);
    threads.retain(|(_, thread)| !thread.is_finished());
    threads.push((path, thread));
}

/// Wait for those of one file, or for all, except the one that waits.
pub(crate) fn join(path: Option<&Path>) {
    let mut threads = THREADS.lock().unwrap_or_else(PoisonError::into_inner);
    let me = std::thread::current().id();
    let ours = |of: &(Option<PathBuf>, JoinHandle<()>)| {
        of.1.thread().id() != me && (path.is_none() || of.0.as_deref() == path)
    };
    let (ending, others) = threads.drain(..).partition(ours);
    *threads = others;
    drop(threads);
    let ending: Threads = ending;
    for (_, thread) in ending {
        // One that panicked has written nothing more.
        let _ = thread.join();
    }
}

/// Stand until every world of many that was left is on disk. To be called at the end
/// of the program, when none is watched any more.
pub fn wait_for_all() {
    join(None);
}
