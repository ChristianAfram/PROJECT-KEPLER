//! What lies over the picture of the planet: the loading panel, the names of
//! places, what is said of the chosen one, and the player's hand.

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::math::DVec3;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, observe};
use bevy::window::PrimaryWindow;
use kepler_sim::planet::RADIUS_KM;

use super::camera::{FARTHEST_KM, GlobeView, NEAREST_KM, Orbit, lens};
use super::many::{Many, Watched, draw, inside_panels};
use super::places::{self, MOST_DOTS};
use super::{Atlas, Chosen, GlobeCamera, up};
use crate::bridge::Phase;
use crate::keys::{Act, Acts};
use crate::screen::{Bare, Screen};
use crate::ui::look::{capitals, on_picture, thread};
use crate::ui::{button, label, panel, theme};

/// Pixels within which a click takes a place.
const PICK_PX: f32 = 16.0;
/// Pixels the pointer may stray and still have clicked.
const CLICK_PX: f32 = 4.0;

/// Everything of the planet's interface.
#[derive(Component)]
struct OfHud;

#[derive(Component)]
struct Loading;

/// What the loading panel is waiting for, in words.
#[derive(Component)]
struct Waited;

#[derive(Component)]
struct Overlay;

/// A panel or button that takes the pointer for itself.
#[derive(Component)]
pub(super) struct Solid;

#[derive(Component)]
struct Account(usize);

/// The dot and name of one place on screen; there is a pool of them.
#[derive(Component)]
struct Marker(usize);

#[derive(Component)]
struct MarkerName;

#[derive(Component)]
struct MarkerDot;

/// Where the places are on screen, for the pointer.
#[derive(Resource, Default)]
struct OnScreen(Vec<places::Shown>);

/// The hand on the planet since the button went down, pixels.
#[derive(Resource, Default)]
struct Held(f32);

fn clear(mut commands: Commands, screen: Option<Res<Screen>>, hud: Query<Entity, With<OfHud>>) {
    if !up(screen) {
        for entity in &hud {
            commands.entity(entity).despawn();
        }
    }
}

/// The dark panel while the planet is being made.
fn loading(
    mut commands: Commands,
    world: Option<Res<Atlas>>,
    settled: Res<super::Settled>,
    many: Option<Res<Many>>,
    shown: Query<Entity, With<Loading>>,
    overlay: Query<(), With<Overlay>>,
    mut waited: Query<&mut Text, With<Waited>>,
) {
    // The first squares are wanted too; later ones arrive unnoticed.
    // The planet of a world on disk is shown before its villages are read.
    let read = many.as_ref().is_some_and(|m| m.is_being_read());
    let done = world.is_some() && (settled.0 || read || !overlay.is_empty());
    if done {
        for entity in &shown {
            commands.entity(entity).despawn();
        }
        if overlay.is_empty() {
            overlay_on(&mut commands, many.is_some());
        }
        return;
    }
    if let Some(many) = &many {
        let year = kepler_sim::clock::Date::at(many.snapshot.tick).year;
        let words = if many.snapshot.tick > 0 {
            format!("The villages have reached year {year}")
        } else if read {
            "Bringing back the land and its villages".to_string()
        } else {
            "Making a new land and its first four villages".to_string()
        };
        for mut text in &mut waited {
            if text.0 != words {
                text.0 = words.clone();
            }
        }
    }
    if shown.is_empty() && overlay.is_empty() {
        commands.spawn((
            OfHud,
            Loading,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                row_gap: px(14),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgb(0.022, 0.025, 0.030)),
            GlobalZIndex(90),
            children![
                capitals(
                    if many.is_some() {
                        "A world of many"
                    } else {
                        "The planet"
                    },
                    40.0,
                    theme::INK
                ),
                thread(260.0, true),
                (
                    Waited,
                    label(
                        "Making the land, the sea and the sky",
                        theme::BODY,
                        theme::QUIET
                    ),
                ),
            ],
        ));
    }
}

fn overlay_on(commands: &mut Commands, many: bool) {
    let mut overlay = commands.spawn((
        OfHud,
        Overlay,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        GlobalZIndex(20),
        Pickable::IGNORE,
        children![(
            Node {
                position_type: PositionType::Absolute,
                right: px(16),
                top: px(14),
                column_gap: px(8),
                padding: UiRect::all(px(5)),
                border_radius: BorderRadius::all(px(10)),
                ..default()
            },
            BackgroundColor(theme::PANEL),
            Solid,
            Hovered::default(),
            children![
                (
                    button("The whole planet"),
                    observe(|_: On<Activate>, mut orbit: ResMut<Orbit>| {
                        whole(&mut orbit);
                    }),
                ),
                (
                    button(if many {
                        "Leave this world"
                    } else {
                        "Back to the title"
                    }),
                    observe(|_: On<Activate>, mut screen: ResMut<Screen>| {
                        *screen = Screen::Title;
                    }),
                ),
            ],
        ),],
    ));
    // A world of many has its own head and controls, see `many::panels`.
    if many {
        return;
    }
    overlay.with_children(|overlay| {
        overlay.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(24),
                top: px(18),
                ..default()
            },
            Pickable::IGNORE,
            children![(capitals("The planet", 26.0, theme::INK), on_picture())],
        ));
        overlay.spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: px(12),
                width: percent(100),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
            children![(
                Node {
                    padding: UiRect::axes(px(12), px(4)),
                    border_radius: BorderRadius::all(px(9)),
                    ..default()
                },
                BackgroundColor(theme::PANEL.with_alpha(0.55)),
                children![label(
                    "Drag to turn the planet, right drag to tilt, wheel to come closer. \
                         Click a place.",
                    theme::SMALL,
                    theme::INK,
                )],
            )],
        ));
    });
}

fn whole(orbit: &mut Orbit) {
    orbit.goal = GlobeView::over(orbit.shown.target, FARTHEST_KM);
    orbit.soft = true;
}

/// Say what there is to say of the chosen place.
fn account(
    mut commands: Commands,
    world: Option<Res<Atlas>>,
    chosen: Res<Chosen>,
    open: Query<(Entity, &Account)>,
    overlay: Query<(), With<Overlay>>,
) {
    let Some(world) = world else { return };
    // The panel comes with the rest of the interface.
    let wanted = chosen.0.filter(|_| !overlay.is_empty());
    let mut there = false;
    for (entity, account) in &open {
        if Some(account.0) == wanted {
            there = true;
        } else {
            commands.entity(entity).despawn();
        }
    }
    let Some(k) = wanted.filter(|_| !there) else {
        return;
    };
    let Some(place) = world.places.get(k) else {
        return;
    };
    let site = place.site.and_then(|id| world.terrain.planet.site(id));
    let card = commands
        .spawn((
            OfHud,
            Account(k),
            Solid,
            Hovered::default(),
            panel(),
            GlobalZIndex(30),
        ))
        .insert(Node {
            position_type: PositionType::Absolute,
            left: px(16),
            top: px(68),
            width: px(330),
            flex_direction: FlexDirection::Column,
            row_gap: px(5),
            padding: UiRect::all(px(16)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(12)),
            ..default()
        })
        .id();
    commands.spawn((label(place.name.clone(), 22.0, theme::INK), ChildOf(card)));
    if let Some(site) = site {
        let lands = format!(
            "A good place for people of {}",
            site.homeland.profile().place
        );
        commands.spawn((label(lands, theme::SMALL, theme::QUIET), ChildOf(card)));
        for (heading, lines) in places::account(&world.terrain, site) {
            commands.spawn((
                label(heading, theme::BODY, theme::ACTIVE),
                Node {
                    margin: UiRect::top(px(8)),
                    ..default()
                },
                ChildOf(card),
            ));
            for (name, value) in lines {
                commands.spawn((
                    Node {
                        justify_content: JustifyContent::SpaceBetween,
                        column_gap: px(12),
                        ..default()
                    },
                    children![
                        label(name, theme::BODY, theme::SOFT),
                        label(value, theme::BODY, theme::INK),
                    ],
                    ChildOf(card),
                ));
            }
        }
    }
    commands.spawn((
        Node {
            column_gap: px(8),
            margin: UiRect::top(px(12)),
            ..default()
        },
        ChildOf(card),
        children![
            (
                button("Go there"),
                observe(
                    move |_: On<Activate>, world: Res<Atlas>, mut orbit: ResMut<Orbit>| {
                        if let Some(place) = world.places.get(k) {
                            orbit.goal = GlobeView::over(place.at, super::ARRIVAL_KM);
                            orbit.soft = true;
                        }
                    }
                ),
            ),
            (
                button("Close"),
                observe(|_: On<Activate>, mut chosen: ResMut<Chosen>| chosen.0 = None),
            ),
        ],
    ));
}

fn marker(k: usize) -> impl Bundle {
    (
        OfHud,
        Marker(k),
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        GlobalZIndex(10),
        Pickable::IGNORE,
        children![
            (
                MarkerDot,
                Node {
                    position_type: PositionType::Absolute,
                    border: UiRect::all(px(2)),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BorderColor::all(theme::INK),
                BackgroundColor(Color::srgba(0.05, 0.05, 0.06, 0.6)),
                BoxShadow::new(Color::BLACK.with_alpha(0.6), px(0), px(1), px(1), px(4)),
                Pickable::IGNORE,
            ),
            (
                MarkerName,
                label("", theme::BODY, theme::INK),
                TextLayout::no_wrap(),
                TextShadow {
                    offset: Vec2::new(1.0, 1.0),
                    color: Color::BLACK.with_alpha(0.85),
                },
                Node {
                    position_type: PositionType::Absolute,
                    left: px(10),
                    top: px(-10),
                    padding: UiRect::horizontal(px(4)),
                    border_radius: BorderRadius::all(px(5)),
                    ..default()
                },
                BackgroundColor(Color::NONE),
                Pickable::IGNORE,
            ),
        ],
    )
}

/// The places that have room, thinned anew for the eye each frame.
fn mark(
    mut commands: Commands,
    world: Option<Res<Atlas>>,
    orbit: Option<Res<Orbit>>,
    chosen: Res<Chosen>,
    (many, watched): (Option<Res<Many>>, Res<Watched>),
    panels: Query<(&ComputedNode, &UiGlobalTransform), With<Solid>>,
    bare: Option<Res<Bare>>,
    scale: Option<Res<UiScale>>,
    overlay: Query<(), With<Overlay>>,
    camera: Query<(&Camera, &Projection), With<GlobeCamera>>,
    mut on_screen: ResMut<OnScreen>,
    mut markers: Query<
        (Entity, &Marker, &mut Node, &mut Visibility),
        (Without<MarkerDot>, Without<MarkerName>),
    >,
    mut dots: Query<
        (&ChildOf, &mut Node, &mut BorderColor, &mut Visibility),
        (With<MarkerDot>, Without<Marker>, Without<MarkerName>),
    >,
    mut names: Query<
        (
            &ChildOf,
            &mut Text,
            &mut TextColor,
            &mut Visibility,
            &mut Node,
            &mut BackgroundColor,
        ),
        (With<MarkerName>, Without<Marker>, Without<MarkerDot>),
    >,
) {
    on_screen.0.clear();
    let (Some(world), Some(orbit), Ok((camera, _))) = (world, orbit, camera.single()) else {
        return;
    };
    let Some(size) = camera.logical_viewport_size() else {
        return;
    };
    let pose = super::pose_of(&world, &orbit);
    let near = many.is_some() && orbit.shown.height_km < 2.0;
    let bare = near || bare.is_some_and(|b| b.0) || overlay.is_empty();
    // A world of many brings its places with each snapshot, and the one
    // watched is the chosen one.
    let places = many.as_ref().map_or(&world.places, |m| &m.snapshot.places);
    let chosen = match &many {
        Some(_) => watched.0.and_then(|n| {
            (0..places.len()).find(|k| places.get(*k).and_then(|p| p.village) == Some(n))
        }),
        None => chosen.0,
    };
    let height = pose.eye.length() - RADIUS_KM;
    if !bare {
        // The camera's transform of this frame, not yet spread to the others.
        let right = pose.forward.cross(pose.up);
        let half = (pose.lens / 2.0).tan();
        let project = |p: DVec3| {
            let to = p - pose.eye;
            let ahead = to.dot(pose.forward);
            (ahead > 0.0).then(|| {
                let y = to.dot(pose.up) / (ahead * half);
                let x = to.dot(right) / (ahead * half * f64::from(size.x / size.y));
                Vec2::new(x as f32 + 1.0, 1.0 - y as f32) * size / 2.0
            })
        };
        on_screen.0 = places.thin(pose.eye, size, chosen, project);
    }
    let sizes = many
        .as_ref()
        .map(|many| draw::Sizes::of(&many.snapshot.villages, height));
    if let Some(sizes) = sizes {
        // No name half under a panel.
        let panels: Vec<Rect> = panels
            .iter()
            .map(|(node, at)| {
                let logical = node.inverse_scale_factor();
                Rect::from_center_size(at.translation * logical, node.size() * logical + 8.0)
            })
            .collect();
        // Nor across another name: the ones that come first are kept.
        let mut names: Vec<Rect> = Vec::new();
        for shown in &mut on_screen.0 {
            let Some(place) = places.get(shown.place) else {
                continue;
            };
            let letters = place.name.len();
            let left = sizes.radius(place.size as u32) + 4.0;
            let low = shown.at + Vec2::new(left, -10.0);
            let room = Rect::from_corners(low, low + Vec2::new(7.6 * letters as f32 + 8.0, 20.0));
            shown.named &= !inside_panels(&panels, room) && !inside_panels(&names, room);
            if shown.named {
                names.push(room);
            }
        }
    }
    let scale = scale.map_or(1.0, |s| s.0);
    let mut pool = vec![None; MOST_DOTS];
    for (entity, marker, _, _) in &markers {
        pool[marker.0] = Some(entity);
    }
    for (k, taken) in pool.iter().enumerate().take(on_screen.0.len()) {
        if taken.is_none() {
            commands.spawn(marker(k));
        }
    }
    for (_, marker, mut node, mut visibility) in &mut markers {
        let Some(shown) = on_screen.0.get(marker.0) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let at = shown.at / scale;
        let (left, top) = (px(at.x), px(at.y));
        if node.left != left || node.top != top {
            (node.left, node.top) = (left, top);
        }
        visibility.set_if_neq(Visibility::Inherited);
    }
    let shown_by = |child: &ChildOf,
                    markers: &Query<
        (Entity, &Marker, &mut Node, &mut Visibility),
        (Without<MarkerDot>, Without<MarkerName>),
    >| {
        let (_, marker, _, _) = markers.get(child.parent()).ok()?;
        on_screen.0.get(marker.0).copied()
    };
    for (child, mut node, mut border, mut visibility) in &mut dots {
        let Some(shown) = shown_by(child, &markers) else {
            continue;
        };
        let picked = chosen == Some(shown.place);
        let wide = if picked { 16.0 } else { 11.0 };
        // In a world of many the marks are painted on the planet itself.
        visibility.set_if_neq(match many {
            Some(_) => Visibility::Hidden,
            None => Visibility::Inherited,
        });
        let wanted = (px(wide), px(wide), px(-wide / 2.0), px(-wide / 2.0));
        if (node.width, node.height, node.left, node.top) != wanted {
            (node.width, node.height, node.left, node.top) = wanted;
        }
        let ink = if picked { theme::ACTIVE } else { theme::INK };
        border.set_if_neq(BorderColor::all(ink));
    }
    for (child, mut text, mut colour, mut visibility, mut node, mut back) in &mut names {
        let Some(shown) = shown_by(child, &markers) else {
            continue;
        };
        let place = places.get(shown.place);
        let name = place.map_or("", |p| p.name.as_str());
        // Beside the mark, on a slip of shade to be read on ice and on sand.
        let (left, shade) = match (sizes, place) {
            (Some(sizes), Some(p)) => (
                sizes.radius(p.size as u32) + 4.0,
                theme::PANEL.with_alpha(0.62),
            ),
            _ => (10.0, Color::NONE),
        };
        if node.left != px(left) {
            node.left = px(left);
        }
        back.set_if_neq(BackgroundColor(shade));
        if text.0 != name {
            text.0 = name.to_string();
        }
        let ink = if chosen == Some(shown.place) {
            theme::ACTIVE
        } else {
            theme::INK
        };
        colour.set_if_neq(TextColor(ink));
        visibility.set_if_neq(if shown.named {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// The point of the ground the pointer is on.
fn under(eye: DVec3, way: DVec3, radius: f64) -> Option<DVec3> {
    let along = -eye.dot(way);
    let off = eye + way * along;
    let inside = radius * radius - off.length_squared();
    (inside > 0.0 && along > 0.0).then(|| (eye + way * (along - inside.sqrt())).normalize())
}

fn steer(
    acts: Acts,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time<Real>>,
    world: Option<Res<Atlas>>,
    orbit: Option<ResMut<Orbit>>,
    window: Query<&Window, With<PrimaryWindow>>,
    solid: Query<&Hovered, With<Solid>>,
    on_screen: Res<OnScreen>,
    mut chosen: ResMut<Chosen>,
    mut screen: ResMut<Screen>,
    mut bare: Option<ResMut<Bare>>,
    mut held: ResMut<Held>,
    many: Option<Res<Many>>,
    mut watched: ResMut<Watched>,
) {
    if acts.escape() {
        // A world of many is left by its button.
        if many.is_some() {
            watched.0 = None;
        } else if chosen.0.is_some() {
            chosen.0 = None;
        } else {
            *screen = Screen::Title;
        }
        return;
    }
    let (Some(world), Some(mut orbit)) = (world, orbit) else {
        return;
    };
    if let Some(bare) = bare.as_mut()
        && acts.just(Act::Bare)
    {
        bare.0 = !bare.0;
    }
    let window = window.single().ok();
    let pointer = window.and_then(Window::cursor_position);
    let height = window.map_or(900.0, |w| w.height().max(1.0));
    let on_panel = solid.iter().any(Hovered::get);
    let dt = f64::from(time.delta_secs().min(0.1));

    let shown = orbit.shown;
    // Kilometres of ground a pixel covers: turning slows with height.
    let distance = (shown.height_km / shown.tilt.cos()).min(1.4 * RADIUS_KM);
    let per_px = distance * 2.0 * (lens(shown.height_km) / 2.0).tan() / f64::from(height);

    let mut slide = Vec2::ZERO;
    let mut turn = acts.axis(Act::TurnLeft, Act::TurnRight) * 1.4 * time.delta_secs();
    let mut tilt = acts.axis(Act::Sink, Act::Rise) * 1.0 * time.delta_secs();
    let keys = Vec2::new(
        acts.axis(Act::Right, Act::Left),
        acts.axis(Act::Forward, Act::Back),
    ) * (0.9 * dt * distance) as f32;
    let keyed = (1.6 * dt) as f32 * acts.axis(Act::Away, Act::Closer);
    let mut wheel = 0.0;
    let dragging = buttons.pressed(MouseButton::Left) || buttons.pressed(MouseButton::Middle);
    if buttons.just_pressed(MouseButton::Left) {
        held.0 = if on_panel { f32::MAX } else { 0.0 };
    }
    if !on_panel {
        if dragging {
            held.0 += motion.delta.length();
            // The ground goes with the pointer.
            slide = Vec2::new(-motion.delta.x, motion.delta.y / shown.tilt.cos() as f32);
            slide *= per_px as f32;
        }
        if buttons.pressed(MouseButton::Right) {
            turn -= motion.delta.x * 0.005;
            tilt -= motion.delta.y * 0.004;
        }
        let lines = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        wheel = -0.16 * lines;
    }
    slide += keys;

    if buttons.just_released(MouseButton::Left)
        && held.0 <= CLICK_PX
        && !on_panel
        && let Some(pointer) = pointer
    {
        match &many {
            Some(many) => {
                let size = window.map_or(Vec2::ZERO, Window::size);
                let lens = draw::Lens::new(super::pose_of(&world, &orbit), size);
                let picked = draw::pick(&many.snapshot, &lens, pointer);
                // Clicked once a village tells of itself, twice it is flown to.
                if let Some(n) = picked.filter(|_| picked == watched.0)
                    && let Some(village) = many.snapshot.villages.get(n as usize)
                    && village.over.is_none()
                {
                    orbit.goal = GlobeView::over(village.at, NEAREST_KM);
                    orbit.soft = true;
                }
                watched.0 = picked;
            }
            None => chosen.0 = picked(&on_screen.0, pointer),
        }
    }

    if acts.just(Act::Village) {
        let home = match &many {
            Some(many) => {
                let n = watched.0.unwrap_or(0) as usize;
                many.snapshot.villages.get(n).map(|v| (v.at, 150.0))
            }
            None => world
                .places
                .get(chosen.0.unwrap_or(0))
                .map(|p| (p.at, 30.0)),
        };
        if let Some((home, height)) = home {
            orbit.goal = GlobeView::over(home, height);
            orbit.soft = true;
        }
    }
    if acts.just(Act::Wide) {
        whole(&mut orbit);
    }

    let steered = slide != Vec2::ZERO || turn != 0.0 || tilt != 0.0 || keyed + wheel != 0.0;
    if !steered {
        return;
    }
    if orbit.soft {
        // Stop on the way and take over from here.
        orbit.goal = shown;
        orbit.soft = false;
    }
    if slide != Vec2::ZERO {
        orbit.goal.slide(f64::from(slide.x), f64::from(slide.y));
    }
    orbit.goal.heading += f64::from(turn);
    let most = super::camera::most_tilt(orbit.goal.height_km);
    orbit.goal.tilt = (orbit.goal.tilt + f64::from(tilt)).clamp(0.0, most);
    let zoom = f64::from(keyed + wheel);
    if zoom != 0.0 {
        let towards = (wheel != 0.0 && !on_panel)
            .then_some(pointer)
            .flatten()
            .zip(window)
            .and_then(|(at, window)| {
                let pose = super::pose_of(&world, &orbit);
                let size = window.size();
                let half = (pose.lens / 2.0).tan();
                let x = f64::from(at.x / size.x * 2.0 - 1.0) * half * f64::from(size.x / size.y);
                let y = f64::from(1.0 - at.y / size.y * 2.0) * half;
                let right = pose.forward.cross(pose.up);
                let way = (pose.forward + right * x + pose.up * y).normalize();
                under(pose.eye, way, RADIUS_KM)
            });
        orbit.goal.zoom(zoom.exp(), towards);
    }
}

fn picked(shown: &[places::Shown], pointer: Vec2) -> Option<usize> {
    shown
        .iter()
        .map(|s| (s.at.distance(pointer), s.place))
        .filter(|(away, _)| *away <= PICK_PX)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, place)| place)
}

pub(super) struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OnScreen>()
            .init_resource::<Held>()
            .add_systems(
                Update,
                (
                    steer
                        .run_if(|screen: Option<Res<Screen>>| up(screen))
                        .in_set(Phase::Time),
                    (
                        clear,
                        (loading, account, mark).run_if(|screen: Option<Res<Screen>>| up(screen)),
                    )
                        .after(Phase::Show),
                ),
            );
    }
}
