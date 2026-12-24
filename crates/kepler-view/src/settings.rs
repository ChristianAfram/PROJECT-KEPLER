//! What the player prefers, kept in a text file in [`notebook::home`]. An
//! unattended run neither reads nor writes it, so its pictures stay comparable.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::ui::UiScale;
use bevy::window::{MonitorSelection, PresentMode, PrimaryWindow, WindowMode};

use crate::keys::{Act, Keys, key_called, key_name};
use crate::notebook::{self, Lines};
use crate::quality::{Quality, Setting};

/// A group of sounds with its own volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Voice {
    All,
    /// Wind, rain, river, birds, insects.
    Nature,
    /// People, work, fire, footsteps.
    Village,
    Music,
    /// Clicks and notices.
    Panels,
}

impl Voice {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Nature,
        Self::Village,
        Self::Music,
        Self::Panels,
    ];

    pub fn words(self) -> &'static str {
        match self {
            Self::All => "Everything",
            Self::Nature => "Nature",
            Self::Village => "Village",
            Self::Music => "Music",
            Self::Panels => "Interface",
        }
    }
}

#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Settings {
    /// Percent, in the order of [`Voice::ALL`].
    volumes: [u8; 5],
    /// `None` leaves it to the governor.
    pub quality: Option<Quality>,
    pub fullscreen: bool,
    pub vsync: bool,
    /// Size of the interface, percent.
    pub scale: u8,
    /// Less motion that is only for looks.
    pub calm: bool,
    /// Hints for a first world.
    pub hints: bool,
    /// Real minutes between saves of the played world.
    pub autosave_min: u8,
}

pub const SCALES: (u8, u8) = (80, 160);
pub const AUTOSAVES: (u8, u8) = (1, 30);

impl Default for Settings {
    fn default() -> Self {
        Self {
            volumes: [80, 80, 80, 50, 60],
            quality: None,
            fullscreen: false,
            vsync: true,
            scale: 100,
            calm: false,
            hints: true,
            autosave_min: 5,
        }
    }
}

impl Settings {
    pub fn volume(&self, voice: Voice) -> u8 {
        self.volumes[voice as usize]
    }

    pub fn set_volume(&mut self, voice: Voice, percent: u8) {
        self.volumes[voice as usize] = percent.min(100);
    }

    /// How loud a group plays, 0 to 1, the whole's volume included. Squared,
    /// because half a slider should sound like half.
    pub fn gain(&self, voice: Voice) -> f32 {
        let part = |v| (f32::from(self.volume(v)) / 100.0).powi(2);
        match voice {
            Voice::All => part(Voice::All),
            other => part(Voice::All) * part(other),
        }
    }

    fn lines(&self, keys: &Keys) -> Lines {
        let mut lines = Lines::new();
        let mut put = |key: String, value: String| lines.insert(key, value);
        for voice in Voice::ALL {
            put(format!("volume.{voice:?}"), self.volume(voice).to_string());
        }
        let quality = self.quality.map_or("auto", Quality::name);
        put("quality".into(), quality.into());
        put("fullscreen".into(), self.fullscreen.to_string());
        put("vsync".into(), self.vsync.to_string());
        put("scale".into(), self.scale.to_string());
        put("calm".into(), self.calm.to_string());
        put("hints".into(), self.hints.to_string());
        put("autosave".into(), self.autosave_min.to_string());
        for act in Act::ALL {
            put(format!("key.{act:?}"), key_name(keys.of(*act)).into());
        }
        lines
    }

    fn from_lines(lines: &Lines) -> (Self, Keys) {
        fn get<T: std::str::FromStr>(lines: &Lines, key: &str, to: &mut T) {
            if let Some(value) = lines.get(key).and_then(|v| v.parse().ok()) {
                *to = value;
            }
        }
        let mut s = Self::default();
        for voice in Voice::ALL {
            let mut percent = s.volume(voice);
            get(lines, &format!("volume.{voice:?}"), &mut percent);
            s.set_volume(voice, percent);
        }
        s.quality = lines
            .get("quality")
            .and_then(|name| Quality::ALL.into_iter().find(|q| q.name() == name));
        get(lines, "fullscreen", &mut s.fullscreen);
        get(lines, "vsync", &mut s.vsync);
        get(lines, "scale", &mut s.scale);
        get(lines, "calm", &mut s.calm);
        get(lines, "hints", &mut s.hints);
        get(lines, "autosave", &mut s.autosave_min);
        s.scale = s.scale.clamp(SCALES.0, SCALES.1);
        s.autosave_min = s.autosave_min.clamp(AUTOSAVES.0, AUTOSAVES.1);

        // Two actions may have swapped keys, so the wanted ones are looked at
        // together; a list with a clash is not used at all.
        let mut keys = Keys::default();
        let wanted: Vec<_> = Act::ALL
            .iter()
            .map(|act| {
                let named = lines.get(&format!("key.{act:?}"));
                named.and_then(|n| key_called(n)).unwrap_or(act.usual())
            })
            .collect();
        keys.replace(wanted);
        (s, keys)
    }
}

/// Where the settings are kept; `None` in an unattended run.
#[derive(Resource, Clone, Debug, Default)]
pub struct SettingsFile(Option<PathBuf>);

/// Read the player's settings, or the usual ones for an unattended run.
pub fn install(app: &mut App, unattended: bool) {
    if unattended {
        app.init_resource::<Settings>().init_resource::<Keys>();
        return;
    }
    let path = notebook::home().join("settings.txt");
    let lines = notebook::read(&path).unwrap_or_default();
    let (settings, keys) = Settings::from_lines(&lines);
    app.insert_resource(settings)
        .insert_resource(keys)
        .insert_resource(SettingsFile(Some(path)));
}

fn keep(
    settings: Res<Settings>,
    keys: Res<Keys>,
    file: Res<SettingsFile>,
    mut last: Local<Option<(Settings, Keys)>>,
) {
    let Some(path) = &file.0 else { return };
    let now = (settings.clone(), keys.clone());
    let before = last.replace(now.clone());
    // What was just read need not be written.
    if before.is_none_or(|before| before == now) {
        return;
    }
    if let Err(why) = notebook::write(path, &settings.lines(&keys)) {
        warn!("the settings could not be kept: {why}");
    }
}

/// The window the interface is drawn for at 100 %, and the smallest space all
/// of it fits in at that size, logical pixels.
const DRAWN_FOR: Vec2 = Vec2::new(1536.0, 864.0);
const NEEDS: Vec2 = Vec2::new(1240.0, 690.0);

/// The interface grows with the window, as the picture does, and never beyond
/// the room there is: at any wish the panels stand clear of each other.
pub fn fitted(window: Vec2, wish: u8) -> f32 {
    let (grown, room) = growth(window);
    (grown * f32::from(wish) / 100.0).min(room)
}

/// What 100 % is in this window, and the largest there is room for.
fn growth(window: Vec2) -> (f32, f32) {
    let grown = (window / DRAWN_FOR).min_element().clamp(1.0, 2.5);
    (grown, (window / NEEDS).min_element().max(0.6))
}

/// The largest wish, in steps of ten, that this window has the room for.
pub fn most(window: Vec2) -> u8 {
    let (grown, room) = growth(window);
    let tens = (room / grown * 10.0 + 0.001).floor() as u8;
    (tens * 10).clamp(SCALES.0, SCALES.1)
}

fn fit(
    settings: Res<Settings>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut scale: ResMut<UiScale>,
) {
    let Ok(window) = windows.single() else { return };
    let wanted = fitted(window.size(), settings.scale);
    if scale.0 != wanted {
        scale.0 = wanted;
    }
}

/// Only what changed is touched, so that a command line choice stands until the
/// player makes another.
fn apply(
    settings: Res<Settings>,
    mut last: Local<Option<Settings>>,
    file: Res<SettingsFile>,
    mut quality: Option<ResMut<Setting>>,
    mut window: Query<&mut Window, With<PrimaryWindow>>,
) {
    let first = last.is_none();
    let before = last.replace(settings.clone()).unwrap_or_default();
    if first && file.0.is_none() {
        return;
    }
    if (settings.quality != before.quality)
        && let Some(quality) = &mut quality
    {
        // The key may have set it already.
        if (!quality.is_auto()).then(|| quality.level()) != settings.quality {
            **quality = Setting::new(settings.quality);
        }
    }
    let Ok(mut window) = window.single_mut() else {
        return;
    };
    if settings.fullscreen != before.fullscreen {
        window.mode = if settings.fullscreen {
            WindowMode::BorderlessFullscreen(MonitorSelection::Current)
        } else {
            WindowMode::Windowed
        };
    }
    if settings.vsync != before.vsync {
        window.present_mode = if settings.vsync {
            PresentMode::AutoVsync
        } else {
            PresentMode::AutoNoVsync
        };
    }
}

pub struct SettingsPlugin;

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Settings>()
            .init_resource::<Keys>()
            .init_resource::<SettingsFile>()
            .init_resource::<UiScale>()
            .add_systems(
                Last,
                (apply.run_if(resource_changed::<Settings>), keep, fit),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_the_file_and_a_mangled_one() {
        let mut s = Settings::default();
        s.set_volume(Voice::Music, 7);
        (s.quality, s.scale, s.calm) = (Some(Quality::High), 130, true);
        let mut keys = Keys::default();
        keys.give(Act::Map, KeyCode::KeyN).unwrap();
        let (back, back_keys) = Settings::from_lines(&s.lines(&keys));
        assert_eq!((back, back_keys), (s.clone(), keys.clone()));

        let mut lines = s.lines(&keys);
        lines.insert("scale".into(), "9000".into());
        lines.insert("volume.All".into(), "250".into());
        lines.insert("key.Map".into(), "W".into()); // Forward has it
        let (back, back_keys) = Settings::from_lines(&lines);
        assert_eq!(back.scale, 100, "not a number of this kind");
        assert_eq!(back.volume(Voice::All), 100);
        assert_eq!(back_keys, Keys::default());
        assert_eq!(Settings::from_lines(&Lines::new()).0, Settings::default());
    }

    #[test]
    fn the_interface_fits_every_window() {
        for (w, h) in [
            (1024, 600),
            (1280, 720),
            (1920, 1080),
            (2560, 1080),
            (3840, 2160),
        ] {
            let window = Vec2::new(w as f32, h as f32);
            for wish in (SCALES.0..=SCALES.1).step_by(10) {
                let scale = fitted(window, wish);
                assert!((window / scale).cmpge(NEEDS - 0.01).all() || scale == 0.6);
            }
            // Every step up to the largest offered makes a difference.
            for wish in (SCALES.0 + 10..=most(window)).step_by(10) {
                assert!(fitted(window, wish) > fitted(window, wish - 10));
            }
        }
        assert_eq!(fitted(DRAWN_FOR, 100), 1.0);
        assert_eq!(fitted(Vec2::new(1920.0, 1080.0), 100), 1.25);
        assert!(fitted(Vec2::new(1920.0, 1080.0), 80) < 1.01);
    }

    #[test]
    fn the_whole_volume_silences_every_group() {
        let mut s = Settings::default();
        s.set_volume(Voice::All, 0);
        assert!(Voice::ALL.iter().all(|v| s.gain(*v) == 0.0));
    }
}
