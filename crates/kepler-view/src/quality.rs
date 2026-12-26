//! How much the picture costs: four levels and a governor that picks one from
//! measured frame times. F5 cycles automatic and the four, F2 for a land by itself.
//! Ultra is for whoever asks for it: the governor stops at high.
//!
//! [`Quality::levers`] is the one table of what a level sets; the camera, the
//! sky and the grass read it from [`Setting`]. Nothing here touches the sim.
//!
//! The governor ([`Governor`]) judges windows of real frame times. With vsync a
//! frame never takes less than the screen's period, so room to go up shows only
//! in the GPU's own time: the sum of the timed render passes, where the card
//! can stamp them. Without it a level up is merely tried, rarely.

use bevy::diagnostic::{Diagnostic, DiagnosticsStore};
use bevy::pbr::ScreenSpaceAmbientOcclusionQualityLevel as Occlusion;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::window::PrimaryWindow;

use crate::bridge::{Phase, Timeline};
use crate::capture::Capture;
use crate::keys::{Act, Acts};
use crate::light::Reach;
use crate::moving::{Leave, Moving, Travel};
use crate::scans::Scans;
use crate::settings::Settings;
use crate::ui::{label, panel, theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Quality {
    Low,
    Medium,
    High,
    Ultra,
}

/// Everything a level sets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Levers {
    /// Raymarch steps through the cloud layer, and from each towards the sun.
    pub cloud_steps: u32,
    pub light_steps: u32,
    pub contact_shadows: bool,
    pub ssao: Option<Occlusion>,
    /// Texels along the side of one shadow cascade.
    pub shadow_map: usize,
    pub cascades: usize,
    /// Probes of bounced light along a side of the fine and the wide grid.
    pub bounce: Reach,
    /// Whether the exposure follows what is in the picture.
    pub adapts: bool,
    /// Steps of a ray that looks for what wet ground mirrors; 0 is sky only.
    pub mirror_steps: u32,
    /// Steps through air that may hold sun shafts; 0 is none.
    pub shaft_steps: u32,
    /// Whether the lens blurs what is out of focus close by.
    pub lens: bool,
    /// Share of the full reach of the grass tiers.
    pub grass_reach: f32,
}

/// Low, medium, high, ultra. Ultra is the full picture whatever it costs, never
/// chosen but by hand.
const TABLE: [Levers; 4] = [
    Levers {
        cloud_steps: 12,
        light_steps: 2,
        contact_shadows: false,
        ssao: None,
        shadow_map: 1024,
        cascades: 2,
        bounce: Reach { fine: 0, wide: 48 },
        adapts: false,
        mirror_steps: 0,
        shaft_steps: 0,
        lens: false,
        grass_reach: 0.7,
    },
    Levers {
        cloud_steps: 18,
        light_steps: 3,
        contact_shadows: false,
        ssao: Some(Occlusion::Medium),
        shadow_map: 2048,
        cascades: 3,
        bounce: Reach { fine: 48, wide: 48 },
        adapts: true,
        mirror_steps: 12,
        shaft_steps: 0,
        lens: false,
        grass_reach: 0.85,
    },
    Levers {
        cloud_steps: 24,
        light_steps: 3,
        contact_shadows: true,
        ssao: Some(Occlusion::Medium),
        shadow_map: 2048,
        cascades: 4,
        bounce: Reach { fine: 64, wide: 64 },
        adapts: true,
        mirror_steps: 16,
        shaft_steps: 16,
        lens: true,
        grass_reach: 1.0,
    },
    Levers {
        cloud_steps: 32,
        light_steps: 4,
        contact_shadows: true,
        ssao: Some(Occlusion::High),
        shadow_map: 2048,
        cascades: 4,
        bounce: Reach { fine: 96, wide: 64 },
        adapts: true,
        mirror_steps: 28,
        shaft_steps: 40,
        lens: true,
        grass_reach: 1.0,
    },
];

impl Quality {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Ultra];

    pub fn levers(self) -> Levers {
        TABLE[self as usize]
    }

    pub fn name(self) -> &'static str {
        ["low", "medium", "high", "ultra"][self as usize]
    }

    fn lower(self) -> Option<Self> {
        (self as usize).checked_sub(1).map(|i| Self::ALL[i])
    }

    fn higher(self) -> Option<Self> {
        Self::ALL.get(self as usize + 1).copied()
    }
}

/// The level in use, and whether the governor chooses it.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting {
    level: Quality,
    auto: bool,
    /// Level changes since the start.
    changes: u32,
}

/// Where the governor begins, and the highest it goes.
const FIRST: Quality = Quality::High;

impl Default for Setting {
    fn default() -> Self {
        Self::new(None)
    }
}

impl Setting {
    /// A fixed level, or `None` for automatic.
    pub fn new(fixed: Option<Quality>) -> Self {
        Self {
            level: fixed.unwrap_or(FIRST),
            auto: fixed.is_none(),
            changes: 0,
        }
    }

    pub fn level(self) -> Quality {
        self.level
    }

    pub fn is_auto(self) -> bool {
        self.auto
    }

    pub fn levers(self) -> Levers {
        self.level.levers()
    }

    fn set_level(&mut self, level: Quality) {
        self.changes += u32::from(level != self.level);
        self.level = level;
    }

    /// The next choice of the key: automatic, then each level from the lowest.
    fn cycle(&mut self) {
        if self.auto {
            self.auto = false;
            self.set_level(Quality::Low);
        } else if let Some(higher) = self.level.higher() {
            self.set_level(higher);
        } else {
            self.auto = true;
            self.set_level(FIRST);
        }
    }

    fn words(self) -> String {
        if self.auto {
            format!("automatic ({})", self.level.name())
        } else {
            self.level.name().into()
        }
    }
}

/// A window is judged when it holds this long and this many frames.
const WINDOW_S: f32 = 2.0;
const WINDOW_FRAMES: usize = 8;
/// The share of a window's frames that must be within the judged time.
const PERCENTILE: usize = 95;
/// Slower than this misses 60 fps by more than the jitter of vsync.
const SLOW_MS: f32 = 18.0;
/// Within this the level holds 60 fps.
const STEADY_MS: f32 = 17.5;
/// Under this there is time to spare for the next level.
const ROOM_MS: f32 = 10.5;
/// Frames ignored for this long after the start and after a level change, while
/// pipelines compile and the grass is rebuilt.
const START_GRACE_S: f32 = 5.0;
const CHANGE_GRACE_S: f32 = 4.0;
/// And after a time skip or a window coming back.
const HITCH_GRACE_S: f32 = 1.0;
/// Steady this long before going up; doubled after each attempt that failed.
const UP_WAIT_S: f32 = 8.0;
const UP_WAIT_MOST_S: f32 = 960.0;
/// A level reached by going up that falls within this has failed.
const PROBATION_S: f32 = 120.0;
/// Without GPU times a try is a guess, so it is this many times rarer.
const BLIND_PATIENCE: f32 = 5.0;

/// The judged time of a window: `PERCENTILE` of the samples are within it.
fn percentile(samples: &mut [f32]) -> Option<f32> {
    samples.sort_by(f32::total_cmp);
    let at = samples.len().checked_sub(1)? * PERCENTILE / 100;
    samples.get(at).copied()
}

/// What a closed window measured, milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Verdict {
    pub frame_ms: f32,
    pub gpu_ms: Option<f32>,
}

/// Decides when to change level. Knows nothing of Bevy.
#[derive(Debug)]
pub struct Governor {
    frames: Vec<f32>,
    gpu: Vec<f32>,
    window_s: f32,
    ignore_s: f32,
    /// How long the level has held without a reason against going up.
    calm_s: f32,
    up_wait_s: f32,
    /// Time since the last step up, while it is on probation.
    since_up_s: Option<f32>,
    pub last: Option<Verdict>,
}

impl Default for Governor {
    fn default() -> Self {
        Self {
            frames: Vec::new(),
            gpu: Vec::new(),
            window_s: 0.0,
            ignore_s: START_GRACE_S,
            calm_s: 0.0,
            up_wait_s: UP_WAIT_S,
            since_up_s: None,
            last: None,
        }
    }
}

impl Governor {
    /// Ignore the frames of the next `seconds` and start a new window.
    pub fn settle(&mut self, seconds: f32) {
        self.ignore_s = self.ignore_s.max(seconds);
        self.frames.clear();
        self.gpu.clear();
        self.window_s = 0.0;
    }

    /// One frame of real time at `level`, with the GPU's time if one has
    /// arrived. Returns the level to change to.
    pub fn frame(&mut self, level: Quality, frame_ms: f32, gpu_ms: Option<f32>) -> Option<Quality> {
        let seconds = frame_ms / 1000.0;
        if self.ignore_s > 0.0 {
            self.ignore_s -= seconds;
            return None;
        }
        self.frames.push(frame_ms);
        self.gpu.extend(gpu_ms);
        self.window_s += seconds;
        if self.window_s < WINDOW_S || self.frames.len() < WINDOW_FRAMES {
            return None;
        }
        // Times from a few frames only would not stand for the window.
        let timed = self.gpu.len() * 2 >= self.frames.len();
        let verdict = Verdict {
            frame_ms: percentile(&mut self.frames)?,
            gpu_ms: percentile(&mut self.gpu).filter(|_| timed),
        };
        let span = self.window_s;
        self.last = Some(verdict);
        self.frames.clear();
        self.gpu.clear();
        self.window_s = 0.0;
        self.judge(level, verdict, span)
    }

    fn judge(&mut self, level: Quality, seen: Verdict, span: f32) -> Option<Quality> {
        if let Some(since) = &mut self.since_up_s {
            *since += span;
            if *since > PROBATION_S {
                self.since_up_s = None;
                self.up_wait_s = UP_WAIT_S;
            }
        }
        if seen.frame_ms > SLOW_MS {
            self.calm_s = 0.0;
            let lower = level.lower()?;
            if self.since_up_s.take().is_some() {
                self.up_wait_s = (self.up_wait_s * 2.0).min(UP_WAIT_MOST_S);
            }
            self.settle(CHANGE_GRACE_S);
            return Some(lower);
        }
        let room = seen.gpu_ms.unwrap_or(seen.frame_ms) < ROOM_MS;
        // A busy GPU rules a step up out; an unknown one only makes it rarer.
        if seen.frame_ms > STEADY_MS || (!room && seen.gpu_ms.is_some()) {
            self.calm_s = 0.0;
            return None;
        }
        self.calm_s += span;
        let patience = if room { 1.0 } else { BLIND_PATIENCE };
        if self.calm_s < self.up_wait_s * patience {
            return None;
        }
        let higher = level.higher().filter(|up| *up <= FIRST)?;
        self.calm_s = 0.0;
        self.since_up_s = Some(0.0);
        self.settle(CHANGE_GRACE_S);
        Some(higher)
    }
}

/// The GPU's time for a frame: the outermost timed passes of the newest batch of
/// render diagnostics, if it is newer than `seen`.
fn gpu_ms(store: &DiagnosticsStore, seen: &mut Option<Instant>) -> Option<f32> {
    let passes = || {
        store.iter().filter_map(|d: &Diagnostic| {
            let mut parts = d.path().as_str().split('/');
            let outermost = parts.next() == Some("render")
                && parts.next().is_some()
                && parts.next() == Some("elapsed_gpu")
                && parts.next().is_none();
            d.measurement().filter(|_| outermost)
        })
    };
    let newest = passes().map(|m| m.time).max()?;
    if seen.is_some_and(|at| at >= newest) {
        return None;
    }
    *seen = Some(newest);
    let total: f64 = passes().filter(|m| m.time == newest).map(|m| m.value).sum();
    Some(total as f32)
}

/// The render passes that cost the GPU most, averaged over the last frames.
fn costliest(store: &DiagnosticsStore) -> String {
    let mut passes: Vec<(f64, &str)> = store
        .iter()
        .filter_map(|d| {
            let pass = d.path().as_str().strip_prefix("render/")?;
            Some((d.average()?, pass.strip_suffix("/elapsed_gpu")?))
        })
        .collect();
    passes.sort_by(|a, b| b.0.total_cmp(&a.0));
    let lines = passes.iter().take(12);
    lines
        .map(|(ms, pass)| format!("\n  {ms:9.2} ms  {pass}"))
        .collect()
}

#[derive(Resource, Default)]
struct Watch {
    governor: Governor,
    /// Sim time of the last frame, to notice skips.
    tick: i64,
    gpu_seen: Option<Instant>,
    /// Frames since every scan loaded, as `capture` counts them.
    frames: u32,
    /// Whether the window has had the focus: without a window manager it never
    /// does, and that is not being away.
    focused: bool,
}

/// Sim minutes beyond what the speed accounts for that make a skip.
const SKIP_SLACK: f64 = 5.0;

fn govern(
    time: Res<Time<Real>>,
    timeline: Res<Timeline>,
    plan: Res<Capture>,
    scans: Res<Scans>,
    server: Res<AssetServer>,
    store: Option<Res<DiagnosticsStore>>,
    window: Query<&Window, With<PrimaryWindow>>,
    moving: Option<Res<Moving>>,
    travel: Option<Res<Travel>>,
    mut watch: ResMut<Watch>,
    mut setting: ResMut<Setting>,
) {
    let tick = timeline.world().tick;
    let ran = (tick - std::mem::replace(&mut watch.tick, tick)) as f64;
    // Loading is not the game.
    let veiled = moving.zip(travel).is_some_and(|(m, t)| !m.settled(&t));
    if veiled || !matches!(scans.loaded(&server), Ok(true)) {
        return;
    }
    watch.frames += 1;
    let gpu = store.as_ref().and_then(|s| gpu_ms(s, &mut watch.gpu_seen));
    let ended = plan.frames == Some(watch.frames);
    // The frames after a picture was asked for are the picture's, not the game's.
    let capturing = plan.frames.is_some_and(|last| watch.frames > last);
    let skipped = ran > time.delta_secs_f64() * f64::from(timeline.speed()) + SKIP_SLACK;
    let focused = window.single().is_ok_and(|w| w.focused);
    watch.focused |= focused;
    let away = watch.focused && !focused;
    if skipped || away {
        watch.governor.settle(HITCH_GRACE_S);
    } else if setting.auto && !capturing {
        let level = setting.level;
        if let Some(next) = watch.governor.frame(level, time.delta_secs() * 1000.0, gpu) {
            if let Some(seen) = watch.governor.last {
                let gpu = seen
                    .gpu_ms
                    .map_or("unknown".into(), |ms| format!("{ms:.1} ms"));
                info!(
                    "quality {} -> {} at frame {}: 95 % of frames within {:.1} ms, GPU {gpu}",
                    level.name(),
                    next.name(),
                    watch.frames,
                    seen.frame_ms,
                );
            }
            setting.set_level(next);
        }
    }
    if ended {
        let seen = watch.governor.last.map_or(String::new(), |seen| {
            format!("; last window 95 % within {:.1} ms", seen.frame_ms)
        });
        info!(
            "quality ended on {}, changed {} times{seen}",
            setting.words(),
            setting.changes
        );
        if let Some(store) = store {
            info!("costliest passes on the GPU:{}", costliest(&store));
        }
    }
}

/// Seconds the level stays on screen after the key.
const SHOWN_S: f64 = 2.0;

/// The panel that names the level, and until when it shows.
#[derive(Component, Default)]
struct Notice {
    until: f64,
}

#[derive(Component)]
struct NoticeText;

fn spawn_notice(mut commands: Commands) {
    commands.spawn((
        Notice::default(),
        Node {
            position_type: PositionType::Absolute,
            top: px(66),
            width: percent(100),
            justify_content: JustifyContent::Center,
            display: Display::None,
            ..default()
        },
        Pickable::IGNORE,
        children![(
            panel(),
            children![(NoticeText, label("", theme::TITLE, theme::INK))]
        )],
    ));
}

fn choose(
    acts: Acts,
    time: Res<Time<Real>>,
    mut setting: ResMut<Setting>,
    mut watch: ResMut<Watch>,
    settings: Option<ResMut<Settings>>,
    mut notice: Single<&mut Notice>,
    mut text: Single<&mut Text, With<NoticeText>>,
) {
    if !acts.just(Act::Quality) {
        return;
    }
    setting.cycle();
    if let Some(mut settings) = settings {
        settings.quality = (!setting.is_auto()).then(|| setting.level());
    }
    watch.governor = Governor::default();
    notice.until = time.elapsed_secs_f64() + SHOWN_S;
    text.0 = format!("Quality: {}", setting.words());
    info!("{}", text.0);
}

fn show_notice(time: Res<Time<Real>>, mut notices: Query<(&Notice, &mut Node)>) {
    for (notice, mut node) in &mut notices {
        let display = if time.elapsed_secs_f64() < notice.until {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

pub struct QualityPlugin;

impl Plugin for QualityPlugin {
    fn build(&self, app: &mut App) {
        // For the GPU's time per pass, where the card can tell.
        if !app.is_plugin_added::<RenderDiagnosticsPlugin>() {
            app.add_plugins(RenderDiagnosticsPlugin);
        }
        app.init_resource::<Setting>()
            .init_resource::<Watch>()
            // Moving house is a hitch like any other.
            .add_systems(Leave, |mut watch: ResMut<Watch>| {
                watch.governor.settle(HITCH_GRACE_S);
            })
            .add_systems(Startup, spawn_notice)
            .add_systems(
                Update,
                (choose.in_set(Phase::Input), show_notice.in_set(Phase::Show)),
            )
            .add_systems(Last, govern);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a machine shows at a level: the frame time and the GPU's, ms.
    type Machine = fn(Quality) -> (f32, Option<f32>);

    /// Let the governor watch `machine` for `seconds`; the level it ends on and
    /// when it changed.
    fn run(
        governor: &mut Governor,
        mut level: Quality,
        seconds: f32,
        machine: Machine,
    ) -> (Quality, Vec<(f32, Quality)>) {
        let (mut at, mut changes) = (0.0, Vec::new());
        while at < seconds {
            let (frame, gpu) = machine(level);
            at += frame / 1000.0;
            if let Some(next) = governor.frame(level, frame, gpu) {
                level = next;
                changes.push((at, next));
            }
        }
        (level, changes)
    }

    #[test]
    fn a_fast_machine_climbs_to_the_top_and_stays() {
        let fast: Machine = |_| (16.7, Some(5.0));
        let (level, changes) = run(&mut Governor::default(), Quality::Medium, 600.0, fast);
        assert_eq!(level, Quality::High);
        assert_eq!(changes.len(), 1);
        // Without vsync the frame time alone shows the room.
        let unbound: Machine = |_| (6.0, None);
        let (level, changes) = run(&mut Governor::default(), Quality::Low, 600.0, unbound);
        assert_eq!((level, changes.len()), (Quality::High, 2));
    }

    #[test]
    fn ultra_is_never_chosen_by_the_governor() {
        let idle: Machine = |_| (4.0, Some(1.0));
        for from in [Quality::Low, Quality::Medium, Quality::High] {
            let (level, changes) = run(&mut Governor::default(), from, 7_200.0, idle);
            assert_eq!(level, Quality::High);
            assert!(changes.iter().all(|c| c.1 != Quality::Ultra));
        }
        assert_eq!(Setting::default().level(), Quality::High);
    }

    #[test]
    fn a_slow_machine_walks_down_to_low_and_stays() {
        let slow: Machine = |_| (40.0, Some(38.0));
        let (level, changes) = run(&mut Governor::default(), Quality::Ultra, 600.0, slow);
        assert_eq!(level, Quality::Low);
        assert_eq!(changes.len(), 3);
        assert!(changes[2].0 < 30.0, "{changes:?}");
        // Also when a frame takes whole seconds.
        let crawling: Machine = |_| (1_500.0, None);
        let (level, _) = run(&mut Governor::default(), Quality::High, 100.0, crawling);
        assert_eq!(level, Quality::Low);
    }

    #[test]
    fn one_spike_changes_nothing() {
        let mut governor = Governor::default();
        let steady: Machine = |_| (16.7, Some(12.0));
        run(&mut governor, Quality::High, 20.0, steady);
        assert_eq!(governor.frame(Quality::High, 900.0, Some(12.0)), None);
        let (level, changes) = run(&mut governor, Quality::High, 60.0, steady);
        assert_eq!((level, changes.len()), (Quality::High, 0));
    }

    #[test]
    fn the_first_seconds_are_not_judged() {
        let mut governor = Governor::default();
        for _ in 0..((START_GRACE_S * 10.0) as usize) {
            assert_eq!(governor.frame(Quality::High, 100.0, None), None);
        }
        assert_eq!(governor.last, None);
    }

    #[test]
    fn a_level_that_fails_is_tried_ever_more_rarely() {
        // High misses although Medium looks to have room to spare, and the same
        // with a card that cannot time its passes.
        let timed: Machine = |level| match level {
            Quality::High => (33.3, Some(20.0)),
            _ => (16.7, Some(9.0)),
        };
        let blind: Machine = |level| match level {
            Quality::High => (33.3, None),
            _ => (16.7, None),
        };
        for machine in [timed, blind] {
            let (_, changes) = run(&mut Governor::default(), Quality::Medium, 3_600.0, machine);
            let ups: Vec<f32> = changes
                .iter()
                .filter(|c| c.1 == Quality::High)
                .map(|c| c.0)
                .collect();
            assert!(ups.len() >= 2 && ups.len() <= 12, "{ups:?}");
            let gaps: Vec<f32> = ups.windows(2).map(|w| w[1] - w[0]).collect();
            // Longer each time, up to the longest wait, to within a window or so.
            assert!(gaps.windows(2).all(|g| g[1] > 0.95 * g[0]), "{gaps:?}");
        }
    }

    #[test]
    fn a_busy_card_is_not_asked_for_more() {
        let busy: Machine = |_| (16.7, Some(13.0));
        let (level, changes) = run(&mut Governor::default(), Quality::Medium, 3_600.0, busy);
        assert_eq!((level, changes.len()), (Quality::Medium, 0));
    }

    #[test]
    fn each_level_asks_no_less_than_the_one_below() {
        for pair in Quality::ALL.windows(2) {
            let (low, high) = (pair[0].levers(), pair[1].levers());
            assert_ne!(low, high);
            assert!(low.cloud_steps <= high.cloud_steps);
            assert!(low.light_steps <= high.light_steps && low.light_steps >= 1);
            assert!(low.contact_shadows <= high.contact_shadows);
            assert!(low.shadow_map <= high.shadow_map);
            assert!(low.cascades <= high.cascades);
            assert!(low.bounce.fine <= high.bounce.fine);
            assert!(low.bounce.wide <= high.bounce.wide);
            assert!(low.adapts <= high.adapts);
            assert!(low.mirror_steps <= high.mirror_steps);
            assert!(low.shaft_steps <= high.shaft_steps);
            assert!(low.lens <= high.lens);
            assert!(low.grass_reach <= high.grass_reach);
        }
    }

    #[test]
    fn the_key_goes_round_and_counts_the_changes() {
        let mut setting = Setting::default();
        let mut seen = Vec::new();
        for _ in 0..5 {
            setting.cycle();
            seen.push(setting.words());
        }
        assert_eq!(seen, ["low", "medium", "high", "ultra", "automatic (high)"]);
        assert_eq!(setting.changes, 5);
    }
}
