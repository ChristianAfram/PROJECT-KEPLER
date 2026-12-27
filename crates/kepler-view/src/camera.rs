//! Camera rig: orbits a point on the ground, from a doorstep to the whole valley.
//!
//! Drag with the right button to turn, with the middle one to move, wheel to
//! zoom towards the pointer; the keys are in [`crate::keys`]. The view has
//! weight: it is drawn to where the player wants it as by a damped spring, sinks
//! towards the horizon as it comes near, and climbs over ground and roofs.
//!
//! On arriving in a world the camera flies in from the fields, on changing land
//! for a shorter while. Whatever the player does ends the flight, and there is
//! none for those who asked for less motion or in unattended runs.

use bevy::anti_alias::contrast_adaptive_sharpening::ContrastAdaptiveSharpening;
use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::camera::Exposure;
use bevy::core_pipeline::prepass::NormalPrepass;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::light::ShadowFilteringMethod;
use bevy::pbr::{AtmosphereSettings, ContactShadows, ScreenSpaceAmbientOcclusion};
use bevy::post_process::bloom::Bloom;
use bevy::post_process::dof::DepthOfField;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use kepler_sim::valley::{SIZE_M, Valley};

use crate::bridge::{Phase, Timeline};
use crate::capture::Capture;
use crate::keys::{Act, Acts};
use crate::moving::{Leave, Moving, Travel};
use crate::quality::{Quality, Setting};
use crate::scans::Scans;
use crate::screen::Screen;
use crate::settings::Settings;
use crate::settlement::plan::Square;
use crate::space;
use crate::ui::PointerOnUi;
use crate::worn::{self, Worn};

pub mod outlook;

const NEAREST: f32 = 12.0;
const FARTHEST: f32 = 60_000.0;
/// Keep the eye this far above the ground, metres.
const CLEARANCE: f32 = 1.8;
/// The least steep and steepest look down, radians.
const PITCH: (f32, f32) = (0.035, 1.5);
/// The look down that suits a distance: metres, radians. Zooming follows it.
const REST: [(f32, f32); 7] = [
    (12.0, 0.075),
    (45.0, 0.10),
    (150.0, 0.125),
    (500.0, 0.30),
    (1_500.0, 0.42),
    (6_000.0, 0.34),
    (60_000.0, 0.45),
];
/// Vertical field of view, radians: a slightly long lens, as of a photograph.
pub const LENS: f32 = 0.65;
/// The eye looks this far above the ground at the focus, metres.
pub const LOOK_ABOVE: f32 = 1.5;
/// How firmly the view is drawn to its goal, 1/s: by the player's hand, and
/// when it goes somewhere by itself.
const FIRM: f32 = 15.0;
const SOFT: f32 = 4.5;
/// Seconds until a gentle move pulls with its full strength, so that it never
/// tugs at a view already under way.
const GATHERS_S: f32 = 0.6;
/// Seconds of the flight into another world, and into another land.
const WORLD_S: f32 = 5.0;
const LAND_S: f32 = 2.0;
/// And a breath before it sets off, for the land to stand still once.
const BREATH_S: f32 = 0.3;
/// Nothing under the pointer farther than this many times the distance is
/// zoomed in on.
const POINTED: f32 = 1.5;
/// How high the eye climbs over a house, and how far from its walls it starts.
const ROOF_M: f32 = 9.5;
const ROOF_EDGE_M: f32 = 4.0;
/// Nearer than this to what is looked at, the lens throws the rest a little out
/// of focus; it does so as a real one would, so beyond this no one could tell.
const FOCUS_M: f32 = 8.0;
const F_STOPS: f32 = 5.6;
/// The widest a point is blurred, pixels, and from where on all is equally far.
const BLUR_PX: f32 = 4.0;
const BLUR_FAR_M: f32 = 400.0;
/// Light bleeding about bright things, and how much the picture is sharpened.
const BLOOM: f32 = 0.06;
const SHARPEN: f32 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Ground point looked at; y is ignored.
    pub focus: Vec3,
    pub distance: f32,
    /// Radians; 0 looks north.
    pub yaw: f32,
    /// Radians below the horizon.
    pub pitch: f32,
}

impl View {
    /// Stands for the outlook that suits the land, see [`outlook::home`].
    pub const VILLAGE: Self = Self {
        focus: Vec3::ZERO,
        distance: 150.0,
        yaw: -0.9,
        pitch: 0.125,
    };
    pub const VALLEY: Self = Self {
        focus: Vec3::ZERO,
        distance: 9_000.0,
        yaw: -0.9,
        pitch: 0.27,
    };

    /// From an eye at a height above the ground of `focus`.
    pub fn from_eye(eye: Vec3, focus: Vec3, height: f32) -> Self {
        let back = (eye - focus).with_y(height - LOOK_ABOVE);
        let distance = back.length().max(1.0);
        Self {
            focus,
            distance,
            yaw: back.x.atan2(back.z),
            pitch: (back.y / distance).asin(),
        }
    }

    fn turn(&self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.yaw, -self.pitch, 0.0)
    }

    /// Where the eye is over level ground.
    pub fn eye(&self) -> Vec3 {
        self.focus.with_y(LOOK_ABOVE) + self.turn() * Vec3::Z * self.distance
    }

    /// A share of the way to another view. Distances go in proportion, or the
    /// end of a long way in would rush.
    pub fn towards(self, to: Self, share: f32) -> Self {
        Self {
            focus: self.focus.lerp(to.focus, share),
            distance: self.distance * (to.distance / self.distance).powf(share),
            yaw: self.yaw.lerp(to.yaw, share),
            pitch: self.pitch.lerp(to.pitch, share),
        }
    }
}

/// The look down that suits a distance.
fn rest(distance: f32) -> f32 {
    let last = REST[REST.len() - 1].1;
    let Some(i) = REST.iter().position(|r| r.0 > distance) else {
        return last;
    };
    let Some(before) = i.checked_sub(1) else {
        return REST[0].1;
    };
    let ((near, low), (far, high)) = (REST[before], REST[i]);
    low.lerp(high, (distance / near).ln() / (far / near).ln())
}

/// How fast a view changes, per second; the distance in natural logarithms.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pace {
    focus: Vec3,
    zoom: f32,
    yaw: f32,
    pitch: f32,
}

/// A step of a critically damped spring: no overshoot, no jerk.
fn spring(at: &mut f32, pace: &mut f32, goal: f32, firm: f32, dt: f32) {
    let off = *at - goal;
    let push = (*pace + firm * off) * dt;
    let fades = (-firm * dt).exp();
    *at = goal + (off + push) * fades;
    *pace = (*pace - firm * push) * fades;
}

/// The camera on its way in.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Flight {
    from: View,
    seconds: f32,
    /// Counts once the land can be seen, from below zero: the breath.
    spent: f32,
}

impl Flight {
    fn view(&self, home: View) -> View {
        // Under way almost at once, then a long soft landing.
        let t = (self.spent / self.seconds).clamp(0.0, 1.0).powf(0.7);
        let share = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        self.from.towards(home, share)
    }
}

/// Where the player wants the camera (`goal`) and where it is (`shown`).
#[derive(Resource)]
pub struct Rig {
    pub goal: View,
    shown: View,
    pace: Pace,
    /// The outlook it starts with, and whether that is found anew in each land.
    home: View,
    finds_home: bool,
    flight: Option<Flight>,
    /// Going somewhere by itself and not by the player's hand.
    soft: bool,
    /// How far such a move has gathered strength, 0..1.
    gathered: f32,
    /// The focus as the player left it: any other was set to follow somebody.
    left_at: Vec3,
    /// Light let through, 0..=1: the title fades between its shots.
    light: f32,
}

impl Rig {
    pub fn at(view: View) -> Self {
        Self {
            goal: view,
            shown: view,
            pace: Pace::default(),
            home: view,
            finds_home: view == View::VILLAGE,
            flight: None,
            soft: true,
            gathered: 1.0,
            left_at: view.focus,
            light: 1.0,
        }
    }

    /// Glide to a place, coming closer if far away.
    pub fn visit(&mut self, focus: Vec3, distance: f32) {
        self.goal.focus = focus;
        if self.goal.distance > distance {
            self.goal.pitch += rest(distance) - rest(self.goal.distance);
            self.goal.pitch = self.goal.pitch.clamp(PITCH.0, PITCH.1);
            self.goal.distance = distance;
        }
        self.soft = true;
    }

    /// Be at the starting outlook at once, or fly there for some seconds.
    fn arrive(&mut self, valley: &Valley, seconds: f32) {
        if self.finds_home {
            self.home = outlook::home(valley);
        }
        self.be_at(self.home);
        self.flight = (seconds > 0.0).then(|| Flight {
            from: outlook::afar(self.home),
            seconds,
            spent: -BREATH_S,
        });
        if let Some(flight) = self.flight {
            self.shown = flight.from;
        }
    }

    fn be_at(&mut self, view: View) {
        (self.goal, self.shown) = (view, view);
        (self.pace, self.flight) = (Pace::default(), None);
        (self.left_at, self.light) = (view.focus, 1.0);
    }

    /// Show a view as it is, in this much light, as the title does.
    pub fn show(&mut self, view: View, light: f32) {
        self.be_at(view);
        self.light = light;
    }

    /// Go to a view by itself.
    pub fn head_for(&mut self, view: View) {
        if self.goal != view {
            (self.goal, self.soft) = (view, true);
        }
    }

    /// Where the eye is on its way, and where it is wanted.
    pub fn views(&self) -> [View; 2] {
        [self.shown, self.goal]
    }

    /// Taken over from the planet's camera, see [`crate::globe::down`]: here now, and
    /// here a moment before. With `home` it goes on to the village's own outlook.
    pub fn take(&mut self, shown: View, before: View, dt: f32, goal: View, home: Option<View>) {
        // The short way round to all of them.
        let near = |view: View| {
            let turns = ((shown.yaw - view.yaw) / std::f32::consts::TAU).round();
            View {
                yaw: view.yaw + turns * std::f32::consts::TAU,
                ..view
            }
        };
        let (before, goal, home) = (near(before), near(goal), home.map(near));
        self.be_at(shown);
        let dt = dt.max(1e-3);
        self.pace = Pace {
            focus: (shown.focus - before.focus) / dt,
            zoom: (shown.distance / before.distance).ln() / dt,
            yaw: (shown.yaw - before.yaw) / dt,
            pitch: (shown.pitch - before.pitch) / dt,
        };
        self.goal = goal;
        self.soft = false;
        if let Some(home) = home {
            (self.home, self.goal) = (home, home);
            (self.soft, self.gathered) = (true, 0.3);
        }
        self.left_at = self.goal.focus;
    }

    /// Light let through, 0..=1.
    pub fn light(&self) -> f32 {
        self.light
    }

    pub fn is_flying(&self) -> bool {
        self.flight.is_some()
    }

    /// The player takes over: the goal is where the view would come to rest, so
    /// that neither place nor pace jumps.
    fn take_over(&mut self) {
        self.flight = None;
        let rests = 1.0 / FIRM;
        self.goal = View {
            focus: self.shown.focus + self.pace.focus * rests,
            distance: self.shown.distance * (self.pace.zoom * rests).exp(),
            yaw: self.shown.yaw + self.pace.yaw * rests,
            pitch: self.shown.pitch + self.pace.pitch * rests,
        };
    }

    /// Go on for `dt` seconds.
    fn follow(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        // Whoever sends the view elsewhere ends the flight as well.
        if self.goal != self.home && self.flight.is_some() {
            self.flight = None;
        }
        if let Some(flight) = &mut self.flight {
            flight.spent += dt;
            let (flight, old) = (*flight, self.shown);
            self.shown = flight.view(self.home);
            self.pace = Pace {
                focus: (self.shown.focus - old.focus) / dt,
                zoom: (self.shown.distance / old.distance).ln() / dt,
                yaw: (self.shown.yaw - old.yaw) / dt,
                pitch: (self.shown.pitch - old.pitch) / dt,
            };
            if flight.spent >= flight.seconds {
                self.flight = None;
            }
            return;
        }
        let firm = if self.soft {
            self.gathered = (self.gathered + dt / GATHERS_S).min(1.0);
            SOFT * self.gathered
        } else {
            FIRM
        };
        let goal = self.goal;
        let (at, pace) = (&mut self.shown, &mut self.pace);
        for axis in 0..3 {
            let (at, pace) = (&mut at.focus[axis], &mut pace.focus[axis]);
            spring(at, pace, goal.focus[axis], firm, dt);
        }
        // Zoom feels even when eased in proportion.
        let mut zoom = at.distance.ln();
        spring(&mut zoom, &mut pace.zoom, goal.distance.ln(), firm, dt);
        at.distance = zoom.exp();
        spring(&mut at.yaw, &mut pace.yaw, goal.yaw, firm, dt);
        spring(&mut at.pitch, &mut pace.pitch, goal.pitch, firm, dt);
    }

    /// Eye to focus, for things that scale with distance. On the way in it is
    /// that of the end, so that nothing changes its detail in flight.
    pub fn distance(&self) -> f32 {
        if self.flight.is_some() {
            self.home.distance
        } else {
            self.shown.distance
        }
    }
}

#[derive(Component)]
pub struct MainCamera;

fn spawn(mut commands: Commands) {
    commands.spawn((
        MainCamera,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            near: 0.4,
            far: 150_000.0,
            fov: LENS,
            ..default()
        }),
        Msaa::Off,
        (
            TemporalAntiAliasing::default(),
            ContrastAdaptiveSharpening {
                sharpening_strength: SHARPEN,
                ..default()
            },
            ScreenSpaceAmbientOcclusion::default(),
            contact_shadows(),
            ShadowFilteringMethod::Temporal,
        ),
        AtmosphereSettings::default(),
        Exposure { ev100: 13.0 },
        // Keeps bright roofs and sky from turning garish; grading adds the bite.
        Tonemapping::AgX,
        Bloom {
            intensity: BLOOM,
            ..Bloom::NATURAL
        },
    ));
}

fn contact_shadows() -> ContactShadows {
    ContactShadows {
        length: 0.6,
        thickness: 0.25,
        ..default()
    }
}

/// Give the camera the passes its level asks for, and take away the rest.
fn equip(
    mut commands: Commands,
    setting: Res<Setting>,
    camera: Single<Entity, With<MainCamera>>,
    mut equipped: Local<Option<Quality>>,
) {
    if equipped.replace(setting.level()) == Some(setting.level()) {
        return;
    }
    let levers = setting.levers();
    let mut camera = commands.entity(*camera);
    match levers.ssao {
        Some(quality_level) => camera.insert(ScreenSpaceAmbientOcclusion {
            quality_level,
            ..default()
        }),
        // The normals are drawn for it alone.
        None => camera.remove::<(ScreenSpaceAmbientOcclusion, NormalPrepass)>(),
    };
    if levers.contact_shadows {
        camera.insert(contact_shadows());
    } else {
        camera.remove::<ContactShadows>();
    }
}

/// How the lens is focused from this far away, if it blurs anything at all.
fn focused(distance: f32) -> Option<DepthOfField> {
    (distance < FOCUS_M).then(|| DepthOfField {
        focal_distance: distance,
        aperture_f_stops: F_STOPS,
        max_circle_of_confusion_diameter: BLUR_PX,
        max_depth: BLUR_FAR_M,
        ..default()
    })
}

fn focus(
    mut commands: Commands,
    setting: Res<Setting>,
    rig: Res<Rig>,
    camera: Single<(Entity, Option<&mut DepthOfField>), With<MainCamera>>,
) {
    let (camera, lens) = camera.into_inner();
    let wanted = focused(rig.distance()).filter(|_| setting.levers().lens);
    match (wanted, lens) {
        (Some(wanted), Some(mut lens)) => {
            if lens.focal_distance != wanted.focal_distance {
                *lens = wanted;
            }
        }
        (Some(wanted), None) => {
            commands.entity(camera).insert(wanted);
        }
        (None, Some(_)) => {
            commands.entity(camera).remove::<DepthOfField>();
        }
        (None, None) => {}
    }
}

/// The point of the level through the focus that the pointer is on, if it is
/// near enough to zoom in on.
fn pointed(
    window: &Query<&Window, With<PrimaryWindow>>,
    camera: &Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    level: f32,
) -> Option<Vec3> {
    let pointer = window.single().ok()?.cursor_position()?;
    let (camera, at) = camera.single().ok()?;
    let ray = camera.viewport_to_world(at, pointer).ok()?;
    let away = ray.intersect_plane(Vec3::Y * level, InfinitePlane3d::new(Vec3::Y))?;
    Some(ray.get_point(away))
}

/// Zoom by a factor, keeping what is `under` the pointer where it is.
fn zoom(goal: &mut View, factor: f32, under: Option<Vec3>) {
    let before = goal.distance;
    goal.distance = (before * factor).clamp(NEAREST, FARTHEST);
    let factor = goal.distance / before;
    if let Some(under) = under {
        let off = (under - goal.focus).with_y(0.0);
        goal.focus += off.clamp_length_max(POINTED * before) * (1.0 - factor);
    }
    goal.pitch += rest(goal.distance) - rest(before);
}

fn steer(
    acts: Acts,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    on_ui: Res<PointerOnUi>,
    time: Res<Time<Real>>,
    timeline: Res<Timeline>,
    window: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    moving: Option<Res<Moving>>,
    mut rig: ResMut<Rig>,
) {
    if moving.is_some_and(|m| m.covered()) {
        return;
    }
    let dt = time.delta_secs().min(0.1);
    let mut turn = Vec2::new(
        acts.axis(Act::TurnLeft, Act::TurnRight),
        acts.axis(Act::Rise, Act::Sink),
    ) * 1.4
        * dt;
    let mut slide = Vec2::new(
        acts.axis(Act::Right, Act::Left),
        acts.axis(Act::Forward, Act::Back),
    ) * 0.9
        * dt;
    let keyed = 1.6 * dt * acts.axis(Act::Away, Act::Closer);
    let mut wheel = 0.0;
    if !on_ui.0 {
        if buttons.pressed(MouseButton::Right) {
            turn += Vec2::new(-motion.delta.x, motion.delta.y) * 0.005;
        }
        if buttons.pressed(MouseButton::Middle) {
            slide += Vec2::new(-motion.delta.x, motion.delta.y) * 0.0012;
        }
        let lines = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        wheel = -0.16 * lines;
    }
    let steered = turn != Vec2::ZERO || slide != Vec2::ZERO || keyed != 0.0 || wheel != 0.0;
    if rig.is_flying() {
        if steered {
            rig.take_over();
        } else if keys.get_just_pressed().len() + buttons.get_just_pressed().len() > 0 {
            // Meant for something else: be there, gently, and let it happen.
            rig.flight = None;
            rig.soft = true;
            rig.gathered = 0.0;
        }
    }

    if steered {
        // Whoever follows somebody zooms in on them.
        let led = rig.goal.focus != rig.left_at;
        if rig.soft && !led {
            // On the way somewhere: stop here, and do not be pulled the rest.
            rig.take_over();
        }
        let mut goal = rig.goal;
        let level = space::height(timeline.valley(), goal.focus);
        let under = (wheel != 0.0 && !led)
            .then(|| pointed(&window, &camera, level))
            .flatten();
        if keyed + wheel != 0.0 {
            zoom(&mut goal, (keyed + wheel).exp(), under);
        }
        goal.yaw += turn.x;
        goal.pitch = (goal.pitch + turn.y).clamp(PITCH.0, PITCH.1);
        let slide = slide * goal.distance;
        goal.focus += Quat::from_rotation_y(goal.yaw) * Vec3::new(slide.x, 0.0, -slide.y);
        let edge = SIZE_M * 0.5;
        goal.focus = goal.focus.clamp(Vec3::splat(-edge), Vec3::splat(edge));
        if goal != rig.goal {
            rig.goal = goal;
            // Still on the way to them: turning does not hurry it.
            let far = rig.shown.focus.distance(goal.focus) > 0.2 * goal.distance;
            rig.soft &= led && far && slide == Vec2::ZERO;
            if !led || slide != Vec2::ZERO {
                rig.left_at = goal.focus;
            }
        }
    }
    let whole = if acts.just(Act::Village) {
        Some(rig.home)
    } else {
        acts.just(Act::Wide).then_some(View::VALLEY)
    };
    if let Some(mut view) = whole {
        // The short way round.
        let turns = ((rig.shown.yaw - view.yaw) / std::f32::consts::TAU).round();
        view.yaw += turns * std::f32::consts::TAU;
        rig.goal = view;
        rig.left_at = view.focus;
        rig.soft = true;
    }
}

/// Begin at the outlook of the land, or on the way to it.
fn begin(
    timeline: Res<Timeline>,
    plan: Option<Res<Capture>>,
    settings: Option<Res<Settings>>,
    screen: Option<Res<Screen>>,
    moving: Option<Res<Moving>>,
    rig: Option<ResMut<Rig>>,
) {
    let Some(mut rig) = rig else { return };
    let unattended = plan.is_none_or(|p| p.frames.is_some());
    let calm = settings.is_none_or(|s| s.calm);
    let title = screen.is_some_and(|s| *s == Screen::Title);
    let world = timeline.visit() == 0 || moving.is_some_and(|m| m.between_worlds());
    let seconds = match world {
        // An outlook asked for by the command line is shown as it is.
        _ if unattended || calm || title || !rig.finds_home => 0.0,
        true => WORLD_S,
        false => LAND_S,
    };
    rig.arrive(timeline.valley(), seconds);
}

/// What the eye must stay above: middle, half the breadth, height.
type Roofs = Vec<(Vec3, f32, f32)>;

fn roofs(valley: &Valley, worn: &Worn) -> Roofs {
    let lived = |at: &&[f32; 2]| worn.at(**at)[worn::YARD] > 0.9;
    let homes = valley.homes.iter().filter(lived).map(|at| (*at, 5.0));
    let shops = valley.workshops.iter().map(|at| (*at, 5.5));
    let square = Square::new(valley);
    let store = [(square.barn, 7.0), (square.silo, 4.0)];
    homes
        .chain(shops)
        .map(|(at, half)| (at, half, ROOF_M))
        .chain(store.map(|(at, half)| (at, half, 1.4 * ROOF_M)))
        .map(|(at, half, high)| {
            let at = space::ground(valley, at);
            (at, half, at.y + high)
        })
        .collect()
}

/// The lowest the eye may be here. It rises smoothly towards a house, so that
/// the view glides over a roof and never through it.
fn lowest(valley: &Valley, roofs: &Roofs, eye: Vec3) -> f32 {
    let ground = space::height(valley, eye) + CLEARANCE;
    roofs.iter().fold(ground, |low, (at, half, top)| {
        let outside = (eye - at).with_y(0.0).length() - half;
        let near = 1.0 - (outside / ROOF_EDGE_M).clamp(0.0, 1.0);
        let over = ground.lerp(*top, near * near * (3.0 - 2.0 * near));
        low.max(over)
    })
}

pub(crate) fn place(
    time: Res<Time<Real>>,
    timeline: Res<Timeline>,
    worn: Option<Res<Worn>>,
    moving: Option<Res<Moving>>,
    travel: Option<Res<Travel>>,
    scans: Option<Res<Scans>>,
    server: Option<Res<AssetServer>>,
    mut over: Local<Roofs>,
    mut rig: ResMut<Rig>,
    mut camera: Single<&mut Transform, With<MainCamera>>,
) {
    // A flight waits until the land it goes into can be seen.
    let veiled = moving.zip(travel).is_some_and(|(m, t)| !m.settled(&t))
        || scans
            .zip(server)
            .is_some_and(|(scans, server)| scans.loaded(&server) == Ok(false));
    let mut dt = time.delta_secs();
    if rig.is_flying() {
        // A frame that took long is not a leap.
        dt = if veiled { 0.0 } else { dt.min(0.05) };
    }
    rig.follow(dt);

    let valley = timeline.valley();
    if let Some(worn) = worn
        && worn.is_changed()
    {
        *over = roofs(valley, &worn);
    }
    let shown = rig.shown;
    let focus = shown
        .focus
        .with_y(space::height(valley, shown.focus) + LOOK_ABOVE);
    let mut eye = focus + shown.turn() * Vec3::Z * shown.distance;
    eye.y = eye.y.max(lowest(valley, &over, eye));
    **camera = Transform::from_translation(eye).looking_at(focus, Vec3::Y);
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Leave, begin)
            .add_systems(Startup, (spawn, begin))
            .add_systems(
                Update,
                (
                    steer.in_set(Phase::Input),
                    (place, equip, focus.after(place)).in_set(Phase::Show),
                ),
            );
    }
}

#[cfg(test)]
mod tests;
