//! What makes the interface one thing: letters, icons, buttons that ease from
//! one tone to the next, and panels that come in softly.
//!
//! All movement here is short, stops when "less motion" is chosen, and never
//! holds up a click.

use bevy::asset::uuid::Uuid;
use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::text::LetterSpacing;
use bevy::ui::Pressed;
use bevy::ui_widgets::Button;

use super::{Active, theme};
use crate::bridge::Phase;
use crate::keys::{Act, Acts, Clicked};
use crate::settings::Settings;

/// For headings, and for what is large. Everything else is the default font,
/// which [`load_type`] replaces as well.
const STRONG: Handle<Font> = uuid_handle!("6f0c2a51-7a0e-4f0d-9d6e-0b5a4c1f7e21");
const LIGHT: Handle<Font> = uuid_handle!("6f0c2a51-7a0e-4f0d-9d6e-0b5a4c1f7e22");
/// From this size on, letters are light.
const LARGE: f32 = 24.0;

/// Seconds a panel takes to come in.
const APPEAR_S: f32 = 0.22;
/// How quickly a button takes on its new tone, 1/s.
const TONE_EASE: f32 = 16.0;

/// In the order of `scripts/icons.py`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    People,
    Grain,
    Coin,
    Bowl,
    Sun,
    Moon,
    Cloud,
    Rain,
    Snow,
    Drought,
    Pause,
    Speed1,
    Speed2,
    Speed3,
    Speed4,
    Skip,
    Map,
    Book,
    Menu,
    Powers,
    Close,
    Stores,
    Settlers,
    Fever,
    Back,
    List,
    Strike,
    Heal,
    Idea,
}

const ICONS: usize = Icon::Idea as usize + 1;
/// An icon in the file is a square this wide.
const ICON_PX: usize = 64;
const ICON_IDS: u128 = 0x3d1f_60a2_94b7_4c0e_8a51_7c2e_9f00_0000;

impl Icon {
    pub fn image(self) -> Handle<Image> {
        icon_handle(self as usize)
    }
}

fn icon_handle(at: usize) -> Handle<Image> {
    let id = Uuid::from_u128(ICON_IDS + at as u128);
    Handle::Uuid(id, std::marker::PhantomData)
}

/// An icon as wide as it is high.
pub fn icon(which: Icon, size: f32, color: Color) -> impl Bundle {
    (
        ImageNode {
            color,
            ..ImageNode::new(which.image())
        },
        Node {
            width: px(size),
            height: px(size),
            flex_shrink: 0.0,
            ..default()
        },
        Pickable::IGNORE,
    )
}

/// Part of the program and not an asset, so that there are words even when
/// nothing else can be found.
pub(super) fn load_type(fonts: Option<ResMut<Assets<Font>>>) {
    let Some(mut fonts) = fonts else { return };
    for (id, bytes) in [
        (
            AssetId::default(),
            &include_bytes!("../../assets/fonts/OpenSans-Regular.ttf")[..],
        ),
        (
            STRONG.id(),
            &include_bytes!("../../assets/fonts/OpenSans-Semibold.ttf")[..],
        ),
        (
            LIGHT.id(),
            &include_bytes!("../../assets/fonts/OpenSans-Light.ttf")[..],
        ),
    ] {
        if let Err(why) = fonts.insert(id, Font::from_bytes(bytes.to_vec())) {
            warn!("a font could not be used: {why}");
        }
    }
}

/// How much of each point of the strip is covered, and how wide the strip is.
fn icon_strip() -> Result<(Vec<u8>, usize)> {
    let strip = Image::from_buffer(
        include_bytes!("../../assets/ui/icons.png"),
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::linear(),
        RenderAssetUsages::MAIN_WORLD,
    )?;
    let wide = strip.width() as usize;
    let data = strip.data.as_deref().ok_or("an icon file without data")?;
    let each = data.len() / (wide * strip.height() as usize).max(1);
    // The last channel is the cover, whether grey or coloured.
    Ok((data.chunks_exact(each).map(|p| p[each - 1]).collect(), wide))
}

pub(super) fn load_icons(images: Option<ResMut<Assets<Image>>>) {
    let Some(mut images) = images else { return };
    let (strip, wide) = match icon_strip() {
        Ok(strip) => strip,
        Err(why) => {
            warn!("the icons could not be used: {why}");
            return;
        }
    };
    for at in 0..ICONS.min(wide / ICON_PX) {
        let mut level: Vec<u8> = (0..ICON_PX)
            .flat_map(|y| {
                let from = y * wide + at * ICON_PX;
                strip[from..from + ICON_PX].iter().copied()
            })
            .collect();
        // Icons are shown at a third of their size, so smaller levels go along.
        let (mut size, mut levels, mut data) = (ICON_PX, 0, Vec::new());
        loop {
            data.extend(level.iter().flat_map(|a| [255, 255, 255, *a]));
            levels += 1;
            if size == 1 {
                break;
            }
            size /= 2;
            let old = std::mem::take(&mut level);
            let get = |x: usize, y: usize| u32::from(old[y * size * 2 + x]);
            for y in 0..size {
                for x in 0..size {
                    let (x, y) = (x * 2, y * 2);
                    let sum = get(x, y) + get(x + 1, y) + get(x, y + 1) + get(x + 1, y + 1);
                    level.push(((sum + 2) / 4) as u8);
                }
            }
        }
        let extent = Extent3d {
            width: ICON_PX as u32,
            height: ICON_PX as u32,
            depth_or_array_layers: 1,
        };
        let format = TextureFormat::Rgba8UnormSrgb;
        let mut image = Image::new_uninit(
            extent,
            TextureDimension::D2,
            format,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.texture_descriptor.mip_level_count = levels;
        image.data = Some(data);
        image.sampler = ImageSampler::linear();
        if let Err(why) = images.insert(icon_handle(at).id(), image) {
            warn!("an icon could not be used: {why}");
        }
    }
}

/// A line of text.
pub fn label(text: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    let font = if size >= LARGE {
        LIGHT.into()
    } else if size >= theme::TITLE {
        STRONG.into()
    } else {
        FontSource::default()
    };
    (
        Text::new(text),
        TextFont {
            font,
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}

/// A name in wide set capitals, as over a chapter.
pub fn capitals(text: &str, size: f32, color: Color) -> impl Bundle {
    (
        label(text.to_uppercase(), size, color),
        LetterSpacing::Px(size * if size >= LARGE { 0.22 } else { 0.12 }),
        TextLayout::no_wrap(),
    )
}

/// So that words can stand on the bare picture, bright or dark.
pub fn on_picture() -> TextShadow {
    TextShadow {
        offset: Vec2::new(0.0, 1.0),
        color: Color::srgba(0.0, 0.0, 0.0, 0.6),
    }
}

/// The soft shade under a panel that floats over the picture.
pub fn shade() -> BoxShadow {
    BoxShadow::new(
        Color::srgba(0.0, 0.0, 0.0, 0.38),
        px(0),
        px(6),
        px(0),
        px(22),
    )
}

/// One of a row of places to go to.
pub fn tab(name: &str) -> impl Bundle {
    (
        Button,
        Bare,
        Hovered::default(),
        Node {
            padding: UiRect::axes(px(13), px(6)),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        BackgroundColor(theme::BUTTON),
        children![(capitals(name, theme::SMALL, theme::INK), on_picture())],
    )
}

/// A button without a face of its own until the pointer is on it.
#[derive(Component)]
pub struct Bare;

/// A button that is painted by whoever made it.
#[derive(Component)]
pub struct OwnPaint;

/// A button that is only an icon.
pub fn icon_button(which: Icon, size: f32) -> impl Bundle {
    (
        Button,
        Bare,
        Hovered::default(),
        Node {
            padding: UiRect::all(px(6)),
            border_radius: BorderRadius::all(px(7)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(theme::BUTTON),
        children![icon(which, size, theme::INK)],
    )
}

/// A word for the pointer that rests on a button, and the key that does the same.
#[derive(Component, Clone, Copy, Debug)]
pub struct Tip(pub &'static str, pub Option<Act>);

/// The one tip on screen, and since when the pointer has rested where.
#[derive(Component, Default)]
struct TipBox {
    over: Option<Entity>,
    rested: f32,
}

const TIP_WAIT_S: f32 = 0.35;
/// Room between a button and its tip.
const TIP_GAP: f32 = 8.0;

fn spawn_tip(mut commands: Commands) {
    commands.spawn((
        TipBox::default(),
        Node {
            position_type: PositionType::Absolute,
            padding: UiRect::axes(px(9), px(4)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(7)),
            ..default()
        },
        BackgroundColor(theme::PANEL.with_alpha(0.97)),
        BorderColor::all(theme::EDGE),
        GlobalZIndex(90),
        Visibility::Hidden,
        Pickable::IGNORE,
        children![(
            label("", theme::SMALL, theme::INK),
            TextLayout::no_wrap(),
            Pickable::IGNORE,
        )],
    ));
}

fn tips(
    time: Option<Res<Time<Real>>>,
    acts: Option<Acts>,
    buttons: Query<(
        Entity,
        &Hovered,
        &Tip,
        &ComputedNode,
        &UiGlobalTransform,
        &InheritedVisibility,
    )>,
    mut boxes: Query<(
        &mut TipBox,
        &mut Node,
        &mut Visibility,
        &ComputedNode,
        &ComputedUiTargetCamera,
        &Children,
    )>,
    cameras: Query<&Camera>,
    mut texts: Query<&mut Text>,
) {
    let Ok((mut tip, mut node, mut visibility, own, target, children)) = boxes.single_mut() else {
        return;
    };
    let over = buttons
        .iter()
        .find(|(_, hovered, .., seen)| hovered.get() && seen.get());
    if tip.over != over.map(|o| o.0) {
        tip.over = over.map(|o| o.0);
        tip.rested = 0.0;
    }
    tip.rested += time.map_or(0.0, |t| t.delta_secs());
    let Some((_, _, words, button, at, _)) = over.filter(|_| tip.rested > TIP_WAIT_S) else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    let key = words.1.zip(acts).map(|(act, acts)| acts.name(act));
    let said = key.map_or(words.0.to_string(), |key| format!("{}   {key}", words.0));
    if let Some(mut text) = children.first().and_then(|c| texts.get_mut(*c).ok()) {
        text.set_if_neq(Text(said));
    }
    let scale = button.inverse_scale_factor();
    let screen = target
        .get()
        .and_then(|c| cameras.get(c).ok())
        .and_then(Camera::physical_viewport_size)
        .map_or(Vec2::INFINITY, |s| s.as_vec2() * scale);
    let (middle, half, size) = (
        at.translation * scale,
        button.size() * scale * 0.5,
        own.size() * scale,
    );
    // Above what is low on the screen, below what is high.
    let top = if middle.y > screen.y * 0.5 {
        middle.y - half.y - TIP_GAP - size.y
    } else {
        middle.y + half.y + TIP_GAP
    };
    let left = (middle.x - size.x * 0.5).clamp(4.0, (screen.x - size.x - 4.0).max(4.0));
    let place = (px(left), px(top));
    if (node.left, node.top) != place {
        (node.left, node.top) = place;
    }
    visibility.set_if_neq(Visibility::Inherited);
}

/// How far the tones have come towards their goal in this frame, 0 to 1.
pub fn eased(time: Option<&Time<Real>>, settings: Option<&Settings>) -> f32 {
    match (time, settings) {
        (Some(time), Some(settings)) if !settings.calm => {
            1.0 - (-TONE_EASE * time.delta_secs()).exp()
        }
        _ => 1.0,
    }
}

/// A step towards `goal`, which is reached and not only approached.
pub fn towards(now: Color, goal: Color, share: f32) -> Color {
    let (a, b) = (now.to_linear().to_vec4(), goal.to_linear().to_vec4());
    let next = a.lerp(b, share);
    if (next - b).abs().max_element() < 0.004 {
        goal
    } else {
        LinearRgba::from_vec4(next).into()
    }
}

type Buttons<'w, 's> = Query<
    'w,
    's,
    (
        &'static Hovered,
        Has<Pressed>,
        Has<Active>,
        Has<Bare>,
        &'static mut BackgroundColor,
        &'static Children,
    ),
    (With<Button>, Without<OwnPaint>),
>;

fn paint_buttons(
    time: Option<Res<Time<Real>>>,
    settings: Option<Res<Settings>>,
    mut buttons: Buttons,
    mut texts: Query<&mut TextColor>,
    mut icons: Query<&mut ImageNode>,
) {
    let share = eased(time.as_deref(), settings.as_deref());
    for (hovered, pressed, active, bare, mut fill, children) in &mut buttons {
        let goal = match (active, pressed, hovered.get()) {
            (_, true, _) => theme::PRESS,
            (true, _, _) => theme::CHOSEN,
            (_, _, true) => theme::HOVER,
            _ if bare => theme::HOVER.with_alpha(0.0),
            _ => theme::BUTTON,
        };
        let tone = towards(fill.0, goal, share);
        fill.set_if_neq(BackgroundColor(tone));
        let ink = if active { theme::ACTIVE } else { theme::INK };
        for child in children {
            if let Ok(mut text) = texts.get_mut(*child) {
                let tone = towards(text.0, ink, share);
                text.set_if_neq(TextColor(tone));
            }
            if let Ok(mut icon) = icons.get_mut(*child) {
                let tone = towards(icon.color, ink, share);
                if icon.color != tone {
                    icon.color = tone;
                }
            }
        }
    }
}

/// Lets this node and all in it come in: from clear to solid, and from `from`
/// to its place. Added anew it starts again.
#[derive(Component, Clone, Copy, Debug)]
#[require(UiTransform, Solid(0.0))]
pub struct Appear {
    from: Vec2,
    wait: f32,
    age: f32,
}

impl Appear {
    /// Logical pixels it slides.
    pub fn from(x: f32, y: f32) -> Self {
        Self {
            from: Vec2::new(x, y),
            wait: 0.0,
            age: 0.0,
        }
    }

    /// Later than others by so many seconds.
    pub fn after(self, wait: f32) -> Self {
        Self { wait, ..self }
    }
}

/// Lets this node and all in it fade, and takes it away after that.
#[derive(Component, Clone, Copy, Debug)]
pub struct Vanish {
    left: f32,
    whole: f32,
}

impl Vanish {
    pub fn within(seconds: f32) -> Self {
        Self {
            left: seconds,
            whole: seconds,
        }
    }
}

fn vanish(
    mut commands: Commands,
    time: Option<Res<Time<Real>>>,
    mut going: Query<(Entity, &mut Vanish)>,
) {
    let step = time.map_or(1.0, |t| t.delta_secs().min(0.1));
    for (entity, mut going) in &mut going {
        going.left -= step;
        if going.left <= 0.0 {
            commands.entity(entity).despawn();
        } else {
            commands
                .entity(entity)
                .insert(Solid((going.left / going.whole).powi(2)));
        }
    }
}

/// A thin line of the accent that runs out into nothing on both sides.
pub fn thread(width: f32, centred: bool) -> impl Bundle {
    let gold = |alpha| theme::ACTIVE.with_alpha(alpha);
    let start = if centred { 0.0 } else { 0.9 };
    (
        Node {
            width: px(width),
            height: px(1),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundGradient::from(LinearGradient::to_right(vec![
            ColorStop::new(gold(start), percent(0)),
            ColorStop::new(gold(0.9), percent(if centred { 50 } else { 20 })),
            ColorStop::new(gold(0.0), percent(100)),
        ])),
        Pickable::IGNORE,
    )
}

/// How solid a node and all in it is, 0 to 1. Multiplies what is inside.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Solid(pub f32);

fn come_in(
    mut commands: Commands,
    time: Option<Res<Time<Real>>>,
    settings: Option<Res<Settings>>,
    mut coming: Query<(Entity, &mut Appear, &mut UiTransform)>,
) {
    let at_once = settings.is_none_or(|s| s.calm);
    // A frame that took long, as after a click that built much, is no reason to skip.
    let step = time.map_or(1.0, |t| t.delta_secs().min(0.1));
    for (entity, mut appear, mut place) in &mut coming {
        appear.age += step;
        let t = ((appear.age - appear.wait) / APPEAR_S).clamp(0.0, 1.0);
        if at_once || t >= 1.0 {
            place.translation = Val2::ZERO;
            commands.entity(entity).remove::<(Appear, Solid)>();
            continue;
        }
        let eased = 1.0 - (1.0 - t).powi(3);
        let left = appear.from * (1.0 - eased);
        place.translation = Val2::px(left.x, left.y);
        commands.entity(entity).insert(Solid(eased));
    }
}

/// The true colours of what is drawn paler for one frame.
#[derive(Resource, Default)]
struct Paled(Vec<(Entity, Kept)>);

#[derive(Default)]
struct Kept {
    fill: Option<Color>,
    text: Option<Color>,
    image: Option<Color>,
    edge: Option<BorderColor>,
    shade: Option<BoxShadow>,
    drop: Option<Color>,
    gradient: Option<BackgroundGradient>,
    outline: Option<Color>,
}

type Painted<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static mut BackgroundColor>,
        Option<&'static mut TextColor>,
        Option<&'static mut ImageNode>,
        Option<&'static mut BorderColor>,
        Option<&'static mut BoxShadow>,
        Option<&'static mut TextShadow>,
        Option<&'static mut BackgroundGradient>,
        Option<&'static mut Outline>,
    ),
>;

fn thin(color: Color, by: f32) -> Color {
    color.with_alpha(color.alpha() * by)
}

/// Just before the frame is drawn everything inside a [`Solid`] is made paler.
/// The systems that colour things never see it: [`restore`] undoes it first.
fn pale(
    solid: Query<(Entity, &Solid)>,
    inside: Query<&Children>,
    parents: Query<&ChildOf>,
    mut painted: Painted,
    mut paled: ResMut<Paled>,
) {
    for (root, _) in &solid {
        // The outermost one takes its whole tree, with those further in.
        if parents.iter_ancestors(root).any(|e| solid.contains(e)) {
            continue;
        }
        let mut open = vec![(root, 1.0)];
        while let Some((entity, by)) = open.pop() {
            let by = by * solid.get(entity).map_or(1.0, |(_, s)| s.0);
            open.extend(
                inside
                    .get(entity)
                    .into_iter()
                    .flatten()
                    .map(|child| (*child, by)),
            );
            if by >= 1.0 {
                continue;
            }
            let Ok((fill, text, image, edge, shade, drop, gradient, outline)) =
                painted.get_mut(entity)
            else {
                continue;
            };
            let mut kept = Kept::default();
            // Not marked as changed: words need no new layout for it.
            if let Some(fill) = fill.map(Mut::into_inner) {
                kept.fill = Some(fill.0);
                fill.0 = thin(fill.0, by);
            }
            if let Some(mut text) = text {
                let text = text.bypass_change_detection();
                kept.text = Some(text.0);
                text.0 = thin(text.0, by);
            }
            if let Some(mut image) = image {
                let image = image.bypass_change_detection();
                kept.image = Some(image.color);
                image.color = thin(image.color, by);
            }
            if let Some(edge) = edge.map(Mut::into_inner) {
                kept.edge = Some(*edge);
                for side in [
                    &mut edge.top,
                    &mut edge.right,
                    &mut edge.bottom,
                    &mut edge.left,
                ] {
                    *side = thin(*side, by);
                }
            }
            if let Some(shade) = shade.map(Mut::into_inner) {
                kept.shade = Some(shade.clone());
                shade.iter_mut().for_each(|s| s.color = thin(s.color, by));
            }
            if let Some(drop) = drop.map(Mut::into_inner) {
                kept.drop = Some(drop.color);
                drop.color = thin(drop.color, by);
            }
            if let Some(gradient) = gradient.map(Mut::into_inner) {
                kept.gradient = Some(gradient.clone());
                for one in &mut gradient.0 {
                    if let Gradient::Linear(linear) = one {
                        linear
                            .stops
                            .iter_mut()
                            .for_each(|s| s.color = thin(s.color, by));
                    }
                }
            }
            if let Some(outline) = outline.map(Mut::into_inner) {
                kept.outline = Some(outline.color);
                outline.color = thin(outline.color, by);
            }
            paled.0.push((entity, kept));
        }
    }
}

fn restore(mut painted: Painted, mut paled: ResMut<Paled>) {
    for (entity, kept) in paled.0.drain(..) {
        let Ok((fill, text, image, edge, shade, drop, gradient, outline)) = painted.get_mut(entity)
        else {
            continue;
        };
        if let (Some(mut now), Some(was)) = (fill, kept.fill) {
            now.0 = was;
        }
        if let (Some(mut now), Some(was)) = (text, kept.text) {
            now.bypass_change_detection().0 = was;
        }
        if let (Some(mut now), Some(was)) = (image, kept.image) {
            now.bypass_change_detection().color = was;
        }
        if let (Some(mut now), Some(was)) = (edge, kept.edge) {
            *now = was;
        }
        if let (Some(mut now), Some(was)) = (shade, kept.shade) {
            *now = was;
        }
        if let (Some(mut now), Some(was)) = (drop, kept.drop) {
            now.color = was;
        }
        if let (Some(mut now), Some(was)) = (gradient, kept.gradient) {
            *now = was;
        }
        if let (Some(mut now), Some(was)) = (outline, kept.outline) {
            now.color = was;
        }
    }
}

pub(super) struct LookPlugin;

impl Plugin for LookPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Paled>()
            .init_resource::<Clicked>()
            .add_systems(PreStartup, (load_type, load_icons, spawn_tip))
            .add_systems(First, restore)
            .add_systems(
                Update,
                (paint_buttons, come_in, vanish, tips)
                    .chain()
                    .after(Phase::Show),
            )
            .add_systems(Last, (pale, Clicked::clear));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(calm: bool) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, LookPlugin))
            .init_resource::<Settings>();
        app.world_mut().resource_mut::<Settings>().calm = calm;
        app
    }

    fn panel(app: &mut App) -> (Entity, Entity) {
        let words = app
            .world_mut()
            .spawn(label("words", 12.0, Color::WHITE))
            .id();
        let root = app
            .world_mut()
            .spawn((
                Appear::from(0.0, 10.0),
                Node::default(),
                BackgroundColor(theme::PANEL),
            ))
            .add_child(words)
            .id();
        (root, words)
    }

    #[test]
    fn a_panel_comes_in_and_is_then_as_it_was_made() {
        let mut app = app(false);
        let (root, words) = panel(&mut app);
        app.update();
        app.update();
        let alpha = |app: &App| app.world().get::<TextColor>(words).unwrap().0.alpha();
        assert!(alpha(&app) < 1.0, "drawn paler at first");
        for _ in 0..200 {
            std::thread::sleep(std::time::Duration::from_millis(4));
            app.update();
            if app.world().get::<Appear>(root).is_none() {
                break;
            }
        }
        app.update();
        assert!(app.world().get::<Solid>(root).is_none());
        assert_eq!(app.world().get::<TextColor>(words).unwrap().0, Color::WHITE);
        let fill = app.world().get::<BackgroundColor>(root).unwrap();
        assert_eq!(fill.0, theme::PANEL);
        let place = app.world().get::<UiTransform>(root).unwrap();
        assert_eq!(place.translation, Val2::ZERO);
    }

    #[test]
    fn with_less_motion_it_is_there_at_once() {
        let mut app = app(true);
        let (root, words) = panel(&mut app);
        app.update();
        assert!(app.world().get::<Appear>(root).is_none());
        assert_eq!(app.world().get::<TextColor>(words).unwrap().0, Color::WHITE);
    }

    #[test]
    fn there_is_a_picture_for_every_icon() {
        let (strip, wide) = icon_strip().expect("reads");
        assert_eq!(wide, ICONS * ICON_PX);
        for at in 0..ICONS {
            let inked = (0..ICON_PX * ICON_PX)
                .filter(|i| strip[(i / ICON_PX) * wide + at * ICON_PX + i % ICON_PX] > 128)
                .count();
            assert!((100..2_000).contains(&inked), "icon {at}: {inked}");
        }
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .add_systems(Startup, load_icons);
        app.update();
        let images = app.world().resource::<Assets<Image>>();
        assert!((0..ICONS).all(|at| images.get(&icon_handle(at)).is_some()));
    }

    #[test]
    fn a_tone_is_reached() {
        let mut now = theme::BUTTON;
        for _ in 0..60 {
            now = towards(now, theme::HOVER, 0.2);
        }
        assert_eq!(now, theme::HOVER);
    }
}
