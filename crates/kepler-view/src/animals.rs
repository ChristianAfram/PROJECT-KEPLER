//! Animals in the four lands: sheep and cattle in the valley, goats and camels
//! at the oasis, pigs, goats and deer by the woods, reindeer on the fells, hens
//! and dogs in the yards, and birds overhead.
//!
//! - How many reindeer and deer are drawn follows the sim's herd and game
//!   (`herd::wanted`: one figure for so much food on the hoof).
//! - Everything else is decoration: the sim keeps no sheep, cattle, goats, pigs,
//!   camels, hens, dogs or birds. So are the places of all of them, where they
//!   graze, when they rest and the young of spring.
//! - Their places are a function of the seed and the sim's time (`herd`); they
//!   stand still when time does.
//!
//! The bodies are modelled in `model` and moved and painted by `hide.wesl`. All
//! of one kind share a mesh and a material; what tells them apart is their row
//! in a buffer, numbered by the entity's `MeshTag`.

use std::collections::BTreeMap;
use std::sync::Arc;

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::mesh::MeshTag;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use kepler_sim::homeland::Homeland;
use kepler_sim::valley::Valley;

use crate::bridge::{Phase, Timeline, day_passed};
use crate::camera::MainCamera;
use crate::made::Made;
use crate::moving::{ArriveSet, Leave, OfLand, forget, on_arrival};
use crate::quality::{Quality, Setting};
use crate::space;

mod herd;
mod model;

use herd::{Animal, Ground, Growth, Plan, Pose, chance};
use model::{BONES, Species, VARIANTS};

/// Camera distance within which an animal has its fine shape, metres.
const FINE_M: f32 = 30.0;
/// Beyond this nothing is made of them.
const SEEN_M: f32 = 1_100.0;
/// Rows of the buffer: more than any land has animals.
const ROWS: usize = 320;

const SHADER: &str = "embedded://kepler_view/animals/hide.wesl";

/// One animal as the shader reads it: coat, skin, patches, gait and the rest;
/// see `Beast` in `hide.wesl`.
type Row = [[f32; 4]; 5];

#[derive(Clone, Copy, Debug, ShaderType)]
struct Stance {
    pivots: [Vec4; BONES],
    bends: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
struct Hide {
    #[uniform(100)]
    stance: Stance,
    #[storage(101, read_only)]
    rows: Handle<ShaderBuffer>,
}

impl MaterialExtension for Hide {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn prepass_fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

type Coat = ExtendedMaterial<StandardMaterial, Hide>;

/// The meshes and material of one species.
struct Kind {
    /// By variant: fine and coarse.
    meshes: [[Handle<Mesh>; 2]; VARIANTS],
    material: Handle<Coat>,
}

#[derive(Resource, Default)]
struct Menagerie {
    plan: Plan,
    /// Planted once a visit, for the herds and then for every change of yards.
    growth: Arc<Growth>,
    kinds: BTreeMap<Species, Kind>,
    rows: Handle<ShaderBuffer>,
    /// What was last sent to the card.
    sent: Vec<Row>,
    /// The houses the yards were made for.
    houses: Vec<(u32, u8)>,
}

/// One animal on screen.
#[derive(Component, Clone, Copy, PartialEq)]
struct Creature {
    animal: Animal,
    /// Its place among those of its species.
    rank: usize,
    yard: bool,
}

/// How much of a full herd a quality level shows.
fn share(level: Quality) -> f32 {
    match level {
        Quality::Low => 0.5,
        Quality::Medium => 0.75,
        Quality::High | Quality::Ultra => 1.0,
    }
}

fn variant(seed: u64, animal: &Animal) -> usize {
    (chance(seed, animal.id, 0, 60) * VARIANTS as f32) as usize % VARIANTS
}

/// Sizes differ, and in spring and summer some of the flock are young.
fn size(seed: u64, animal: &Animal, month: u8) -> f32 {
    let grown = 0.9 + 0.2 * chance(seed, animal.id, 0, 61);
    let young = matches!(
        animal.species,
        Species::Sheep | Species::Goat | Species::Cow | Species::Reindeer | Species::Pig
    ) && (4..=8).contains(&month)
        && chance(seed, animal.id, 0, 62) < 0.18;
    if young {
        grown * (0.48 + 0.035 * f32::from(month - 4))
    } else {
        grown
    }
}

/// How pale it is about the tail.
fn rump(species: Species) -> f32 {
    match species {
        Species::Deer => 1.0,
        Species::Reindeer => 0.85,
        Species::Goat => 0.25,
        _ => 0.0,
    }
}

/// Colours of one animal's coat, skin and patches, linear.
fn colours(seed: u64, animal: &Animal) -> (Vec4, Vec4, Vec4) {
    let pick = chance(seed, animal.id, 0, 63);
    let tone = 0.85 + 0.3 * chance(seed, animal.id, 0, 64);
    let c = |r: f32, g: f32, b: f32| Vec3::new(r, g, b);
    let black = c(0.022, 0.017, 0.014);
    let white = c(0.52, 0.48, 0.40);
    let brown = c(0.13, 0.058, 0.024);
    // Coat, fleeciness, skin, patched share, patches.
    let (coat, wool, skin, patched, patches) = match animal.species {
        Species::Sheep => {
            if pick < 0.14 {
                (c(0.075, 0.052, 0.036), 1.0, black, 0.0, black)
            } else if pick < 0.55 {
                (c(0.50, 0.44, 0.33), 1.0, black * 1.4, 0.0, black)
            } else {
                (c(0.55, 0.49, 0.37), 1.0, c(0.36, 0.27, 0.19), 0.0, black)
            }
        }
        Species::Cow => {
            if pick < 0.45 {
                (c(0.20, 0.066, 0.022), 0.0, brown, 0.0, white)
            } else if pick < 0.75 {
                (c(0.17, 0.056, 0.022), 0.0, brown, 0.46, white)
            } else {
                (white, 0.0, c(0.10, 0.07, 0.06), 0.5, black)
            }
        }
        Species::Goat => {
            if pick < 0.35 {
                (white, 0.3, c(0.30, 0.22, 0.17), 0.3, brown)
            } else if pick < 0.7 {
                (brown, 0.3, black * 2.0, 0.35, black)
            } else {
                (c(0.055, 0.04, 0.03), 0.3, black, 0.3, white)
            }
        }
        Species::Camel => (c(0.36, 0.205, 0.08), 0.45, c(0.09, 0.055, 0.03), 0.0, black),
        Species::Pig => {
            if pick < 0.6 {
                (c(0.36, 0.18, 0.12), 0.0, c(0.34, 0.14, 0.11), 0.0, black)
            } else {
                (c(0.38, 0.20, 0.13), 0.0, c(0.25, 0.11, 0.09), 0.42, black)
            }
        }
        Species::Deer => (c(0.19, 0.078, 0.028), 0.0, black, 0.0, black),
        Species::Reindeer => {
            if pick < 0.12 {
                (c(0.36, 0.31, 0.24), 0.2, c(0.16, 0.13, 0.11), 0.0, black)
            } else {
                (
                    c(0.115, 0.075, 0.048),
                    0.2,
                    c(0.05, 0.036, 0.028),
                    0.0,
                    black,
                )
            }
        }
        Species::Hen => {
            if pick < 0.5 {
                (
                    c(0.22, 0.075, 0.022),
                    0.0,
                    brown,
                    0.25,
                    c(0.08, 0.03, 0.012),
                )
            } else if pick < 0.75 {
                (c(0.65, 0.61, 0.52), 0.0, brown, 0.0, black)
            } else {
                (c(0.06, 0.045, 0.035), 0.0, black, 0.35, white)
            }
        }
        Species::Dog => {
            if pick < 0.4 {
                (brown, 0.0, black, 0.0, white)
            } else if pick < 0.7 {
                (black, 0.0, black, 0.35, white)
            } else {
                (c(0.28, 0.14, 0.05), 0.0, black, 0.25, white)
            }
        }
        Species::Bird => (black * 0.6, 0.0, black, 0.0, black),
    };
    let at = chance(seed, animal.id, 0, 65) * 40.0;
    (
        (coat * tone).extend(wool),
        skin.extend(patched),
        (patches * tone).extend(at),
    )
}

fn stance(species: Species) -> Stance {
    let of = species.stance();
    Stance {
        pivots: of.pivots.map(|p| p.extend(0.0)),
        bends: Vec4::new(
            of.sinks,
            of.graze[0],
            of.graze[1],
            f32::from(u8::from(species == Species::Bird)),
        ),
    }
}

fn species_of(land: Homeland, plan: &Plan) -> Vec<Species> {
    let mut all: Vec<Species> = plan.animals.iter().map(|a| a.species).collect();
    all.push(Species::Dog);
    if land != Homeland::Snow {
        all.push(Species::Hen);
    }
    all.sort();
    all.dedup();
    all
}

fn spawn(commands: &mut Commands, menagerie: &Menagerie, timeline: &Timeline, creature: Creature) {
    let Some(kind) = menagerie.kinds.get(&creature.animal.species) else {
        return;
    };
    let at = variant(timeline.valley().seed, &creature.animal);
    commands.spawn((
        creature,
        Mesh3d(kind.meshes[at][1].clone()),
        MeshMaterial3d(kind.material.clone()),
        MeshTag::new(0),
        Transform::default(),
        Visibility::Hidden,
        OfLand::of(timeline),
    ));
}

/// The animals of a land as they are laid out, before anything is on screen.
pub(crate) struct Herds {
    plan: Plan,
    growth: Arc<Growth>,
    bodies: Vec<(Species, [[Mesh; 2]; VARIANTS])>,
}

impl Herds {
    pub fn of(valley: &Valley, world: &kepler_sim::World) -> Self {
        let growth = Arc::new(Growth::of(valley));
        let mut ground = Ground::on(valley, growth.clone());
        if world.gods.is_some() {
            ground = ground.keeping_shrines();
        }
        let plan = herd::lay_out(&ground);
        let shapes = |s| std::array::from_fn(|v| [false, true].map(|far| model::build(s, v, far)));
        let species = species_of(valley.homeland, &plan).into_iter();
        Self {
            bodies: species.map(|s| (s, shapes(s))).collect(),
            plan,
            growth,
        }
    }
}

fn arrive(
    mut commands: Commands,
    timeline: Res<Timeline>,
    made: Option<ResMut<Made>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Coat>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let made = made.and_then(|mut m| m.herds.take());
    let herds = made.unwrap_or_else(|| Herds::of(timeline.valley(), timeline.world()));
    let rows = buffers.add(ShaderBuffer::new(
        vec![Row::default(); ROWS],
        RenderAssetUsages::default(),
    ));
    let kinds = herds
        .bodies
        .into_iter()
        .map(|(species, bodies)| {
            let shapes = bodies.map(|of| of.map(|mesh| meshes.add(mesh)));
            let material = materials.add(Coat {
                base: StandardMaterial {
                    // Leaves and ears are thin.
                    cull_mode: None,
                    perceptual_roughness: 0.9,
                    ..default()
                },
                extension: Hide {
                    stance: stance(species),
                    rows: rows.clone(),
                },
            });
            let kind = Kind {
                meshes: shapes,
                material,
            };
            (species, kind)
        })
        .collect();
    let menagerie = Menagerie {
        plan: herds.plan,
        growth: herds.growth,
        kinds,
        rows,
        sent: Vec::new(),
        houses: Vec::new(),
    };
    let mut ranks = BTreeMap::new();
    for animal in &menagerie.plan.animals {
        let rank = ranks.entry(animal.species).or_insert(0usize);
        let creature = Creature {
            animal: *animal,
            rank: *rank,
            yard: false,
        };
        *rank += 1;
        spawn(&mut commands, &menagerie, &timeline, creature);
    }
    commands.insert_resource(menagerie);
}

/// Hens and dogs go with the houses that are lived in.
fn yards(
    mut commands: Commands,
    timeline: Res<Timeline>,
    mut menagerie: ResMut<Menagerie>,
    mut standing: Query<(Entity, &mut Creature)>,
) {
    let mut houses: Vec<(u32, u8)> = timeline
        .world()
        .resident_households()
        .filter_map(|h| Some((h.plot?, h.members.len().min(255) as u8)))
        .collect();
    houses.sort_unstable();
    let same = houses.len() == menagerie.houses.len()
        && houses
            .iter()
            .zip(&menagerie.houses)
            .all(|(a, b)| a.0 == b.0);
    if same {
        return;
    }
    menagerie.houses = houses;
    let ground = Ground::on(timeline.valley(), menagerie.growth.clone());
    let mut ranks = BTreeMap::new();
    let mut wanted: BTreeMap<u64, Creature> = herd::yards(&ground, &menagerie.houses)
        .into_iter()
        .map(|animal| {
            let rank = ranks.entry(animal.species).or_insert(0usize);
            let creature = Creature {
                animal,
                rank: *rank,
                yard: true,
            };
            *rank += 1;
            (animal.id, creature)
        })
        .collect();
    for (entity, mut creature) in &mut standing {
        if !creature.yard {
            continue;
        }
        match wanted.remove(&creature.animal.id) {
            Some(now) => {
                creature.set_if_neq(now);
            }
            None => commands.entity(entity).despawn(),
        }
    }
    for creature in wanted.into_values() {
        spawn(&mut commands, &menagerie, &timeline, creature);
    }
}

/// Put every animal where it is now.
fn step(
    timeline: Res<Timeline>,
    setting: Option<Res<Setting>>,
    camera: Query<&Transform, (With<MainCamera>, Without<Creature>)>,
    mut menagerie: ResMut<Menagerie>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut creatures: Query<(
        &Creature,
        &mut Transform,
        &mut Visibility,
        &mut Mesh3d,
        &mut MeshTag,
    )>,
) {
    let (world, valley) = (timeline.world(), timeline.valley());
    let seed = valley.seed;
    let now = timeline.now();
    let month = timeline.date().month;
    let level = setting.map_or(Quality::Ultra, |s| s.level());
    let eye = camera.single().map_or(Vec3::Y * 50.0, |t| t.translation);
    let mut most: BTreeMap<Species, usize> = BTreeMap::new();
    for (creature, ..) in &creatures {
        let n = most.entry(creature.animal.species).or_default();
        *n = (*n).max(creature.rank + 1);
    }
    for (species, n) in &mut most {
        let wanted = herd::wanted(world, *species).min(*n) as f32;
        let thinned = match species {
            Species::Bird => wanted * herd::birds_about(month),
            _ => wanted,
        };
        *n = (thinned * share(level)).ceil() as usize;
    }
    let mut rows = Vec::with_capacity(menagerie.sent.len());
    for (creature, mut transform, mut visibility, mut mesh, mut tag) in &mut creatures {
        let animal = &creature.animal;
        let hide = |visibility: &mut Mut<Visibility>| {
            visibility.set_if_neq(Visibility::Hidden);
        };
        if creature.rank >= most.get(&animal.species).copied().unwrap_or(0) || rows.len() >= ROWS {
            hide(&mut visibility);
            continue;
        }
        let pose: Pose = herd::pose(seed, &menagerie.plan.herds, animal, now);
        let at = space::ground(valley, pose.at) + Vec3::Y * pose.up;
        let away = at.distance(eye);
        if !pose.shown || away > SEEN_M {
            hide(&mut visibility);
            continue;
        }
        let (sin, cos) = pose.heading.sin_cos();
        let scale = size(seed, animal, month);
        let placed = Transform {
            translation: at,
            rotation: Quat::from_rotation_y(cos.atan2(-sin)),
            scale: Vec3::splat(scale),
        };
        transform.set_if_neq(placed);
        visibility.set_if_neq(Visibility::Inherited);
        if let Some(kind) = menagerie.kinds.get(&animal.species) {
            let shape = &kind.meshes[variant(seed, animal)][usize::from(away > FINE_M)];
            if mesh.0 != *shape {
                mesh.0 = shape.clone();
            }
        }
        tag.set_if_neq(MeshTag::new(rows.len() as u32));
        let (coat, skin, patches) = colours(seed, animal);
        let gait = Vec4::new(
            pose.step.rem_euclid(std::f32::consts::TAU),
            pose.walk,
            pose.graze,
            pose.lie,
        );
        let time = now.rem_euclid(10_000.0) as f32;
        let more = Vec4::new(pose.look, pose.flap, time, rump(animal.species));
        rows.push([coat, skin, patches, gait, more].map(|v| v.to_array()));
    }
    if rows != menagerie.sent {
        if let Some(mut buffer) = buffers.get_mut(&menagerie.rows) {
            buffer.clear();
            buffer.extend_from_slice(&rows);
            buffer.resize((ROWS * size_of::<Row>()) as u64);
        }
        menagerie.sent = rows;
    }
}

fn arrived(menagerie: Option<Res<Menagerie>>) -> bool {
    menagerie.is_some()
}

pub struct AnimalsPlugin;

impl Plugin for AnimalsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "animals/hide.wesl");
        app.add_plugins(MaterialPlugin::<Coat>::default());
        register(app);
    }
}

/// The systems, apart from what needs a graphics card.
fn register(app: &mut App) {
    on_arrival(app, arrive.in_set(ArriveSet::Build));
    app.add_systems(Leave, forget::<Menagerie>).add_systems(
        Update,
        (
            yards.run_if(day_passed.or_else(|m: Res<Menagerie>| m.houses.is_empty())),
            step,
        )
            .chain()
            .in_set(Phase::Show)
            .run_if(arrived),
    );
}

#[cfg(test)]
mod tests;
