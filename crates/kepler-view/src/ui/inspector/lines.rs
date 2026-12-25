//! Who is close to the person on the panel, marked on the ground: a line to
//! each and a ring round them, warm for friend and love, cold for grudge.
//! Gone with the page. To somebody indoors it leads to their house.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use kepler_sim::PersonId;
use kepler_sim::ties::TieKind;

use super::Selection;
use super::bonds::close_to;
use crate::bridge::Timeline;
use crate::camera::Rig;
use crate::crowd::PersonMark;
use crate::space;

const WARM: Color = Color::srgb(1.0, 0.62, 0.16);
const COLD: Color = Color::srgb(0.30, 0.62, 1.0);
/// Above the ground, over heads of grass and fences, metres.
const ABOVE_M: f32 = 1.2;
/// Straight pieces of one line, so that it follows the ground.
const PIECES: usize = 16;
/// How high a line arches in the middle, by its length and at the most, so
/// that walls do not hide it.
const ARCH: f32 = 0.18;
const ARCH_M: f32 = 8.0;
/// Width of a line against the camera's distance, and at the least.
const WIDTH: f32 = 0.003;
const LEAST_M: f32 = 0.05;
const RING_M: f32 = 1.1;

#[derive(Component, Clone, Copy)]
pub struct Mark {
    #[cfg(test)]
    pub to: PersonId,
    pub warm: bool,
    pub ring: bool,
}

#[derive(Resource)]
pub struct Looks {
    piece: Handle<Mesh>,
    ring: Handle<Mesh>,
    warm: Handle<StandardMaterial>,
    cold: Handle<StandardMaterial>,
}

pub fn prepare(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut plain = |base_color| {
        materials.add(StandardMaterial {
            base_color,
            unlit: true,
            ..default()
        })
    };
    let (warm, cold) = (plain(WARM), plain(COLD));
    commands.insert_resource(Looks {
        piece: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        ring: meshes.add(Torus {
            minor_radius: 0.09,
            major_radius: 1.0,
        }),
        warm,
        cold,
    });
}

pub fn draw(
    mut commands: Commands,
    selection: Res<Selection>,
    timeline: Res<Timeline>,
    rig: Option<Res<Rig>>,
    looks: Res<Looks>,
    people: Query<(&PersonMark, &Transform, Option<&Visibility>), Without<Mark>>,
    mut marks: Query<(Entity, &mut Mark, &mut Transform)>,
) {
    let (world, valley) = (timeline.world(), timeline.valley());
    let place = |id: PersonId| {
        let person = world.people.get(id.index()).filter(|p| p.is_resident())?;
        let figure = people.iter().find(|(mark, ..)| mark.0 == id);
        if let Some((_, at, seen)) = figure
            && seen != Some(&Visibility::Hidden)
        {
            return Some(at.translation);
        }
        let home = world.household(person.household).plot?;
        Some(space::ground(valley, *valley.homes.get(home as usize)?))
    };
    let mut wanted = Vec::new();
    if let Selection::Person(id) = *selection
        && let Some(from) = place(id)
    {
        let width = (rig.map_or(0.0, |r| r.distance()) * WIDTH).max(LEAST_M);
        for (to, kind, _) in close_to(world, id) {
            let Some(end) = place(to) else { continue };
            let warm = kind != TieKind::Grudge;
            let arch = (from.distance(end) * ARCH).min(ARCH_M);
            let over = |share: f32| {
                let at = from.lerp(end, share);
                let ground = space::height(valley, at);
                at.with_y(ground + ABOVE_M + arch * (std::f32::consts::PI * share).sin())
            };
            for n in 0..PIECES {
                let a = over(n as f32 / PIECES as f32);
                let b = over((n + 1) as f32 / PIECES as f32);
                let way = b - a;
                if way.length() < 0.01 {
                    continue;
                }
                let piece = Transform::from_translation((a + b) / 2.0)
                    .looking_to(way, Vec3::Y)
                    .with_scale(Vec3::new(width, width, way.length()));
                let ring = false;
                let mark = Mark {
                    #[cfg(test)]
                    to,
                    warm,
                    ring,
                };
                wanted.push((mark, piece));
            }
            let radius = RING_M.max(width * 6.0);
            let round = Transform::from_translation(end + Vec3::Y * 0.3).with_scale(Vec3::new(
                radius,
                radius.min(3.0),
                radius,
            ));
            let ring = true;
            let mark = Mark {
                #[cfg(test)]
                to,
                warm,
                ring,
            };
            wanted.push((mark, round));
        }
    }
    let look = |mark: &Mark| {
        let mesh = if mark.ring { &looks.ring } else { &looks.piece };
        let paint = if mark.warm { &looks.warm } else { &looks.cold };
        (Mesh3d(mesh.clone()), MeshMaterial3d(paint.clone()))
    };
    let mut wanted = wanted.into_iter();
    for (entity, mut mark, mut transform) in &mut marks {
        let Some((now, at)) = wanted.next() else {
            commands.entity(entity).despawn();
            continue;
        };
        if (mark.warm, mark.ring) != (now.warm, now.ring) {
            commands.entity(entity).insert(look(&now));
        }
        *mark = now;
        transform.set_if_neq(at);
    }
    for (mark, at) in wanted {
        commands.spawn((mark, at, look(&mark), NotShadowCaster));
    }
}

#[cfg(test)]
mod tests {
    use kepler_sim::clock::YEAR;
    use kepler_sim::{Bonds, Homeland, Sim, Tradition, WithGods};

    use super::*;

    #[test]
    fn lines_lead_to_those_close_warm_or_cold_and_go_with_the_page() {
        let sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        let mut sim = sim.with_ties(Bonds::On);
        sim.advance(30 * YEAR);
        let world = sim.world();
        let resident = |id: &PersonId| world.person(*id).is_resident();
        let close = |id: PersonId| {
            let all = close_to(world, id).into_iter();
            all.filter(|(to, ..)| resident(to)).collect::<Vec<_>>()
        };
        let cold = |id: &PersonId| close(*id).iter().any(|c| c.1 == TieKind::Grudge);
        let warm = |id: &PersonId| close(*id).iter().any(|c| c.1 != TieKind::Grudge);
        let mut all = world.residents.iter().copied();
        let one = all
            .find(|id| cold(id) && warm(id))
            .expect("somebody with both");
        let expected: Vec<(PersonId, bool)> = close(one)
            .iter()
            .map(|c| (c.0, c.1 != TieKind::Grudge))
            .collect();

        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .insert_resource(Timeline::of(sim))
            .insert_resource(Selection::Person(one))
            .add_systems(Startup, prepare)
            .add_systems(Update, draw);
        app.update();
        let marks = |app: &mut App| {
            let world = app.world_mut();
            let mut marks = world.query::<&Mark>();
            marks.iter(world).copied().collect::<Vec<_>>()
        };
        let drawn = marks(&mut app);
        let mut rings: Vec<(PersonId, bool)> = drawn
            .iter()
            .filter(|m| m.ring)
            .map(|m| (m.to, m.warm))
            .collect();
        let mut expected = expected;
        rings.sort_unstable();
        expected.sort_unstable();
        assert_eq!(rings, expected);
        assert!(drawn.iter().any(|m| !m.ring && m.warm));
        assert!(drawn.iter().any(|m| !m.ring && !m.warm));

        app.insert_resource(Selection::None);
        app.update();
        assert!(marks(&mut app).is_empty());
    }
}
