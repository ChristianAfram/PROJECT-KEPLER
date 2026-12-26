//! Shrines on their sites, and the people at them.
//!
//! Which shrines there are and how they stand comes from the sim, and so does
//! that people prayed, offered or held a feast, and how many. How a shrine looks
//! is decoration. The sim sends nobody to a shrine and names none for an
//! offering: whoever trusts the god enough to pray stands there on the morning of
//! a prayer, the idle gather on the day of a feast, and offerings lie at the
//! shrine of fear if that stands, as those who fear bring them.

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use kepler_sim::clock::{DAY, HOUR};
use kepler_sim::gods::{BELIEVES, Feeling, God, Shrine};
use kepler_sim::people::{Activity, Place};
use kepler_sim::valley::Valley;
use kepler_sim::works::{SOUND, Stage, Works};
use kepler_sim::{EventId, EventKind, PersonId, World};

use super::mesh::{Shell, Surf};
use super::plan;
use super::projects::{Marks, ReadVillage, Task, Yard};
use super::shrine::{self, Heart, Shape};
use super::{Kit, dark};
use crate::bridge::{Phase, Timeline, hour_passed};
use crate::moving::{Leave, OfLand};
use crate::scans::{Built, Scan};
use crate::space;

/// Where full detail gives way to the simple shape, metres.
const FAR_M: (f32, f32) = (260.0, 295.0);
/// An offering is seen for so long.
const OFFERINGS_DAYS: i64 = 10;
/// The hours of the day of a prayer at which people stand at the shrine.
const PRAYER_HOURS: std::ops::Range<i64> = 7..12;
/// No more are shown at one prayer, however many the sim counts.
const MOST_PRAYING: usize = 36;
/// Trodden ground about a shrine, on which nothing grows.
pub const YARD_M: f32 = 6.6;
/// Room in which no tree stands.
pub const FELLED_M: f32 = 13.0;

/// One shrine as it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stand {
    pub god: God,
    pub built_of: Feeling,
    pub shape: Shape,
}

pub fn heart(built_of: Feeling) -> Heart {
    match built_of {
        Feeling::Trust => Heart::Trust,
        Feeling::Fear => Heart::Fear,
    }
}

pub fn shape(shrine: &Shrine) -> Shape {
    match shrine.stage {
        // In steps, so that it is not built anew every hour.
        Stage::Building => Shape::Rising((shrine.progress() / 50 * 50) as u16),
        Stage::Standing if shrine.condition < SOUND => Shape::Worn,
        Stage::Standing => Shape::Standing,
        Stage::Ruined => Shape::Ruined,
    }
}

/// A feast of the last day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Feast {
    pub shrine: Option<u32>,
    pub heads: i32,
}

/// The shrines of the land on screen and what happens at them, as last read.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Sanctuaries {
    /// In the order of `Gods::shrines`.
    pub shrines: Vec<Stand>,
    /// To whom something was offered lately, oldest first.
    pub offered: Vec<God>,
    pub feast: Option<Feast>,
    /// Who was prayed to in the last day, and by how many.
    pub prayers: Vec<(God, i32)>,
    /// Whether the sim has been seen to place anybody at prayer. It is then
    /// followed alone, and nobody is shown praying whom it does not send.
    pub sim_prays: bool,
}

impl Sanctuaries {
    pub fn of(world: &World) -> Self {
        let Some(gods) = &world.gods else {
            return Self::default();
        };
        let mut all = Self {
            shrines: gods
                .shrines
                .iter()
                .map(|s| Stand {
                    god: s.god,
                    built_of: s.built_of,
                    shape: shape(s),
                })
                .collect(),
            ..default()
        };
        let recent = (0..world.events.len() as u32)
            .rev()
            .map_while(|n| world.events.get(EventId(n)))
            .take_while(|e| e.tick > world.tick - OFFERINGS_DAYS * DAY);
        for event in recent {
            match event.kind {
                EventKind::OfferingMade { god, .. } => all.offered.push(god),
                EventKind::Prayed { god, heads, .. } | EventKind::Thanked { god, heads, .. }
                    if event.tick > world.tick - DAY =>
                {
                    all.prayers.push((god, heads));
                }
                EventKind::FeastHeld { heads, shrine, .. }
                    if all.feast.is_none() && event.tick > world.tick - DAY =>
                {
                    all.feast = Some(Feast { shrine, heads });
                }
                _ => {}
            }
        }
        all.offered.reverse();
        all
    }

    /// Whether the sim has somebody at prayer now.
    fn prayer_placed(world: &World) -> bool {
        world.residents.iter().any(|&id| {
            let person = world.person(id);
            person.activity == Activity::Praying || matches!(person.place, Place::Shrine(_))
        })
    }

    /// How many offerings lie at shrine `at`.
    pub fn offerings_at(&self, at: usize) -> usize {
        let Some(here) = self.shrines.get(at) else {
            return 0;
        };
        let stands = |s: &Stand| matches!(s.shape, Shape::Standing | Shape::Worn);
        let of_god = |s: &&Stand| s.god == here.god && stands(s);
        let mine = self
            .shrines
            .iter()
            .filter(of_god)
            .max_by_key(|s| s.built_of);
        if mine != Some(here) {
            return 0;
        }
        self.offered.iter().filter(|god| **god == here.god).count()
    }
}

/// Where a shrine stands, its front (towards -z) to the square.
pub fn frame(valley: &Valley, god: God, built_of: Feeling) -> Transform {
    let at = valley.shrine(god, built_of);
    let mut frame = plan::facing_square(valley, at, Vec2::splat(2.0));
    frame.rotate_y(PI);
    frame
}

/// Round what is being built of a shrine, where its builders stand.
const BUILDERS_M: f32 = 4.6;

/// Where the crew works if a shrine is what is being built: as in the sim, a
/// burnt house and a work under way come first, mending does not.
pub fn building_site(valley: &Valley, works: &Works, sanctuaries: &Sanctuaries) -> Option<Task> {
    if !works.burnt.is_empty() || works.under_way().is_some() {
        return None;
    }
    let rising = |s: &&Stand| matches!(s.shape, Shape::Rising(_));
    let stand = sanctuaries.shrines.iter().find(rising)?;
    let at = valley.shrine(stand.god, stand.built_of);
    let half = Vec2::splat(BUILDERS_M);
    let frame = plan::facing_square(valley, at, half);
    Some(Task::Build(Yard::round(frame, half)))
}

/// Bare trodden ground about every shrine and a path to its front.
pub fn mark(marks: &mut Marks, valley: &Valley, sanctuaries: &Sanctuaries, built: usize) {
    for stand in &sanctuaries.shrines {
        let at = valley.shrine(stand.god, stand.built_of);
        marks.yards.push((at, YARD_M));
        let front = frame(valley, stand.god, stand.built_of).transform_point(Vec3::new(
            0.0,
            0.0,
            -YARD_M + 0.5,
        ));
        let front = Vec2::from(space::to_valley(valley, front));
        let hub = plan::towards(valley.square, front.to_array(), plan::SQUARE_R - 1.0);
        let from = valley
            .homes
            .iter()
            .take(built)
            .enumerate()
            .map(|(plot, _)| Vec2::from(plan::doorstep(valley, plot)))
            .chain([Vec2::from(hub)])
            .min_by(|a, b| a.distance(front).total_cmp(&b.distance(front)))
            .unwrap_or(front);
        marks.paths.push(vec![from, front]);
    }
}

/// Where somebody stands, the way they look, east and north, and whether they
/// are there to pray: then they stand still.
pub type Station = ([f32; 2], [f32; 2], bool);

/// The `nth` station about a middle given in `frame`: the places of the shrine
/// and, when they are full, rings behind them.
fn station(valley: &Valley, frame: &Transform, heart: Heart, nth: usize) -> Station {
    let places = shrine::places(valley.homeland, heart);
    let (local, _) = places[nth % places.len()];
    // Deeper than the rows, so that nobody behind stands in anybody.
    let ring = (nth / places.len()) as f32;
    let local = local + local.normalize_or_zero() * 2.8 * ring;
    let at = frame.transform_point(Vec3::new(local.x, 0.0, local.y));
    let at = space::to_valley(valley, at);
    let middle = space::to_valley(valley, frame.translation);
    (at, [middle[0] - at[0], middle[1] - at[1]], false)
}

/// Who stands at a shrine or at a feast, and where. Those whom the sim has at a
/// shrine; for a feast also the idle, as many as the event counts.
pub fn gathering(
    world: &World,
    valley: &Valley,
    sanctuaries: &Sanctuaries,
) -> BTreeMap<PersonId, Station> {
    let mut all = BTreeMap::new();
    if world.gods.is_none() {
        return all;
    }
    let mut taken = vec![0; sanctuaries.shrines.len()];
    for &id in &world.residents {
        let Place::Shrine(at) = world.person(id).place else {
            continue;
        };
        let Some(stand) = sanctuaries.shrines.get(at as usize) else {
            continue;
        };
        let frame = frame(valley, stand.god, stand.built_of);
        let nth = &mut taken[at as usize];
        all.insert(id, station(valley, &frame, heart(stand.built_of), *nth));
        *nth += 1;
    }
    pray(world, valley, sanctuaries, &mut taken, &mut all);
    let Some(feast) = sanctuaries.feast else {
        return all;
    };
    let shrine = feast.shrine.map(|at| at as usize);
    let shrine = shrine.and_then(|at| Some((at, *sanctuaries.shrines.get(at)?)));
    let mut nth = shrine.map_or(0, |(at, _)| taken[at]);
    let mut wanted = (feast.heads.max(0) as usize).saturating_sub(nth);
    for &id in &world.residents {
        let idle = matches!(
            world.person(id).activity,
            Activity::Socialising | Activity::Playing | Activity::Resting
        );
        if wanted == 0 || !idle || all.contains_key(&id) {
            continue;
        }
        let station = match shrine {
            Some((_, stand)) => {
                let frame = frame(valley, stand.god, stand.built_of);
                station(valley, &frame, heart(stand.built_of), nth)
            }
            // Round the well on the square.
            None => {
                let turn = TAU * (nth % 24) as f32 / 24.0 + 0.13 * (nth / 24) as f32;
                let out = 6.0 + 1.8 * (nth / 24) as f32;
                let at = plan::polar(valley.square, out, turn);
                let middle = valley.square;
                (at, [middle[0] - at[0], middle[1] - at[1]], false)
            }
        };
        all.insert(id, station);
        nth += 1;
        wanted -= 1;
    }
    all
}

/// Put those who prayed this morning at their god's shrine of trust, or else of
/// fear: the idle first.
fn pray(
    world: &World,
    valley: &Valley,
    sanctuaries: &Sanctuaries,
    taken: &mut [usize],
    all: &mut BTreeMap<PersonId, Station>,
) {
    let Some(gods) = &world.gods else { return };
    if sanctuaries.sim_prays || Sanctuaries::prayer_placed(world) {
        return;
    }
    if !PRAYER_HOURS.contains(&(world.tick.div_euclid(HOUR) % 24)) {
        return;
    }
    for &(god, heads) in &sanctuaries.prayers {
        let stands = |s: &Stand| matches!(s.shape, Shape::Standing | Shape::Worn);
        let shrines = sanctuaries.shrines.iter().enumerate();
        let mine = shrines.filter(|(_, s)| s.god == god && stands(s));
        let Some((at, stand)) = mine.min_by_key(|(_, s)| s.built_of) else {
            continue;
        };
        let frame = frame(valley, stand.god, stand.built_of);
        // Only the idle: nobody's page says they were at work while they are
        // seen here.
        let faithful = |id: &&PersonId| {
            let trust = gods.faith(**id, god).map_or(0, |f| f.trust);
            let idle = matches!(
                world.person(**id).activity,
                Activity::Socialising | Activity::Playing | Activity::Resting
            );
            trust >= BELIEVES && idle && !all.contains_key(*id)
        };
        let mut going: Vec<PersonId> = world.residents.iter().filter(faithful).copied().collect();
        going.sort_by_key(|id| (world.person(*id).weak.is_some(), *id));
        for id in going
            .into_iter()
            .take((heads.max(0) as usize).min(MOST_PRAYING))
        {
            let station = station(valley, &frame, heart(stand.built_of), taken[at]);
            all.insert(id, (station.0, station.1, true));
            taken[at] += 1;
        }
    }
}

/// On the entity of a shrine: its place in `Gods::shrines`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShrineAt(pub usize);

/// What the entity was built to show.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
struct Drawn {
    stand: Stand,
    offerings: usize,
    feast: bool,
}

/// Where smoke leaves a shrine whose fires are kept.
#[derive(Component)]
pub(super) struct Fume(pub Vec3);

#[derive(Component)]
struct LampGlass;
/// A light that burns by night only.
#[derive(Component)]
struct NightLight;
#[derive(Component)]
pub struct Offering;

/// When the shrines have their entities.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Raised;

#[derive(Resource)]
struct Fires(Handle<StandardMaterial>);

fn setup(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.insert_resource(Fires(materials.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(14.0, 3.0, 0.3),
        ..default()
    })));
}

fn read(timeline: Res<Timeline>, mut sanctuaries: ResMut<Sanctuaries>) {
    let mut now = Sanctuaries::of(timeline.world());
    now.sim_prays |= sanctuaries.sim_prays;
    sanctuaries.set_if_neq(now);
}

/// A bowl of grain, a few loaves or a jar, as people leave them.
fn gift(kind: usize) -> Shell {
    const BOWL: Surf = Surf::new(Scan::Tiles, 1.0, [1.5, 0.8, 0.5]);
    const GRAIN: Surf = Surf::new(Scan::Thatch, 0.3, [4.2, 3.0, 1.2]);
    const BREAD: Surf = Surf::new(Scan::Clay, 0.4, [2.6, 1.5, 0.6]);
    const JAR: Surf = Surf::new(Scan::Tiles, 1.0, [0.8, 1.2, 1.6]);
    let mut s = Shell::default();
    match kind % 3 {
        0 => {
            let side = [(0.0, 0.0), (0.13, 0.0), (0.24, 0.13), (0.21, 0.13)];
            s.lathe(Vec3::ZERO, &side, 9, BOWL);
            let heap = [(0.21, 0.11), (0.12, 0.19), (0.0, 0.22)];
            s.lathe(Vec3::ZERO, &heap, 9, GRAIN);
        }
        1 => {
            let loaf = [(0.0, 0.0), (0.13, 0.01), (0.14, 0.06), (0.09, 0.11)];
            for at in [
                Vec3::new(-0.13, 0.0, 0.03),
                Vec3::new(0.13, 0.0, -0.02),
                Vec3::new(0.01, 0.08, 0.02),
            ] {
                s.lathe(at, &loaf, 8, BREAD);
                s.lathe(at, &[(0.09, 0.11), (0.0, 0.13)], 8, BREAD);
            }
        }
        _ => {
            let side = [
                (0.0, 0.0),
                (0.12, 0.0),
                (0.19, 0.17),
                (0.15, 0.31),
                (0.07, 0.37),
                (0.1, 0.43),
                (0.0, 0.43),
            ];
            s.lathe(Vec3::ZERO, &side, 9, JAR);
        }
    }
    s
}

fn lamp(color: Color, lumens: f32, range: f32) -> PointLight {
    PointLight {
        color,
        intensity: lumens,
        range,
        ..default()
    }
}

/// Give every shrine its entity and build again only what has changed.
fn raise(
    mut commands: Commands,
    timeline: Res<Timeline>,
    sanctuaries: Res<Sanctuaries>,
    kit: Res<Kit>,
    fires: Res<Fires>,
    mut meshes: ResMut<Assets<Mesh>>,
    standing: Query<(Entity, &ShrineAt, &Drawn, &OfLand)>,
) {
    let (valley, seed) = (timeline.valley(), timeline.world().seed);
    let of = OfLand::of(&timeline);
    let mut there: BTreeMap<usize, (Entity, Drawn, OfLand)> = standing
        .iter()
        .map(|(entity, at, built, of)| (at.0, (entity, *built, *of)))
        .collect();
    for (index, &stand) in sanctuaries.shrines.iter().enumerate() {
        let now = Drawn {
            stand,
            offerings: sanctuaries.offerings_at(index).min(12),
            feast: sanctuaries
                .feast
                .is_some_and(|f| f.shrine == Some(index as u32)),
        };
        if let Some((entity, was, land)) = there.remove(&index) {
            if was == now && land == of {
                continue;
            }
            commands.entity(entity).despawn();
        }
        let frame = frame(valley, stand.god, stand.built_of);
        let heart = heart(stand.built_of);
        let own = seed ^ (index as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let parts = shrine::shrine(valley.homeland, heart, stand.shape, own);
        let tended = stand.shape == Shape::Standing;
        let root = commands
            .spawn((ShrineAt(index), now, of, frame, Visibility::default()))
            .id();
        let part = |commands: &mut Commands, mesh: Handle<Mesh>, material: &Handle<Built>| {
            commands
                .spawn((
                    Mesh3d(mesh),
                    MeshMaterial3d(material.clone()),
                    ChildOf(root),
                ))
                .id()
        };
        let body = part(&mut commands, meshes.add(parts.body.mesh()), &kit.built);
        if !parts.far.is_empty() {
            commands.entity(body).insert(super::projects::range(FAR_M));
            let far = part(&mut commands, meshes.add(parts.far.mesh()), &kit.built);
            commands.entity(far).insert(super::projects::beyond(FAR_M));
        }
        if !parts.glass.is_empty() {
            commands.spawn((
                LampGlass,
                Mesh3d(meshes.add(parts.glass.mesh())),
                MeshMaterial3d(kit.glass.clone()),
                NotShadowCaster,
                super::projects::range(FAR_M),
                ChildOf(root),
            ));
        }
        if tended && !parts.embers.is_empty() {
            commands.spawn((
                Mesh3d(meshes.add(parts.embers.mesh())),
                MeshMaterial3d(fires.0.clone()),
                NotShadowCaster,
                super::projects::range(FAR_M),
                ChildOf(root),
            ));
        }
        if tended {
            // The lamps before the stone, or the glow of the bowls.
            let (at, light) = match heart {
                Heart::Trust => (
                    Vec3::new(0.0, 1.7, -1.8),
                    lamp(Color::srgb(1.0, 0.72, 0.42), 60_000.0, 11.0),
                ),
                Heart::Fear => (
                    parts.smoke.unwrap_or(Vec3::Y * 2.0) + Vec3::new(0.0, 0.3, -0.8),
                    lamp(Color::srgb(1.0, 0.38, 0.12), 140_000.0, 16.0),
                ),
            };
            commands.spawn((
                NightLight,
                light,
                Transform::from_translation(at),
                Visibility::Hidden,
                ChildOf(root),
            ));
            if let Some(smoke) = parts.smoke {
                commands
                    .entity(root)
                    .insert(Fume(frame.transform_point(smoke)));
            }
        }
        let feast = if now.feast { 12 } else { 0 };
        let lie = shrine::offerings(valley.homeland, heart);
        for (k, at) in lie.iter().take(now.offerings.max(feast)).enumerate() {
            commands.spawn((
                Offering,
                Mesh3d(meshes.add(gift(k).mesh())),
                MeshMaterial3d(kit.built.clone()),
                Transform::from_translation(*at).with_rotation(Quat::from_rotation_y(k as f32)),
                super::projects::range(FAR_M),
                ChildOf(root),
            ));
        }
    }
    for (entity, ..) in there.into_values() {
        commands.entity(entity).despawn();
    }
}

fn light(
    mut commands: Commands,
    timeline: Res<Timeline>,
    kit: Res<Kit>,
    glass: Query<Entity, With<LampGlass>>,
    mut lights: Query<&mut Visibility, With<NightLight>>,
) {
    let night = dark(timeline.date());
    let material = if night { &kit.lit } else { &kit.glass };
    for pane in &glass {
        commands
            .entity(pane)
            .insert(MeshMaterial3d(material.clone()));
    }
    let shown = if night {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut visibility in &mut lights {
        visibility.set_if_neq(shown);
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Sanctuaries>()
        .add_systems(Startup, setup)
        .add_systems(Leave, |mut all: ResMut<Sanctuaries>| *all = default())
        .add_systems(
            Update,
            read.run_if(hour_passed)
                .in_set(ReadVillage)
                .in_set(Phase::Show),
        )
        .add_systems(
            Update,
            (
                raise.run_if(resource_changed::<Sanctuaries>),
                ApplyDeferred,
                light.run_if(resource_changed::<Sanctuaries>.or_else(hour_passed)),
            )
                .chain()
                .in_set(Raised)
                .run_if(resource_exists::<Kit>)
                .after(ReadVillage)
                .in_set(Phase::Show),
        );
}

#[cfg(test)]
mod tests {
    use kepler_sim::{Homeland, Sim, Tradition, WithGods};

    use super::*;

    fn world() -> (World, Valley) {
        let sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        let valley = Valley::generate_in(Homeland::Valley, 7);
        (sim.world().clone(), valley)
    }

    fn stand(god: God, built_of: Feeling, shape: Shape) -> Stand {
        Stand {
            god,
            built_of,
            shape,
        }
    }

    fn shrine_of(built_of: Feeling, stage: Stage, condition: i32) -> Shrine {
        Shrine {
            god: God::You,
            built_of,
            stage,
            begun: 0,
            since: 0,
            condition,
            done: 30,
            wanted: 100,
            last_visit: 0,
            begun_by: EventId(0),
            event: EventId(0),
            parted: None,
        }
    }

    #[test]
    fn a_shrine_is_drawn_as_the_sim_has_it() {
        let of = |stage, condition| shape(&shrine_of(Feeling::Trust, stage, condition));
        assert_eq!(of(Stage::Building, 0), Shape::Rising(300));
        assert_eq!(of(Stage::Standing, 1000), Shape::Standing);
        assert_eq!(of(Stage::Standing, SOUND - 1), Shape::Worn);
        assert_eq!(of(Stage::Ruined, 0), Shape::Ruined);

        let (mut world, _) = world();
        assert!(Sanctuaries::of(&world).shrines.is_empty());
        let gods = world.gods.as_mut().expect("gods");
        gods.shrines
            .push(shrine_of(Feeling::Fear, Stage::Standing, 1000));
        let all = Sanctuaries::of(&world);
        let wanted = stand(God::You, Feeling::Fear, Shape::Standing);
        assert_eq!(all.shrines, [wanted]);
    }

    #[test]
    fn offerings_lie_at_one_shrine_of_their_god() {
        let mut all = Sanctuaries {
            shrines: vec![
                stand(God::You, Feeling::Fear, Shape::Standing),
                stand(God::You, Feeling::Trust, Shape::Standing),
                stand(God::Rival, Feeling::Trust, Shape::Ruined),
            ],
            offered: vec![God::You, God::Rival, God::You],
            ..default()
        };
        assert_eq!([0, 1, 2].map(|n| all.offerings_at(n)), [2, 0, 0]);
        all.shrines[0].shape = Shape::Ruined;
        assert_eq!(all.offerings_at(1), 2);
    }

    #[test]
    fn who_prays_stands_at_the_shrine_looking_at_it() {
        let (mut world, valley) = world();
        let all = Sanctuaries {
            shrines: vec![stand(God::You, Feeling::Trust, Shape::Standing)],
            ..default()
        };
        assert!(gathering(&world, &valley, &all).is_empty());
        let praying: Vec<PersonId> = world.residents.iter().copied().take(30).collect();
        for id in &praying {
            world.people[id.index()].place = Place::Shrine(0);
            world.people[id.index()].activity = Activity::Praying;
        }
        let at = gathering(&world, &valley, &all);
        assert_eq!(at.len(), 30);
        let middle = Vec2::from(valley.shrine(God::You, Feeling::Trust));
        let mut seen: Vec<Vec2> = Vec::new();
        for (spot, facing, _) in at.values() {
            let spot = Vec2::from(*spot);
            assert!((2.5..10.0).contains(&spot.distance(middle)), "{spot}");
            let way = (middle - spot).normalize();
            assert!(Vec2::from(*facing).normalize().dot(way) > 0.99);
            assert!(seen.iter().all(|o| o.distance(spot) > 0.5), "{spot}");
            seen.push(spot);
        }
    }

    /// Nothing is set by hand: the gods are believed in, prayed to and built for
    /// by the sim's own rules.
    #[test]
    fn in_a_played_world_people_stand_at_a_shrine_on_a_day_of_prayer() {
        let mut sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        let valley = Valley::generate_in(Homeland::Valley, 7);
        let mut seen = 0;
        for _ in 0..8 * 360 {
            sim.advance(DAY);
            let all = Sanctuaries::of(sim.world());
            if all.prayers.is_empty() || all.shrines.is_empty() || all.feast.is_some() {
                continue;
            }
            // The morning after the midnight at which it was told.
            let mut later = sim.clone();
            later.advance(9 * HOUR);
            let morning = later.world();
            let praying = gathering(morning, &valley, &all);
            for (id, station) in &praying {
                let doing = morning.person(*id).activity;
                let idle = matches!(
                    doing,
                    Activity::Socialising | Activity::Playing | Activity::Resting
                );
                assert!(!station.2 || idle, "{doing:?} and seen at prayer");
            }
            // Once the sim sends anybody, nobody else is shown.
            let mut sends = all.clone();
            sends.sim_prays = true;
            let sent = gathering(morning, &valley, &sends);
            assert!(sent.values().all(|s| !s.2));
            seen = seen.max(praying.values().filter(|s| s.2).count());
        }
        assert!(seen >= 5, "{seen} at prayer in eight years");
    }

    #[test]
    fn the_builders_work_at_the_shrine_that_rises() {
        let (_, valley) = world();
        let mut all = Sanctuaries {
            shrines: vec![stand(God::You, Feeling::Trust, Shape::Standing)],
            ..default()
        };
        let works = Works::default();
        assert!(building_site(&valley, &works, &all).is_none());
        all.shrines[0].shape = Shape::Rising(200);
        let Some(Task::Build(yard)) = building_site(&valley, &works, &all) else {
            panic!("no site");
        };
        let middle = Vec2::from(valley.shrine(God::You, Feeling::Trust));
        for k in 0..9 {
            let (at, _) = yard.spot(&valley, k as f32 / 8.0);
            let away = Vec2::from(at).distance(middle);
            assert!((3.0..8.0).contains(&away), "{away}");
        }
    }

    #[test]
    fn a_feast_gathers_as_many_of_the_idle_as_came() {
        let (mut world, valley) = world();
        for id in world.residents.clone() {
            world.people[id.index()].activity = Activity::Resting;
            world.people[id.index()].place = Place::Home;
        }
        let mut all = Sanctuaries {
            feast: Some(Feast {
                shrine: None,
                heads: 40,
            }),
            ..default()
        };
        assert_eq!(gathering(&world, &valley, &all).len(), 40);
        all.feast = None;
        assert!(gathering(&world, &valley, &all).is_empty());
    }

    #[test]
    fn the_ground_about_a_shrine_is_bare_and_a_path_leads_to_it() {
        let (_, valley) = world();
        let all = Sanctuaries {
            shrines: vec![stand(God::Rival, Feeling::Fear, Shape::Rising(0))],
            ..default()
        };
        let mut marks = Marks::default();
        mark(&mut marks, &valley, &all, 20);
        let at = valley.shrine(God::Rival, Feeling::Fear);
        assert_eq!(marks.yards, [(at, YARD_M)]);
        let end = marks.paths[0][1];
        assert!((end.distance(at.into()) - (YARD_M - 0.5)).abs() < 0.1);
        // The front looks to the square.
        let square = Vec2::from(valley.square);
        assert!(end.distance(square) < Vec2::from(at).distance(square));
    }
}
