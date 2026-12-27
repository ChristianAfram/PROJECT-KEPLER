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
use crate::camera::MainCamera;
use crate::crowd::PersonMark;
use crate::space;

const WARM: [f32; 3] = [0.98, 0.80, 0.50];
const COLD: [f32; 3] = [0.52, 0.68, 0.90];
/// Above the ground, over heads of grass and fences, metres.
const ABOVE_M: f32 = 1.2;
/// Straight pieces of one line, so that it follows the ground.
const PIECES: usize = 24;
/// How high a line arches in the middle, by its length and at the most, so
/// that walls do not hide it.
const ARCH: f32 = 0.12;
const ARCH_M: f32 = 6.0;
/// Width on screen, as a share of the picture's height: 2 px at 1080.
const WIDTH: f32 = 2.0 / 1080.0;
/// Strengths a mark can have, and the strongest.
const SHADES: u8 = 8;
const STRONGEST: f32 = 0.9;
/// At the far end of a line, against its start.
const FAINTEST: f32 = 0.3;
/// Towards somebody out of view a line goes only this far, metres.
const STUB_M: f32 = 9.0;
const RING_M: f32 = 0.7;
/// Shade of a ring.
const RING_SHADE: u8 = 5;

#[derive(Component, Clone, Copy)]
pub struct Mark {
    #[cfg(test)]
    pub to: PersonId,
    pub warm: bool,
    pub ring: bool,
    /// From 1, faint, to [`SHADES`].
    pub shade: u8,
}

#[derive(Resource)]
pub struct Looks {
    piece: Handle<Mesh>,
    ring: Handle<Mesh>,
    warm: Vec<Handle<StandardMaterial>>,
    cold: Vec<Handle<StandardMaterial>>,
}

pub fn prepare(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut shades = |[r, g, b]: [f32; 3]| {
        (1..=SHADES)
            .map(|n| {
                let alpha = STRONGEST * f32::from(n) / f32::from(SHADES);
                materials.add(StandardMaterial {
                    base_color: Color::srgba(r, g, b, alpha),
                    alpha_mode: AlphaMode::Blend,
                    unlit: true,
                    ..default()
                })
            })
            .collect()
    };
    let (warm, cold) = (shades(WARM), shades(COLD));
    commands.insert_resource(Looks {
        piece: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        ring: meshes.add(Torus {
            minor_radius: 0.04,
            major_radius: 1.0,
        }),
        warm,
        cold,
    });
}

/// The eye: where it is, and what it has in front of it.
struct Eye {
    at: Transform,
    /// Tangents of half the angle of view, across and up.
    half: Vec2,
}

impl Eye {
    fn sees(&self, point: Vec3) -> bool {
        let local = self.at.to_matrix().inverse().transform_point3(point);
        let deep = -local.z;
        deep > 0.0 && local.x.abs() <= deep * self.half.x && local.y.abs() <= deep * self.half.y
    }

    /// What is this many metres across at `point` covers [`WIDTH`].
    fn width(&self, point: Vec3) -> f32 {
        self.at.translation.distance(point) * 2.0 * self.half.y * WIDTH
    }
}

pub fn draw(
    mut commands: Commands,
    selection: Res<Selection>,
    timeline: Res<Timeline>,
    camera: Option<Single<(&Transform, &Projection), (With<MainCamera>, Without<Mark>)>>,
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
    let eye = camera.and_then(|camera| match *camera {
        (at, Projection::Perspective(lens)) => {
            let up = (lens.fov / 2.0).tan();
            Some(Eye {
                at: *at,
                half: Vec2::new(up * lens.aspect_ratio, up),
            })
        }
        _ => None,
    });
    let mut wanted = Vec::new();
    if let Selection::Person(id) = *selection
        && let Some(from) = place(id)
        && let Some(eye) = &eye
    {
        // Whatever comes nearer the eye than the person does fades away.
        let reach = eye.at.translation.distance(from).max(1.0);
        let near = |at: Vec3| {
            let share = eye.at.translation.distance(at) / reach;
            ((share - 0.3) / 0.6).clamp(0.0, 1.0)
        };
        for (to, kind, _) in close_to(world, id) {
            let Some(end) = place(to) else { continue };
            let warm = kind != TieKind::Grudge;
            let long = from.distance(end);
            let arch = (long * ARCH).min(ARCH_M);
            let over = |share: f32| {
                let at = from.lerp(end, share);
                let ground = space::height(valley, at);
                at.with_y(ground + ABOVE_M + arch * (std::f32::consts::PI * share).sin())
            };
            let seen = eye.sees(end);
            let goes = if seen {
                1.0
            } else {
                (STUB_M / long.max(STUB_M)).min(1.0)
            };
            for n in 0..PIECES {
                let share = |n: usize| goes * n as f32 / PIECES as f32;
                let (a, b) = (over(share(n)), over(share(n + 1)));
                let (way, middle) = (b - a, (a + b) / 2.0);
                let along = n as f32 / PIECES as f32;
                let strength = (1.0 - along * (1.0 - FAINTEST)) * near(middle);
                let shade = (strength * f32::from(SHADES)).round() as u8;
                if way.length() < 0.001 || shade == 0 {
                    continue;
                }
                let width = eye.width(middle);
                let piece = Transform::from_translation(middle)
                    .looking_to(way, Vec3::Y)
                    .with_scale(Vec3::new(width, width, way.length()));
                let mark = Mark {
                    #[cfg(test)]
                    to,
                    warm,
                    ring: false,
                    shade,
                };
                wanted.push((mark, piece));
            }
            if seen {
                let round = Transform::from_translation(end + Vec3::Y * 0.1)
                    .with_scale(Vec3::splat(RING_M));
                let mark = Mark {
                    #[cfg(test)]
                    to,
                    warm,
                    ring: true,
                    shade: RING_SHADE,
                };
                wanted.push((mark, round));
            }
        }
    }
    let look = |mark: &Mark| {
        let mesh = if mark.ring { &looks.ring } else { &looks.piece };
        let paints = if mark.warm { &looks.warm } else { &looks.cold };
        let paint = &paints[usize::from(mark.shade - 1)];
        (Mesh3d(mesh.clone()), MeshMaterial3d(paint.clone()))
    };
    let mut wanted = wanted.into_iter();
    for (entity, mut mark, mut transform) in &mut marks {
        let Some((now, at)) = wanted.next() else {
            commands.entity(entity).despawn();
            continue;
        };
        if (mark.warm, mark.ring, mark.shade) != (now.warm, now.ring, now.shade) {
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
    use kepler_sim::{Bonds, Homeland, Sim, Tradition, WithGods, World};

    use super::*;

    fn residents_close_to(world: &World, id: PersonId) -> Vec<(PersonId, TieKind, i32)> {
        let all = close_to(world, id).into_iter();
        all.filter(|(to, ..)| world.person(*to).is_resident())
            .collect()
    }

    #[test]
    fn lines_lead_to_those_close_warm_or_cold_and_go_with_the_page() {
        let sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        let mut sim = sim.with_ties(Bonds::On);
        // Until somebody has both a warm tie and a grudge, and none under one roof.
        let one = (30..60).find_map(|year| {
            sim.advance(year * YEAR - sim.world().tick);
            let world = sim.world();
            let mut all = world.residents.iter().copied();
            all.find(|id| {
                let close = residents_close_to(world, *id);
                let home = |id: PersonId| world.person(id).household;
                // With no figures everybody is at their house, and no line leads to
                // one under the same roof.
                close.iter().any(|c| c.1 == TieKind::Grudge)
                    && close.iter().any(|c| c.1 != TieKind::Grudge)
                    && close.iter().all(|c| home(c.0) != home(*id))
            })
        });
        let one = one.expect("somebody with both");
        let expected: Vec<(PersonId, bool)> = residents_close_to(sim.world(), one)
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
        // Far off and looking at the village, so that all of it is in view.
        let lens = PerspectiveProjection::default();
        let up = (lens.fov / 2.0).tan();
        app.world_mut().spawn((
            MainCamera,
            Transform::from_xyz(0.0, 900.0, 900.0).looking_at(Vec3::ZERO, Vec3::Y),
            Projection::Perspective(lens),
        ));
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

        // Each line is strongest at the person and fades along the way.
        let of = |to: PersonId| drawn.iter().filter(move |m| !m.ring && m.to == to);
        for &(to, _) in &rings {
            let shades: Vec<u8> = of(to).map(|m| m.shade).collect();
            assert!(shades.windows(2).all(|w| w[0] >= w[1]), "{shades:?}");
            assert!(shades.first() > shades.last(), "{shades:?}");
        }
        // Thin, and as thin near the eye as far from it.
        let eye = Vec3::new(0.0, 900.0, 900.0);
        let world = app.world_mut();
        let mut pieces = world.query::<(&Mark, &Transform)>();
        for (_, at) in pieces.iter(world).filter(|(m, _)| !m.ring) {
            let px = at.scale.x / (at.translation.distance(eye) * 2.0 * up) * 1080.0;
            assert!((px - 2.0).abs() < 0.01, "{px} px");
        }

        // Out of view, a short stub that points their way.
        let mut camera = world.query_filtered::<&mut Transform, With<MainCamera>>();
        let mut at = camera.single_mut(world).expect("the camera");
        at.rotate_local_y(std::f32::consts::PI);
        app.update();
        let turned = marks(&mut app);
        assert!(turned.iter().all(|m| !m.ring));
        let world = app.world_mut();
        let mut pieces = world.query_filtered::<&Transform, With<Mark>>();
        let long: f32 = pieces.iter(world).map(|t| t.scale.z).sum();
        assert!(long <= rings.len() as f32 * STUB_M * 1.3, "{long}");

        app.insert_resource(Selection::None);
        app.update();
        assert!(marks(&mut app).is_empty());
    }
}
