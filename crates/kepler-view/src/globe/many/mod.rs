//! The world of many: one continent of a new planet, and the villages that found
//! each other on it, watched from above. The sim lives on a thread of its own
//! ([`runner`]); here its latest snapshot is taken up each frame and laid over
//! the planet of [`super`], with the panels of [`panels`].
//!
//! `approximate`: the light on this planet is the viewer's own. The sun stands
//! at one hour of one day of late spring, by day or by night, for at the pace
//! of years its true course would only flicker.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::math::DVec3;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use kepler_sim::clock::{DAY, HOUR, YEAR};

use super::camera::{GlobeView, Orbit};
use super::noise::smooth;
use super::{Atlas, GlobeCamera, Hour, LAYER, OfGlobe, Start, lod};
use crate::bridge::Phase;
use crate::settings::Settings;

pub mod draw;
pub mod kept;
pub mod living;
mod news;
mod panels;
pub mod runner;

#[cfg(test)]
mod tests;

pub use living::{Guest, Pace, Snapshot};
pub use panels::{inside_panels, kept_words};
pub use runner::{Ask, Many};

/// The day of the year and the hours of the viewer's sun.
const LIGHT_DAY: i64 = 135;
const DAY_HOUR: i64 = 11;
const NIGHT_HOUR: i64 = 23;
/// Foundings shown at once.
const MOST_TRACES: usize = 40;
/// Height from which a village and its neighbours are seen, kilometres.
const CROWD_KM: f64 = 300.0;
/// Between these heights the marks fade as somebody comes down, kilometres.
const MARKS_KM: (f64, f64) = (2.0, 5.0);
/// Height from which a village is looked at when asked for, kilometres.
const VISIT_KM: f64 = 220.0;

/// The village whose page is open.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Watched(pub Option<u32>);

/// Whether the viewer's sun is down.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Night(pub bool);

/// Foundings being drawn, and what has been seen of the world.
#[derive(Resource, Default)]
pub struct Traces {
    pub shown: Vec<draw::Trace>,
    known: usize,
    taken: u64,
    stopped: u32,
    placed: bool,
}

#[derive(Component)]
struct Overlay(Handle<Mesh>);

/// Go to look at a village from near enough to know it.
pub fn visit(orbit: &mut Orbit, at: DVec3) {
    let height = orbit.shown.height_km.min(VISIT_KM);
    orbit.goal = GlobeView::over(at, height);
    orbit.soft = true;
}

fn adopt(
    time: Res<Time<Real>>,
    many: Option<ResMut<Many>>,
    night: Res<Night>,
    mut hour: ResMut<Hour>,
    mut traces: ResMut<Traces>,
    mut watched: ResMut<Watched>,
    mut orbit: Option<ResMut<Orbit>>,
    start: Option<Res<Start>>,
) {
    let Some(mut many) = many else {
        *traces = Traces::default();
        hour.set_if_neq(Hour(None));
        return;
    };
    let of_day = if night.0 { NIGHT_HOUR } else { DAY_HOUR };
    hour.set_if_neq(Hour(Some((LIGHT_DAY * DAY + of_day * HOUR) as f64)));
    many.take();
    let step = time.delta_secs().min(0.1);
    for trace in &mut traces.shown {
        trace.age += step;
    }
    let whole = draw::DRAWS_S + draw::STAYS_S + draw::FADES_S;
    traces.shown.retain(|t| t.age < whole);
    // A run that names a village and no view looks down on it.
    if let Some(start) = start.filter(|s| s.view.is_none())
        && let Some(village) = start.place.and_then(|n| many.snapshot.villages.get(n))
        && let Some(orbit) = orbit.as_mut()
        && many.snapshot.ready
        && !traces.placed
    {
        traces.placed = true;
        **orbit = Orbit::at(GlobeView::over(village.at, CROWD_KM));
    }
    if traces.taken == many.taken {
        return;
    }
    traces.taken = many.taken;
    let snapshot = &many.snapshot;
    // A world just come in has its history behind it, not before the eyes.
    let first = traces.known == 0;
    for n in traces.known..snapshot.villages.len() {
        let village = &snapshot.villages[n];
        let new = snapshot.tick - village.founded <= if first { YEAR } else { 5 * YEAR };
        if let Some(mother) = village.mother
            && new
            && snapshot.ready
        {
            traces.shown.push(draw::Trace {
                mother,
                daughter: n as u32,
                age: 0.0,
            });
        }
    }
    traces.known = snapshot.villages.len();
    let extra = traces.shown.len().saturating_sub(MOST_TRACES);
    traces.shown.drain(..extra);
    // What the player waited for is shown.
    if let Some((village, times)) = snapshot.stopped
        && times > traces.stopped
    {
        traces.stopped = times;
        watched.0 = Some(village);
        if let (Some(orbit), Some(v)) = (orbit.as_mut(), snapshot.villages.get(village as usize)) {
            visit(orbit, v.at);
        }
    }
}

/// Tell the thread how often the player wants worlds saved.
fn save_every(many: Option<Res<Many>>, settings: Option<Res<Settings>>) {
    if let (Some(many), Some(settings)) = (many, settings)
        && (many.is_added() || settings.is_changed())
    {
        many.ask(Ask::SaveEvery(settings.autosave_min));
    }
}

/// The world of many is left: whoever is down in one of its villages leaves it at that
/// minute, the planet is taken down, and the world's thread writes it and ends.
pub fn let_go(world: &mut World) {
    if world.contains_resource::<Many>() {
        super::down::come_away(world);
        super::take_down(world);
        world.remove_resource::<Many>();
    }
}

fn at_the_end(mut commands: Commands, mut ends: MessageReader<AppExit>) {
    if ends.read().next().is_some() {
        commands.queue(let_go);
    }
}

/// Have the world of many written now, as it is.
pub fn save_now(world: &mut World) {
    super::down::tell_on(world);
    if let Some(many) = world.get_resource::<Many>() {
        many.ask(Ask::Save);
    }
}

/// Tell the thread whom the page is about.
fn watch(many: Option<Res<Many>>, watched: Res<Watched>) {
    if let Some(many) = many
        && watched.is_changed()
    {
        many.ask(Ask::Watch(watched.0));
    }
}

fn lay_over(
    mut commands: Commands,
    many: Option<Res<Many>>,
    world: Option<Res<Atlas>>,
    orbit: Option<Res<Orbit>>,
    watched: Res<Watched>,
    traces: Res<Traces>,
    hour: Res<Hour>,
    mut painted: Local<Option<(draw::Painted, AssetId<Mesh>)>>,
    camera: Query<&Camera, With<GlobeCamera>>,
    mut overlay: Query<(&Overlay, &mut Transform)>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    let (Some(many), Some(world), Some(orbit)) = (many, world, orbit) else {
        return;
    };
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let Some(size) = camera.iter().next().and_then(Camera::logical_viewport_size) else {
        return;
    };
    let Ok((Overlay(handle), mut at)) = overlay.single_mut() else {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        fill(&mut mesh, Vec::new(), draw::Paint::default());
        let handle = meshes.add(mesh);
        commands.spawn((
            OfGlobe,
            Overlay(handle.clone()),
            Mesh3d(handle),
            MeshMaterial3d(materials.add(StandardMaterial {
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                cull_mode: None,
                fog_enabled: false,
                ..default()
            })),
            Transform::default(),
            NoFrustumCulling,
            RenderLayers::layer(LAYER),
        ));
        return;
    };
    let pose = super::pose_of(&world, &orbit);
    // A world at rest under a resting eye is painted once.
    let now = draw::Painted {
        pose,
        size,
        taken: many.taken,
        watched: watched.0,
        sun: hour.0.unwrap_or(0.0),
        traced: traces.shown.iter().map(|t| t.age).sum(),
    };
    if *painted == Some((now, handle.id())) {
        return;
    }
    *painted = Some((now, handle.id()));
    let lens = draw::Lens::new(pose, size);
    let sun = super::sun::direction(hour.0.unwrap_or(0.0), world.meridian);
    let mut paint = draw::paint(&many.snapshot, &lens, sun, watched.0, &traces.shown);
    // Close by, a village is no longer a mark on a map.
    let marks = smooth(MARKS_KM.0, MARKS_KM.1, lens.height_km()) as f32;
    paint.colour.iter_mut().for_each(|c| c[3] *= marks);
    let (middle, corners) = before_the_eye(&lens, &paint);
    at.translation = middle;
    if let Some(mut mesh) = meshes.get_mut(handle) {
        fill(&mut mesh, corners, paint);
    }
}

/// The pixels of the paint as points just in front of the eye, nearer than any
/// ground: where the eye is, and the corners from there, both in the picture's
/// frame.
fn before_the_eye(lens: &draw::Lens, paint: &draw::Paint) -> (Vec3, Vec<[f32; 3]>) {
    let (eye, forward, upward) = lod::eye_in_picture(&lens.pose);
    let ahead = (lens.height_km() * 0.35).clamp(1.2, 5_000.0);
    let half = (lens.pose.lens / 2.0).tan();
    let forward = (forward * ahead).as_vec3();
    let right = (lod::eye_in_picture(&lens.pose).1.cross(upward) * ahead * half).as_vec3()
        * (lens.size.x / lens.size.y);
    let upward = (upward * ahead * half).as_vec3();
    let corners = paint
        .at
        .iter()
        .map(|p| {
            let x = p.x / lens.size.x * 2.0 - 1.0;
            let y = 1.0 - p.y / lens.size.y * 2.0;
            (forward + right * x + upward * y).to_array()
        })
        .collect();
    (eye.as_vec3(), corners)
}

fn fill(mesh: &mut Mesh, mut corners: Vec<[f32; 3]>, paint: draw::Paint) {
    let (mut colours, mut indices) = (paint.colour, paint.indices);
    // A mesh without a corner is no mesh.
    if corners.is_empty() {
        (corners, colours, indices) = (vec![[0.0; 3]; 3], vec![[0.0; 4]; 3], vec![0, 1, 2]);
    }
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_NORMAL,
        vec![[0.0f32, 0.0, 1.0]; corners.len()],
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, corners);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
    mesh.insert_indices(Indices::U32(indices));
}

pub(super) struct ManyPlugin;

impl Plugin for ManyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Watched>()
            .init_resource::<Night>()
            .init_resource::<Traces>()
            .add_systems(
                Update,
                (
                    adopt.before(super::Globe::Picture),
                    lay_over
                        .after(super::Globe::Picture)
                        .run_if(super::down::is_drawn),
                )
                    .after(Phase::Show),
            )
            .add_systems(Update, (watch.after(Phase::Show), save_every))
            .add_systems(Last, at_the_end)
            .add_plugins(panels::PanelsPlugin);
    }
}
