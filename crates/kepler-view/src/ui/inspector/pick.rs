//! Choosing things in the world, and showing what is chosen there: clicks,
//! Escape, the ring on the ground and the camera that follows a person.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use kepler_sim::valley::Valley;
use kepler_sim::{HouseholdId, PersonId, World};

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
/// The ring grows beyond this camera distance, so that it stays in sight.
const RING_TRUE_TO: f32 = 220.0;
const RING_LIFT: f32 = 0.4;
/// Camera distance when starting to follow somebody, metres.
const FOLLOW_M: f32 = 110.0;

/// What a click means: a person near the pointer comes before a home, a home
/// before the village.
pub fn choose(
    pointer: Vec2,
    people: impl Iterator<Item = (PersonId, Vec2)>,
    homes: impl Iterator<Item = (HouseholdId, Vec2)>,
    in_village: bool,
) -> Selection {
    fn nearest<T>(pointer: Vec2, within: f32, all: impl Iterator<Item = (T, Vec2)>) -> Option<T> {
        all.map(|(id, at)| (id, at.distance(pointer)))
            .filter(|(_, d)| *d <= within)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }
    if let Some(id) = nearest(pointer, PERSON_PX, people) {
        return Selection::Person(id);
    }
    if let Some(id) = nearest(pointer, HOME_PX, homes) {
        return Selection::Household(id);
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

pub fn escape(keys: Res<ButtonInput<KeyCode>>, mut selection: ResMut<Selection>) {
    if keys.just_pressed(KeyCode::Escape) {
        selection.set_if_neq(Selection::None);
    }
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
        ground.is_some_and(|at| in_village(timeline.world(), valley, at)),
    );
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
        _ => None,
    }
}

#[derive(Component)]
pub struct Ring;

pub fn spawn_ring(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Ring,
        Mesh3d(meshes.add(Torus {
            minor_radius: 0.09,
            major_radius: 1.0,
        })),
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
    mut ring: Single<(&mut Transform, &mut Visibility), With<Ring>>,
) {
    let (transform, visibility) = &mut *ring;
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
            choose(pointer, p.iter().copied(), h.iter().copied(), village)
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
