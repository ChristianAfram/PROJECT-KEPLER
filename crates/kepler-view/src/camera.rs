//! Camera rig: orbits a point on the ground, from a doorstep to the whole valley.
//!
//! Drag with the right button (or Q/E, R/F) to turn, WASD, arrows or a middle
//! drag to move, wheel to zoom, Home for the village, End for the valley.

use bevy::anti_alias::smaa::Smaa;
use bevy::camera::Exposure;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::light::AtmosphereEnvironmentMapLight;
use bevy::pbr::AtmosphereSettings;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use kepler_sim::valley::SIZE_M;

use crate::bridge::{Phase, Timeline};
use crate::space;
use crate::ui::PointerOnUi;

const NEAREST: f32 = 25.0;
const FARTHEST: f32 = 60_000.0;
/// Keep this far above the ground, metres.
const CLEARANCE: f32 = 3.0;
/// How quickly the view catches up with the input, 1/s.
const EASE: f32 = 9.0;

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
    pub const VILLAGE: Self = Self {
        focus: Vec3::ZERO,
        distance: 900.0,
        yaw: 0.6,
        pitch: 0.42,
    };
    pub const VALLEY: Self = Self {
        focus: Vec3::ZERO,
        distance: 26_000.0,
        yaw: 0.25,
        pitch: 0.45,
    };
}

/// Where the player wants the camera (`goal`) and where it is (`shown`).
#[derive(Resource)]
pub struct Rig {
    pub goal: View,
    shown: View,
}

impl Rig {
    pub fn at(view: View) -> Self {
        Self {
            goal: view,
            shown: view,
        }
    }

    /// Glide to a place, coming closer if far away.
    pub fn visit(&mut self, focus: Vec3, distance: f32) {
        self.goal.focus = focus;
        self.goal.distance = self.goal.distance.min(distance);
    }

    /// Eye to focus, for things that scale with distance.
    pub fn distance(&self) -> f32 {
        self.shown.distance
    }
}

#[derive(Component)]
pub struct MainCamera;

fn spawn(mut commands: Commands) {
    commands.spawn((
        MainCamera,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            near: 1.0,
            far: 150_000.0,
            fov: 0.75,
            ..default()
        }),
        Msaa::Off,
        Smaa::default(),
        AtmosphereSettings::default(),
        AtmosphereEnvironmentMapLight::default(),
        Exposure { ev100: 13.0 },
        Tonemapping::AcesFitted,
        Bloom::NATURAL,
    ));
}

fn steer(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    on_ui: Res<PointerOnUi>,
    time: Res<Time<Real>>,
    mut rig: ResMut<Rig>,
) {
    let dt = time.delta_secs().min(0.1);
    let held = |a, b| f32::from(keys.pressed(a)) - f32::from(keys.pressed(b));
    let mut goal = rig.goal;

    let mut turn = Vec2::new(
        held(KeyCode::KeyQ, KeyCode::KeyE),
        held(KeyCode::KeyR, KeyCode::KeyF),
    ) * 1.4
        * dt;
    let mut slide = Vec2::new(
        held(KeyCode::KeyD, KeyCode::KeyA) + held(KeyCode::ArrowRight, KeyCode::ArrowLeft),
        held(KeyCode::KeyW, KeyCode::KeyS) + held(KeyCode::ArrowUp, KeyCode::ArrowDown),
    ) * 0.9
        * dt;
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
        goal.distance *= (-0.16 * lines).exp();
    }
    goal.yaw += turn.x;
    goal.pitch = (goal.pitch + turn.y).clamp(0.06, 1.5);
    goal.distance = goal.distance.clamp(NEAREST, FARTHEST);
    let slide = slide * goal.distance;
    goal.focus += Quat::from_rotation_y(goal.yaw) * Vec3::new(slide.x, 0.0, -slide.y);
    let edge = SIZE_M * 0.5;
    goal.focus = goal.focus.clamp(Vec3::splat(-edge), Vec3::splat(edge));

    if keys.just_pressed(KeyCode::Home) {
        goal = View::VILLAGE;
    }
    if keys.just_pressed(KeyCode::End) {
        goal = View::VALLEY;
    }
    if goal != rig.goal {
        rig.goal = goal;
    }
}

fn place(
    time: Res<Time<Real>>,
    timeline: Res<Timeline>,
    mut rig: ResMut<Rig>,
    mut camera: Single<&mut Transform, With<MainCamera>>,
) {
    let t = 1.0 - (-EASE * time.delta_secs()).exp();
    let (goal, from) = (rig.goal, rig.shown);
    let shown = View {
        focus: from.focus.lerp(goal.focus, t),
        // Zoom feels even when eased in proportion.
        distance: from.distance * (goal.distance / from.distance).powf(t),
        yaw: from.yaw + (goal.yaw - from.yaw) * t,
        pitch: from.pitch + (goal.pitch - from.pitch) * t,
    };
    rig.shown = shown;

    let valley = timeline.valley();
    let focus = shown.focus.with_y(space::height(valley, shown.focus));
    let turn = Quat::from_euler(EulerRot::YXZ, shown.yaw, -shown.pitch, 0.0);
    let mut eye = focus + turn * Vec3::Z * shown.distance;
    eye.y = eye.y.max(space::height(valley, eye) + CLEARANCE);
    **camera = Transform::from_translation(eye).looking_at(focus, Vec3::Y);
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn).add_systems(
            Update,
            (steer.in_set(Phase::Input), place.in_set(Phase::Show)),
        );
    }
}
