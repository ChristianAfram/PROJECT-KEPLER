//! Warmth, wind and rain by season. Winds blow in belts; the air they carry
//! drinks from the sea and rains itself dry, most of all where it must climb.
//!
//! Seasons are those of the calendar, spring first: in the south "summer" is
//! the cold one.
//!
//! `approximate`: a season is one steady state, without storms or sea currents,
//! and the belts lie where Earth's do although this planet is smaller.

use super::grain::{Grain, Queue, curve, smooth};
use super::sphere::{Dir, Sphere, add, compass, dot, lat_lon, scale, sub, unit};

/// Mean warmth of the year at sea level by latitude, degrees C.
const BY_LATITUDE: [(f64, f64); 10] = [
    (0.0, 26.5),
    (10.0, 26.0),
    (20.0, 24.5),
    (30.0, 20.0),
    (40.0, 13.5),
    (50.0, 7.0),
    (60.0, 0.0),
    (70.0, -8.0),
    (80.0, -16.0),
    (90.0, -21.0),
];
/// Half the span between summer and winter, far from the sea.
const SWING: [(f64, f64); 5] = [
    (0.0, 1.0),
    (15.0, 3.5),
    (35.0, 11.0),
    (60.0, 17.0),
    (90.0, 20.0),
];
/// Colder by this for every metre of height.
pub(super) const PER_METRE: f64 = 0.0055;
/// Degrees by which a strong wind from the south warms the north.
const CARRIED: f64 = 5.0;
/// Degrees of latitude by which the belts follow the sun, spring first.
const SUN: [f64; 4] = [0.0, 7.0, 0.0, -7.0];
/// Rounds until the air's water has reached the heart of every continent.
const ROUNDS: usize = 45;
/// Rain of a year where air that holds one unit of water loses all of it, mm.
const RAIN_MM: f64 = 120_000.0;

pub struct Climate {
    /// Mean of the season, degrees C.
    pub warmth: Vec<[f64; 4]>,
    /// Millimetres in the season.
    pub rain: Vec<[f64; 4]>,
    /// Where the wind blows to, in the ground's plane; 1 is a strong wind.
    pub wind: Vec<[Dir; 4]>,
    /// Kilometres to the nearest sea; 0 in it.
    pub from_sea_km: Vec<f64>,
}

pub fn build(sphere: &Sphere, seed: u64, height: &[f64], sea: &[bool]) -> Climate {
    let from_sea_km = from_sea(sphere, sea);
    let gusts = Grain::new(seed, "planet-winds");
    let inland = pull(sphere, sea);
    let wind: Vec<[Dir; 4]> = sphere
        .cells()
        .map(|c| [0, 1, 2, 3].map(|s| blow(sphere.centre(c), s, &gusts, inland[c.index()])))
        .collect();
    let warmth = warmth(sphere, height, &from_sea_km, &wind);
    let fallen =
        [0, 1, 2, 3].map(|season| rains(sphere, season, height, sea, &warmth, &wind, &gusts));
    let rain = (0..sphere.len())
        .map(|i| [0, 1, 2, 3].map(|season: usize| fallen[season][i]))
        .collect();
    Climate {
        warmth,
        rain,
        wind,
        from_sea_km,
    }
}

fn from_sea(sphere: &Sphere, sea: &[bool]) -> Vec<f64> {
    let mut away: Vec<f64> = sea
        .iter()
        .map(|s| if *s { 0.0 } else { f64::MAX })
        .collect();
    let mut queue = Queue::default();
    for i in (0..sea.len()).filter(|i| sea[*i]) {
        queue.push(0.0, i);
    }
    while let Some((far, i)) = queue.pop() {
        if far > away[i] {
            continue;
        }
        let c = super::sphere::CellId(i as u32);
        for m in sphere.neighbours(c) {
            let next = far + sphere.distance_km(c, *m);
            if next < away[m.index()] {
                away[m.index()] = next;
                queue.push(next, m.index());
            }
        }
    }
    away
}

fn warmth(
    sphere: &Sphere,
    height: &[f64],
    from_sea_km: &[f64],
    wind: &[[Dir; 4]],
) -> Vec<[f64; 4]> {
    let one = |c: super::sphere::CellId| {
        let i = c.index();
        let lat = lat_lon(sphere.centre(c)).0;
        let inland = 1.0 - (-from_sea_km[i] / 260.0).exp();
        let mild = 3.0 * (1.0 - inland) * smooth(38.0, 60.0, lat.abs());
        let year = curve(&BY_LATITUDE, lat.abs()) + mild - PER_METRE * height[i].max(0.0);
        let swing = curve(&SWING, lat.abs()) * (0.38 + 0.62 * inland) * lat.signum();
        // Wind from the equator is warm, wind from the pole is cold.
        let north = compass(sphere.centre(c)).1;
        let far = CARRIED * smooth(8.0, 45.0, lat.abs()) * lat.signum();
        let brings = wind[i].map(|w| far * dot(w, north));
        [
            year + brings[0],
            year + swing + brings[1],
            year + brings[2],
            year - swing + brings[3],
        ]
    };
    sphere.cells().map(one).collect()
}

/// Towards the heart of the nearest great land, up to length 1.
fn pull(sphere: &Sphere, sea: &[bool]) -> Vec<Dir> {
    let mut land: Vec<f64> = sea.iter().map(|s| f64::from(u8::from(!s))).collect();
    for _ in 0..12 {
        let before = land.clone();
        for c in sphere.cells() {
            let ring = sphere.neighbours(c);
            let sum: f64 = ring.iter().map(|m| before[m.index()]).sum();
            land[c.index()] = f64::midpoint(before[c.index()], sum / ring.len() as f64);
        }
    }
    let slope = |c: super::sphere::CellId| {
        let here = sphere.centre(c);
        let ring = sphere.neighbours(c).iter();
        let sum = ring.fold([0.0; 3], |s, m| {
            let up = land[m.index()] - land[c.index()];
            add(s, scale(unit(sub(sphere.centre(*m), here)), up))
        });
        let length = dot(sum, sum).sqrt();
        scale(unit(sum), (length * 5.0).min(1.0))
    };
    sphere.cells().map(slope).collect()
}

fn blow(p: Dir, season: usize, gusts: &Grain, inland: Dir) -> Dir {
    let (east, north) = compass(p);
    let lat = lat_lon(p).0;
    let bent = lat - SUN[season] + 7.0 * gusts.rough(p, 1.7, 3);
    let (away, side) = (bent.abs(), bent.signum());
    let half_turn = std::f64::consts::PI;
    let (u, v) = if away < 30.0 {
        let s = (half_turn * away / 30.0).sin();
        (-0.25 - 0.75 * s, -0.55 * s)
    } else if away < 63.0 {
        let s = (half_turn * (away - 30.0) / 33.0).sin();
        (-0.25 + 1.25 * s, 0.35 * s)
    } else {
        let s = (half_turn * (away - 63.0) / 27.0).sin();
        (-0.25 - 0.45 * s, -0.30 * s)
    };
    let steady = add(scale(east, u), scale(north, v * side));
    let stray = gusts.push(add(p, [5.0, 0.0, 0.0]), 2.4, 3);
    let level = sub(stray, scale(p, dot(stray, p)));
    // Warm land draws air in, cold land sends it out.
    let monsoon = 0.45 * SUN[season] / 7.0 * lat.signum() * smooth(4.0, 18.0, lat.abs());
    add(add(steady, scale(level, 0.75)), scale(inland, monsoon))
}

/// How readily the air rains without a mountain: at the sun's belt it rises, in
/// the horse latitudes it sinks.
fn unrest(lat: f64) -> f64 {
    curve(
        &[
            (0.0, 1.35),
            (8.0, 1.10),
            (18.0, 0.42),
            (25.0, 0.20),
            (32.0, 0.36),
            (43.0, 0.66),
            (58.0, 0.70),
            (72.0, 0.45),
            (90.0, 0.30),
        ],
        lat.abs(),
    )
}

/// Water that air can hold, in units of what it holds at 27 degrees.
fn holds(warmth: f64) -> f64 {
    (0.055 * (warmth.min(32.0) - 27.0)).exp()
}

fn rains(
    sphere: &Sphere,
    season: usize,
    height: &[f64],
    sea: &[bool],
    warmth: &[[f64; 4]],
    wind: &[[Dir; 4]],
    gusts: &Grain,
) -> Vec<f64> {
    let n = sphere.len();
    // Where each cell's air comes from, and how far it climbs on the way.
    let mut upwind = vec![[0.0; 6]; n];
    let mut readiness = vec![0.0; n];
    let mut room = vec![0.0; n];
    for c in sphere.cells() {
        let i = c.index();
        let p = sphere.centre(c);
        let ring = sphere.neighbours(c);
        let blows = wind[i][season];
        let mut sum = 0.0;
        for (k, m) in ring.iter().enumerate() {
            let along = dot(unit(sub(p, sphere.centre(*m))), blows).max(0.0);
            upwind[i][k] = along * along;
            sum += upwind[i][k];
        }
        let mut climb = 0.0;
        for (k, m) in ring.iter().enumerate() {
            upwind[i][k] /= sum.max(1e-9);
            climb += upwind[i][k] * (height[i].max(0.0) - height[m.index()].max(0.0));
        }
        let lat = lat_lon(p).0 - SUN[season] + 6.0 * gusts.rough(add(p, [0.0, 8.0, 0.0]), 2.1, 3);
        let calm = unrest(lat);
        readiness[i] = if climb > 0.0 {
            0.020 * calm + 0.055 * climb / 1_000.0
        } else {
            0.020 * calm * (climb / 260.0).exp()
        };
        room[i] = holds(warmth[i][season]);
    }
    let mut water: Vec<f64> = (0..n)
        .map(|i| room[i] * if sea[i] { 0.8 } else { 0.3 })
        .collect();
    let mut rain = vec![0.0; n];
    for _ in 0..ROUNDS {
        for c in sphere.cells() {
            let i = c.index();
            let ring = sphere.neighbours(c).iter().enumerate();
            let came: f64 = ring.map(|(k, m)| upwind[i][k] * water[m.index()]).sum();
            let damp = (came / room[i]).min(1.0);
            let spill = 0.30 * (came - room[i]).max(0.0);
            let falls = (came * readiness[i].min(0.35) * damp * damp.sqrt() + spill).min(came);
            rain[i] = falls;
            // Much of what falls on land goes up again from leaves and wet soil.
            let back = if sea[i] {
                0.13 * (0.88 * room[i] - came).max(0.0)
            } else {
                0.62 * falls
            };
            water[i] = came - falls + back;
        }
    }
    // A cloud rains on more than one cell.
    let spread = |c: super::sphere::CellId| {
        let ring = sphere.neighbours(c);
        let sum: f64 = ring.iter().map(|m| rain[m.index()]).sum();
        let mm = RAIN_MM / 4.0 * (0.5 * rain[c.index()] + 0.5 * sum / ring.len() as f64);
        // No place gets more than about five metres a year.
        1_300.0 * (mm / 1_300.0).tanh()
    };
    sphere.cells().map(spread).collect()
}
