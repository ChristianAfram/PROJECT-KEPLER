//! Living as one villager.
//!
//! While [`kepler_sim::life::standing`] says that a life is lived, the god's
//! interface is gone: the panels are hidden, nothing is selected, and only the
//! keys of [`KEPT`] and of this module do anything. What stands on screen is
//! built from [`page::Page`], which is made of nothing but what the person knows.
//! The event log holds what only a god may see, so nothing here reads it but for
//! the events of the player's own command and of their own death.
//!
//! Time stands still but for what the player lets pass: from evening to evening,
//! and over the years until an heir is grown. The viewer never changes the world
//! except by the commands `Live`, `Choose` and `LeaveLife`.

use bevy::input::InputSystems;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use kepler_sim::clock::{DAY, HOUR, Tick};
use kepler_sim::life::{self, Choice, Standing};
use kepler_sim::people::Status;
use kepler_sim::realm::Found;
use kepler_sim::{Command, PersonId, World};

use self::words::{Group, Names};
use super::{PointerOnUi, Selection};
use crate::bridge::{Phase, Timeline};
use crate::camera::{MainCamera, Rig, View};
use crate::companion::Companion;
use crate::crowd::{Circle, Gathering, PersonMark};
use crate::figures::Clip;
use crate::keys::{Act, Acts};
use crate::moving::{Moving, Travel};
use crate::screen::{Screen, playing};
use crate::space;

mod lantern;
mod page;
pub mod pose;
mod stage;
mod view;
pub mod words;

#[cfg(test)]
mod tests;

/// Sentences shown at once.
pub const AT_ONCE: usize = 5;
/// Sim time that passes in a second of watching, and the least and most of it in
/// one frame.
const SEASON_PACE: f32 = 30.0 * DAY as f32;
const YEARS_PACE: f32 = 360.0 * DAY as f32;
const LEAST_STEP: Tick = DAY;
const MOST_STEP: Tick = 40 * DAY;
/// The shortest the picture stays covered while time passes, seconds.
const VEIL_S: f32 = 0.9;
/// The eye in a life: how far from whom it looks at, and how high it looks down.
const EYE_M: (f32, f32) = (5.0, 14.0);
const EYE_PITCH: (f32, f32) = (0.04, 0.30);
const EYE_STARTS: (f32, f32) = (9.0, 0.12);
/// A click this near somebody, from their feet to their head, is on them, logical
/// pixels.
const CLICK_PX: f32 = 45.0;
const DRAG_PX: f32 = 5.0;

/// Keys that do in a life what they do outside one. No other key of the world
/// reaches anything.
const KEPT: [Act; 8] = [
    Act::TurnLeft,
    Act::TurnRight,
    Act::Closer,
    Act::Away,
    Act::Picture,
    Act::Save,
    Act::Quality,
    Act::Help,
];

/// What is on while a life is lived.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    /// At the end of an evening's wait: whoever is there stands about.
    #[default]
    Evening,
    /// Time passes up to then.
    Passing(Tick),
    /// The years pass until the heir is grown.
    Years,
    /// The one who was lived in has died.
    Over,
}

/// What a click or a key asks for.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    /// Open what is open with somebody, or with oneself.
    Person(PersonId),
    Choose(Choice, Option<PersonId>),
    /// Open the short list of one group, or leave it.
    Group(Group),
    Back,
    More,
    Close,
    Pass,
    AskLeave,
    Stay,
    Leave,
    GoOn,
    WaitYears,
    Menu,
}

#[derive(Resource, Default)]
pub struct Life {
    /// Who is lived in, or was until they died. `None` while the player is a god.
    who: Option<PersonId>,
    stage: Stage,
    /// The world it was in, to notice that another was opened.
    seed: u64,
    tick: Tick,
    /// Whom the keys are on, and whose sentences are open.
    cursor: usize,
    open: Option<PersonId>,
    page: usize,
    row: usize,
    group: Option<Group>,
    /// The keys have moved the mark among the sentences.
    keyed: bool,
    /// The story that was just told.
    recall: Option<String>,
    /// What came of the last thing chosen.
    said: Option<String>,
    leaving: bool,
    /// Seconds the picture has been covered.
    veiled: f32,
    /// The speed to give back.
    speed: u32,
    /// The camera has to be put where the evening is.
    arrive: bool,
    pub(crate) wanted: Vec<Do>,
}

impl Life {
    /// Whether the player lives a life or has just seen one end.
    pub fn on(&self) -> bool {
        self.who.is_some()
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    fn close(&mut self) {
        (self.open, self.said, self.leaving) = (None, None, false);
        (self.page, self.row) = (0, 0);
        (self.group, self.recall, self.keyed) = (None, None, false);
    }
}

/// Run condition: the god's interface is there.
pub fn as_god(life: Option<Res<Life>>) -> bool {
    !life.is_some_and(|l| l.on())
}

/// The next evening that has not begun yet.
fn coming(now: Tick) -> Tick {
    let next = life::next_evening(now);
    if next > now {
        next
    } else {
        life::next_evening(now + 3 * HOUR)
    }
}

/// Where this world has a life going, in whichever land.
fn elsewhere(timeline: &Timeline) -> Option<(kepler_sim::Homeland, PersonId)> {
    timeline.lands().find_map(|land| {
        let world = timeline.world_of(land)?;
        match life::standing(world) {
            Standing::Lives(p) | Standing::Away(p) => Some((land, p)),
            Standing::Waits { heir, .. } => Some((land, heir)),
            Standing::God => None,
        }
    })
}

fn on_the_road(timeline: &Timeline, who: PersonId) -> bool {
    timeline.realm().is_some_and(|realm| {
        let identity = realm.identity(timeline.shown(), who);
        matches!(realm.find(identity), Some(Found::OnRoad(..)))
    })
}

/// Take up what the simulation says about the life, whoever changed it.
fn follow_life(
    mut life: ResMut<Life>,
    mut timeline: ResMut<Timeline>,
    travel: Option<ResMut<Travel>>,
) {
    let (seed, tick) = (timeline.world().seed, timeline.world().tick);
    if life.on() && (life.seed != seed || tick < life.tick) {
        // Another world, or this one from an earlier save.
        *life = Life::default();
    }
    (life.seed, life.tick) = (seed, tick);
    let standing = life::standing(timeline.world());
    let Some(who) = life.who else {
        let (who, stage) = match standing {
            Standing::Lives(p) | Standing::Away(p) => {
                let stage = if life::evening(timeline.world()).is_some() {
                    Stage::Evening
                } else {
                    Stage::Passing(coming(tick))
                };
                (p, stage)
            }
            Standing::Waits { dead, .. } => (dead, Stage::Over),
            Standing::God => return,
        };
        life.close();
        (life.who, life.stage) = (Some(who), stage);
        (life.arrive, life.cursor, life.veiled) = (true, 0, 0.0);
        life.speed = timeline.speed();
        timeline.set_speed(0);
        return;
    };
    if timeline.speed() != 0 {
        timeline.set_speed(0);
    }
    let dead = timeline.world().person(who).is_dead();
    if dead {
        if !matches!(life.stage, Stage::Over | Stage::Years) {
            life.close();
            (life.stage, life.cursor) = (Stage::Over, 0);
        }
        // Grown, or nobody left: the page says which.
        if life.stage == Stage::Years && !matches!(standing, Standing::Waits { .. }) {
            life.stage = Stage::Over;
        }
        return;
    }
    match standing {
        // Loaded at another point of the same world.
        Standing::Lives(p) if p != who => {
            life.close();
            life.who = Some(p);
        }
        Standing::God => {
            if let Some((land, p)) = elsewhere(&timeline) {
                // They have settled in another land, and the life with them.
                life.who = Some(p);
                life.arrive = true;
                if let Some(mut travel) = travel {
                    travel.to(land);
                }
            } else if !on_the_road(&timeline, who)
                && !matches!(timeline.world().person(who).status, Status::Away { .. })
            {
                end(&mut life, &mut timeline);
            }
        }
        _ => {}
    }
}

/// Be a god again.
fn end(life: &mut Life, timeline: &mut Timeline) {
    timeline.set_speed(life.speed.max(1));
    *life = Life {
        seed: life.seed,
        tick: life.tick,
        ..Life::default()
    };
}

/// Let time go by while the picture is covered.
fn pass(
    time: Res<Time<Real>>,
    screen: Option<Res<Screen>>,
    moving: Option<Res<Moving>>,
    mut life: ResMut<Life>,
    mut timeline: ResMut<Timeline>,
) {
    let watched = screen.is_none_or(|s| *s == Screen::Playing);
    if !life.on() || !watched || moving.is_some_and(|m| m.covered()) {
        return;
    }
    let dt = time.delta_secs().min(0.1);
    let step = |pace: f32| ((pace * dt) as Tick).clamp(LEAST_STEP, MOST_STEP);
    match life.stage {
        Stage::Passing(until) => {
            life.veiled += dt;
            let left = until - timeline.world().tick;
            if left > 0 {
                timeline.skip(step(SEASON_PACE).min(left));
            } else if life.veiled >= VEIL_S {
                life.stage = Stage::Evening;
                life.arrive = true;
            }
        }
        Stage::Years => {
            if matches!(life::standing(timeline.world()), Standing::Waits { .. }) {
                timeline.skip(step(YEARS_PACE));
            }
        }
        Stage::Evening | Stage::Over => {}
    }
}

/// Those of this evening, with where they stand: `None` outside one.
fn circle_of(timeline: &Timeline, who: PersonId) -> Option<Circle> {
    let world = timeline.world();
    let evening = life::evening(world)?;
    let valley = timeline.valley();
    let person = world.person(who);
    let home = world.household(person.household).plot;
    let home = home.and_then(|p| valley.homes.get(p as usize));
    let middle = stage::open_ground(valley, home.copied().unwrap_or(valley.square));
    let others: Vec<PersonId> = words::those_shown(&evening).iter().map(|m| m.id).collect();
    let ahead = ahead(world, valley.square, middle);
    // The eldest of them has the stool.
    let age = |p: &PersonId| world.person(*p).age(world.tick);
    let eldest = others.iter().copied().max_by_key(|p| (age(p), *p));
    let seated = eldest.filter(|_| others.len() > 2);
    let (stands, poses) = stage::arrange(middle, ahead, who, &others, seated);
    Some(Circle {
        middle,
        ahead,
        stands,
        poses,
    })
}

/// The way the eye looks: with the sun behind it while there is one, else
/// towards the square.
fn ahead(world: &World, square: [f32; 2], from: [f32; 2]) -> [f32; 2] {
    let sun = crate::sky::sun_direction(world.tick as f64);
    let along = if sun.y > 0.02 {
        Vec2::new(-sun.x, sun.z)
    } else {
        Vec2::from(square) - Vec2::from(from)
    };
    along.normalize_or(Vec2::X).to_array()
}

fn gather(
    life: Res<Life>,
    timeline: Res<Timeline>,
    gathering: Option<ResMut<Gathering>>,
    mut made: Local<Option<(u32, Tick, PersonId)>>,
) {
    let Some(mut gathering) = gathering else {
        return;
    };
    let world = timeline.world();
    let now = life
        .who
        .filter(|_| life.stage == Stage::Evening)
        .filter(|p| life::standing(world) == Standing::Lives(*p))
        .map(|p| {
            let evening = life::next_evening(world.tick);
            (timeline.visit(), evening, p)
        });
    // Who stands beside is settled for the evening.
    if *made == now && gathering.0.is_some() == now.is_some() {
        return;
    }
    *made = now;
    let circle = now.and_then(|(_, _, who)| circle_of(&timeline, who));
    if gathering.0 != circle {
        gathering.0 = circle;
    }
}

/// Keep the eye with the person: at the evening, among those beside them.
fn watch(
    mut life: ResMut<Life>,
    timeline: Res<Timeline>,
    gathering: Option<Res<Gathering>>,
    rig: Option<ResMut<Rig>>,
) {
    let Some(mut rig) = rig else { return };
    if !life.on() {
        return;
    }
    let Some(circle) = gathering.as_ref().and_then(|g| g.0.as_ref()) else {
        return;
    };
    let valley = timeline.valley();
    let focus = space::ground(valley, circle.middle).with_y(0.0);
    if life.arrive {
        life.arrive = false;
        let ahead = circle.ahead;
        let view = View {
            focus,
            distance: EYE_STARTS.0,
            yaw: (-ahead[0]).atan2(ahead[1]),
            pitch: EYE_STARTS.1,
        };
        rig.show(view, 1.0);
    }
    rig.hold(focus, EYE_M, EYE_PITCH);
}

/// Nothing of the god's stays chosen, followed or in focus.
fn quiet(
    life: Res<Life>,
    mut selection: ResMut<Selection>,
    companion: Option<ResMut<Companion>>,
    focus: Option<ResMut<InputFocus>>,
    screen: Option<Res<Screen>>,
) {
    if !life.on() {
        return;
    }
    selection.set_if_neq(Selection::None);
    if let Some(mut companion) = companion {
        companion.set_if_neq(Companion::default());
    }
    // A button that had the focus would answer Enter and Space from behind.
    let paused = screen.is_some_and(|s| *s != Screen::Playing);
    if let Some(mut focus) = focus
        && !paused
        && focus.get().is_some()
    {
        focus.clear();
    }
}

fn act(mut life: ResMut<Life>, mut timeline: ResMut<Timeline>, screen: Option<ResMut<Screen>>) {
    let mut screen = screen;
    for wanted in std::mem::take(&mut life.wanted) {
        let Some(who) = life.who else { break };
        match wanted {
            Do::Person(person) => {
                let again = life.open == Some(person) && life.said.is_none();
                life.close();
                life.open = (!again).then_some(person);
                if let Some(at) = page::roster(timeline.world(), who)
                    .iter()
                    .position(|p| *p == person)
                {
                    life.cursor = at;
                }
            }
            Do::Choose(choice, to) => {
                // A story is said in the words it has now.
                let told = matches!(choice, Choice::Tell { .. }).then(|| {
                    let names = Names {
                        world: timeline.world(),
                    };
                    names.choice(choice, to)
                });
                life.recall = told;
                let before = timeline.world().events.len();
                timeline.command(Command::Choose { choice });
                let world = timeline.world();
                let names = Names { world };
                let since = (before..world.events.len())
                    .filter_map(|n| world.events.get(kepler_sim::EventId(n as u32)));
                life.said = names.answer(choice, to, since);
                (life.page, life.row) = (0, 0);
            }
            Do::More => (life.page, life.row) = (life.page + 1, 0),
            Do::Group(group) => {
                life.group = Some(group);
                (life.page, life.row) = (0, 0);
            }
            Do::Back => {
                life.group = None;
                (life.page, life.row) = (0, 0);
            }
            Do::Close => life.close(),
            Do::Pass => {
                let may = matches!(life.stage, Stage::Evening);
                if may {
                    life.close();
                    life.stage = Stage::Passing(coming(timeline.world().tick));
                    life.veiled = 0.0;
                }
            }
            Do::AskLeave => {
                life.close();
                life.leaving = true;
            }
            Do::Stay => life.leaving = false,
            Do::Leave => {
                if life::standing(timeline.world()) != Standing::God {
                    timeline.command(Command::LeaveLife);
                }
                end(&mut life, &mut timeline);
            }
            Do::GoOn => {
                if let Standing::Lives(heir) = life::standing(timeline.world()) {
                    life.close();
                    life.who = Some(heir);
                    life.stage = Stage::Passing(coming(timeline.world().tick));
                    (life.cursor, life.veiled) = (0, 0.0);
                }
            }
            Do::WaitYears => life.stage = Stage::Years,
            Do::Menu => {
                if let Some(screen) = &mut screen {
                    **screen = Screen::Paused;
                }
            }
        }
    }
}

/// The keys of a life. Every other key is taken before anything can answer it.
fn keys(
    mut heard: ParamSet<(Acts, ResMut<ButtonInput<KeyCode>>)>,
    mut life: ResMut<Life>,
    timeline: Res<Timeline>,
    screen: Option<Res<Screen>>,
) {
    if !life.on() || screen.is_some_and(|s| *s != Screen::Playing) {
        return;
    }
    let acts = heard.p0();
    let pass = acts.just(Act::Pause);
    let leave = acts.just(Act::LeaveLife);
    let kept: Vec<KeyCode> = KEPT.iter().map(|act| acts.key(*act)).collect();
    let mut input = heard.p1();
    let pressed: Vec<KeyCode> = input.get_just_pressed().copied().collect();
    let buttons = page::buttons(&life, timeline.world());
    let wanted = key(&mut life, &buttons, &timeline, &pressed, pass, leave);
    // Escape leads out of what is open, and only then to the menu.
    let escape = wanted.is_none() && pressed.contains(&KeyCode::Escape);
    let others: Vec<KeyCode> = input
        .get_pressed()
        .chain(input.get_just_pressed())
        .copied()
        .filter(|key| !kept.contains(key) && !(escape && *key == KeyCode::Escape))
        .collect();
    for key in others {
        input.reset(key);
    }
    life.wanted.extend(wanted.flatten());
}

/// What a press means: `None` if it is not for this page, `Some(None)` if the
/// page only moved its mark.
fn key(
    life: &mut Life,
    buttons: &page::Buttons,
    timeline: &Timeline,
    pressed: &[KeyCode],
    pass: bool,
    leave: bool,
) -> Option<Option<Do>> {
    use KeyCode::*;
    let has = |keys: &[KeyCode]| keys.iter().any(|k| pressed.contains(k));
    let back = has(&[ArrowUp, ArrowLeft]) || (has(&[Tab]) && has(&[ShiftLeft, ShiftRight]));
    let on = has(&[ArrowDown, ArrowRight, Tab]) && !back;
    let step = i32::from(on) - i32::from(back);
    let enter = has(&[Enter, NumpadEnter]);
    let turn = |at: usize, of: usize| (at as i32 + step).rem_euclid(of.max(1) as i32) as usize;
    if life.leaving {
        return match () {
            () if has(&[Escape]) => Some(Some(Do::Stay)),
            () if enter || leave => Some(Some(Do::Leave)),
            () => None,
        };
    }
    if leave {
        return Some(Some(Do::AskLeave));
    }
    if life.stage == Stage::Over {
        if step != 0 {
            life.row = turn(life.row, buttons.rows.len());
            return Some(None);
        }
        return enter.then(|| buttons.rows.get(life.row).copied());
    }
    if pass {
        return Some(Some(Do::Pass));
    }
    let digits = [
        [Digit1, Numpad1],
        [Digit2, Numpad2],
        [Digit3, Numpad3],
        [Digit4, Numpad4],
        [Digit5, Numpad5],
        [Digit6, Numpad6],
    ];
    if life.open.is_some() {
        if has(&[Escape, Backspace]) {
            let within = life.group.is_some() && life.said.is_none();
            return Some(Some(if within { Do::Back } else { Do::Close }));
        }
        if let Some(n) = digits.iter().position(|d| has(d)) {
            return Some(buttons.rows.get(n).copied());
        }
        if has(&[ArrowUp, ArrowDown, Tab]) {
            life.row = turn(life.row, buttons.rows.len());
            life.keyed = true;
            return Some(None);
        }
        if has(&[ArrowLeft, ArrowRight]) {
            let world = timeline.world();
            let all = life.who.map_or_else(Vec::new, |w| page::roster(world, w));
            life.cursor = turn(life.cursor, all.len());
            return Some(all.get(life.cursor).map(|p| Do::Person(*p)));
        }
        return enter.then(|| buttons.rows.get(life.row).copied());
    }
    if step != 0 {
        life.cursor = turn(life.cursor, buttons.people.len());
        return Some(None);
    }
    enter.then(|| buttons.people.get(life.cursor).map(|p| Do::Person(*p)))
}

/// How far a point of the screen is from somebody who is seen from `feet` to `head`.
fn from_body(pointer: Vec2, feet: Vec2, head: Vec2) -> f32 {
    let up = head - feet;
    let along = ((pointer - feet).dot(up) / up.length_squared().max(1e-3)).clamp(0.0, 1.0);
    pointer.distance(feet + up * along)
}

/// A click on somebody who stands or sits there.
fn click(
    buttons: Option<Res<ButtonInput<MouseButton>>>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    camera: Option<Single<(&Camera, &GlobalTransform), With<MainCamera>>>,
    on_ui: Option<Res<PointerOnUi>>,
    gathering: Option<Res<Gathering>>,
    people: Query<(&PersonMark, &Transform)>,
    mut life: ResMut<Life>,
    mut pressed: Local<Option<Vec2>>,
) {
    let (Some(buttons), Some(window), Some(camera)) = (buttons, window, camera) else {
        return;
    };
    let Some(circle) = gathering.as_ref().and_then(|g| g.0.as_ref()) else {
        return;
    };
    let cursor = window.cursor_position();
    let on_ui = on_ui.is_some_and(|p| p.0);
    if buttons.just_pressed(MouseButton::Left) {
        *pressed = cursor.filter(|_| !on_ui);
    }
    if !buttons.just_released(MouseButton::Left) {
        return;
    }
    let (Some(start), Some(pointer), false) = (pressed.take(), cursor, on_ui) else {
        return;
    };
    if !life.on() || life.leaving || start.distance(pointer) > DRAG_PX {
        return;
    }
    let (camera, eye) = *camera;
    let nearest = people
        .iter()
        .filter(|(mark, _)| circle.stands.contains_key(&mark.0))
        .filter_map(|(mark, at)| {
            let sits = circle.poses.get(&mark.0) == Some(&Clip::Sit);
            let height = if sits { view::SEATED_M } else { view::HEAD_M };
            let top = at.translation + Vec3::Y * height * at.scale.y;
            let feet = camera.world_to_viewport(eye, at.translation).ok()?;
            let head = camera.world_to_viewport(eye, top).ok()?;
            Some((from_body(pointer, feet, head), mark.0))
        })
        .filter(|(away, _)| *away <= CLICK_PX)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, who)) = nearest {
        life.wanted.push(Do::Person(who));
    }
}

pub(super) struct LifePlugin;

impl Plugin for LifePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Life>()
            .init_resource::<Selection>()
            .init_resource::<PointerOnUi>()
            .add_systems(
                PreUpdate,
                keys.run_if(resource_exists::<Timeline>).after(InputSystems),
            )
            .add_systems(
                Update,
                (click.after(super::watch_pointer), act)
                    .chain()
                    .in_set(Phase::Input)
                    .run_if(resource_exists::<Timeline>)
                    .run_if(playing),
            )
            .add_systems(
                Update,
                (pass, follow_life, quiet, gather)
                    .chain()
                    .in_set(Phase::Time)
                    .run_if(resource_exists::<Timeline>),
            )
            .add_systems(
                Update,
                (watch, lantern::light, view::build, view::unfold, view::tag)
                    .chain()
                    .in_set(Phase::Show)
                    .run_if(resource_exists::<Timeline>),
            );
    }
}
