//! What the world sounds like, mixed by what the sim says.
//!
//! [`mix::mix`] decides what should be heard; this module listens to the world,
//! glides the looping beds towards it and drops in single sounds. Hammer, axe
//! and hoe sound only while the sim has people at that work, from where one of
//! them stands. Which take is heard and at what moment is chance of the
//! viewer's own, not the sim's: the sim records work by the hour and knows no
//! single stroke, bird or clap of thunder. An unattended run plays nothing, and
//! a machine without a sound device stays quiet by itself.
//!
//! `scripts/sounds.py` builds the files and names their sources.

use bevy::audio::{AudioSink, AudioSinkPlayback, AudioSource, SpatialScale, Volume};
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use kepler_sim::people::{Activity, Occupation, Place};
use kepler_sim::{EventId, EventKind, PersonId, World};

use crate::bridge::worlds::Worlds;
use crate::bridge::{Phase, Timeline};
use crate::camera::MainCamera;
use crate::capture::Capture;
use crate::crowd::PersonMark;
use crate::moving::Leave;
use crate::screen::Screen;
use crate::settings::{Settings, Voice};
use crate::space;
use mix::{Ears, Layer, Single, mix};

pub mod mix;

pub use mix::RACING;

/// A clap of thunder, as loud as near it was, to be heard a moment later.
#[derive(Message, Clone, Copy, Debug)]
pub struct Thunder {
    /// 0 to 1.
    pub loud: f32,
    pub after_s: f32,
}

/// A short sound of the interface. Other parts of the viewer may ask for one.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Click,
    /// Something wants to be seen.
    Notice,
    /// A power was used.
    Command,
}

impl Cue {
    const ALL: [Self; 3] = [Self::Click, Self::Notice, Self::Command];

    fn file(self) -> (&'static str, f32) {
        match self {
            Self::Click => ("click", 0.1),
            Self::Notice => ("notice", 0.8),
            Self::Command => ("command", 1.7),
        }
    }
}

/// The pieces of music, the title's first, each with its length in seconds.
const MUSIC: [(&str, f32); 3] = [("music_1", 37.5), ("music_2", 38.7), ("music_3", 38.1)];
/// Seconds of play from one piece to the next: at least, and up to this much more.
const BETWEEN_PIECES: (f32, f32) = (480.0, 240.0);
/// How quickly a level follows the mix, seconds; it is there after about three.
const GLIDE_S: f32 = 0.5;
/// The beds start one after another, so that their loops never run in step.
const STAGGER_S: f32 = 0.37;
/// Work is heard from this far around the camera, metres.
const WORK_M: f32 = 350.0;
/// Brings emitter and ears close enough that the player hears a direction and
/// no fall-off of the library's own: the level is ours.
const EAR_SCALE: f32 = 0.2;

fn path(file: &str) -> String {
    format!("sounds/{file}.ogg")
}

#[derive(Resource)]
struct Files(Vec<(&'static str, Handle<AudioSource>)>);

impl Files {
    fn names() -> impl Iterator<Item = &'static str> {
        let beds = Layer::ALL.into_iter().map(Layer::file);
        let singles = Single::ALL.into_iter().flat_map(|s| s.files());
        beds.chain(singles.map(|f| f.0))
            .chain(MUSIC.iter().map(|m| m.0))
            .chain(Cue::ALL.iter().map(|c| c.file().0))
    }

    fn get(&self, file: &str) -> Handle<AudioSource> {
        let found = self.0.iter().find(|f| f.0 == file);
        found.map(|f| f.1.clone()).unwrap_or_default()
    }
}

/// Chance of the viewer's own (xorshift).
struct Dice(u64);

impl Default for Dice {
    fn default() -> Self {
        Self(0x9E37_79B9_7F4A_7C15)
    }
}

impl Dice {
    /// 0 to 1, the top left out.
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f32) as usize).min(n.saturating_sub(1))
    }
}

/// What was last heard of the world, and where its workers stand.
#[derive(Resource, Default)]
struct Heard {
    ears: Option<Ears>,
    workers: [Vec<Vec3>; 3],
    eye: Transform,
}

#[derive(Component)]
struct Bed {
    layer: Layer,
    level: f32,
}

/// A sound that ends; it is let go after `left` seconds, heard or not.
#[derive(Component)]
struct Passing {
    left: f32,
    single: Option<Single>,
}

#[derive(Component)]
struct Music;

fn load(mut commands: Commands, server: Res<AssetServer>) {
    let files = Files::names().map(|name| (name, server.load(path(name))));
    commands.insert_resource(Files(files.collect()));
}

fn trade(occupation: Occupation) -> Option<usize> {
    match occupation {
        Occupation::Farmer => Some(0),
        Occupation::Woodcutter => Some(1),
        Occupation::Crafter => Some(2),
        _ => None,
    }
}

/// From a point on the map to the nearest stretch of the river, metres.
fn river_distance(river: &[[f32; 2]], at: [f32; 2]) -> f32 {
    let at = Vec2::from(at);
    let stretches = river.windows(2).map(|w| {
        let (a, b) = (Vec2::from(w[0]), Vec2::from(w[1]));
        let along = (at - a).dot(b - a) / (b - a).length_squared().max(1.0);
        at.distance(a.lerp(b, along.clamp(0.0, 1.0)))
    });
    stretches.fold(f32::MAX, f32::min)
}

/// Is this house's fire going: a meal, or somebody up in a cold house.
fn fire_lit(world: &World, members: &[PersonId]) -> bool {
    let cold = world.weather.temperature_c < 8.0;
    members.iter().any(|id| {
        let person = world.person(*id);
        person.place == Place::Home
            && (person.activity == Activity::Eating
                || (cold && person.activity != Activity::Sleeping))
    })
}

fn listen(
    timeline: Res<Timeline>,
    screen: Option<Res<Screen>>,
    settings: Res<Settings>,
    camera: Query<&Transform, With<MainCamera>>,
    people: Query<(&PersonMark, &Transform), Without<MainCamera>>,
    mut heard: ResMut<Heard>,
) {
    let (world, valley) = (timeline.world(), timeline.valley());
    let square = space::ground(valley, valley.square);
    let eye = camera
        .single()
        .copied()
        .unwrap_or_else(|_| Transform::from_translation(square + Vec3::Y * 10.0));
    let here = eye.translation;
    let height = (here.y - space::height(valley, here)).max(0.0);
    let river = river_distance(&valley.river, space::to_valley(valley, here));

    for list in &mut heard.workers {
        list.clear();
    }
    for (mark, at) in &people {
        let Some(person) = world.people.get(mark.0.index()) else {
            continue;
        };
        if person.activity == Activity::Working
            && let Some(trade) = trade(person.occupation)
            && at.translation.distance(here) < WORK_M
        {
            heard.workers[trade].push(at.translation);
        }
    }

    let residents = world.residents.iter().map(|id| world.person(*id));
    let people_out = residents
        .filter(|p| p.activity != Activity::Sleeping && p.place != Place::Home)
        .count() as u32;
    let hearth_m = world
        .resident_households()
        .filter(|h| fire_lit(world, &h.members))
        .filter_map(|h| valley.homes.get(h.plot? as usize))
        .map(|home| space::ground(valley, *home).distance(here))
        .min_by(f32::total_cmp);

    let date = timeline.date();
    heard.eye = eye;
    heard.ears = Some(Ears {
        land: world.homeland,
        month: date.month,
        hour: date.hour,
        rain_um_h: world.weather.rain_um_h,
        temperature_c: world.weather.temperature_c,
        cloud: world.weather.cloud,
        regime: world.weather.regime,
        river_level_mm: world.hydrology.river_level_mm,
        river_m: river.hypot(height),
        square_m: square.distance(here),
        height_m: height,
        people_out,
        workers: heard.workers.each_ref().map(|list| list.len() as u32),
        hearth_m,
        speed: timeline.speed(),
        screen: screen.map_or(Screen::Playing, |s| *s),
        nature: settings.gain(Voice::Nature),
        village: settings.gain(Voice::Village),
    });
}

fn beds(
    mut commands: Commands,
    time: Res<Time<Real>>,
    files: Res<Files>,
    heard: Res<Heard>,
    mut beds: Query<(&mut Bed, Option<&mut AudioSink>)>,
    mut started: Local<(usize, f32)>,
) {
    let dt = time.delta_secs().min(0.1);
    let (count, waited) = &mut *started;
    *waited += dt;
    if *count < Layer::ALL.len() && *waited >= *count as f32 * STAGGER_S {
        let layer = Layer::ALL[*count];
        commands.spawn((
            Bed { layer, level: 0.0 },
            AudioPlayer::new(files.get(layer.file())),
            PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0)),
        ));
        *count += 1;
    }
    let Some(ears) = &heard.ears else { return };
    let wanted = mix(ears);
    let step = 1.0 - (-dt / GLIDE_S).exp();
    for (mut bed, sink) in &mut beds {
        bed.level += (wanted.bed(bed.layer) - bed.level) * step;
        if let Some(mut sink) = sink {
            sink.set_volume(Volume::Linear(bed.level));
        }
    }
}

/// Where to put a sound so that it is heard from `towards`, in the camera's own
/// frame: left and right are told, near and far are not.
fn ear_place(towards: Vec3) -> Transform {
    Transform::from_translation(towards.normalize_or(Vec3::NEG_Z) * 4.0)
}

fn singles(
    mut commands: Commands,
    time: Res<Time<Real>>,
    files: Res<Files>,
    heard: Res<Heard>,
    sounding: Query<&Passing>,
    mut dice: Local<Dice>,
) {
    let Some(ears) = &heard.ears else { return };
    let wanted = mix(ears);
    let dt = time.delta_secs().min(0.1);
    for single in Single::ALL {
        let often = wanted.single(single);
        if dice.unit() >= often.per_minute / 60.0 * dt
            || sounding.iter().any(|p| p.single == Some(single))
        {
            continue;
        }
        let takes = single.files();
        let (file, length) = takes[dice.below(takes.len())];
        let (towards, far) = match single.trade() {
            Some(trade) => {
                let at = &heard.workers[trade];
                let Some(worker) = at.get(dice.below(at.len())) else {
                    continue;
                };
                let from_eye = *worker - heard.eye.translation;
                let towards = heard.eye.rotation.inverse() * from_eye;
                (towards, 1.0 / (1.0 + from_eye.length() / 150.0))
            }
            None => {
                let angle = dice.unit() * std::f32::consts::TAU;
                (Vec3::new(angle.cos(), 0.0, angle.sin()), 1.0)
            }
        };
        let place = ear_place(towards);
        let pitch = 0.96 + 0.08 * dice.unit();
        commands.spawn((
            Passing {
                left: length / pitch + 0.5,
                single: Some(single),
            },
            AudioPlayer::new(files.get(file)),
            PlaybackSettings::ONCE
                .with_volume(Volume::Linear(often.level * far))
                .with_speed(pitch)
                .with_spatial(true)
                .with_spatial_scale(SpatialScale::new(EAR_SCALE)),
            place,
            GlobalTransform::from(place),
        ));
    }
}

#[derive(Default)]
struct Programme {
    /// Seconds of play until the next piece.
    wait: Option<f32>,
    title_heard: bool,
}

fn music(
    mut commands: Commands,
    time: Res<Time<Real>>,
    files: Res<Files>,
    settings: Res<Settings>,
    screen: Option<Res<Screen>>,
    mut playing: Query<Option<&mut AudioSink>, With<Music>>,
    mut programme: Local<Programme>,
    mut dice: Local<Dice>,
) {
    let gain = settings.gain(Voice::Music);
    let mut silent = true;
    for sink in &mut playing {
        silent = false;
        if let Some(mut sink) = sink {
            sink.set_volume(Volume::Linear(gain));
        }
    }
    let title = screen.as_deref() == Some(&Screen::Title);
    let mut wait = programme
        .wait
        .unwrap_or_else(|| BETWEEN_PIECES.0 + dice.unit() * BETWEEN_PIECES.1);
    let mut piece = None;
    if title {
        if !programme.title_heard && silent {
            piece = Some(MUSIC[0]);
        }
    } else {
        programme.title_heard = false;
        wait -= time.delta_secs().min(0.1);
        if wait <= 0.0 && silent {
            piece = Some(MUSIC[dice.below(MUSIC.len())]);
        }
    }
    if let Some((file, length)) = piece {
        programme.title_heard = title;
        wait = BETWEEN_PIECES.0 + dice.unit() * BETWEEN_PIECES.1;
        commands.spawn((
            Music,
            Passing {
                left: length + 0.5,
                single: None,
            },
            AudioPlayer::new(files.get(file)),
            PlaybackSettings::ONCE.with_volume(Volume::Linear(gain)),
        ));
    }
    programme.wait = Some(wait);
}

/// How much of the shown land's history has been looked through for commands.
#[derive(Resource, Default)]
struct Told(Option<(u32, usize, Option<EventId>)>);

/// A swell for a command given, a notice for something that went wrong.
fn notice(
    timeline: Res<Timeline>,
    worlds: Option<Res<Worlds>>,
    mut told: ResMut<Told>,
    mut cues: MessageWriter<Cue>,
    mut failing: Local<bool>,
) {
    let events = &timeline.world().events;
    let visit = timeline.visit();
    let last = events.iter().next_back().map(|e| e.id);
    if let Some((seen_visit, seen, seen_last)) = told.0
        && seen_visit == visit
        && seen <= events.len()
        && seen_last != last
        && events
            .iter()
            .skip(seen)
            .any(|e| matches!(e.kind, EventKind::Command(_)))
    {
        cues.write(Cue::Command);
    }
    told.0 = Some((visit, events.len(), last));

    let failed = worlds.is_some_and(|w| w.failure.is_some());
    if failed && !*failing {
        cues.write(Cue::Notice);
    }
    *failing = failed;
}

/// Claps on their way.
#[derive(Resource, Default)]
struct Coming(Vec<Thunder>);

/// Thunder of the land just left is not heard in the next.
fn hush(mut coming: ResMut<Coming>, mut wanted: ResMut<Messages<Thunder>>) {
    coming.0.clear();
    wanted.clear();
}

/// Play the claps as their time comes.
fn claps(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut wanted: MessageReader<Thunder>,
    mut coming: ResMut<Coming>,
    mut dice: Local<Dice>,
    files: Res<Files>,
    settings: Res<Settings>,
) {
    coming.0.extend(wanted.read().copied());
    let dt = time.delta_secs().min(0.1);
    coming.0.retain_mut(|clap| {
        clap.after_s -= dt;
        if clap.after_s > 0.0 {
            return true;
        }
        let takes = Single::Thunder.files();
        let (file, length) = takes[dice.below(takes.len())];
        commands.spawn((
            Passing {
                left: length + 0.5,
                single: None,
            },
            AudioPlayer::new(files.get(file)),
            PlaybackSettings::ONCE
                .with_volume(Volume::Linear(clap.loud * settings.gain(Voice::Nature))),
        ));
        false
    });
}

fn cues(
    mut commands: Commands,
    mut wanted: MessageReader<Cue>,
    files: Res<Files>,
    settings: Res<Settings>,
) {
    let mut played = [false; Cue::ALL.len()];
    for cue in wanted.read() {
        // Several of a kind in one frame are one.
        if std::mem::replace(&mut played[*cue as usize], true) {
            continue;
        }
        let (file, length) = cue.file();
        commands.spawn((
            Passing {
                left: length + 0.3,
                single: None,
            },
            AudioPlayer::new(files.get(file)),
            PlaybackSettings::ONCE.with_volume(Volume::Linear(settings.gain(Voice::Panels))),
        ));
    }
}

fn let_go(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut passing: Query<(Entity, &mut Passing)>,
) {
    for (entity, mut sound) in &mut passing {
        sound.left -= time.delta_secs();
        if sound.left <= 0.0 {
            commands.entity(entity).despawn();
        }
    }
}

fn click(_: On<Activate>, mut cues: MessageWriter<Cue>) {
    cues.write(Cue::Click);
}

/// An unattended run plays nothing.
fn audible(capture: Option<Res<Capture>>) -> bool {
    capture.is_none_or(|c| c.frames.is_none())
}

pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Cue>()
            .add_message::<Thunder>()
            .init_resource::<Heard>()
            .init_resource::<Told>()
            .init_resource::<Coming>()
            .add_observer(click)
            // Another world's history is not news.
            .add_systems(Leave, (hush, |mut told: ResMut<Told>| told.0 = None))
            .add_systems(Startup, load.run_if(audible))
            .add_systems(
                Update,
                (listen, notice, (beds, singles, music, cues, claps, let_go))
                    .chain()
                    .in_set(Phase::Show)
                    .run_if(audible.and_then(resource_exists::<Files>)),
            );
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;
    use kepler_sim::{Command, Sim};

    use super::*;

    fn folder() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/sounds")
    }

    #[test]
    fn sound_every_name_is_a_file_and_every_file_is_named() {
        let named: BTreeSet<String> = Files::names().map(|n| format!("{n}.ogg")).collect();
        assert_eq!(named.len(), Files::names().count(), "a name twice");
        let there: BTreeSet<String> = std::fs::read_dir(folder())
            .expect("the folder of sounds")
            .filter_map(|f| f.ok()?.file_name().into_string().ok())
            .collect();
        assert_eq!(named, there);
    }

    /// The plugin over a valley, with assets but no audio at all.
    fn app(unattended: bool) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<AudioSource>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )))
            .insert_resource(Capture {
                frames: unattended.then_some(9),
                shot: None,
            })
            .init_resource::<Settings>()
            .insert_resource(Screen::Title)
            .add_plugins(SoundPlugin);
        crate::bridge::install(&mut app, Sim::new(1), 1);
        app
    }

    fn count<T: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&T>().iter(world).count()
    }

    #[test]
    fn sound_runs_without_a_device() {
        let mut app = app(false);
        for _ in 0..200 {
            app.update();
        }
        assert_eq!(count::<Bed>(&mut app), Layer::ALL.len());
        assert_eq!(count::<Music>(&mut app), 1, "the title piece, once");
        let world = app.world_mut();
        let wind: f32 = world
            .query::<&Bed>()
            .iter(world)
            .filter(|b| b.layer == Layer::WindOpen)
            .map(|b| b.level)
            .sum();
        assert!(wind > 0.0, "the levels glide up");

        app.insert_resource(Screen::Playing);
        for _ in 0..400 {
            app.update();
        }
        assert_eq!(count::<Music>(&mut app), 0, "it ends, and no other soon");
        assert!(count::<Passing>(&mut app) < 8, "singles are let go");
    }

    #[test]
    fn sound_thunder_on_its_way_stays_in_the_land_left() {
        let mut app = app(false);
        let clap = Thunder {
            after_s: 5.0,
            loud: 1.0,
        };
        app.world_mut().write_message(clap);
        app.update();
        assert_eq!(app.world().resource::<Coming>().0.len(), 1);
        // And one more, not yet read.
        app.world_mut().write_message(clap);
        app.world_mut().run_schedule(Leave);
        app.update();
        assert!(app.world().resource::<Coming>().0.is_empty());
    }

    #[test]
    fn sound_answers_a_command_and_a_click() {
        let mut app = app(false);
        app.insert_resource(Screen::Paused);
        app.update();
        app.update();
        assert_eq!(count::<Passing>(&mut app), 0, "old history is not news");

        app.world_mut()
            .resource_mut::<Timeline>()
            .command(Command::Drought { years: 1 });
        app.update();
        assert_eq!(count::<Passing>(&mut app), 1);

        let entity = app.world_mut().spawn_empty().id();
        app.world_mut().trigger(Activate { entity });
        app.update();
        assert_eq!(count::<Passing>(&mut app), 2);
    }

    #[test]
    fn sound_an_unattended_run_plays_nothing() {
        let mut app = app(true);
        for _ in 0..50 {
            app.update();
        }
        assert_eq!(count::<AudioPlayer>(&mut app), 0);
    }
}
