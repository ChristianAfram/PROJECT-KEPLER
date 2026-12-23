//! The heightmap as one rectilinear grid: fine near the village, coarse far off.
//! Being one grid, there are no seams between the levels of detail.

use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use kepler_sim::clock::Date;
use kepler_sim::valley::{SIZE_M, Valley};

use super::{Builder, apart, cover_shares, matte, noise, smooth, srgb, woodland};
use crate::bridge::Timeline;
use crate::space;

/// Within this of the village along either axis the cells are finest, metres.
const NEAR_M: f32 = 4_500.0;
const MIDDLE_M: f32 = 14_000.0;
/// Cell sizes for the near, middle and far ground, metres.
const CELLS_M: [f32; 3] = [30.0, 110.0, 160.0];
/// Cells per side of one mesh, so that what is out of view is not drawn.
const CHUNK: usize = 64;
/// Meshes repainted per frame when the look of the land changes.
const PER_FRAME: usize = 8;
/// How far the walls at the edge of the map reach down, metres.
const SKIRT_M: f32 = 600.0;

/// What a vertex looks like in high summer, and how much weather changes it.
#[derive(Clone, Copy)]
struct Base {
    colour: Vec3,
    /// 1 is open grass, 0 is rock.
    grass: f32,
    /// How well snow lies here.
    snow: f32,
}

#[derive(Component)]
pub(super) struct Chunk {
    bases: Vec<Base>,
    /// The look it is painted in; month 0 is none yet.
    shown: Look,
}

/// The snow lying now, in steps of 0..=8, for whatever else turns white.
#[derive(Resource, Default, PartialEq)]
pub(super) struct Snow(pub u8);

/// How white a surface is: `lies` is how well snow stays on it.
pub(super) fn whiten(colour: Vec3, snow: u8, lies: f32) -> Vec3 {
    let cover = f32::from(snow) / 8.0;
    let white = smooth(0.0, 1.0, cover * 1.7 * lies - 0.15);
    colour.lerp(srgb(0.90, 0.92, 0.95), white * 0.95)
}

/// What the ground's colour depends on besides the valley.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Default)]
pub(super) struct Look {
    month: u8,
    /// Dryness of the soil in steps, 0..=8.
    dry: u8,
    /// Snow cover in steps, 0..=8.
    snow: u8,
}

/// Grid lines along one axis, with the village at `centre`.
fn lines(centre: f32) -> Vec<f32> {
    let marks = [
        0.0,
        centre - MIDDLE_M,
        centre - NEAR_M,
        centre + NEAR_M,
        centre + MIDDLE_M,
        SIZE_M,
    ]
    .map(|m| m.clamp(0.0, SIZE_M));
    let cells = [2, 1, 0, 1, 2].map(|k| CELLS_M[k]);
    let mut out = vec![0.0];
    for (ends, cell) in marks.windows(2).zip(cells) {
        let steps = ((ends[1] - ends[0]) / cell).ceil() as usize;
        out.extend((1..=steps).map(|i| ends[0] + (ends[1] - ends[0]) * i as f32 / steps as f32));
    }
    out
}

fn base(valley: &Valley, p: [f32; 2], slope: f32, river_m: f32) -> Base {
    let (_, rock_share) = cover_shares(valley, p);
    let forest = woodland(valley, p);
    let (broad, patch, fine) = (noise(p, 1_700.0, 1), noise(p, 340.0, 2), noise(p, 70.0, 3));

    let mut colour = srgb(0.29, 0.42, 0.21).lerp(srgb(0.42, 0.49, 0.26), smooth(-0.5, 0.6, broad));
    colour = colour.lerp(srgb(0.54, 0.49, 0.30), 0.6 * smooth(0.15, 0.75, patch));
    colour = colour.lerp(srgb(0.22, 0.36, 0.18), 0.7 * smooth(0.2, 0.8, -patch));

    // Lush along the water.
    let damp = 1.0 - smooth(60.0, 330.0, river_m + 70.0 * patch);
    colour = colour.lerp(srgb(0.21, 0.38, 0.20), 0.8 * damp);

    // Mottled like crowns and clearings, so that far woods do not read as lakes.
    let mottle = noise(p, 140.0, 4) + 0.5 * noise(p, 420.0, 5);
    let canopy = srgb(0.15, 0.23, 0.07).lerp(srgb(0.30, 0.36, 0.11), smooth(-0.5, 0.6, mottle));
    let height = valley.height_at(p) - valley.height_at(valley.square);
    // Relief reads from afar: the hills deepen in colour above the floor.
    let hills = smooth(40.0, 420.0, height + 70.0 * broad);
    colour = colour.lerp(srgb(0.29, 0.35, 0.18), 0.8 * hills);
    colour = colour.lerp(canopy, forest);
    colour *= 1.0 - 0.3 * smooth(0.025, 0.2, slope);
    let rocky = smooth(0.35, 0.65, rock_share + 0.3 * fine).max(smooth(0.40, 0.65, slope));
    let stone = srgb(0.42, 0.36, 0.29).lerp(
        srgb(0.54, 0.50, 0.45),
        smooth(500.0, 1_100.0, height + 150.0 * patch),
    );
    colour = colour.lerp(stone, rocky);
    // Higher pasture is thinner and browner.
    let high = smooth(330.0, 750.0, height + 120.0 * broad) * (1.0 - forest) * (1.0 - rocky);
    colour = colour.lerp(srgb(0.52, 0.48, 0.28), 0.6 * high);

    colour *= 1.0 + 0.16 * fine + 0.12 * noise(p, 190.0, 6) + 0.06 * broad;
    Base {
        colour,
        grass: (1.0 - rocky) * (1.0 - 0.6 * forest),
        snow: (1.0 - 0.45 * forest) * (1.0 - 0.6 * smooth(0.45, 0.8, slope)) + 0.15 * fine,
    }
}

/// Coarse distance to the river for each point of a column of the grid.
struct RiverRows<'a> {
    near: Vec<&'a [f32; 2]>,
}

impl<'a> RiverRows<'a> {
    const REACH_M: f32 = 500.0;

    fn around(valley: &'a Valley, x: f32) -> Self {
        let near = valley
            .river
            .iter()
            .filter(|p| (p[0] - x).abs() < Self::REACH_M)
            .collect();
        Self { near }
    }

    fn distance(&self, p: [f32; 2]) -> f32 {
        self.near
            .iter()
            .map(|r| apart(**r, p))
            .fold(Self::REACH_M, f32::min)
    }
}

fn normal(valley: &Valley, p: [f32; 2], step: f32) -> Vec3 {
    let h = |dx: f32, dy: f32| valley.height_at([p[0] + dx, p[1] + dy]);
    let east = (h(step, 0.0) - h(-step, 0.0)) / (2.0 * step);
    let north = (h(0.0, step) - h(0.0, -step)) / (2.0 * step);
    Vec3::new(-east, 1.0, north).normalize()
}

fn chunk(valley: &Valley, xs: &[f32], ys: &[f32]) -> (Mesh, Vec<Base>) {
    let mut mesh = Builder::default();
    let mut bases = Vec::with_capacity(xs.len() * ys.len());
    let columns: Vec<_> = xs.iter().map(|&x| RiverRows::around(valley, x)).collect();
    for &y in ys {
        for (column, &x) in columns.iter().zip(xs) {
            let p = [x, y];
            let near =
                (x - valley.square[0]).abs() <= NEAR_M && (y - valley.square[1]).abs() <= NEAR_M;
            let n = normal(valley, p, if near { CELLS_M[0] } else { CELLS_M[1] });
            let slope = (n.x.hypot(n.z)) / n.y;
            let base = base(valley, p, slope, column.distance(p));
            mesh.vertex(space::ground(valley, p), n, base.colour);
            bases.push(base);
        }
    }
    let wide = xs.len() as u32;
    for j in 0..ys.len() as u32 - 1 {
        for i in 0..wide - 1 {
            let a = j * wide + i;
            mesh.quad([a, a + 1, a + wide + 1, a + wide]);
        }
    }
    (mesh.build(), bases)
}

/// Walls below the four edges, so the map is a solid block and not a sheet.
fn skirt(valley: &Valley, xs: &[f32], ys: &[f32]) -> Mesh {
    let south = xs.iter().map(|&x| [x, 0.0]);
    let east = ys.iter().map(|&y| [SIZE_M, y]);
    let north = xs.iter().rev().map(|&x| [x, SIZE_M]);
    let west = ys.iter().rev().map(|&y| [0.0, y]);
    let rim: Vec<_> = south.chain(east).chain(north).chain(west).collect();
    let mut mesh = Builder::default();
    let soil = srgb(0.30, 0.25, 0.19);
    for pair in rim.windows(2) {
        let [a, b] = [pair[0], pair[1]].map(|p| space::ground(valley, p));
        if a.distance_squared(b) > 1.0 {
            let down = Vec3::Y * SKIRT_M;
            mesh.face([a - down, b - down, b, a], soil);
        }
    }
    mesh.build()
}

pub(super) fn spawn(
    timeline: Res<Timeline>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let valley = timeline.valley();
    let material = materials.add(matte());
    let (xs, ys) = (lines(valley.square[0]), lines(valley.square[1]));
    for j in (0..ys.len() - 1).step_by(CHUNK) {
        for i in (0..xs.len() - 1).step_by(CHUNK) {
            let (mesh, bases) = chunk(
                valley,
                &xs[i..(i + CHUNK + 1).min(xs.len())],
                &ys[j..(j + CHUNK + 1).min(ys.len())],
            );
            commands.spawn((
                Chunk {
                    bases,
                    shown: Look::default(),
                },
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(material.clone()),
            ));
        }
    }
    commands.spawn((
        Mesh3d(meshes.add(skirt(valley, &xs, &ys))),
        MeshMaterial3d(material),
    ));
}

/// How grass changes through the year: a multiplier on the summer colour.
fn month_tint(month: u8) -> Vec3 {
    let tint = |r, g, b| Vec3::new(r, g, b);
    match month {
        1 | 2 => tint(1.12, 0.80, 1.05),
        3 => tint(1.10, 0.88, 0.95),
        4 => tint(0.98, 1.02, 0.80),
        5 => tint(0.88, 1.10, 0.85),
        6 => tint(0.92, 1.05, 0.90),
        7 => tint(1.04, 1.00, 0.95),
        8 => tint(1.14, 1.00, 0.90),
        9 => tint(1.16, 0.96, 0.85),
        10 => tint(1.38, 0.85, 0.72),
        11 => tint(1.25, 0.82, 0.90),
        _ => tint(1.14, 0.79, 1.0),
    }
}

/// Snow cover the weather calls for, 0..=8. The sim has no snow of its own.
fn snow_wanted(date: Date, temperature_c: f64) -> u8 {
    let winter = !(4..=10).contains(&date.month);
    if !winter || temperature_c > 0.5 {
        return 0;
    }
    (2.0 - temperature_c * 1.5).clamp(0.0, 8.0) as u8
}

fn paint(base: Base, look: Look) -> Vec3 {
    let tinted = base.colour * Vec3::ONE.lerp(month_tint(look.month), base.grass);
    let dry = f32::from(look.dry) / 8.0;
    let parched = tinted.lerp(srgb(0.62, 0.52, 0.28), 0.55 * dry * base.grass);
    whiten(parched, look.snow, base.snow)
}

pub(super) fn follow(timeline: Res<Timeline>, mut shown: ResMut<Look>, mut lying: ResMut<Snow>) {
    let world = timeline.world();
    let date = timeline.date();
    let wanted = snow_wanted(date, world.weather.temperature_c);
    // Snow builds and melts over a few days; a first look takes it as found.
    let snow = if shown.month == 0 {
        wanted
    } else {
        wanted.clamp(shown.snow.saturating_sub(2), shown.snow + 3)
    };
    let soil = world.hydrology.soil_permille as f32;
    let look = Look {
        month: date.month,
        dry: (8.0 * (1.0 - smooth(130.0, 450.0, soil))).round() as u8,
        snow,
    };
    shown.set_if_neq(look);
    lying.set_if_neq(Snow(snow));
}

/// Paint the meshes that do not have the wanted look yet, a few per frame so
/// that a new day costs no visible pause. The first time all at once.
pub(super) fn repaint(
    look: Res<Look>,
    mut chunks: Query<(&mut Chunk, &Mesh3d)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let mut left = PER_FRAME;
    for (mut chunk, mesh) in &mut chunks {
        if chunk.shown == *look {
            continue;
        }
        if chunk.shown.month != 0 {
            if left == 0 {
                break;
            }
            left -= 1;
        }
        chunk.shown = *look;
        let Some(mut mesh) = meshes.get_mut(&mesh.0) else {
            continue;
        };
        if let Some(VertexAttributeValues::Float32x4(colours)) =
            mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR)
        {
            for (colour, base) in colours.iter_mut().zip(&chunk.bases) {
                *colour = paint(*base, *look).extend(1.0).to_array();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kepler_sim::clock::DAY;

    #[test]
    fn grid_lines_cover_the_map_and_are_fine_at_the_village() {
        for centre in [6_000.0, 32_000.0, 58_000.0] {
            let lines = lines(centre);
            assert_eq!(lines[0], 0.0);
            assert_eq!(*lines.last().unwrap(), SIZE_M);
            assert!(lines.windows(2).all(|w| {
                let gap = w[1] - w[0];
                let near = (w[0] - centre).abs() < NEAR_M - 1.0;
                gap > 0.0 && gap <= if near { CELLS_M[0] } else { CELLS_M[2] } + 0.1
            }));
        }
    }

    #[test]
    fn it_snows_only_when_freezing_in_winter() {
        let january = Date::at(0);
        assert_eq!(snow_wanted(january, 4.0), 0);
        assert!(snow_wanted(january, -3.0) > snow_wanted(january, 0.0));
        let july = Date::at(6 * kepler_sim::clock::MONTH);
        assert_eq!(snow_wanted(july, -3.0), 0);
    }

    #[test]
    fn a_new_look_spreads_over_frames_and_reaches_every_mesh() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, crate::terrain::TerrainPlugin))
            .insert_resource(Timeline::of(crate::bridge::world_at(
                7,
                0,
                [6, 30],
                7,
                false,
            )))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>();
        app.update();
        let stale = |app: &mut App| {
            let look = *app.world().resource::<Look>();
            let world = app.world_mut();
            let mut chunks = world.query::<&Chunk>();
            chunks.iter(world).filter(|c| c.shown != look).count()
        };
        assert_eq!(stale(&mut app), 0, "all painted at the start");
        app.world_mut().resource_mut::<Timeline>().skip(DAY);
        app.update();
        let mut left = stale(&mut app);
        assert!(left > PER_FRAME, "a new month repaints everything");
        while left > 0 {
            app.update();
            let now = stale(&mut app);
            assert_eq!(left - now, left.min(PER_FRAME));
            left = now;
        }
    }
}
