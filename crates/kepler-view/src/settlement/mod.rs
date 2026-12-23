//! Settlement: homes, workshops, the square with its well and granary, lanes,
//! the footbridge, and the signs of life.
//!
//! A home plot that a household holds is a small house (four shapes, warm walls
//! and roofs picked from the plot index; a wing and a shed for large families)
//! whose door faces the square. A plot nobody ever held is plain grass. One
//! whose household left or died out stays grey and boarded up; who lived there
//! last is the sim's own record. Every such house carries
//! [`HouseholdMark`].
//!
//! Windows glow between dusk and dawn while somebody of the house is in and
//! awake. Chimneys smoke around the household's meals when there is food, and a
//! workshop's while a crafter works in it. The gold column beside the granary is
//! the common store against one year's need. Lanes and the look of buildings are
//! decoration.

mod build;
mod plan;

use std::collections::BTreeMap;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use kepler_sim::clock::Date;
use kepler_sim::ledger::Food;
use kepler_sim::people::{Activity, Place};
use kepler_sim::{HouseholdId, World};

use crate::bridge::{Phase, Timeline, day_passed, hour_passed};
use crate::space;

/// Which household lives, or last lived, in this home.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HouseholdMark(pub HouseholdId);

/// Household sizes from which a house gets a wing, and also a shed.
const WING_AT: usize = 5;
const SHED_AT: usize = 7;
/// The sim's meal hours; odd households run an hour late.
const MEAL_HOURS: [i64; 3] = [6, 12, 18];
/// A full granary column means food for this many days.
const FULL_DAYS: i64 = 360;
/// What a hundred people eat in a day, grams.
const EMPTY_NEED: i64 = 80_000;
const PUFFS_PER_CHIMNEY: usize = 4;
const MAX_PUFFS: usize = 240;
/// Seconds a puff takes to rise and vanish.
const PUFF_LIFE_S: f32 = 5.0;
const PUFF_RISE_M: f32 = 8.0;
const LAMPS: usize = 4;
const LAMP_LUMENS: f32 = 150_000.0;

/// Linear colours of window glow, the light it throws and lamplight.
const WINDOW: LinearRgba = LinearRgba::rgb(2.6, 1.05, 0.2);
const SPILL: LinearRgba = LinearRgba::rgb(0.3, 0.12, 0.025);
const LAMPLIGHT: LinearRgba = LinearRgba::rgb(1.0, 0.5, 0.16);

/// Sunset and sunrise by month, hours, near enough for lighting lamps.
const SUNSET: [f32; 12] = [
    16.4, 17.3, 18.1, 19.0, 19.7, 20.1, 20.0, 19.2, 18.1, 17.0, 16.2, 15.9,
];
const SUNRISE: [f32; 12] = [7.9, 7.2, 6.2, 5.2, 4.4, 4.1, 4.4, 5.1, 5.9, 6.7, 7.4, 7.9];

#[derive(Resource)]
struct Kit {
    solid: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    lit: Handle<StandardMaterial>,
    spill: Handle<StandardMaterial>,
    spill_mesh: Handle<Mesh>,
    houses: BTreeMap<plan::Shape, build::HouseMeshes>,
}

impl Kit {
    fn house(&mut self, meshes: &mut Assets<Mesh>, shape: plan::Shape) -> build::HouseMeshes {
        self.houses
            .entry(shape)
            .or_insert_with(|| build::house(shape).add_to(meshes))
            .clone()
    }
}

/// What a house currently looks like, and whose it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Dwelling {
    household: Option<HouseholdId>,
    shape: plan::Shape,
}

#[derive(Component)]
struct Home {
    plot: usize,
    shown: Dwelling,
    body: Entity,
    glass: Entity,
    /// Light on the ground round the house.
    spill: Entity,
}

/// Chimney tops that smoke right now, in render space.
#[derive(Resource, Default)]
struct Smoking(Vec<Vec3>);

#[derive(Component)]
struct Puff(usize);

#[derive(Component)]
struct WorkshopChimney {
    shop: usize,
    top: Vec3,
}

/// The gold column that shows the common store.
#[derive(Component)]
struct StoreColumn;

#[derive(Component)]
struct LampHead;

#[derive(Component)]
struct LampLight;

fn setup(
    mut commands: Commands,
    timeline: Res<Timeline>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let valley = timeline.valley();
    let solid = materials.add(StandardMaterial {
        perceptual_roughness: 0.95,
        reflectance: 0.2,
        ..default()
    });
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.10, 0.15, 0.22),
        perceptual_roughness: 0.2,
        ..default()
    });
    // Emissive light ignores exposure, so it glows whatever the sky does.
    let lit = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: WINDOW,
        ..default()
    });
    let spill = materials.add(StandardMaterial {
        base_color: SPILL.into(),
        unlit: true,
        alpha_mode: AlphaMode::Add,
        ..default()
    });

    let square = plan::Square::new(valley);
    let bridge = plan::Bridge::new(valley);
    for mesh in [
        build::square(valley),
        build::well(),
        build::granary(valley, &square),
        build::bridge(valley, &bridge),
    ] {
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(solid.clone())));
    }
    commands.spawn((
        StoreColumn,
        Mesh3d(meshes.add(build::store_column())),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.98, 0.70, 0.16),
            emissive: LinearRgba::rgb(0.05, 0.028, 0.0),
            perceptual_roughness: 0.8,
            ..default()
        })),
        Transform::from_translation(
            space::ground(valley, square.silo) + Vec3::Y * build::STORE_BASE,
        ),
    ));

    let shops = [build::workshop(0), build::workshop(1)].map(|m| meshes.add(m));
    for (i, &at) in valley.workshops.iter().enumerate() {
        let here = plan::facing_square(valley, at, plan::WORKSHOP_HALF);
        commands.spawn((
            Mesh3d(shops[i % 2].clone()),
            MeshMaterial3d(solid.clone()),
            here,
        ));
        commands.spawn(WorkshopChimney {
            shop: i,
            top: here.transform_point(build::WORKSHOP_CHIMNEY),
        });
    }

    let lamp_post = meshes.add(build::lamp_post());
    let lamp_head = meshes.add(build::lamp_head());
    for i in 0..LAMPS {
        commands.spawn((
            Mesh3d(lamp_post.clone()),
            MeshMaterial3d(solid.clone()),
            Transform::from_translation(space::ground(valley, square.lamp(i))),
            children![
                (
                    LampHead,
                    Mesh3d(lamp_head.clone()),
                    MeshMaterial3d(glass.clone()),
                ),
                (
                    LampLight,
                    PointLight {
                        color: LAMPLIGHT.into(),
                        intensity: LAMP_LUMENS,
                        range: 32.0,
                        ..default()
                    },
                    Visibility::Hidden,
                    Transform::from_xyz(0.0, build::LAMP_HEIGHT, 0.0),
                )
            ],
        ));
    }

    let puff = meshes.add(Sphere::new(1.0).mesh().uv(8, 6));
    let smoke = materials.add(StandardMaterial {
        base_color: Color::srgba(0.88, 0.86, 0.85, 0.45),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 1.0,
        ..default()
    });
    for i in 0..MAX_PUFFS {
        commands.spawn((
            Puff(i),
            Mesh3d(puff.clone()),
            MeshMaterial3d(smoke.clone()),
            NotShadowCaster,
            Visibility::Hidden,
        ));
    }

    commands.insert_resource(Kit {
        solid,
        glass,
        lit,
        spill,
        spill_mesh: meshes.add(build::spill()),
        houses: BTreeMap::new(),
    });
}

/// Who holds, or last held, each plot that was ever built on.
fn occupants(world: &World) -> Vec<Option<HouseholdId>> {
    let mut plots: Vec<_> = (0..world.land.home_plots)
        .map(|plot| world.last_holder(plot))
        .collect();
    let built = plots.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
    plots.truncate(built);
    plots
}

fn dwelling(world: &World, plot: usize, household: Option<HouseholdId>) -> Dwelling {
    let size = household
        .map(|id| world.household(id))
        .filter(|h| h.plot == Some(plot as u32))
        .map(|h| match h.members.len() {
            n if n >= SHED_AT => 2,
            n if n >= WING_AT => 1,
            _ => 0,
        });
    Dwelling {
        household,
        shape: plan::Shape::of(plot, size),
    }
}

/// Build, rebuild or re-mark houses so that they match the sim.
fn follow_homes(
    mut commands: Commands,
    timeline: Res<Timeline>,
    mut kit: ResMut<Kit>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut homes: Query<(Entity, &mut Home)>,
    mut lanes: Local<Option<(usize, Entity)>>,
) {
    let (world, valley) = (timeline.world(), timeline.valley());
    let mut plots = occupants(world);
    plots.truncate(valley.homes.len());
    let built = plots.len();

    let mut standing = vec![false; built];
    for (root, mut home) in &mut homes {
        let Some(&household) = plots.get(home.plot) else {
            continue;
        };
        standing[home.plot] = true;
        let now = dwelling(world, home.plot, household);
        if now == home.shown {
            continue;
        }
        let parts = kit.house(&mut meshes, now.shape);
        commands.entity(home.body).insert(Mesh3d(parts.body));
        commands.entity(home.glass).insert(Mesh3d(parts.glass));
        mark(&mut commands, root, now.household);
        home.shown = now;
    }
    for plot in (0..built).filter(|p| !standing[*p]) {
        let now = dwelling(world, plot, plots[plot]);
        let parts = kit.house(&mut meshes, now.shape);
        let here = plan::facing_square(valley, valley.homes[plot], now.shape.half());
        let body = commands
            .spawn((Mesh3d(parts.body), MeshMaterial3d(kit.solid.clone())))
            .id();
        let glass = commands
            .spawn((Mesh3d(parts.glass), MeshMaterial3d(kit.glass.clone())))
            .id();
        let spill = commands
            .spawn((
                Mesh3d(kit.spill_mesh.clone()),
                MeshMaterial3d(kit.spill.clone()),
                NotShadowCaster,
                Visibility::Hidden,
            ))
            .id();
        let home = Home {
            plot,
            shown: now,
            body,
            glass,
            spill,
        };
        let root = commands
            .spawn((home, here, Visibility::default()))
            .add_children(&[body, glass, spill])
            .id();
        mark(&mut commands, root, now.household);
    }

    // The lanes reach whatever has been built.
    if lanes.is_none_or(|(n, _)| n != built) {
        if let Some((_, old)) = *lanes {
            commands.entity(old).despawn();
        }
        let mesh = meshes.add(build::lanes(valley, built));
        let new = commands
            .spawn((Mesh3d(mesh), MeshMaterial3d(kit.solid.clone())))
            .id();
        *lanes = Some((built, new));
    }
}

fn mark(commands: &mut Commands, root: Entity, household: Option<HouseholdId>) {
    match household {
        Some(id) => commands.entity(root).insert(HouseholdMark(id)),
        None => commands.entity(root).remove::<HouseholdMark>(),
    };
}

fn dark(date: Date) -> bool {
    let month = usize::from(date.month - 1) % 12;
    let hour = f32::from(date.hour) + f32::from(date.minute) / 60.0;
    hour >= SUNSET[month] - 0.5 || hour < SUNRISE[month] + 0.4
}

/// Somebody of this house is in and awake.
fn up_at_home(world: &World, id: HouseholdId) -> bool {
    let h = world.household(id);
    h.is_resident()
        && h.members.iter().any(|p| {
            let p = world.person(*p);
            p.place == Place::Home && p.activity != Activity::Sleeping
        })
}

/// It is a mealtime of this house and there is something to eat.
fn cooking(world: &World, id: HouseholdId) -> bool {
    let h = world.household(id);
    if !h.is_resident() {
        return false;
    }
    let eating = h
        .members
        .iter()
        .any(|p| world.person(*p).activity == Activity::Eating);
    let local = (i64::from(Date::at(world.tick).hour) + 24 - i64::from(id.0 % 2)) % 24;
    eating || (MEAL_HOURS.contains(&local) && world.food.balance(Food::Pantry(id)) > 0)
}

/// Windows, lamps and the list of smoking chimneys.
fn follow_life(
    mut commands: Commands,
    timeline: Res<Timeline>,
    kit: Res<Kit>,
    homes: Query<(&Home, &Transform)>,
    shops: Query<&WorkshopChimney>,
    lamp_heads: Query<Entity, With<LampHead>>,
    mut lamp_lights: Query<&mut Visibility, With<LampLight>>,
    mut smoking: ResMut<Smoking>,
) {
    let world = timeline.world();
    let night = dark(Date::at(world.tick));
    smoking.0.clear();
    let mut homes: Vec<_> = homes.iter().collect();
    // The same chimneys every time, should the pool of puffs run short.
    homes.sort_by_key(|(h, _)| h.plot);
    for (home, here) in homes {
        let held = home.shown.household.filter(|_| home.shown.shape.lived());
        let lit = night && held.is_some_and(|id| up_at_home(world, id));
        let glass = if lit { &kit.lit } else { &kit.glass };
        commands
            .entity(home.glass)
            .insert(MeshMaterial3d(glass.clone()));
        commands.entity(home.spill).insert(shown(lit));
        if held.is_some_and(|id| cooking(world, id)) {
            smoking
                .0
                .push(here.transform_point(home.shown.shape.chimney()));
        }
    }

    // Crafters are spread over the workshops as the crowd draws them.
    let count = timeline.valley().workshops.len().max(1);
    for chimney in &shops {
        let working = world.residents.iter().any(|p| {
            let person = world.person(*p);
            person.place == Place::Workshop
                && person.activity == Activity::Working
                && p.index() % count == chimney.shop
        });
        if working {
            smoking.0.push(chimney.top);
        }
    }

    let awake = night
        && world
            .residents
            .iter()
            .any(|p| world.person(*p).activity != Activity::Sleeping);
    let glass = if awake { &kit.lit } else { &kit.glass };
    for head in &lamp_heads {
        commands.entity(head).insert(MeshMaterial3d(glass.clone()));
    }
    for mut light in &mut lamp_lights {
        light.set_if_neq(shown(awake));
    }
}

fn shown(yes: bool) -> Visibility {
    if yes {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

/// Share of a year's need in store, 0..=1. With nobody left to feed the measure
/// is a village of about a hundred.
fn fill(grams: i64, daily_need: i64) -> f32 {
    let need = if daily_need > 0 {
        daily_need
    } else {
        EMPTY_NEED
    };
    let year = need.saturating_mul(FULL_DAYS);
    (grams as f64 / year as f64).clamp(0.0, 1.0) as f32
}

fn follow_store(timeline: Res<Timeline>, mut column: Single<&mut Transform, With<StoreColumn>>) {
    let world = timeline.world();
    let fill = fill(world.food.balance(Food::Granary), world.daily_need());
    // Never quite flat, so that an empty store still shows its floor.
    let height = (fill * build::STORE_HEIGHT).max(0.05);
    if column.scale.y != height {
        column.scale.y = height;
    }
}

fn drift(
    time: Res<Time>,
    smoking: Res<Smoking>,
    mut puffs: Query<(&Puff, &mut Transform, &mut Visibility)>,
) {
    let t = time.elapsed_secs() / PUFF_LIFE_S;
    for (puff, mut at, mut visible) in &mut puffs {
        let chimney = puff.0 / PUFFS_PER_CHIMNEY;
        let Some(&top) = smoking.0.get(chimney) else {
            visible.set_if_neq(Visibility::Hidden);
            continue;
        };
        visible.set_if_neq(Visibility::Inherited);
        let step = (puff.0 % PUFFS_PER_CHIMNEY) as f32 / PUFFS_PER_CHIMNEY as f32;
        let age = (t + step + chimney as f32 * 0.37).fract();
        // Swells as it rises, then thins away to nothing.
        let size = (0.45 + 1.4 * age) * (1.0 - age.powi(4));
        at.translation = top + Vec3::new(3.5 * age * age, PUFF_RISE_M * age, 1.2 * age);
        at.scale = Vec3::splat(size);
    }
}

pub struct SettlementPlugin;

impl Plugin for SettlementPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Smoking>()
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    follow_homes.run_if(day_passed),
                    // A gift shows at once, even while paused.
                    follow_store.run_if(resource_changed::<Timeline>),
                    follow_life.run_if(hour_passed),
                    drift,
                )
                    .chain()
                    .in_set(Phase::Show),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;
    use kepler_sim::Sim;
    use kepler_sim::clock::{DAY, HOUR, YEAR};
    use kepler_sim::valley::Valley;

    #[test]
    fn the_store_column_is_a_year_of_food() {
        assert_eq!(fill(0, 1000), 0.0);
        assert_eq!(fill(180_000, 1000), 0.5);
        assert_eq!(fill(900_000, 1000), 1.0);
        assert!(fill(20_000_000, 0) < 0.8, "20 t is no full store");
    }

    #[test]
    fn lamps_wait_for_dusk() {
        let at = |month: i64, hour| dark(Date::at((month - 1) * 30 * DAY + hour * HOUR));
        assert!(!at(5, 12) && at(5, 21) && at(12, 16) && !at(6, 18));
    }

    /// The crowd stands five metres and more in front of a plot's centre.
    #[test]
    fn houses_leave_room_at_the_door() {
        for variant in 0..4 {
            for size in [None, Some(0), Some(2)] {
                let shape = plan::Shape {
                    variant,
                    wall: 0,
                    roof: 0,
                    size,
                };
                let mesh = build::house(shape).body;
                let Some(VertexAttributeValues::Float32x3(at)) =
                    mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                else {
                    panic!("no positions");
                };
                let front = at.iter().map(|p| p[2]).fold(f32::MIN, f32::max);
                assert!(front < 5.0, "{variant} {size:?}: {front}");
            }
        }
    }

    #[test]
    fn every_resident_household_has_a_house() {
        let mut sim = Sim::new(7);
        sim.advance(8 * YEAR + 21 * HOUR);
        let world = sim.world();
        let plots = occupants(world);
        for h in world.resident_households() {
            let plot = h.plot.expect("a resident has a plot") as usize;
            let d = dwelling(world, plot, plots[plot]);
            assert_eq!(d.household, Some(h.id));
            assert!(d.shape.lived());
        }
        let empty = (0..plots.len())
            .filter(|p| !dwelling(world, *p, plots[*p]).shape.lived())
            .count();
        assert_eq!(empty, plots.len() - world.resident_households().count());
        assert!(world.resident_households().any(|h| up_at_home(world, h.id)));
    }

    #[test]
    fn lanes_lead_to_the_square_and_the_deck_meets_the_banks() {
        let valley = Valley::generate(7);
        let tree = plan::lane_tree(&valley);
        for mut plot in 0..tree.len() {
            let mut steps = 0;
            while let Some(next) = tree[plot] {
                plot = next;
                steps += 1;
                assert!(steps <= tree.len(), "a lane goes round in circles");
            }
        }
        assert!(build::deck_lift(plan::BRIDGE_HALF_M) < 0.2);
        assert!(build::deck_lift(0.0) > 0.6);
    }
}
