//! Gates P1 and P2: a world is kept as it was, through the app itself, and
//! nothing that goes wrong on the way loses it.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::app::AppExit;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::window::WindowCloseRequested;
use kepler_sim::clock::{DAY, YEAR};
use kepler_sim::{Command, Homeland, Realm, Roads, StateHash, Tradition};
use kepler_view::bridge::worlds::{Entry, Founding, Here, Worlds};
use kepler_view::bridge::{BridgePlugin, Timeline, install_realm};
use kepler_view::moving::{MovingPlugin, OfLand, on_arrival};
use kepler_view::screen::Screen;

/// A folder of its own for each test, gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("kepler-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Component)]
struct Built(Homeland, u64);

/// The bridge and the moves, with one thing built in every land.
fn app(folder: &Path) -> App {
    let mut app = App::new();
    let behind = Realm::found(1, Tradition::Living, Roads::Open);
    install_realm(&mut app, behind, Homeland::Valley, 1);
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            20,
        )))
        .insert_resource(Worlds::at(folder.into()))
        .insert_resource(Screen::Title)
        .add_plugins((BridgePlugin, MovingPlugin));
    on_arrival(&mut app, |mut commands: Commands, t: Res<Timeline>| {
        commands.spawn((OfLand::of(&t), Built(t.shown(), t.world().seed)));
    });
    app.update();
    app
}

/// Let it run until `done`, for at most a minute.
fn until(app: &mut App, done: impl Fn(&World) -> bool) {
    for _ in 0..12_000 {
        app.update();
        if done(app.world()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("it never came about");
}

fn settled(world: &World) -> bool {
    let worlds = world.resource::<Worlds>();
    !worlds.is_opening() && !worlds.is_saving()
}

fn found(app: &mut App, name: &str, past: i64) {
    let wish = Founding {
        name: name.into(),
        seed: 7,
        first: Homeland::Snow,
        past,
        ties: kepler_sim::Bonds::On,
        myths: kepler_sim::WithMyths::Off,
        gods: kepler_sim::WithGods::On,
    };
    app.world_mut().resource_mut::<Worlds>().found(wish);
    until(app, |w| {
        *w.resource::<Screen>() == Screen::Playing && settled(w)
    });
    // The first save of a new world follows at once.
    until(app, |w| w.resource::<Worlds>().saves > 0 && settled(w));
}

fn save(app: &mut App) {
    let before = app.world().resource::<Worlds>().saves;
    app.world_mut()
        .resource_scope(|world, mut worlds: Mut<Worlds>| {
            worlds.save(world.resource(), world.resource());
        });
    until(app, |w| w.resource::<Worlds>().saves > before && settled(w));
}

fn open(app: &mut App, entry: &Entry) {
    app.world_mut().resource_mut::<Worlds>().open(&entry.path);
    until(app, settled);
}

fn hash(app: &App) -> StateHash {
    app.world()
        .resource::<Timeline>()
        .realm()
        .expect("four lands")
        .hash()
}

fn list(app: &App) -> Vec<Entry> {
    app.world().resource::<Worlds>().list()
}

fn failure(app: &App) -> Option<kepler_view::bridge::worlds::Failure> {
    app.world().resource::<Worlds>().failure.clone()
}

#[test]
fn p1_a_world_is_kept() {
    let folder = Folder::new("p1");
    let mut first = app(&folder.0);
    found(&mut first, "  Two   Rivers ", 5);
    {
        let mut timeline = first.world_mut().resource_mut::<Timeline>();
        assert_eq!(timeline.shown(), Homeland::Snow);
        assert_eq!(timeline.date().year, 6);
        timeline.command(Command::Drought { years: 1 });
        timeline.skip(40 * DAY);
        timeline.set_speed(0);
    }
    let notes = &mut first.world_mut().resource_mut::<Here>().notes;
    notes.insert("aim".into(), "nobody starves".into());
    save(&mut first);
    let (was, people) = (hash(&first), list(&first)[0].card.clone().unwrap().people);
    assert!(people > 200, "{people}");
    drop(first);

    let mut second = app(&folder.0);
    let worlds = list(&second);
    assert_eq!(worlds.len(), 1, "{worlds:?}");
    assert_eq!(worlds[0].name, "Two Rivers");
    second.world_mut().resource_mut::<Timeline>().set_speed(0);
    open(&mut second, &worlds[0]);
    let here = second.world().resource::<Here>();
    assert_eq!(
        (here.name.as_str(), here.notes["aim"].as_str()),
        ("Two Rivers", "nobody starves")
    );
    let timeline = second.world().resource::<Timeline>();
    assert_eq!(timeline.shown(), Homeland::Snow);
    // It ran on for the frames since; the same world run to the same minute.
    let (tick, realm) = (timeline.world().tick, timeline.realm().unwrap());
    let kept = kepler_sim::save::RealmArchive::read(&worlds[0].path).unwrap();
    let mut kept = kept.sim("main").unwrap();
    assert_eq!(kept.hash(), was);
    kept.advance(tick - kept.tick());
    assert_eq!(kept.hash(), realm.hash());

    // Nothing of the world behind the title is left.
    let seed = timeline.world().seed;
    let world = second.world_mut();
    let built: Vec<_> = world
        .query::<&Built>()
        .iter(world)
        .map(|b| (b.0, b.1))
        .collect();
    assert_eq!(built, [(Homeland::Snow, seed)]);
}

#[test]
fn p1_going_back_gives_the_day_that_was_and_keeps_the_years_since() {
    let folder = Folder::new("back");
    let mut app = app(&folder.0);
    found(&mut app, "Again", 0);
    app.world_mut().resource_mut::<Timeline>().set_speed(0);
    app.world_mut()
        .resource_mut::<Timeline>()
        .command(Command::Rain { mm: 60 });
    app.world_mut().resource_mut::<Timeline>().skip(YEAR);
    let (tick, was) = (app.world().resource::<Timeline>().world().tick, hash(&app));
    app.world_mut()
        .resource_mut::<Timeline>()
        .command(Command::Drought { years: 2 });
    app.world_mut().resource_mut::<Timeline>().skip(2 * YEAR);
    let later = hash(&app);
    app.world_mut()
        .resource_scope(|world, mut worlds: Mut<Worlds>| {
            // The command was given at that very tick, so the day before it.
            worlds.go_back(world.resource(), world.resource(), tick - 1);
        });
    until(&mut app, settled);
    app.world_mut().resource_mut::<Timeline>().set_speed(0);
    let now = app.world().resource::<Timeline>().world().tick;
    assert!(now < tick + 60, "back at {now}, not {tick}");
    let mut realm = app.world().resource::<Timeline>().realm().unwrap().clone();
    if now <= tick {
        realm.advance(tick - now);
        assert_eq!(realm.hash(), was);
    }
    let other = list(&app)
        .into_iter()
        .find(|e| e.name == "Again until year 4")
        .expect("the years since are kept");
    open(&mut app, &other);
    let kept = kepler_sim::save::RealmArchive::read(&other.path).unwrap();
    assert_eq!(kept.sim("main").unwrap().hash(), later);
}

#[test]
fn p2_a_damaged_world_is_named_and_its_backup_opens() {
    let folder = Folder::new("damaged");
    let mut app = app(&folder.0);
    found(&mut app, "Glass", 0);
    app.world_mut().resource_mut::<Timeline>().set_speed(0);
    let first = hash(&app);
    save(&mut app); // so that the backup is of this very moment
    app.world_mut().resource_mut::<Timeline>().skip(30 * DAY);
    save(&mut app);
    let entry = list(&app).remove(0);
    assert!(entry.has_backup);
    let mut bytes = fs::read(&entry.path).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    fs::write(&entry.path, &bytes).unwrap();

    let before = hash(&app);
    open(&mut app, &entry);
    let why = failure(&app).expect("refused");
    assert!(why.words.contains("damaged"), "{}", why.words);
    assert_eq!(why.backup_of.as_ref(), Some(&entry.path));
    assert_eq!(hash(&app), before, "the played world is still there");
    assert_eq!(fs::read(&entry.path).unwrap(), bytes, "left as it is");

    // Saving over it must not make the damaged file the backup.
    let backup = fs::read(entry.path.with_extension("kepler.bak")).unwrap();
    app.world_mut()
        .resource_mut::<Worlds>()
        .open_backup(&entry.path);
    until(&mut app, settled);
    app.world_mut().resource_mut::<Timeline>().set_speed(0);
    assert_eq!(failure(&app), None);
    let kept = kepler_sim::save::RealmArchive::from_bytes(&backup).unwrap();
    assert_eq!(kept.sim("main").unwrap().hash(), first);
    let aside = entry.path.with_extension("kepler.damaged");
    assert_eq!(fs::read(aside).unwrap(), bytes, "put aside, not lost");
}

/// Whatever moment a save breaks off at, the world's file opens.
#[test]
fn p2_a_broken_off_save_costs_nothing() {
    let folder = Folder::new("broken");
    let mut app = app(&folder.0);
    found(&mut app, "Brittle", 0);
    let entry = list(&app).remove(0);
    let whole = fs::read(&entry.path).unwrap();
    // What each step leaves behind when the power goes.
    let name = entry
        .path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    for (left, bytes) in [
        (format!("{name}.bak.tmp"), &whole[..whole.len() / 3]),
        (format!(".{name}.1-0.tmp"), &whole[..whole.len() / 2]),
        (
            entry
                .path
                .with_extension("card.9.tmp")
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into(),
            b"na",
        ),
    ] {
        fs::write(folder.0.join(left), bytes).unwrap();
    }
    let worlds = list(&app);
    assert_eq!(worlds.len(), 1, "the pieces are not worlds: {worlds:?}");
    open(&mut app, &worlds[0]);
    assert_eq!(failure(&app), None);
    save(&mut app);
    // A lost card costs the name at most.
    fs::remove_file(entry.path.with_extension("card")).unwrap();
    let worlds = list(&app);
    assert_eq!((worlds.len(), worlds[0].card.is_none()), (1, true));
    open(&mut app, &worlds[0]);
    assert_eq!(failure(&app), None);
}

#[test]
fn p2_closing_the_window_saves_first_and_a_failed_save_does_not_close() {
    let folder = Folder::new("close");
    let mut app = app(&folder.0);
    found(&mut app, "Door", 0);
    app.world_mut().resource_mut::<Timeline>().set_speed(0);
    app.world_mut().resource_mut::<Timeline>().skip(10 * DAY);
    let was = hash(&app);
    let close = |app: &mut App| {
        let window = Entity::PLACEHOLDER;
        app.world_mut()
            .write_message(WindowCloseRequested { window });
        app.update();
    };
    let gone = |w: &World| !w.resource::<Messages<AppExit>>().is_empty();

    // A file stands where the folder should be: nothing can be written.
    let entry = list(&app).remove(0);
    let elsewhere = folder.0.with_extension("aside");
    let _ = fs::remove_dir_all(&elsewhere);
    fs::rename(&folder.0, &elsewhere).unwrap();
    fs::write(&folder.0, "in the way").unwrap();
    close(&mut app);
    until(&mut app, settled);
    assert!(failure(&app).is_some() && !gone(app.world()));
    fs::remove_file(&folder.0).unwrap();
    fs::rename(&elsewhere, &folder.0).unwrap();

    app.world_mut().resource_mut::<Worlds>().failure = None;
    close(&mut app);
    until(&mut app, gone);
    let kept = kepler_sim::save::RealmArchive::read(&entry.path).unwrap();
    assert_eq!(kept.sim("main").unwrap().hash(), was);
}

#[test]
fn a_removed_world_and_a_copy() {
    let folder = Folder::new("removed");
    let mut app = app(&folder.0);
    found(&mut app, "CON: a/b\\c", 0);
    app.world_mut()
        .resource_scope(|world, mut worlds: Mut<Worlds>| {
            worlds.save_copy(world.resource(), world.resource(), "con a b c");
        });
    until(&mut app, settled);
    let worlds = list(&app);
    assert_eq!(worlds.len(), 2, "no world takes the place of another");
    let copy = worlds.iter().find(|e| e.name == "con a b c").unwrap();
    app.world_mut()
        .resource_scope(|_, mut worlds: Mut<Worlds>| worlds.remove(copy))
        .unwrap();
    assert_eq!(list(&app).len(), 1);
    assert_eq!(fs::read_dir(folder.0.join("removed")).unwrap().count(), 2);
}
