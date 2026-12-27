//! From orbit down into a village and up again, with nothing in the way.
//!
//! When the eye falls towards a village, the world of many opens it on its own thread;
//! its ground is shaped off the frame, its scene built behind the planet's picture one
//! step in a frame ([`Moving::slowly`]), and the graphics card gets it ready. Until all
//! that is done the eye comes to rest a little higher up: nothing is ever shown that
//! does not stand.
//!
//! Two pictures then show one ground ([`super::dale`]) from one eye through one lens and
//! under one sun: the planet's and the village's. Between [`BLEND_KM`] the first gives
//! way to the second from the village outwards. The planet's camera leads down to
//! [`HANDS_KM`], the village's below, and whoever takes over goes on at the same pace.
//!
//! On the way up the village is left to the world, which counts it again when its month
//! is over; its scene is taken down once the eye is far away.

#[cfg(test)]
mod tests;
pub mod trip;

use std::sync::Arc;
use std::time::Instant;

use bevy::camera::RenderTarget;
use bevy::camera::visibility::{RenderLayers, VisibilitySystems};
use bevy::light::AtmosphereEnvironmentMapLight;
use bevy::math::{DVec2, DVec3};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, TextureFormat, TextureUsages};
use bevy::shader::ShaderRef;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use kepler_sim::clock::{Tick, YEAR};
use kepler_sim::planet::RADIUS_KM;
use kepler_sim::planet::sphere::compass;
use kepler_sim::valley::Valley;

use super::camera::{GlobeView, NEAREST_KM, Orbit, Pose};
use super::cube::{render_f32, sim};
use super::dale::Dale;
use super::data::Terrain;
use super::many::{Ask, Guest, Many, Pace};
use super::material::{self, Likeness};
use super::noise::smooth;
use super::patch::with_mips;
use super::{Atlas, Globe, GlobeCamera, OfGlobe, Settled, sun};
use crate::bridge::walk::walk_in;
use crate::bridge::{Phase, Timeline};
use crate::camera::{LENS, LOOK_ABOVE, MainCamera, Rig, View, outlook};
use crate::made::Made;
use crate::moving::{Moving, Unprepared};
use crate::scans::Scans;
use crate::screen::Screen;
use crate::sky::Seen;
use crate::terrain::{LIKENESS_SIDE, Look, likeness};
use crate::ui::SlotRoot;
use crate::ui::look::Solid;
use crate::worn::Worn;

/// Below this the village the eye falls to is opened, and above that its scene goes.
const OPENS_KM: f64 = 20.0;
const CLEARS_KM: f64 = 26.0;
/// Where the eye waits while the village does not stand yet.
const WAITS_KM: f64 = 2.4;
/// Below this somebody is in the street.
const STREET_KM: f64 = 0.05;
/// Where the village's camera takes over on the way down, and gives back on the way up.
const HANDS_KM: (f64, f64) = (1.2, 1.4);
/// Below the first height only the village's picture shows, above the other only the
/// planet's.
pub const BLEND_KM: (f64, f64) = (0.4, 1.5);
/// Lower than this nobody sees the planet's ground.
const REPAINTS_KM: f64 = 0.25;
/// Over these heights the viewer's sun goes over into the village's own.
const SUN_KM: (f64, f64) = (4.0, 16.0);
/// Over these the planet's ground goes over into the village's light, air and eye.
const TONE_KM: (f64, f64) = (1.6, 7.0);
/// And over so many seconds, if the village opens later than that.
const SUN_S: f32 = 2.0;
/// Seconds after which the world is told again how far somebody down there has lived.
const LIVED_S: f32 = 2.0;
/// Frames that the village is drawn unseen once all is there.
const WARM: u32 = 4;

/// The light on the planet while a village is near: its own sun and season.
#[derive(Resource, Default)]
pub struct Near {
    pub sun: DVec3,
    pub seasons: [f32; 4],
    /// 0 is the viewer's light, 1 the village's.
    pub share: f64,
    eased: f32,
    /// How the village's land looks from above, and where.
    pub likeness: Option<(Handle<Image>, Likeness)>,
}

/// With the likeness and how many smaller copies lie behind it.
type Shaped = (Guest, Valley, Arc<Dale>, Made, (Vec<u8>, u32));

impl Near {
    pub fn sun(&self, own: DVec3) -> DVec3 {
        if self.share <= 0.0 {
            return own;
        }
        // Along the sky from the one to the other.
        let angle = own.angle_between(self.sun);
        let side = own
            .cross(self.sun)
            .normalize_or(own.any_orthonormal_vector());
        bevy::math::DQuat::from_axis_angle(side, angle * self.share) * own
    }

    pub fn season(&self, own: [f32; 4]) -> Vec4 {
        let (own, theirs) = (Vec4::from_array(own), Vec4::from_array(self.seasons));
        own.lerp(theirs, self.share as f32)
    }
}

#[derive(Default)]
enum Stage {
    #[default]
    Above,
    /// Asked of the world's thread.
    Asked(u32),
    Shaping(Task<Option<Shaped>>),
    Building,
    /// All is there; the graphics card draws it for the first times.
    Warming(u32),
    Standing,
}

#[derive(Resource, Default)]
pub struct Down {
    stage: Stage,
    /// Whose scene stands, or is being built.
    village: Option<u32>,
    dale: Option<Arc<Dale>>,
    /// The village's camera leads.
    here: bool,
    /// The next month has been asked for.
    turning: bool,
    /// How fast the years went on the planet before somebody came down.
    pace: Pace,
    /// The views of the last frame, to hand over their pace.
    last: Option<(GlobeView, View)>,
    /// Where an unattended run wants the eye once it is down.
    pub then: Option<GlobeView>,
    /// And which of the two pictures it wants alone: 1 the planet's, 0 the village's.
    only: Option<f64>,
    /// Since when it falls from [`OPENS_KM`], and how long the flight alone took,
    /// seconds.
    fall: Option<(Instant, f64)>,
}

impl Down {
    /// Somebody is down in the village, not on the way there.
    pub fn is_here(&self) -> bool {
        self.here
    }

    pub fn village(&self) -> Option<u32> {
        self.village
    }

    fn stands(&self) -> bool {
        matches!(self.stage, Stage::Standing)
    }
}

/// How much of the planet's picture is left at a height, 0..=1.
pub fn planet_share(height_km: f64) -> f64 {
    let (low, high) = BLEND_KM;
    ((height_km / low).ln() / (high / low).ln()).clamp(0.0, 1.0)
}

// ---- one eye in two frames -------------------------------------------------

/// The village's frame in the planet's: metres east, up and south of the square.
fn axes(dale: &Dale) -> [DVec3; 3] {
    let (east, north) = dale.compass();
    [east, dale.middle(), -north]
}

fn to_planet(dale: &Dale, at: &Transform) -> Pose {
    let [x, y, z] = axes(dale);
    let turn = |v: Vec3| x * f64::from(v.x) + y * f64::from(v.y) + z * f64::from(v.z);
    let square = y * (RADIUS_KM + dale.base / 1_000.0);
    Pose {
        eye: square + turn(at.translation) / 1_000.0,
        forward: turn(at.forward().as_vec3()),
        up: turn(at.up().as_vec3()),
        lens: f64::from(LENS),
    }
}

fn to_village(dale: &Dale, pose: &Pose) -> Transform {
    let [x, y, z] = axes(dale);
    let turn = |v: DVec3| DVec3::new(v.dot(x), v.dot(y), v.dot(z)).as_vec3();
    let square = y * (RADIUS_KM + dale.base / 1_000.0);
    Transform::from_translation(turn((pose.eye - square) * 1_000.0))
        .looking_to(turn(pose.forward), turn(pose.up))
}

/// The view of the village's camera that has this eye.
fn village_view(dale: &Dale, pose: &Pose, target: DVec3) -> View {
    let at = to_village(dale, pose);
    let p = dale.local(target);
    let focus = Vec3::new((p.x * 1_000.0) as f32, 0.0, (-p.y * 1_000.0) as f32);
    let square = axes(dale)[1] * (RADIUS_KM + dale.base / 1_000.0);
    let looked = target * (RADIUS_KM + dale.height(p) / 1_000.0) - square;
    let looked = axes(dale).map(|axis| (looked.dot(axis) * 1_000.0) as f32);
    let back = at.translation - Vec3::from(looked) - Vec3::Y * LOOK_ABOVE;
    let distance = back.length().max(1.0);
    View {
        focus,
        distance,
        yaw: back.x.atan2(back.z),
        pitch: (back.y / distance).asin(),
    }
}

/// The view of the planet's camera that looks at the same point alike.
fn globe_view(dale: &Dale, view: &View) -> GlobeView {
    let focus = view.focus.as_dvec3() / 1_000.0;
    let target = dale.place(DVec2::new(focus.x, -focus.z));
    // The square's upright is not that of a point some kilometres away.
    let [x, y, z] = axes(dale);
    let back = (view.eye() - view.focus.with_y(LOOK_ABOVE)).as_dvec3() / 1_000.0;
    let back = x * back.x + y * back.y + z * back.z;
    let (east, north) = compass(sim(target));
    let ahead = target * back.dot(target) - back;
    GlobeView {
        target,
        height_km: back.dot(target).max(1e-3),
        heading: ahead
            .dot(DVec3::from(east))
            .atan2(ahead.dot(DVec3::from(north))),
        tilt: back.angle_between(target),
    }
}

// ---- stage by stage --------------------------------------------------------

/// The village the eye falls to, if there is one.
fn fallen_to(many: &Many, orbit: &Orbit) -> Option<u32> {
    let (goal, height) = (&orbit.goal, orbit.shown.height_km);
    let reach = (2.6 + 0.3 * height.min(OPENS_KM)) / RADIUS_KM;
    let living = many.snapshot.villages.iter().zip(0..);
    living
        .filter(|(v, _)| v.over.is_none())
        .map(|(v, n)| (v.at.distance(goal.target), n))
        .filter(|(far, _)| *far < reach)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, n)| n)
}

fn shape(terrain: Arc<Terrain>, guest: Guest) -> Task<Option<Shaped>> {
    AsyncComputeTaskPool::get().spawn(async move {
        let since = Instant::now();
        let site = terrain.planet.site(guest.site)?;
        let land = guest.sim.world().homeland;
        let valley = Valley::generate_in(land, terrain.seed_of(guest.site));
        let dale = terrain.dale(site);
        let (scene, waters) = dale.scene(&terrain, valley);
        let ground = since.elapsed();
        let mut made = Made::of(&scene, &waters, guest.sim.world());
        let likeness = with_mips(std::mem::take(&mut made.likeness), LIKENESS_SIDE, true);
        info!(
            "village {} shaped in {:.1} s, {:.1} of them for its ground",
            guest.village,
            since.elapsed().as_secs_f32(),
            ground.as_secs_f32()
        );
        Some((guest, scene, dale, made, likeness))
    })
}

/// Repaint how the village's land looks from above when its season has moved on, for
/// whoever rises from it.
fn repaint(
    down: Res<Down>,
    orbit: Option<Res<Orbit>>,
    timeline: Res<Timeline>,
    worn: Option<Res<Worn>>,
    images: Option<ResMut<Assets<Image>>>,
    mut near: ResMut<Near>,
    mut painted: Local<Option<(u32, Look)>>,
    mut task: Local<Option<Task<(Vec<u8>, u32)>>>,
) {
    if let Some(mut images) = images
        && let Some(done) = task.as_mut().and_then(|t| block_on(poll_once(t)))
    {
        *task = None;
        if let Some((picture, _)) = &mut near.likeness {
            *picture = images.add(material::picture(done.0, LIKENESS_SIDE, done.1, true));
        }
    }
    let (Some(worn), Some(orbit), Some(village)) = (worn, orbit, down.village) else {
        return;
    };
    if !down.stands() || timeline.village() != Some(village) {
        *painted = None;
        return;
    }
    let look = Look::of(timeline.world());
    // What was made with the village is as it was found.
    let last = painted.get_or_insert((village, look));
    if *last == (village, look) || task.is_some() || orbit.shown.height_km < REPAINTS_KM {
        return;
    }
    *last = (village, look);
    let (valley, world) = (timeline.valley().clone(), timeline.world().clone());
    let worn = worn.clone();
    *task =
        Some(AsyncComputeTaskPool::get().spawn(async move {
            with_mips(likeness(&valley, &world, &worn), LIKENESS_SIDE, true)
        }));
}

/// Open the village the eye falls to, and take it down when the eye is far away.
fn approach(world: &mut World) {
    let Some(many) = world.get_resource::<Many>() else {
        if world.resource::<Down>().village.is_some() {
            // The world of many was left: another picture needs the land again.
            *world.resource_mut::<Down>() = Down::default();
            world.resource_mut::<Moving>().again();
        }
        return;
    };
    let (Some(orbit), Some(atlas)) = (world.get_resource::<Orbit>(), world.get_resource::<Atlas>())
    else {
        return;
    };
    let height = orbit.shown.height_km;
    let falls = orbit.goal.height_km < 0.98 * height;
    // Somebody who asked to be flown there gives more time to get ready.
    let sent = orbit.soft && orbit.goal.height_km < WAITS_KM;
    let wanted = fallen_to(many, orbit).filter(|_| sent || height < OPENS_KM);
    let terrain = atlas.terrain.clone();
    let guest = many.guest();
    let ended = |n: u32| {
        let village = many.snapshot.villages.get(n as usize);
        village.is_none_or(|v| v.over.is_some())
    };
    let ended: Vec<u32> = match world.resource::<Down>().stage {
        Stage::Asked(n) if ended(n) => vec![n],
        _ => Vec::new(),
    };
    let is_slow = world.resource::<Moving>().is_slow();
    let mut down = world.resource_mut::<Down>();
    let here = down.here;
    match std::mem::take(&mut down.stage) {
        Stage::Above => {
            if let Some(village) = wanted.filter(|_| falls && !here) {
                down.stage = Stage::Asked(village);
                info!("falling to village {village} from {height:.1} km");
                world.resource::<Many>().ask(Ask::Open(village));
            } else if height > CLEARS_KM && down.village.is_some() && !is_slow {
                (down.village, down.dale) = (None, None);
                world.resource_mut::<Moving>().clear();
            }
        }
        Stage::Asked(village) => match guest.filter(|g| g.village == village) {
            // It died before anybody could come.
            None if ended.contains(&village) => down.stage = Stage::Above,
            None => down.stage = Stage::Asked(village),
            // It still stands from the last time.
            Some(guest) if down.village == Some(village) => {
                down.stage = Stage::Warming(0);
                world.resource_mut::<Timeline>().go_on(guest);
            }
            Some(guest) => down.stage = Stage::Shaping(shape(terrain, guest)),
        },
        Stage::Shaping(mut task) => match block_on(poll_once(&mut task)) {
            None => down.stage = Stage::Shaping(task),
            Some(None) => down.stage = Stage::Above,
            Some(_) if is_slow => down.stage = Stage::Above,
            Some(Some((guest, valley, dale, made, (likeness, levels)))) => {
                down.stage = Stage::Building;
                let at = Likeness {
                    middle: (render_f32(dale.middle()) * RADIUS_KM as f32).extend(0.0),
                    east: render_f32(dale.compass().0).extend(0.0),
                    north: render_f32(dale.compass().1).extend(0.0),
                    ..default()
                };
                (down.village, down.dale) = (Some(guest.village), Some(dale));
                if let Some(mut images) = world.get_resource_mut::<Assets<Image>>() {
                    let likeness = material::picture(likeness, LIKENESS_SIDE, levels, true);
                    let likeness = images.add(likeness);
                    world.resource_mut::<Near>().likeness = Some((likeness, at));
                }
                walk_in(world, guest, valley);
                world.insert_resource(made);
                world.resource_mut::<Moving>().slowly();
            }
        },
        Stage::Building if is_slow => down.stage = Stage::Building,
        Stage::Building => down.stage = Stage::Warming(0),
        Stage::Warming(frames) => {
            let scans = world.get_resource::<Scans>();
            let loads = scans
                .zip(world.get_resource::<AssetServer>())
                .is_some_and(|(scans, server)| scans.loaded(server) == Ok(false));
            let ready = !loads && world.resource::<Unprepared>().is_ready();
            let mut down = world.resource_mut::<Down>();
            down.stage = match frames {
                WARM.. if ready => {
                    info!("the village stands, seen from {height:.1} km");
                    Stage::Standing
                }
                _ if ready => Stage::Warming(frames + 1),
                _ => Stage::Warming(frames.min(1)),
            };
        }
        Stage::Standing => {
            let elsewhere = wanted.is_some_and(|w| down.village != Some(w));
            if !here && (elsewhere || (height > OPENS_KM && !sent)) {
                leave(world);
            } else {
                down.stage = Stage::Standing;
                if let Some(guest) = guest {
                    down.turning = false;
                    world.resource_mut::<Timeline>().go_on(guest);
                }
            }
        }
    }
}

/// Give the village back to the world of many, at its minute.
fn leave(world: &mut World) {
    let timeline = world.resource::<Timeline>();
    let Some(village) = timeline.village() else {
        return;
    };
    let minute = timeline.world().tick;
    if let Some(many) = world.get_resource::<Many>() {
        many.ask(Ask::Leave(village, minute));
    }
    let mut down = world.resource_mut::<Down>();
    (down.stage, down.turning) = (Stage::Above, false);
}

/// What was done in the village, and how far it has lived, told to the world it is of.
pub(super) fn tell_on(world: &mut World) {
    let down = world.get_resource::<Down>();
    let is_open = |d: &Down| matches!(d.stage, Stage::Warming(_) | Stage::Standing);
    // While its next month is on the way, this one is over for the world.
    if !down.is_some_and(|d| is_open(d) && !d.turning) {
        return;
    }
    let Some(mut timeline) = world.get_resource_mut::<Timeline>() else {
        return;
    };
    let told = timeline.bypass_change_detection().told();
    let (village, minute) = (timeline.village(), timeline.world().tick);
    if let (Some(village), Some(many)) = (village, world.get_resource::<Many>()) {
        for (minute, command) in told {
            many.ask(Ask::Give(village, minute, command));
        }
        many.ask(Ask::Lived(village, minute));
    }
}

/// The world of many is left altogether, and with it the village somebody is in. What
/// is on screen of it is nobody's from now on.
pub(super) fn come_away(world: &mut World) {
    tell_on(world);
    if let Some(mut timeline) = world.get_resource_mut::<Timeline>() {
        timeline.end_walk();
    }
    let had = world
        .get_resource_mut::<Down>()
        .is_some_and(|mut down| std::mem::take(&mut *down).village.is_some());
    if had && let Some(mut moving) = world.get_resource_mut::<Moving>() {
        moving.again();
    }
}

/// What was done in the village is done in the world as well, and when its month is
/// over all others live theirs.
fn keep_in_step(
    many: Option<Res<Many>>,
    timeline: Option<ResMut<Timeline>>,
    mut down: ResMut<Down>,
    time: Res<Time<Real>>,
    mut last: Local<(f32, Tick)>,
) {
    let (Some(many), Some(mut timeline)) = (many, timeline) else {
        return;
    };
    let Some(village) = timeline.village() else {
        return;
    };
    timeline.bypass_change_detection().be_there(down.here);
    // What is done while the next month is on the way is done in that one.
    if down.turning {
        return;
    }
    for (minute, command) in timeline.bypass_change_detection().told() {
        many.ask(Ask::Give(village, minute, command));
    }
    if !down.stands() {
        return;
    }
    if timeline.wants_next_month() {
        down.turning = true;
        many.ask(Ask::Turn(village));
        return;
    }
    // Now and then, so that the world may be saved at any time.
    last.0 += time.delta_secs();
    let minute = timeline.world().tick;
    if down.here && last.0 >= LIVED_S && last.1 != minute {
        *last = (0.0, minute);
        many.ask(Ask::Lived(village, minute));
    }
}

/// Before the planet's picture: how low the eye may come, whose camera leads, and
/// where the light comes from.
fn lead(
    time: Res<Time<Real>>,
    many: Option<Res<Many>>,
    (timeline, seen): (Option<Res<Timeline>>, Option<Res<Seen>>),
    mut down: ResMut<Down>,
    mut near: ResMut<Near>,
    mut screen: Option<ResMut<Screen>>,
    orbit: Option<ResMut<Orbit>>,
    rig: Option<ResMut<Rig>>,
    camera: Query<&Transform, With<MainCamera>>,
) {
    let (Some(many), Some(mut orbit), Some(mut rig)) = (many, orbit, rig) else {
        *near = Near::default();
        return;
    };
    let dt = f64::from(time.delta_secs().clamp(1e-3, 0.1));
    let stands = down.stands();
    let height = orbit.shown.height_km;
    if height >= OPENS_KM {
        down.fall = Some((Instant::now(), 0.0));
    } else if let Some((since, flown)) = &mut down.fall {
        *flown += dt;
        if height < STREET_KM {
            let (took, flown) = (since.elapsed().as_secs_f64(), *flown);
            info!("from {OPENS_KM} km to the street in {took:.1} s, {flown:.1} s of them flown");
            down.fall = None;
        }
    }
    if !down.here {
        let falls_to = height < 1.5 * OPENS_KM && fallen_to(&many, &orbit).is_some();
        orbit.floor = match (falls_to, stands) {
            (true, false) => WAITS_KM,
            _ => NEAREST_KM,
        };
    }
    let Some(dale) = down.dale.clone() else {
        near.share = 0.0;
        near.eased = 0.0;
        near.likeness = None;
        return;
    };

    if down.here {
        // The village's camera has moved; the planet's eye is where it is.
        let Ok(at) = camera.single() else { return };
        let pose = to_planet(&dale, at);
        let [shown, goal] = rig.views();
        let view = globe_view(&dale, &shown);
        if view.height_km > HANDS_KM.1 {
            let before = down.last.map_or(view, |l| l.0);
            let mut goal = globe_view(&dale, &goal);
            goal.height_km = goal.height_km.max(1.02 * view.height_km);
            orbit.take(view, before, dt, goal);
            down.here = false;
            many.ask(Ask::Pace(down.pace));
            if let Some(screen) = &mut screen {
                **screen = Screen::Planet;
            }
        } else {
            (orbit.shown, orbit.goal, orbit.led) = (view, view, Some(pose));
        }
        down.last = Some((view, shown));
    } else if stands {
        let ground = |d: DVec3| dale.height(dale.local(d)) / 1_000.0;
        let pose = orbit.shown.pose(ground);
        let view = village_view(&dale, &pose, orbit.shown.target);
        let over = dale.local(orbit.shown.target).length() < dale.radius;
        if height < HANDS_KM.0 && over {
            let before = down.last.map_or(view, |l| l.1);
            let goal = village_view(&dale, &orbit.goal.pose(ground), orbit.goal.target);
            let home = timeline.as_ref().filter(|_| orbit.soft);
            let home = home.map(|t| outlook::home(t.valley()));
            let then = down.then.take();
            let then = then.map(|v| village_view(&dale, &v.pose(ground), v.target));
            let home = then.or(home);
            rig.take(view, before, dt as f32, goal, home);
            down.here = true;
            orbit.soft = false;
            // The years stand still for whoever is down there.
            down.pace = many.snapshot.pace;
            many.ask(Ask::Pace(Pace::Paused));
            if let Some(screen) = &mut screen {
                **screen = Screen::Playing;
            }
        } else {
            rig.show(view, 1.0);
        }
        down.last = Some((orbit.shown, view));
    }

    if let Some(timeline) = timeline.filter(|t| t.village().is_some()) {
        let now = timeline.now();
        let [x, y, z] = axes(&dale);
        let towards = crate::sky::sun::sun_direction(now).as_dvec3();
        near.sun = x * towards.x + y * towards.y + z * towards.z;
        // Seasons are told by the north's calendar, a village lives by its own.
        let half = if dale.middle().z < 0.0 { YEAR / 2 } else { 0 };
        near.seasons = sun::seasons(now + half as f64);
        // Its light and air are not known before its picture has been thought of once.
        if matches!(down.stage, Stage::Warming(_) | Stage::Standing) {
            near.eased = (near.eased + dt as f32 / SUN_S).min(1.0);
        }
        let height = orbit.shown.height_km;
        near.share = f64::from(near.eased) * (1.0 - smooth(SUN_KM.0, SUN_KM.1, height));
        let shown = near.eased * (1.0 - smooth(TONE_KM.0, TONE_KM.1, height)) as f32;
        if let (Some((_, likeness)), Some(seen)) = (&mut near.likeness, seen) {
            likeness.seen(&seen, shown, dale.base as f32);
        }
    }
}

/// After the planet's picture: while its camera leads, the village's eye is there too.
fn follow(
    down: Res<Down>,
    orbit: Option<Res<Orbit>>,
    world: Option<Res<Atlas>>,
    mut camera: Query<&mut Transform, With<MainCamera>>,
) {
    let (Some(orbit), Some(world), Some(dale)) = (orbit, world, &down.dale) else {
        return;
    };
    if down.here {
        return;
    }
    let at = to_village(dale, &super::pose_of(&world, &orbit));
    for mut camera in &mut camera {
        *camera = at;
    }
}

// ---- one picture over the other --------------------------------------------

/// The planet's picture where it still lies over the village's.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct Veil {
    /// Its share; where the village lies in it, 0..=1; its breadth over its height.
    #[uniform(0)]
    pub at: Vec4,
    #[texture(1)]
    #[sampler(2)]
    pub planet: Handle<Image>,
}

impl UiMaterial for Veil {
    fn fragment_shader() -> ShaderRef {
        "embedded://kepler_view/globe/veil.wesl".into()
    }
}

#[derive(Component)]
struct OverVillage(Handle<Veil>, Handle<Image>);

/// Which of the two cameras draws, and where to.
fn layers(
    mut commands: Commands,
    down: Res<Down>,
    orbit: Option<Res<Orbit>>,
    window: Query<&Window>,
    mut globe: Query<(Entity, &mut Camera, &Transform), (With<GlobeCamera>, Without<MainCamera>)>,
    mut village: Query<(Entity, &mut Camera, Has<IsDefaultUiCamera>), With<MainCamera>>,
    veil: Query<(Entity, &OverVillage)>,
    images: Option<ResMut<Assets<Image>>>,
    veils: Option<ResMut<Assets<Veil>>>,
    mut settled: ResMut<Settled>,
) {
    // An unattended run waits for the village, and for the eye to come to rest.
    if !matches!(down.stage, Stage::Above | Stage::Standing) || down.then.is_some() {
        settled.0 = false;
    }
    let Ok((main, mut camera, marked)) = village.single_mut() else {
        return;
    };
    let (Some(orbit), Ok((eye, mut planet, at))) = (orbit, globe.single_mut()) else {
        for (entity, _) in &veil {
            commands.entity(entity).despawn();
        }
        if marked {
            commands.entity(main).remove::<IsDefaultUiCamera>();
        }
        return;
    };
    let height = orbit.shown.height_km;
    let share = down.only.unwrap_or_else(|| planet_share(height));
    let stands = down.stands();
    let blends = down.here || (stands && planet_share(height) < 1.0);
    let draws = blends || matches!(down.stage, Stage::Warming(_));
    if camera.is_active != draws {
        camera.is_active = draws;
        // Bevy 0.20.1 crashes on a sky's light probe while no camera draws that sky.
        if draws {
            commands
                .entity(main)
                .insert(AtmosphereEnvironmentMapLight::default());
        } else {
            commands
                .entity(main)
                .remove::<AtmosphereEnvironmentMapLight>();
        }
    }
    let shows = !blends || share > 0.0;
    if planet.is_active != shows {
        planet.is_active = shows;
    }
    if blends != marked {
        // The interface is that of whichever picture lies on top.
        if blends {
            commands.entity(eye).remove::<IsDefaultUiCamera>();
            commands.entity(main).insert(IsDefaultUiCamera);
        } else {
            commands.entity(main).remove::<IsDefaultUiCamera>();
            commands.entity(eye).insert(IsDefaultUiCamera);
        }
    }
    if !(blends && shows) {
        for (entity, _) in &veil {
            commands.entity(entity).despawn();
            commands.entity(eye).insert(RenderTarget::default());
            planet.order = 1;
        }
        return;
    }
    let (Some(mut images), Some(mut veils), Ok(window)) = (images, veils, window.single()) else {
        return;
    };
    let size = window.physical_size().max(UVec2::ONE);
    let told = |down: &Down| {
        let square = down.dale.as_ref().map(|d| {
            let p = d.middle() * (RADIUS_KM + d.base / 1_000.0);
            let to = super::cube::render_f32(p) - at.translation;
            let half = (LENS / 2.0).tan();
            let ahead = to.dot(at.forward().as_vec3()).max(0.05);
            let x = to.dot(at.right().as_vec3()) / (ahead * half);
            let y = to.dot(at.up().as_vec3()) / (ahead * half);
            Vec2::new(0.5 + 0.5 * x * size.y as f32 / size.x as f32, 0.5 - 0.5 * y)
        });
        let square = square.unwrap_or(Vec2::splat(0.5));
        let square = square.clamp(Vec2::splat(-1.0), Vec2::splat(2.0));
        Vec4::new(
            share as f32,
            square.x,
            square.y,
            size.x as f32 / size.y as f32,
        )
    };
    if let Ok((_, OverVillage(material, picture))) = veil.single() {
        if let Some(mut material) = veils.get_mut(material) {
            material.at = told(&down);
        }
        if images.get(picture).is_some_and(|i| i.size() != size)
            && let Some(mut picture) = images.get_mut(picture)
        {
            picture.resize(Extent3d {
                width: size.x,
                height: size.y,
                depth_or_array_layers: 1,
            });
        }
        return;
    }
    let mut picture =
        Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None);
    picture.texture_descriptor.usage |= TextureUsages::TEXTURE_BINDING;
    let picture = images.add(picture);
    let material = veils.add(Veil {
        at: told(&down),
        planet: picture.clone(),
    });
    planet.order = -1;
    commands
        .entity(eye)
        .insert(RenderTarget::Image(picture.clone().into()));
    commands.spawn((
        OverVillage(material.clone(), picture),
        MaterialNode(material),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        GlobalZIndex(-1_000),
        Pickable::IGNORE,
        RenderLayers::layer(0),
    ));
}

/// How solid the map's and the village's interface are at a height. One is gone before
/// the other comes, and the hands change where neither is seen.
pub fn solid(height_km: f64) -> [f32; 2] {
    let map = smooth(HANDS_KM.1, 1.9, height_km);
    let village = 1.0 - smooth(0.8, HANDS_KM.0, height_km);
    [map as f32, village as f32]
}

type MapRoot = (With<OfGlobe>, With<Node>, Without<ChildOf>);

/// One interface pales and the other comes with the height, not with the clock.
fn interfaces(
    mut commands: Commands,
    down: Res<Down>,
    orbit: Option<Res<Orbit>>,
    mut map: Query<(Entity, &mut Visibility, Option<&Solid>), MapRoot>,
    village: Query<(Entity, Option<&Solid>), With<SlotRoot>>,
) {
    let height = orbit.map(|o| o.shown.height_km);
    let [on_map, in_village] = height.map_or([1.0; 2], solid);
    let mut tell = |entity: Entity, now: Option<&Solid>, wanted: f32| {
        if now.map_or(1.0, |s| s.0) == wanted {
            return;
        }
        if wanted < 1.0 {
            commands.entity(entity).insert(Solid(wanted));
        } else {
            commands.entity(entity).remove::<Solid>();
        }
    };
    for (entity, mut visibility, now) in &mut map {
        tell(entity, now, on_map);
        visibility.set_if_neq(if on_map > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for (entity, now) in &village {
        tell(entity, now, if down.here { in_village } else { 1.0 });
    }
}

/// The planet's picture is needed: its screen is up, or somebody is in one of its
/// villages.
pub fn is_drawn(screen: Option<Res<Screen>>, down: Option<Res<Down>>) -> bool {
    let title = screen.as_ref().is_some_and(|s| **s == Screen::Title);
    super::up(screen) || (!title && down.is_some_and(|d| d.here))
}

pub(super) struct DownPlugin;

impl Plugin for DownPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Down>()
            .init_resource::<Near>()
            .init_resource::<trip::Trip>()
            .init_resource::<trip::Work>()
            .add_systems(First, trip::begin.run_if(trip::flies))
            .add_systems(Last, trip::end.run_if(trip::flies))
            .add_systems(
                PostUpdate,
                (
                    trip::after("update")
                        .run_if(trip::flies)
                        .before(TransformSystems::Propagate),
                    trip::after("poses")
                        .run_if(trip::flies)
                        .after(TransformSystems::Propagate),
                    trip::after("bounds")
                        .run_if(trip::flies)
                        .after(VisibilitySystems::CalculateBounds),
                    trip::after("seen")
                        .run_if(trip::flies)
                        .after(VisibilitySystems::CheckVisibility),
                ),
            )
            .add_systems(
                Update,
                (
                    (approach, keep_in_step)
                        .chain()
                        .after(Phase::Input)
                        .before(Phase::Time),
                    trip::go
                        .run_if(trip::flies)
                        .after(Phase::Input)
                        .before(approach),
                    trip::after("before")
                        .run_if(trip::flies)
                        .before(Phase::Input),
                    trip::after("time")
                        .run_if(trip::flies)
                        .after(Phase::Time)
                        .before(Phase::Show),
                    trip::after("show")
                        .run_if(trip::flies)
                        .after(Phase::Show)
                        .before(lead),
                    trip::after("planet")
                        .run_if(trip::flies)
                        .after(Globe::Picture),
                    repaint.after(Phase::Show),
                    lead.after(Phase::Show).before(Globe::Picture),
                    (follow, layers, interfaces).chain().after(Globe::Picture),
                ),
            );
    }
}
