//! Worlds on disk: founding, opening, keeping, copying, and going back to an
//! earlier day.
//!
//! A system can ask for any of these through [`Worlds`], but never hands in a
//! world: what is put on screen was founded here from a seed, read from a file
//! that proved sound, or replayed from the history of the one on screen.
//!
//! Every world is one file `NAME.kepler`, the same as the command line's. Beside
//! it lie `NAME.card`, what the menu shows without reading the world, and
//! `NAME.kepler.bak`, the save before the last. A world of many villages is a file
//! `NAME.many` with the same beside it; it is lived and written by a thread of its own,
//! see [`crate::globe::many::kept`].

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bevy::app::AppExit;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use bevy::window::WindowCloseRequested;
use kepler_sim::clock::{HOUR, MONTH, Tick, YEAR};
use kepler_sim::save::{Archives, SaveError, Saved, TRUNK};
use kepler_sim::{Bonds, Homeland, Realm, Roads, Tradition, WithGods};

use super::{Held, THREADS, Timeline};
use crate::globe::many::Many;
use crate::globe::many::kept::{self, Keeper, Told, is_many};
use crate::notebook::{self, Lines};
use crate::screen::Screen;
use crate::settings::Settings;
use crate::ui::chronicle;

const ENDING: &str = "kepler";
pub(crate) const ENDING_OF_MANY: &str = "many";
const NOTE: &str = "note.";
/// Years of history a new world may have before the player sees it.
pub const PASTS: [i64; 4] = [0, 5, 20, 50];
const NAME_LENGTH: usize = 40;

/// What a menu tells of a world without reading it.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub name: String,
    pub seed: u64,
    pub shown: Homeland,
    pub tick: Tick,
    pub people: usize,
    /// In a world of many: where anybody lives.
    pub villages: Option<u32>,
    /// Real time of the save, seconds since 1970.
    pub saved: u64,
    /// What others keep with this world, see [`Here::notes`].
    notes: Lines,
}

impl Card {
    fn lines(&self) -> Lines {
        let mut lines: Lines = self
            .notes
            .iter()
            .map(|(key, value)| (format!("{NOTE}{key}"), value.clone()))
            .collect();
        for (key, value) in [
            ("name", self.name.clone()),
            ("seed", self.seed.to_string()),
            ("shown", self.shown.to_string()),
            ("tick", self.tick.to_string()),
            ("people", self.people.to_string()),
            ("saved", self.saved.to_string()),
        ] {
            lines.insert(key.into(), value);
        }
        if let Some(villages) = self.villages {
            lines.insert("villages".into(), villages.to_string());
        }
        lines
    }

    fn from_lines(lines: &Lines) -> Option<Self> {
        Some(Self {
            name: lines.get("name")?.clone(),
            seed: lines.get("seed")?.parse().ok()?,
            shown: lines.get("shown")?.parse().ok()?,
            tick: lines.get("tick")?.parse().ok()?,
            people: lines.get("people")?.parse().ok()?,
            villages: lines.get("villages").and_then(|v| v.parse().ok()),
            saved: lines.get("saved")?.parse().ok()?,
            notes: lines
                .iter()
                .filter_map(|(k, v)| Some((k.strip_prefix(NOTE)?.to_string(), v.clone())))
                .collect(),
        })
    }
}

/// A world on disk.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    /// From the card, or else the file's name.
    pub name: String,
    /// `None` for a world of the command line, or whose card is lost.
    pub card: Option<Card>,
    pub has_backup: bool,
}

/// What the menu shows of a world of many.
pub(crate) fn keep_card_of_many(
    path: &Path,
    name: &str,
    about: &kepler_sim::continent::keep::Card,
) -> std::io::Result<()> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let card = Card {
        name: name.into(),
        seed: about.seed,
        shown: Homeland::default(),
        tick: about.tick,
        people: usize::try_from(about.people).unwrap_or(0),
        villages: Some(about.living),
        saved: now.map_or(0, |d| d.as_secs()),
        notes: Lines::new(),
    };
    notebook::write(&card_of(path), &card.lines())
}

/// The world being played. Without a path nobody keeps it, like the one behind
/// the title.
#[derive(Resource, Clone, Debug, Default)]
pub struct Here {
    path: Option<PathBuf>,
    pub name: String,
    /// Small things kept with the world, like the player's aims. Emptied and
    /// filled whenever a world is opened. Not part of the simulation.
    pub notes: Lines,
}

impl Here {
    pub fn is_kept(&self) -> bool {
        self.path.is_some()
    }

    /// Two worlds can share a name, but never a file.
    pub fn is_at(&self, path: &Path) -> bool {
        self.path.as_deref() == Some(path)
    }
}

/// A new world as the player wants it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Founding {
    pub name: String,
    pub seed: u64,
    pub first: Homeland,
    /// Years lived before the player arrives.
    pub past: i64,
    pub gods: WithGods,
    pub ties: Bonds,
}

struct Opened {
    timeline: Timeline,
    here: Here,
}

struct Opening {
    task: Task<Result<Opened, Failure>>,
    words: String,
    /// Permille done.
    done: Arc<AtomicU32>,
}

/// Why something did not work, for the player to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub words: String,
    /// The file that could not be used, if there is an older one beside it.
    pub backup_of: Option<PathBuf>,
}

impl Failure {
    fn new(words: impl ToString) -> Self {
        Self {
            words: words.to_string(),
            backup_of: None,
        }
    }
}

struct Saving {
    task: Task<Result<(), Failure>>,
    path: PathBuf,
    /// The played world itself, not a copy of it.
    played: bool,
}

#[derive(Resource)]
pub struct Worlds {
    folder: PathBuf,
    opening: Option<Opening>,
    ready: Option<Box<Opened>>,
    saving: Option<Saving>,
    /// Save once more as soon as the running save is through.
    again: bool,
    /// Leave the program once everything is on disk.
    leaving: bool,
    /// Real seconds played since the last save began.
    unsaved_s: f32,
    /// Shown by the menus until they take it.
    pub failure: Option<Failure>,
    /// `failure` is that the played world could not be saved.
    refused: bool,
    /// Counts saves that are through, copies too, for a notice.
    pub saves: u32,
    /// The file the last of them wrote.
    last: Option<PathBuf>,
    /// What the threads of worlds of many say of their files.
    many: (Sender<Told>, Mutex<Receiver<Told>>),
}

impl Default for Worlds {
    fn default() -> Self {
        Self::at(notebook::home().join("worlds"))
    }
}

impl Worlds {
    pub fn at(folder: PathBuf) -> Self {
        let (tell, told) = channel();
        Self {
            folder,
            many: (tell, Mutex::new(told)),
            opening: None,
            ready: None,
            saving: None,
            again: false,
            leaving: false,
            unsaved_s: 0.0,
            failure: None,
            refused: false,
            saves: 0,
            last: None,
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The worlds on disk, latest first.
    pub fn list(&self) -> Vec<Entry> {
        let Ok(files) = fs::read_dir(&self.folder) else {
            return Vec::new();
        };
        let mut entries: Vec<_> = files
            .filter_map(|file| Some(file.ok()?.path()))
            .filter(|path| path.extension().is_some_and(|e| e == ENDING) || is_many(path))
            // What a broken-off save leaves behind starts with a dot.
            .filter(|path| !file_name(path).starts_with('.'))
            .map(|path| {
                let lines = notebook::read(&card_of(&path)).unwrap_or_default();
                let card = Card::from_lines(&lines);
                let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                Entry {
                    name: card.as_ref().map_or(stem.into(), |c| c.name.clone()),
                    has_backup: backup_of(&path).exists(),
                    card,
                    path,
                }
            })
            .collect();
        entries.sort_by_key(|e| {
            let saved = e.card.as_ref().map_or(0, |c| c.saved);
            (std::cmp::Reverse(saved), e.path.clone())
        });
        entries
    }

    /// Words and a share from 0 to 1 while a world is on its way.
    pub fn opening(&self) -> Option<(&str, f32)> {
        let done = |o: &Opening| o.done.load(Ordering::Relaxed) as f32 / 1000.0;
        self.opening.as_ref().map(|o| (o.words.as_str(), done(o)))
    }

    pub fn is_opening(&self) -> bool {
        self.opening.is_some() || self.ready.is_some()
    }

    /// Let what is being opened come to its end, on disk as well.
    #[cfg(test)]
    pub fn wait_until_opened(&mut self) {
        if let Some(opening) = self.opening.take() {
            assert!(block_on(opening.task).is_ok(), "{}", opening.words);
        }
    }

    pub fn is_saving(&self) -> bool {
        self.saving.is_some()
    }

    /// The file of the last save that is through.
    pub fn last_saved(&self) -> Option<&Path> {
        self.last.as_deref()
    }

    /// Found a world, let its past pass, and play it.
    pub fn found(&mut self, wish: Founding) {
        let path = self.free_path(&wish.name);
        let words = match wish.past {
            0 => "Founding four villages".to_string(),
            years => format!("Living through the first {years} years"),
        };
        self.start(words, move |done| {
            let mut realm =
                Realm::found_among(wish.seed, Tradition::Living, Roads::Open, wish.gods)
                    .with_ties(wish.ties);
            for year in 0..wish.past {
                realm.advance_on(THREADS, YEAR);
                tell(done, year + 1, wish.past);
            }
            // The player comes on a morning in May, when all is green.
            realm.advance_on(THREADS, 4 * MONTH + 7 * HOUR);
            Ok(Opened {
                timeline: Timeline::holding(Held::Realm(Box::new(realm)), wish.first as usize),
                here: Here {
                    path: Some(path),
                    name: tidy(&wish.name),
                    notes: Lines::new(),
                },
            })
        });
    }

    /// A new world of many, kept from the start.
    pub fn found_many(&self, seed: u64, name: &str) -> Many {
        let path = self.folder.join(format!(
            "{}.{ENDING_OF_MANY}",
            free_name(&self.folder, &file_stem(name))
        ));
        Many::found(seed, self.keeper(path, tidy(name)))
    }

    /// The world of many in this file. If it cannot be read, the failure is told like
    /// any other.
    pub fn open_many(&mut self, path: &Path) -> Many {
        self.failure = None;
        self.refused = false;
        let lines = notebook::read(&card_of(path)).unwrap_or_default();
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let name = Card::from_lines(&lines).map_or(stem.into(), |c| c.name);
        Many::open(self.keeper(path.to_path_buf(), name))
    }

    fn keeper(&self, path: PathBuf, name: String) -> Keeper {
        let every = Duration::from_secs(60 * u64::from(Settings::default().autosave_min));
        Keeper::new(path, name, every, self.many.0.clone())
    }

    /// Put the save before the last in the place of a damaged one, which is put aside.
    pub fn restore_many(&mut self, path: &Path) -> bool {
        let restored = restore(path);
        self.failure = restored.as_ref().err().map(Failure::new);
        restored.is_ok()
    }

    /// Whether a world of many could not be opened.
    pub(crate) fn hear_of_many(&mut self) -> bool {
        let mut not_opened = false;
        let told = self.many.1.get_mut();
        for told in told.unwrap_or_else(PoisonError::into_inner).try_iter() {
            match told {
                Told::Saved(path) => {
                    self.saves += 1;
                    self.last = Some(path);
                }
                Told::NotSaved(words) => self.failure = Some(Failure::new(words)),
                Told::NotOpened(path, words) => {
                    not_opened = true;
                    self.failure = Some(Failure {
                        words,
                        backup_of: backup_of(&path).exists().then_some(path),
                    });
                }
            }
        }
        not_opened
    }

    /// Open a world from a file.
    pub fn open(&mut self, path: &Path) {
        let path = path.to_path_buf();
        let words = format!("Opening {}", file_name(&path).trim_end_matches(".kepler"));
        self.start(words, move |_| read(&path, &path));
    }

    /// Open the save before the last of a world whose file is damaged. The
    /// damaged file is put aside, not lost.
    pub fn open_backup(&mut self, path: &Path) {
        let path = path.to_path_buf();
        self.start("Opening the save before".into(), move |_| {
            let opened = read(&backup_of(&path), &path)?;
            // Only now that the backup has proved sound.
            restore(&path).map_err(Failure::new)?;
            Ok(opened)
        });
    }

    /// Go back to how the played world was at `tick`. The years since then stay
    /// on disk as a world of their own.
    pub fn go_back(&mut self, timeline: &Timeline, here: &Here, tick: Tick) {
        if timeline.is_walk() {
            self.failure = Some(Failure::new("A village of many has no way back yet"));
            return;
        }
        let year = timeline.date().year;
        let (now, mut was) = (Snapshot::of(timeline, here), here.clone());
        let other = with_end(&here.name, &format!(" until year {year}"));
        let other_path = self.free_path(&other);
        self.start("Going back".into(), move |done| {
            if was.is_kept() {
                let mut kept = now.clone();
                kept.name = tidy(&other);
                kept.write(&other_path)?;
            }
            tell(done, 1, 3);
            let shown = now.shown;
            let held = now.held.back_to(tick).map_err(Failure::new)?;
            chronicle::forget_after(&mut was.notes, held.worlds()[0].tick);
            tell(done, 1, 1);
            Ok(Opened {
                timeline: Timeline::holding(held, shown),
                here: was,
            })
        });
    }

    fn start(
        &mut self,
        words: String,
        work: impl FnOnce(&AtomicU32) -> Result<Opened, Failure> + Send + 'static,
    ) {
        if self.is_opening() {
            return;
        }
        let done = Arc::new(AtomicU32::new(0));
        let told = done.clone();
        let task = AsyncComputeTaskPool::get().spawn(async move { work(&told) });
        self.failure = None;
        self.refused = false;
        self.opening = Some(Opening { task, words, done });
    }

    /// Keep the played world. While a save runs, another follows it.
    pub fn save(&mut self, timeline: &Timeline, here: &Here) {
        let Some(path) = here.path.clone() else {
            return;
        };
        if self.saving.is_some() {
            self.again = true;
            return;
        }
        self.unsaved_s = 0.0;
        self.write(Snapshot::of(timeline, here), path, true);
    }

    /// Keep a copy under another name; the played world stays the one it is.
    pub fn save_copy(&mut self, timeline: &Timeline, here: &Here, name: &str) {
        if timeline.is_walk() {
            self.failure = Some(Failure::new("A world of many has no copies yet"));
            return;
        }
        if self.saving.is_some() {
            return;
        }
        let mut copy = Snapshot::of(timeline, here);
        copy.name = tidy(name);
        let path = self.free_path(name);
        self.write(copy, path, false);
    }

    fn write(&mut self, snapshot: Snapshot, path: PathBuf, played: bool) {
        let to = path.clone();
        let task = AsyncComputeTaskPool::get().spawn(async move { snapshot.write(&to) });
        self.saving = Some(Saving { task, path, played });
    }

    /// Put a world aside: out of the list, into the folder `removed`.
    pub fn remove(&mut self, entry: &Entry) -> std::io::Result<()> {
        // One just left may still be written, and would come back.
        if is_many(&entry.path) {
            kept::join(Some(&entry.path));
        }
        let aside = self.folder.join("removed");
        fs::create_dir_all(&aside)?;
        let stem = entry.path.file_stem().unwrap_or_default().to_os_string();
        let stem = free_name(&aside, &stem.to_string_lossy());
        let ending = if is_many(&entry.path) {
            ENDING_OF_MANY
        } else {
            ENDING
        };
        for (from, ending) in [
            (backup_of(&entry.path), format!("{ending}.bak")),
            (card_of(&entry.path), "card".into()),
            (entry.path.clone(), ending.into()),
        ] {
            if from.exists() {
                fs::rename(from, aside.join(format!("{stem}.{ending}")))?;
            }
        }
        Ok(())
    }

    /// Save, then leave the program.
    pub fn leave(&mut self, timeline: &Timeline, here: &Here) {
        self.save(timeline, here);
        self.leaving = true;
    }

    fn free_path(&self, name: &str) -> PathBuf {
        let name = free_name(&self.folder, &file_stem(name));
        self.folder.join(format!("{name}.{ENDING}"))
    }

    /// Whether a world waits to be put on screen.
    pub(crate) fn is_ready(&self) -> bool {
        self.ready.is_some()
    }
}

/// Put the waiting world in place of the one on screen. Called by
/// [`crate::moving`] once the picture is covered.
pub(crate) fn step_in(world: &mut World) {
    let Some(opened) = world.resource_mut::<Worlds>().ready.take() else {
        return;
    };
    let Opened { mut timeline, here } = *opened;
    // Somebody may be down in a village of a world of many.
    crate::globe::many::let_go(world);
    let old = world.resource::<Timeline>();
    // Everything that remembers a visit must see that this is another.
    timeline.visit = old.visit + 1;
    world.insert_resource(timeline);
    world.insert_resource(here);
    world.insert_resource(Screen::Playing);
    let mut worlds = world.resource_mut::<Worlds>();
    worlds.unsaved_s = f32::INFINITY; // keep it as soon as it stands
}

/// All that a save needs, taken in an instant and written elsewhere.
#[derive(Clone)]
struct Snapshot {
    held: Held,
    shown: usize,
    kept: Option<Arc<Saved>>,
    name: String,
    notes: Lines,
}

impl Snapshot {
    fn of(timeline: &Timeline, here: &Here) -> Self {
        Self {
            held: timeline.held.clone(),
            shown: timeline.shown,
            kept: timeline.kept.clone(),
            name: here.name.clone(),
            notes: here.notes.clone(),
        }
    }

    fn card(&self) -> Card {
        let worlds = self.held.worlds();
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        Card {
            name: self.name.clone(),
            seed: match &self.held {
                Held::Land(sim) => sim.world().seed,
                Held::Realm(realm) => realm.seed,
            },
            shown: worlds[self.shown].homeland,
            tick: worlds[0].tick,
            people: worlds.iter().map(|w| w.residents.len()).sum(),
            villages: None,
            saved: now.map_or(0, |d| d.as_secs()),
            notes: self.notes.clone(),
        }
    }

    /// The file it came from may hold other branches; they stay in it.
    fn saved(self) -> Result<Saved, SaveError> {
        let kept = self.kept.map(|kept| (*kept).clone());
        Ok(match (self.held, kept) {
            (Held::Land(sim), Some(Saved::Land(mut archive))) => {
                archive.put(TRUNK, *sim)?;
                Saved::Land(archive)
            }
            (Held::Realm(realm), Some(Saved::Realm(mut archive))) => {
                archive.put(TRUNK, *realm)?;
                Saved::Realm(archive)
            }
            (Held::Land(sim), _) => Saved::Land(Archives::new(*sim)),
            (Held::Realm(realm), _) => Saved::Realm(Archives::new(*realm)),
        })
    }

    fn write(self, path: &Path) -> Result<(), Failure> {
        let card = self.card();
        let saved = self.saved().map_err(Failure::new)?;
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(Failure::new)?;
        }
        // A damaged file must not take the place of a good backup. The file
        // itself stays where it is until `write` puts the new one there, so at
        // every moment a whole world lies at `path`.
        if path.exists() && Saved::read(path).is_ok() {
            let half = with_ending(path, ".bak.tmp");
            fs::copy(path, &half)
                .and_then(|_| fs::rename(&half, backup_of(path)))
                .map_err(Failure::new)?;
        }
        saved.write(path).map_err(Failure::new)?;
        notebook::write(&card_of(path), &card.lines()).map_err(Failure::new)
    }
}

impl Held {
    fn of(saved: Saved) -> Result<(Self, Option<Saved>), SaveError> {
        let kept = match &saved {
            Saved::Land(a) if a.branches.len() > 1 => Some(saved.clone()),
            Saved::Realm(a) if a.branches.len() > 1 => Some(saved.clone()),
            _ => None,
        };
        let held = match saved {
            Saved::Land(archive) => Self::Land(Box::new(archive.sim(TRUNK)?)),
            Saved::Realm(archive) => Self::Realm(Box::new(archive.sim(TRUNK)?)),
        };
        Ok((held, kept))
    }

    /// The same world at an earlier tick, lived again from its founding.
    fn back_to(self, tick: Tick) -> Result<Self, SaveError> {
        const THEN: &str = "then";
        Ok(match self {
            Self::Land(sim) => {
                let mut archive = Archives::<kepler_sim::World>::new(*sim);
                archive.branch(TRUNK, THEN, Some(tick))?;
                Self::Land(Box::new(archive.sim(THEN)?))
            }
            Self::Realm(realm) => {
                let mut archive = Archives::<Realm>::new(*realm);
                archive.branch(TRUNK, THEN, Some(tick))?;
                Self::Realm(Box::new(archive.sim(THEN)?))
            }
        })
    }
}

/// Read a world from `file` that belongs at `path`.
fn read(file: &Path, path: &Path) -> Result<Opened, Failure> {
    let opened = Saved::read(file).and_then(Held::of);
    let (held, kept) = opened.map_err(|why| Failure {
        words: why.to_string(),
        backup_of: (file == path && backup_of(path).exists()).then(|| path.to_path_buf()),
    })?;
    let lines = notebook::read(&card_of(path)).unwrap_or_default();
    let card = Card::from_lines(&lines);
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let shown = card
        .as_ref()
        .and_then(|c| held.worlds().iter().position(|w| w.homeland == c.shown))
        .unwrap_or(0);
    let mut timeline = Timeline::holding(held, shown);
    timeline.kept = kept.map(Arc::new);
    Ok(Opened {
        timeline,
        here: Here {
            path: Some(path.to_path_buf()),
            name: card.as_ref().map_or(stem.into(), |c| c.name.clone()),
            notes: card.map(|c| c.notes).unwrap_or_default(),
        },
    })
}

/// Put the backup of a damaged world in its place and the damaged file aside.
/// Until the last step the damaged one stays where it is, and that step is one:
/// at every moment there is a file at `path`, so the world stays in the list.
fn restore(path: &Path) -> std::io::Result<()> {
    let half = with_ending(path, ".restored.tmp");
    let aside = (1..)
        .map(|n| match n {
            1 => with_ending(path, ".damaged"),
            n => with_ending(path, &format!(".damaged-{n}")),
        })
        .find(|aside| !aside.exists())
        .expect("numbers do not run out");
    let put_aside = || {
        // A second name takes no room; not every file system knows them.
        fs::hard_link(path, &aside).or_else(|_| fs::copy(path, &aside).map(|_| ()))
    };
    let done = fs::copy(backup_of(path), &half)
        .and_then(|_| fs::OpenOptions::new().write(true).open(&half)?.sync_all())
        .and_then(|()| if path.exists() { put_aside() } else { Ok(()) })
        .and_then(|()| fs::rename(&half, path));
    if done.is_err() {
        // The damaged file is still at `path`.
        let _ = fs::remove_file(&half);
        if path.exists() {
            let _ = fs::remove_file(&aside);
        }
    }
    done
}

fn tell(done: &AtomicU32, part: i64, whole: i64) {
    done.store((part * 1000 / whole.max(1)) as u32, Ordering::Relaxed);
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into()
}

pub(crate) fn with_ending(path: &Path, ending: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(ending);
    name.into()
}

pub(crate) fn backup_of(path: &Path) -> PathBuf {
    with_ending(path, ".bak")
}

pub(crate) fn card_of(path: &Path) -> PathBuf {
    path.with_extension("card")
}

/// A name as shown: one line, not too long, never empty.
fn tidy(name: &str) -> String {
    let words: Vec<_> = name.split_whitespace().collect();
    let name: String = words.join(" ").chars().take(NAME_LENGTH).collect();
    if name.is_empty() {
        "Unnamed world".into()
    } else {
        name
    }
}

/// `name` with `end` after it, shortened itself if both are too long.
pub(crate) fn with_end(name: &str, end: &str) -> String {
    let room = NAME_LENGTH.saturating_sub(end.chars().count());
    let name: String = tidy(name).chars().take(room).collect();
    format!("{}{end}", name.trim_end())
}

/// A name every file system takes: letters, digits, spaces and hyphens.
fn file_stem(name: &str) -> String {
    let safe = |c: char| if c.is_alphanumeric() { c } else { ' ' };
    let plain: String = name.chars().map(safe).collect();
    // The word keeps clear of names Windows reserves, such as CON.
    let stem = tidy(&plain).replace(' ', "-").to_lowercase();
    format!("world-{stem}")
}

/// `stem`, or with the first number that is not taken in `folder`.
fn free_name(folder: &Path, stem: &str) -> String {
    let taken = |name: &str| {
        [ENDING, "kepler.bak", ENDING_OF_MANY, "many.bak"]
            .iter()
            .any(|ending| folder.join(format!("{name}.{ending}")).exists())
    };
    if !taken(stem) {
        return stem.into();
    }
    let mut numbered = (2..).map(|n| format!("{stem}-{n}"));
    numbered
        .find(|name| !taken(name))
        .expect("numbers do not run out")
}

// ---- running ---------------------------------------------------------------

fn collect(
    mut worlds: ResMut<Worlds>,
    timeline: Res<Timeline>,
    here: Res<Here>,
    screen: Option<ResMut<Screen>>,
    mut exit: MessageWriter<AppExit>,
) {
    let w = worlds.bypass_change_detection();
    let saves = w.saves;
    if w.hear_of_many()
        && let Some(mut screen) = screen
    {
        screen.set_if_neq(Screen::Title);
    }
    if w.saves != saves {
        worlds.set_changed();
    }
    let w = worlds.bypass_change_detection();
    if let Some(done) = w
        .opening
        .as_mut()
        .and_then(|o| block_on(poll_once(&mut o.task)))
    {
        w.opening = None;
        match done {
            Ok(opened) => w.ready = Some(Box::new(opened)),
            Err(failure) => {
                warn!("no world was opened: {}", failure.words);
                w.failure = Some(failure);
                w.refused = false;
            }
        }
        worlds.set_changed();
        return;
    }
    let saved = w.saving.as_mut();
    if let Some(done) = saved.and_then(|s| block_on(poll_once(&mut s.task))) {
        let Saving { path, played, .. } = w.saving.take().expect("it was just asked");
        match done {
            Ok(()) => {
                w.saves += 1;
                w.last = Some(path);
                if played {
                    w.refused = false;
                }
            }
            Err(failure) => {
                warn!("the world was not saved: {}", failure.words);
                w.failure = Some(failure);
                w.refused = played;
                // Leaving now would lose the world; the player may still choose
                // to close the window again.
                w.leaving = false;
                // After a copy the world itself may still be saved.
                w.again &= !played;
            }
        }
        if std::mem::take(&mut w.again) {
            w.save(&timeline, &here);
        }
        worlds.set_changed();
    }
    if worlds.leaving && worlds.saving.is_none() {
        exit.write(AppExit::Success);
    }
}

fn autosave(
    time: Res<Time<Real>>,
    screen: Option<Res<Screen>>,
    settings: Option<Res<Settings>>,
    timeline: Res<Timeline>,
    here: Res<Here>,
    mut worlds: ResMut<Worlds>,
) {
    let playing = screen.is_none_or(|s| *s == Screen::Playing);
    if !here.is_kept() || !playing || worlds.is_opening() {
        return;
    }
    let every = settings.map_or(5, |s| s.autosave_min);
    let w = worlds.bypass_change_detection();
    w.unsaved_s += time.delta_secs();
    if w.unsaved_s >= f32::from(every) * 60.0 {
        w.save(&timeline, &here);
    }
}

/// The window's close button saves first. Pressed again, it closes at once.
fn close(
    mut asked: MessageReader<WindowCloseRequested>,
    timeline: Res<Timeline>,
    here: Res<Here>,
    mut worlds: ResMut<Worlds>,
    mut exit: MessageWriter<AppExit>,
) {
    for _ in asked.read() {
        let refused = worlds.refused && worlds.failure.is_some();
        if worlds.leaving || refused || !here.is_kept() {
            exit.write(AppExit::Success);
        } else {
            worlds.leave(&timeline, &here);
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Worlds>()
        .init_resource::<Here>()
        .add_message::<WindowCloseRequested>()
        .add_systems(PreUpdate, (collect, autosave).chain())
        .add_systems(Last, close);
}

/// Play the world in `path` from the start of the program.
pub fn install_file(app: &mut App, path: &Path, speed: u32) -> Result<(), String> {
    let mut opened = read(path, path).map_err(|failure| failure.words)?;
    opened.timeline.set_speed(speed);
    app.insert_resource(opened.timeline)
        .insert_resource(opened.here);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kepler_sim::Command;

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A world called `name`, played and kept in a folder of its own.
    fn app(test: &str, name: &str) -> (App, Folder) {
        let folder = std::env::temp_dir().join(format!("kepler-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let realm = Realm::found(1, Tradition::Living, Roads::Open);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Timeline::of_realm(realm))
            .insert_resource(Worlds::at(folder.clone()))
            .add_plugins(plugin);
        app.world_mut().resource_mut::<Worlds>().found(Founding {
            name: name.into(),
            seed: 7,
            first: Homeland::Valley,
            past: 0,
            gods: WithGods::Off,
            ties: Bonds::Off,
        });
        rest(&mut app);
        (app, Folder(folder))
    }

    /// Run until nothing is on its way, stepping into what is ready.
    fn rest(app: &mut App) {
        for _ in 0..20_000 {
            app.update();
            if app.world().resource::<Worlds>().is_ready() {
                step_in(app.world_mut());
                app.update();
                app.update();
            }
            let worlds = app.world().resource::<Worlds>();
            if !worlds.is_opening() && !worlds.is_saving() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("it never came to rest");
    }

    fn ask(app: &mut App, what: impl FnOnce(&mut Worlds, &Timeline, &Here)) {
        app.world_mut()
            .resource_scope(|world, mut worlds: Mut<Worlds>| {
                what(&mut worlds, world.resource(), world.resource());
            });
    }

    fn close_window(app: &mut App) -> bool {
        let window = Entity::PLACEHOLDER;
        app.world_mut()
            .write_message(WindowCloseRequested { window });
        app.update();
        gone(app)
    }

    fn gone(app: &App) -> bool {
        !app.world().resource::<Messages<AppExit>>().is_empty()
    }

    fn tick(app: &App) -> Tick {
        app.world().resource::<Timeline>().world().tick
    }

    fn list(app: &App) -> Vec<Entry> {
        app.world().resource::<Worlds>().list()
    }

    #[test]
    fn only_a_refused_save_lets_the_window_close_unsaved() {
        let (mut app, folder) = app("refused", "Door");
        let kept = list(&app).remove(0);
        let torn = folder.0.join("torn.kepler");
        let fail_to_open = |app: &mut App| {
            fs::write(&torn, "not a world").unwrap();
            ask(app, |worlds, _, _| worlds.open(&torn));
            rest(app);
            fs::remove_file(&torn).unwrap();
            assert!(app.world().resource::<Worlds>().failure.is_some());
        };

        // The save of the played world fails, is read and closed; then
        // something else fails.
        let aside = folder.0.with_extension("aside");
        let _ = fs::remove_dir_all(&aside);
        fs::rename(&folder.0, &aside).unwrap();
        fs::write(&folder.0, "in the way").unwrap();
        ask(&mut app, |worlds, t, here| worlds.save(t, here));
        rest(&mut app);
        assert!(app.world().resource::<Worlds>().failure.is_some());
        // So does a copy.
        app.world_mut().resource_mut::<Worlds>().failure = None;
        ask(&mut app, |worlds, t, here| {
            worlds.save_copy(t, here, "Copy")
        });
        rest(&mut app);
        assert!(app.world().resource::<Worlds>().failure.is_some());
        fs::remove_file(&folder.0).unwrap();
        fs::rename(&aside, &folder.0).unwrap();
        fail_to_open(&mut app);

        app.world_mut().resource_mut::<Timeline>().skip(1_000);
        let now = tick(&app);
        assert!(!close_window(&mut app), "it closed without saving");
        rest(&mut app);
        assert!(gone(&app));
        let saved = list(&app).into_iter().find(|e| e.path == kept.path);
        assert_eq!(saved.unwrap().card.unwrap().tick, now);
    }

    #[test]
    fn a_refused_save_closes_when_asked_again() {
        let (mut app, folder) = app("again", "Door");
        fs::remove_dir_all(&folder.0).unwrap();
        fs::write(&folder.0, "in the way").unwrap();
        assert!(!close_window(&mut app));
        rest(&mut app);
        assert!(!gone(&app));
        assert!(close_window(&mut app));
        fs::remove_file(&folder.0).unwrap();
    }

    #[test]
    fn going_back_takes_the_notes_along_and_names_the_years_since() {
        let long = "The long and winding tale of the valley";
        let (mut app, _folder) = app("notes", long);
        app.world_mut().resource_mut::<Timeline>().skip(YEAR);
        let then = tick(&app) - 5 * HOUR;
        let notes = &mut app.world_mut().resource_mut::<Here>().notes;
        for (key, value) in [
            ("read", (then + 60).to_string()),
            ("aim.crowded", (then + 7).to_string()),
            ("aim.no-hunger", "12".into()),
            ("hints", "110000".into()),
        ] {
            notes.insert(key.into(), value);
        }
        ask(&mut app, |worlds, t, here| worlds.go_back(t, here, then));
        rest(&mut app);
        assert_eq!(tick(&app), then);
        let notes = &app.world().resource::<Here>().notes;
        assert_eq!(notes["read"], then.to_string());
        assert_eq!(notes["aim.crowded"], then.to_string());
        assert_eq!(
            (&*notes["aim.no-hunger"], &*notes["hints"]),
            ("12", "110000")
        );

        let worlds = list(&app);
        let since = worlds.iter().find(|e| e.name != long).unwrap();
        assert!(since.name.starts_with("The long and"), "{}", since.name);
        assert!(since.name.ends_with(" until year 2"), "{}", since.name);
        assert!(since.name.chars().count() <= NAME_LENGTH);
        assert_eq!(
            since.card.as_ref().unwrap().notes["read"],
            (then + 60).to_string()
        );
    }

    #[test]
    fn opening_a_backup_never_loses_a_file() {
        let (mut app, folder) = app("backup", "Glass");
        ask(&mut app, |worlds, t, here| worlds.save(t, here));
        rest(&mut app);
        app.world_mut()
            .resource_mut::<Timeline>()
            .command(Command::Rain { mm: 5 });
        let path = list(&app).remove(0).path;
        let good = fs::read(backup_of(&path)).unwrap();
        let older = with_ending(&path, ".damaged");
        fs::write(&older, "older").unwrap();
        fs::write(&path, "torn").unwrap();
        ask(&mut app, |worlds, _, _| worlds.open_backup(&path));
        rest(&mut app);
        assert_eq!(app.world().resource::<Worlds>().failure, None);
        assert_eq!(fs::read(&older).unwrap(), b"older");
        let torn = fs::read_dir(&folder.0)
            .unwrap()
            .filter(|f| fs::read(f.as_ref().unwrap().path()).unwrap() == b"torn");
        assert_eq!(torn.count(), 1);
        assert_eq!(fs::read(backup_of(&path)).unwrap(), good);
    }
}
