//! The light that comes down out of the sky, worked out on the processor: how
//! bright each part of it is and what the air leaves of the sun. Pure functions.
//!
//! The air is the one Bevy draws the sky with (`ScatteringMedium::earth`), in the
//! same units and with the same approximation of light scattered many times, so
//! that what lights the shade is the sky one sees. Clouds are not part of Bevy's
//! air: they come as an even cover, brighter overhead than at the horizon.

use std::f32::consts::PI;

use bevy::math::Vec3;

const INNER_M: f32 = 6_360_000.0;
const THICK_M: f32 = 100_000.0;
const RAYLEIGH: Vec3 = Vec3::new(5.802e-6, 13.558e-6, 33.1e-6);
const MIE: f32 = 0.444e-6;
const MIE_LOST: f32 = 3.996e-6;
const OZONE: Vec3 = Vec3::new(0.65e-6, 1.881e-6, 0.085e-6);
/// How strongly dust sends light on, against back.
const FORWARD: f32 = 0.8;
const GROUND: f32 = 0.3;
/// Steps along a way through the air: of the eye, and towards the sun.
const STEPS: usize = 20;
const SUN_STEPS: usize = 14;
/// The sky is kept as a table: heights, and turns away from the sun.
const ROWS: usize = 18;
const COLUMNS: usize = 16;
/// By what share the low clouds about a hidden sun are brighter than the mean, and
/// those opposite darker: even a closed sky has a side, and gives one to walls.
const LEANS: f32 = 0.42;
/// Heights at which light scattered many times is worked out.
const LEVELS: usize = 6;

/// A body that lights the air: where it stands and its lux above the air.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shine {
    pub towards: Vec3,
    pub lux: Vec3,
}

#[derive(Clone, Debug)]
struct Sky {
    towards: Vec3,
    /// cd/m2 by height and turn.
    table: Vec<Vec3>,
}

#[derive(Clone, Debug, Default)]
pub struct Dome {
    skies: Vec<Sky>,
    /// Bodies above the horizon and the lux they give a surface that faces them.
    pub direct: Vec<Shine>,
    /// Mean light of the clouds over the whole sky, cd/m2.
    cover: Vec3,
    /// Level, towards where the clouds are brighter, and by what share.
    leans: Vec3,
}

/// Scattered by gas, by dust, and lost altogether, per metre.
fn made_of(height: f32) -> (Vec3, f32, Vec3) {
    let x = (height / THICK_M).clamp(0.0, 1.0);
    let falls = |scale: f32| {
        let end = (-1.0 / scale).exp();
        ((-x / scale).exp() - end) / (1.0 - end)
    };
    let gas = RAYLEIGH * falls(8.0 / 60.0);
    let dust = falls(1.2 / 60.0);
    let ozone = OZONE * (1.0 - (0.25 - x).abs() / 0.15).max(0.0);
    let lost = gas + Vec3::splat((MIE + MIE_LOST) * dust) + ozone;
    (gas, MIE * dust, lost)
}

fn exp(v: Vec3) -> Vec3 {
    Vec3::new(v.x.exp(), v.y.exp(), v.z.exp())
}

/// How far it is out of the air, or down to the ground, and whether that.
fn way(r: f32, mu: f32) -> (f32, bool) {
    let across = r * r * (1.0 - mu * mu);
    let ground = INNER_M * INNER_M - across;
    if mu < 0.0 && ground > 0.0 {
        return ((-r * mu - ground.sqrt()).max(0.0), true);
    }
    let outer = INNER_M + THICK_M;
    ((outer * outer - across).max(0.0).sqrt() - r * mu, false)
}

/// Share of the light of a body `mu` above the horizon that reaches this height.
fn through(height: f32, mu: f32) -> Vec3 {
    let r = INNER_M + height;
    let (far, ground) = way(r, mu);
    if ground {
        return Vec3::ZERO;
    }
    let mut depth = Vec3::ZERO;
    for i in 0..SUN_STEPS {
        // Finer near by, where the air is thick.
        let (a, b) = (i as f32, i as f32 + 1.0);
        let n = SUN_STEPS as f32;
        let (from, to) = (far * (a / n).powi(2), far * (b / n).powi(2));
        let t = 0.5 * (from + to);
        let at = (t * t + 2.0 * r * mu * t + r * r).sqrt() - INNER_M;
        depth += made_of(at).2 * (to - from);
    }
    exp(-depth)
}

/// Walk along a way and call for each piece: height, sine of the body's height
/// there, the share that still reaches the eye, and the piece's length.
fn walk(
    r: f32,
    ray: Vec3,
    body: Vec3,
    steps: usize,
    mut each: impl FnMut(f32, f32, Vec3, f32, Vec3),
) -> (Vec3, bool, f32) {
    let (far, ground) = way(r, ray.y);
    let mut left = Vec3::ONE;
    let n = steps as f32;
    for i in 0..steps {
        let (from, to) = (
            far * (i as f32 / n).powi(2),
            far * ((i + 1) as f32 / n).powi(2),
        );
        let at = Vec3::Y * r + ray * (0.5 * (from + to));
        let away = at.length();
        let height = (away - INNER_M).max(0.0);
        let lost = made_of(height).2 * (to - from);
        // Its own share is lost evenly along the piece.
        let mean = (Vec3::ONE - exp(-lost)) / lost.max(Vec3::splat(1e-9));
        each(height, body.dot(at / away), left * mean, to - from, lost);
        left *= exp(-lost);
    }
    let end = Vec3::Y * r + ray * far;
    (left, ground, body.dot(end.normalize_or(Vec3::Y)))
}

/// Light that has been scattered twice and more, per lux of the body, at some
/// heights; after Hillaire 2020, as Bevy does it.
fn many_times(body: Vec3) -> [Vec3; LEVELS] {
    std::array::from_fn(|level| {
        let height = THICK_M * (level as f32 / (LEVELS - 1) as f32).powi(2) + 200.0;
        let height = height.min(THICK_M - 100.0);
        let (mut second, mut passed) = (Vec3::ZERO, Vec3::ZERO);
        const RAYS: usize = 32;
        for ray in directions(RAYS) {
            let (mut twice, mut on) = (Vec3::ZERO, Vec3::ZERO);
            let (left, ground, mu) = walk(INNER_M + height, ray, body, 10, |h, mu, sees, m, _| {
                let (gas, dust, _) = made_of(h);
                let scatters = gas + dust;
                on += sees * scatters * m;
                twice += sees * scatters * through(h, mu) * (m / (4.0 * PI));
            });
            if ground {
                twice += left * through(0.0, mu) * mu.max(0.0) * GROUND;
            }
            second += twice / RAYS as f32;
            passed += on / RAYS as f32;
        }
        second / (Vec3::ONE - passed)
    })
}

/// `n` directions spread evenly over the sphere.
pub fn directions(n: usize) -> impl Iterator<Item = Vec3> {
    let golden = PI * (3.0 - 5.0_f32.sqrt());
    (0..n).map(move |i| {
        let y = 1.0 - 2.0 * (i as f32 + 0.5) / n as f32;
        let flat = (1.0 - y * y).sqrt();
        let (sin, cos) = (golden * i as f32).sin_cos();
        Vec3::new(flat * cos, y, flat * sin)
    })
}

impl Sky {
    fn new(shine: Shine) -> Self {
        // In a frame whose z runs level towards the body.
        let up = shine.towards.y.clamp(-1.0, 1.0);
        let body = Vec3::new(0.0, up, (1.0 - up * up).sqrt());
        let often = many_times(body);
        let mut table = Vec::with_capacity(ROWS * COLUMNS);
        for row in 0..ROWS {
            let height = (row as f32 / (ROWS - 1) as f32).powi(2) * PI * 0.5;
            for column in 0..COLUMNS {
                let turn = column as f32 / (COLUMNS - 1) as f32 * PI;
                let level = height.cos();
                let ray = Vec3::new(level * turn.sin(), height.sin(), level * turn.cos());
                table.push(shine.lux * Self::seen(ray, body, &often));
            }
        }
        Self {
            towards: shine.towards,
            table,
        }
    }

    /// Light towards the eye out of `ray`, per lux of the body.
    fn seen(ray: Vec3, body: Vec3, often: &[Vec3; LEVELS]) -> Vec3 {
        let cos = ray.dot(body);
        let by_gas = 3.0 / (16.0 * PI) * (1.0 + cos * cos);
        let g = FORWARD;
        let by_dust =
            (1.0 - g * g) / (4.0 * PI * (1.0 + g * g - 2.0 * g * cos).max(1e-4).powf(1.5));
        let mut light = Vec3::ZERO;
        walk(INNER_M + 200.0, ray, body, STEPS, |h, mu, sees, m, _| {
            let (gas, dust, _) = made_of(h);
            let once = (gas * by_gas + Vec3::splat(dust * by_dust)) * through(h, mu);
            let at = (h / THICK_M).sqrt() * (LEVELS - 1) as f32;
            let low = (at as usize).min(LEVELS - 2);
            let again = often[low].lerp(often[low + 1], (at - low as f32).clamp(0.0, 1.0));
            light += sees * (once + (gas + dust) * again) * m;
        });
        light
    }

    fn towards(&self, ray: Vec3) -> Vec3 {
        let height = ray.y.clamp(0.0, 1.0).asin();
        let row = (height / (PI * 0.5)).sqrt() * (ROWS - 1) as f32;
        let (a, b) = (
            Vec3::new(ray.x, 0.0, ray.z).normalize_or(Vec3::X),
            Vec3::new(self.towards.x, 0.0, self.towards.z).normalize_or(Vec3::X),
        );
        let column = a.dot(b).clamp(-1.0, 1.0).acos() / PI * (COLUMNS - 1) as f32;
        let (i, j) = (
            (row as usize).min(ROWS - 2),
            (column as usize).min(COLUMNS - 2),
        );
        let (s, t) = (row - i as f32, column - j as f32);
        let at = |i: usize, j: usize| self.table[i * COLUMNS + j];
        let low = at(i, j).lerp(at(i, j + 1), t);
        low.lerp(at(i + 1, j).lerp(at(i + 1, j + 1), t), s)
    }
}

impl Dome {
    /// The sky that these bodies light, under clouds that give `cover` cd/m2.
    pub fn new(bodies: &[Shine], cover: Vec3) -> Self {
        let shining = bodies.iter().filter(|b| b.lux != Vec3::ZERO);
        let direct = shining
            .clone()
            .filter(|b| b.towards.y > 0.0)
            .map(|b| Shine {
                towards: b.towards,
                lux: b.lux * through(100.0, b.towards.y),
            });
        Self {
            direct: direct.collect(),
            skies: shining.map(|b| Sky::new(*b)).collect(),
            cover,
            leans: Vec3::ZERO,
        }
    }

    /// The same with its clouds, as far as they are `closed`, brighter on the side
    /// of the body behind them. Level ground receives as much as before.
    pub fn leaning(mut self, body: Vec3, closed: f32) -> Self {
        self.leans = body.with_y(0.0).normalize_or_zero() * (LEANS * closed);
        self
    }

    /// How bright the sky is there, cd/m2, without the bodies themselves. Below
    /// the horizon it is as at the horizon.
    pub fn towards(&self, ray: Vec3) -> Vec3 {
        let skies: Vec3 = self.skies.iter().map(|s| s.towards(ray)).sum();
        // The standard closed sky: three times as bright overhead as low down.
        skies
            + self.cover * (3.0 / 7.0) * (1.0 + 2.0 * ray.y.max(0.0)) * (1.0 + self.leans.dot(ray))
    }

    /// What a level surface under the open sky receives, over pi: cd/m2.
    pub fn level(&self) -> Vec3 {
        const RAYS: usize = 256;
        let sum: Vec3 = directions(RAYS)
            .filter(|d| d.y > 0.0)
            .map(|d| self.towards(d) * d.y)
            .sum();
        sum * (4.0 / RAYS as f32)
    }

    /// What the open ground of this colour sends back, cd/m2.
    pub fn ground(&self, colour: Vec3) -> Vec3 {
        let sun: Vec3 = self.direct.iter().map(|s| s.lux * s.towards.y / PI).sum();
        colour * (self.level() + sun)
    }
}

/// A direction this high over the southern horizon, for tests.
#[cfg(test)]
pub fn at_height(degrees: f32) -> Vec3 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    Vec3::new(0.0, sin, cos)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noon() -> Dome {
        let sun = Shine {
            towards: at_height(55.0),
            lux: Vec3::splat(130_000.0),
        };
        Dome::new(&[sun], Vec3::ZERO)
    }

    #[test]
    fn directions_are_even() {
        let mean: Vec3 = directions(128).sum::<Vec3>() / 128.0;
        assert!(mean.length() < 0.01, "{mean}");
        assert!(directions(128).all(|d| d.is_normalized()));
    }

    #[test]
    fn a_clear_noon_is_blue_above_and_measured_as_a_real_one() {
        let dome = noon();
        let above = dome.towards(Vec3::Y);
        println!("above {above}, level {}", dome.level());
        assert!(above.z > 2.0 * above.x, "{above}");
        // A clear sky gives a level surface some ten to twenty-five thousand lux.
        let lux = dome.level().dot(Vec3::new(0.2126, 0.7152, 0.0722)) * PI;
        assert!((8_000.0..30_000.0).contains(&lux), "{lux}");
        let sun = dome.direct[0].lux;
        assert!(sun.x > 80_000.0 && sun.z < sun.x, "{sun}");
        // Paler low down than overhead.
        let low = dome.towards(at_height(3.0).with_z(-1.0).normalize());
        assert!(low.x / low.z > 1.3 * above.x / above.z, "{low}");
    }

    #[test]
    fn a_low_sun_is_warm_and_its_sky_cool() {
        let sun = Shine {
            towards: at_height(4.0),
            lux: Vec3::splat(130_000.0),
        };
        let dome = Dome::new(&[sun], Vec3::ZERO);
        let (sun, sky) = (dome.direct[0].lux, dome.level());
        assert!(sun.x > 2.5 * sun.z, "{sun}");
        assert!(sky.z > sky.x, "{sky}");
        // After sunset nothing is direct, yet the sky still glows.
        let gone = Shine {
            towards: at_height(-4.0),
            lux: Vec3::splat(130_000.0),
        };
        let dusk = Dome::new(&[gone], Vec3::ZERO);
        assert!(dusk.direct.is_empty());
        let glow = dusk.level();
        assert!(glow.max_element() > 0.0 && glow.x < 0.1 * sky.x, "{glow}");
    }

    #[test]
    fn a_closed_sky_gives_what_it_was_told() {
        let cover = Vec3::new(3_000.0, 3_200.0, 3_500.0);
        let dome = Dome::new(&[], cover);
        assert!((dome.level() / cover - 1.0).abs().max_element() < 0.03);
        assert!(dome.towards(Vec3::Y).x > 2.5 * dome.towards(Vec3::X).x);
        assert_eq!(dome.ground(Vec3::ZERO), Vec3::ZERO);
    }

    #[test]
    fn a_closed_sky_has_a_brighter_side_and_no_more_light() {
        let even = Dome::new(&[], Vec3::splat(3_000.0));
        let body = at_height(50.0);
        let leaning = even.clone().leaning(body, 1.0);
        let side = body.with_y(0.0).normalize();
        assert!(leaning.towards(side).y > 1.8 * leaning.towards(-side).y);
        assert!((leaning.level().y / even.level().y - 1.0).abs() < 0.02);
        assert_eq!(leaning.towards(Vec3::Y), even.towards(Vec3::Y));
        assert_eq!(
            even.clone().leaning(body, 0.0).towards(side),
            even.towards(side)
        );
    }
}
