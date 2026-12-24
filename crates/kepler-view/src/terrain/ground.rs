//! The heightmap as one rectilinear grid: fine near the village, coarse far off.
//! Being one grid, there are no seams between the levels of detail. It carries
//! what each point is made of; `scans/land.wesl` draws it from that.

use bevy::prelude::*;
use kepler_sim::clock::Date;
use kepler_sim::valley::{SIZE_M, Valley};

use super::{Builder, apart, cover_shares, matte, noise, smooth, srgb, woodland};
use crate::bridge::{Phase, Timeline, day_passed};
use crate::scans::{Built, Land, Scans, Season, land_weights};
use crate::space;

/// Within this of the village along either axis the cells are finest, metres.
pub(super) const NEAR_M: f32 = 4_500.0;
const MIDDLE_M: f32 = 14_000.0;
/// Cell sizes for the near, middle and far ground, metres.
pub(super) const CELLS_M: [f32; 3] = [30.0, 110.0, 160.0];
/// Cells per side of one mesh, so that what is out of view is not drawn.
const CHUNK: usize = 64;
/// How far the walls at the edge of the map reach down, metres.
const SKIRT_M: f32 = 600.0;

/// The snow lying now, in steps of 0..=8, for whatever else turns white.
#[derive(Resource, Default, PartialEq)]
pub(super) struct Snow(pub u8);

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

/// What a point is made of, as the shader wants it.
fn weights(valley: &Valley, p: [f32; 2], slope: f32, river_m: f32) -> [f32; 4] {
    let (_, rock_share) = cover_shares(valley, p);
    let forest = woodland(valley, p);
    let (patch, fine) = (noise(p, 340.0, 2), noise(p, 70.0, 3));
    let damp = 1.0 - smooth(20.0, 75.0, river_m + 12.0 * patch);
    let rock = smooth(0.35, 0.65, rock_share + 0.3 * fine).max(smooth(0.40, 0.65, slope));
    let snow = (1.0 - 0.45 * forest) * (1.0 - 0.6 * smooth(0.45, 0.8, slope)) + 0.15 * fine;
    land_weights(forest, rock, damp, snow.clamp(0.0, 1.0))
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

pub(super) fn normal(valley: &Valley, p: [f32; 2], step: f32) -> Vec3 {
    let h = |dx: f32, dy: f32| valley.height_at([p[0] + dx, p[1] + dy]);
    let east = (h(step, 0.0) - h(-step, 0.0)) / (2.0 * step);
    let north = (h(0.0, step) - h(0.0, -step)) / (2.0 * step);
    Vec3::new(-east, 1.0, north).normalize()
}

fn chunk(valley: &Valley, xs: &[f32], ys: &[f32]) -> Mesh {
    let mut mesh = Builder::default();
    let columns: Vec<_> = xs.iter().map(|&x| RiverRows::around(valley, x)).collect();
    for &y in ys {
        for (column, &x) in columns.iter().zip(xs) {
            let p = [x, y];
            let near =
                (x - valley.square[0]).abs() <= NEAR_M && (y - valley.square[1]).abs() <= NEAR_M;
            let n = normal(valley, p, if near { CELLS_M[0] } else { CELLS_M[1] });
            let slope = (n.x.hypot(n.z)) / n.y;
            mesh.weighted(
                space::ground(valley, p),
                n,
                weights(valley, p, slope, column.distance(p)),
            );
        }
    }
    let wide = xs.len() as u32;
    for j in 0..ys.len() as u32 - 1 {
        for i in 0..wide - 1 {
            let a = j * wide + i;
            mesh.quad([a, a + 1, a + wide + 1, a + wide]);
        }
    }
    mesh.build()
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
    scans: Res<Scans>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let valley = timeline.valley();
    let (xs, ys) = (lines(valley.square[0]), lines(valley.square[1]));
    for j in (0..ys.len() - 1).step_by(CHUNK) {
        for i in (0..xs.len() - 1).step_by(CHUNK) {
            let mesh = chunk(
                valley,
                &xs[i..(i + CHUNK + 1).min(xs.len())],
                &ys[j..(j + CHUNK + 1).min(ys.len())],
            );
            commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(scans.land.clone())));
        }
    }
    commands.spawn((
        Mesh3d(meshes.add(skirt(valley, &xs, &ys))),
        MeshMaterial3d(materials.add(matte())),
    ));
}

/// How grass changes through the year: a multiplier on the summer meadow of
/// the ground's and the fields' shaders.
fn month_tint(month: u8) -> Vec3 {
    let tint = |r, g, b| Vec3::new(r, g, b);
    match month {
        1 | 2 => tint(1.15, 0.90, 1.20),
        3 => tint(1.15, 0.98, 1.05),
        4 => tint(1.05, 1.10, 0.90),
        5 => tint(0.92, 1.12, 0.92),
        6 => tint(1.0, 1.04, 0.95),
        7 => tint(1.14, 1.02, 0.95),
        8 => tint(1.20, 1.00, 0.95),
        9 => tint(1.22, 0.98, 0.90),
        10 => tint(1.30, 0.93, 0.90),
        11 => tint(1.28, 0.91, 1.05),
        _ => tint(1.18, 0.89, 1.20),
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

/// Snow builds and melts over a few days, so what lies depends on how many days
/// ago the last look was. The first look takes it as found.
fn lying(last: Option<(i64, u8)>, day: i64, wanted: u8) -> u8 {
    let Some((then, snow)) = last else {
        return wanted;
    };
    let days = (day - then).clamp(0, 8) as u8;
    wanted.clamp(snow.saturating_sub(2 * days), snow + 3 * days)
}

pub(super) fn follow(
    timeline: Res<Timeline>,
    mut shown: ResMut<Look>,
    mut snow_lies: ResMut<Snow>,
    mut last: Local<Option<(i64, u8)>>,
) {
    let world = timeline.world();
    let date = timeline.date();
    let wanted = snow_wanted(date, world.weather.temperature_c);
    let day = world.tick.div_euclid(kepler_sim::clock::DAY);
    let snow = lying(*last, day, wanted);
    *last = Some((day, snow));
    let soil = world.hydrology.soil_permille as f32;
    let look = Look {
        month: date.month,
        dry: (8.0 * (1.0 - smooth(130.0, 450.0, soil))).round() as u8,
        snow,
    };
    shown.set_if_neq(look);
    snow_lies.set_if_neq(Snow(snow));
}

/// Hand the look to the scanned materials.
pub(super) fn dress(
    look: Res<Look>,
    timeline: Res<Timeline>,
    scans: Res<Scans>,
    mut lands: ResMut<Assets<Land>>,
    mut builts: ResMut<Assets<Built>>,
) {
    let season = Season {
        tint: month_tint(look.month),
        dry: f32::from(look.dry) / 8.0,
        snow: f32::from(look.snow) / 8.0,
        wet: smooth(0.0, 1_500.0, timeline.world().weather.rain_um_h as f32),
    };
    if lands
        .get(&scans.land)
        .is_none_or(|land| land.extension.season == season)
    {
        return;
    }
    if let Some(mut land) = lands.get_mut(&scans.land) {
        land.extension.season = season;
    }
    if let Some(mut built) = builts.get_mut(&scans.built) {
        built.extension.season = season;
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Snow>()
        .init_resource::<Look>()
        .add_systems(Startup, spawn)
        .add_systems(
            Update,
            (follow.run_if(day_passed), dress)
                .chain()
                .in_set(Phase::Show),
        );
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn snow_melts_over_days_but_not_after_a_skip() {
        assert_eq!(lying(None, 10, 8), 8);
        assert_eq!(lying(Some((10, 8)), 10, 0), 8);
        assert_eq!(lying(Some((10, 8)), 11, 0), 6);
        assert_eq!(lying(Some((10, 0)), 11, 8), 3);
        // A month on, or back in another branch of time.
        assert_eq!(lying(Some((10, 8)), 40, 0), 0);
        assert_eq!(lying(Some((10, 0)), 40, 8), 8);
    }

    #[test]
    fn a_new_look_reaches_the_materials() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<bevy::shader::Shader>()
            .add_plugins(crate::scans::ScansPlugin)
            .init_resource::<Look>()
            .add_systems(Update, dress);
        crate::bridge::install(&mut app, kepler_sim::Sim::new(1), 0);
        app.update();
        let look = Look {
            month: 1,
            dry: 4,
            snow: 8,
        };
        app.insert_resource(look);
        app.update();
        let world = app.world();
        let scans = world.resource::<Scans>();
        let land = world.resource::<Assets<Land>>().get(&scans.land).unwrap();
        let built = world.resource::<Assets<Built>>().get(&scans.built).unwrap();
        for season in [land.extension.season, built.extension.season] {
            assert_eq!((season.snow, season.dry), (1.0, 0.5));
            assert_eq!(season.tint, month_tint(1));
        }
    }
}
