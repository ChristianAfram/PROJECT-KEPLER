//! Going along with somebody, and taking pictures.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use kepler_sim::PersonId;

use crate::bridge::{Phase, Timeline};
use crate::camera::Rig;
use crate::crowd::PersonMark;
use crate::keys::{Act, Acts};
use crate::moving::{Leave, forget};
use crate::notebook;
use crate::screen::{Bare, Screen};
use crate::ui::{Selection, date_text, label, panel, theme};

/// How near the camera comes to who it goes along with, metres.
const NEAR: f32 = 26.0;
/// How long a line stays up, seconds.
const TOLD_S: f64 = 4.0;
/// Frames for the panels to be gone before the picture is taken.
const CLEAR: u8 = 3;

/// Who the camera goes along with.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Companion {
    who: Option<PersonId>,
}

/// A line that fades by itself.
#[derive(Resource, Default)]
pub struct Told {
    words: String,
    until: f64,
}

impl Told {
    pub fn tell(&mut self, words: impl Into<String>, now: f64) {
        self.words = words.into();
        self.until = now + TOLD_S;
    }
}

#[derive(Component)]
struct ToldLine;

fn choose(
    acts: Acts,
    time: Res<Time<Real>>,
    timeline: Res<Timeline>,
    selection: Res<Selection>,
    mut companion: ResMut<Companion>,
    mut told: ResMut<Told>,
) {
    // Moving the camera oneself ends it.
    let steered = [
        Act::Forward,
        Act::Back,
        Act::Left,
        Act::Right,
        Act::Village,
        Act::Wide,
    ];
    if companion.who.is_some() && steered.iter().any(|act| acts.held(*act)) {
        companion.who = None;
    }
    if !acts.just(Act::Follow) {
        return;
    }
    let now = time.elapsed_secs_f64();
    companion.who = match (companion.who, *selection) {
        (None, Selection::Person(id)) => {
            let world = timeline.world();
            if world.residents.contains(&id) {
                let name = world.person(id).name();
                told.tell(format!("Going along with {name}"), now);
                Some(id)
            } else {
                told.tell("They do not live here", now);
                None
            }
        }
        (None, _) => {
            told.tell("Click a person first, then go along with them", now);
            None
        }
        (Some(_), _) => None,
    };
}

fn go_along(
    time: Res<Time<Real>>,
    timeline: Res<Timeline>,
    people: Query<(&PersonMark, &Transform)>,
    mut companion: ResMut<Companion>,
    mut told: ResMut<Told>,
    rig: Option<ResMut<Rig>>,
) {
    let (Some(who), Some(mut rig)) = (companion.who, rig) else {
        return;
    };
    let world = timeline.world();
    if !world.residents.contains(&who) {
        let name = world.person(who).name();
        told.tell(format!("{name} is no longer here"), time.elapsed_secs_f64());
        companion.who = None;
        return;
    }
    if let Some((_, place)) = people.iter().find(|(mark, _)| mark.0 == who) {
        rig.visit(place.translation.with_y(0.0), NEAR);
    }
}

/// A picture on its way.
#[derive(Default)]
struct Shutter {
    /// Frames still to wait, and whether the panels were hidden before.
    waiting: Option<(u8, bool)>,
}

fn take(
    mut commands: Commands,
    acts: Acts,
    screen: Option<Res<Screen>>,
    timeline: Res<Timeline>,
    mut bare: ResMut<Bare>,
    mut told: ResMut<Told>,
    mut shutter: Local<Shutter>,
) {
    let playing = screen.is_none_or(|s| *s == Screen::Playing);
    match shutter.waiting {
        None if playing && acts.just(Act::Picture) => {
            shutter.waiting = Some((CLEAR, bare.0));
            bare.0 = true;
            told.until = 0.0;
        }
        None => {}
        Some((0, was_bare)) => {
            shutter.waiting = None;
            let path = free_path(&timeline);
            let file = path.file_name().unwrap_or_default();
            let words = format!("Picture kept: pictures/{}", file.to_string_lossy());
            if let Err(why) = std::fs::create_dir_all(pictures()) {
                warn!("no picture was kept: {why}");
            } else {
                commands
                    .spawn(Screenshot::primary_window())
                    .observe(save_to_disk(path))
                    .observe(
                        move |_: On<ScreenshotCaptured>,
                              time: Res<Time<Real>>,
                              mut bare: ResMut<Bare>,
                              mut told: ResMut<Told>| {
                            bare.0 = was_bare;
                            told.tell(words.clone(), time.elapsed_secs_f64());
                        },
                    );
                return;
            }
            bare.0 = was_bare;
        }
        Some((frames, was_bare)) => shutter.waiting = Some((frames - 1, was_bare)),
    }
}

fn pictures() -> PathBuf {
    notebook::home().join("pictures")
}

/// Named after the land and the day, with a number if there is one already.
fn free_path(timeline: &Timeline) -> PathBuf {
    let day = date_text(timeline.world().tick).replace(',', "");
    let name = format!("{} {day}", timeline.shown()).replace(' ', "-");
    let mut paths = (1..).map(|n| pictures().join(format!("{name}-{n}.png")));
    paths
        .find(|path| !path.exists())
        .expect("numbers do not run out")
}

fn spawn_line(mut commands: Commands) {
    commands.spawn((
        ToldLine,
        Node {
            position_type: PositionType::Absolute,
            top: px(66),
            width: percent(100),
            justify_content: JustifyContent::Center,
            display: Display::None,
            ..default()
        },
        Pickable::IGNORE,
        children![(panel(), children![label("", theme::BODY, theme::INK)])],
    ));
}

fn show_line(
    time: Res<Time<Real>>,
    told: Res<Told>,
    line: Single<(Entity, &mut Node), With<ToldLine>>,
    children: Query<&Children>,
    mut texts: Query<&mut Text>,
) {
    let (entity, mut node) = line.into_inner();
    let up = time.elapsed_secs_f64() < told.until;
    let display = if up { Display::Flex } else { Display::None };
    if node.display != display {
        node.display = display;
    }
    if up && told.is_changed() {
        for child in children.iter_descendants(entity) {
            if let Ok(mut text) = texts.get_mut(child) {
                text.set_if_neq(Text(told.words.clone()));
            }
        }
    }
}

pub struct CompanionPlugin;

impl Plugin for CompanionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Companion>()
            .init_resource::<Told>()
            .init_resource::<Bare>()
            .add_systems(Leave, forget::<Companion>)
            .add_systems(Startup, spawn_line)
            .add_systems(
                Update,
                (
                    choose.in_set(Phase::Input),
                    // After the crowd has walked, before the camera is placed
                    // next frame: a frame behind is not seen.
                    go_along.after(Phase::Show),
                    take.after(Phase::Show),
                    show_line.after(Phase::Show),
                ),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::View;
    use kepler_sim::Sim;

    fn app() -> (App, PersonId) {
        let sim = Sim::new(4);
        let who = sim.world().residents[3];
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Selection>()
            .insert_resource(Rig::at(View::VALLEY))
            .insert_resource(Timeline::of(sim))
            .add_plugins(CompanionPlugin);
        app.world_mut()
            .spawn((PersonMark(who), Transform::from_xyz(50.0, 3.0, -20.0)));
        (app, who)
    }

    fn press(app: &mut App, key: KeyCode) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        keys.press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
    }

    #[test]
    fn the_camera_goes_along_until_one_steers_or_they_are_let_go() {
        let (mut app, who) = app();
        let along = |app: &App| app.world().resource::<Companion>().who;
        press(&mut app, KeyCode::KeyG);
        assert_eq!(along(&app), None, "nobody is selected");
        app.insert_resource(Selection::Person(who));
        press(&mut app, KeyCode::KeyG);
        assert_eq!(along(&app), Some(who));
        app.update();
        let goal = app.world().resource::<Rig>().goal;
        assert_eq!((goal.focus.x, goal.focus.z), (50.0, -20.0));
        assert!(goal.distance <= NEAR);
        press(&mut app, KeyCode::KeyW);
        assert_eq!(along(&app), None);
        press(&mut app, KeyCode::KeyG);
        press(&mut app, KeyCode::KeyG);
        assert_eq!(along(&app), None);
    }
}
