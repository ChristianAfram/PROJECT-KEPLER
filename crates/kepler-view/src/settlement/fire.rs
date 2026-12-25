//! Fire: the flames and heavy smoke of the hours after a house or the store
//! burns, and the black shell a burnt house is until it is rebuilt. A struck
//! work with a roof smokes a little: the sim says that lightning struck it, not
//! that it burned. The sim says what burns and when; how long it is seen to, and
//! how the flames lick, is decoration.

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use kepler_sim::Homeland;
use kepler_sim::Mark;
use kepler_sim::clock::{DAY, HOUR, Tick};
use kepler_sim::events::{Event, EventKind};
use kepler_sim::valley::Valley;
use kepler_sim::works::{WorkKind, Works};

use super::cottage::House;
use super::lands::Ways;
use super::mesh::{Surf, hash, noise};
use super::plan::{self, Shape};
use super::projects::{Look, Village, site_transform};
use super::smoke::{self, Airy, Smoke};
use super::{props, works};
use crate::bridge::{Phase, Timeline};
use crate::camera::MainCamera;
use crate::moving::{ArriveSet, Leave, OfLand, Visited, forget, on_arrival};
use crate::scans::Scan;
use crate::space;

const CHAR: Surf = Surf::new(Scan::Planks, 1.6, [0.09, 0.08, 0.075]);
const ASH: Surf = Surf::new(Scan::Chips, 1.0, [0.35, 0.36, 0.4]);
/// Sim time for which what burns is seen in flames, and a struck work smokes.
const FLAMES_FOR: Tick = 6 * HOUR;
const SMOKES_FOR: Tick = HOUR;
/// Plume cards of the little smoke of a struck work.
const WISPS: usize = 8;
/// Days a burnt house still smoulders.
const SMOULDER_DAYS: Tick = 4;
/// Most fires drawn at once, and their cards.
const MOST: usize = 6;
const FLAMES: usize = 34;
const PLUMES: usize = 22;

/// A house gone up in smoke: the roof down, the walls black, rafters and ash.
/// Chimneys of stone stand.
pub fn charred(mut house: House, shape: Shape, ways: &Ways, land: Homeland) -> House {
    let [w, d, high, rise] = shape.measures();
    let chimney = matches!(land, Homeland::Valley | Homeland::Woods).then(|| (ways.smoke)(shape));
    let cut = |p: Vec3| high - 0.25 + 0.55 * noise(p.x * 1.4, p.z * 1.4);
    let stays = |p: Vec3| {
        p.y < cut(p) || chimney.is_some_and(|c| Vec2::new(p.x - c.x, p.z - c.z).length() < 0.6)
    };
    let soot = |p: Vec3| {
        let up = (p.y / high).clamp(0.0, 1.0);
        let patch = 0.75 + 0.5 * noise(p.x * 2.3 + p.y, p.z * 2.3);
        // Stone by the ground keeps some of its colour.
        Vec3::splat((0.55 - 0.46 * up.sqrt()) * patch)
    };
    for shell in [&mut house.near, &mut house.far] {
        shell.keep(stays);
        shell.stain(soot);
        shell.line();
    }
    let (x, z) = (w * 0.5 - 0.3, d * 0.5 - 0.3);
    let s = &mut house.near;
    let seed = shape.variant as i32;
    // Two pairs of rafters still stand against the sky.
    for at in [-x * 0.7, x * 0.35] {
        let apex = Vec3::new(at + 0.15, high + rise * 0.72, 0.0);
        for side in [-1.0, 1.0] {
            let foot = Vec3::new(at, high - 0.35, side * z);
            let top = if side > 0.0 && at > 0.0 {
                foot.lerp(apex, 0.55)
            } else {
                apex
            };
            props::log(s, foot, top, 0.09);
            s.beam(foot, top, 0.15, 0.15, Vec3::X, CHAR);
        }
    }
    for k in 0..9 {
        let r = |m| hash(seed * 19 + k, m) - 0.5;
        let a = Vec3::new(r(1) * 2.0 * x, 0.35 + (r(2) + 0.5), r(3) * 2.0 * z);
        let b = a + Vec3::new(r(4) * 3.6, (r(5) - 0.2) * 1.6, r(6) * 3.0);
        let b = b.clamp(Vec3::new(-x, 0.1, -z), Vec3::new(x, high, z));
        s.beam(a, b, 0.14, 0.16, Vec3::Y, CHAR.shade(0.6 + r(7) + 0.5));
    }
    for k in 0..5 {
        let at = Vec3::new(
            (hash(seed + k, 8) - 0.5) * 1.4 * x,
            0.0,
            (hash(seed + k, 9) - 0.5) * 1.2 * z,
        );
        let ring = [(1.0, 0.0), (0.7, 0.28), (0.0, 0.5)];
        s.lathe(at, &ring, 8, ASH.shade(0.7 + 0.5 * hash(k, seed)));
    }
    let to = Vec3::new(0.0, high - 0.4, 0.0);
    house
        .far
        .beam(to - Vec3::X * x, to + Vec3::X * x, 0.2, 0.2, Vec3::Y, CHAR);
    house
}

/// The struck works that still smoke and the store while it burns, with the
/// tick of each. A house that lightning hit may not have caught: only
/// `Works::burnt` says which did.
pub fn struck<'a>(events: impl Iterator<Item = &'a Event>, now: Tick) -> Vec<(Tick, Mark)> {
    events
        .filter_map(|e| match e.kind {
            EventKind::LightningStruck {
                mark: mark @ Mark::Work(_),
            } => Some((e.tick, mark)),
            EventKind::StoreBurned { .. } => Some((e.tick, Mark::Store)),
            _ => None,
        })
        .filter(|&(tick, mark)| seen(tick, mark, now))
        .collect()
}

fn seen(tick: Tick, mark: Mark, now: Tick) -> bool {
    let lasts = match mark {
        Mark::Work(_) => SMOKES_FOR,
        Mark::Home(_) | Mark::Store => FLAMES_FOR,
    };
    now - tick < lasts
}

/// Something alight: the middle of its floor and half its width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blaze {
    pub at: Vec3,
    pub reach: f32,
    /// Or only a little smoke.
    pub flames: bool,
}

#[derive(Resource, Default)]
pub struct Blazes(pub Vec<Blaze>);

/// Where to draw fire and smoke: what was struck and the houses alight.
pub fn blazes(
    valley: &Valley,
    works: &Works,
    struck: &[Mark],
    caught: impl Iterator<Item = u32>,
) -> Vec<Blaze> {
    let struck = struck.iter().copied();
    let mut all: Vec<Blaze> = struck
        .chain(caught.map(Mark::Home))
        .filter_map(|mark| match mark {
            Mark::Home(plot) => {
                let home = *valley.homes.get(plot as usize)?;
                let half = Shape::of(plot as usize, Some(0)).half();
                let here = plan::facing_square(valley, home, half);
                Some(Blaze {
                    at: here.translation,
                    reach: half.x,
                    flames: true,
                })
            }
            Mark::Work(index) => {
                let work = works.built.get(index as usize)?;
                let open = matches!(work.kind, WorkKind::Channel | WorkKind::Clearing);
                let roofed = matches!(Look::of(work), Look::Site(3) | Look::Whole | Look::Worn);
                if open || !roofed {
                    return None;
                }
                let here = site_transform(valley, work.kind, work.nth);
                Some(Blaze {
                    at: here.translation,
                    reach: 2.0,
                    flames: false,
                })
            }
            Mark::Store => {
                let square = plan::Square::new(valley);
                Some(Blaze {
                    at: space::ground(valley, square.silo),
                    reach: works::CRIB_HALF.x,
                    flames: true,
                })
            }
        })
        .collect();
    // Fires before smoke, should there be more than are drawn.
    all.sort_by_key(|b| !b.flames);
    all.truncate(MOST);
    all
}

/// Houses that still smoke thinly, and whether they are still in flames.
pub fn smouldering(
    works: &Works,
    tick: Tick,
    lit: impl Fn(kepler_sim::EventId) -> Option<Tick>,
) -> Vec<(u32, bool)> {
    let today = tick.div_euclid(DAY);
    works
        .burnt
        .iter()
        .filter_map(|b| {
            let lit = lit(b.event)?;
            let days = today - lit.div_euclid(DAY);
            let alight = seen(lit, Mark::Home(b.plot), tick);
            (alight || (0..=SMOULDER_DAYS).contains(&days)).then_some((b.plot, alight))
        })
        .collect()
}

#[derive(Default)]
struct Read {
    events: usize,
    struck: Vec<(Tick, Mark)>,
}

/// Keep the list of fires, reading only the events since the last look.
fn follow_blazes(
    timeline: Res<Timeline>,
    village: Res<Village>,
    mut read: Local<Visited<Read>>,
    mut fires: ResMut<Blazes>,
) {
    let world = timeline.world();
    let read = read.of(&timeline);
    let new = world.events.iter().skip(read.events);
    read.struck.extend(struck(new, world.tick));
    read.struck
        .retain(|&(tick, mark)| seen(tick, mark, world.tick));
    read.events = world.events.len();
    let caught = smouldering(&village.works, world.tick, |id| {
        world.events.get(id).map(|e| e.tick)
    });
    let caught = caught.iter().filter(|c| c.1).map(|c| c.0);
    let struck: Vec<Mark> = read.struck.iter().map(|s| s.1).collect();
    let now = blazes(timeline.valley(), &village.works, &struck, caught);
    if fires.0 != now {
        fires.0 = now;
    }
}

/// A card of fire or smoke: which blaze, and which of its cards.
#[derive(Component)]
struct Lick {
    blaze: usize,
    card: usize,
}

#[derive(Component)]
struct Glow(usize);

/// A ragged tongue of flame, bright in its middle and black around.
fn tongue() -> Image {
    const SIDE: usize = 64;
    let data = (0..SIDE * SIDE)
        .flat_map(|i| {
            let p = Vec2::new((i % SIDE) as f32, (i / SIDE) as f32) / SIDE as f32 * 2.0 - Vec2::ONE;
            // Narrow towards the top, which is the first row.
            let narrow = 0.35 + 0.65 * ((p.y + 1.0) * 0.5).sqrt();
            let d = Vec2::new(p.x / narrow, p.y).length();
            let torn = 0.35 * noise(p.x * 4.0, p.y * 3.0) + 0.2 * noise(p.x * 9.0, p.y * 7.0);
            let v = (1.0 - d + torn).clamp(0.0, 1.0) * (1.0 - d).clamp(0.0, 0.4) * 2.5;
            let byte = (v.clamp(0.0, 1.0) * 255.0) as u8;
            [byte, byte, byte, byte]
        })
        .collect();
    Image::new(
        Extent3d {
            width: SIDE as u32,
            height: SIDE as u32,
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
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut smokes: ResMut<Assets<Smoke>>,
) {
    let picture = images.add(tongue());
    let flames = [[9.0, 4.2, 0.9], [8.0, 2.4, 0.25], [4.5, 0.8, 0.08]].map(|[r, g, b]| {
        materials.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: LinearRgba::rgb(r, g, b),
            emissive_texture: Some(picture.clone()),
            base_color_texture: Some(picture.clone()),
            alpha_mode: AlphaMode::Add,
            double_sided: true,
            cull_mode: None,
            ..default()
        })
    });
    let puffs = images.add(smoke::puffs());
    let plumes = [0.75, 0.55, 0.3].map(|alpha| {
        smokes.add(Smoke {
            base: StandardMaterial {
                base_color: Color::srgba(0.16, 0.15, 0.15, alpha),
                base_color_texture: Some(puffs.clone()),
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 1.0,
                reflectance: 0.0,
                double_sided: true,
                cull_mode: None,
                ..default()
            },
            extension: Airy {},
        })
    });
    let of = OfLand::of(&timeline);
    let square = meshes.add(Rectangle::new(1.0, 1.0));
    let cards = [0, 1, 2, 3].map(|k| meshes.add(smoke::card(k)));
    for blaze in 0..MOST {
        for card in 0..FLAMES + PLUMES {
            let mut entity = commands.spawn((
                Lick { blaze, card },
                of,
                NotShadowCaster,
                NotShadowReceiver,
                Visibility::Hidden,
                Transform::default(),
            ));
            if card < FLAMES {
                entity.insert((
                    Mesh3d(square.clone()),
                    MeshMaterial3d(flames[card % 3].clone()),
                ));
            } else {
                let age = (card - FLAMES) * 3 / PLUMES;
                entity.insert((
                    Mesh3d(cards[card % 4].clone()),
                    MeshMaterial3d(plumes[age].clone()),
                ));
            }
        }
        commands.spawn((
            Glow(blaze),
            of,
            PointLight {
                color: Color::linear_rgb(1.0, 0.38, 0.08),
                intensity: 700_000.0,
                range: 30.0,
                ..default()
            },
            Visibility::Hidden,
            Transform::default(),
        ));
    }
}

fn burn(
    time: Res<Time>,
    fires: Res<Blazes>,
    camera: Query<&Transform, (With<MainCamera>, Without<Lick>, Without<Glow>)>,
    mut licks: Query<(&Lick, &mut Transform, &mut Visibility), Without<Glow>>,
    mut glows: Query<(&Glow, &mut Transform, &mut Visibility), Without<Lick>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let t = time.elapsed_secs();
    for (lick, mut at, mut visible) in &mut licks {
        let Some(blaze) = fires.0.get(lick.blaze) else {
            visible.set_if_neq(Visibility::Hidden);
            continue;
        };
        let drawn = blaze.flames || (FLAMES..FLAMES + WISPS).contains(&lick.card);
        if !drawn {
            visible.set_if_neq(Visibility::Hidden);
            continue;
        }
        visible.set_if_neq(Visibility::Inherited);
        let r = |m| hash((lick.blaze * 97 + lick.card) as i32, m);
        let across = Vec3::new((r(1) - 0.5) * 1.6, 0.0, (r(2) - 0.5) * 1.1) * blaze.reach;
        if lick.card < FLAMES {
            let age = (t * (0.9 + 0.7 * r(3)) + r(4)).fract();
            let size = (1.0 - age * 0.75) * (1.1 + 1.3 * r(5));
            at.translation = blaze.at + across + Vec3::Y * (0.9 + 2.0 * r(6) + age * 2.2);
            at.translation.x += 0.25 * noise(t * 3.0 + r(7) * 9.0, age * 2.0);
            // Upright, turned to the eye.
            let to = camera.translation - at.translation;
            at.rotation = Quat::from_rotation_y(to.x.atan2(to.z));
            at.scale = Vec3::new(size * 0.8, size * 1.5, 1.0);
        } else {
            let cards = if blaze.flames { PLUMES } else { WISPS };
            let age = (t / 11.0 + (lick.card - FLAMES) as f32 / cards as f32 + r(3) * 0.05).fract();
            let drift = Vec3::new(9.0, 0.0, -3.0) * age * age;
            let width = (2.0 + 7.0 * age) * if blaze.flames { 1.0 } else { 0.5 };
            at.translation = blaze.at + across * (1.0 - age) + Vec3::Y * (3.0 + 17.0 * age) + drift;
            at.rotation = camera.rotation * Quat::from_rotation_z(r(5) * TAU + age);
            at.scale = Vec3::new(width, width * 0.8, 1.0);
        }
    }
    for (glow, mut at, mut visible) in &mut glows {
        match fires.0.get(glow.0).filter(|b| b.flames) {
            Some(blaze) => {
                visible.set_if_neq(Visibility::Inherited);
                at.translation = blaze.at + Vec3::Y * 3.0;
            }
            None => {
                visible.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

pub fn plugin(app: &mut App) {
    on_arrival(app, setup.in_set(ArriveSet::Build));
    app.init_resource::<Blazes>()
        .add_systems(Leave, forget::<Blazes>)
        .add_systems(
            Update,
            (follow_blazes.run_if(resource_changed::<Timeline>), burn)
                .chain()
                .after(super::projects::ReadVillage)
                .in_set(Phase::Show),
        );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settlement::lands;
    use crate::settlement::projects::tests::{colours, everything};
    use kepler_sim::EventId;
    use kepler_sim::works::{Burnt, Stage};

    #[test]
    fn a_burnt_house_is_a_black_roofless_shell() {
        for land in Homeland::ALL {
            let ways = lands::ways(land);
            for variant in 0..plan::VARIANTS {
                let shape = Shape {
                    variant,
                    size: Some(0),
                };
                let lived = (ways.house)(shape);
                let burnt = charred((ways.house)(shape), shape, ways, land);
                assert!(burnt.near.triangles() > 100, "{land} {variant}");
                // Without a roof the back wall is seen from within.
                let [_, d, high, _] = shape.measures();
                let seen = (0..40).filter(|n| {
                    let x = (*n as f32 / 39.0 - 0.5) * 3.0;
                    let (eye, to) = (Vec3::new(x, high * 0.5, 0.0), Vec3::new(x, high * 0.5, -d));
                    burnt.near.hides(eye, to)
                });
                assert!(seen.count() > 20, "{land} {variant}: no back wall");
                let light = |shell: super::super::mesh::Shell| {
                    let c = colours(&shell.mesh());
                    c.iter().map(|c| c[0] + c[1] + c[2]).sum::<f32>() / c.len() as f32
                };
                let roof = shape.measures()[2] + shape.measures()[3] * 0.9;
                let (mut high_up, mut was) = (burnt.far, lived.far);
                high_up.keep(|p| p.y > roof && p.x.abs() < 1.0);
                was.keep(|p| p.y > roof && p.x.abs() < 1.0);
                assert!(high_up.triangles() <= was.triangles(), "{land} {variant}");
                let (dark, fair) = (light(burnt.near), light(lived.near));
                assert!(dark < fair * 0.45, "{land} {variant}: {dark} of {fair}");
            }
        }
    }

    fn event(tick: Tick, kind: EventKind) -> Event {
        Event {
            id: EventId(0),
            tick,
            kind,
            causes: Vec::new(),
            people: Vec::new(),
            household: None,
            approximate: false,
        }
    }

    #[test]
    fn only_what_burned_flames_and_a_struck_roof_smokes_for_an_hour() {
        let at = DAY - 10;
        let events = [
            event(
                at,
                EventKind::LightningStruck {
                    mark: Mark::Home(3),
                },
            ),
            event(
                at,
                EventKind::LightningStruck {
                    mark: Mark::Work(1),
                },
            ),
            event(at, EventKind::StoreBurned { grams: 5 }),
        ];
        // The house did not catch, and nothing pretends that it did.
        let marks = |now| struck(events.iter(), now).into_iter().map(|s| s.1);
        assert!(marks(at).eq([Mark::Work(1), Mark::Store]));
        // Midnight puts nothing out.
        assert!(marks(at + SMOKES_FOR - 1).eq([Mark::Work(1), Mark::Store]));
        assert!(marks(at + FLAMES_FOR - 1).eq([Mark::Store]));
        assert!(marks(at + FLAMES_FOR).next().is_none());

        let valley = Valley::generate(7);
        let works = everything();
        let all: Vec<Mark> = (0..works.built.len() as u32).map(Mark::Work).collect();
        for (mark, work) in all.iter().zip(&works.built) {
            let here = blazes(&valley, &works, &[*mark], std::iter::empty());
            let open = matches!(work.kind, WorkKind::Channel | WorkKind::Clearing);
            assert_eq!(here.len(), usize::from(!open), "{:?}", work.kind);
            assert!(here.iter().all(|b| !b.flames), "{:?}", work.kind);
        }
        let mut ruined = works.clone();
        for work in &mut ruined.built {
            work.stage = Stage::Ruined;
        }
        assert!(blazes(&valley, &ruined, &all, std::iter::empty()).is_empty());
        let here = blazes(
            &valley,
            &works,
            &[Mark::Work(0), Mark::Store],
            [3].into_iter(),
        );
        let flames: Vec<bool> = here.iter().map(|b| b.flames).collect();
        assert_eq!(flames, [true, true, false], "the store, a house, a work");

        let works = Works {
            burnt: vec![Burnt {
                plot: 3,
                left: 1,
                event: EventId(9),
            }],
            ..Works::default()
        };
        let lit = 10 * DAY - 10;
        let after = |time: Tick| smouldering(&works, lit + time, |_| Some(lit));
        assert_eq!(after(0), [(3, true)]);
        assert_eq!(after(FLAMES_FOR - 1), [(3, true)]);
        assert_eq!(after(FLAMES_FOR), [(3, false)]);
        assert_eq!(after(2 * DAY), [(3, false)]);
        assert!(after((SMOULDER_DAYS + 2) * DAY).is_empty());
    }
}
