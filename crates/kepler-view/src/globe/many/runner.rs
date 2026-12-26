//! The thread the world of many lives on. The picture never waits for it: it
//! leaves its latest [`Snapshot`] in a slot and takes what it is asked.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use kepler_sim::Command;
use kepler_sim::clock::{Tick, YEAR};

use super::living::{Guest, Living, Pace, Snapshot, roomy};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Pace(Pace),
    Watch(Option<u32>),
    /// Somebody comes to a village; the answer is [`Many::guest`].
    Open(u32),
    /// A power used there, at a minute of its clock.
    Give(u32, Tick, Command),
    /// The month is over there. The answer is the next one.
    Turn(u32),
    /// Whoever walked there leaves, at that minute.
    Leave(u32, Tick),
}

/// How often a running world shows itself.
const SHOWN_EVERY: Duration = Duration::from_millis(150);

type Slot = Arc<Mutex<Option<Snapshot>>>;
type Visit = Arc<Mutex<Option<Guest>>>;

/// The world being watched; dropping it ends its thread.
#[derive(Resource)]
pub struct Many {
    asks: Sender<Ask>,
    slot: Slot,
    visit: Visit,
    pub snapshot: Arc<Snapshot>,
    /// Counts the snapshots taken, to tell when one is new.
    pub taken: u64,
}

impl Many {
    /// A new world, `years` after its first four villages.
    pub fn start(seed: u64, years: u32) -> Self {
        let (asks, asked) = channel();
        let slot = Slot::default();
        let left = slot.clone();
        let visit = Visit::default();
        let guest = visit.clone();
        let spawned = thread::Builder::new()
            .name("world of many".into())
            .spawn(move || run(seed, years, &asked, &left, &guest));
        if let Err(why) = spawned {
            error!("the world of many has no thread: {why}");
        }
        Self {
            asks,
            slot,
            visit,
            snapshot: Arc::default(),
            taken: 0,
        }
    }

    /// One that stands still as given, for tests.
    pub fn still(snapshot: Snapshot) -> Self {
        Self {
            asks: channel().0,
            slot: Slot::default(),
            visit: Visit::default(),
            snapshot: Arc::new(snapshot),
            taken: 1,
        }
    }

    pub fn ask(&self, ask: Ask) {
        // A thread that is gone has nothing left to be asked.
        let _ = self.asks.send(ask);
    }

    /// Take the latest snapshot if there is one, without ever waiting.
    pub fn take(&mut self) -> bool {
        let mut slot = match self.slot.try_lock() {
            Ok(slot) => slot,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return false,
        };
        let Some(snapshot) = slot.take() else {
            return false;
        };
        drop(slot);
        self.snapshot = Arc::new(snapshot);
        self.taken += 1;
        true
    }

    /// The village that was opened, or its next month, once it is here.
    pub fn guest(&self) -> Option<Guest> {
        self.visit.try_lock().ok()?.take()
    }

    /// Stand until the years asked for have passed: for an unattended run,
    /// whose first frame is to show them.
    pub fn wait(&mut self) {
        while !(self.take() && self.snapshot.ready) {
            if self.asks.send(Ask::Pace(Pace::Paused)).is_err() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    /// Put a snapshot where the thread would, for tests.
    #[cfg(test)]
    pub fn leave(&self, snapshot: Snapshot) {
        show(&self.slot, snapshot);
    }
}

fn show(slot: &Slot, snapshot: Snapshot) {
    let old = slot
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .replace(snapshot);
    // Freed here, not while the picture could be waiting for the slot.
    drop(old);
}

fn heed(living: &mut Living, ask: Ask, visit: &Visit) {
    let bring = |guest: Option<Guest>| {
        if guest.is_some() {
            *visit.lock().unwrap_or_else(PoisonError::into_inner) = guest;
        }
    };
    match ask {
        Ask::Open(village) => bring(living.open(village)),
        Ask::Give(village, minute, command) => living.give(village, minute, command),
        Ask::Turn(village) => bring(living.turn(village)),
        Ask::Leave(village, minute) => living.leave(village, minute),
        Ask::Pace(pace) => living.set_pace(pace),
        Ask::Watch(village) => living.watched = village,
    }
}

fn run(seed: u64, years: u32, asked: &Receiver<Ask>, slot: &Slot, visit: &Visit) {
    // One is left to the picture.
    let threads = thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).max(1));
    let (seed, continent) = roomy(seed);
    let mut living = Living::new(seed, continent, threads);
    let mut shown = Instant::now();
    show(slot, living.snapshot(years == 0));
    for year in 1..=years {
        living.months(12);
        if year % 25 == 0 && year < years {
            show(slot, living.snapshot(false));
        }
        // What is asked meanwhile is kept; nobody left to tell ends it.
        loop {
            match asked.try_recv() {
                Ok(ask) => heed(&mut living, ask, visit),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
    }
    if years > 0 {
        info!(
            "the world of many: {} years lived, {} villages",
            living.tick() / YEAR,
            living.continent.living().count()
        );
        show(slot, living.snapshot(true));
    }
    let mut then = Instant::now();
    let mut unshown = false;
    loop {
        let wait = match living.pace {
            Pace::Paused => Duration::from_secs(3600),
            Pace::Until => Duration::ZERO,
            _ => Duration::from_millis(15),
        };
        let mut ask = match asked.recv_timeout(wait) {
            Ok(ask) => Some(ask),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let asked_something = ask.is_some();
        let rested = living.pace == Pace::Paused;
        while let Some(this) = ask {
            heed(&mut living, this, visit);
            ask = asked.try_recv().ok();
        }
        let now = Instant::now();
        // The time rested is not owed.
        let seconds = if rested {
            0.0
        } else {
            (now - then).as_secs_f64().min(0.5)
        };
        then = now;
        unshown |= living.pass(seconds);
        let stopped = living.pace == Pace::Paused;
        if asked_something || (unshown && (stopped || shown.elapsed() >= SHOWN_EVERY)) {
            show(slot, living.snapshot(true));
            shown = Instant::now();
            unshown = false;
        }
    }
}
