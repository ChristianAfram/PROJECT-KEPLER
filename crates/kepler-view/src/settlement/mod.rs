//! Settlement: homes, workshops, the square with its well and granary, lanes,
//! the footbridge, and the signs of life.
//!
//! A home plot that a household holds is a house of the homeland (picked from
//! the plot index; a wing and a shed for large families) whose door faces the
//! square, with its yard. A plot nobody ever held is bare. A house whose
//! household left or died out is holed and boarded, and what grows or blows
//! gathers round it; who lived there last is the sim's own record. Every such
//! house carries [`HouseholdMark`]. What each homeland builds is one table,
//! [`ways`]: cottages here, mud houses in [`desert`], log houses in [`woods`],
//! turf houses in [`snow`].
//!
//! Windows glow between dusk and dawn while somebody of the house is in and
//! awake. Chimneys, ovens or smoke holes smoke around the household's meals
//! when there is food, and a workshop's while a crafter works in it. The grain
//! in the open store beside the barn is the common store against one year's
//! need. Lanes, clutter and the look of buildings are decoration.
//!
//! What the village builds is in [`projects`]; a burnt house stands black until
//! it is rebuilt and smoulders for some days, see [`fire`].

pub mod contact;
mod cottage;
mod desert;
mod fire;
pub mod green;
mod lands;
pub(crate) mod mesh;
pub mod plan;
pub mod projects;
pub(crate) mod props;
mod roof;
pub mod shrine;
pub mod shrines;
mod smoke;
mod snow;
mod square;
mod tools;
mod wall;
mod wear;
mod woods;
mod works;
pub mod yard;

pub use lands::{Ways, ways};
pub(crate) use props::{SHAFT_M, WHEEL_M, bundle, cart_load, handcart, handcart_wheels, signpost};

use std::collections::BTreeMap;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use kepler_sim::clock::{DAY, Date};
use kepler_sim::ledger::Food;
use kepler_sim::people::{Activity, Place};
use kepler_sim::valley::Valley;
use kepler_sim::works::Works;
use kepler_sim::{Homeland, HouseholdId, World};

use self::green::Green;
use self::projects::{Forge, ReadVillage, Village};
use self::props::Prop;
use self::shrines::Sanctuaries;
use self::smoke::Smoking;
use self::tools::Garden;
use self::wear::Aging;
use crate::bridge::{Phase, Timeline, day_passed, hour_passed};
use crate::moving::{ArriveSet, Leave, OfLand, Visited, on_arrival};
use crate::scans::{Built, Scans};
use crate::space;
use crate::worn::Worn;

/// Which household lives, or last lived, in this home.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HouseholdMark(pub HouseholdId);

/// The sim's meal hours; odd households run an hour late.
const MEAL_HOURS: [i64; 3] = [6, 12, 18];
/// A full granary column means food for this many days.
const FULL_DAYS: i64 = 360;
/// What a hundred people eat in a day, grams.
const EMPTY_NEED: i64 = 80_000;
const LAMPS: usize = 4;
const LAMP_LUMENS: f32 = 90_000.0;
/// Light thrown out of a lit window onto the wall and the ground.
const WINDOW_LUMENS: f32 = 14_000.0;
/// Where the light version of a house takes over, metres.
const HOUSE_FAR_M: (f32, f32) = (190.0, 215.0);

/// Linear colours of window glow and lamplight.
const WINDOW: LinearRgba = LinearRgba::rgb(3.2, 1.45, 0.34);
const LAMPLIGHT: LinearRgba = LinearRgba::rgb(1.0, 0.5, 0.16);

/// Sunset and sunrise by month, hours, near enough for lighting lamps.
const SUNSET: [f32; 12] = [
    16.4, 17.3, 18.1, 19.0, 19.7, 20.1, 20.0, 19.2, 18.1, 17.0, 16.2, 15.9,
];
const SUNRISE: [f32; 12] = [7.9, 7.2, 6.2, 5.2, 4.4, 4.1, 4.4, 5.1, 5.9, 6.7, 7.4, 7.9];

/// The meshes of one kind of house.
#[derive(Clone)]
struct HouseMeshes {
    near: Handle<Mesh>,
    far: Handle<Mesh>,
    glass: Handle<Mesh>,
}

#[derive(Resource)]
struct Kit {
    ways: &'static Ways,
    built: Handle<Built>,
    glass: Handle<StandardMaterial>,
    lit: Handle<StandardMaterial>,
    /// By shape, and whether it has burnt.
    houses: BTreeMap<(plan::Shape, bool), HouseMeshes>,
    props: BTreeMap<Prop, Handle<Mesh>>,
    /// What all the gardens look like now.
    garden: Garden,
    ground: yard::Ground,
}

impl Kit {
    fn prop(&mut self, meshes: &mut Assets<Mesh>, prop: Prop) -> Handle<Mesh> {
        let garden = self.garden;
        self.props
            .entry(prop)
            .or_insert_with(|| meshes.add(shell_of(prop, garden).mesh()))
            .clone()
    }

    fn house(
        &mut self,
        meshes: &mut Assets<Mesh>,
        land: Homeland,
        shape: plan::Shape,
        burnt: bool,
    ) -> HouseMeshes {
        self.houses
            .entry((shape, burnt))
            .or_insert_with(|| {
                let mut house = (self.ways.house)(shape);
                if burnt {
                    house = fire::charred(house, shape, self.ways, land);
                }
                HouseMeshes {
                    near: meshes.add(house.near.mesh()),
                    far: meshes.add(house.far.mesh()),
                    glass: meshes.add(house.glass.mesh()),
                }
            })
            .clone()
    }
}

/// The gardens go with the season, all else stays as it is.
fn shell_of(prop: Prop, garden: Garden) -> mesh::Shell {
    if prop == Prop::VegBed {
        let mut shell = mesh::Shell::default();
        tools::garden(&mut shell, garden);
        shell
    } else {
        prop.shell()
    }
}

/// What a house currently looks like, and whose it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Dwelling {
    household: Option<HouseholdId>,
    lot: yard::Lot,
    burnt: bool,
}

/// A line of washing, and the number its days are rolled from.
#[derive(Component)]
struct Line(i32);

#[derive(Component)]
struct Home {
    plot: usize,
    shown: Dwelling,
    near: Entity,
    far: Entity,
    glass: Entity,
    /// The light that falls out of its windows.
    light: Entity,
    yard: Vec<Entity>,
}

#[derive(Component)]
struct WorkshopChimney {
    shop: usize,
    top: Vec3,
}

/// The grain that shows the common store.
#[derive(Component)]
struct StoreColumn;

/// Something that stands on the square, see [`square`].
#[derive(Component)]
struct OnSquare;

#[derive(Component)]
struct LampHead;

#[derive(Component)]
struct LampLight;

/// Uneven candle and hearth light, one cell per window.
fn window_glow() -> Image {
    const CELL: usize = 32;
    const STRENGTH: [f32; 8] = [1.0, 0.5, 0.8, 0.28, 0.9, 0.42, 0.65, 0.18];
    let (w, h) = (CELL * wall::PANES.0, CELL * wall::PANES.1);
    let data = (0..w * h)
        .flat_map(|i| {
            let (x, y) = (i % w, i / w);
            let cell = x / CELL + wall::PANES.0 * (y / CELL);
            let p = Vec2::new((x % CELL) as f32, (y % CELL) as f32) / CELL as f32;
            // The fire or candle sits low and to one side.
            let flame = Vec2::new(0.25 + 0.5 * mesh::hash(cell as i32, 1), 0.72);
            let glow = (1.15 - p.distance(flame)).clamp(0.12, 1.0);
            // A cloth hangs over part of some windows.
            let cloth = if cell % 3 == 1 && p.x > 0.6 {
                0.35
            } else {
                1.0
            };
            let grain = 1.0 + 0.2 * mesh::noise(p.x * 7.0 + cell as f32 * 3.0, p.y * 7.0);
            let v = (STRENGTH[cell % STRENGTH.len()] * glow * cloth * grain).clamp(0.0, 1.0);
            let byte = |v: f32| (v * 255.0) as u8;
            [byte(v.sqrt()), byte(v.sqrt() * 0.93), byte(v * 0.8), 255]
        })
        .collect();
    Image::new(
        Extent3d {
            width: w as u32,
            height: h as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn setup(
    mut commands: Commands,
    timeline: Res<Timeline>,
    scans: Res<Scans>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let valley = timeline.valley();
    let built = scans.built.clone();
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.07, 0.085, 0.10),
        perceptual_roughness: 0.12,
        reflectance: 0.6,
        ..default()
    });
    // Emissive light ignores exposure, so it glows whatever the sky does.
    let lit = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: WINDOW,
        emissive_texture: Some(images.add(window_glow())),
        ..default()
    });

    let square = plan::Square::new(valley);
    let bridge = plan::Bridge::new(valley);
    let barn = plan::facing_square(valley, square.barn, works::BARN_HALF);
    let crib = plan::facing_square(valley, square.silo, works::CRIB_HALF);
    let well = Transform::from_translation(space::ground(valley, valley.square));
    let ways = lands::ways(valley.homeland);
    let of = OfLand::of(&timeline);
    for (turn, (shell, here)) in [
        ((ways.well)(), well),
        ((ways.hall)(), barn),
        ((ways.store)(), crib),
        (works::bridge(valley, &bridge), Transform::IDENTITY),
    ]
    .into_iter()
    .enumerate()
    {
        let mut building = commands.spawn((
            Mesh3d(meshes.add(shell.mesh())),
            MeshMaterial3d(built.clone()),
            here,
            of,
        ));
        // The bridge has no foot on the ground that rain could splash.
        if turn < 3 {
            building.insert(Aging {
                since: 0,
                turn: turn as i32,
            });
        }
    }
    commands.spawn((
        StoreColumn,
        of,
        Mesh3d(meshes.add(works::heap(ways.bin.half, ways.bin.height).mesh())),
        MeshMaterial3d(built.clone()),
        crib.mul_transform(Transform::from_xyz(0.0, ways.bin.base, 0.0)),
    ));

    let shops = [0, 1].map(|k| meshes.add((ways.workshop)(k).mesh()));
    for (i, &at) in valley.workshops.iter().enumerate() {
        let here = plan::facing_square(valley, at, plan::WORKSHOP_HALF);
        commands.spawn((
            Mesh3d(shops[i % 2].clone()),
            MeshMaterial3d(built.clone()),
            here,
            of,
            Aging {
                since: 0,
                turn: 10 + i as i32,
            },
        ));
        let chimney = WorkshopChimney {
            shop: i,
            top: here.transform_point(ways.workshop_smoke),
        };
        commands.spawn((chimney, of));
    }

    let lamp_post = meshes.add(works::lamp_post().mesh());
    let lamp_head = meshes.add(works::lamp_head().mesh());
    for i in 0..LAMPS {
        commands.spawn((
            of,
            Mesh3d(lamp_post.clone()),
            MeshMaterial3d(built.clone()),
            Transform::from_translation(space::ground(valley, square.lamp(i))),
            children![
                (
                    LampHead,
                    Mesh3d(lamp_head.clone()),
                    MeshMaterial3d(glass.clone()),
                    NotShadowCaster,
                ),
                (
                    LampLight,
                    PointLight {
                        color: LAMPLIGHT.into(),
                        intensity: LAMP_LUMENS,
                        range: 24.0,
                        ..default()
                    },
                    Visibility::Hidden,
                    Transform::from_xyz(0.0, works::LAMP_HEIGHT, 0.0),
                )
            ],
        ));
    }

    commands.insert_resource(Kit {
        ways,
        built,
        glass,
        lit,
        houses: BTreeMap::new(),
        props: BTreeMap::new(),
        garden: garden(&timeline),
        ground: yard::Ground::new(valley, 0),
    });
}

fn garden(timeline: &Timeline) -> Garden {
    Garden::in_month(timeline.valley().homeland, timeline.date().month)
}

/// The gardens of the month: every bed shows the same mesh, so only that changes.
fn tend(timeline: Res<Timeline>, mut kit: ResMut<Kit>, mut meshes: ResMut<Assets<Mesh>>) {
    let now = garden(&timeline);
    if kit.garden == now {
        return;
    }
    kit.garden = now;
    if let Some(bed) = kit.props.get(&Prop::VegBed) {
        let _ = meshes.insert(bed, shell_of(Prop::VegBed, now).mesh());
    }
}

/// Washing out and in.
fn hang(timeline: Res<Timeline>, mut lines: Query<(&Line, &mut Visibility)>) {
    let world = timeline.world();
    let (day, hour) = (world.tick / DAY, timeline.date().hour);
    for (line, mut seen) in &mut lines {
        let hung = yard::hung(line.0, day, hour, world.weather.rain_um_h);
        seen.set_if_neq(shown(hung));
    }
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

/// Plots that were ever built on, as far as the valley has them.
pub fn built(world: &World, valley: &Valley) -> usize {
    occupants(world).len().min(valley.homes.len())
}

/// All that the village leaves on its ground: the lanes reach whatever has been
/// built, and every yard is as it is kept.
pub(crate) fn marks(
    world: &World,
    valley: &Valley,
    works: &Works,
    sanctuaries: Option<&Sanctuaries>,
) -> projects::Marks {
    let mut plots = occupants(world);
    plots.truncate(valley.homes.len());
    let built = plots.len();
    let mut marks = projects::marks(valley, works, built);
    marks.green = Green::of(world, built);
    marks.lots = plots
        .into_iter()
        .enumerate()
        .map(|(plot, household)| {
            let burnt = works.is_burnt(plot as u32);
            yard::Lot::of(world, plot, household, burnt).marks()
        })
        .collect();
    if let Some(sanctuaries) = sanctuaries {
        shrines::mark(&mut marks, valley, sanctuaries, built);
    }
    marks
}

fn dwelling(world: &World, plot: usize, household: Option<HouseholdId>, burnt: bool) -> Dwelling {
    Dwelling {
        household,
        lot: yard::Lot::of(world, plot, household, burnt),
        burnt,
    }
}

/// Since when a house stands, as far as the sim tells.
fn aging(world: &World, dwelling: &Dwelling) -> Aging {
    let home = dwelling.household.map(|id| world.household(id));
    Aging {
        since: home.map_or(0, |h| yard::since(world, h)),
        turn: dwelling.lot.seed,
    }
}

/// Build, rebuild or re-mark houses so that they match the sim.
fn follow_homes(
    mut commands: Commands,
    timeline: Res<Timeline>,
    mut kit: ResMut<Kit>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut homes: Query<(Entity, &mut Home)>,
    mut worn: ResMut<Worn>,
    mut images: ResMut<Assets<Image>>,
    village: Res<Village>,
    sanctuaries: Option<Res<Sanctuaries>>,
    on_square: Query<Entity, With<OnSquare>>,
    mut furnished: Local<Visited<Option<(usize, Green, square::Fittings)>>>,
) {
    let (world, valley) = (timeline.world(), timeline.valley());
    let look = |plot: usize, household| {
        dwelling(world, plot, household, village.works.is_burnt(plot as u32))
    };
    let mut plots = occupants(world);
    plots.truncate(valley.homes.len());
    let built = plots.len();
    // A new house moves lanes, so every yard is looked over again.
    let aged = kit.ground.built != built;
    if aged {
        kit.ground = yard::Ground::new(valley, built);
    }

    let marks = marks(world, valley, &village.works, sanctuaries.as_deref());
    let fittings = square::Fittings::of(world, marks.green);
    let now = (built, marks.green, fittings);
    if furnished.of(&timeline).replace(now) != Some(now) {
        for old in &on_square {
            commands.entity(old).despawn();
        }
        let over = marks.over_square(valley, built);
        let sets = square::layout(valley, marks.green, &over, fittings, kit.ways.paved);
        fit_out(&mut commands, &mut kit, &mut meshes, &timeline, &sets);
    }
    worn.set_works(marks);
    worn.follow(valley, built, &mut images);

    let mut standing = vec![false; built];
    for (root, mut home) in &mut homes {
        let Some(&household) = plots.get(home.plot) else {
            continue;
        };
        standing[home.plot] = true;
        let now = look(home.plot, household);
        if now == home.shown && !aged {
            continue;
        }
        let parts = kit.house(&mut meshes, valley.homeland, now.lot.shape, now.burnt);
        commands.entity(home.glass).insert(shown(!now.burnt));
        let aging = aging(world, &now);
        commands
            .entity(home.near)
            .insert((Mesh3d(parts.near), aging));
        commands.entity(home.far).insert((Mesh3d(parts.far), aging));
        commands.entity(home.glass).insert(Mesh3d(parts.glass));
        for thing in home.yard.drain(..) {
            commands.entity(thing).despawn();
        }
        let here = plan::facing_square(valley, valley.homes[home.plot], now.lot.shape.half());
        home.yard = furnish(
            &mut commands,
            &mut kit,
            &mut meshes,
            valley,
            home.plot,
            &now.lot,
            here,
        );
        commands.entity(root).add_children(&home.yard);
        mark(&mut commands, root, now.household);
        home.shown = now;
    }
    for plot in (0..built).filter(|p| !standing[*p]) {
        let now = look(plot, plots[plot]);
        let parts = kit.house(&mut meshes, valley.homeland, now.lot.shape, now.burnt);
        let here = plan::facing_square(valley, valley.homes[plot], now.lot.shape.half());
        let aging = aging(world, &now);
        let level = |mesh: Handle<Mesh>, from: (f32, f32), to: (f32, f32)| {
            (
                Mesh3d(mesh),
                MeshMaterial3d(kit.built.clone()),
                VisibilityRange {
                    start_margin: from.0..from.1,
                    end_margin: to.0..to.1,
                    use_aabb: false,
                },
                aging,
            )
        };
        let near = commands
            .spawn(level(parts.near, (0.0, 0.0), HOUSE_FAR_M))
            .id();
        let far = commands
            .spawn(level(parts.far, HOUSE_FAR_M, (1e6, 1e6)))
            .id();
        let glass = commands
            .spawn((
                Mesh3d(parts.glass),
                MeshMaterial3d(kit.glass.clone()),
                NotShadowCaster,
                shown(!now.burnt),
            ))
            .id();
        let light = commands
            .spawn((
                PointLight {
                    color: LAMPLIGHT.into(),
                    intensity: WINDOW_LUMENS,
                    range: 9.0,
                    ..default()
                },
                Visibility::Hidden,
                window_light(kit.ways, now.lot.shape),
            ))
            .id();
        let yard = furnish(
            &mut commands,
            &mut kit,
            &mut meshes,
            valley,
            plot,
            &now.lot,
            here,
        );
        let home = Home {
            plot,
            shown: now,
            near,
            far,
            glass,
            light,
            yard: yard.clone(),
        };
        let root = commands
            .spawn((home, here, Visibility::default(), OfLand::of(&timeline)))
            .add_children(&[near, far, glass, light])
            .add_children(&yard)
            .id();
        mark(&mut commands, root, now.household);
    }
}

fn window_light(ways: &Ways, shape: plan::Shape) -> Transform {
    Transform::from_translation((ways.lamp)(shape))
}

/// Stand the yard's things on the ground round a house at `here`.
fn furnish(
    commands: &mut Commands,
    kit: &mut Kit,
    meshes: &mut Assets<Mesh>,
    valley: &Valley,
    plot: usize,
    lot: &yard::Lot,
    here: Transform,
) -> Vec<Entity> {
    let things = kit.ground.standing(valley, kit.ways.yard, plot, lot);
    let stand = |(item, _): (yard::Item, [f32; 2])| {
        let world = here.transform_point(Vec3::new(item.at.x, 0.0, item.at.y));
        let drop = space::height(valley, world) - here.translation.y;
        let end = item.prop.end_m();
        let mut thing = commands.spawn((
            Mesh3d(kit.prop(meshes, item.prop)),
            MeshMaterial3d(kit.built.clone()),
            Transform::from_xyz(item.at.x, drop, item.at.y)
                .with_rotation(Quat::from_rotation_y(item.yaw)),
            VisibilityRange {
                start_margin: 0.0..0.0,
                end_margin: end.0..end.1,
                use_aabb: false,
            },
        ));
        if matches!(item.prop, Prop::Washing | Prop::Sheets) {
            thing.insert((Line(lot.seed), Visibility::Hidden));
        }
        thing.id()
    };
    things.into_iter().map(stand).collect()
}

/// Stand the square's own things on it.
fn fit_out(
    commands: &mut Commands,
    kit: &mut Kit,
    meshes: &mut Assets<Mesh>,
    timeline: &Timeline,
    sets: &[square::Set],
) {
    for set in sets {
        let end = set.prop.end_m();
        let at = space::ground(timeline.valley(), set.at.to_array());
        commands.spawn((
            OnSquare,
            OfLand::of(timeline),
            Mesh3d(kit.prop(meshes, set.prop)),
            MeshMaterial3d(kit.built.clone()),
            Transform::from_translation(at)
                .with_rotation(Quat::from_rotation_y(square::yaw(set.front))),
            VisibilityRange {
                start_margin: 0.0..0.0,
                end_margin: end.0..end.1,
                use_aabb: false,
            },
        ));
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
    village: Res<Village>,
    forges: Query<&Forge>,
) {
    let world = timeline.world();
    let night = dark(Date::at(world.tick));
    smoking.0.clear();
    let mut homes: Vec<_> = homes.iter().collect();
    // The same chimneys every time, should the pool of puffs run short.
    homes.sort_by_key(|(h, _)| h.plot);
    for (home, here) in homes {
        let held = home
            .shown
            .household
            .filter(|_| home.shown.lot.shape.lived() && !home.shown.burnt);
        let lit = night && held.is_some_and(|id| up_at_home(world, id));
        let glass = if lit { &kit.lit } else { &kit.glass };
        commands
            .entity(home.glass)
            .insert(MeshMaterial3d(glass.clone()));
        commands.entity(home.light).insert(shown(lit));
        if held.is_some_and(|id| cooking(world, id)) {
            smoking
                .0
                .push(here.transform_point((kit.ways.smoke)(home.shown.lot.shape)));
        }
    }

    let caught = fire::smouldering(&village.works, world.tick, |id| {
        world.events.get(id).map(|e| e.tick)
    });
    let valley = timeline.valley();
    for (plot, _) in caught {
        if let Some(&at) = valley.homes.get(plot as usize) {
            smoking.0.push(space::ground(valley, at) + Vec3::Y * 0.8);
        }
    }

    // Crafters are spread over the workshops and the smithy as the crowd draws
    // them.
    let count = valley.workshops.len().max(1);
    let smithy = !forges.is_empty();
    let working = |at: Option<usize>| {
        world.residents.iter().any(|p| {
            let person = world.person(*p);
            person.place == Place::Workshop
                && person.activity == Activity::Working
                && projects::workshop_of(p.index(), count, smithy) == at
        })
    };
    for chimney in &shops {
        if working(Some(chimney.shop)) {
            smoking.0.push(chimney.top);
        }
    }
    for forge in &forges {
        let hot = working(None);
        commands.entity(forge.embers).insert(shown(hot));
        if hot {
            smoking.0.push(forge.top);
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

fn follow_store(
    timeline: Res<Timeline>,
    kit: Res<Kit>,
    mut column: Single<&mut Transform, With<StoreColumn>>,
) {
    let world = timeline.world();
    let fill = fill(world.food.balance(Food::Granary), world.daily_need());
    // Never quite flat, so that an empty store still shows its floor.
    let height = (fill * kit.ways.bin.height).max(0.05);
    if column.scale.y != height {
        column.scale.y = height;
    }
}

pub struct SettlementPlugin;

impl Plugin for SettlementPlugin {
    fn build(&self, app: &mut App) {
        on_arrival(app, setup.in_set(ArriveSet::Build));
        app.init_resource::<Smoking>()
            .add_plugins((
                smoke::plugin,
                projects::plugin,
                fire::plugin,
                shrines::plugin,
            ))
            .add_systems(Startup, smoke::setup)
            .add_systems(Leave, |mut smoking: ResMut<Smoking>| smoking.0.clear())
            .add_systems(
                Update,
                (
                    follow_homes.run_if(
                        resource_changed::<Village>
                            .or_else(resource_exists_and_changed::<Sanctuaries>)
                            .or_else(day_passed),
                    ),
                    (tend, hang, wear::age),
                    // A gift shows at once, even while paused.
                    follow_store.run_if(resource_changed::<Timeline>),
                    follow_life.run_if(
                        resource_changed::<Village>
                            .or_else(resource_exists_and_changed::<Sanctuaries>)
                            .or_else(hour_passed),
                    ),
                    smoke::drift,
                    smoke::rise,
                )
                    .chain()
                    .after(ReadVillage)
                    .after(projects::Dressed)
                    .after(shrines::Raised)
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

    /// Every shape a house can take.
    fn shapes() -> impl Iterator<Item = plan::Shape> {
        (0..plan::VARIANTS).flat_map(|variant| {
            [None, Some(0), Some(1), Some(2)].map(|size| plan::Shape { variant, size })
        })
    }

    /// The crowd stands five metres and more in front of a plot's centre.
    #[test]
    fn houses_leave_room_at_the_door() {
        for land in Homeland::ALL {
            for shape in shapes() {
                let house = (ways(land).house)(shape);
                for shell in [house.near, house.far, house.glass] {
                    let front = positions(shell.mesh())
                        .iter()
                        .map(|p| p[2])
                        .fold(f32::MIN, f32::max);
                    assert!(front < 5.0, "{land} {shape:?}: {front}");
                }
            }
        }
    }

    #[test]
    fn there_are_a_dozen_cottages_and_more_within_budget() {
        for land in Homeland::ALL {
            let mut looks = std::collections::BTreeSet::new();
            for variant in 0..plan::VARIANTS {
                let shape = plan::Shape {
                    variant,
                    size: Some(0),
                };
                let house = (ways(land).house)(shape);
                let (near, far) = (house.near.triangles(), house.far.triangles());
                assert!((500..12_000).contains(&near), "{land} {variant}: {near}");
                assert!(far < 300, "{land} {variant}: {far}");
                let mut seen = house.near.triangles() as u64;
                for p in positions(house.near.mesh()) {
                    seen = seen.wrapping_mul(31) ^ u64::from((p[0] + p[1] * 7.0).to_bits());
                }
                looks.insert(seen);
            }
            assert!(looks.len() >= 12, "{land}: {} looks", looks.len());
        }
    }

    /// Household size shows and an abandoned house is another picture.
    #[test]
    fn size_and_emptiness_show_in_every_land() {
        for land in Homeland::ALL {
            for variant in 0..plan::VARIANTS {
                let extent = |size| {
                    let house = (ways(land).house)(plan::Shape { variant, size });
                    let all = positions(house.near.mesh());
                    let max = |k: usize| all.iter().map(|p| p[k]).fold(f32::MIN, f32::max);
                    let min = |k: usize| all.iter().map(|p| p[k]).fold(f32::MAX, f32::min);
                    (max(0) - min(0), max(2) - min(2), all.len())
                };
                let (none, small, wing, shed) = (
                    extent(None),
                    extent(Some(0)),
                    extent(Some(1)),
                    extent(Some(2)),
                );
                assert!(wing.0 > small.0 + 1.5, "{land} {variant}: no wing");
                assert_ne!(shed.2, wing.2, "{land} {variant}: no shed");
                assert_ne!(none.2, small.2, "{land} {variant}: nobody can tell");
            }
        }
    }

    /// Smoke leaves above the ground beside or on the house, light falls
    /// before it, and the grain lies inside the store's frame.
    #[test]
    fn smoke_light_and_store_are_where_they_belong() {
        for land in Homeland::ALL {
            let ways = ways(land);
            for shape in shapes() {
                let half = shape.half();
                let smoke = (ways.smoke)(shape);
                assert!(smoke.y > 1.0 && smoke.x.abs() < half.x + 2.0, "{land}");
                assert!(smoke.z.abs() < half.y, "{land}");
                assert!((ways.lamp)(shape).z > half.y, "{land}");
            }
            assert!(ways.bin.half.cmplt(works::CRIB_HALF).all(), "{land}");
            let frame = positions((ways.store)().mesh());
            let top = frame.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
            assert!(top > ways.bin.base + ways.bin.height, "{land}: {top}");
        }
    }

    /// Every yard that the sim could make on this plot, of three.
    fn lot(plot: usize, k: usize) -> yard::Lot {
        let trades = yard::Trade::ALL;
        yard::Lot {
            keeper: Some(yard::Keeper {
                trade: trades[(plot + k) % trades.len()],
                means: ((plot / 2 + k) % 3) as u8,
                years: (3 - (plot / 3 + k) % 3) as u8,
            }),
            ..yard::Lot::plain(plot, ((plot + k) % 3) as u8)
        }
    }

    #[test]
    fn nothing_in_a_yard_stands_on_a_lane_or_a_neighbour() {
        for land in Homeland::ALL {
            let valley = Valley::generate_in(land, 7);
            let ground = yard::Ground::new(&valley, valley.homes.len());
            let lanes = plan::tracks(&valley, valley.homes.len());
            let mut stood = 0;
            for plot in 0..valley.homes.len() {
                let style = ways(land).yard;
                let things =
                    (0..3).flat_map(|k| ground.standing(&valley, style, plot, &lot(plot, k)));
                for (item, p) in things {
                    stood += 1;
                    // The line the worn map paints.
                    let on = lanes.iter().enumerate().any(|(nth, t)| {
                        crate::worn::wander(t, nth)
                            .windows(2)
                            .any(|s| plan::off_segment(p, s[0].into(), s[1].into()) < t.width * 0.5)
                    });
                    assert!(!on, "{land} plot {plot}: {:?} on a lane", item.prop);
                }
            }
            assert!(stood > 3_000, "{land}: {stood} things");
        }
    }

    /// Triangles and distinct meshes of a village of 80 full houses, and the
    /// triangles of its far version.
    fn village(land: Homeland) -> (usize, usize, usize) {
        let valley = Valley::generate_in(land, 7);
        let ground = yard::Ground::new(&valley, 80);
        let ways = ways(land);
        let mut houses = BTreeMap::new();
        let mut props = BTreeMap::new();
        let (mut near, mut far, mut yards, mut things) = (0, 0, 0, 0);
        for plot in 0..80 {
            let shape = plan::Shape::of(plot, Some((plot % 3) as u8));
            let (n, f) = *houses.entry(shape).or_insert_with(|| {
                let house = (ways.house)(shape);
                let near = house.near.triangles() + house.glass.triangles();
                (near, house.far.triangles())
            });
            near += n;
            far += f;
            for (item, _) in ground.standing(&valley, ways.yard, plot, &lot(plot, 0)) {
                things += 1;
                yards += *props
                    .entry(item.prop)
                    .or_insert_with(|| item.prop.shell().triangles());
            }
        }
        let common = [
            (ways.workshop)(0),
            (ways.workshop)(1),
            (ways.hall)(),
            (ways.store)(),
            works::heap(ways.bin.half, ways.bin.height),
            (ways.well)(),
        ];
        near += common.iter().map(|s| s.triangles()).sum::<usize>();
        println!("{land}: {things} things in 80 yards, {yards} triangles");
        for (prop, triangles) in &props {
            println!("  {prop:?} {triangles}");
        }
        (near + yards, far, houses.len() * 3 + props.len())
    }

    #[test]
    fn no_land_costs_more_than_the_valley() {
        let valley = village(Homeland::Valley);
        for land in Homeland::ALL {
            let (near, far, meshes) = village(land);
            println!("{land}: {near} triangles near, {far} far, {meshes} meshes");
            assert!(near <= valley.0, "{land}: {near} of {}", valley.0);
            assert!(far <= valley.1, "{land}: {far} of {}", valley.1);
            assert!(meshes <= valley.2, "{land}: {meshes} of {}", valley.2);
        }
    }

    #[test]
    fn a_burnt_house_is_shown_black_without_lights_and_stands_again() {
        use crate::settlement::projects::Village;
        use kepler_sim::works::Burnt;

        for land in Homeland::ALL {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
                .init_asset::<Mesh>()
                .init_asset::<Image>();
            let timeline = Timeline::of(Sim::found(land, 7));
            let valley = timeline.valley().clone();
            let worn = Worn::new(
                &valley,
                &mut app.world_mut().resource_mut::<Assets<Image>>(),
            );
            app.insert_resource(timeline)
                .insert_resource(worn)
                .init_resource::<Village>()
                .insert_resource(Kit {
                    ways: ways(land),
                    built: Handle::default(),
                    glass: Handle::default(),
                    lit: Handle::default(),
                    houses: BTreeMap::new(),
                    props: BTreeMap::new(),
                    garden: Garden::Ripe,
                    ground: yard::Ground::new(&valley, 0),
                })
                .add_systems(Update, follow_homes);
            app.update();
            let house = |app: &mut App, plot| {
                let world = app.world_mut();
                let mut homes = world.query::<&Home>();
                let home = homes.iter(world).find(|h| h.plot == plot).unwrap();
                let (near, glass) = (home.near, home.glass);
                (
                    world.get::<Mesh3d>(near).unwrap().0.id(),
                    *world.get::<Visibility>(glass).unwrap(),
                )
            };
            let lived = house(&mut app, 2);
            let other = house(&mut app, 3);
            app.world_mut().resource_mut::<Village>().works.burnt = vec![Burnt {
                plot: 2,
                left: 100,
                event: kepler_sim::EventId(0),
            }];
            app.update();
            let burnt = house(&mut app, 2);
            assert_ne!(burnt.0, lived.0, "{land}");
            assert_eq!(burnt.1, Visibility::Hidden, "{land}");
            assert_eq!(house(&mut app, 3), other);
            app.world_mut()
                .resource_mut::<Village>()
                .works
                .burnt
                .clear();
            app.update();
            assert_eq!(house(&mut app, 2), lived, "{land}");
        }
    }

    fn positions(mesh: Mesh) -> Vec<[f32; 3]> {
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(at)) => at.clone(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn every_resident_household_has_a_house() {
        for land in Homeland::ALL {
            let mut sim = Sim::found(land, 7);
            sim.advance(8 * YEAR + 21 * HOUR);
            let world = sim.world();
            let plots = occupants(world);
            for h in world.resident_households() {
                let plot = h.plot.expect("a resident has a plot") as usize;
                let d = dwelling(world, plot, plots[plot], false);
                assert_eq!(d.household, Some(h.id), "{land}");
                assert!(d.lot.shape.lived(), "{land}");
            }
            let empty = (0..plots.len())
                .filter(|p| !dwelling(world, *p, plots[*p], false).lot.shape.lived())
                .count();
            assert_eq!(
                empty,
                plots.len() - world.resident_households().count(),
                "{land}"
            );
            assert!(world.resident_households().any(|h| up_at_home(world, h.id)));
        }
    }

    #[test]
    fn lanes_lead_to_the_square_and_the_deck_meets_the_banks() {
        for land in Homeland::ALL {
            let valley = Valley::generate_in(land, 7);
            let tree = plan::lane_tree(&valley);
            for mut plot in 0..tree.len() {
                let mut steps = 0;
                while let Some(next) = tree[plot] {
                    plot = next;
                    steps += 1;
                    assert!(steps <= tree.len(), "{land}: a lane goes round in circles");
                }
            }
        }
        assert!(works::deck_lift(plan::BRIDGE_HALF_M) < 0.2);
        assert!(works::deck_lift(0.0) > 0.6);
    }
}
