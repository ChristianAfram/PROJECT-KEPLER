//! Lightning. When the land on screen logs a `LightningStruck` while the player
//! watches at a normal speed, a branching bolt comes down on what was struck,
//! with a short flash and thunder. With "less motion" there is no flash.
//!
//! The strikes are the sim's. The shape of the bolt is decoration, and so are
//! the far flashes of a downpour, which strike nothing and are logged nowhere.

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use kepler_sim::commands::Mark;
use kepler_sim::events::{Event, EventKind};
use kepler_sim::valley::Valley;
use kepler_sim::works::Works;

use crate::bridge::{Phase, Timeline};
use crate::moving::{Leave, OfLand};
use crate::screen::Screen;
use crate::settings::Settings;
use crate::settlement::plan::Square;
use crate::sound::{RACING, Thunder};
use crate::space;

/// A strike older than this when first seen went by unwatched, sim minutes.
const FRESH: i64 = 10;
/// Seconds a bolt stands, and a flash takes to die.
const BOLT_S: f32 = 0.55;
const FLASH_S: f32 = 0.45;
/// Where the bolt leaves the clouds, metres above what it strikes.
const CLOUD_M: f32 = 550.0;
/// Light of a flash on the land, lux.
const FLASH_LUX: f32 = 45_000.0;
/// Rain from which far flashes are seen, micrometres an hour.
const DOWNPOUR: i64 = 4_000;
/// Mean seconds from one far flash to the next.
const FAR_APART_S: f32 = 35.0;

/// How bright the sky is lit by lightning now, 0 to 1.
#[derive(Resource, Default)]
pub struct Flash(pub f32);

/// The flash that is dying: seconds since it began and its strength.
#[derive(Resource, Default)]
struct Burning(Option<(f32, f32)>);

#[derive(Component)]
struct Bolt {
    age: f32,
}

#[derive(Component)]
struct FlashLight;

/// Events already looked at: of which visit and how many.
#[derive(Resource, Default)]
struct Seen(Option<(u32, usize)>);

#[derive(Resource)]
struct Look(Handle<StandardMaterial>);

/// What a mark stands for, in valley metres, and how high above the ground the
/// bolt ends there.
fn target(valley: &Valley, works: &Works, mark: Mark) -> Option<([f32; 2], f32)> {
    match mark {
        Mark::Home(plot) => Some((*valley.homes.get(plot as usize)?, 4.0)),
        Mark::Work(index) => {
            let work = works.built.get(index as usize)?;
            Some((valley.site(work.kind, work.nth), 3.0))
        }
        Mark::Store => Some((Square::new(valley).silo, 3.0)),
    }
}

fn strikes<'a>(events: impl Iterator<Item = &'a Event>, tick: i64) -> Vec<(Mark, u64)> {
    events
        .filter(|e| tick - e.tick <= FRESH)
        .filter_map(|e| match e.kind {
            EventKind::LightningStruck { mark } => Some((mark, e.tick.unsigned_abs())),
            _ => None,
        })
        .collect()
}

/// Repeatable numbers for the shape of a bolt (xorshift).
struct Dice(u64);

impl Dice {
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    fn about(&mut self) -> Vec3 {
        Vec3::new(self.unit() - 0.5, self.unit() - 0.5, self.unit() - 0.5) * 2.0
    }
}

/// A jagged way from `from` to `to`: each stretch is bent in its middle, again
/// and again.
fn jagged(from: Vec3, to: Vec3, halvings: u32, dice: &mut Dice) -> Vec<Vec3> {
    let mut way = vec![from, to];
    for _ in 0..halvings {
        let mut finer = vec![way[0]];
        for pair in way.windows(2) {
            let bend = dice.about() * pair[0].distance(pair[1]) * 0.22;
            finer.push(pair[0].midpoint(pair[1]) + bend * Vec3::new(1.0, 0.4, 1.0));
            finer.push(pair[1]);
        }
        way = finer;
    }
    way
}

/// The bolt as two crossed ribbons, so that it shows from every side. It starts
/// at the origin's `CLOUD_M` and ends at the origin.
fn bolt(seed: u64) -> Mesh {
    let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut ribbon = |way: &[Vec3], wide: f32, narrow: f32| {
        for (n, pair) in way.windows(2).enumerate() {
            let along = pair[1] - pair[0];
            // Across the stretch both ways, so that one of the two faces any eye.
            for toward in [Vec3::X, Vec3::Z] {
                let side = along.cross(toward).normalize_or(Vec3::Y);
                let width = |k: usize| wide.lerp(narrow, k as f32 / way.len() as f32);
                let first = positions.len() as u32;
                for (at, half) in [(pair[0], width(n)), (pair[1], width(n + 1))] {
                    positions.push((at - side * half).to_array());
                    positions.push((at + side * half).to_array());
                }
                indices.extend([0, 1, 3, 0, 3, 2].map(|k| first + k));
            }
        }
    };
    let top = Vec3::new(dice.about().x * 130.0, CLOUD_M, dice.about().z * 130.0);
    let main = jagged(top, Vec3::ZERO, 7, &mut dice);
    ribbon(&main, 1.1, 0.45);
    // Branches leave it in its lower half, where they are seen.
    for branch in 0..6 {
        let at = main.len() / 2 + branch * main.len() / 14;
        let from = main[at + (dice.unit() * 8.0) as usize];
        let out = dice.about().with_y(-0.4 - dice.unit()).normalize();
        let to = from + out * from.y * (0.3 + 0.35 * dice.unit());
        let to = to.with_y(to.y.max(from.y * 0.3));
        ribbon(&jagged(from, to, 5, &mut dice), 0.5, 0.08);
    }
    let count = positions.len();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; count])
    .with_inserted_indices(Indices::U32(indices))
}

fn setup(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.insert_resource(Look(materials.add(StandardMaterial {
        base_color: Color::linear_rgb(14.0, 15.0, 22.0),
        unlit: true,
        cull_mode: None,
        fog_enabled: false,
        ..default()
    })));
}

/// Look for strikes the player has not seen yet.
fn watch(
    mut commands: Commands,
    timeline: Res<Timeline>,
    screen: Option<Res<Screen>>,
    settings: Option<Res<Settings>>,
    look: Res<Look>,
    mut seen: ResMut<Seen>,
    mut burning: ResMut<Burning>,
    mut thunder: MessageWriter<Thunder>,
    camera: Query<&Transform, With<Camera3d>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let world = timeline.world();
    let events = &world.events;
    let visit = timeline.visit();
    let before = seen.0.replace((visit, events.len()));
    // What happened before the player first looked is not shown.
    let Some((seen_visit, count)) = before else {
        return;
    };
    let watching = screen.is_none_or(|s| *s == Screen::Playing) && timeline.speed() <= RACING;
    if seen_visit != visit || count >= events.len() || !watching {
        return;
    }
    let valley = timeline.valley();
    let calm = settings.is_some_and(|s| s.calm);
    let eye = camera.iter().next().map(|t| t.translation);
    for (mark, tick) in strikes(events.iter().skip(count), world.tick) {
        let Some((at, up)) = target(valley, &world.works, mark) else {
            continue;
        };
        let foot = space::ground(valley, at) + Vec3::Y * up;
        commands.spawn((
            Bolt { age: 0.0 },
            Mesh3d(meshes.add(bolt(valley.seed ^ tick))),
            MeshMaterial3d(look.0.clone()),
            Transform::from_translation(foot),
            NotShadowCaster,
            OfLand::of(&timeline),
        ));
        if !calm {
            burning.0 = Some((0.0, 1.0));
        }
        let away = eye.map_or(300.0, |e| e.distance(foot));
        thunder.write(Thunder {
            loud: 1.0 / (1.0 + away / 900.0),
            after_s: (away / 343.0).min(2.5),
        });
    }
}

/// The far flashes of a downpour.
fn far_off(
    time: Res<Time<Real>>,
    timeline: Res<Timeline>,
    screen: Option<Res<Screen>>,
    settings: Option<Res<Settings>>,
    mut dice: Local<Option<Dice>>,
    mut burning: ResMut<Burning>,
    mut thunder: MessageWriter<Thunder>,
) {
    let calm = settings.is_some_and(|s| s.calm);
    let speed = timeline.speed();
    if calm
        || speed == 0
        || speed > RACING
        || screen.is_some_and(|s| *s != Screen::Playing)
        || timeline.world().weather.rain_um_h < DOWNPOUR
    {
        return;
    }
    let dice = dice.get_or_insert(Dice(0x2545_F491_4F6C_DD1D));
    if dice.unit() >= time.delta_secs().min(0.1) / FAR_APART_S {
        return;
    }
    burning.0 = Some((0.0, 0.3 + 0.2 * dice.unit()));
    thunder.write(Thunder {
        loud: 0.25,
        after_s: 2.0 + 4.0 * dice.unit(),
    });
}

/// Two strokes close upon each other, then dark.
fn flicker(age: f32) -> f32 {
    let stroke = |from: f32| {
        let t = age - from;
        if t < 0.0 { 0.0 } else { (-t * 14.0).exp() }
    };
    (stroke(0.0) + 0.8 * stroke(0.16)).min(1.0)
}

fn die(
    mut commands: Commands,
    time: Res<Time<Real>>,
    settings: Option<Res<Settings>>,
    mut burning: ResMut<Burning>,
    mut flash: ResMut<Flash>,
    mut bolts: Query<(Entity, &mut Bolt, &mut Visibility)>,
    mut lights: Query<(Entity, &mut DirectionalLight), With<FlashLight>>,
) {
    let dt = time.delta_secs().min(0.1);
    let calm = settings.is_some_and(|s| s.calm);
    for (entity, mut bolt, mut visibility) in &mut bolts {
        // With less motion it stands steady instead of flickering.
        let dark = !calm && (0.09..0.16).contains(&bolt.age);
        visibility.set_if_neq(if dark {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
        bolt.age += dt;
        if bolt.age > BOLT_S {
            commands.entity(entity).despawn();
        }
    }
    let now = match &mut burning.0 {
        Some((age, strength)) if !calm => {
            let now = *strength * flicker(*age);
            *age += dt;
            if *age > FLASH_S {
                burning.0 = None;
            }
            now
        }
        _ => 0.0,
    };
    if flash.0 != now {
        flash.0 = now;
    }
    if let Ok((entity, mut light)) = lights.single_mut() {
        if burning.0.is_none() {
            commands.entity(entity).despawn();
        } else {
            light.illuminance = FLASH_LUX * now;
        }
    } else if burning.0.is_some() {
        commands.spawn((
            FlashLight,
            DirectionalLight {
                color: Color::linear_rgb(0.7, 0.78, 1.0),
                illuminance: FLASH_LUX * now,
                ..default()
            },
            Transform::default().looking_to(Vec3::new(0.3, -1.0, 0.2), Vec3::Y),
        ));
    }
}

/// Everything apart from what needs a graphics card.
pub fn register(app: &mut App) {
    app.init_resource::<Flash>()
        .init_resource::<Burning>()
        .init_resource::<Seen>()
        .add_message::<Thunder>()
        .add_systems(Startup, setup)
        .add_systems(Leave, |mut seen: ResMut<Seen>| seen.0 = None)
        .add_systems(Update, (watch, far_off, die).chain().in_set(Phase::Show));
}

#[cfg(test)]
mod tests {
    use kepler_sim::commands::Command;

    use super::*;
    use crate::bridge::{Moment, world_in};

    fn app(speed: u32, calm: bool) -> App {
        let noon = Moment {
            years: 0,
            date: [6, 1],
            hour: 12,
            rain: false,
        };
        let mut timeline = Timeline::of(world_in(kepler_sim::Homeland::Valley, 7, noon));
        timeline.set_speed(speed);
        let mut settings = Settings::default();
        settings.calm = calm;
        let mut app = App::new();
        app.insert_resource(timeline)
            .insert_resource(settings)
            .init_resource::<Time<Real>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>();
        register(&mut app);
        app.update();
        app
    }

    /// Strike and run one frame: bolts, flash lights and claps of thunder.
    fn strike(app: &mut App, at: Mark) -> (usize, usize, usize) {
        app.world_mut()
            .resource_mut::<Timeline>()
            .command(Command::Strike { at });
        app.update();
        let world = app.world_mut();
        let bolts = world.query::<&Bolt>().iter(world).count();
        let lights = world.query::<&FlashLight>().iter(world).count();
        let claps = world.resource::<Messages<Thunder>>().len();
        (bolts, lights, claps)
    }

    #[test]
    fn a_strike_shows_a_bolt_flashes_and_thunders() {
        let mut app = app(1, false);
        assert_eq!(strike(&mut app, Mark::Store), (1, 1, 1));
    }

    #[test]
    fn less_motion_has_no_flash() {
        let mut app = app(0, true);
        assert_eq!(strike(&mut app, Mark::Store), (1, 0, 1));
        assert_eq!(app.world().resource::<Flash>().0, 0.0);
    }

    #[test]
    fn nothing_is_shown_while_the_days_race() {
        let mut app = app(100, false);
        assert_eq!(strike(&mut app, Mark::Store), (0, 0, 0));
    }

    #[test]
    fn the_bolt_comes_down_on_what_was_struck() {
        let app = app(1, false);
        let timeline = app.world().resource::<Timeline>();
        let (valley, works) = (timeline.valley(), &timeline.world().works);
        let home = target(valley, works, Mark::Home(3)).map(|t| t.0);
        assert_eq!(home, Some(valley.homes[3]));
        let store = target(valley, works, Mark::Store).map(|t| t.0);
        assert_eq!(store, Some(Square::new(valley).silo));
        assert_eq!(target(valley, works, Mark::Work(999)), None);
        for (index, work) in works.built.iter().enumerate() {
            let at = target(valley, works, Mark::Work(index as u32)).map(|t| t.0);
            assert_eq!(at, Some(valley.site(work.kind, work.nth)));
        }
        // It reaches from the clouds to the thing itself.
        let mesh = bolt(1);
        let points = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(|a| a.as_float3())
            .unwrap();
        let low = points.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
        let high = points.iter().map(|p| p[1]).fold(0.0, f32::max);
        assert!(low.abs() < 2.0 && high > 500.0, "{low} to {high}");
    }
}
