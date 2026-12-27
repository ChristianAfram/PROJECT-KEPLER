//! The heightmap as one rectilinear grid: fine near the village, coarse far off.
//! Being one grid, there are no seams between the levels of detail. It carries
//! what each point is made of; `scans/land.wesl` draws it from that.
//!
//! In a land where nothing grows far from the river, the first weight is not
//! forest floor but how bare the point is, and rock is what rises above the
//! village's floor.

use bevy::prelude::*;
use kepler_sim::World;
use kepler_sim::clock::Date;
use kepler_sim::ledger::Water;
use kepler_sim::valley::{SIZE_M, Valley};

use super::{Builder, apart, cover_shares, matte, noise, smooth, srgb, woodland};
use crate::bridge::{Phase, Timeline, day_passed};
use crate::made::Made;
use crate::moving::{ArriveSet, Leave, OfLand, Visited, forget, on_arrival};
use crate::quality::{Quality, Setting};
use crate::scans::biome::Biome;
use crate::scans::{Built, Land, Scans, Season, land_weights};
use crate::space;

/// Within this of the village along either axis the cells are finest, metres.
pub(super) const NEAR_M: f32 = 4_500.0;
const MIDDLE_M: f32 = 14_000.0;
/// Cell sizes for the near, middle and far ground, metres.
pub(super) const CELLS_M: [f32; 3] = [30.0, 110.0, 160.0];
/// Cells per side of one mesh, so that what is out of view is not drawn.
const CHUNK: usize = 64;
/// Half the width of the ragged edge of the watered ground, metres, and how
/// far above the village's floor bare hills begin.
const EDGE_M: f32 = 14.0;
const HILL_M: (f32, f32) = (45.0, 110.0);
/// How far the walls at the edge of the map reach down, metres.
const SKIRT_M: f32 = 600.0;
/// Between these distances from the village the ground of the far woods rises to
/// the height of their crowns, give or take, metres.
const CANOPY_GEOM_M: (f32, f32) = (5_200.0, 6_400.0);
const CANOPY_M: f32 = 14.0;
const CANOPY_RAGGED_M: f32 = 9.0;

/// The snow lying now, in steps of 0..=8, for whatever else turns white.
#[derive(Resource, Default, PartialEq)]
pub(super) struct Snow(pub u8);

/// What the ground's colour depends on besides the valley.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct Look {
    pub(super) month: u8,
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

/// Where no tree is planted any more the woods are still as high as trees: how
/// far the ground is lifted there, so that a wooded ridge has a ragged crest and
/// one wood stands before another. Nothing stands on this ground.
fn far_canopy(p: [f32; 2], out_m: f32, woods: f32) -> f32 {
    let far = smooth(CANOPY_GEOM_M.0, CANOPY_GEOM_M.1, out_m);
    let thick = smooth(0.45, 0.85, woods + 0.25 * noise(p, 190.0, 8));
    far * thick * (CANOPY_M + CANOPY_RAGGED_M * noise(p, 75.0, 9))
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

/// What a point is made of where the land is bare beyond `green_m` of the river.
fn bare_weights(valley: &Valley, p: [f32; 2], slope: f32, river_m: f32, green_m: f32) -> [f32; 4] {
    let edge = river_m + 45.0 * noise(p, 260.0, 4) + 16.0 * noise(p, 55.0, 5);
    let bare = smooth(green_m - EDGE_M, green_m + EDGE_M, edge);
    let rise = valley.height_at(p) - valley.height_at(valley.square) + 14.0 * noise(p, 210.0, 6);
    let rock = smooth(0.09, 0.2, slope).max(smooth(HILL_M.0, HILL_M.1, rise)) * bare;
    let damp = 1.0 - smooth(20.0, 75.0, river_m + 12.0 * noise(p, 340.0, 2));
    land_weights(bare, rock, damp, 0.0)
}

fn of_what(valley: &Valley, p: [f32; 2], normal: Vec3, column: &RiverRows) -> [f32; 4] {
    let slope = normal.x.hypot(normal.z) / normal.y;
    let river_m = column.distance(p);
    match valley.homeland.profile().terrain.green_half {
        Some(green) => bare_weights(valley, p, slope, river_m, green),
        None => weights(valley, p, slope, river_m),
    }
}

/// What a point is made of and how it leans, see [`land_weights`].
pub(super) fn made_of(valley: &Valley, p: [f32; 2], column: &RiverRows) -> ([f32; 4], Vec3) {
    let n = normal(valley, p, CELLS_M[0]);
    (of_what(valley, p, n, column), n)
}

/// Coarse distance to the river for each point of a column of the grid.
pub(super) struct RiverRows<'a> {
    near: Vec<&'a [f32; 2]>,
    /// Farther than this, the river is just far.
    reach: f32,
}

impl<'a> RiverRows<'a> {
    const REACH_M: f32 = 500.0;

    pub fn around(valley: &'a Valley, x: f32) -> Self {
        let green = valley.homeland.profile().terrain.green_half;
        let reach = green.map_or(Self::REACH_M, |half| half + Self::REACH_M);
        let near = valley
            .river
            .iter()
            .filter(|p| (p[0] - x).abs() < reach)
            .collect();
        Self { near, reach }
    }

    fn distance(&self, p: [f32; 2]) -> f32 {
        self.near
            .iter()
            .map(|r| apart(**r, p))
            .fold(self.reach, f32::min)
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
            let made_of = of_what(valley, p, n, column);
            let mut at = space::ground(valley, p);
            if valley.homeland.profile().terrain.green_half.is_none() {
                at.y += far_canopy(p, apart(p, valley.square), made_of[0]);
            }
            mesh.weighted(at, n, made_of);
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

/// The ground of a land in pieces, and last its rim.
pub(crate) fn hills(valley: &Valley) -> Vec<Mesh> {
    let mut out = Vec::new();
    let (xs, ys) = (lines(valley.square[0]), lines(valley.square[1]));
    for j in (0..ys.len() - 1).step_by(CHUNK) {
        for i in (0..xs.len() - 1).step_by(CHUNK) {
            out.push(chunk(
                valley,
                &xs[i..(i + CHUNK + 1).min(xs.len())],
                &ys[j..(j + CHUNK + 1).min(ys.len())],
            ));
        }
    }
    out.push(skirt(valley, &xs, &ys));
    out
}

pub(super) fn spawn(
    timeline: Res<Timeline>,
    scans: Res<Scans>,
    made: Option<ResMut<Made>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let made = made.and_then(|mut m| m.hills.take());
    let mut hills = made.unwrap_or_else(|| hills(timeline.valley()));
    let Some(rim) = hills.pop() else { return };
    for mesh in hills {
        commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(scans.land.clone()),
            OfLand::of(&timeline),
        ));
    }
    commands.spawn((
        Mesh3d(meshes.add(rim)),
        MeshMaterial3d(materials.add(matte())),
        OfLand::of(&timeline),
    ));
}

impl Look {
    /// As the sim has it now, whatever lay here before.
    pub fn of(world: &World) -> Self {
        let date = Date::at(world.tick);
        let biome = Biome::of(world.homeland);
        let snow = if world.homeland.profile().waters.snow_lies {
            snow_of_pack(world.water.balance(Water::Snowpack))
        } else {
            snow_wanted(biome, date, world.weather.temperature_c)
        };
        let parched = match biome.dry_by_river {
            Some((dry, moist)) => smooth(dry, moist, super::river::level_of(world) as f32),
            None => smooth(130.0, 450.0, world.hydrology.soil_permille as f32),
        };
        Self {
            month: date.month,
            dry: (8.0 * (1.0 - parched)).round() as u8,
            snow,
        }
    }

    /// The green of the month, and dryness and snow as shares of 1.
    pub fn shares(&self, biome: &Biome) -> (Vec3, f32, f32) {
        let [dry, snow] = [self.dry, self.snow].map(|v| f32::from(v) / 8.0);
        (biome.tint(self.month), dry, snow)
    }
}

/// Snow that hides the ground entirely, as millimetres of water: about 20 cm.
const COVERED_MM: f64 = 20.0;

/// The sim's snowpack as a look, 0..=8. One pack stands for the whole land, so
/// it lies the same in the village and on the heights.
fn snow_of_pack(pack_um: i64) -> u8 {
    let mm = pack_um as f64 / 1000.0;
    if mm < 1.0 {
        return 0;
    }
    (8.0 * (mm / COVERED_MM).sqrt()).round().clamp(1.0, 8.0) as u8
}

/// Snow cover the weather calls for, 0..=8, in a land where the sim keeps none.
fn snow_wanted(biome: &Biome, date: Date, temperature_c: f64) -> u8 {
    let Some((first, last)) = biome.snowless else {
        return 0;
    };
    if (first..=last).contains(&date.month) || temperature_c > 0.5 {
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
    mut last: Local<Visited<Option<(i64, u8)>>>,
) {
    let world = timeline.world();
    let mut look = Look::of(world);
    if !world.homeland.profile().waters.snow_lies {
        let day = world.tick.div_euclid(kepler_sim::clock::DAY);
        let last = last.of(&timeline);
        look.snow = lying(*last, day, look.snow);
        *last = Some((day, look.snow));
    }
    shown.set_if_neq(look);
    snow_lies.set_if_neq(Snow(look.snow));
}

/// Hand the look to the scanned materials.
pub(super) fn dress(
    look: Res<Look>,
    timeline: Res<Timeline>,
    setting: Res<Setting>,
    scans: Res<Scans>,
    mut lands: ResMut<Assets<Land>>,
    mut builts: ResMut<Assets<Built>>,
) {
    let season = Season {
        tint: Biome::of(timeline.world().homeland).tint(look.month),
        dry: f32::from(look.dry) / 8.0,
        snow: f32::from(look.snow) / 8.0,
        wet: wetness(timeline.world().weather.rain_um_h as f32),
        plain: f32::from(setting.level() == Quality::Low),
        leafless: super::forest::leafless(timeline.world().homeland, look.month),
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
    on_arrival(app, spawn.in_set(ArriveSet::Build));
    app.init_resource::<Snow>()
        .init_resource::<Look>()
        .add_systems(Leave, (forget::<Look>, forget::<Snow>))
        .add_systems(
            Update,
            (follow.run_if(day_passed), dress)
                .chain()
                .in_set(Phase::Show),
        );
}

/// How wet the ground and roofs look. Any rain at all soaks the face of
/// things; a downpour only fills what is left.
fn wetness(rain_um_h: f32) -> f32 {
    if rain_um_h > 0.0 {
        0.65 + 0.35 * smooth(0.0, 1_500.0, rain_um_h)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_far_woods_stand_above_the_ground() {
        for p in [[10.0, 20.0], [900.0, 4_000.0], [31_000.0, 12_000.0]] {
            assert_eq!(far_canopy(p, 3_000.0, 1.0), 0.0);
            assert_eq!(far_canopy(p, 9_000.0, 0.0), 0.0);
            let high = far_canopy(p, 9_000.0, 1.0);
            assert!((4.0..=24.0).contains(&high), "{high}");
        }
    }
    use kepler_sim::Homeland;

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
        let valley = Biome::of(Homeland::Valley);
        let january = Date::at(0);
        assert_eq!(snow_wanted(valley, january, 4.0), 0);
        assert!(snow_wanted(valley, january, -3.0) > snow_wanted(valley, january, 0.0));
        let july = Date::at(6 * kepler_sim::clock::MONTH);
        assert_eq!(snow_wanted(valley, july, -3.0), 0);
    }

    #[test]
    fn where_the_sim_keeps_a_snowpack_that_is_what_lies() {
        assert_eq!(snow_of_pack(900), 0);
        assert_eq!(snow_of_pack(1_100), 2);
        assert_eq!(snow_of_pack(20_000), 8);
        assert_eq!(snow_of_pack(400_000), 8);
        let desert = Biome::of(Homeland::Desert);
        assert_eq!(snow_wanted(desert, Date::at(0), -5.0), 0);
    }

    #[test]
    fn the_watered_ground_ends_at_the_edge_of_the_green() {
        let valley = Valley::generate_in(Homeland::Desert, 7);
        let at = valley.square;
        assert_eq!(bare_weights(&valley, at, 0.0, 700.0, 950.0)[0], 0.0);
        assert_eq!(bare_weights(&valley, at, 0.0, 1_200.0, 950.0)[0], 1.0);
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
            .init_resource::<Setting>()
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
            assert_eq!(season.tint, Biome::of(Homeland::Valley).tint(1));
        }
    }

    #[test]
    fn any_rain_wets_the_ground_and_more_rain_no_less() {
        assert_eq!(wetness(0.0), 0.0);
        assert!(wetness(1.0) >= 0.65);
        assert!(wetness(400.0) <= wetness(900.0));
        assert_eq!(wetness(5_000.0), 1.0);
    }
}
