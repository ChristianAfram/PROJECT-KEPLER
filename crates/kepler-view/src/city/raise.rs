//! Puts a settlement on screen that was laid out beside the frame: first what the
//! graphics card reads, a piece a frame, then square after square from the eye
//! outwards, the old of a square going as the new comes. So a megacity can be drawn
//! anew without a frame that takes long, and without a gap.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::{NoAutoAabb, VisibilityRange};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::MeshTag;
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;
use bevy::tasks::{AsyncComputeTaskPool, block_on, poll_once};
use kepler_sim::growth::{Era, Growth};
use kepler_sim::valley::Valley;

use super::draw::{Cells, Drawn};
use super::geo::P;
use super::lights;
use super::picture::{Batch, Settlement, tile};
use super::pieces::{Piece, ROW};
use super::view::{
    Cleared, Houses, Part, Roads, SMOKING, Shown, Stock, Streets, Works, plots_shown,
};
use super::woods;
use crate::bridge::Timeline;
use crate::camera::MainCamera;
use crate::capture::Capture;
use crate::moving::OfLand;
use crate::worn::{self, SPAN_M, Worn};

/// Most rows in one buffer: as many as are handed over in one frame.
const CHUNK: usize = 200_000;
/// Things put up or taken down in one frame.
const A_FRAME: usize = 900;

type Tile = (i32, i32);

/// A surface ready to be drawn.
struct Sheet {
    mesh: Mesh,
    low: Vec3,
    high: Vec3,
    until: f32,
    first: u32,
}

/// All that comes and goes together.
#[derive(Default)]
struct Square {
    /// With the number of the buffer that holds the rows.
    batches: Vec<(usize, Batch)>,
    sheets: Vec<Sheet>,
}

/// A settlement laid out, and everything made of it that takes time to make.
pub(super) struct Work {
    settlement: Settlement,
    visit: u32,
    /// Rows as the graphics card reads them; writing them down takes milliseconds.
    chunks: VecDeque<ShaderBuffer>,
    looks: Vec<[f32; 4]>,
    squares: BTreeMap<Tile, Square>,
    parts: Vec<Arc<Drawn>>,
    haze: Option<Mesh>,
    cottages: BTreeMap<Tile, Vec<(u32, Piece)>>,
    smoke: Vec<Vec3>,
    rebuilt: Vec<usize>,
    cleared: Option<Cleared>,
    worn: Option<worn::Drawn>,
    machines: bool,
    /// Batches, sheets and bytes, to be told of.
    size: (usize, usize, usize),
}

/// Rows cut where a batch begins, and in which part each batch is, counted from
/// the beginning of that part. Without rows there is no part: a graphics card takes no
/// empty buffer.
fn cut(rows: Vec<u32>, batches: Vec<Batch>, most: usize) -> (Vec<Vec<u32>>, Vec<(usize, Batch)>) {
    let mut begins: Vec<u32> = batches.iter().map(|batch| batch.first).collect();
    begins.sort_unstable();
    begins.dedup();
    if rows.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let all = (rows.len() / ROW) as u32;
    let ends = begins.iter().skip(1).copied().chain([all]);
    let mut cuts = vec![0];
    for (begin, end) in begins.iter().zip(ends) {
        if (end - cuts[cuts.len() - 1]) as usize > most && *begin > cuts[cuts.len() - 1] {
            cuts.push(*begin);
        }
    }
    let part = |i: usize| {
        let to = cuts.get(i + 1).copied().unwrap_or(all);
        rows[cuts[i] as usize * ROW..to as usize * ROW].to_vec()
    };
    let chunks = (0..cuts.len()).map(part).collect();
    let placed = batches.into_iter().map(|batch| {
        let i = cuts.partition_point(|cut| *cut <= batch.first) - 1;
        let first = batch.first - cuts[i];
        (i, Batch { first, ..batch })
    });
    (chunks, placed.collect())
}

fn work(
    mut settlement: Settlement,
    valley: &Valley,
    growth: &Growth,
    (visit, plots): (u32, usize),
    worn: Worn,
) -> Work {
    settlement.follow(valley, growth, plots);
    let picture = settlement.picture();
    let bytes = picture.bytes();
    let size = (picture.batches.len(), picture.sheets.len(), bytes);
    let mut squares: BTreeMap<Tile, Square> = BTreeMap::new();
    for (sheet, until, first) in &picture.sheets {
        let [low, high] = sheet.bounds();
        let square = squares.entry(tile(low.midpoint(high))).or_default();
        square.sheets.push(Sheet {
            mesh: sheet.mesh(),
            low,
            high,
            until: *until,
            first: *first,
        });
    }
    let (chunks, batches) = cut(picture.rows, picture.batches, CHUNK);
    for (chunk, batch) in batches {
        let square = squares.entry(tile(batch.at)).or_default();
        square.batches.push((chunk, batch));
    }

    let [mut cells, mut closed, mut tilled] = std::array::from_fn(|_| Cells::default());
    let (mut lines, mut feet) = (Vec::new(), Vec::new());
    let mut cottages: BTreeMap<Tile, Vec<(u32, Piece)>> = BTreeMap::new();
    let (mut smoke, mut rebuilt) = (Vec::new(), Vec::new());
    let square = valley.square;
    let on_map = |at: P| Vec2::new(at.x as f32 + square[0], at.y as f32 + square[1]);
    let reach = f64::from(SPAN_M) * 0.75;
    let mut nth = 0;
    for part in &picture.parts {
        cells.join(&part.cells);
        closed.join(&part.closed);
        tilled.join(&part.tilled);
        smoke.extend(&part.smoke);
        rebuilt.extend(&part.rebuilt);
        // The map of worn ground knows only what is near the square.
        let is_near = |at: &P| at.len() < reach;
        for road in part.streets.iter().filter(|r| r.line.iter().any(is_near)) {
            let line = road.line.iter().map(|at| on_map(*at)).collect();
            lines.push((line, road.half as f32));
        }
        let near = part.feet.iter().filter(|(at, _)| is_near(at));
        feet.extend(near.map(|(at, r)| (on_map(*at), *r as f32)));
        for piece in part.near.iter().filter(|piece| piece.is_cottage) {
            nth += 1;
            let near = cottages.entry(tile(piece.at)).or_default();
            near.push((nth, *piece));
        }
    }
    smoke.truncate(SMOKING);
    let site = settlement.site().cloned();
    let haze = site
        .as_ref()
        .and_then(|site| lights::haze(&picture.parts, site));
    // Round a village its own woods stand, as the land and its books have them.
    let farmed = (!settlement.is_village()).then(|| woods::farmed(growth));
    let roads = Roads::of(&picture.parts);
    let written = |rows: Vec<u32>| ShaderBuffer::new(rows, RenderAssetUsages::RENDER_WORLD);
    Work {
        visit,
        chunks: chunks.into_iter().map(written).collect(),
        looks: picture.looks,
        squares,
        parts: picture.parts,
        haze,
        cottages,
        smoke,
        rebuilt,
        cleared: site
            .map(|site| Cleared::new([cells, closed, tilled], roads, site, farmed, square)),
        worn: worn.finish(valley, plots, (lines, feet)),
        machines: growth.quarters.iter().any(|q| q.era >= Era::Wires),
        settlement,
        size,
    }
}

/// Sends what has changed to be laid out, one change at a time.
pub(super) fn plan(
    timeline: Res<Timeline>,
    shown: Res<Shown>,
    worn: Res<Worn>,
    mut works: ResMut<Works>,
) {
    if works.task.is_some() || works.raising.is_some() {
        return;
    }
    let Some(growth) = shown.0.clone() else {
        return;
    };
    let (visit, plots) = (timeline.visit(), plots_shown(&timeline));
    let is_same = |of: &(Arc<Growth>, u32, usize)| {
        Arc::ptr_eq(&of.0, &growth) && (of.1, of.2) == (visit, plots)
    };
    if works.of.as_ref().is_some_and(is_same) {
        return;
    }
    works.of = Some((growth.clone(), visit, plots));
    works.began = Some(Instant::now());
    let valley: Valley = timeline.valley().clone();
    let settlement = std::mem::take(&mut works.kept);
    let worn = worn.sketch();
    works.task = Some(
        AsyncComputeTaskPool::get()
            .spawn(async move { work(settlement, &valley, &growth, (visit, plots), worn) }),
    );
}

/// A settlement on its way to the screen.
pub(super) struct Raising {
    work: Work,
    houses: Vec<Handle<Houses>>,
    streets: Handle<Streets>,
    /// Squares still to do, the nearest last. None before the ground is ready.
    left: Option<Vec<Tile>>,
    /// Seconds from the wish to the end of its laying out.
    laid_out: f32,
    frames: u32,
}

/// What the frames of a hand-over took, written down when their changes are made.
#[derive(Resource, Default)]
pub(super) struct Took {
    worst: Duration,
    all: Duration,
}

fn done(works: &mut Works, waits: bool) -> Option<Work> {
    let task = works.task.as_mut()?;
    let work = if waits {
        works.task.take().map(block_on)
    } else {
        block_on(poll_once(task))
    };
    if work.is_some() {
        works.task = None;
    }
    work
}

/// Puts on screen what has been laid out, a little in every frame.
pub(super) fn raise(
    mut commands: Commands,
    timeline: Res<Timeline>,
    capture: Option<Res<Capture>>,
    camera: Single<&Transform, With<MainCamera>>,
    mut works: ResMut<Works>,
    mut stock: ResMut<Stock>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut houses: ResMut<Assets<Houses>>,
    mut streets: ResMut<Assets<Streets>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut images: ResMut<Assets<Image>>,
    mut worn: ResMut<Worn>,
    small: Query<Entity, With<Part>>,
) {
    // A picture taken unattended is of the finished settlement.
    let waits = capture.is_some_and(|c| c.frames.is_some());
    if works.raising.is_none() {
        let Some(work) = done(&mut works, waits) else {
            return;
        };
        if work.visit != timeline.visit() {
            // Of a land that was left in the meantime.
            works.of = None;
            return;
        }
        let mut material = streets.get(&stock.streets).cloned().unwrap_or_default();
        material.extension.land.y = f32::from(u8::from(work.machines));
        if !work.looks.is_empty() {
            let looks = ShaderBuffer::new(work.looks.clone(), RenderAssetUsages::RENDER_WORLD);
            material.extension.looks = buffers.add(looks);
        }
        let laid_out = works.began.take();
        works.raising = Some(Raising {
            work,
            houses: Vec::new(),
            streets: streets.add(material),
            left: None,
            laid_out: laid_out.map_or(0.0, |t| t.elapsed().as_secs_f32()),
            frames: 0,
        });
        commands.insert_resource(Took::default());
    }
    let Some(mut now) = works.raising.take() else {
        return;
    };
    let began = Instant::now();
    now.frames += 1;
    let of = OfLand::of(&timeline);
    loop {
        if let Some(rows) = now.work.chunks.pop_front() {
            let mut material = houses.get(&stock.houses).cloned().unwrap_or_default();
            material.extension.rows = buffers.add(rows);
            now.houses.push(houses.add(material));
        } else if let Some(map) = now.work.worn.take() {
            worn.take(map, &mut images);
        } else {
            if now.left.is_none() {
                for part in &small {
                    commands.entity(part).despawn();
                }
                settle(&mut commands, &mut works, &mut now.work);
                if let Some(mesh) = now.work.haze.take() {
                    commands.spawn((
                        Part,
                        of,
                        Mesh3d(meshes.add(mesh)),
                        MeshMaterial3d(stock.haze.clone()),
                        NotShadowCaster,
                        NotShadowReceiver,
                    ));
                }
                now.left = Some(order(&works, &now.work, camera.translation));
            }
            let most = if waits { usize::MAX } else { A_FRAME };
            put_up(
                &mut commands,
                (&mut works, &mut now, &mut stock),
                &mut meshes,
                (of, most),
            );
        }
        if !waits || now.left.as_ref().is_some_and(Vec::is_empty) {
            break;
        }
    }
    let is_done = now.left.as_ref().is_some_and(Vec::is_empty);
    let (laid_out, frames, size) = (now.laid_out, now.frames, now.work.size);
    // The changes are made after this system, and count.
    commands.queue(move |world: &mut World| {
        let spent = began.elapsed();
        let mut took = world.get_resource_or_init::<Took>();
        took.worst = took.worst.max(spent);
        took.all += spent;
        if is_done {
            let [worst, all] = [took.worst, took.all].map(|t| t.as_secs_f32() * 1e3);
            let (batches, sheets, bytes) = size;
            info!(
                "settlement laid out in {laid_out:.2} s and handed over in {frames} frames, {all:.0} ms in all and {worst:.1} at most: {batches} batches, {sheets} sheets, {:.1} MB",
                bytes as f32 / 1e6,
            );
        }
    });
    if is_done {
        works.kept = now.work.settlement;
    } else {
        works.raising = Some(now);
    }
}

/// What all others read of a settlement, which changes at once.
fn settle(commands: &mut Commands, works: &mut Works, work: &mut Work) {
    works.near.clear();
    works.cottages = std::mem::take(&mut work.cottages);
    works.smoke = std::mem::take(&mut work.smoke);
    works.parts = std::mem::take(&mut work.parts);
    works.rebuilt = std::mem::take(&mut work.rebuilt);
    works.revision += 1;
    if let Some(cleared) = work.cleared.take() {
        commands.insert_resource(cleared);
    }
}

/// All squares of the old and the new, the nearest to the eye last.
fn order(works: &Works, work: &Work, eye: Vec3) -> Vec<Tile> {
    let (i, j) = tile(eye);
    let mut all: Vec<Tile> = work.squares.keys().copied().collect();
    let gone = works.standing.keys();
    all.extend(gone.filter(|key| !work.squares.contains_key(key)));
    let away = |(x, z): &Tile| (x - i).pow(2) + (z - j).pow(2);
    all.sort_by_key(|key| std::cmp::Reverse((away(key), *key)));
    all
}

/// Whole squares, until so many things have come or gone.
fn put_up(
    commands: &mut Commands,
    (works, now, stock): (&mut Works, &mut Raising, &mut Stock),
    meshes: &mut Assets<Mesh>,
    (of, most): (OfLand, usize),
) {
    let mut moved = 0;
    while moved < most {
        let Some(key) = now.left.as_mut().and_then(Vec::pop) else {
            break;
        };
        for entity in works.standing.remove(&key).unwrap_or_default() {
            commands.entity(entity).despawn();
            moved += 1;
        }
        let Some(square) = now.work.squares.remove(&key) else {
            continue;
        };
        let mut stands = Vec::with_capacity(square.batches.len() + square.sheets.len());
        for (chunk, batch) in square.batches {
            let mesh = stock.template(meshes, batch.detail, batch.size);
            let entity = commands.spawn((
                of,
                Mesh3d(mesh),
                MeshMaterial3d(now.houses[chunk].clone()),
                MeshTag::new(batch.first),
                Transform::from_translation(batch.at),
                Aabb::from_min_max(batch.low, batch.high),
                NoAutoAabb,
                VisibilityRange {
                    start_margin: batch.from.0..batch.from.1,
                    end_margin: batch.to.0..batch.to.1,
                    use_aabb: false,
                },
            ));
            stands.push(entity.id());
        }
        for sheet in square.sheets {
            let entity = commands.spawn((
                of,
                Mesh3d(meshes.add(sheet.mesh)),
                MeshMaterial3d(now.streets.clone()),
                MeshTag::new(sheet.first),
                Aabb::from_min_max(sheet.low, sheet.high),
                NoAutoAabb,
                NotShadowCaster,
                VisibilityRange {
                    start_margin: 0.0..0.0,
                    end_margin: sheet.until..sheet.until,
                    use_aabb: true,
                },
            ));
            stands.push(entity.id());
        }
        moved += stands.len();
        works.standing.insert(key, stands);
    }
}

#[cfg(test)]
mod tests {
    use super::super::pieces::Detail;
    use super::*;

    #[test]
    fn a_cut_leaves_every_batch_its_rows() {
        let batch = |first: u32, size: usize| Batch {
            detail: Detail::Plain,
            size,
            first,
            at: Vec3::ZERO,
            low: Vec3::ZERO,
            high: Vec3::ZERO,
            from: (0.0, 0.0),
            to: (1.0, 1.0),
        };
        // Two ways of drawing share their rows.
        let sizes = [96, 96, 20, 256, 8, 48, 256, 8];
        let mut batches = Vec::new();
        let mut first = 0;
        for size in sizes {
            batches.extend([batch(first, size), batch(first, size)]);
            first += size as u32;
        }
        let rows: Vec<u32> = (0..first * ROW as u32).collect();
        let (chunks, placed) = cut(rows.clone(), batches.clone(), 300);
        assert!(chunks.len() > 2);
        assert_eq!(chunks.concat(), rows);
        for (old, (i, new)) in batches.iter().zip(&placed) {
            let of = |first: u32| first as usize * ROW..(first as usize + old.size) * ROW;
            assert_eq!(chunks[*i][of(new.first)], rows[of(old.first)]);
        }
        assert!(chunks.iter().all(|c| c.len() <= 300 * ROW));
    }

    #[test]
    fn a_village_without_a_house_of_the_city_asks_for_no_buffer() {
        assert!(cut(Vec::new(), Vec::new(), 300).0.is_empty());
    }
}
