//! Choosing things in the world, and showing what is chosen there: clicks,
//! Escape, the ring on the ground and the camera that follows a person.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use kepler_sim::valley::{Field, Valley};
use kepler_sim::{HouseholdId, PersonId, WorkKind, World};

use super::super::{PointerOnUi, Selection, theme};
use crate::bridge::Timeline;
use crate::camera::{MainCamera, Rig};
use crate::crowd::PersonMark;
use crate::moving::{Moving, Travel};
use crate::settlement::HouseholdMark;
use crate::space;

/// How near the pointer must be to a person, and to a home, logical pixels.
const PERSON_PX: f32 = 16.0;
const HOME_PX: f32 = 30.0;
/// Works are larger than houses and stand by themselves.
const WORK_PX: f32 = 36.0;
/// The pointer may move this far between press and release and still click.
const CLICK_PX: f32 = 5.0;
/// Heights aimed at, metres at true size.
const CHEST_M: f32 = 0.9;
const HOUSE_M: f32 = 2.5;
/// The village reaches this far beyond its outermost home, metres.
const VILLAGE_MARGIN_M: f32 = 30.0;
/// Farthest a click can reach the ground, metres.
const RAY_M: f32 = 150_000.0;

const PERSON_RING_M: f32 = 1.1;
const HOME_RING_M: f32 = 9.0;
const WORK_RING_M: f32 = 14.0;
const SHRINE_RING_M: f32 = 7.2;
/// The ring grows beyond this camera distance, so that it stays in sight.
const RING_TRUE_TO: f32 = 220.0;
const RING_LIFT: f32 = 0.4;
/// Camera distance when starting to follow somebody, metres.
const FOLLOW_M: f32 = 110.0;

/// What a click means: a person near the pointer comes before a home or a work,
/// the nearer of those before the field being pointed at, and that before the
/// village.
pub fn choose(
    pointer: Vec2,
    people: impl Iterator<Item = (PersonId, Vec2)>,
    homes: impl Iterator<Item = (HouseholdId, Vec2)>,
    works: impl Iterator<Item = (u32, Vec2)>,
    field: Option<u32>,
    in_village: bool,
) -> Selection {
    fn nearest<T>(
        pointer: Vec2,
        within: f32,
        all: impl Iterator<Item = (T, Vec2)>,
    ) -> Option<(T, f32)> {
        all.map(|(id, at)| (id, at.distance(pointer)))
            .filter(|(_, d)| *d <= within)
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }
    if let Some((id, _)) = nearest(pointer, PERSON_PX, people) {
        return Selection::Person(id);
    }
    let home = nearest(pointer, HOME_PX, homes);
    let work = nearest(pointer, WORK_PX, works);
    match (home, work) {
        (Some((id, h)), Some((_, w))) if h <= w => return Selection::Household(id),
        (_, Some((at, _))) => return Selection::Work(at),
        (Some((id, _)), None) => return Selection::Household(id),
        (None, None) => {}
    }
    if let Some(at) = field {
        return Selection::Work(at);
    }
    if in_village {
        Selection::Village
    } else {
        Selection::None
    }
}

/// Whether a point of the valley lies among the homes people live in.
pub fn in_village(world: &World, valley: &Valley, at: [f32; 2]) -> bool {
    let from_square = |p: [f32; 2]| Vec2::from(p).distance(Vec2::from(valley.square));
    let reach = world
        .resident_households()
        .filter_map(|h| valley.homes.get(h.plot? as usize))
        .map(|home| from_square(*home))
        .fold(0.0, f32::max);
    from_square(at) <= reach + VILLAGE_MARGIN_M
}

fn in_field(field: &Field, at: [f32; 2]) -> bool {
    let along = Vec2::from_angle(-field.angle).rotate(Vec2::from(at) - Vec2::from(field.centre));
    along.x.abs() <= field.size[0] / 2.0 && along.y.abs() <= field.size[1] / 2.0
}

/// The cleared field under a point, by its place in the list of works.
fn clearing_at(world: &World, valley: &Valley, at: [f32; 2]) -> Option<u32> {
    let found = world.works.built.iter().position(|work| {
        let field = valley.clearings.get(work.nth as usize);
        work.kind == WorkKind::Clearing && field.is_some_and(|f| in_field(f, at))
    });
    found.map(|n| n as u32)
}

/// Where a ray meets the ground, by marching along it in growing steps.
fn ground_hit(valley: &Valley, ray: Ray3d) -> Option<[f32; 2]> {
    let below = |t: f32| {
        let p = ray.get_point(t);
        p.y <= space::height(valley, p)
    };
    let (mut from, mut to) = (0.0, 1.0);
    while !below(to) {
        from = to;
        to += (to * 0.02).max(2.0);
        if to > RAY_M {
            return None;
        }
    }
    for _ in 0..16 {
        let mid = 0.5 * (from + to);
        if below(mid) {
            to = mid;
        } else {
            from = mid;
        }
    }
    Some(space::to_valley(valley, ray.get_point(to)))
}

pub fn click(
    buttons: Res<ButtonInput<MouseButton>>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
    on_ui: Res<PointerOnUi>,
    timeline: Res<Timeline>,
    people: Query<(&PersonMark, &Transform, &Visibility)>,
    homes: Query<(&HouseholdMark, &GlobalTransform)>,
    going: (Option<Res<Moving>>, Option<Res<Travel>>),
    mut pressed: Local<Option<Vec2>>,
    mut selection: ResMut<Selection>,
) {
    // Nobody can point at a land behind the dark panel.
    if let (Some(moving), Some(travel)) = &going
        && !moving.settled(travel)
    {
        *pressed = None;
        return;
    }
    let cursor = window.cursor_position();
    if buttons.just_pressed(MouseButton::Left) {
        *pressed = cursor.filter(|_| !on_ui.0);
    }
    if !buttons.just_released(MouseButton::Left) {
        return;
    }
    let (Some(start), Some(pointer)) = (pressed.take(), cursor) else {
        return;
    };
    if on_ui.0 || start.distance(pointer) > CLICK_PX {
        return;
    }
    let (camera, view) = *camera;
    let on_screen = |at: Vec3| camera.world_to_viewport(view, at).ok();
    let valley = timeline.valley();
    let ground = camera
        .viewport_to_world(view, pointer)
        .ok()
        .and_then(|ray| ground_hit(valley, ray));
    let works = timeline.world().works.built.iter().enumerate();
    let chosen = choose(
        pointer,
        people
            .iter()
            .filter(|(_, _, shown)| **shown != Visibility::Hidden)
            .filter_map(|(mark, at, _)| {
                let chest = at.translation + Vec3::Y * CHEST_M * at.scale.y;
                Some((mark.0, on_screen(chest)?))
            }),
        homes.iter().filter_map(|(mark, at)| {
            Some((mark.0, on_screen(at.translation() + Vec3::Y * HOUSE_M)?))
        }),
        works.filter_map(|(n, work)| {
            let at = space::ground(valley, valley.site(work.kind, work.nth));
            Some((n as u32, on_screen(at + Vec3::Y * HOUSE_M)?))
        }),
        ground.and_then(|at| clearing_at(timeline.world(), valley, at)),
        ground.is_some_and(|at| in_village(timeline.world(), valley, at)),
    );
    // A shrine is large and stands among the houses: near it, it is meant.
    let shrines = timeline.world().gods.iter().flat_map(|g| &g.shrines);
    let shrine = shrines
        .enumerate()
        .filter_map(|(n, s)| {
            let at = space::ground(valley, valley.shrine(s.god, s.built_of));
            let away = on_screen(at + Vec3::Y * HOUSE_M)?.distance(pointer);
            Some((n as u32, away))
        })
        .filter(|(_, away)| *away <= WORK_PX)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let chosen = match shrine {
        Some((n, _)) if !matches!(chosen, Selection::Person(_)) => Selection::Shrine(n),
        _ => chosen,
    };
    selection.set_if_neq(chosen);
}

/// Where the selected person or home is, and the ring that fits it.
fn selected_place(
    selection: Selection,
    timeline: &Timeline,
    people: &Query<(&PersonMark, &Transform), Without<Ring>>,
) -> Option<(Vec3, f32)> {
    let (world, valley) = (timeline.world(), timeline.valley());
    match selection {
        Selection::Person(id) => people
            .iter()
            .find(|(mark, _)| mark.0 == id)
            .map(|(_, at)| (at.translation, PERSON_RING_M * at.scale.x.max(1.0))),
        Selection::Household(id) => {
            let plot = world.households.get(id.index())?.plot?;
            let home = valley.homes.get(plot as usize)?;
            Some((space::ground(valley, *home), HOME_RING_M))
        }
        Selection::Shrine(at) => {
            let shrine = world.gods.as_ref()?.shrines.get(at as usize)?;
            let site = valley.shrine(shrine.god, shrine.built_of);
            Some((space::ground(valley, site), SHRINE_RING_M))
        }
        Selection::Work(at) => {
            let work = world.works.built.get(at as usize)?;
            let site = valley.site(work.kind, work.nth);
            Some((space::ground(valley, site), WORK_RING_M))
        }
        _ => None,
    }
}

#[derive(Component)]
pub struct Ring;

/// A shrine is looked at from close by: its ring is a fine line.
#[derive(Resource)]
pub struct RingMeshes {
    broad: Handle<Mesh>,
    fine: Handle<Mesh>,
}

pub fn spawn_ring(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut torus = |minor_radius| {
        meshes.add(Torus {
            minor_radius,
            major_radius: 1.0,
        })
    };
    let (broad, fine) = (torus(0.09), torus(0.022));
    commands.insert_resource(RingMeshes {
        broad: broad.clone(),
        fine,
    });
    commands.spawn((
        Ring,
        Mesh3d(broad),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: theme::ACTIVE,
            unlit: true,
            ..default()
        })),
        Visibility::Hidden,
        NotShadowCaster,
    ));
}

pub fn place_ring(
    selection: Res<Selection>,
    timeline: Res<Timeline>,
    rig: Res<Rig>,
    people: Query<(&PersonMark, &Transform), Without<Ring>>,
    meshes: Res<RingMeshes>,
    mut ring: Single<(&mut Transform, &mut Visibility, &mut Mesh3d), With<Ring>>,
) {
    let (transform, visibility, mesh) = &mut *ring;
    let wanted = match *selection {
        Selection::Shrine(_) => &meshes.fine,
        _ => &meshes.broad,
    };
    if mesh.0 != *wanted {
        mesh.0 = wanted.clone();
    }
    let Some((at, radius)) = selected_place(*selection, &timeline, &people) else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    let radius = radius * (rig.distance() / RING_TRUE_TO).max(1.0);
    visibility.set_if_neq(Visibility::Inherited);
    transform.set_if_neq(
        Transform::from_translation(at + Vec3::Y * RING_LIFT).with_scale(Vec3::new(
            radius,
            radius.min(3.0),
            radius,
        )),
    );
}

/// The person the camera stays with.
#[derive(Resource, Default)]
pub struct Following {
    pub person: Option<PersonId>,
    /// The focus last given to the camera; anything else means the player moved.
    given: Option<Vec3>,
}

impl Following {
    pub fn toggle(&mut self, id: PersonId) {
        self.person = (self.person != Some(id)).then_some(id);
        self.given = None;
    }

    fn stop(&mut self) {
        self.person = None;
        self.given = None;
    }
}

pub fn follow(
    selection: Res<Selection>,
    mut following: ResMut<Following>,
    mut rig: ResMut<Rig>,
    people: Query<(&PersonMark, &Transform)>,
) {
    let Some(id) = following.person else { return };
    let figure = people.iter().find(|(mark, _)| mark.0 == id);
    let moved = following.given.is_some_and(|f| f != rig.goal.focus);
    let (true, false, Some((_, at))) = (*selection == Selection::Person(id), moved, figure) else {
        following.stop();
        return;
    };
    let focus = at.translation.with_y(0.0);
    if following.given.is_none() {
        rig.visit(focus, FOLLOW_M);
    } else if rig.goal.focus != focus {
        rig.goal.focus = focus;
    }
    following.given = Some(focus);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::View;

    #[test]
    fn a_person_beats_a_home_beats_the_village() {
        let pointer = Vec2::new(100.0, 100.0);
        let at = |x: f32| pointer + Vec2::new(x, 0.0);
        let people = [(PersonId(1), at(15.0)), (PersonId(2), at(-9.0))];
        let homes = [(HouseholdId(3), at(1.0)), (HouseholdId(4), at(29.0))];
        let pick = |p: &[(PersonId, Vec2)], h: &[(HouseholdId, Vec2)], village| {
            let (p, h) = (p.iter().copied(), h.iter().copied());
            choose(pointer, p, h, std::iter::empty(), None, village)
        };
        assert_eq!(pick(&people, &homes, true), Selection::Person(PersonId(2)));
        let far = [(PersonId(1), at(17.0))];
        assert_eq!(
            pick(&far, &homes, true),
            Selection::Household(HouseholdId(3))
        );
        assert_eq!(
            pick(&far, &[(HouseholdId(4), at(31.0))], true),
            Selection::Village
        );
        assert_eq!(pick(&[], &[], false), Selection::None);
    }

    #[test]
    fn a_work_is_picked_by_the_nearer_point_or_by_its_field() {
        let pointer = Vec2::new(100.0, 100.0);
        let at = |x: f32| pointer + Vec2::new(x, 0.0);
        let person = [(PersonId(1), at(10.0))];
        let home = [(HouseholdId(3), at(20.0))];
        let pick = |p: &[(PersonId, Vec2)], w: f32, field| {
            let (p, h) = (p.iter().copied(), home.iter().copied());
            choose(pointer, p, h, [(2, at(w))].into_iter(), field, true)
        };
        assert_eq!(pick(&person, 1.0, Some(5)), Selection::Person(PersonId(1)));
        assert_eq!(pick(&[], 1.0, None), Selection::Work(2));
        assert_eq!(pick(&[], 25.0, None), Selection::Household(HouseholdId(3)));
        let alone = |w, field| {
            choose(
                pointer,
                std::iter::empty(),
                std::iter::empty(),
                w,
                field,
                true,
            )
        };
        assert_eq!(alone([(2, at(35.0))].into_iter(), None), Selection::Work(2));
        assert_eq!(
            alone([(2, at(50.0))].into_iter(), Some(5)),
            Selection::Work(5)
        );
        assert_eq!(alone([(2, at(50.0))].into_iter(), None), Selection::Village);
        let field = Field {
            centre: [10.0, 10.0],
            size: [40.0, 10.0],
            angle: std::f32::consts::FRAC_PI_2,
        };
        assert!(in_field(&field, [10.0, 28.0]));
        assert!(!in_field(&field, [28.0, 10.0]));
    }

    #[test]
    fn the_ground_under_a_ray_and_the_village_around_the_square() {
        let timeline = Timeline::of(kepler_sim::Sim::new(7));
        let (world, valley) = (timeline.world(), timeline.valley());
        let ray = Ray3d::new(
            Vec3::new(0.0, 500.0, 500.0),
            Dir3::new(Vec3::new(0.0, -1.0, -1.0)).expect("unit"),
        );
        let hit = ground_hit(valley, ray).expect("ground");
        assert!(in_village(world, valley, valley.square));
        assert!(Vec2::from(hit).distance(Vec2::from(valley.square)) < 100.0);
        assert!(!in_village(
            world,
            valley,
            [valley.square[0] + 5_000.0, valley.square[1]]
        ));
    }

    #[test]
    fn following_stops_when_the_player_looks_elsewhere() {
        let mut app = App::new();
        app.insert_resource(Selection::Person(PersonId(5)))
            .insert_resource(Rig::at(View::VILLAGE))
            .init_resource::<Following>()
            .add_systems(Update, follow);
        let figure = app
            .world_mut()
            .spawn((PersonMark(PersonId(5)), Transform::from_xyz(40.0, 2.0, 7.0)))
            .id();
        app.world_mut()
            .resource_mut::<Following>()
            .toggle(PersonId(5));
        app.update();
        assert_eq!(
            app.world().resource::<Rig>().goal.focus,
            Vec3::new(40.0, 0.0, 7.0)
        );
        app.world_mut()
            .entity_mut(figure)
            .insert(Transform::from_xyz(50.0, 2.0, 7.0));
        app.update();
        assert_eq!(app.world().resource::<Rig>().goal.focus.x, 50.0);
        app.world_mut().resource_mut::<Rig>().goal.focus.x = 300.0;
        app.update();
        assert_eq!(app.world().resource::<Following>().person, None);
        assert_eq!(app.world().resource::<Rig>().goal.focus.x, 300.0);
    }
}
